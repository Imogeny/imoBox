package com.imobox.android.ui

import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.ContentPaste
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Speed
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.imobox.android.bridge.GroupDto
import com.imobox.android.bridge.NodeFormDto
import com.imobox.android.bridge.ProfileDto
import com.imobox.android.bridge.ViewStateResponse
import com.imobox.android.vpn.VpnRunState
import com.imobox.android.vpn.VpnStatusSnapshot

@Composable
fun NodesScreen(
    viewState: ViewStateResponse,
    vpnStatus: VpnStatusSnapshot,
    vm: MainViewModel,
    onRequestConnect: (String?) -> Unit,
) {
    val context = LocalContext.current
    val activeGroup = viewState.groups.firstOrNull { it.id == viewState.activeGroupId }
        ?: viewState.groups.firstOrNull()

    var searchQuery by remember { mutableStateOf("") }
    var showGroupDropdown by remember { mutableStateOf(false) }
    var showAddMenu by remember { mutableStateOf(false) }
    var showPasteDialog by remember { mutableStateOf(false) }
    var editingGroup by remember { mutableStateOf<GroupEditorState?>(null) }
    var editingNode by remember { mutableStateOf<NodeFormDto?>(null) }
    var editingChain by remember { mutableStateOf<ChainEditorState?>(null) }

    val activeProfiles = remember(viewState.profiles, activeGroup?.id, searchQuery) {
        val q = searchQuery.trim().lowercase()
        viewState.profiles.filter { p ->
            p.groupId == activeGroup?.id && (
                q.isEmpty() ||
                    p.name.lowercase().contains(q) ||
                    p.typeLabel.lowercase().contains(q) ||
                    p.endpointDisplay.lowercase().contains(q)
            )
        }
    }

    val isRunningOrStarting =
        vpnStatus.state == VpnRunState.RUNNING || vpnStatus.state == VpnRunState.STARTING

    Box(modifier = Modifier.fillMaxSize()) {
        Column(modifier = Modifier.fillMaxSize()) {
            // Top controls: Group Selector + Core Badge + Node Config Menu
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Box(modifier = Modifier.weight(1f)) {
                    OutlinedButton(
                        onClick = { showGroupDropdown = true },
                        modifier = Modifier.fillMaxWidth(),
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                    ) {
                        Text(
                            text = activeGroup?.let { "${it.name} [${it.core}]" } ?: "默认分组",
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                        Icon(Icons.Default.ArrowDropDown, contentDescription = "选择分组")
                    }
                    DropdownMenu(
                        expanded = showGroupDropdown,
                        onDismissRequest = { showGroupDropdown = false },
                    ) {
                        viewState.groups.forEach { g ->
                            DropdownMenuItem(
                                text = { Text("${g.name} [${g.core}] (${g.profileCount})") },
                                onClick = {
                                    showGroupDropdown = false
                                    vm.selectGroup(g.id)
                                },
                            )
                        }
                        if (activeGroup != null) {
                            DropdownMenuItem(
                                text = { Text("编辑当前分组 / 订阅") },
                                leadingIcon = { Icon(Icons.Default.Edit, null) },
                                onClick = {
                                    showGroupDropdown = false
                                    editingGroup = GroupEditorState.fromGroup(activeGroup)
                                },
                            )
                        }
                        DropdownMenuItem(
                            text = { Text("新建分组") },
                            leadingIcon = { Icon(Icons.Default.Folder, null) },
                            onClick = {
                                showGroupDropdown = false
                                editingGroup = GroupEditorState.newGroup()
                            },
                        )
                    }
                }

                Box {
                    OutlinedButton(
                        onClick = { showAddMenu = true },
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                    ) {
                        Icon(Icons.Default.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("节点配置")
                    }
                    DropdownMenu(
                        expanded = showAddMenu,
                        onDismissRequest = { showAddMenu = false },
                    ) {
                        DropdownMenuItem(
                            text = { Text("从剪贴板导入") },
                            leadingIcon = { Icon(Icons.Default.ContentPaste, null) },
                            onClick = {
                                showAddMenu = false
                                val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                                val text = cm.primaryClip?.getItemAt(0)?.coerceToText(context)?.toString() ?: ""
                                if (text.isNotBlank()) {
                                    vm.importText(text)
                                } else {
                                    showPasteDialog = true
                                }
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("手动粘贴导入（URI/YAML/JSON）") },
                            leadingIcon = { Icon(Icons.Default.Edit, null) },
                            onClick = {
                                showAddMenu = false
                                showPasteDialog = true
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("URL 订阅导入") },
                            leadingIcon = { Icon(Icons.Default.Link, null) },
                            onClick = {
                                showAddMenu = false
                                editingGroup = GroupEditorState.newSubscription()
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("新建普通节点") },
                            leadingIcon = { Icon(Icons.Default.Add, null) },
                            onClick = {
                                showAddMenu = false
                                val gid = activeGroup?.id ?: ""
                                editingNode = NodeFormDto(groupId = gid, name = "新节点")
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("新建链式代理（多跳/跨核）") },
                            leadingIcon = { Icon(Icons.Default.Link, null) },
                            onClick = {
                                showAddMenu = false
                                val gid = activeGroup?.id ?: ""
                                editingChain = ChainEditorState(groupId = gid, name = "链式代理")
                            },
                        )
                    }
                }
            }

            // Secondary toolbar: Update Sub + Latency Test + Routing Mode chips
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                AssistChip(
                    onClick = {
                        activeGroup?.let { vm.updateSubscription(it.id, viaProxy = isRunningOrStarting) }
                    },
                    label = { Text("更新订阅") },
                    leadingIcon = { Icon(Icons.Default.Refresh, null, modifier = Modifier.size(16.dp)) },
                )
                AssistChip(
                    onClick = { vm.testActiveGroupLatency() },
                    label = { Text("测速") },
                    leadingIcon = { Icon(Icons.Default.Speed, null, modifier = Modifier.size(16.dp)) },
                )
                Spacer(Modifier.weight(1f))
                val modeLabel = when (viewState.settings.routingMode) {
                    "global" -> "全局代理"
                    "direct" -> "全局直连"
                    else -> "绕过大陆"
                }
                FilterChip(
                    selected = viewState.settings.routingMode != "direct",
                    onClick = {
                        val next = when (viewState.settings.routingMode) {
                            "bypass-cn" -> "global"
                            "global" -> "direct"
                            else -> "bypass-cn"
                        }
                        vm.setRoutingMode(next)
                    },
                    label = { Text(modeLabel) },
                )
            }

            // Search box
            OutlinedTextField(
                value = searchQuery,
                onValueChange = { searchQuery = it },
                placeholder = { Text("过滤节点名称 / 协议 / 地址...") },
                leadingIcon = { Icon(Icons.Default.Search, null) },
                singleLine = true,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 6.dp),
            )

            // Node list
            if (activeProfiles.isEmpty()) {
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxWidth()
                        .padding(32.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        Text(
                            text = "当前分组暂无节点",
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Spacer(Modifier.height(6.dp))
                        Text(
                            text = "点击右上角「节点配置」可从剪贴板导入、拉取 URL 订阅或新建节点/链式代理",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            } else {
                LazyColumn(
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 4.dp, bottom = 92.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(activeProfiles, key = { it.id }) { profile ->
                        val isSelected = profile.id == viewState.selectedProfileId
                        val isConnectedThis =
                            vpnStatus.state == VpnRunState.RUNNING && vpnStatus.profileId == profile.id
                        ProfileCard(
                            profile = profile,
                            isSelected = isSelected,
                            isActiveRunning = isConnectedThis,
                            onSelect = { vm.selectProfile(profile.id) },
                            onEdit = {
                                if (profile.isChain) {
                                    editingChain = ChainEditorState(
                                        id = profile.id,
                                        groupId = profile.groupId,
                                        name = profile.name,
                                        hops = profile.hops,
                                    )
                                } else if (profile.nodeForm != null) {
                                    editingNode = profile.nodeForm
                                }
                            },
                            onDelete = { vm.deleteProfile(profile.id) },
                        )
                    }
                }
            }
        }

        // Bottom-right Connect / Disconnect FAB
        ExtendedFloatingActionButton(
            onClick = {
                if (isRunningOrStarting) {
                    vm.stopVpn()
                } else {
                    onRequestConnect(viewState.selectedProfileId)
                }
            },
            containerColor = if (isRunningOrStarting) ImoColors.Red else MaterialTheme.colorScheme.primary,
            contentColor = androidx.compose.ui.graphics.Color.White,
            icon = {
                Icon(
                    imageVector = if (isRunningOrStarting) Icons.Default.Stop else Icons.Default.PlayArrow,
                    contentDescription = null,
                )
            },
            text = {
                Text(
                    text = when (vpnStatus.state) {
                        VpnRunState.RUNNING -> "断开 VPN"
                        VpnRunState.STARTING -> "停止连接"
                        else -> "连接 VPN"
                    },
                    fontWeight = FontWeight.SemiBold,
                )
            },
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .padding(16.dp),
        )
    }

    if (showPasteDialog) {
        PasteImportDialog(
            onDismiss = { showPasteDialog = false },
            onImport = { txt ->
                showPasteDialog = false
                vm.importText(txt)
            },
        )
    }

    editingGroup?.let { st ->
        GroupEditorDialog(
            initial = st,
            coreLocked = vm.isCoreLocked(),
            canDelete = st.id != null && viewState.groups.size > 1,
            onDismiss = { editingGroup = null },
            onSave = { form, fetchNow, viaProxy ->
                editingGroup = null
                vm.saveGroup(form, fetchNow, viaProxy)
            },
            onDelete = { gid ->
                editingGroup = null
                vm.deleteGroup(gid)
            },
        )
    }

    editingNode?.let { form ->
        NodeEditorDialog(
            initial = form,
            onDismiss = { editingNode = null },
            onSave = { updated ->
                editingNode = null
                vm.saveNode(updated)
            },
        )
    }

    editingChain?.let { st ->
        ChainEditorDialog(
            initial = st,
            allProfiles = viewState.profiles,
            onDismiss = { editingChain = null },
            onSave = { form ->
                editingChain = null
                vm.saveChain(form)
            },
        )
    }
}

@Composable
private fun ProfileCard(
    profile: ProfileDto,
    isSelected: Boolean,
    isActiveRunning: Boolean,
    onSelect: () -> Unit,
    onEdit: () -> Unit,
    onDelete: () -> Unit,
) {
    var menuExpanded by remember { mutableStateOf(false) }

    val border = when {
        isActiveRunning -> BorderStroke(2.dp, ImoColors.Green)
        isSelected -> BorderStroke(1.8.dp, MaterialTheme.colorScheme.primary)
        else -> BorderStroke(1.dp, MaterialTheme.colorScheme.outline.copy(alpha = 0.45f))
    }

    Card(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onSelect),
        shape = RoundedCornerShape(12.dp),
        border = border,
        colors = CardDefaults.cardColors(
            containerColor = if (isSelected) {
                MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.30f)
            } else {
                MaterialTheme.colorScheme.surface
            }
        ),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 14.dp, top = 10.dp, bottom = 10.dp, end = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = profile.name,
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (isActiveRunning) {
                        SmallPill("运行中", ImoColors.GreenBg, ImoColors.Green)
                    }
                }
                Spacer(Modifier.height(4.dp))
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    SmallPill(
                        text = profile.typeLabel,
                        bg = if (profile.isChain) ImoColors.PurpleBg else MaterialTheme.colorScheme.surfaceVariant,
                        fg = if (profile.isChain) ImoColors.Purple else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    SmallPill(
                        text = profile.resolvedCore,
                        bg = ImoColors.AccentSoft,
                        fg = ImoColors.Accent,
                    )
                    Text(
                        text = profile.endpointDisplay,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                }
            }

            profile.latencyMs?.let { ms ->
                val (label, bg, fg) = when {
                    ms < 0 -> Triple("超时", ImoColors.RedBg, ImoColors.Red)
                    ms < 250 -> Triple("${ms} ms", ImoColors.GreenBg, ImoColors.Green)
                    ms < 600 -> Triple("${ms} ms", ImoColors.AmberBg, ImoColors.Amber)
                    else -> Triple("${ms} ms", ImoColors.RedBg, ImoColors.Red)
                }
                SmallPill(label, bg, fg)
            }

            Box {
                IconButton(onClick = { menuExpanded = true }) {
                    Icon(Icons.Default.MoreVert, contentDescription = "更多")
                }
                DropdownMenu(expanded = menuExpanded, onDismissRequest = { menuExpanded = false }) {
                    DropdownMenuItem(
                        text = { Text("编辑") },
                        leadingIcon = { Icon(Icons.Default.Edit, null) },
                        onClick = {
                            menuExpanded = false
                            onEdit()
                        },
                    )
                    DropdownMenuItem(
                        text = { Text("删除") },
                        leadingIcon = { Icon(Icons.Default.Delete, null) },
                        onClick = {
                            menuExpanded = false
                            onDelete()
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun SmallPill(text: String, bg: androidx.compose.ui.graphics.Color, fg: androidx.compose.ui.graphics.Color) {
    Surface(
        color = bg,
        shape = RoundedCornerShape(6.dp),
    ) {
        Text(
            text = text,
            color = fg,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.Medium,
            modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
        )
    }
}
