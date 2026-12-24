package com.imobox.android.ui

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.compose.ui.platform.LocalContext
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.imobox.android.BuildConfig
import com.imobox.android.bridge.SettingsPatchDto
import com.imobox.android.bridge.ViewStateResponse
import com.imobox.android.data.AndroidPrefs

private val REMOTE_DNS_PRESETS = listOf(
    "Cloudflare DoH (1.1.1.1 · 推荐)" to "https://1.1.1.1/dns-query",
    "Cloudflare DoH 备用 (1.0.0.1)" to "https://1.0.0.1/dns-query",
    "Google DoH (8.8.8.8 · ECS)" to "https://8.8.8.8/dns-query",
    "Google DoH 备用 (8.8.4.4 · ECS)" to "https://8.8.4.4/dns-query",
    "Quad9 DoH (9.9.9.9 · 安全过滤)" to "https://9.9.9.9/dns-query",
)

private val DIRECT_DNS_PRESETS = listOf(
    "阿里 DNS (223.5.5.5 · 推荐)" to "223.5.5.5",
    "腾讯 DNSPod (119.29.29.29)" to "119.29.29.29",
    "阿里 DoH (223.5.5.5)" to "https://223.5.5.5/dns-query",
    "腾讯 DoH (1.12.12.12)" to "https://1.12.12.12/dns-query",
)

@Composable
fun SettingsScreen(
    viewState: ViewStateResponse,
    androidPrefs: AndroidPrefs,
    coreLocked: Boolean,
    vm: MainViewModel,
    onRequestExportState: () -> Unit,
    onRequestImportState: () -> Unit,
) {
    val context = LocalContext.current
    val s = viewState.settings
    var mixedPort by remember { mutableStateOf(s.mixedPort.toString()) }
    var tunMtu by remember { mutableStateOf(s.tunMtu.toString()) }
    var allowLan by remember { mutableStateOf(s.allowLan) }
    var dnsRemote by remember { mutableStateOf(s.dnsRemote) }
    var dnsDirect by remember { mutableStateOf(s.dnsDirect) }
    var logLevel by remember { mutableStateOf(s.logLevel) }

    var showRemoteMenu by remember { mutableStateOf(false) }
    var showDirectMenu by remember { mutableStateOf(false) }
    var showLogMenu by remember { mutableStateOf(false) }
    var showPerAppDialog by remember { mutableStateOf(false) }

    LaunchedEffect(s) {
        mixedPort = s.mixedPort.toString()
        tunMtu = s.tunMtu.toString()
        allowLan = s.allowLan
        dnsRemote = s.dnsRemote
        dnsDirect = s.dnsDirect
        logLevel = s.logLevel
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // AI Agent Proxy Optimization Section
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("AI Agent 代理优化", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text("Gemini & Antigravity 专项规则", style = MaterialTheme.typography.bodyMedium)
                        Text(
                            "强制 Gemini / AI Studio / Antigravity（含 Google Code Assist 后端）域名走代理与远程 DNS，拦截其 QUIC 以稳定 gRPC/SSE 长连接",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Switch(
                        checked = s.aiAgentOptimize,
                        onCheckedChange = { vm.updateSettings(SettingsPatchDto(aiAgentOptimize = it)) },
                    )
                }
            }
        }

        // DNS Section
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("DNS 设置", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                Text(
                    "远程 DNS 优先推荐 IP 形式 DoH（免 bootstrap 域名解析依赖，稳定走代理隧道）",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )

                val remoteLabel = REMOTE_DNS_PRESETS.firstOrNull { it.second == dnsRemote.trim() }?.first ?: "自定义"
                Box {
                    OutlinedButton(onClick = { showRemoteMenu = true }, modifier = Modifier.fillMaxWidth()) {
                        Text("远程 DNS 预设: $remoteLabel", modifier = Modifier.weight(1f))
                        Icon(Icons.Default.ArrowDropDown, null)
                    }
                    DropdownMenu(expanded = showRemoteMenu, onDismissRequest = { showRemoteMenu = false }) {
                        REMOTE_DNS_PRESETS.forEach { (label, value) ->
                            DropdownMenuItem(
                                text = { Text(label) },
                                onClick = {
                                    dnsRemote = value
                                    showRemoteMenu = false
                                },
                            )
                        }
                    }
                }
                OutlinedTextField(
                    value = dnsRemote,
                    onValueChange = { dnsRemote = it },
                    label = { Text("远程 DNS 地址") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )

                val directLabel = DIRECT_DNS_PRESETS.firstOrNull { it.second == dnsDirect.trim() }?.first ?: "自定义"
                Box {
                    OutlinedButton(onClick = { showDirectMenu = true }, modifier = Modifier.fillMaxWidth()) {
                        Text("直连 DNS 预设: $directLabel", modifier = Modifier.weight(1f))
                        Icon(Icons.Default.ArrowDropDown, null)
                    }
                    DropdownMenu(expanded = showDirectMenu, onDismissRequest = { showDirectMenu = false }) {
                        DIRECT_DNS_PRESETS.forEach { (label, value) ->
                            DropdownMenuItem(
                                text = { Text(label) },
                                onClick = {
                                    dnsDirect = value
                                    showDirectMenu = false
                                },
                            )
                        }
                    }
                }
                OutlinedTextField(
                    value = dnsDirect,
                    onValueChange = { dnsDirect = it },
                    label = { Text("直连 DNS 地址") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }

        // Network & TUN Section
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("VPN 与本地端口", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                    OutlinedTextField(
                        value = mixedPort,
                        onValueChange = { mixedPort = it.filter(Char::isDigit) },
                        label = { Text("本地端口") },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedTextField(
                        value = tunMtu,
                        onValueChange = { tunMtu = it.filter(Char::isDigit) },
                        label = { Text("TUN MTU") },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text("允许局域网连接 (0.0.0.0)", style = MaterialTheme.typography.bodyMedium)
                        Text(
                            "开启后同一 Wi-Fi 下其他设备可共用本机代理端口",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Switch(checked = allowLan, onCheckedChange = { allowLan = it })
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text("启用 IPv6 隧道", style = MaterialTheme.typography.bodyMedium)
                        Text(
                            "同时接管 IPv6 路由以防止 IPv6 流量泄漏",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Switch(
                        checked = androidPrefs.ipv6Enabled,
                        onCheckedChange = { vm.updateAndroidPrefs(androidPrefs.copy(ipv6Enabled = it)) },
                    )
                }

                Box {
                    OutlinedButton(onClick = { showLogMenu = true }, modifier = Modifier.fillMaxWidth()) {
                        Text("内核日志等级: $logLevel", modifier = Modifier.weight(1f))
                        Icon(Icons.Default.ArrowDropDown, null)
                    }
                    DropdownMenu(expanded = showLogMenu, onDismissRequest = { showLogMenu = false }) {
                        listOf("error", "warning", "info", "debug").forEach { lvl ->
                            DropdownMenuItem(
                                text = { Text(lvl) },
                                onClick = {
                                    logLevel = lvl
                                    showLogMenu = false
                                },
                            )
                        }
                    }
                }

                Button(
                    onClick = {
                        vm.updateSettings(
                            SettingsPatchDto(
                                mixedPort = mixedPort.toIntOrNull(),
                                tunMtu = tunMtu.toIntOrNull(),
                                allowLan = allowLan,
                                dnsRemote = dnsRemote.trim(),
                                dnsDirect = dnsDirect.trim(),
                                logLevel = logLevel,
                            )
                        )
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text("保存网络与 DNS 设置")
                }
            }
        }

        // Per-App Proxy
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("分应用代理", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                val summary = when (androidPrefs.perAppMode) {
                    "bypass" -> "绕过模式：已排除 ${androidPrefs.perAppPackages.size} 个应用"
                    "only" -> "仅代理模式：已选中 ${androidPrefs.perAppPackages.size} 个应用"
                    else -> "全局代理所有应用（已自动排除 imoBox 自身防回环）"
                }
                Text(summary, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                OutlinedButton(
                    onClick = { showPerAppDialog = true },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text("配置分应用代理规则")
                }
            }
        }

        // Cross-platform state.json backup/restore
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("跨端配置互通 (state.json)", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                Text(
                    "与 Windows 桌面版 imoBox 共用同一套 Rust 数据模型，可直接导入/导出完整分组、节点与链式代理",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                    OutlinedButton(onClick = onRequestExportState, modifier = Modifier.weight(1f)) {
                        Text("导出配置")
                    }
                    OutlinedButton(onClick = onRequestImportState, modifier = Modifier.weight(1f)) {
                        Text("导入配置")
                    }
                }
            }
        }

        // Built-in Core Info
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("内核与运行环境", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                if (coreLocked) {
                    Text(
                        "VPN 运行中，已锁定内核变更（断开后可切换分组内核）",
                        style = MaterialTheme.typography.bodySmall,
                        color = ImoColors.Amber,
                    )
                }
                HorizontalDivider(modifier = Modifier.padding(vertical = 4.dp))
                Text("imoBox Android v${BuildConfig.VERSION_NAME} (arm64-v8a · 16KB 对齐)", style = MaterialTheme.typography.bodySmall)
                Text("内置官方内核：sing-box v1.14.5 · Xray-core v26.11.9", style = MaterialTheme.typography.bodySmall)
                Text("TUN 引擎：hev-socks5-tunnel (独立 :vpn 进程 · specialUse)", style = MaterialTheme.typography.bodySmall)
                Text("当前系统：Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})", style = MaterialTheme.typography.bodySmall)
                Spacer(Modifier.height(6.dp))
                OutlinedButton(
                    onClick = {
                        try {
                            val intent = Intent(
                                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                                Uri.fromParts("package", context.packageName, null),
                            )
                            context.startActivity(intent)
                        } catch (_: Exception) {
                        }
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text("系统应用详情（省电无限制 / 自启动保活）")
                }
            }
        }

        Spacer(Modifier.height(16.dp))
    }

    if (showPerAppDialog) {
        PerAppProxyDialog(
            initial = androidPrefs,
            onDismiss = { showPerAppDialog = false },
            onSave = { updated ->
                showPerAppDialog = false
                vm.updateAndroidPrefs(updated)
            },
        )
    }
}
