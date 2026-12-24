#[cfg(windows)]
use std::sync::atomic::AtomicU32;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use imobox_core::{
    AppPaths, AppState, CoreType, Group, HotkeyBindings, RoutingMode, StateStore,
};
use imobox_engine::log_buf::{LogBuffer, LogLevel};
use imobox_engine::{tcping_profiles, EngineManager, EngineStatus};
use imobox_parser::{fetch_subscription, parse_import_text};
#[cfg(windows)]
use imobox_platform::{HotkeyController, TrayController};
use imobox_platform::{
    disable_system_proxy, enable_system_proxy, is_elevated, relaunch_as_admin, trim_working_set,
    HotkeyAction, TrayAction,
};
use tokio::sync::mpsc;
use tracing::{error, info, warn};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub enum BackendCmd {
    StartProfile(Uuid),
    #[allow(dead_code)]
    StopEngine,
    ReloadCore,
    ToggleSystemProxy,
    SetSystemProxy(bool),
    ToggleTun,
    SetTun(bool),
    SetRoutingMode(RoutingMode),
    SetLogLevel(String),
    ImportFromText {
        group_id: Uuid,
        raw: String,
    },
    ImportClipboard,
    UpdateSubscription {
        group_id: Uuid,
        via_proxy: bool,
    },
    TestGroupLatency(Uuid),
    TestSingleLatency(Uuid),
    SaveState(AppState),
    RebindHotkeys(HotkeyBindings),
    RelaunchAsAdmin,
    ShowWindow,
    ToggleWindow,
    Quit,
}

#[derive(Debug, Clone)]
pub enum TrayMsg {
    Sync {
        state: AppState,
        running_core: Option<CoreType>,
    },
    RebindHotkeys(HotkeyBindings),
    Shutdown,
}

#[derive(Clone)]
struct TrayNotifier {
    tx: std::sync::mpsc::Sender<TrayMsg>,
    #[cfg(windows)]
    thread_id: Arc<AtomicU32>,
    #[cfg(not(windows))]
    egui_ctx: Arc<Mutex<Option<egui::Context>>>,
}

impl TrayNotifier {
    fn send(&self, msg: TrayMsg) {
        let _ = self.tx.send(msg);
        self.wake();
    }

    #[cfg(windows)]
    fn wake(&self) {
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    tid,
                    windows_sys::Win32::UI::WindowsAndMessaging::WM_APP,
                    0,
                    0,
                );
            }
        }
    }

    #[cfg(not(windows))]
    fn wake(&self) {
        if let Ok(g) = self.egui_ctx.lock() {
            if let Some(ctx) = g.as_ref() {
                ctx.request_repaint();
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub text: String,
    pub is_error: bool,
    pub needs_admin_cta: bool,
    pub created_at: std::time::Instant,
}

#[derive(Clone)]
pub struct SharedUiSnapshot {
    pub state: Arc<Mutex<AppState>>,
    pub engine_status: Arc<Mutex<EngineStatus>>,
    pub logs: LogBuffer,
    pub toast: Arc<Mutex<Option<ToastMessage>>>,
    pub busy_label: Arc<Mutex<Option<String>>>,
    pub ui_rev: Arc<AtomicU64>,
    pub is_admin: bool,
    pub window_visible: Arc<AtomicBool>,
    pub hwnd: Arc<AtomicIsize>,
    pub quitting: Arc<AtomicBool>,
    pub egui_ctx: Arc<Mutex<Option<egui::Context>>>,
    pub paths: AppPaths,
}

impl SharedUiSnapshot {
    #[allow(dead_code)]
    pub fn set_hwnd(&self, raw: isize) {
        self.hwnd.store(raw, Ordering::Release);
    }

    pub fn bump_rev(&self) {
        self.ui_rev.fetch_add(1, Ordering::Release);
    }

    pub fn ui_revision(&self) -> u64 {
        self.ui_rev.load(Ordering::Acquire)
    }

    pub fn set_toast(&self, text: impl Into<String>, is_error: bool, needs_admin_cta: bool) {
        if let Ok(mut g) = self.toast.lock() {
            *g = Some(ToastMessage {
                text: text.into(),
                is_error,
                needs_admin_cta,
                created_at: std::time::Instant::now(),
            });
        }
        self.bump_rev();
        self.request_repaint();
    }

    pub fn set_busy(&self, label: Option<String>) {
        if let Ok(mut g) = self.busy_label.lock() {
            *g = label;
        }
        self.bump_rev();
        self.request_repaint();
    }

    pub fn request_repaint(&self) {
        if let Ok(g) = self.egui_ctx.lock() {
            if let Some(ctx) = g.as_ref() {
                ctx.request_repaint();
            }
        }
    }

    pub fn set_window_visible(&self, visible: bool) {
        self.window_visible.store(visible, Ordering::SeqCst);

        // Drive Win32 HWND visibility directly so showing works instantaneously even when
        // eframe's update() loop is paused while the window is hidden in the tray.
        #[cfg(windows)]
        {
            let raw = self.hwnd.load(Ordering::Acquire);
            if raw != 0 {
                use windows_sys::Win32::Foundation::HWND;
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    BringWindowToTop, IsIconic, SetForegroundWindow, ShowWindow, SW_HIDE,
                    SW_RESTORE, SW_SHOW,
                };
                let hwnd = raw as HWND;
                unsafe {
                    if visible {
                        if IsIconic(hwnd) != 0 {
                            ShowWindow(hwnd, SW_RESTORE);
                        } else {
                            ShowWindow(hwnd, SW_SHOW);
                        }
                        BringWindowToTop(hwnd);
                        SetForegroundWindow(hwnd);
                    } else {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                }
            }
        }

        if let Ok(g) = self.egui_ctx.lock() {
            if let Some(ctx) = g.as_ref() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(visible));
                if visible {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                ctx.request_repaint();
            }
        }
        if !visible {
            trim_working_set();
        }
    }
}

pub struct BackendHandle {
    pub cmd_tx: mpsc::UnboundedSender<BackendCmd>,
    pub shared: SharedUiSnapshot,
    #[cfg(not(windows))]
    pub tray_rx: Option<std::sync::mpsc::Receiver<TrayMsg>>,
}

#[cfg(not(windows))]
pub fn map_tray_action(action: TrayAction) -> BackendCmd {
    match action {
        TrayAction::ShowWindow => BackendCmd::ShowWindow,
        TrayAction::ToggleSystemProxy => BackendCmd::ToggleSystemProxy,
        TrayAction::ToggleTun => BackendCmd::ToggleTun,
        TrayAction::SetRoutingMode(m) => BackendCmd::SetRoutingMode(m),
        TrayAction::SelectProfile(id) => BackendCmd::StartProfile(id),
        TrayAction::ImportClipboard => BackendCmd::ImportClipboard,
        TrayAction::UpdateActiveSubscription => BackendCmd::UpdateSubscription {
            group_id: Uuid::nil(),
            via_proxy: false,
        },
        TrayAction::ReloadCore => BackendCmd::ReloadCore,
        TrayAction::Quit => BackendCmd::Quit,
    }
}

#[cfg(not(windows))]
pub fn map_hotkey_action(act: HotkeyAction) -> BackendCmd {
    match act {
        HotkeyAction::ToggleTun => BackendCmd::ToggleTun,
        HotkeyAction::ToggleSystemProxy => BackendCmd::ToggleSystemProxy,
        HotkeyAction::ToggleWindow => BackendCmd::ToggleWindow,
        HotkeyAction::ImportClipboard => BackendCmd::ImportClipboard,
        HotkeyAction::ReloadCore => BackendCmd::ReloadCore,
    }
}

impl BackendHandle {
    pub fn send(&self, cmd: BackendCmd) {
        let _ = self.cmd_tx.send(cmd);
    }
}

/// Spawns:
/// 1. Background Tokio runtime hosting `EngineManager`, subscriptions, latency tests, and proxy switching
/// 2. Dedicated OS message-pump thread hosting native Win32 Tray Menu + Global Hotkeys
///    so tray selection and hotkeys work instantaneously even while the GUI window is hidden.
pub fn spawn_backend() -> BackendHandle {
    let paths = AppPaths::discover();
    let _ = paths.ensure_dirs();
    let store = StateStore::new(paths.clone());
    let mut initial_state = store.load();
    let logs = LogBuffer::new();

    // Ensure fresh startup always matches actual stopped core state (no stale ON switches)
    let mut state_dirty = false;
    if initial_state.settings.dirty_system_proxy {
        warn!("detected unclean previous shutdown with system proxy active; cleaning up");
        let _ = disable_system_proxy();
        initial_state.settings.dirty_system_proxy = false;
        state_dirty = true;
        logs.push(
            "system",
            LogLevel::Warn,
            "检测到上次异常退出，已自动清理残留的系统代理设置",
        );
    }
    if initial_state.settings.system_proxy_enabled || initial_state.settings.tun_enabled {
        initial_state.settings.system_proxy_enabled = false;
        initial_state.settings.tun_enabled = false;
        state_dirty = true;
    }
    if state_dirty {
        let _ = store.save(&initial_state);
    }

    // Ensure default local bin/ cores are preferred (never borrow v2rayN cores)
    normalize_core_paths(&paths, &mut initial_state, &logs);

    let is_admin = is_elevated();
    let start_visible = !initial_state.settings.start_minimized;

    let shared = SharedUiSnapshot {
        state: Arc::new(Mutex::new(initial_state.clone())),
        engine_status: Arc::new(Mutex::new(EngineStatus::Stopped)),
        logs: logs.clone(),
        toast: Arc::new(Mutex::new(None)),
        busy_label: Arc::new(Mutex::new(None)),
        ui_rev: Arc::new(AtomicU64::new(1)),
        is_admin,
        window_visible: Arc::new(AtomicBool::new(start_visible)),
        hwnd: Arc::new(AtomicIsize::new(0)),
        quitting: Arc::new(AtomicBool::new(false)),
        egui_ctx: Arc::new(Mutex::new(None)),
        paths: paths.clone(),
    };

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<BackendCmd>();
    let (tray_tx_raw, tray_rx) = std::sync::mpsc::channel::<TrayMsg>();

    #[cfg(windows)]
    let tray_notifier = {
        let tray_thread_id = Arc::new(AtomicU32::new(0));
        // Spawn dedicated event-driven Win32 Tray + Global Hotkey thread (0% idle CPU)
        spawn_tray_and_hotkey_thread(
            initial_state.clone(),
            cmd_tx.clone(),
            tray_rx,
            tray_thread_id.clone(),
            logs.clone(),
        );
        TrayNotifier {
            tx: tray_tx_raw,
            thread_id: tray_thread_id,
        }
    };

    #[cfg(not(windows))]
    let tray_notifier = TrayNotifier {
        tx: tray_tx_raw,
        egui_ctx: shared.egui_ctx.clone(),
    };

    // Spawn lightweight single-threaded Tokio actor thread
    let shared_clone = shared.clone();
    let cmd_tx_clone = cmd_tx.clone();
    std::thread::Builder::new()
        .name("imobox-backend".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("failed to start tokio runtime");
            rt.block_on(backend_loop(
                store,
                shared_clone,
                cmd_tx_clone,
                cmd_rx,
                tray_notifier,
            ));
        })
        .expect("failed to spawn backend thread");

    BackendHandle {
        cmd_tx,
        shared,
        #[cfg(not(windows))]
        tray_rx: Some(tray_rx),
    }
}

fn normalize_core_paths(paths: &AppPaths, state: &mut AppState, logs: &LogBuffer) {
    #[cfg(windows)]
    let (sb_name, sb_rel, xr_name, xr_rel) =
        ("sing-box.exe", "bin/sing-box.exe", "xray.exe", "bin/xray.exe");
    #[cfg(not(windows))]
    let (sb_name, sb_rel, xr_name, xr_rel) = ("sing-box", "bin/sing-box", "xray", "bin/xray");

    let default_sb = paths.bin_dir.join(sb_name);
    let sb_lower = state.settings.singbox_path.to_lowercase();
    if default_sb.exists()
        && (sb_lower.contains("v2rayn")
            || sb_lower == r"d:\singbox\sing-box.exe"
            || (!cfg!(windows) && sb_lower.ends_with(".exe")))
    {
        state.settings.singbox_path = sb_rel.to_string();
        logs.push("system", LogLevel::Info, format!("已切换为本地内核 {sb_rel}"));
    }

    let default_xr = paths.bin_dir.join(xr_name);
    let xr_lower = state.settings.xray_path.to_lowercase();
    if default_xr.exists()
        && (xr_lower.contains("v2rayn") || (!cfg!(windows) && xr_lower.ends_with(".exe")))
    {
        state.settings.xray_path = xr_rel.to_string();
        logs.push("system", LogLevel::Info, format!("已切换为本地内核 {xr_rel}"));
    }

    if state.settings.rule_set_dir.to_lowercase().contains("v2rayn") {
        state.settings.rule_set_dir = "bin/rules".to_string();
    }
}

#[cfg(windows)]
fn spawn_tray_and_hotkey_thread(
    initial_state: AppState,
    cmd_tx: mpsc::UnboundedSender<BackendCmd>,
    tray_rx: std::sync::mpsc::Receiver<TrayMsg>,
    thread_id_out: Arc<AtomicU32>,
    logs: LogBuffer,
) {
    std::thread::Builder::new()
        .name("imobox-tray-hk".into())
        .spawn(move || {
            #[cfg(windows)]
            {
                let tid = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
                thread_id_out.store(tid, Ordering::Release);
            }
            #[cfg(not(windows))]
            let _ = &thread_id_out;

            let mut tray = match TrayController::new(&initial_state, None) {
                Ok(t) => Some(t),
                Err(e) => {
                    error!("tray init failed: {e}");
                    logs.push("tray", LogLevel::Error, format!("托盘初始化失败: {e}"));
                    None
                }
            };

            let mut hotkeys = match HotkeyController::new() {
                Ok(mut hk) => {
                    let warnings = hk.apply_bindings(&initial_state.settings.hotkeys);
                    for w in warnings {
                        logs.push("hotkey", LogLevel::Warn, w);
                    }
                    Some(hk)
                }
                Err(e) => {
                    error!("hotkey manager init failed: {e}");
                    logs.push("hotkey", LogLevel::Error, format!("全局热键初始化失败: {e}"));
                    None
                }
            };

            loop {
                // Drain any pending tray sync/rebind/shutdown messages first
                let mut should_exit = false;
                while let Ok(msg) = tray_rx.try_recv() {
                    match msg {
                        TrayMsg::Sync {
                            state,
                            running_core,
                        } => {
                            if let Some(t) = &mut tray {
                                t.sync_state(&state, running_core);
                            }
                        }
                        TrayMsg::RebindHotkeys(bindings) => {
                            if let Some(hk) = &mut hotkeys {
                                let warnings = hk.apply_bindings(&bindings);
                                for w in warnings {
                                    logs.push("hotkey", LogLevel::Warn, w);
                                }
                            }
                        }
                        TrayMsg::Shutdown => {
                            if let Some(hk) = &mut hotkeys {
                                hk.unregister_all();
                            }
                            should_exit = true;
                        }
                    }
                }
                if should_exit {
                    break;
                }

                // Event-driven wait: sleeps at 0.00% CPU until a Win32 tray/hotkey/WM_APP event arrives
                if !wait_and_dispatch_os_message() {
                    break;
                }

                if let Some(t) = &tray {
                    for action in t.poll_actions() {
                        let cmd = match action {
                            TrayAction::ShowWindow => BackendCmd::ShowWindow,
                            TrayAction::ToggleSystemProxy => BackendCmd::ToggleSystemProxy,
                            TrayAction::ToggleTun => BackendCmd::ToggleTun,
                            TrayAction::SetRoutingMode(m) => BackendCmd::SetRoutingMode(m),
                            TrayAction::SelectProfile(id) => BackendCmd::StartProfile(id),
                            TrayAction::ImportClipboard => BackendCmd::ImportClipboard,
                            TrayAction::UpdateActiveSubscription => {
                                BackendCmd::UpdateSubscription {
                                    group_id: Uuid::nil(),
                                    via_proxy: false,
                                }
                            }
                            TrayAction::ReloadCore => BackendCmd::ReloadCore,
                            TrayAction::Quit => BackendCmd::Quit,
                        };
                        let _ = cmd_tx.send(cmd);
                    }
                }

                if let Some(hk) = &hotkeys {
                    for act in hk.poll_actions() {
                        info!("global hotkey triggered: {:?}", act);
                        let cmd = match act {
                            HotkeyAction::ToggleTun => BackendCmd::ToggleTun,
                            HotkeyAction::ToggleSystemProxy => BackendCmd::ToggleSystemProxy,
                            HotkeyAction::ToggleWindow => BackendCmd::ToggleWindow,
                            HotkeyAction::ImportClipboard => BackendCmd::ImportClipboard,
                            HotkeyAction::ReloadCore => BackendCmd::ReloadCore,
                        };
                        let _ = cmd_tx.send(cmd);
                    }
                }
            }
        })
        .expect("failed to spawn tray thread");
}

#[cfg(windows)]
fn wait_and_dispatch_os_message() -> bool {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE, WM_APP,
    };
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        let ret = GetMessageW(&mut msg, null_mut(), 0, 0);
        if ret <= 0 {
            return false;
        }
        if msg.message != WM_APP {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Drain any immediately queued messages in the same wake burst
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message != WM_APP {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        true
    }
}

async fn backend_loop(
    store: StateStore,
    shared: SharedUiSnapshot,
    cmd_tx: mpsc::UnboundedSender<BackendCmd>,
    mut cmd_rx: mpsc::UnboundedReceiver<BackendCmd>,
    tray_tx: TrayNotifier,
) {
    let mut engine = EngineManager::new(shared.paths.clone(), shared.logs.clone());
    let mut health_tick = tokio::time::interval(Duration::from_secs(3));

    let sync_all = |shared: &SharedUiSnapshot,
                    engine: &EngineManager,
                    tray_tx: &TrayNotifier,
                    store: &StateStore,
                    save_disk: bool| {
        let status = engine.status();
        let running_core = match &status {
            EngineStatus::Running(s) => Some(s.primary_core),
            EngineStatus::Stopped => None,
        };
        if let Ok(mut g) = shared.engine_status.lock() {
            *g = status;
        }
        let state_copy = shared.state.lock().map(|g| g.clone()).unwrap_or_default();
        if save_disk {
            if let Err(e) = store.save(&state_copy) {
                shared
                    .logs
                    .push("store", LogLevel::Error, format!("保存配置失败: {e}"));
            }
        }
        tray_tx.send(TrayMsg::Sync {
            state: state_copy,
            running_core,
        });
        shared.bump_rev();
        shared.request_repaint();
    };

    loop {
        tokio::select! {
            _ = health_tick.tick() => {
                if let Some(err_msg) = engine.poll_health() {
                    if matches!(engine.status(), EngineStatus::Stopped) {
                        let mut g = shared.state.lock().unwrap();
                        if g.settings.system_proxy_enabled || g.settings.dirty_system_proxy {
                            let _ = disable_system_proxy();
                            g.settings.dirty_system_proxy = false;
                        }
                        g.settings.system_proxy_enabled = false;
                        g.settings.tun_enabled = false;
                    }
                    shared.set_toast(err_msg, true, false);
                    sync_all(&shared, &engine, &tray_tx, &store, true);
                }
            }
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else { break; };
                match cmd {
                    BackendCmd::ShowWindow => {
                        shared.set_window_visible(true);
                    }
                    BackendCmd::ToggleWindow => {
                        let currently = shared.window_visible.load(Ordering::SeqCst);
                        shared.set_window_visible(!currently);
                    }
                    BackendCmd::StartProfile(profile_id) => {
                        let (mut state_copy, auto_enabled_proxy) = {
                            let mut g = shared.state.lock().unwrap();
                            if g.settings.tun_enabled && !shared.is_admin {
                                shared.set_toast(
                                    "TUN 模式需要管理员权限（可点击右侧以管理员重启）",
                                    true,
                                    true,
                                );
                                g.settings.tun_enabled = false;
                            }
                            g.selected_profile_id = Some(profile_id);
                            // Unified lifecycle: switching/activating a node when both switches
                            // are OFF automatically engages System Proxy so the node takes effect.
                            let auto_sp =
                                !g.settings.system_proxy_enabled && !g.settings.tun_enabled;
                            if auto_sp {
                                g.settings.system_proxy_enabled = true;
                            }
                            (g.clone(), auto_sp)
                        };

                        match engine.start(&state_copy, profile_id).await {
                            Ok(snap) => {
                                if state_copy.settings.system_proxy_enabled {
                                    if let Err(e) = enable_system_proxy(
                                        "127.0.0.1",
                                        snap.http_port,
                                        &state_copy.settings.proxy_bypass,
                                    ) {
                                        shared.set_toast(
                                            format!("设置系统代理失败: {e}"),
                                            true,
                                            false,
                                        );
                                        if auto_enabled_proxy {
                                            shared.state.lock().unwrap().settings.system_proxy_enabled = false;
                                            engine.stop().await;
                                        }
                                    } else {
                                        shared.state.lock().unwrap().settings.dirty_system_proxy = true;
                                        shared.set_toast(
                                            format!(
                                                "已连接 [{}] {} (HTTP:{})",
                                                snap.primary_core.display_name(),
                                                snap.profile_name,
                                                snap.http_port
                                            ),
                                            false,
                                            false,
                                        );
                                    }
                                } else {
                                    shared.set_toast(
                                        format!(
                                            "已切换 TUN 节点 [{}] {}",
                                            snap.primary_core.display_name(),
                                            snap.profile_name
                                        ),
                                        false,
                                        false,
                                    );
                                }
                            }
                            Err(e) => {
                                if auto_enabled_proxy {
                                    state_copy.settings.system_proxy_enabled = false;
                                    shared.state.lock().unwrap().settings.system_proxy_enabled = false;
                                }
                                shared.set_toast(format!("启动失败: {e}"), true, false);
                            }
                        }
                        sync_all(&shared, &engine, &tray_tx, &store, true);
                    }
                    BackendCmd::StopEngine => {
                        engine.stop().await;
                        let mut g = shared.state.lock().unwrap();
                        if g.settings.system_proxy_enabled || g.settings.dirty_system_proxy {
                            let _ = disable_system_proxy();
                            g.settings.dirty_system_proxy = false;
                        }
                        g.settings.system_proxy_enabled = false;
                        g.settings.tun_enabled = false;
                        drop(g);
                        shared.set_toast("已关闭代理并停止内核", false, false);
                        sync_all(&shared, &engine, &tray_tx, &store, true);
                    }
                    BackendCmd::ReloadCore => {
                        let (is_active, sel) = {
                            let g = shared.state.lock().unwrap();
                            (
                                g.settings.system_proxy_enabled || g.settings.tun_enabled,
                                g.selected_profile_id,
                            )
                        };
                        if !is_active {
                            shared.set_toast("当前未开启系统代理或 TUN", false, false);
                        } else if let Some(pid) = sel {
                            let _ = cmd_tx.send(BackendCmd::StartProfile(pid));
                        } else {
                            shared.set_toast("请先选择一个节点", true, false);
                        }
                    }
                    BackendCmd::ToggleSystemProxy => {
                        let next = !shared.state.lock().unwrap().settings.system_proxy_enabled;
                        let _ = cmd_tx.send(BackendCmd::SetSystemProxy(next));
                    }
                    BackendCmd::SetSystemProxy(enable) => {
                        let (bypass, tun_on, selected_id) = {
                            let mut g = shared.state.lock().unwrap();
                            g.settings.system_proxy_enabled = enable;
                            let pid = resolve_or_pick_profile(&mut g);
                            (g.settings.proxy_bypass.clone(), g.settings.tun_enabled, pid)
                        };

                        if enable {
                            // Auto-start engine if stopped
                            let http_port = match engine.status() {
                                EngineStatus::Running(s) => Some(s.http_port),
                                EngineStatus::Stopped => {
                                    if let Some(pid) = selected_id {
                                        let st = shared.state.lock().unwrap().clone();
                                        match engine.start(&st, pid).await {
                                            Ok(s) => Some(s.http_port),
                                            Err(e) => {
                                                shared.set_toast(format!("开启系统代理失败: {e}"), true, false);
                                                shared.state.lock().unwrap().settings.system_proxy_enabled = false;
                                                None
                                            }
                                        }
                                    } else {
                                        shared.set_toast("请先导入或创建一个节点再开启系统代理", true, false);
                                        shared.state.lock().unwrap().settings.system_proxy_enabled = false;
                                        None
                                    }
                                }
                            };
                            if let Some(port) = http_port {
                                match enable_system_proxy("127.0.0.1", port, &bypass) {
                                    Ok(()) => {
                                        shared.state.lock().unwrap().settings.dirty_system_proxy = true;
                                        shared.logs.push("proxy", LogLevel::Info, format!("已开启系统代理 127.0.0.1:{port}"));
                                        shared.set_toast(format!("系统代理已开启 (127.0.0.1:{port})"), false, false);
                                    }
                                    Err(e) => {
                                        shared.state.lock().unwrap().settings.system_proxy_enabled = false;
                                        if !tun_on {
                                            engine.stop().await;
                                        }
                                        shared.set_toast(format!("写入系统代理失败: {e}"), true, false);
                                    }
                                }
                            }
                        } else {
                            let _ = disable_system_proxy();
                            shared.state.lock().unwrap().settings.dirty_system_proxy = false;
                            if !tun_on {
                                // Unified lifecycle: both System Proxy & TUN are OFF -> unload core
                                engine.stop().await;
                                shared.logs.push("proxy", LogLevel::Info, "已关闭系统代理并停止内核");
                                shared.set_toast("系统代理已关闭，内核已停止", false, false);
                            } else {
                                shared.logs.push("proxy", LogLevel::Info, "已关闭系统代理（TUN 继续运行）");
                                shared.set_toast("系统代理已关闭（TUN 模式仍在运行）", false, false);
                            }
                        }
                        sync_all(&shared, &engine, &tray_tx, &store, true);
                    }
                    BackendCmd::ToggleTun => {
                        let next = !shared.state.lock().unwrap().settings.tun_enabled;
                        let _ = cmd_tx.send(BackendCmd::SetTun(next));
                    }
                    BackendCmd::SetTun(enable) => {
                        if enable && !shared.is_admin {
                            shared.logs.push(
                                "tun",
                                LogLevel::Warn,
                                "开启 TUN 模式需要管理员权限；请点击主界面或设置中的「以管理员重启」",
                            );
                            shared.set_toast(
                                "TUN 模式需要管理员权限（点击右侧按钮以管理员重启，重启后热键可免弹窗秒切）",
                                true,
                                true,
                            );
                            shared.set_window_visible(true);
                            sync_all(&shared, &engine, &tray_tx, &store, false);
                            continue;
                        }

                        let (sp_on, selected_id) = {
                            let mut g = shared.state.lock().unwrap();
                            g.settings.tun_enabled = enable;
                            let pid = resolve_or_pick_profile(&mut g);
                            (g.settings.system_proxy_enabled, pid)
                        };

                        if !enable {
                            if !sp_on {
                                // Unified lifecycle: both TUN & System Proxy are OFF -> unload core
                                engine.stop().await;
                                shared.logs.push("tun", LogLevel::Info, "TUN 模式已关闭并停止内核");
                                shared.set_toast("TUN 模式已关闭，内核已停止", false, false);
                            } else if let Some(pid) = selected_id {
                                // Keep System Proxy alive: restart core without TUN & re-sync HTTP port
                                let st = shared.state.lock().unwrap().clone();
                                match engine.start(&st, pid).await {
                                    Ok(snap) => {
                                        if let Err(e) = enable_system_proxy(
                                            "127.0.0.1",
                                            snap.http_port,
                                            &st.settings.proxy_bypass,
                                        ) {
                                            shared.logs.push(
                                                "proxy",
                                                LogLevel::Warn,
                                                format!("同步系统代理端口失败: {e}"),
                                            );
                                        } else {
                                            shared.state.lock().unwrap().settings.dirty_system_proxy = true;
                                        }
                                        shared.set_toast(
                                            format!("TUN 已关闭，系统代理保持运行 ({})", snap.profile_name),
                                            false,
                                            false,
                                        );
                                    }
                                    Err(e) => {
                                        shared.state.lock().unwrap().settings.system_proxy_enabled = false;
                                        let _ = disable_system_proxy();
                                        shared.state.lock().unwrap().settings.dirty_system_proxy = false;
                                        shared.set_toast(format!("关闭 TUN 重载失败: {e}"), true, false);
                                    }
                                }
                            } else {
                                engine.stop().await;
                                shared.set_toast("TUN 模式已关闭", false, false);
                            }
                        } else if let Some(pid) = selected_id {
                            let st = shared.state.lock().unwrap().clone();
                            match engine.start(&st, pid).await {
                                Ok(snap) => {
                                    if st.settings.system_proxy_enabled {
                                        if let Err(e) = enable_system_proxy(
                                            "127.0.0.1",
                                            snap.http_port,
                                            &st.settings.proxy_bypass,
                                        ) {
                                            shared.logs.push(
                                                "proxy",
                                                LogLevel::Warn,
                                                format!("同步系统代理端口失败: {e}"),
                                            );
                                        } else {
                                            shared.state.lock().unwrap().settings.dirty_system_proxy = true;
                                        }
                                    }
                                    shared.set_toast(
                                        format!("TUN 模式已开启 ({})", snap.profile_name),
                                        false,
                                        false,
                                    );
                                }
                                Err(e) => {
                                    shared.state.lock().unwrap().settings.tun_enabled = false;
                                    if !sp_on {
                                        engine.stop().await;
                                    }
                                    shared.set_toast(format!("开启 TUN 失败: {e}"), true, false);
                                }
                            }
                        } else {
                            shared.state.lock().unwrap().settings.tun_enabled = false;
                            shared.set_toast("请先导入或创建一个节点再开启 TUN", true, false);
                        }
                        sync_all(&shared, &engine, &tray_tx, &store, true);
                    }
                    BackendCmd::SetRoutingMode(mode) => {
                        let sel = {
                            let mut g = shared.state.lock().unwrap();
                            g.settings.routing_mode = mode;
                            g.selected_profile_id
                        };
                        shared.logs.push("route", LogLevel::Info, format!("路由模式切换为: {}", mode.label_zh()));
                        if matches!(engine.status(), EngineStatus::Running(_)) {
                            if let Some(pid) = sel {
                                let st = shared.state.lock().unwrap().clone();
                                match engine.start(&st, pid).await {
                                    Ok(snap) => {
                                        if st.settings.system_proxy_enabled {
                                            let _ = enable_system_proxy(
                                                "127.0.0.1",
                                                snap.http_port,
                                                &st.settings.proxy_bypass,
                                            );
                                        }
                                        shared.set_toast(format!("路由模式: {}", mode.label_zh()), false, false);
                                    }
                                    Err(e) => {
                                        shared.set_toast(format!("重载路由失败: {e}"), true, false);
                                    }
                                }
                            }
                        } else {
                            shared.set_toast(format!("路由模式: {}", mode.label_zh()), false, false);
                        }
                        sync_all(&shared, &engine, &tray_tx, &store, true);
                    }
                    BackendCmd::SetLogLevel(level) => {
                        let sel = {
                            let mut g = shared.state.lock().unwrap();
                            g.settings.log_level = level.clone();
                            g.selected_profile_id
                        };
                        if matches!(engine.status(), EngineStatus::Running(_)) {
                            if let Some(pid) = sel {
                                let st = shared.state.lock().unwrap().clone();
                                if let Ok(snap) = engine.start(&st, pid).await {
                                    if st.settings.system_proxy_enabled {
                                        let _ = enable_system_proxy(
                                            "127.0.0.1",
                                            snap.http_port,
                                            &st.settings.proxy_bypass,
                                        );
                                    }
                                }
                            }
                        }
                        shared.set_toast(format!("内核日志级别已设为: {level}"), false, false);
                        sync_all(&shared, &engine, &tray_tx, &store, true);
                    }
                    BackendCmd::ImportClipboard => {
                        match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                            Ok(text) if !text.trim().is_empty() => {
                                let gid = {
                                    let mut g = shared.state.lock().unwrap();
                                    g.ensure_default_group()
                                };
                                let _ = cmd_tx.send(BackendCmd::ImportFromText {
                                    group_id: gid,
                                    raw: text,
                                });
                            }
                            Ok(_) => {
                                shared.set_toast("剪贴板为空", true, false);
                            }
                            Err(e) => {
                                shared.set_toast(format!("读取剪贴板失败: {e}"), true, false);
                            }
                        }
                    }
                    BackendCmd::ImportFromText { group_id, raw } => {
                        let parsed = parse_import_text(group_id, &raw);
                        if parsed.profiles.is_empty() {
                            let hint = parsed
                                .warnings
                                .first()
                                .cloned()
                                .unwrap_or_else(|| "未识别到有效节点链接 / Clash YAML / JSON".to_string());
                            shared.set_toast(format!("导入失败: {hint}"), true, false);
                        } else {
                            let added = parsed.profiles.len();
                            {
                                let mut g = shared.state.lock().unwrap();
                                g.profiles.extend(parsed.profiles);
                            }
                            shared.logs.push("import", LogLevel::Info, format!("成功导入 {added} 个节点"));
                            shared.set_toast(format!("成功导入 {added} 个节点"), false, false);
                            sync_all(&shared, &engine, &tray_tx, &store, true);
                        }
                    }
                    BackendCmd::UpdateSubscription { group_id, via_proxy } => {
                        let target_group: Option<Group> = {
                            let g = shared.state.lock().unwrap();
                            let gid = if group_id.is_nil() {
                                g.active_group_id.or_else(|| g.groups.first().map(|x| x.id))
                            } else {
                                Some(group_id)
                            };
                            gid.and_then(|id| g.get_group(id).cloned())
                        };

                        let Some(group) = target_group else {
                            shared.set_toast("未找到目标分组", true, false);
                            continue;
                        };
                        let Some(url) = group.subscription_url.clone().filter(|u| !u.trim().is_empty()) else {
                            shared.set_toast(format!("分组「{}」未配置订阅链接", group.name), true, false);
                            continue;
                        };

                        let proxy_url = if via_proxy {
                            match engine.status() {
                                EngineStatus::Running(s) => Some(format!("http://127.0.0.1:{}", s.http_port)),
                                EngineStatus::Stopped => None,
                            }
                        } else {
                            None
                        };

                        shared.set_busy(Some(format!("正在更新订阅「{}」...", group.name)));
                        let res = fetch_subscription(
                            group.id,
                            &url,
                            group.user_agent.as_deref(),
                            proxy_url.as_deref(),
                        )
                        .await;
                        shared.set_busy(None);

                        match res {
                            Ok(fetched) => {
                                let count = {
                                    let mut g = shared.state.lock().unwrap();
                                    g.replace_subscription_profiles(
                                        group.id,
                                        fetched.profiles,
                                        fetched.user_info,
                                    )
                                    .unwrap_or(0)
                                };
                                shared.logs.push(
                                    "sub",
                                    LogLevel::Info,
                                    format!("分组「{}」订阅更新成功，共 {count} 个节点", group.name),
                                );
                                shared.set_toast(
                                    format!("订阅「{}」更新完成（{count} 个节点）", group.name),
                                    false,
                                    false,
                                );
                                sync_all(&shared, &engine, &tray_tx, &store, true);
                            }
                            Err(e) => {
                                shared.logs.push("sub", LogLevel::Error, format!("订阅更新失败: {e}"));
                                shared.set_toast(format!("订阅更新失败: {e}"), true, false);
                            }
                        }
                    }
                    BackendCmd::TestGroupLatency(group_id) => {
                        let (state_copy, ids) = {
                            let g = shared.state.lock().unwrap();
                            let ids: Vec<Uuid> = g
                                .profiles
                                .iter()
                                .filter(|p| p.group_id == group_id)
                                .map(|p| p.id)
                                .collect();
                            (g.clone(), ids)
                        };
                        if ids.is_empty() {
                            continue;
                        }
                        shared.set_busy(Some(format!("正在测速 ({} 个节点)...", ids.len())));
                        let results = tcping_profiles(&state_copy, ids, Duration::from_secs(3), 16).await;
                        shared.set_busy(None);
                        {
                            let mut g = shared.state.lock().unwrap();
                            for (pid, ms) in results {
                                if let Some(p) = g.get_profile_mut(pid) {
                                    p.latency_ms = Some(ms);
                                }
                            }
                        }
                        shared.set_toast("TCPing 测速完成", false, false);
                        sync_all(&shared, &engine, &tray_tx, &store, true);
                    }
                    BackendCmd::TestSingleLatency(profile_id) => {
                        let state_copy = shared.state.lock().unwrap().clone();
                        let results =
                            tcping_profiles(&state_copy, vec![profile_id], Duration::from_secs(3), 1).await;
                        if let Some((pid, ms)) = results.into_iter().next() {
                            if let Some(p) = shared.state.lock().unwrap().get_profile_mut(pid) {
                                p.latency_ms = Some(ms);
                            }
                            let msg = if ms > 0 {
                                format!("节点延迟: {ms} ms")
                            } else {
                                "节点连接超时".to_string()
                            };
                            shared.set_toast(msg, ms < 0, false);
                            sync_all(&shared, &engine, &tray_tx, &store, true);
                        }
                    }
                    BackendCmd::SaveState(new_state) => {
                        let needs_reload = {
                            let prev = shared.state.lock().unwrap();
                            let active = prev.settings.system_proxy_enabled || prev.settings.tun_enabled;
                            active
                                && (prev.settings.mixed_port != new_state.settings.mixed_port
                                    || prev.settings.allow_lan != new_state.settings.allow_lan
                                    || prev.settings.tun_mtu != new_state.settings.tun_mtu
                                    || prev.settings.tun_stack != new_state.settings.tun_stack
                                    || prev.settings.dns_remote != new_state.settings.dns_remote
                                    || prev.settings.dns_direct != new_state.settings.dns_direct
                                    || prev.settings.ai_agent_optimize != new_state.settings.ai_agent_optimize
                                    || prev.settings.rule_set_dir != new_state.settings.rule_set_dir)
                        };
                        *shared.state.lock().unwrap() = new_state;
                        sync_all(&shared, &engine, &tray_tx, &store, true);
                        if needs_reload {
                            let _ = cmd_tx.send(BackendCmd::ReloadCore);
                        }
                    }
                    BackendCmd::RebindHotkeys(bindings) => {
                        {
                            let mut g = shared.state.lock().unwrap();
                            g.settings.hotkeys = bindings.clone();
                        }
                        tray_tx.send(TrayMsg::RebindHotkeys(bindings));
                        shared.set_toast("热键已更新并生效", false, false);
                        sync_all(&shared, &engine, &tray_tx, &store, true);
                    }
                    BackendCmd::RelaunchAsAdmin => {
                        // Persist state, stop cores, clear proxy, and RELEASE hotkeys before launching elevated instance
                        engine.stop().await;
                        let _ = disable_system_proxy();
                        {
                            let mut g = shared.state.lock().unwrap();
                            g.settings.dirty_system_proxy = false;
                            let _ = store.save(&g);
                        }
                        tray_tx.send(TrayMsg::Shutdown);
                        tokio::time::sleep(Duration::from_millis(120)).await;
                        match relaunch_as_admin("") {
                            Ok(()) => {
                                shared.quitting.store(true, Ordering::SeqCst);
                                if let Ok(ctx_g) = shared.egui_ctx.lock() {
                                    if let Some(ctx) = ctx_g.as_ref() {
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    }
                                }
                                std::process::exit(0);
                            }
                            Err(e) => {
                                shared.set_toast(format!("请求管理员权限失败: {e}"), true, false);
                            }
                        }
                    }
                    BackendCmd::Quit => {
                        info!("shutting down imoBox cleanly");
                        shared.quitting.store(true, Ordering::SeqCst);
                        engine.stop().await;
                        {
                            let mut g = shared.state.lock().unwrap();
                            if g.settings.system_proxy_enabled || g.settings.dirty_system_proxy {
                                let _ = disable_system_proxy();
                                g.settings.dirty_system_proxy = false;
                            }
                            let _ = store.save(&g);
                        }
                        tray_tx.send(TrayMsg::Shutdown);
                        if let Ok(ctx_g) = shared.egui_ctx.lock() {
                            if let Some(ctx) = ctx_g.as_ref() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                        // Ensure process exits cleanly even if viewport was hidden
                        std::process::exit(0);
                    }
                }
            }
        }
    }
}

fn resolve_or_pick_profile(state: &mut AppState) -> Option<Uuid> {
    if let Some(pid) = state.selected_profile_id {
        if state.get_profile(pid).is_some() {
            return Some(pid);
        }
    }
    let active_gid = state.active_group_id;
    let fallback = active_gid
        .and_then(|gid| state.profiles.iter().find(|p| p.group_id == gid).map(|p| p.id))
        .or_else(|| state.profiles.first().map(|p| p.id));
    if let Some(pid) = fallback {
        state.selected_profile_id = Some(pid);
    }
    fallback
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.0} KB", b / KB)
    }
}

pub fn build_chain_topology_hint(state: &AppState, hops: &[Uuid]) -> (String, bool) {
    if hops.is_empty() {
        return ("请至少按顺序添加 2 个节点（前置代理 -> 落地节点）".to_string(), false);
    }
    let mut parts = Vec::new();
    let mut cores = Vec::new();
    for &id in hops {
        if let Some(p) = state.get_profile(id) {
            let core = state.effective_core(p);
            cores.push(core);
            parts.push(format!("{} [{}]", p.name, core.display_name()));
        }
    }
    let has_cross_core = cores.windows(2).any(|w| w[0] != w[1]);
    let mode_tag = if hops.len() < 2 {
        "（需至少 2 跳）"
    } else if has_cross_core {
        " · 自动跨核本地桥接"
    } else {
        " · 同核原生单进程串联"
    };
    (format!("{}{}", parts.join("  →  "), mode_tag), has_cross_core)
}
