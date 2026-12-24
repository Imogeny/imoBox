package com.imobox.android.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Dns
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Terminal
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.imobox.android.R
import com.imobox.android.vpn.VpnRunState
import com.imobox.android.vpn.VpnStatusSnapshot
import com.imobox.android.vpn.formatRate

@Composable
fun ImoBoxApp(
    vm: MainViewModel,
    onRequestConnect: (String?) -> Unit,
    onRequestExportState: () -> Unit,
    onRequestImportState: () -> Unit,
) {
    val viewState by vm.viewState.collectAsState()
    val vpnStatus by vm.vpnStatus.collectAsState()
    val logsText by vm.logsText.collectAsState()
    val androidPrefs by vm.androidPrefs.collectAsState()
    val busyMsg by vm.busyMessage.collectAsState()
    val toastMsg by vm.toastMessage.collectAsState()

    var selectedTab by rememberSaveable { mutableIntStateOf(0) }
    val snackbarHostState = remember { SnackbarHostState() }

    LaunchedEffect(toastMsg) {
        val m = toastMsg
        if (!m.isNullOrBlank()) {
            snackbarHostState.showSnackbar(m)
            vm.consumeToast()
        }
    }

    val tabs = listOf(
        Triple("节点", Icons.Default.Dns, 0),
        Triple("日志", Icons.Default.Terminal, 1),
        Triple("设置", Icons.Default.Settings, 2),
    )

    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val isLargeScreen = maxWidth >= 600.dp

        Scaffold(
            snackbarHost = { SnackbarHost(snackbarHostState) },
            bottomBar = {
                if (!isLargeScreen) {
                    NavigationBar {
                        tabs.forEach { (label, icon, idx) ->
                            NavigationBarItem(
                                selected = selectedTab == idx,
                                onClick = { selectedTab = idx },
                                icon = {
                                    androidx.compose.material3.Icon(
                                        imageVector = icon,
                                        contentDescription = label,
                                    )
                                },
                                label = { Text(label) },
                            )
                        }
                    }
                }
            },
        ) { innerPadding ->
            Row(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(innerPadding)
            ) {
                if (isLargeScreen) {
                    NavigationRail(
                        modifier = Modifier.fillMaxHeight(),
                        header = {
                            Image(
                                painter = painterResource(R.drawable.ic_fish_off),
                                contentDescription = "imoBox",
                                modifier = Modifier
                                    .padding(top = 12.dp, bottom = 8.dp)
                                    .size(38.dp),
                            )
                        },
                    ) {
                        tabs.forEach { (label, icon, idx) ->
                            NavigationRailItem(
                                selected = selectedTab == idx,
                                onClick = { selectedTab = idx },
                                icon = {
                                    androidx.compose.material3.Icon(
                                        imageVector = icon,
                                        contentDescription = label,
                                    )
                                },
                                label = { Text(label) },
                            )
                        }
                    }
                }

                Column(modifier = Modifier.weight(1f).fillMaxHeight()) {
                    if (busyMsg != null) {
                        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                        Surface(color = MaterialTheme.colorScheme.primaryContainer) {
                            Text(
                                text = busyMsg ?: "",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onPrimaryContainer,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(horizontal = 16.dp, vertical = 6.dp),
                            )
                        }
                    }

                    val selectedProfileName = viewState.profiles
                        .firstOrNull { it.id == viewState.selectedProfileId }
                        ?.name
                    VpnBannerBar(
                        status = vpnStatus,
                        selectedProfileName = selectedProfileName,
                    )

                    Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                        when (selectedTab) {
                            0 -> NodesScreen(
                                viewState = viewState,
                                vpnStatus = vpnStatus,
                                vm = vm,
                                onRequestConnect = onRequestConnect,
                            )
                            1 -> LogsScreen(
                                logsText = logsText,
                                onClear = { vm.clearLogs() },
                            )
                            2 -> SettingsScreen(
                                viewState = viewState,
                                androidPrefs = androidPrefs,
                                coreLocked = vm.isCoreLocked(),
                                vm = vm,
                                onRequestExportState = onRequestExportState,
                                onRequestImportState = onRequestImportState,
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun VpnBannerBar(
    status: VpnStatusSnapshot,
    selectedProfileName: String?,
) {
    // Neutral, steady top bar (no state-based color shifts; color transitions live on the centered Fish button)
    val primaryText = when (status.state) {
        VpnRunState.RUNNING -> "${status.profileName} · ${status.primaryCore}"
        VpnRunState.STARTING -> "正在连接 · ${status.profileName}..."
        VpnRunState.ERROR -> "连接失败: ${status.errorMessage ?: "请查看日志"}"
        VpnRunState.STOPPED -> if (!selectedProfileName.isNullOrBlank()) {
            "未连接 · $selectedProfileName"
        } else {
            "未连接 · 点击下方小鱼按钮启动"
        }
    }

    Surface(
        color = MaterialTheme.colorScheme.surface,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 11.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = primaryText,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (status.state == VpnRunState.RUNNING) {
                    Spacer(Modifier.height(2.dp))
                    Text(
                        text = "↑ ${formatRate(status.txRateBps)}   ↓ ${formatRate(status.rxRateBps)}   ·   SOCKS5:${status.socksPort}",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(1.dp)
            .background(MaterialTheme.colorScheme.outline.copy(alpha = 0.25f))
    )
}
