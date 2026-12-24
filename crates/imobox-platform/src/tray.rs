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

        let menu_on_left = cfg!(target_os = "macos");
        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(menu_on_left)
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

    let mode = match (state.settings.tun_enabled, state.settings.system_proxy_enabled) {
        (true, true) => "TUN + 系统代理",
        (true, false) => "TUN 模式",
        (false, true) => "系统代理",
        (false, false) => "待机",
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

/// Embedded multi-DPI tray icon assets for all 3 runtime states (OFF / System Proxy / TUN).
const TRAY_OFF_16: &[u8] = include_bytes!("../assets/tray/fish-off-16.png");
const TRAY_OFF_24: &[u8] = include_bytes!("../assets/tray/fish-off-24.png");
const TRAY_OFF_32: &[u8] = include_bytes!("../assets/tray/fish-off-32.png");
const TRAY_OFF_64: &[u8] = include_bytes!("../assets/tray/fish-off-64.png");

const TRAY_PROXY_16: &[u8] = include_bytes!("../assets/tray/fish-proxy-16.png");
const TRAY_PROXY_24: &[u8] = include_bytes!("../assets/tray/fish-proxy-24.png");
const TRAY_PROXY_32: &[u8] = include_bytes!("../assets/tray/fish-proxy-32.png");
const TRAY_PROXY_64: &[u8] = include_bytes!("../assets/tray/fish-proxy-64.png");

const TRAY_TUN_16: &[u8] = include_bytes!("../assets/tray/fish-tun-16.png");
const TRAY_TUN_24: &[u8] = include_bytes!("../assets/tray/fish-tun-24.png");
const TRAY_TUN_32: &[u8] = include_bytes!("../assets/tray/fish-tun-32.png");
const TRAY_TUN_64: &[u8] = include_bytes!("../assets/tray/fish-tun-64.png");

#[cfg(windows)]
fn target_tray_icon_px() -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    let sm = unsafe { GetSystemMetrics(SM_CXSMICON) };
    if sm <= 16 {
        16
    } else if sm <= 24 {
        24
    } else if sm <= 32 {
        32
    } else {
        64
    }
}

#[cfg(not(windows))]
fn target_tray_icon_px() -> u32 {
    32
}

/// Loads the DPI-matched original fish status icon for the Windows taskbar tray
/// (`fish-off` = Idle, `fish-proxy` = System Proxy, `fish-tun` = TUN Mode).
pub fn generate_status_icon(visual: TrayVisualState) -> Result<Icon, String> {
    let px = target_tray_icon_px();
    let png_bytes: &[u8] = match (visual, px) {
        (TrayVisualState::Idle, 16) => TRAY_OFF_16,
        (TrayVisualState::Idle, 24) => TRAY_OFF_24,
        (TrayVisualState::Idle, 32) => TRAY_OFF_32,
        (TrayVisualState::Idle, _) => TRAY_OFF_64,
        (TrayVisualState::SystemProxy, 16) => TRAY_PROXY_16,
        (TrayVisualState::SystemProxy, 24) => TRAY_PROXY_24,
        (TrayVisualState::SystemProxy, 32) => TRAY_PROXY_32,
        (TrayVisualState::SystemProxy, _) => TRAY_PROXY_64,
        (TrayVisualState::TunActive, 16) => TRAY_TUN_16,
        (TrayVisualState::TunActive, 24) => TRAY_TUN_24,
        (TrayVisualState::TunActive, 32) => TRAY_TUN_32,
        (TrayVisualState::TunActive, _) => TRAY_TUN_64,
    };

    let decoded = image::load_from_memory_with_format(png_bytes, image::ImageFormat::Png)
        .map_err(|e| format!("failed to decode embedded tray icon: {e}"))?
        .into_rgba8();
    let (w, h) = decoded.dimensions();
    Icon::from_rgba(decoded.into_raw(), w, h).map_err(|e| e.to_string())
}
