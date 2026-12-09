use std::collections::HashMap;

use imobox_core::{AppState, CoreType, RoutingMode};
use tray_icon::menu::{
    CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};
use uuid::Uuid;

const MAX_NODES_PER_SUBMENU: usize = 35;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayVisualState {
    Idle,
    SystemProxy,
    TunActive,
}

#[derive(Debug, Clone)]
pub enum TrayAction {
    ShowWindow,
    ToggleSystemProxy,
    ToggleTun,
    SetRoutingMode(RoutingMode),
    SelectProfile(Uuid),
    ImportClipboard,
    UpdateActiveSubscription,
    ReloadCore,
    Quit,
}

pub struct TrayController {
    tray_icon: TrayIcon,
    id_map: HashMap<MenuId, TrayAction>,
    current_visual: TrayVisualState,
}

impl TrayController {
    pub fn new(state: &AppState, running_core: Option<CoreType>) -> Result<Self, String> {
        let mut id_map = HashMap::new();
        let menu = build_tray_menu(state, running_core, &mut id_map);
        let visual = compute_visual_state(state, running_core.is_some());
        let icon = generate_status_icon(visual)?;
        let tooltip = build_tooltip(state, running_core);

        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(tooltip)
            .with_icon(icon)
            .build()
            .map_err(|e| format!("failed to build tray icon: {e}"))?;

        Ok(Self {
            tray_icon,
            id_map,
            current_visual: visual,
        })
    }

    pub fn sync_state(&mut self, state: &AppState, running_core: Option<CoreType>) {
        let mut id_map = HashMap::new();
        let menu = build_tray_menu(state, running_core, &mut id_map);
        self.id_map = id_map;
        self.tray_icon.set_menu(Some(Box::new(menu)));
        let _ = self.tray_icon.set_tooltip(Some(build_tooltip(state, running_core)));

        let visual = compute_visual_state(state, running_core.is_some());
        if visual != self.current_visual {
            if let Ok(icon) = generate_status_icon(visual) {
                let _ = self.tray_icon.set_icon(Some(icon));
                self.current_visual = visual;
            }
        }
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();

        while let Ok(evt) = MenuEvent::receiver().try_recv() {
            if let Some(act) = self.id_map.get(&evt.id) {
                actions.push(act.clone());
            }
        }

        while let Ok(evt) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = evt
            {
                actions.push(TrayAction::ShowWindow);
            }
        }

        actions
    }
}

fn compute_visual_state(state: &AppState, is_running: bool) -> TrayVisualState {
    if !is_running {
        return TrayVisualState::Idle;
    }
    if state.settings.tun_enabled {
        TrayVisualState::TunActive
    } else if state.settings.system_proxy_enabled {
        TrayVisualState::SystemProxy
    } else {
        TrayVisualState::Idle
    }
}

fn build_tooltip(state: &AppState, running_core: Option<CoreType>) -> String {
    let node_name = state
        .selected_profile_id
        .and_then(|id| state.get_profile(id))
        .map(|p| p.name.as_str())
        .unwrap_or("未选择节点");

    let mode = if state.settings.tun_enabled {
        "TUN"
    } else if state.settings.system_proxy_enabled {
        "系统代理"
    } else {
        "仅本地端口"
    };

    match running_core {
        Some(core) => format!("imoBox · [{}] {} ({})", core.display_name(), node_name, mode),
        None => format!("imoBox · 已停止 ({})", node_name),
    }
}

fn label_with_hotkey(base: &str, hotkey: &str) -> String {
    let hk = hotkey.trim();
    if hk.is_empty() {
        base.to_string()
    } else {
        format!("{base}  ({hk})")
    }
}

fn build_tray_menu(
    state: &AppState,
    running_core: Option<CoreType>,
    id_map: &mut HashMap<MenuId, TrayAction>,
) -> Menu {
    let menu = Menu::new();

    // Status header
    let status_text = match (
        running_core,
        state
            .selected_profile_id
            .and_then(|id| state.get_profile(id)),
    ) {
        (Some(c), Some(p)) => format!("● [{}] {}", c.display_name(), truncate(&p.name, 28)),
        (None, Some(p)) => format!("○ 已停止 · {}", truncate(&p.name, 28)),
        _ => "○ imoBox · 未选择节点".to_string(),
    };
    let header = MenuItem::new(status_text, false, None);
    let _ = menu.append(&header);
    let _ = menu.append(&PredefinedMenuItem::separator());

    // System proxy toggle
    let sys_proxy = CheckMenuItem::new(
        label_with_hotkey("系统代理", &state.settings.hotkeys.toggle_system_proxy),
        true,
        state.settings.system_proxy_enabled,
        None,
    );
    id_map.insert(sys_proxy.id().clone(), TrayAction::ToggleSystemProxy);
    let _ = menu.append(&sys_proxy);

    // TUN toggle
    let tun_item = CheckMenuItem::new(
        label_with_hotkey("TUN 模式", &state.settings.hotkeys.toggle_tun),
        true,
        state.settings.tun_enabled,
        None,
    );
    id_map.insert(tun_item.id().clone(), TrayAction::ToggleTun);
    let _ = menu.append(&tun_item);

    // Routing mode submenu
    let routing_sub = Submenu::new(
        format!("路由模式: {}", state.settings.routing_mode.label_zh()),
        true,
    );
    for mode in RoutingMode::all() {
        let item = CheckMenuItem::new(
            mode.label_zh(),
            true,
            state.settings.routing_mode == mode,
            None,
        );
        id_map.insert(item.id().clone(), TrayAction::SetRoutingMode(mode));
        let _ = routing_sub.append(&item);
    }
    let _ = menu.append(&routing_sub);
    let _ = menu.append(&PredefinedMenuItem::separator());

    // Node selector (legacy v2rayN style directly in taskbar tray!)
    let nodes_sub = Submenu::new("选择节点", true);
    if state.profiles.is_empty() {
        let empty = MenuItem::new("（暂无节点，可先剪贴板导入）", false, None);
        let _ = nodes_sub.append(&empty);
    } else if state.groups.len() == 1 {
        let group = &state.groups[0];
        let profiles = state.profiles_in_group(group.id);
        append_profile_items(&nodes_sub, state, &profiles, id_map);
    } else {
        for group in &state.groups {
            let profiles = state.profiles_in_group(group.id);
            let label = format!(
                "{} [{}] ({})",
                truncate(&group.name, 20),
                group.core.display_name(),
                profiles.len()
            );
            let grp_sub = Submenu::new(label, !profiles.is_empty());
            append_profile_items(&grp_sub, state, &profiles, id_map);
            let _ = nodes_sub.append(&grp_sub);
        }
    }
    let _ = menu.append(&nodes_sub);
    let _ = menu.append(&PredefinedMenuItem::separator());

    // Quick actions
    let import_cb = MenuItem::new(
        label_with_hotkey("从剪贴板导入", &state.settings.hotkeys.import_clipboard),
        true,
        None,
    );
    id_map.insert(import_cb.id().clone(), TrayAction::ImportClipboard);
    let _ = menu.append(&import_cb);

    let update_sub = MenuItem::new("更新当前分组订阅", true, None);
    id_map.insert(update_sub.id().clone(), TrayAction::UpdateActiveSubscription);
    let _ = menu.append(&update_sub);

    let reload = MenuItem::new(
        label_with_hotkey("重载内核", &state.settings.hotkeys.reload_core),
        true,
        None,
    );
    id_map.insert(reload.id().clone(), TrayAction::ReloadCore);
    let _ = menu.append(&reload);

    let _ = menu.append(&PredefinedMenuItem::separator());

    let show = MenuItem::new(
        label_with_hotkey("显示主窗口", &state.settings.hotkeys.toggle_window),
        true,
        None,
    );
    id_map.insert(show.id().clone(), TrayAction::ShowWindow);
    let _ = menu.append(&show);

    let quit = MenuItem::new("退出 imoBox", true, None);
    id_map.insert(quit.id().clone(), TrayAction::Quit);
    let _ = menu.append(&quit);

    menu
}

fn append_profile_items(
    parent: &Submenu,
    state: &AppState,
    profiles: &[&imobox_core::Profile],
    id_map: &mut HashMap<MenuId, TrayAction>,
) {
    if profiles.len() <= MAX_NODES_PER_SUBMENU {
        for p in profiles {
            append_single_profile_item(parent, state, p, id_map);
        }
    } else {
        for (chunk_idx, chunk) in profiles.chunks(MAX_NODES_PER_SUBMENU).enumerate() {
            let start = chunk_idx * MAX_NODES_PER_SUBMENU + 1;
            let end = start + chunk.len() - 1;
            let page_sub = Submenu::new(format!("节点 {start} - {end}"), true);
            for p in chunk {
                append_single_profile_item(&page_sub, state, p, id_map);
            }
            let _ = parent.append(&page_sub);
        }
    }
}

fn append_single_profile_item(
    parent: &Submenu,
    state: &AppState,
    p: &imobox_core::Profile,
    id_map: &mut HashMap<MenuId, TrayAction>,
) {
    let latency = match p.latency_ms {
        Some(ms) if ms > 0 => format!("  [{ms}ms]"),
        Some(-1) => "  [超时]".to_string(),
        _ => String::new(),
    };
    let label = format!(
        "[{}] {}{}",
        p.type_label(),
        truncate(&p.name, 26),
        latency
    );
    let checked = state.selected_profile_id == Some(p.id);
    let item = CheckMenuItem::new(label, true, checked, None);
    id_map.insert(item.id().clone(), TrayAction::SelectProfile(p.id));
    let _ = parent.append(&item);
}

fn truncate(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Generates a crisp 32x32 RGBA tray icon reflecting current proxy mode
/// (Gray = Idle, Ocean Blue = System Proxy, Emerald Green = TUN Mode).
pub fn generate_status_icon(visual: TrayVisualState) -> Result<Icon, String> {
    let size: usize = 32;
    let mut rgba = vec![0u8; size * size * 4];

    let (bg_r, bg_g, bg_b) = match visual {
        TrayVisualState::Idle => (100u8, 116u8, 139u8),       // Slate
        TrayVisualState::SystemProxy => (37u8, 99u8, 235u8),  // Blue
        TrayVisualState::TunActive => (16u8, 185u8, 129u8),   // Emerald
    };

    let center = (size as f32 - 1.0) / 2.0;
    let radius = 14.5_f32;

    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 - center).abs();
            let dy = (y as f32 - center).abs();
            // Rounded square SDF
            let corner_r = 6.0_f32;
            let bx = (dx - (radius - corner_r)).max(0.0);
            let by = (dy - (radius - corner_r)).max(0.0);
            let dist = (bx * bx + by * by).sqrt() - corner_r;

            let idx = (y * size + x) * 4;
            if dist <= 0.5 {
                let alpha = if dist <= -0.5 {
                    255u8
                } else {
                    ((0.5 - dist).clamp(0.0, 1.0) * 255.0) as u8
                };

                // Draw crisp inner white geometric "box / dual-node" glyph
                let is_glyph = match visual {
                    TrayVisualState::TunActive => {
                        // Inner ring + center dot signifying full-tunnel TUN
                        let r = ((x as f32 - center).powi(2) + (y as f32 - center).powi(2)).sqrt();
                        (r >= 6.5 && r <= 9.0) || r <= 3.2
                    }
                    _ => {
                        // Clean inner square frame + diagonal split ("dual core box")
                        let in_box = dx <= 7.5 && dy <= 7.5 && (dx >= 5.0 || dy >= 5.0);
                        let inner_dot = dx <= 2.2 && dy <= 2.2;
                        in_box || inner_dot
                    }
                };

                if is_glyph {
                    rgba[idx] = 255;
                    rgba[idx + 1] = 255;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = alpha;
                } else {
                    rgba[idx] = bg_r;
                    rgba[idx + 1] = bg_g;
                    rgba[idx + 2] = bg_b;
                    rgba[idx + 3] = alpha;
                }
            }
        }
    }

    Icon::from_rgba(rgba, size as u32, size as u32).map_err(|e| e.to_string())
}
