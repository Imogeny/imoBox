package com.imobox.android.ui

import android.app.Application
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import androidx.core.content.ContextCompat
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.imobox.android.bridge.ChainFormDto
import com.imobox.android.bridge.GroupFormDto
import com.imobox.android.bridge.NativeBridge
import com.imobox.android.bridge.NodeFormDto
import com.imobox.android.bridge.SettingsPatchDto
import com.imobox.android.bridge.StateMutationResponse
import com.imobox.android.bridge.ViewStateResponse
import com.imobox.android.data.AndroidPrefs
import com.imobox.android.data.StateRepository
import com.imobox.android.vpn.ImoVpnService
import com.imobox.android.vpn.VpnIpc
import com.imobox.android.vpn.VpnRunState
import com.imobox.android.vpn.VpnStatusSnapshot
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.encodeToString

class MainViewModel(application: Application) : AndroidViewModel(application) {

    private val repo = StateRepository(application)

    private val _viewState = MutableStateFlow(ViewStateResponse())
    val viewState: StateFlow<ViewStateResponse> = _viewState.asStateFlow()

    private val _vpnStatus = MutableStateFlow(VpnStatusSnapshot())
    val vpnStatus: StateFlow<VpnStatusSnapshot> = _vpnStatus.asStateFlow()

    private val _logsText = MutableStateFlow("")
    val logsText: StateFlow<String> = _logsText.asStateFlow()

    private val _androidPrefs = MutableStateFlow(repo.loadAndroidPrefs())
    val androidPrefs: StateFlow<AndroidPrefs> = _androidPrefs.asStateFlow()

    private val _busyMessage = MutableStateFlow<String?>(null)
    val busyMessage: StateFlow<String?> = _busyMessage.asStateFlow()

    private val _toastMessage = MutableStateFlow<String?>(null)
    val toastMessage: StateFlow<String?> = _toastMessage.asStateFlow()

    private var rawStateJson: String = ""
    private var serviceMessenger: Messenger? = null
    private var bound = false

    private val clientMessenger = Messenger(object : Handler(Looper.getMainLooper()) {
        override fun handleMessage(msg: Message) {
            when (msg.what) {
                VpnIpc.MSG_STATUS_UPDATE -> {
                    val s = msg.data?.getString(VpnIpc.KEY_STATUS_JSON) ?: return
                    try {
                        _vpnStatus.value = NativeBridge.json.decodeFromString(s)
                    } catch (_: Exception) {
                    }
                }
                VpnIpc.MSG_LOGS_UPDATE -> {
                    _logsText.value = msg.data?.getString(VpnIpc.KEY_LOGS_TEXT) ?: ""
                }
            }
        }
    })

    private val serviceConn = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName?, binder: IBinder?) {
            serviceMessenger = Messenger(binder)
            bound = true
            sendToService(VpnIpc.MSG_REGISTER_CLIENT)
        }

        override fun onServiceDisconnected(name: ComponentName?) {
            serviceMessenger = null
            bound = false
            syncStatusFromDisk()
        }

        override fun onBindingDied(name: ComponentName?) {
            serviceMessenger = null
            bound = false
            syncStatusFromDisk()
            if (uiForeground) {
                bindVpnService()
            }
        }

        override fun onNullBinding(name: ComponentName?) {
            serviceMessenger = null
            bound = false
        }
    }

    @Volatile
    private var uiForeground = false

    init {
        loadState()
        syncStatusFromDisk()
    }

    fun onUiStart() {
        uiForeground = true
        syncStatusFromDisk()
        if (!bound || serviceMessenger == null) {
            bindVpnService()
        } else {
            sendToService(VpnIpc.MSG_REGISTER_CLIENT)
        }
    }

    fun onUiStop() {
        uiForeground = false
        unbindVpnService()
    }

    private fun syncStatusFromDisk() {
        viewModelScope.launch(Dispatchers.IO) {
            _vpnStatus.value = repo.readPersistedStatus()
        }
    }

    private fun bindVpnService() {
        val ctx = getApplication<Application>()
        val intent = Intent(ctx, ImoVpnService::class.java)
        try {
            ctx.bindService(intent, serviceConn, Context.BIND_AUTO_CREATE)
        } catch (_: Exception) {
        }
    }

    private fun unbindVpnService() {
        if (bound) {
            sendToService(VpnIpc.MSG_UNREGISTER_CLIENT)
            try {
                getApplication<Application>().unbindService(serviceConn)
            } catch (_: Exception) {
            }
            bound = false
            serviceMessenger = null
        }
    }

    override fun onCleared() {
        unbindVpnService()
        super.onCleared()
    }

    private fun sendToService(what: Int, bundle: Bundle? = null): Boolean {
        val m = serviceMessenger ?: return false
        return try {
            val msg = Message.obtain(null, what).apply {
                replyTo = clientMessenger
                if (bundle != null) data = bundle
            }
            m.send(msg)
            true
        } catch (_: Exception) {
            false
        }
    }

    fun consumeToast() {
        _toastMessage.value = null
    }

    fun isCoreLocked(): Boolean {
        val st = _vpnStatus.value.state
        return st == VpnRunState.RUNNING || st == VpnRunState.STARTING
    }

    fun loadState() {
        viewModelScope.launch(Dispatchers.IO) {
            val raw = repo.loadRawState()
            applyRawState(raw, persist = false)
        }
    }

    private fun applyRawState(raw: String, persist: Boolean) {
        val viewStr = NativeBridge.viewStateJson(raw)
        val resp = NativeBridge.json.decodeFromString<ViewStateResponse>(viewStr)
        if (resp.ok) {
            rawStateJson = resp.stateJson
            if (persist) repo.saveRawState(resp.stateJson)
            _viewState.value = resp
        } else {
            _toastMessage.value = resp.error ?: "状态加载失败"
        }
    }

    private fun applyMutation(respJson: String, successMsg: String? = null) {
        val resp = NativeBridge.json.decodeFromString<StateMutationResponse>(respJson)
        if (!resp.ok) {
            _toastMessage.value = resp.error ?: "操作失败"
            return
        }
        applyRawState(resp.stateJson, persist = true)
        if (successMsg != null) {
            _toastMessage.value = successMsg
        }
    }

    fun selectGroup(groupId: String) {
        viewModelScope.launch(Dispatchers.IO) {
            val patch = NativeBridge.json.encodeToString(SettingsPatchDto(activeGroupId = groupId))
            applyMutation(NativeBridge.updateSettingsJson(rawStateJson, patch))
        }
    }

    fun selectProfile(profileId: String) {
        viewModelScope.launch(Dispatchers.IO) {
            val patch = NativeBridge.json.encodeToString(SettingsPatchDto(selectedProfileId = profileId))
            applyMutation(NativeBridge.updateSettingsJson(rawStateJson, patch))
        }
    }

    fun setRoutingMode(mode: String) {
        viewModelScope.launch(Dispatchers.IO) {
            val patch = NativeBridge.json.encodeToString(SettingsPatchDto(routingMode = mode))
            applyMutation(NativeBridge.updateSettingsJson(rawStateJson, patch), "路由模式已更新")
        }
    }

    fun updateSettings(patch: SettingsPatchDto) {
        viewModelScope.launch(Dispatchers.IO) {
            val str = NativeBridge.json.encodeToString(patch)
            applyMutation(NativeBridge.updateSettingsJson(rawStateJson, str), "设置已保存")
        }
    }

    fun updateAndroidPrefs(prefs: AndroidPrefs) {
        viewModelScope.launch(Dispatchers.IO) {
            repo.saveAndroidPrefs(prefs)
            _androidPrefs.value = prefs
            _toastMessage.value = "Android 网络设置已保存"
        }
    }

    fun importText(rawText: String, targetGroupId: String? = null) {
        viewModelScope.launch(Dispatchers.IO) {
            val gid = targetGroupId ?: _viewState.value.activeGroupId ?: ""
            val respJson = NativeBridge.importTextJson(rawStateJson, gid, rawText)
            val resp = NativeBridge.json.decodeFromString<StateMutationResponse>(respJson)
            if (!resp.ok) {
                _toastMessage.value = resp.error ?: "导入失败"
            } else {
                applyRawState(resp.stateJson, persist = true)
                val warnNote = if (resp.warnings.isNotEmpty()) "（跳过 ${resp.warnings.size} 条无效行）" else ""
                _toastMessage.value = "已导入 ${resp.importedCount} 个节点$warnNote"
            }
        }
    }

    fun saveGroup(form: GroupFormDto, fetchImmediately: Boolean = false, viaProxy: Boolean = false) {
        viewModelScope.launch(Dispatchers.IO) {
            if (form.id != null && isCoreLocked()) {
                val existing = _viewState.value.groups.firstOrNull { it.id == form.id }
                if (existing != null && existing.core != form.core) {
                    _toastMessage.value = "VPN 运行中无法修改分组内核，请先断开"
                    return@launch
                }
            }
            val respJson = NativeBridge.upsertGroupJson(rawStateJson, NativeBridge.json.encodeToString(form))
            val resp = NativeBridge.json.decodeFromString<StateMutationResponse>(respJson)
            if (!resp.ok) {
                _toastMessage.value = resp.error ?: "保存分组失败"
                return@launch
            }
            applyRawState(resp.stateJson, persist = true)
            val gid = resp.groupId
            if (fetchImmediately && !gid.isNullOrBlank()) {
                updateSubscription(gid, viaProxy)
            } else {
                _toastMessage.value = "分组已保存"
            }
        }
    }

    fun deleteGroup(groupId: String) {
        viewModelScope.launch(Dispatchers.IO) {
            applyMutation(NativeBridge.deleteGroupJson(rawStateJson, groupId), "分组已删除")
        }
    }

    fun updateSubscription(groupId: String, viaProxy: Boolean = false) {
        val group = _viewState.value.groups.firstOrNull { it.id == groupId }
        val url = group?.subscriptionUrl
        if (url.isNullOrBlank()) {
            _toastMessage.value = "当前分组未配置订阅链接"
            return
        }
        viewModelScope.launch {
            _busyMessage.value = "正在拉取订阅..."
            try {
                val proxyPort = if (viaProxy && _vpnStatus.value.state == VpnRunState.RUNNING) {
                    _vpnStatus.value.socksPort
                } else {
                    null
                }
                val fetched = repo.fetchSubscription(url, group.userAgent, proxyPort)
                withContext(Dispatchers.IO) {
                    val respJson = NativeBridge.applySubscriptionJson(
                        rawStateJson,
                        groupId,
                        fetched.body,
                        fetched.userinfoHeader,
                    )
                    val resp = NativeBridge.json.decodeFromString<StateMutationResponse>(respJson)
                    if (!resp.ok) {
                        _toastMessage.value = resp.error ?: "订阅解析失败"
                    } else {
                        applyRawState(resp.stateJson, persist = true)
                        _toastMessage.value = "订阅更新完成，共 ${resp.importedCount} 个节点"
                    }
                }
            } catch (e: Exception) {
                _toastMessage.value = "拉取订阅失败: ${e.message}"
            } finally {
                _busyMessage.value = null
            }
        }
    }

    fun saveNode(form: NodeFormDto) {
        viewModelScope.launch(Dispatchers.IO) {
            val respJson = NativeBridge.upsertNodeJson(rawStateJson, NativeBridge.json.encodeToString(form))
            applyMutation(respJson, "节点已保存")
        }
    }

    fun saveChain(form: ChainFormDto) {
        viewModelScope.launch(Dispatchers.IO) {
            val respJson = NativeBridge.upsertChainJson(rawStateJson, NativeBridge.json.encodeToString(form))
            applyMutation(respJson, "链式代理已保存")
        }
    }

    fun deleteProfile(profileId: String) {
        viewModelScope.launch(Dispatchers.IO) {
            applyMutation(NativeBridge.deleteProfileJson(rawStateJson, profileId), "节点已删除")
        }
    }

    fun testActiveGroupLatency() {
        val activeGid = _viewState.value.activeGroupId ?: return
        val targets = _viewState.value.profiles
            .filter { it.groupId == activeGid && !it.isChain && !it.server.isNullOrBlank() && (it.serverPort ?: 0) > 0 }
            .map { Triple(it.id, it.server!!, it.serverPort!!) }
        if (targets.isEmpty()) {
            _toastMessage.value = "当前分组没有可测速的节点"
            return
        }
        viewModelScope.launch {
            _busyMessage.value = "正在并发测速 (${targets.size} 个节点)..."
            try {
                val results = repo.batchTcpPing(targets)
                withContext(Dispatchers.IO) {
                    val mapJson = NativeBridge.json.encodeToString(results)
                    applyMutation(NativeBridge.updateLatenciesJson(rawStateJson, mapJson))
                    val okCount = results.values.count { it > 0 }
                    _toastMessage.value = "测速完成：$okCount / ${results.size} 可达"
                }
            } finally {
                _busyMessage.value = null
            }
        }
    }

    fun startVpn(profileId: String? = null) {
        val targetId = profileId ?: _viewState.value.selectedProfileId
        if (targetId.isNullOrBlank()) {
            _toastMessage.value = "请先选择一个节点"
            return
        }
        if (!bound || serviceMessenger == null) {
            bindVpnService()
        }
        val ctx = getApplication<Application>()
        val intent = Intent(ctx, ImoVpnService::class.java).apply {
            action = VpnIpc.ACTION_START
            putExtra(VpnIpc.EXTRA_PROFILE_ID, targetId)
        }
        ContextCompat.startForegroundService(ctx, intent)
    }

    fun stopVpn() {
        val ctx = getApplication<Application>()
        val sentViaBinder = sendToService(VpnIpc.MSG_STOP_VPN)
        // Always also send explicit broadcast so stop succeeds even if Binder died during Doze
        ctx.sendBroadcast(Intent(VpnIpc.ACTION_BROADCAST_STOP).setPackage(ctx.packageName))
        if (!sentViaBinder) {
            try {
                ctx.startService(
                    Intent(ctx, ImoVpnService::class.java).apply {
                        action = VpnIpc.ACTION_STOP
                    }
                )
            } catch (_: Exception) {
            }
        }
        // Optimistically show stopped if the :vpn process was already dead
        _vpnStatus.value = VpnStatusSnapshot(state = VpnRunState.STOPPED)
    }

    fun clearLogs() {
        sendToService(VpnIpc.MSG_CLEAR_LOGS)
        _logsText.value = ""
    }

    fun exportStateJson(): String = rawStateJson

    fun importStateJson(jsonStr: String) {
        viewModelScope.launch(Dispatchers.IO) {
            val viewStr = NativeBridge.viewStateJson(jsonStr)
            val resp = NativeBridge.json.decodeFromString<ViewStateResponse>(viewStr)
            if (!resp.ok) {
                _toastMessage.value = "无效的 state.json: ${resp.error}"
            } else {
                rawStateJson = resp.stateJson
                repo.saveRawState(resp.stateJson)
                _viewState.value = resp
                _toastMessage.value = "已导入配置（共 ${resp.profiles.size} 个节点）"
            }
        }
    }
}
