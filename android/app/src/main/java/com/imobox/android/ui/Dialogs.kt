package com.imobox.android.ui

import android.content.pm.ApplicationInfo
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.imobox.android.bridge.ChainFormDto
import com.imobox.android.bridge.GroupDto
import com.imobox.android.bridge.GroupFormDto
import com.imobox.android.bridge.NodeFormDto
import com.imobox.android.bridge.ProfileDto
import com.imobox.android.data.AndroidPrefs
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

data class GroupEditorState(
    val id: String? = null,
    val title: String = "新建分组",
    val name: String = "新分组",
    val core: String = "sing-box",
    val subscriptionUrl: String = "",
    val userAgent: String = "",
) {
    companion object {
        fun newGroup() = GroupEditorState()
        fun newSubscription() = GroupEditorState(title = "URL 订阅导入", name = "订阅分组")
        fun fromGroup(g: GroupDto) = GroupEditorState(
            id = g.id,
            title = "编辑分组与订阅",
            name = g.name,
            core = g.core,
            subscriptionUrl = g.subscriptionUrl ?: "",
            userAgent = g.userAgent ?: "",
        )
    }
}

data class ChainEditorState(
    val id: String? = null,
    val groupId: String,
    val name: String,
    val hops: List<String> = emptyList(),
)

@Composable
fun PasteImportDialog(
    onDismiss: () -> Unit,
    onImport: (String) -> Unit,
) {
    var text by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("粘贴导入节点") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    "支持 vless / vmess / trojan / ss / hy2 / tuic / socks / http 分享链接、Base64 订阅、Clash YAML 或原版 JSON",
                    style = MaterialTheme.typography.bodySmall,
                )
                OutlinedTextField(
                    value = text,
                    onValueChange = { text = it },
                    placeholder = { Text("在此粘贴节点链接或配置内容...") },
                    minLines = 5,
                    maxLines = 10,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { onImport(text) }, enabled = text.isNotBlank()) {
                Text("解析并导入")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("取消") }
        },
    )
}

@Composable
fun GroupEditorDialog(
    initial: GroupEditorState,
    coreLocked: Boolean,
    canDelete: Boolean,
    onDismiss: () -> Unit,
    onSave: (GroupFormDto, Boolean, Boolean) -> Unit,
    onDelete: (String) -> Unit,
) {
    var name by remember { mutableStateOf(initial.name) }
    var core by remember { mutableStateOf(initial.core) }
    var subUrl by remember { mutableStateOf(initial.subscriptionUrl) }
    var ua by remember { mutableStateOf(initial.userAgent) }
    var viaProxy by remember { mutableStateOf(false) }

    val lockCore = coreLocked && initial.id != null

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(initial.title) },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("分组名称") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Text("分组内核", style = MaterialTheme.typography.labelLarge)
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier.clickable(enabled = !lockCore) { core = "sing-box" },
                    ) {
                        RadioButton(selected = core == "sing-box", onClick = { if (!lockCore) core = "sing-box" }, enabled = !lockCore)
                        Text("sing-box")
                    }
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier.clickable(enabled = !lockCore) { core = "xray" },
                    ) {
                        RadioButton(selected = core == "xray", onClick = { if (!lockCore) core = "xray" }, enabled = !lockCore)
                        Text("Xray")
                    }
                }
                if (lockCore) {
                    Text("VPN 运行中，断开后可修改内核", style = MaterialTheme.typography.bodySmall, color = ImoColors.Amber)
                }
                OutlinedTextField(
                    value = subUrl,
                    onValueChange = { subUrl = it },
                    label = { Text("订阅链接（可选）") },
                    placeholder = { Text("https://...") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = ua,
                    onValueChange = { ua = it },
                    label = { Text("自定义 UA（可选）") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                if (subUrl.isNotBlank()) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = viaProxy, onCheckedChange = { viaProxy = it })
                        Text("拉取订阅时走当前本地代理")
                    }
                }
                if (canDelete && initial.id != null) {
                    TextButton(onClick = { onDelete(initial.id) }) {
                        Text("删除此分组", color = ImoColors.Red)
                    }
                }
            }
        },
        confirmButton = {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                if (subUrl.isNotBlank()) {
                    TextButton(
                        enabled = name.isNotBlank(),
                        onClick = {
                            onSave(
                                GroupFormDto(initial.id, name.trim(), core, subUrl.trim(), ua.trim()),
                                true,
                                viaProxy,
                            )
                        },
                    ) { Text("保存并拉取") }
                }
                TextButton(
                    enabled = name.isNotBlank(),
                    onClick = {
                        onSave(
                            GroupFormDto(initial.id, name.trim(), core, subUrl.trim(), ua.trim()),
                            false,
                            viaProxy,
                        )
                    },
                ) { Text("保存") }
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("取消") }
        },
    )
}

@Composable
fun NodeEditorDialog(
    initial: NodeFormDto,
    onDismiss: () -> Unit,
    onSave: (NodeFormDto) -> Unit,
) {
    var name by remember { mutableStateOf(initial.name) }
    var protocol by remember { mutableStateOf(initial.protocol) }
    var server by remember { mutableStateOf(initial.server) }
    var portStr by remember { mutableStateOf(initial.serverPort.toString()) }
    var cred by remember { mutableStateOf(initial.uuidOrPassword) }
    var method by remember { mutableStateOf(initial.methodOrSecurity) }
    var flow by remember { mutableStateOf(initial.flow) }
    var username by remember { mutableStateOf(initial.username) }
    var obfs by remember { mutableStateOf(initial.obfs) }
    var obfsPw by remember { mutableStateOf(initial.obfsPassword) }
    var transport by remember { mutableStateOf(initial.transport) }
    var path by remember { mutableStateOf(initial.path) }
    var host by remember { mutableStateOf(initial.host) }
    var serviceName by remember { mutableStateOf(initial.serviceName) }
    var xhttpMode by remember { mutableStateOf(initial.xhttpMode) }
    var tls by remember { mutableStateOf(initial.tls) }
    var sni by remember { mutableStateOf(initial.sni) }
    var fp by remember { mutableStateOf(initial.fingerprint) }
    var pbk by remember { mutableStateOf(initial.publicKey) }
    var sid by remember { mutableStateOf(initial.shortId) }
    var alpn by remember { mutableStateOf(initial.alpn) }
    var insecure by remember { mutableStateOf(initial.insecure) }

    var showProtoMenu by remember { mutableStateOf(false) }
    var showTransMenu by remember { mutableStateOf(false) }
    var showTlsMenu by remember { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (initial.id == null) "新建节点" else "编辑节点") },
        text = {
            Column(
                modifier = Modifier
                    .heightIn(max = 460.dp)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedTextField(value = name, onValueChange = { name = it }, label = { Text("节点名称") }, singleLine = true, modifier = Modifier.fillMaxWidth())

                Box {
                    OutlinedButton(onClick = { showProtoMenu = true }, modifier = Modifier.fillMaxWidth()) {
                        Text("协议: ${protocol.uppercase()}", modifier = Modifier.weight(1f))
                        Icon(Icons.Default.ArrowDropDown, null)
                    }
                    DropdownMenu(expanded = showProtoMenu, onDismissRequest = { showProtoMenu = false }) {
                        listOf("vless", "vmess", "trojan", "shadowsocks", "hysteria2", "tuic", "socks", "http").forEach { p ->
                            DropdownMenuItem(text = { Text(p.uppercase()) }, onClick = { protocol = p; showProtoMenu = false })
                        }
                    }
                }

                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(value = server, onValueChange = { server = it }, label = { Text("服务器地址") }, singleLine = true, modifier = Modifier.weight(2f))
                    OutlinedTextField(value = portStr, onValueChange = { portStr = it.filter(Char::isDigit) }, label = { Text("端口") }, singleLine = true, modifier = Modifier.weight(1f))
                }

                if (protocol in listOf("tuic", "socks", "http")) {
                    OutlinedTextField(
                        value = username,
                        onValueChange = { username = it },
                        label = { Text(if (protocol == "tuic") "UUID" else "用户名（可选）") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }

                OutlinedTextField(
                    value = cred,
                    onValueChange = { cred = it },
                    label = { Text(if (protocol in listOf("vless", "vmess")) "UUID" else "密码") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )

                if (protocol in listOf("shadowsocks", "vmess")) {
                    OutlinedTextField(
                        value = method,
                        onValueChange = { method = it },
                        label = { Text("加密方式") },
                        placeholder = { Text(if (protocol == "shadowsocks") "2022-blake3-aes-128-gcm" else "auto") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }

                if (protocol == "vless") {
                    OutlinedTextField(
                        value = flow,
                        onValueChange = { flow = it },
                        label = { Text("Flow（可选，如 xtls-rprx-vision）") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }

                if (protocol == "hysteria2") {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedTextField(value = obfs, onValueChange = { obfs = it }, label = { Text("Obfs") }, placeholder = { Text("salamander") }, singleLine = true, modifier = Modifier.weight(1f))
                        OutlinedTextField(value = obfsPw, onValueChange = { obfsPw = it }, label = { Text("Obfs 密码") }, singleLine = true, modifier = Modifier.weight(1f))
                    }
                }

                if (protocol in listOf("vless", "vmess", "trojan")) {
                    Box {
                        OutlinedButton(onClick = { showTransMenu = true }, modifier = Modifier.fillMaxWidth()) {
                            Text("传输层: ${transport.uppercase()}", modifier = Modifier.weight(1f))
                            Icon(Icons.Default.ArrowDropDown, null)
                        }
                        DropdownMenu(expanded = showTransMenu, onDismissRequest = { showTransMenu = false }) {
                            listOf("tcp", "ws", "grpc", "httpupgrade", "xhttp", "http").forEach { t ->
                                DropdownMenuItem(text = { Text(t.uppercase()) }, onClick = { transport = t; showTransMenu = false })
                            }
                        }
                    }

                    if (transport in listOf("ws", "httpupgrade", "xhttp", "http")) {
                        OutlinedTextField(value = path, onValueChange = { path = it }, label = { Text("Path") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                        OutlinedTextField(value = host, onValueChange = { host = it }, label = { Text("Host（可选）") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    }
                    if (transport == "xhttp") {
                        OutlinedTextField(value = xhttpMode, onValueChange = { xhttpMode = it }, label = { Text("XHTTP Mode (auto/packet-up/stream-up)") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    }
                    if (transport == "grpc") {
                        OutlinedTextField(value = serviceName, onValueChange = { serviceName = it }, label = { Text("gRPC serviceName") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    }
                }

                Box {
                    OutlinedButton(onClick = { showTlsMenu = true }, modifier = Modifier.fillMaxWidth()) {
                        Text("TLS 安全: ${tls.uppercase()}", modifier = Modifier.weight(1f))
                        Icon(Icons.Default.ArrowDropDown, null)
                    }
                    DropdownMenu(expanded = showTlsMenu, onDismissRequest = { showTlsMenu = false }) {
                        listOf("none", "tls", "reality").forEach { sec ->
                            DropdownMenuItem(text = { Text(sec.uppercase()) }, onClick = { tls = sec; showTlsMenu = false })
                        }
                    }
                }

                if (tls == "tls" || tls == "reality") {
                    OutlinedTextField(value = sni, onValueChange = { sni = it }, label = { Text("SNI / ServerName") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    OutlinedTextField(value = fp, onValueChange = { fp = it }, label = { Text("uTLS 指纹（如 chrome）") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                }
                if (tls == "reality") {
                    OutlinedTextField(value = pbk, onValueChange = { pbk = it }, label = { Text("Reality PublicKey") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    OutlinedTextField(value = sid, onValueChange = { sid = it }, label = { Text("Reality ShortId") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                }
                if (tls == "tls") {
                    OutlinedTextField(value = alpn, onValueChange = { alpn = it }, label = { Text("ALPN（逗号分隔，如 h2,http/1.1）") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween, modifier = Modifier.fillMaxWidth()) {
                        Text("允许跳过证书校验 (insecure)")
                        Switch(checked = insecure, onCheckedChange = { insecure = it })
                    }
                }
            }
        },
        confirmButton = {
            TextButton(
                enabled = name.isNotBlank() && server.isNotBlank() && (portStr.toIntOrNull() ?: 0) in 1..65535,
                onClick = {
                    onSave(
                        initial.copy(
                            name = name.trim(),
                            protocol = protocol,
                            server = server.trim(),
                            serverPort = portStr.toIntOrNull() ?: 443,
                            uuidOrPassword = cred.trim(),
                            methodOrSecurity = method.trim(),
                            flow = flow.trim(),
                            username = username.trim(),
                            obfs = obfs.trim(),
                            obfsPassword = obfsPw.trim(),
                            transport = transport,
                            path = path.trim(),
                            host = host.trim(),
                            serviceName = serviceName.trim(),
                            xhttpMode = xhttpMode.trim(),
                            tls = tls,
                            sni = sni.trim(),
                            fingerprint = fp.trim(),
                            publicKey = pbk.trim(),
                            shortId = sid.trim(),
                            alpn = alpn.trim(),
                            insecure = insecure,
                        )
                    )
                },
            ) { Text("保存") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("取消") }
        },
    )
}

@Composable
fun ChainEditorDialog(
    initial: ChainEditorState,
    allProfiles: List<ProfileDto>,
    onDismiss: () -> Unit,
    onSave: (ChainFormDto) -> Unit,
) {
    var name by remember { mutableStateOf(initial.name) }
    val selectedHops = remember { mutableStateListOf<String>().apply { addAll(initial.hops) } }
    val candidates = remember(allProfiles, initial.id) {
        allProfiles.filter { !it.isChain && it.id != initial.id }
    }
    var showPicker by remember { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (initial.id == null) "新建链式代理" else "编辑链式代理") },
        text = {
            Column(
                modifier = Modifier
                    .heightIn(max = 420.dp)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    "流量按顺序流经：前置跳 (第1跳) → ... → 落地跳 (最后1跳)。支持 sing-box 与 Xray 跨核自动桥接。",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("链式代理名称") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )

                selectedHops.forEachIndexed { idx, hopId ->
                    val p = allProfiles.firstOrNull { it.id == hopId }
                    val roleLabel = when (idx) {
                        0 -> "前置"
                        selectedHops.lastIndex -> "落地"
                        else -> "中转${idx}"
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = "${idx + 1}. [$roleLabel] ${p?.name ?: hopId} (${p?.resolvedCore ?: "?"})",
                            modifier = Modifier.weight(1f),
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        IconButton(onClick = { selectedHops.removeAt(idx) }) {
                            Icon(Icons.Default.Delete, contentDescription = "移除")
                        }
                    }
                }

                Box {
                    OutlinedButton(
                        onClick = { showPicker = true },
                        enabled = candidates.isNotEmpty(),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(if (candidates.isEmpty()) "请先导入至少 2 个普通节点" else "+ 添加一跳节点")
                    }
                    DropdownMenu(expanded = showPicker, onDismissRequest = { showPicker = false }) {
                        candidates.forEach { c ->
                            DropdownMenuItem(
                                text = { Text("${c.name} [${c.typeLabel} · ${c.resolvedCore}]") },
                                onClick = {
                                    selectedHops.add(c.id)
                                    showPicker = false
                                },
                            )
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(
                enabled = name.isNotBlank() && selectedHops.size >= 2,
                onClick = {
                    onSave(
                        ChainFormDto(
                            id = initial.id,
                            groupId = initial.groupId,
                            name = name.trim(),
                            hops = selectedHops.toList(),
                        )
                    )
                },
            ) { Text("保存链式代理") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("取消") }
        },
    )
}

private data class InstalledAppItem(
    val packageName: String,
    val label: String,
    val isSystem: Boolean,
)

@Composable
fun PerAppProxyDialog(
    initial: AndroidPrefs,
    onDismiss: () -> Unit,
    onSave: (AndroidPrefs) -> Unit,
) {
    val context = LocalContext.current
    var mode by remember { mutableStateOf(initial.perAppMode) }
    var selected by remember { mutableStateOf(initial.perAppPackages) }
    var query by remember { mutableStateOf("") }
    var showSystemApps by remember { mutableStateOf(false) }
    var apps by remember { mutableStateOf<List<InstalledAppItem>>(emptyList()) }

    LaunchedEffect(Unit) {
        apps = withContext(Dispatchers.IO) {
            val pm = context.packageManager
            pm.getInstalledApplications(0)
                .filter { it.packageName != context.packageName }
                .map { info ->
                    val isSys = (info.flags and ApplicationInfo.FLAG_SYSTEM) != 0
                    val label = pm.getApplicationLabel(info)?.toString() ?: info.packageName
                    InstalledAppItem(info.packageName, label, isSys)
                }
                .sortedWith(compareBy<InstalledAppItem>({ it.isSystem }, { it.label.lowercase() }))
        }
    }

    val filtered = remember(apps, query, showSystemApps, selected) {
        val q = query.trim().lowercase()
        apps.filter { app ->
            (showSystemApps || !app.isSystem || app.packageName in selected) && (
                q.isEmpty() ||
                    app.label.lowercase().contains(q) ||
                    app.packageName.lowercase().contains(q)
            )
        }
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("分应用代理") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    FilterChip(selected = mode == "all", onClick = { mode = "all" }, label = { Text("全部代理") })
                    FilterChip(selected = mode == "bypass", onClick = { mode = "bypass" }, label = { Text("绕过所选") })
                    FilterChip(selected = mode == "only", onClick = { mode = "only" }, label = { Text("仅代理所选") })
                }

                if (mode != "all") {
                    if (mode == "only") {
                        Text(
                            "提示：使用 Google Play 下载/更新时，请勾选下方「显示系统应用」并同时选中「下载管理程序」与「Google Play 服务」。",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    OutlinedTextField(
                        value = query,
                        onValueChange = { query = it },
                        placeholder = { Text("搜索应用名称或包名...") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = showSystemApps, onCheckedChange = { showSystemApps = it })
                        Text("显示系统应用（已选 ${selected.size} 个）", style = MaterialTheme.typography.bodySmall)
                    }
                    LazyColumn(modifier = Modifier.height(260.dp).fillMaxWidth()) {
                        items(filtered, key = { it.packageName }) { app ->
                            val checked = app.packageName in selected
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable {
                                        selected = if (checked) selected - app.packageName else selected + app.packageName
                                    }
                                    .padding(vertical = 4.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Checkbox(
                                    checked = checked,
                                    onCheckedChange = { c ->
                                        selected = if (c) selected + app.packageName else selected - app.packageName
                                    },
                                )
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(app.label, fontWeight = FontWeight.Medium, style = MaterialTheme.typography.bodyMedium)
                                    Text(app.packageName, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                            }
                        }
                    }
                } else {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "所有已安装应用流量均会进入 imoBox VPN 隧道（已自动排除 imoBox 自身以防止回环）。",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(onClick = { onSave(initial.copy(perAppMode = mode, perAppPackages = selected)) }) {
                Text("保存")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("取消") }
        },
    )
}
