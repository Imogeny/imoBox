package com.imobox.android.vpn

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.ParcelFileDescriptor
import android.os.Process
import android.service.quicksettings.TileService
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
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
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong

class ImoVpnService : VpnService() {

    companion object {
        private const val CHANNEL_ID = "imobox_vpn_channel"
        private const val NOTIF_ID = 1001
        private const val MAX_LOG_LINES = 600
        private const val IPC_MAX_LOG_LINES = 220
        private const val IPC_MAX_LOG_CHARS = 28_000
        private const val TPROXY_STOP_TIMEOUT_MS = 1500L
    }

    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val mainHandler = Handler(Looper.getMainLooper())
    private val clients = CopyOnWriteArraySet<Messenger>()

    private lateinit var repo: StateRepository
    private lateinit var coreManager: CoreProcessManager

    private val logLines = ArrayDeque<String>(MAX_LOG_LINES)
    private val logLock = Any()
    private val logFlushScheduled = AtomicBoolean(false)

    @Volatile
    private var currentStatus = VpnStatusSnapshot()

    @Volatile
    private var vpnInterface: ParcelFileDescriptor? = null

    private var statsJob: Job? = null
    private val sessionGen = AtomicLong(0L)
    private val startLock = Any()
    private val stopInFlight = AtomicBoolean(false)

    private var connectivityManager: ConnectivityManager? = null
    private var networkCallback: ConnectivityManager.NetworkCallback? = null
    private val underlyingNetworks = ConcurrentHashMap<Network, NetworkCapabilities>()
    private var protectServer: ProtectSocketServer? = null

    private val stopReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == VpnIpc.ACTION_BROADCAST_STOP) {
                requestStopVpn(stopSelfAfter = true, errorOverride = null)
            }
        }
    }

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
                    val gen = sessionGen.incrementAndGet()
                    serviceScope.launch { startVpnInternal(pid, gen) }
                }
                VpnIpc.MSG_STOP_VPN -> {
                    requestStopVpn(stopSelfAfter = true, errorOverride = null)
                }
                VpnIpc.MSG_CLEAR_LOGS -> {
                    synchronized(logLock) { logLines.clear() }
                    broadcastLogsNow()
                }
                VpnIpc.MSG_REQUEST_SNAPSHOT -> {
                    msg.replyTo?.let {
                        clients.add(it)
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
                if (currentStatus.state == VpnRunState.RUNNING || currentStatus.state == VpnRunState.STARTING) {
                    val err = "内核 $procId 异常退出 (code=$code)"
                    requestStopVpn(stopSelfAfter = true, errorOverride = err)
                }
            },
        )
        createNotificationChannel()
        persistStatus(currentStatus)
        ContextCompat.registerReceiver(
            this,
            stopReceiver,
            IntentFilter(VpnIpc.ACTION_BROADCAST_STOP),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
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
                requestStopVpn(stopSelfAfter = true, errorOverride = null)
            }
            VpnIpc.ACTION_TOGGLE -> {
                if (currentStatus.state == VpnRunState.RUNNING || currentStatus.state == VpnRunState.STARTING) {
                    requestStopVpn(stopSelfAfter = true, errorOverride = null)
                } else {
                    promoteForegroundImmediate("正在启动 VPN...")
                    val gen = sessionGen.incrementAndGet()
                    serviceScope.launch { startVpnInternal(null, gen) }
                }
            }
            VpnIpc.ACTION_START -> {
                val pid = intent.getStringExtra(VpnIpc.EXTRA_PROFILE_ID)
                promoteForegroundImmediate("正在启动代理内核...")
                val gen = sessionGen.incrementAndGet()
                serviceScope.launch { startVpnInternal(pid, gen) }
            }
            else -> {
                promoteForegroundImmediate("正在启动 VPN...")
                val gen = sessionGen.incrementAndGet()
                serviceScope.launch { startVpnInternal(null, gen) }
            }
        }
        return START_NOT_STICKY
    }

    override fun onRevoke() {
        coreManager.logSystem("vpn", "系统收回了 VPN 权限，正在停止服务")
        requestStopVpn(stopSelfAfter = true, errorOverride = null)
        super.onRevoke()
    }

    override fun onDestroy() {
        try {
            unregisterReceiver(stopReceiver)
        } catch (_: Exception) {
        }
        teardownResourcesFast(allowHardKill = false)
        serviceScope.cancel()
        super.onDestroy()
    }

    private fun startVpnInternal(requestedProfileId: String?, gen: Long) {
        synchronized(startLock) {
            if (sessionGen.get() != gen) return
            stopInFlight.set(false)
            try {
                teardownResourcesFast(allowHardKill = false)
                if (sessionGen.get() != gen) return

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

                val rulesDir = coreManager.ensureRulesExtracted()
                val protectSockFile = File(cacheDir, "imobox_runtime/protect.sock")
                val planStr = NativeBridge.compileAndroidPlanJson(
                    rawState,
                    targetProfile.id,
                    20900,
                    rulesDir.absolutePath,
                    protectSockFile.absolutePath,
                )
                val plan = NativeBridge.json.decodeFromString<AndroidPlanResponse>(planStr)
                if (!plan.ok) {
                    throw IllegalStateException(plan.error ?: "配置编译失败")
                }

                if (plan.processes.any { it.core == "sing-box" }) {
                    val pServer = ProtectSocketServer(
                        socketFile = protectSockFile,
                        protectFd = { fd -> protect(fd) },
                        onLog = { msg -> coreManager.logSystem("vpn", msg) },
                    )
                    pServer.start()
                    protectServer = pServer
                }

                val hopsSummary = plan.hops.joinToString(" → ") { "${it.name}[${it.core}]" }
                coreManager.logSystem(
                    "vpn",
                    "启动节点: ${targetProfile.name} | 核心: ${plan.primaryCore} | 链路: $hopsSummary"
                )

                coreManager.startProcesses(plan.processes)
                if (sessionGen.get() != gen) {
                    coreManager.stopAll()
                    return
                }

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
                startNetworkMonitor()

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
                      tcp-read-write-timeout: 60000
                      udp-read-write-timeout: 30000
                      log-level: warn
                """.trimIndent()
                tproxyFile.writeText(tproxyYaml, Charsets.UTF_8)

                val started = TProxyService.TProxyStartService(tproxyFile.absolutePath, pfd.fd)
                if (!started) {
                    throw IllegalStateException("hev-socks5-tunnel 启动失败")
                }

                if (sessionGen.get() != gen) {
                    teardownResourcesFast(allowHardKill = false)
                    return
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
                if (sessionGen.get() != gen) return
                val msg = e.message ?: e.toString()
                coreManager.logSystem("vpn", "启动失败: $msg")
                requestStopVpn(stopSelfAfter = true, errorOverride = msg)
            }
        }
    }

    /**
     * Never blocks waiting on a potentially wedged start/TProxy thread.
     * Immediately drops foreground status, closes TUN + kills Go cores first so
     * hev-socks5-tunnel unblocks immediately, and hard-kills the isolated :vpn process
     * if native TProxyStopService still fails to join within TPROXY_STOP_TIMEOUT_MS.
     */
    private fun requestStopVpn(stopSelfAfter: Boolean, errorOverride: String?) {
        if (errorOverride == null && currentStatus.state == VpnRunState.STOPPED) {
            return
        }
        if (!stopInFlight.compareAndSet(false, true)) {
            return
        }

        val stopGen = sessionGen.incrementAndGet()
        statsJob?.cancel()
        statsJob = null

        val nextState = if (errorOverride != null) VpnRunState.ERROR else VpnRunState.STOPPED
        updateStatus(
            VpnStatusSnapshot(
                state = nextState,
                errorMessage = errorOverride,
            )
        )
        coreManager.logSystem("vpn", errorOverride ?: "正在停止 VPN...")

        mainHandler.post {
            try {
                ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
            } catch (_: Exception) {
            }
            try {
                getSystemService(NotificationManager::class.java).cancel(NOTIF_ID)
            } catch (_: Exception) {
            }
        }

        val stopper = Thread({
            try {
                val stuck = teardownResourcesFast(allowHardKill = true)
                coreManager.logSystem("vpn", errorOverride ?: "VPN 已停止")
                if (stopSelfAfter && sessionGen.get() == stopGen) {
                    mainHandler.post {
                        try {
                            stopSelf()
                        } catch (_: Exception) {
                        }
                    }
                }
                if (stuck) {
                    // Force-reclaim hung native lwIP/tun threads in this isolated :vpn process.
                    // Main UI process is completely unaffected and already received STOPPED.
                    try {
                        Thread.sleep(180L)
                    } catch (_: InterruptedException) {
                    }
                    Process.killProcess(Process.myPid())
                }
            } finally {
                stopInFlight.set(false)
            }
        }, "imobox-vpn-stopper")
        stopper.isDaemon = true
        stopper.start()
    }

    private fun startNetworkMonitor() {
        stopNetworkMonitor()
        try {
            val cm = getSystemService(ConnectivityManager::class.java) ?: return
            connectivityManager = cm
            underlyingNetworks.clear()

            val active = cm.activeNetwork
            if (active != null) {
                val caps = cm.getNetworkCapabilities(active)
                if (caps != null && caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)) {
                    underlyingNetworks[active] = caps
                }
            }
            refreshUnderlyingNetworks()

            val request = NetworkRequest.Builder()
                .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
                .build()
            val cb = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    val caps = cm.getNetworkCapabilities(network)
                    if (caps != null) {
                        underlyingNetworks[network] = caps
                        refreshUnderlyingNetworks()
                    }
                }

                override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                    if (caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)) {
                        underlyingNetworks[network] = caps
                        refreshUnderlyingNetworks()
                    }
                }

                override fun onLost(network: Network) {
                    underlyingNetworks.remove(network)
                    refreshUnderlyingNetworks()
                }
            }
            networkCallback = cb
            cm.registerNetworkCallback(request, cb)
        } catch (_: Exception) {
        }
    }

    private fun stopNetworkMonitor() {
        val cb = networkCallback
        networkCallback = null
        val cm = connectivityManager
        connectivityManager = null
        underlyingNetworks.clear()
        if (cb != null && cm != null) {
            try {
                cm.unregisterNetworkCallback(cb)
            } catch (_: Exception) {
            }
        }
    }

    private fun refreshUnderlyingNetworks() {
        if (vpnInterface == null) return
        try {
            val ordered = underlyingNetworks.entries
                .sortedBy { (_, caps) ->
                    when {
                        caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> 0
                        caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> 1
                        caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> 2
                        else -> 3
                    }
                }
                .map { it.key }
                .toTypedArray()
            if (ordered.isNotEmpty()) {
                setUnderlyingNetworks(ordered)
            } else {
                setUnderlyingNetworks(null)
            }
        } catch (_: Exception) {
        }
    }

    /**
     * Returns true if TProxyStopService did not finish within TPROXY_STOP_TIMEOUT_MS.
     */
    private fun teardownResourcesFast(allowHardKill: Boolean): Boolean {
        statsJob?.cancel()
        statsJob = null
        stopNetworkMonitor()

        // 1. Kill Go cores first so all loopback SOCKS5 sockets get instant RST/EOF
        coreManager.stopAll()

        // 1b. Stop protect_path Unix socket server
        val ps = protectServer
        protectServer = null
        try {
            ps?.stop()
        } catch (_: Exception) {
        }

        // 2. Close TUN fd immediately so any blocked tun read wakes up immediately
        val pfd = vpnInterface
        vpnInterface = null
        try {
            pfd?.close()
        } catch (_: Exception) {
        }

        // 3. Stop hev-socks5-tunnel with a hard timeout (prevents Doze/half-open TCP pthread_join hang)
        val running = try {
            TProxyService.TProxyIsRunning()
        } catch (_: Throwable) {
            false
        }
        if (!running) return false

        val done = AtomicBoolean(false)
        val t = Thread({
            try {
                TProxyService.TProxyStopService()
            } catch (_: Throwable) {
            } finally {
                done.set(true)
            }
        }, "imobox-tproxy-stop")
        t.isDaemon = true
        t.start()
        try {
            t.join(TPROXY_STOP_TIMEOUT_MS)
        } catch (_: InterruptedException) {
        }
        return allowHardKill && !done.get()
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
                    // Only push stats over Binder when UI is actively registered (foreground)
                    if (clients.isNotEmpty()) {
                        broadcastStatus()
                    }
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
        if (clients.isNotEmpty() && logFlushScheduled.compareAndSet(false, true)) {
            mainHandler.postDelayed({
                logFlushScheduled.set(false)
                broadcastLogsNow()
            }, 300L)
        }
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
            val tmp = File(filesDir, "vpn_status.json.tmp")
            val payload = NativeBridge.json.encodeToString(snapshot)
            tmp.writeText(payload, Charsets.UTF_8)
            if (!tmp.renameTo(f)) {
                f.writeText(payload, Charsets.UTF_8)
                tmp.delete()
            }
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

    private fun broadcastLogsNow() {
        if (clients.isEmpty()) return
        val text = snapshotCappedLogsText()
        val dead = mutableListOf<Messenger>()
        for (c in clients) {
            if (!sendLogsTextTo(c, text)) dead.add(c)
        }
        clients.removeAll(dead.toSet())
    }

    private fun sendLogsTo(client: Messenger) {
        sendLogsTextTo(client, snapshotCappedLogsText())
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

    private fun snapshotCappedLogsText(): String = synchronized(logLock) {
        if (logLines.isEmpty()) return ""
        val startIdx = (logLines.size - IPC_MAX_LOG_LINES).coerceAtLeast(0)
        val joined = logLines.drop(startIdx).joinToString("\n")
        if (joined.length <= IPC_MAX_LOG_CHARS) {
            joined
        } else {
            joined.takeLast(IPC_MAX_LOG_CHARS)
        }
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
        if (s.state != VpnRunState.RUNNING) return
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
        // Use explicit broadcast PendingIntent so tapping "断开" works reliably even in Doze/background
        val stopIntent = PendingIntent.getBroadcast(
            this,
            1,
            Intent(VpnIpc.ACTION_BROADCAST_STOP).setPackage(packageName),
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
