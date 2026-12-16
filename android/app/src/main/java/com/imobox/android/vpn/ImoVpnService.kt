package com.imobox.android.vpn

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.ParcelFileDescriptor
import android.service.quicksettings.TileService
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import com.imobox.android.MainActivity
import com.imobox.android.R
import com.imobox.android.bridge.AndroidPlanResponse
import com.imobox.android.bridge.NativeBridge
import com.imobox.android.bridge.ViewStateResponse
import com.imobox.android.data.StateRepository
import hev.htproxy.TProxyService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.serialization.encodeToString
import java.io.File
import java.util.concurrent.CopyOnWriteArraySet

class ImoVpnService : VpnService() {

    companion object {
        private const val CHANNEL_ID = "imobox_vpn_channel"
        private const val NOTIF_ID = 1001
        private const val MAX_LOG_LINES = 800
    }

    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val mainHandler = Handler(Looper.getMainLooper())
    private val clients = CopyOnWriteArraySet<Messenger>()

    private lateinit var repo: StateRepository
    private lateinit var coreManager: CoreProcessManager

    private val logLines = ArrayDeque<String>(MAX_LOG_LINES)
    private val logLock = Any()

    @Volatile
    private var currentStatus = VpnStatusSnapshot()

    private var vpnInterface: ParcelFileDescriptor? = null
    private var statsJob: Job? = null
    private var startStopLock = Any()

    private val incomingHandler = object : Handler(Looper.getMainLooper()) {
        override fun handleMessage(msg: Message) {
            when (msg.what) {
                VpnIpc.MSG_REGISTER_CLIENT -> {
                    msg.replyTo?.let {
                        clients.add(it)
                        sendStatusTo(it)
                        sendLogsTo(it)
                    }
                }
                VpnIpc.MSG_UNREGISTER_CLIENT -> {
                    msg.replyTo?.let { clients.remove(it) }
                }
                VpnIpc.MSG_START_VPN -> {
                    val pid = msg.data?.getString(VpnIpc.KEY_PROFILE_ID)
                    promoteForegroundImmediate("正在启动代理内核...")
                    serviceScope.launch { startVpnInternal(pid) }
                }
                VpnIpc.MSG_STOP_VPN -> {
                    serviceScope.launch { stopVpnInternal(stopSelfAfter = true) }
                }
                VpnIpc.MSG_CLEAR_LOGS -> {
                    synchronized(logLock) { logLines.clear() }
                    broadcastLogs()
                }
                VpnIpc.MSG_REQUEST_SNAPSHOT -> {
                    msg.replyTo?.let {
                        sendStatusTo(it)
                        sendLogsTo(it)
                    }
                }
                else -> super.handleMessage(msg)
            }
        }
    }

    private val serviceMessenger = Messenger(incomingHandler)

    override fun onCreate() {
        super.onCreate()
        repo = StateRepository(this)
        coreManager = CoreProcessManager(
            context = this,
            onLogLine = { line -> appendLog(line) },
            onUnexpectedExit = { procId, code ->
                serviceScope.launch {
                    if (currentStatus.state == VpnRunState.RUNNING || currentStatus.state == VpnRunState.STARTING) {
                        val err = "内核 $procId 异常退出 (code=$code)"
                        stopVpnInternal(stopSelfAfter = true, errorOverride = err)
                    }
                }
            },
        )
        createNotificationChannel()
        persistStatus(currentStatus)
    }

    override fun onBind(intent: Intent?): IBinder? {
        return if (intent?.action == SERVICE_INTERFACE) {
            super.onBind(intent)
        } else {
            serviceMessenger.binder
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            VpnIpc.ACTION_STOP -> {
                serviceScope.launch { stopVpnInternal(stopSelfAfter = true) }
            }
            VpnIpc.ACTION_TOGGLE -> {
                if (currentStatus.state == VpnRunState.RUNNING || currentStatus.state == VpnRunState.STARTING) {
                    serviceScope.launch { stopVpnInternal(stopSelfAfter = true) }
                } else {
                    promoteForegroundImmediate("正在启动 VPN...")
                    serviceScope.launch { startVpnInternal(null) }
                }
            }
            VpnIpc.ACTION_START -> {
                val pid = intent.getStringExtra(VpnIpc.EXTRA_PROFILE_ID)
                promoteForegroundImmediate("正在启动代理内核...")
                serviceScope.launch { startVpnInternal(pid) }
            }
            else -> {
                // Always-On VPN start from system settings
                promoteForegroundImmediate("正在启动 VPN...")
                serviceScope.launch { startVpnInternal(null) }
            }
        }
        return START_NOT_STICKY
    }

    override fun onRevoke() {
        coreManager.logSystem("vpn", "系统收回了 VPN 权限，正在停止服务")
        serviceScope.launch { stopVpnInternal(stopSelfAfter = true) }
        super.onRevoke()
    }

    override fun onDestroy() {
        stopVpnSync(errorOverride = null)
        serviceScope.cancel()
        super.onDestroy()
    }

    private fun startVpnInternal(requestedProfileId: String?) {
        synchronized(startStopLock) {
            try {
                stopVpnResourcesOnly()

                val rawState = repo.loadRawState()
                val viewResp = NativeBridge.json.decodeFromString<ViewStateResponse>(
                    NativeBridge.viewStateJson(rawState)
                )
                if (!viewResp.ok) {
                    throw IllegalStateException(viewResp.error ?: "读取配置失败")
                }

                val targetProfileId = requestedProfileId?.takeIf { it.isNotBlank() }
                    ?: viewResp.selectedProfileId
                    ?: viewResp.profiles.firstOrNull()?.id
                    ?: throw IllegalStateException("请先导入或创建一个代理节点")

                val targetProfile = viewResp.profiles.firstOrNull { it.id == targetProfileId }
                    ?: throw IllegalStateException("未找到所选节点，请重新选择")

                updateStatus(
                    VpnStatusSnapshot(
                        state = VpnRunState.STARTING,
                        profileId = targetProfile.id,
                        profileName = targetProfile.name,
                        primaryCore = targetProfile.resolvedCore,
                    )
                )

                val planStr = NativeBridge.compileAndroidPlanJson(rawState, targetProfile.id, 20900)
                val plan = NativeBridge.json.decodeFromString<AndroidPlanResponse>(planStr)
                if (!plan.ok) {
                    throw IllegalStateException(plan.error ?: "配置编译失败")
                }

                val hopsSummary = plan.hops.joinToString(" → ") { "${it.name}[${it.core}]" }
                coreManager.logSystem(
                    "vpn",
                    "启动节点: ${targetProfile.name} | 核心: ${plan.primaryCore} | 链路: $hopsSummary"
                )

                // 1. Start core engine process(es) and wait for local SOCKS5 port
                coreManager.startProcesses(plan.processes)

                // 2. Establish Android VpnService TUN interface
                val prefs = repo.loadAndroidPrefs()
                val mtu = plan.tunMtu.coerceIn(1280, 9000)
                val builder = Builder()
                    .setSession("imoBox")
                    .setMtu(mtu)
                    .addAddress("172.19.0.1", 30)
                    .addRoute("0.0.0.0", 0)
                    .addDnsServer("172.19.0.2")
                    .setBlocking(false)

                if (prefs.ipv6Enabled) {
                    builder.addAddress("fdfe:dcba:9876::1", 126)
                    builder.addRoute("::", 0)
                }

                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    builder.setMetered(false)
                }

                // Loop prevention + Per-App Proxy rules
                if (prefs.perAppMode == "only" && prefs.perAppPackages.isNotEmpty()) {
                    var addedAny = false
                    for (pkg in prefs.perAppPackages) {
                        if (pkg == packageName) continue
                        try {
                            builder.addAllowedApplication(pkg)
                            addedAny = true
                        } catch (_: PackageManager.NameNotFoundException) {
                        }
                    }
                    if (!addedAny) {
                        builder.addDisallowedApplication(packageName)
                    }
                } else {
                    try {
                        builder.addDisallowedApplication(packageName)
                    } catch (_: Exception) {
                    }
                    if (prefs.perAppMode == "bypass") {
                        for (pkg in prefs.perAppPackages) {
                            if (pkg == packageName) continue
                            try {
                                builder.addDisallowedApplication(pkg)
                            } catch (_: PackageManager.NameNotFoundException) {
                            }
                        }
                    }
                }

                val pfd = builder.establish()
                    ?: throw IllegalStateException("建立系统 VPN 隧道失败（请确认已授权 VPN 权限）")
                vpnInterface = pfd

                // 3. Write hev-socks5-tunnel YAML config and start native tunnel
                val tproxyFile = File(cacheDir, "imobox_runtime/tproxy.yml").apply {
                    parentFile?.mkdirs()
                }
                val ipv6Line = if (prefs.ipv6Enabled) "  ipv6: 'fdfe:dcba:9876::1'\n" else ""
                val tproxyYaml = """
                    tunnel:
                      mtu: $mtu
                      ipv4: 172.19.0.1
                    $ipv6Line
                    socks5:
                      port: ${plan.socksPort}
                      address: 127.0.0.1
                      udp: 'udp'
                    misc:
                      task-stack-size: 81920
                      log-level: warn
                """.trimIndent()
                tproxyFile.writeText(tproxyYaml, Charsets.UTF_8)

                val started = TProxyService.TProxyStartService(tproxyFile.absolutePath, pfd.fd)
                if (!started) {
                    throw IllegalStateException("hev-socks5-tunnel 启动失败")
                }

                coreManager.logSystem(
                    "vpn",
                    "TUN 隧道已建立 (MTU=$mtu, SOCKS5=127.0.0.1:${plan.socksPort})"
                )

                val runningSnapshot = VpnStatusSnapshot(
                    state = VpnRunState.RUNNING,
                    profileId = targetProfile.id,
                    profileName = targetProfile.name,
                    primaryCore = plan.primaryCore,
                    isCrossCore = plan.isCrossCore,
                    hopsSummary = hopsSummary,
                    socksPort = plan.socksPort,
                )
                updateStatus(runningSnapshot)
                updateForegroundNotification(runningSnapshot)
                startStatsPoller()
            } catch (e: Exception) {
                val msg = e.message ?: e.toString()
                coreManager.logSystem("vpn", "启动失败: $msg")
                stopVpnResourcesOnly()
                updateStatus(
                    VpnStatusSnapshot(
                        state = VpnRunState.ERROR,
                        errorMessage = msg,
                    )
                )
                mainHandler.post {
                    ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
                    stopSelf()
                }
            }
        }
    }

    private fun stopVpnInternal(stopSelfAfter: Boolean, errorOverride: String? = null) {
        stopVpnSync(errorOverride)
        if (stopSelfAfter) {
            mainHandler.post {
                ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
                stopSelf()
            }
        }
    }

    private fun stopVpnSync(errorOverride: String?) {
        synchronized(startStopLock) {
            stopVpnResourcesOnly()
            val nextState = if (errorOverride != null) VpnRunState.ERROR else VpnRunState.STOPPED
            updateStatus(
                VpnStatusSnapshot(
                    state = nextState,
                    errorMessage = errorOverride,
                )
            )
            coreManager.logSystem("vpn", errorOverride ?: "VPN 已停止")
        }
    }

    private fun stopVpnResourcesOnly() {
        statsJob?.cancel()
        statsJob = null

        try {
            if (TProxyService.TProxyIsRunning()) {
                TProxyService.TProxyStopService()
            }
        } catch (_: Throwable) {
        }

        try {
            vpnInterface?.close()
        } catch (_: Exception) {
        }
        vpnInterface = null

        coreManager.stopAll()
    }

    private fun startStatsPoller() {
        statsJob?.cancel()
        statsJob = serviceScope.launch {
            var lastTx = 0L
            var lastRx = 0L
            var tick = 0
            while (isActive && currentStatus.state == VpnRunState.RUNNING) {
                delay(1000L)
                val stats = try {
                    TProxyService.TProxyGetStats()
                } catch (_: Throwable) {
                    null
                }
                if (stats != null && stats.size >= 4) {
                    val txBytes = stats[1]
                    val rxBytes = stats[3]
                    val txRate = (txBytes - lastTx).coerceAtLeast(0L)
                    val rxRate = (rxBytes - lastRx).coerceAtLeast(0L)
                    lastTx = txBytes
                    lastRx = rxBytes
                    val updated = currentStatus.copy(
                        txBytes = txBytes,
                        rxBytes = rxBytes,
                        txRateBps = txRate,
                        rxRateBps = rxRate,
                    )
                    currentStatus = updated
                    broadcastStatus()
                    tick++
                    if (tick % 2 == 0) {
                        updateForegroundNotification(updated)
                    }
                }
            }
        }
    }

    private fun appendLog(line: String) {
        synchronized(logLock) {
            if (logLines.size >= MAX_LOG_LINES) {
                logLines.removeFirst()
            }
            logLines.addLast(line)
        }
        broadcastLogs()
    }

    private fun updateStatus(snapshot: VpnStatusSnapshot) {
        currentStatus = snapshot
        persistStatus(snapshot)
        broadcastStatus()
        try {
            TileService.requestListeningState(
                this,
                ComponentName(this, ImoTileService::class.java),
            )
        } catch (_: Exception) {
        }
    }

    private fun persistStatus(snapshot: VpnStatusSnapshot) {
        try {
            val f = File(filesDir, "vpn_status.json")
            f.writeText(NativeBridge.json.encodeToString(snapshot), Charsets.UTF_8)
        } catch (_: Exception) {
        }
    }

    private fun broadcastStatus() {
        if (clients.isEmpty()) return
        val dead = mutableListOf<Messenger>()
        for (c in clients) {
            if (!sendStatusTo(c)) dead.add(c)
        }
        clients.removeAll(dead.toSet())
    }

    private fun sendStatusTo(client: Messenger): Boolean {
        return try {
            val msg = Message.obtain(null, VpnIpc.MSG_STATUS_UPDATE).apply {
                data = Bundle().apply {
                    putString(VpnIpc.KEY_STATUS_JSON, NativeBridge.json.encodeToString(currentStatus))
                }
            }
            client.send(msg)
            true
        } catch (_: Exception) {
            false
        }
    }

    private fun broadcastLogs() {
        if (clients.isEmpty()) return
        val text = snapshotLogsText()
        val dead = mutableListOf<Messenger>()
        for (c in clients) {
            if (!sendLogsTextTo(c, text)) dead.add(c)
        }
        clients.removeAll(dead.toSet())
    }

    private fun sendLogsTo(client: Messenger) {
        sendLogsTextTo(client, snapshotLogsText())
    }

    private fun sendLogsTextTo(client: Messenger, text: String): Boolean {
        return try {
            val msg = Message.obtain(null, VpnIpc.MSG_LOGS_UPDATE).apply {
                data = Bundle().apply {
                    putString(VpnIpc.KEY_LOGS_TEXT, text)
                }
            }
            client.send(msg)
            true
        } catch (_: Exception) {
            false
        }
    }

    private fun snapshotLogsText(): String = synchronized(logLock) {
        logLines.joinToString("\n")
    }

    private fun createNotificationChannel() {
        val nm = getSystemService(NotificationManager::class.java)
        val ch = NotificationChannel(
            CHANNEL_ID,
            "imoBox VPN 连接状态",
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            description = "显示 imoBox 代理内核运行状态与实时流量"
            setShowBadge(false)
        }
        nm.createNotificationChannel(ch)
    }

    private fun promoteForegroundImmediate(subtitle: String) {
        val notif = buildNotification("imoBox VPN", subtitle)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            ServiceCompat.startForeground(
                this,
                NOTIF_ID,
                notif,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE,
            )
        } else {
            startForeground(NOTIF_ID, notif)
        }
    }

    private fun updateForegroundNotification(s: VpnStatusSnapshot) {
        val title = if (s.profileName.isNotBlank()) {
            "imoBox · ${s.profileName}"
        } else {
            "imoBox VPN 运行中"
        }
        val subtitle = "↑ ${formatRate(s.txRateBps)}  ↓ ${formatRate(s.rxRateBps)}  (${s.primaryCore})"
        val nm = getSystemService(NotificationManager::class.java)
        nm.notify(NOTIF_ID, buildNotification(title, subtitle))
    }

    private fun buildNotification(title: String, content: String): Notification {
        val openIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val stopIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, ImoVpnService::class.java).apply { action = VpnIpc.ACTION_STOP },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_imobox)
            .setContentTitle(title)
            .setContentText(content)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setContentIntent(openIntent)
            .addAction(0, "断开", stopIntent)
            .build()
    }
}
