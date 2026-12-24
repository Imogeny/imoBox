#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backend;
mod fonts;
mod theme;
mod ui_chain;
mod ui_modals;
mod ui_node;

use std::sync::atomic::Ordering;
use std::time::Duration;

use egui::{Color32, RichText};
use egui_extras::{Column, TableBuilder};
use imobox_config::compile_plan;
use imobox_core::{AppState, CoreType, ProfileKind, RoutingMode};
use imobox_engine::log_buf::LogLevel;
use imobox_engine::{EngineStatus, LogEntry};
use tracing_subscriber::EnvFilter;
use uuid::Uuid;

use crate::backend::{spawn_backend, BackendCmd, BackendHandle, ToastMessage};
use crate::theme::{apply_light_theme, pill_badge, Palette};
use crate::ui_chain::{show_chain_editor, ChainEditorModal};
use crate::ui_modals::{show_group_editor, show_settings_modal, GroupEditorModal, SettingsModal};
use crate::ui_node::{show_node_editor, NodeEditorModal, NodeProtoTemplate};

struct ImoBoxApp {
    backend: BackendHandle,
    search_query: String,
    show_logs: bool,
    chain_modal: Option<ChainEditorModal>,
    node_modal: Option<NodeEditorModal>,
    group_modal: Option<GroupEditorModal>,
    settings_modal: Option<SettingsModal>,
    config_preview_modal: Option<(String, String)>,

    // Main-thread Tray & Hotkeys on macOS / Linux (AppKit requires NSStatusBar on main thread)
    #[cfg(not(windows))]
    tray: Option<imobox_platform::TrayController>,
    #[cfg(not(windows))]
    hotkeys: Option<imobox_platform::HotkeyController>,
    #[cfg(not(windows))]
    tray_rx: Option<std::sync::mpsc::Receiver<crate::backend::TrayMsg>>,

    // Frame-level revision caches -> 0 mutex locks & 0 deep clones during window resize/hover
    cached_ui_rev: u64,
    cached_state: AppState,
    cached_status: EngineStatus,
    cached_busy: Option<String>,
    cached_toast: Option<ToastMessage>,
    cached_log_rev: u64,
    cached_logs: Vec<LogEntry>,
    cached_filter_key: (u64, Uuid, String),
    cached_filtered_indices: Vec<usize>,
}

impl ImoBoxApp {
    fn new(cc: &eframe::CreationContext<'_>, mut backend: BackendHandle) -> Self {
        fonts::install_system_cjk_fonts(&cc.egui_ctx);
        apply_light_theme(&cc.egui_ctx);

        if let Ok(mut g) = backend.shared.egui_ctx.lock() {
            *g = Some(cc.egui_ctx.clone());
        }

        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(wh) = cc.window_handle() {
                if let RawWindowHandle::Win32(h) = wh.as_raw() {
                    backend.shared.set_hwnd(h.hwnd.get());
                }
            }
        }

        if !backend.shared.window_visible.load(Ordering::SeqCst) {
            backend.shared.set_window_visible(false);
        }

        let initial_state = backend.shared.state.lock().unwrap().clone();
        let initial_status = backend.shared.engine_status.lock().unwrap().clone();
        let initial_rev = backend.shared.ui_revision();

        #[cfg(not(windows))]
        let (tray, hotkeys, tray_rx) = {
            let rx = backend.tray_rx.take();
            let t = match imobox_platform::TrayController::new(&initial_state, None) {
                Ok(ctrl) => Some(ctrl),
                Err(e) => {
                    backend
                        .shared
                        .logs
                        .push("tray", LogLevel::Warn, format!("菜单栏图标初始化失败: {e}"));
                    None
                }
            };
            let hk = match imobox_platform::HotkeyController::new() {
                Ok(mut ctrl) => {
                    for w in ctrl.apply_bindings(&initial_state.settings.hotkeys) {
                        backend.shared.logs.push("hotkey", LogLevel::Warn, w);
                    }
                    Some(ctrl)
                }
                Err(e) => {
                    backend
                        .shared
                        .logs
                        .push("hotkey", LogLevel::Warn, format!("全局热键初始化失败: {e}"));
                    None
                }
            };
            (t, hk, rx)
        };

        #[cfg(windows)]
        let _ = &mut backend;

        Self {
            backend,
            search_query: String::new(),
            show_logs: false,
            chain_modal: None,
            node_modal: None,
            group_modal: None,
            settings_modal: None,
            config_preview_modal: None,
            #[cfg(not(windows))]
            tray,
            #[cfg(not(windows))]
            hotkeys,
            #[cfg(not(windows))]
            tray_rx,
            cached_ui_rev: initial_rev,
            cached_state: initial_state,
            cached_status: initial_status,
            cached_busy: None,
            cached_toast: None,
            cached_log_rev: u64::MAX,
            cached_logs: Vec::new(),
            cached_filter_key: (u64::MAX, Uuid::nil(), String::new()),
            cached_filtered_indices: Vec::new(),
        }
    }

    #[cfg(not(windows))]
    fn poll_main_thread_tray_and_hotkeys(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.tray_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    crate::backend::TrayMsg::Sync {
                        state,
                        running_core,
                    } => {
                        if let Some(t) = &mut self.tray {
                            t.sync_state(&state, running_core);
                        }
                    }
                    crate::backend::TrayMsg::RebindHotkeys(bindings) => {
                        if let Some(hk) = &mut self.hotkeys {
                            for w in hk.apply_bindings(&bindings) {
                                self.backend.shared.logs.push("hotkey", LogLevel::Warn, w);
                            }
                        }
                    }
                    crate::backend::TrayMsg::Shutdown => {
                        if let Some(hk) = &mut self.hotkeys {
                            hk.unregister_all();
                        }
                        self.tray = None;
                    }
                }
            }
        }
        if let Some(t) = &self.tray {
            for action in t.poll_actions() {
                self.backend.send(crate::backend::map_tray_action(action));
            }
        }
        if let Some(hk) = &self.hotkeys {
            for act in hk.poll_actions() {
                self.backend.send(crate::backend::map_hotkey_action(act));
            }
        }
        if self.tray.is_some() || self.hotkeys.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn refresh_caches(&mut self) {
        let rev = self.backend.shared.ui_revision();
        if rev != self.cached_ui_rev {
            self.cached_state = self.backend.shared.state.lock().unwrap().clone();
            self.cached_status = self.backend.shared.engine_status.lock().unwrap().clone();
            self.cached_busy = self.backend.shared.busy_label.lock().unwrap().clone();
            self.cached_toast = self.backend.shared.toast.lock().unwrap().clone();
            self.cached_ui_rev = rev;
        }

        if self.show_logs {
            let log_rev = self.backend.shared.logs.revision();
            if log_rev != self.cached_log_rev {
                self.cached_logs = self.backend.shared.logs.snapshot();
                self.cached_log_rev = log_rev;
            }
        }
    }

    fn ensure_filtered_indices(&mut self, active_group_id: Uuid) {
        let key_changed = self.cached_filter_key.0 != self.cached_ui_rev
            || self.cached_filter_key.1 != active_group_id
            || self.cached_filter_key.2 != self.search_query;
        if !key_changed {
            return;
        }

        let query = self.search_query.trim().to_lowercase();
        self.cached_filtered_indices.clear();
        for (idx, p) in self.cached_state.profiles.iter().enumerate() {
            if p.group_id != active_group_id {
                continue;
            }
            if query.is_empty()
                || p.name.to_lowercase().contains(&query)
                || p.type_label().to_lowercase().contains(&query)
                || p.endpoint_display().to_lowercase().contains(&query)
            {
                self.cached_filtered_indices.push(idx);
            }
        }
        self.cached_filter_key = (self.cached_ui_rev, active_group_id, self.search_query.clone());
    }
}

impl eframe::App for ImoBoxApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(not(windows))]
        self.poll_main_thread_tray_and_hotkeys(ctx);

        self.refresh_caches();

        // Intercept close button -> hide to tray via Win32 HWND and trim working set
        if ctx.input(|i| i.viewport().close_requested()) {
            let quitting = self.backend.shared.quitting.load(Ordering::SeqCst);
            if !quitting && self.cached_state.settings.close_to_tray {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.backend.shared.set_window_visible(false);
                return;
            } else if !quitting {
                self.backend.send(BackendCmd::Quit);
            }
        }

        let active_group_id = self
            .cached_state
            .active_group_id
            .or_else(|| self.cached_state.groups.first().map(|g| g.id))
            .unwrap_or_else(Uuid::nil);

        self.ensure_filtered_indices(active_group_id);

        let state = &self.cached_state;
        let engine_status = &self.cached_status;
        let busy = &self.cached_busy;
        let core_locked = state.settings.system_proxy_enabled
            || state.settings.tun_enabled
            || matches!(engine_status, EngineStatus::Running(_));

        // 1. Clean Top Toolbar (no top-left brand text; soft rounded pill controls)
        let toolbar_frame = egui::Frame::NONE
            .fill(Palette::SURFACE)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .stroke(egui::Stroke::new(1.0_f32, Palette::BORDER));
        egui::TopBottomPanel::top("top_toolbar")
            .frame(toolbar_frame)
            .show_separator_line(false)
            .show(ctx, |ui| {
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        // Group switcher
                        let active_group = state.get_group(active_group_id);
                        let active_group_label = active_group
                            .map(|g| format!("{}  ({})", g.name, state.profiles_in_group(g.id).len()))
                            .unwrap_or_else(|| "默认分组".to_string());

                        egui::ComboBox::from_id_salt("active_group_combo")
                            .selected_text(RichText::new(active_group_label).strong())
                            .width(185.0)
                            .show_ui(ui, |ui| {
                                for g in &state.groups {
                                    let cnt = state.profiles_in_group(g.id).len();
                                    let lbl =
                                        format!("{} [{}] ({cnt})", g.name, g.core.display_name());
                                    if ui.selectable_label(g.id == active_group_id, lbl).clicked() {
                                        let mut next = state.clone();
                                        next.active_group_id = Some(g.id);
                                        self.backend.send(BackendCmd::SaveState(next));
                                    }
                                }
                                ui.separator();
                                if ui.button("➕ 新建分组").clicked() {
                                    self.group_modal = Some(GroupEditorModal::new_group());
                                    ui.close_menu();
                                }
                                if let Some(grp) = active_group {
                                    if ui.button("✎ 编辑当前分组").clicked() {
                                        self.group_modal = Some(GroupEditorModal::from_group(grp));
                                        ui.close_menu();
                                    }
                                }
                            });

                        // Per-group core quick toggle pill (locked while proxy / TUN / engine is active)
                        if let Some(grp) = active_group {
                            let next_core = match grp.core {
                                CoreType::SingBox => CoreType::Xray,
                                CoreType::Xray => CoreType::SingBox,
                            };
                            let (core_bg, core_fg) = if core_locked {
                                (Palette::SLATE_SOFT, Palette::TEXT_MUTED)
                            } else {
                                match grp.core {
                                    CoreType::SingBox => (Palette::GREEN_SOFT, Palette::GREEN),
                                    CoreType::Xray => (Palette::PURPLE_SOFT, Palette::PURPLE),
                                }
                            };
                            let resp = ui
                                .add_enabled(
                                    !core_locked,
                                    egui::Button::new(
                                        RichText::new(grp.core.display_name())
                                            .color(core_fg)
                                            .strong(),
                                    )
                                    .fill(core_bg)
                                    .stroke(egui::Stroke::NONE)
                                    .corner_radius(egui::CornerRadius::same(12)),
                                )
                                .on_hover_text("点击切换当前分组默认内核")
                                .on_disabled_hover_text("代理或 TUN 运行中，关闭后可切换内核");
                            if resp.clicked() {
                                let mut next = state.clone();
                                if let Some(g) = next.get_group_mut(grp.id) {
                                    g.core = next_core;
                                }
                                self.backend.send(BackendCmd::SaveState(next));
                            }
                        }

                        ui.add_space(2.0);

                        // Primary "节点配置" dropdown pill
                        let prev_fill = ui.visuals().widgets.inactive.weak_bg_fill;
                        let prev_stroke = ui.visuals().widgets.inactive.bg_stroke;
                        ui.visuals_mut().widgets.inactive.weak_bg_fill = Palette::BLUE_SOFT;
                        ui.visuals_mut().widgets.inactive.bg_stroke =
                            egui::Stroke::new(1.0_f32, Color32::from_rgb(191, 219, 254));
                        ui.menu_button(
                            RichText::new("＋ 节点配置")
                                .color(Palette::BLUE)
                                .strong(),
                            |ui| {
                                ui.set_min_width(190.0);
                                if ui.button("📋 从剪贴板导入").clicked() {
                                    self.backend.send(BackendCmd::ImportClipboard);
                                    ui.close_menu();
                                }
                                if ui.button("🌐 URL 订阅导入").clicked() {
                                    self.group_modal =
                                        Some(GroupEditorModal::new_subscription_import());
                                    ui.close_menu();
                                }
                                ui.separator();
                                for proto in NodeProtoTemplate::all() {
                                    if ui
                                        .button(format!("✚ 新建 {} 节点", proto.label()))
                                        .clicked()
                                    {
                                        self.node_modal = Some(NodeEditorModal::new_template(
                                            active_group_id,
                                            proto,
                                        ));
                                        ui.close_menu();
                                    }
                                }
                                ui.separator();
                                if ui.button("🔗 新建链式代理").clicked() {
                                    self.chain_modal =
                                        Some(ChainEditorModal::new_for_group(active_group_id));
                                    ui.close_menu();
                                }
                            },
                        );
                        ui.visuals_mut().widgets.inactive.weak_bg_fill = prev_fill;
                        ui.visuals_mut().widgets.inactive.bg_stroke = prev_stroke;

                        if ui
                            .add(
                                egui::Button::new("🔄 更新订阅")
                                    .corner_radius(egui::CornerRadius::same(10)),
                            )
                            .clicked()
                        {
                            self.backend.send(BackendCmd::UpdateSubscription {
                                group_id: active_group_id,
                                via_proxy: false,
                            });
                        }

                        if ui
                            .add(
                                egui::Button::new("⚡ 测速")
                                    .corner_radius(egui::CornerRadius::same(10)),
                            )
                            .clicked()
                        {
                            self.backend
                                .send(BackendCmd::TestGroupLatency(active_group_id));
                        }
                    },
                    |ui| {
                        if ui
                            .add(
                                egui::Button::new("⚙ 设置")
                                    .corner_radius(egui::CornerRadius::same(10)),
                            )
                            .clicked()
                        {
                            self.settings_modal = Some(SettingsModal::from_state(state));
                        }
                        // Compact pill search bar matching toolbar button height (30px)
                        egui::Frame::NONE
                            .fill(Palette::SURFACE_SUBTLE)
                            .stroke(egui::Stroke::new(1.0_f32, Palette::BORDER_STRONG))
                            .corner_radius(egui::CornerRadius::same(15))
                            .inner_margin(egui::Margin::symmetric(10, 0))
                            .show(ui, |ui| {
                                ui.set_height(28.0);
                                ui.horizontal_centered(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.search_query)
                                            .frame(false)
                                            .hint_text("🔍")
                                            .desired_width(126.0),
                                    );
                                    if !self.search_query.is_empty()
                                        && ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("✕")
                                                        .size(12.0)
                                                        .color(Palette::TEXT_MUTED),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                    {
                                        self.search_query.clear();
                                    }
                                });
                            });
                    },
                );
            });

        // 2. Bottom Control Dock (declared FIRST so log_drawer stacks cleanly directly above it)
        let dock_frame = egui::Frame::NONE
            .fill(Palette::SURFACE)
            .inner_margin(egui::Margin::symmetric(14, 9))
            .stroke(egui::Stroke::new(1.0_f32, Palette::BORDER));
        egui::TopBottomPanel::bottom("status_bar")
            .frame(dock_frame)
            .show_separator_line(false)
            .show(ctx, |ui| {
                // Toast notification pill banner
                if let Some(toast) = &self.cached_toast {
                    if toast.created_at.elapsed() < Duration::from_secs(7) {
                        let (bg, fg) = if toast.is_error {
                            (Palette::RED_SOFT, Palette::RED)
                        } else {
                            (Palette::GREEN_SOFT, Palette::GREEN)
                        };
                        egui::Frame::NONE
                            .fill(bg)
                            .corner_radius(egui::CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(10, 5))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&toast.text).color(fg).strong());
                                    if toast.needs_admin_cta {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("🛡 以管理员重启")
                                                        .color(Color32::WHITE)
                                                        .strong(),
                                                )
                                                .fill(Palette::BLUE_BG)
                                                .stroke(egui::Stroke::NONE)
                                                .corner_radius(egui::CornerRadius::same(10)),
                                            )
                                            .clicked()
                                        {
                                            self.backend.send(BackendCmd::RelaunchAsAdmin);
                                        }
                                    }
                                });
                            });
                        ui.add_space(6.0);
                    }
                }

                egui::Sides::new().show(
                    ui,
                    |ui| {
                        match &engine_status {
                            EngineStatus::Running(snap) => {
                                pill_badge(ui, "● 运行中", Palette::GREEN_SOFT, Palette::GREEN);
                                ui.label(
                                    RichText::new(&snap.profile_name)
                                        .strong()
                                        .color(Palette::TEXT_PRIMARY),
                                );
                                pill_badge(
                                    ui,
                                    snap.primary_core.display_name(),
                                    match snap.primary_core {
                                        CoreType::SingBox => Palette::GREEN_SOFT,
                                        CoreType::Xray => Palette::PURPLE_SOFT,
                                    },
                                    match snap.primary_core {
                                        CoreType::SingBox => Palette::GREEN,
                                        CoreType::Xray => Palette::PURPLE,
                                    },
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "SOCKS:{} · HTTP:{}",
                                        snap.socks_port, snap.http_port
                                    ))
                                    .size(12.5)
                                    .color(Palette::TEXT_MUTED),
                                );
                                if snap.is_cross_core {
                                    pill_badge(
                                        ui,
                                        &format!("跨核 {} 进程", snap.process_count),
                                        Palette::BLUE_SOFT,
                                        Palette::BLUE,
                                    );
                                }
                            }
                            EngineStatus::Stopped => {
                                pill_badge(ui, "○ 待机", Palette::SLATE_SOFT, Palette::TEXT_MUTED);
                                if let Some(sel) = state
                                    .selected_profile_id
                                    .and_then(|id| state.get_profile(id))
                                {
                                    ui.label(
                                        RichText::new(format!("已选: {}", sel.name))
                                            .color(Palette::TEXT_PRIMARY),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new("开启系统代理或 TUN 即自动启动内核")
                                            .size(13.0)
                                            .color(Palette::TEXT_MUTED),
                                    );
                                }
                            }
                        }

                        if state.settings.ai_agent_optimize {
                            pill_badge(ui, "AI 优化", Palette::BLUE_SOFT, Palette::BLUE);
                        }

                        if let Some(b) = &busy {
                            ui.spinner();
                            ui.label(RichText::new(b).color(Palette::AMBER).strong());
                        }
                    },
                    |ui| {
                        // Log drawer toggle pill
                        let log_btn = egui::Button::new(
                            RichText::new(if self.show_logs { "日志 ▼" } else { "日志 ▲" })
                                .color(if self.show_logs {
                                    Palette::BLUE
                                } else {
                                    Palette::TEXT_PRIMARY
                                })
                                .strong(),
                        )
                        .fill(if self.show_logs {
                            Palette::BLUE_SOFT
                        } else {
                            Palette::SLATE_SOFT
                        })
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(egui::CornerRadius::same(14));
                        if ui.add(log_btn).clicked() {
                            self.show_logs = !self.show_logs;
                        }

                        // Routing mode selector
                        let mut mode = state.settings.routing_mode;
                        egui::ComboBox::from_id_salt("status_routing_mode")
                            .selected_text(mode.label_zh())
                            .width(98.0)
                            .show_ui(ui, |ui| {
                                for m in RoutingMode::all() {
                                    if ui.selectable_value(&mut mode, m, m.label_zh()).clicked() {
                                        self.backend.send(BackendCmd::SetRoutingMode(m));
                                    }
                                }
                            });

                        // TUN pill switch (auto-starts core on ON, auto-stops core when both switches OFF)
                        let tun_on = state.settings.tun_enabled;
                        let tun_btn = egui::Button::new(
                            RichText::new(if tun_on { "TUN · 开" } else { "TUN · 关" })
                                .color(if tun_on {
                                    Color32::WHITE
                                } else {
                                    Palette::TEXT_PRIMARY
                                })
                                .strong(),
                        )
                        .fill(if tun_on {
                            Palette::GREEN_BG
                        } else {
                            Palette::BTN_OFF_BG
                        })
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(egui::CornerRadius::same(16));
                        let tun_tip = if state.settings.hotkeys.toggle_tun.trim().is_empty() {
                            "开启自动启动内核，关闭系统代理与 TUN 后自动卸载内核".to_string()
                        } else {
                            format!(
                                "热键: {} · 开启即启动内核，全部关闭即卸载",
                                state.settings.hotkeys.toggle_tun
                            )
                        };
                        if ui.add(tun_btn).on_hover_text(tun_tip).clicked() {
                            self.backend.send(BackendCmd::ToggleTun);
                        }

                        // System Proxy pill switch (auto-starts core on ON, auto-stops core when both switches OFF)
                        let sp_on = state.settings.system_proxy_enabled;
                        let sp_btn = egui::Button::new(
                            RichText::new(if sp_on {
                                "系统代理 · 开"
                            } else {
                                "系统代理 · 关"
                            })
                            .color(if sp_on {
                                Color32::WHITE
                            } else {
                                Palette::TEXT_PRIMARY
                            })
                            .strong(),
                        )
                        .fill(if sp_on {
                            Palette::BLUE_BG
                        } else {
                            Palette::BTN_OFF_BG
                        })
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(egui::CornerRadius::same(16));
                        let sp_tip = if state.settings.hotkeys.toggle_system_proxy.trim().is_empty()
                        {
                            "开启自动启动内核，关闭系统代理与 TUN 后自动卸载内核".to_string()
                        } else {
                            format!(
                                "热键: {} · 开启即启动内核，全部关闭即卸载",
                                state.settings.hotkeys.toggle_system_proxy
                            )
                        };
                        if ui.add(sp_btn).on_hover_text(sp_tip).clicked() {
                            self.backend.send(BackendCmd::ToggleSystemProxy);
                        }
                    },
                );
            });

        // 2b. Resizable Log Drawer (docked directly above status_bar; drag top border to stretch)
        if self.show_logs {
            let max_log_h = (ctx.screen_rect().height() * 0.65).max(200.0);
            let log_frame = egui::Frame::NONE
                .fill(Palette::SURFACE)
                .inner_margin(egui::Margin::symmetric(14, 8))
                .stroke(egui::Stroke::new(1.0_f32, Palette::BORDER));
            egui::TopBottomPanel::bottom("log_drawer")
                .resizable(true)
                .default_height(220.0)
                .min_height(110.0)
                .max_height(max_log_h)
                .frame(log_frame)
                .show_separator_line(false)
                .show(ctx, |ui| {
                    // Subtle centered visual drag indicator pill
                    ui.vertical_centered(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(40.0, 4.0), egui::Sense::hover());
                        ui.painter().rect_filled(
                            rect,
                            egui::CornerRadius::same(2),
                            Palette::BORDER_STRONG,
                        );
                    });
                    ui.add_space(4.0);

                    egui::Sides::new().show(
                        ui,
                        |ui| {
                            ui.label(RichText::new("实时日志").strong().size(15.0));
                            pill_badge(
                                ui,
                                &format!("{} 条", self.cached_logs.len()),
                                Palette::SLATE_SOFT,
                                Palette::TEXT_MUTED,
                            );
                            if ui
                                .add(
                                    egui::Button::new("📋 复制")
                                        .corner_radius(egui::CornerRadius::same(10)),
                                )
                                .clicked()
                            {
                                let all_text = self.backend.shared.logs.format_all_plain();
                                if all_text.is_empty() {
                                    self.backend.shared.set_toast(
                                        "当前暂无日志可复制",
                                        true,
                                        false,
                                    );
                                } else if let Ok(mut cb) = arboard::Clipboard::new() {
                                    if cb.set_text(all_text).is_ok() {
                                        self.backend.shared.set_toast(
                                            "已复制全部日志到剪贴板",
                                            false,
                                            false,
                                        );
                                    }
                                }
                            }
                            if ui
                                .add(
                                    egui::Button::new("🗑 清空")
                                        .corner_radius(egui::CornerRadius::same(10)),
                                )
                                .clicked()
                            {
                                self.backend.shared.logs.clear();
                                self.cached_logs.clear();
                            }
                            ui.label(
                                RichText::new("级别:")
                                    .size(13.0)
                                    .color(Palette::TEXT_MUTED),
                            );
                            let mut lvl = state.settings.log_level.clone();
                            egui::ComboBox::from_id_salt("log_level_quick")
                                .selected_text(&lvl)
                                .width(86.0)
                                .show_ui(ui, |ui| {
                                    for opt in ["warning", "info", "debug", "error"] {
                                        if ui
                                            .selectable_value(&mut lvl, opt.to_string(), opt)
                                            .clicked()
                                        {
                                            self.backend
                                                .send(BackendCmd::SetLogLevel(opt.to_string()));
                                        }
                                    }
                                });
                        },
                        |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("✕").color(Palette::TEXT_MUTED).strong(),
                                    )
                                    .fill(Palette::SLATE_SOFT)
                                    .stroke(egui::Stroke::NONE)
                                    .corner_radius(egui::CornerRadius::same(10)),
                                )
                                .on_hover_text("收起日志面板")
                                .clicked()
                            {
                                self.show_logs = false;
                            }
                        },
                    );
                    ui.add_space(6.0);

                    egui::Frame::NONE
                        .fill(Palette::SURFACE_SUBTLE)
                        .stroke(egui::Stroke::new(1.0_f32, Palette::BORDER))
                        .corner_radius(egui::CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("log_drawer_scroll")
                                .auto_shrink([false, false])
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    for e in &self.cached_logs {
                                        let color = match e.level {
                                            LogLevel::Error => Palette::RED,
                                            LogLevel::Warn => Palette::AMBER,
                                            LogLevel::Info => Palette::BLUE,
                                            LogLevel::Core => Palette::LOG_CORE,
                                        };
                                        ui.label(
                                            RichText::new(format!(
                                                "[{}] [{}] {}",
                                                e.timestamp.format("%H:%M:%S"),
                                                e.source,
                                                e.message
                                            ))
                                            .monospace()
                                            .size(13.0)
                                            .color(color),
                                        );
                                    }
                                });
                        });
                });
        }

        // 3. Central Elevated Node Card (zero allocations per resize frame)
        let central_frame = egui::Frame::NONE
            .fill(Palette::CANVAS_BG)
            .inner_margin(egui::Margin::same(12));
        egui::CentralPanel::default()
            .frame(central_frame)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(Palette::SURFACE)
                    .stroke(egui::Stroke::new(1.0_f32, Palette::BORDER))
                    .corner_radius(egui::CornerRadius::same(14))
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        if self.cached_filtered_indices.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(96.0);
                                ui.label(
                                    RichText::new("当前分组暂无节点")
                                        .size(18.0)
                                        .color(Palette::TEXT_PRIMARY)
                                        .strong(),
                                );
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(
                                        "点击上方「＋ 节点配置」导入剪贴板、URL 订阅，或手动新建节点与链式代理",
                                    )
                                    .color(Palette::TEXT_MUTED),
                                );
                                ui.add_space(18.0);
                                ui.horizontal(|ui| {
                                    ui.add_space((ui.available_width() - 360.0).max(0.0) / 2.0);
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("📋 从剪贴板导入")
                                                    .color(Color32::WHITE)
                                                    .strong(),
                                            )
                                            .fill(Palette::BLUE_BG)
                                            .stroke(egui::Stroke::NONE)
                                            .corner_radius(egui::CornerRadius::same(12)),
                                        )
                                        .clicked()
                                    {
                                        self.backend.send(BackendCmd::ImportClipboard);
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new("🌐 URL 订阅导入")
                                                .corner_radius(egui::CornerRadius::same(12)),
                                        )
                                        .clicked()
                                    {
                                        self.group_modal =
                                            Some(GroupEditorModal::new_subscription_import());
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new("🔗 新建链式代理")
                                                .corner_radius(egui::CornerRadius::same(12)),
                                        )
                                        .clicked()
                                    {
                                        self.chain_modal = Some(ChainEditorModal::new_for_group(
                                            active_group_id,
                                        ));
                                    }
                                });
                            });
                        } else {
                            let mut next_chain_modal = None;
                            let mut next_node_modal = None;
                            let mut next_preview_modal = None;
                            render_profile_table(
                                ui,
                                &self.cached_state,
                                &self.cached_status,
                                &self.cached_filtered_indices,
                                &self.backend,
                                core_locked,
                                &mut next_chain_modal,
                                &mut next_node_modal,
                                &mut next_preview_modal,
                            );
                            if next_chain_modal.is_some() {
                                self.chain_modal = next_chain_modal;
                            }
                            if next_node_modal.is_some() {
                                self.node_modal = next_node_modal;
                            }
                            if next_preview_modal.is_some() {
                                self.config_preview_modal = next_preview_modal;
                            }
                        }
                    });
            });

        // 4. Modals
        if let Some(mut modal) = self.chain_modal.take() {
            if show_chain_editor(ctx, &mut modal, &self.cached_state, &self.backend) {
                self.chain_modal = Some(modal);
            }
        }
        if let Some(mut modal) = self.node_modal.take() {
            if show_node_editor(ctx, &mut modal, &self.cached_state, &self.backend) {
                self.node_modal = Some(modal);
            }
        }
        if let Some(mut modal) = self.group_modal.take() {
            if show_group_editor(ctx, &mut modal, &self.cached_state, &self.backend, core_locked) {
                self.group_modal = Some(modal);
            }
        }
        if let Some(mut modal) = self.settings_modal.take() {
            if show_settings_modal(ctx, &mut modal, &self.cached_state, &self.backend, core_locked) {
                self.settings_modal = Some(modal);
            }
        }
        if let Some((title, json_text)) = self.config_preview_modal.take() {
            let mut open = true;
            egui::Window::new(format!("内核配置预览 · {title}"))
                .collapsible(false)
                .resizable(true)
                .default_width(680.0)
                .default_height(500.0)
                .open(&mut open)
                .show(ctx, |ui| {
                    if ui.button("📋 复制配置").clicked() {
                        if let Ok(mut cb) = arboard::Clipboard::new() {
                            let _ = cb.set_text(json_text.clone());
                            self.backend
                                .shared
                                .set_toast("已复制内核 JSON 到剪贴板", false, false);
                        }
                    }
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let mut buf = json_text.clone();
                        ui.add(
                            egui::TextEdit::multiline(&mut buf)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY),
                        );
                    });
                });
            if open {
                self.config_preview_modal = Some((title, json_text));
            }
        }

        // Reactive zero-idle-CPU scheduling: only schedule periodic repaints when needed
        if self.backend.shared.window_visible.load(Ordering::SeqCst) {
            let has_active_toast = self
                .cached_toast
                .as_ref()
                .map(|t| t.created_at.elapsed() < Duration::from_secs(7))
                .unwrap_or(false);
            if self.cached_busy.is_some() {
                ctx.request_repaint_after(Duration::from_millis(120));
            } else if self.show_logs || has_active_toast {
                ctx.request_repaint_after(Duration::from_millis(350));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_profile_table(
    ui: &mut egui::Ui,
    state: &AppState,
    engine_status: &EngineStatus,
    filtered_indices: &[usize],
    backend: &BackendHandle,
    core_locked: bool,
    chain_modal_out: &mut Option<ChainEditorModal>,
    node_modal_out: &mut Option<NodeEditorModal>,
    preview_modal_out: &mut Option<(String, String)>,
) {
        let running_id = match engine_status {
            EngineStatus::Running(s) => Some(s.profile_id),
            EngineStatus::Stopped => None,
        };

        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(44.0)) // Status
            .column(Column::remainder().at_least(200.0)) // Name
            .column(Column::initial(114.0).at_least(88.0)) // Protocol
            .column(Column::remainder().at_least(200.0)) // Address / Chain path
            .column(Column::initial(104.0).at_least(84.0)) // Core
            .column(Column::initial(90.0).at_least(72.0)) // Latency
            .sense(egui::Sense::click())
            .header(34.0, |mut header| {
                header.col(|ui| {
                    ui.label(RichText::new("状态").size(13.0).color(Palette::TEXT_MUTED).strong());
                });
                header.col(|ui| {
                    ui.label(RichText::new("名称").size(13.0).color(Palette::TEXT_MUTED).strong());
                });
                header.col(|ui| {
                    ui.label(RichText::new("协议").size(13.0).color(Palette::TEXT_MUTED).strong());
                });
                header.col(|ui| {
                    ui.label(
                        RichText::new("地址 / 链式路径")
                            .size(13.0)
                            .color(Palette::TEXT_MUTED)
                            .strong(),
                    );
                });
                header.col(|ui| {
                    ui.label(RichText::new("内核").size(13.0).color(Palette::TEXT_MUTED).strong());
                });
                header.col(|ui| {
                    ui.label(RichText::new("延迟").size(13.0).color(Palette::TEXT_MUTED).strong());
                });
            })
            .body(|mut body| {
                for &idx in filtered_indices {
                    let p = &state.profiles[idx];
                    let is_selected = state.selected_profile_id == Some(p.id);
                    let is_running = running_id == Some(p.id);

                    body.row(36.0, |mut row| {
                        row.set_selected(is_selected);

                        // Col 0: Status
                        row.col(|ui| {
                            if is_running {
                                ui.label(
                                    RichText::new("●")
                                        .size(16.0)
                                        .color(Palette::GREEN)
                                        .strong(),
                                );
                            } else if is_selected {
                                ui.label(
                                    RichText::new("●")
                                        .size(12.0)
                                        .color(Palette::BLUE)
                                        .strong(),
                                );
                            }
                        });

                        // Col 1: Name
                        row.col(|ui| {
                            let text = if is_running {
                                RichText::new(&p.name)
                                    .strong()
                                    .color(Palette::GREEN)
                            } else if is_selected {
                                RichText::new(&p.name)
                                    .strong()
                                    .color(Palette::TEXT_PRIMARY)
                            } else {
                                RichText::new(&p.name).color(Palette::TEXT_PRIMARY)
                            };
                            ui.label(text);
                        });

                        // Col 2: Protocol / Chain pill badge
                        row.col(|ui| {
                            let (bg, fg) = if p.is_chain() {
                                (Palette::BLUE_SOFT, Palette::BLUE)
                            } else {
                                (Palette::PURPLE_SOFT, Palette::PURPLE)
                            };
                            pill_badge(ui, &p.type_label(), bg, fg);
                        });

                        // Col 3: Endpoint or chain summary
                        row.col(|ui| {
                            let desc = match &p.kind {
                                ProfileKind::Node(n) => n.endpoint_display(),
                                ProfileKind::Chain(c) => {
                                    let names: Vec<String> = c
                                        .hops
                                        .iter()
                                        .map(|id| {
                                            state
                                                .get_profile(*id)
                                                .map(|h| h.name.clone())
                                                .unwrap_or_else(|| "?".to_string())
                                        })
                                        .collect();
                                    names.join(" → ")
                                }
                            };
                            ui.label(RichText::new(desc).color(Palette::TEXT_MUTED));
                        });

                        // Col 4: Effective core pill badge
                        row.col(|ui| {
                            let (label, bg, fg) = match &p.kind {
                                ProfileKind::Node(_) => {
                                    let c = state.effective_core(p);
                                    let (b, f) = match c {
                                        CoreType::SingBox => (Palette::GREEN_SOFT, Palette::GREEN),
                                        CoreType::Xray => (Palette::PURPLE_SOFT, Palette::PURPLE),
                                    };
                                    (c.display_name().to_string(), b, f)
                                }
                                ProfileKind::Chain(c) => {
                                    let (_, is_cross) =
                                        crate::backend::build_chain_topology_hint(state, &c.hops);
                                    if is_cross {
                                        (
                                            "双核桥接".to_string(),
                                            Palette::BLUE_SOFT,
                                            Palette::BLUE,
                                        )
                                    } else {
                                        let first_core = c
                                            .hops
                                            .first()
                                            .and_then(|id| state.get_profile(*id))
                                            .map(|h| state.effective_core(h))
                                            .unwrap_or(CoreType::SingBox);
                                        let (b, f) = match first_core {
                                            CoreType::SingBox => {
                                                (Palette::GREEN_SOFT, Palette::GREEN)
                                            }
                                            CoreType::Xray => {
                                                (Palette::PURPLE_SOFT, Palette::PURPLE)
                                            }
                                        };
                                        (first_core.display_name().to_string(), b, f)
                                    }
                                }
                            };
                            pill_badge(ui, &label, bg, fg);
                        });

                        // Col 5: Latency pill badge
                        row.col(|ui| match p.latency_ms {
                            Some(ms) if ms > 0 => {
                                let (bg, fg) = if ms < 150 {
                                    (Palette::GREEN_SOFT, Palette::GREEN)
                                } else if ms < 400 {
                                    (Palette::AMBER_SOFT, Palette::AMBER)
                                } else {
                                    (Palette::RED_SOFT, Palette::RED)
                                };
                                pill_badge(ui, &format!("{ms} ms"), bg, fg);
                            }
                            Some(-1) => {
                                pill_badge(ui, "超时", Palette::RED_SOFT, Palette::RED);
                            }
                            _ => {
                                ui.label(RichText::new("—").color(Palette::TEXT_MUTED));
                            }
                        });

                        let resp = row.response();
                        if resp.double_clicked() {
                            backend.send(BackendCmd::StartProfile(p.id));
                        } else if resp.clicked() {
                            let mut next = state.clone();
                            next.selected_profile_id = Some(p.id);
                            backend.send(BackendCmd::SaveState(next));
                        }

                        resp.context_menu(|ui| {
                            if ui.button("▶ 连接此节点").clicked() {
                                backend.send(BackendCmd::StartProfile(p.id));
                                ui.close_menu();
                            }
                            if ui.button("⚡ 测试延迟").clicked() {
                                backend.send(BackendCmd::TestSingleLatency(p.id));
                                ui.close_menu();
                            }
                            if p.is_chain() {
                                if ui.button("✎ 编辑链式代理").clicked() {
                                    *chain_modal_out = ChainEditorModal::edit_existing(p);
                                    ui.close_menu();
                                }
                            } else {
                                if let Some(editor) = NodeEditorModal::from_profile(p) {
                                    if ui.button("✎ 编辑节点").clicked() {
                                        *node_modal_out = Some(editor);
                                        ui.close_menu();
                                    }
                                }
                                ui.add_enabled_ui(!core_locked, |ui| {
                                    ui.menu_button("节点内核覆盖", |ui| {
                                        let current = p.core_override;
                                        if ui
                                            .selectable_label(current.is_none(), "跟随分组默认")
                                            .clicked()
                                        {
                                            let mut next = state.clone();
                                            if let Some(target) = next.get_profile_mut(p.id) {
                                                target.core_override = None;
                                            }
                                            backend.send(BackendCmd::SaveState(next));
                                            ui.close_menu();
                                        }
                                        if ui
                                            .selectable_label(
                                                current == Some(CoreType::SingBox),
                                                "强制 sing-box",
                                            )
                                            .clicked()
                                        {
                                            let mut next = state.clone();
                                            if let Some(target) = next.get_profile_mut(p.id) {
                                                target.core_override = Some(CoreType::SingBox);
                                            }
                                            backend.send(BackendCmd::SaveState(next));
                                            ui.close_menu();
                                        }
                                        if ui
                                            .selectable_label(
                                                current == Some(CoreType::Xray),
                                                "强制 Xray",
                                            )
                                            .clicked()
                                        {
                                            let mut next = state.clone();
                                            if let Some(target) = next.get_profile_mut(p.id) {
                                                target.core_override = Some(CoreType::Xray);
                                            }
                                            backend.send(BackendCmd::SaveState(next));
                                            ui.close_menu();
                                        }
                                    });
                                })
                                .response
                                .on_disabled_hover_text("已开启代理或 TUN，请先关闭后再修改内核");
                            }

                            if let Some(uri) = &p.raw_uri {
                                if ui.button("📋 复制分享链接").clicked() {
                                    if let Ok(mut cb) = arboard::Clipboard::new() {
                                        let _ = cb.set_text(uri.clone());
                                        backend
                                            .shared
                                            .set_toast("已复制节点链接到剪贴板", false, false);
                                    }
                                    ui.close_menu();
                                }
                            }

                            if ui.button("🔍 预览内核 JSON").clicked() {
                                let mut next_port = 41000u16;
                                let preview = match compile_plan(state, p.id, None, None, || {
                                    let v = next_port;
                                    next_port += 1;
                                    Ok(v)
                                }) {
                                    Ok(plan) => plan
                                        .processes
                                        .iter()
                                        .map(|spec| {
                                            format!(
                                                "// === {} ({}) ===\n{}",
                                                spec.id,
                                                spec.core.display_name(),
                                                serde_json::to_string_pretty(&spec.config)
                                                    .unwrap_or_default()
                                            )
                                        })
                                        .collect::<Vec<_>>()
                                        .join("\n\n"),
                                    Err(e) => format!("编译失败: {e}"),
                                };
                                *preview_modal_out = Some((p.name.clone(), preview));
                                ui.close_menu();
                            }

                            ui.separator();
                            if ui.button("🗑 删除").clicked() {
                                let mut next = state.clone();
                                next.delete_profile(p.id);
                                backend.send(BackendCmd::SaveState(next));
                                ui.close_menu();
                            }
                        });
                    });
                }
            });
}

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/app-64.png");

fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory_with_format(APP_ICON_PNG, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .init();

    let backend = spawn_backend();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("imoBox")
        .with_inner_size([1120.0, 680.0])
        .with_min_inner_size([860.0, 520.0]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        // Disable VSync & unused 3D/MSAA buffers for instant, zero-stutter Windows resizing & lower VRAM
        vsync: false,
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        ..Default::default()
    };

    eframe::run_native(
        "imoBox",
        native_options,
        Box::new(move |cc| Ok(Box::new(ImoBoxApp::new(cc, backend)))),
    )
}
