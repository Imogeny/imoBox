use egui::RichText;
use imobox_core::{AppState, CoreType, Group, HotkeyBindings, RoutingMode};
use uuid::Uuid;

use crate::backend::{format_bytes, BackendCmd, BackendHandle};
use crate::theme::Palette;

#[derive(Debug, Clone)]
pub struct GroupEditorModal {
    pub editing_id: Option<Uuid>,
    pub title_override: Option<String>,
    pub name: String,
    pub core: CoreType,
    pub subscription_url: String,
    pub user_agent: String,
    pub via_proxy: bool,
}

impl GroupEditorModal {
    pub fn new_group() -> Self {
        Self {
            editing_id: None,
            title_override: None,
            name: "新分组".to_string(),
            core: CoreType::SingBox,
            subscription_url: String::new(),
            user_agent: String::new(),
            via_proxy: false,
        }
    }

    pub fn new_subscription_import() -> Self {
        Self {
            editing_id: None,
            title_override: Some("URL 订阅导入".to_string()),
            name: "订阅分组".to_string(),
            core: CoreType::SingBox,
            subscription_url: String::new(),
            user_agent: String::new(),
            via_proxy: false,
        }
    }

    pub fn from_group(g: &Group) -> Self {
        Self {
            editing_id: Some(g.id),
            title_override: None,
            name: g.name.clone(),
            core: g.core,
            subscription_url: g.subscription_url.clone().unwrap_or_default(),
            user_agent: g.user_agent.clone().unwrap_or_default(),
            via_proxy: false,
        }
    }
}

pub fn show_group_editor(
    ctx: &egui::Context,
    modal: &mut GroupEditorModal,
    state: &AppState,
    backend: &BackendHandle,
    core_locked: bool,
) -> bool {
    let mut keep_open = true;
    let mut close_now = false;

    let title = modal.title_override.as_deref().unwrap_or(if modal.editing_id.is_some() {
        "编辑分组与订阅"
    } else {
        "新建分组"
    });

    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .default_width(500.0)
        .open(&mut keep_open)
        .show(ctx, |ui| {
            egui::Grid::new("group_edit_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label("分组名称:");
                    ui.add(egui::TextEdit::singleline(&mut modal.name).desired_width(330.0));
                    ui.end_row();

                    ui.label("分组内核:");
                    let lock_this_core = core_locked && modal.editing_id.is_some();
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!lock_this_core, |ui| {
                            ui.radio_value(&mut modal.core, CoreType::SingBox, "sing-box");
                            ui.radio_value(&mut modal.core, CoreType::Xray, "Xray");
                        });
                        if lock_this_core {
                            ui.label(
                                RichText::new("已开启代理/TUN，暂停后可修改")
                                    .size(13.0)
                                    .color(Palette::AMBER),
                            );
                        }
                    });
                    ui.end_row();

                    ui.label("订阅链接:");
                    ui.add(
                        egui::TextEdit::singleline(&mut modal.subscription_url)
                            .hint_text("https://...")
                            .desired_width(330.0),
                    );
                    ui.end_row();

                    ui.label("自定义 UA:");
                    ui.add(
                        egui::TextEdit::singleline(&mut modal.user_agent)
                            .hint_text("留空使用默认 UA")
                            .desired_width(330.0),
                    );
                    ui.end_row();
                });

            if let Some(gid) = modal.editing_id {
                if let Some(grp) = state.get_group(gid) {
                    if let Some(info) = &grp.sub_info {
                        ui.add_space(6.0);
                        let used = info.upload.unwrap_or(0) + info.download.unwrap_or(0);
                        let total_str = info
                            .total
                            .map(format_bytes)
                            .unwrap_or_else(|| "未知".to_string());
                        ui.label(
                            RichText::new(format!(
                                "订阅流量: 已用 {} / 总计 {}",
                                format_bytes(used),
                                total_str
                            ))
                            .color(Palette::TEXT_MUTED),
                        );
                    }
                }
            }

            ui.add_space(8.0);
            ui.checkbox(&mut modal.via_proxy, "拉取订阅时走当前本地代理");
            ui.separator();

            ui.horizontal(|ui| {
                let valid = !modal.name.trim().is_empty();
                if ui.add_enabled(valid, egui::Button::new("保存")).clicked() {
                    let mut next = state.clone();
                    let sub = (!modal.subscription_url.trim().is_empty())
                        .then(|| modal.subscription_url.trim().to_string());
                    let ua = (!modal.user_agent.trim().is_empty())
                        .then(|| modal.user_agent.trim().to_string());

                    if let Some(id) = modal.editing_id {
                        if let Some(g) = next.get_group_mut(id) {
                            g.name = modal.name.trim().to_string();
                            g.core = modal.core;
                            g.subscription_url = sub;
                            g.user_agent = ua;
                        }
                    } else {
                        let mut g = Group::new(modal.name.trim(), modal.core);
                        g.subscription_url = sub;
                        g.user_agent = ua;
                        let new_id = g.id;
                        next.groups.push(g);
                        next.active_group_id = Some(new_id);
                    }
                    backend.send(BackendCmd::SaveState(next));
                    close_now = true;
                }

                if ui
                    .add_enabled(
                        valid && !modal.subscription_url.trim().is_empty(),
                        egui::Button::new("保存并立即拉取"),
                    )
                    .clicked()
                {
                    let mut next = state.clone();
                    let sub = Some(modal.subscription_url.trim().to_string());
                    let ua = (!modal.user_agent.trim().is_empty())
                        .then(|| modal.user_agent.trim().to_string());
                    let target_id = if let Some(id) = modal.editing_id {
                        if let Some(g) = next.get_group_mut(id) {
                            g.name = modal.name.trim().to_string();
                            g.core = modal.core;
                            g.subscription_url = sub;
                            g.user_agent = ua;
                        }
                        id
                    } else {
                        let mut g = Group::new(modal.name.trim(), modal.core);
                        g.subscription_url = sub;
                        g.user_agent = ua;
                        let new_id = g.id;
                        next.groups.push(g);
                        next.active_group_id = Some(new_id);
                        new_id
                    };
                    backend.send(BackendCmd::SaveState(next));
                    backend.send(BackendCmd::UpdateSubscription {
                        group_id: target_id,
                        via_proxy: modal.via_proxy,
                    });
                    close_now = true;
                }

                if let Some(id) = modal.editing_id {
                    if state.groups.len() > 1 && ui.button("删除分组").clicked() {
                        let mut next = state.clone();
                        next.delete_group(id);
                        backend.send(BackendCmd::SaveState(next));
                        close_now = true;
                    }
                }
            });
        });

    keep_open && !close_now
}

#[derive(Debug, Clone)]
pub struct SettingsModal {
    pub mixed_port: u16,
    pub allow_lan: bool,
    pub routing_mode: RoutingMode,
    pub close_to_tray: bool,
    pub start_minimized: bool,
    pub singbox_path: String,
    pub xray_path: String,
    pub rule_set_dir: String,
    pub tun_mtu: u16,
    pub tun_stack: String,
    pub dns_remote: String,
    pub dns_direct: String,
    pub ai_agent_optimize: bool,
    pub hotkeys: HotkeyBindings,
}

impl SettingsModal {
    pub fn from_state(state: &AppState) -> Self {
        let s = &state.settings;
        Self {
            mixed_port: s.mixed_port,
            allow_lan: s.allow_lan,
            routing_mode: s.routing_mode,
            close_to_tray: s.close_to_tray,
            start_minimized: s.start_minimized,
            singbox_path: s.singbox_path.clone(),
            xray_path: s.xray_path.clone(),
            rule_set_dir: s.rule_set_dir.clone(),
            tun_mtu: s.tun_mtu,
            tun_stack: s.tun_stack.clone(),
            dns_remote: s.dns_remote.clone(),
            dns_direct: s.dns_direct.clone(),
            ai_agent_optimize: s.ai_agent_optimize,
            hotkeys: s.hotkeys.clone(),
        }
    }
}

pub fn show_settings_modal(
    ctx: &egui::Context,
    modal: &mut SettingsModal,
    state: &AppState,
    backend: &BackendHandle,
    core_locked: bool,
) -> bool {
    let mut keep_open = true;
    let mut close_now = false;

    let screen = ctx.screen_rect();
    let max_h = (screen.height() - 36.0).max(300.0);
    let default_h = max_h.min(480.0);
    let max_scroll_h = (max_h - 108.0).max(140.0);

    egui::Window::new("设置")
        .collapsible(false)
        .resizable(true)
        .constrain(true)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(screen.center())
        .default_width(620.0)
        .default_height(default_h)
        .min_width(520.0)
        .min_height(300.0)
        .max_height(max_h)
        .open(&mut keep_open)
        .show(ctx, |ui| {
            let dyn_scroll_h = (ui.available_height() - 52.0).clamp(140.0, max_scroll_h);
            egui::ScrollArea::vertical()
                .max_height(dyn_scroll_h)
                .show(ui, |ui| {
                ui.heading("基础与端口");
                egui::Grid::new("settings_core_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("本地监听端口:");
                        ui.add(egui::DragValue::new(&mut modal.mixed_port).range(1024..=65530));
                        ui.end_row();

                        ui.label("允许局域网连接:");
                        ui.checkbox(&mut modal.allow_lan, "监听 0.0.0.0");
                        ui.end_row();

                        ui.label("关闭主窗口行为:");
                        ui.checkbox(&mut modal.close_to_tray, "最小化到任务栏托盘常驻");
                        ui.end_row();

                        ui.label("启动时隐藏主窗口:");
                        ui.checkbox(&mut modal.start_minimized, "仅显示托盘图标");
                        ui.end_row();
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    ui.heading("内核路径");
                    if ui
                        .add_enabled(!core_locked, egui::Button::new("恢复默认 bin/").small())
                        .on_disabled_hover_text("已开启代理或 TUN，请先关闭后再修改内核")
                        .clicked()
                    {
                        #[cfg(windows)]
                        {
                            modal.singbox_path = "bin/sing-box.exe".to_string();
                            modal.xray_path = "bin/xray.exe".to_string();
                        }
                        #[cfg(not(windows))]
                        {
                            modal.singbox_path = "bin/sing-box".to_string();
                            modal.xray_path = "bin/xray".to_string();
                        }
                        modal.rule_set_dir = "bin/rules".to_string();
                    }
                    if core_locked {
                        ui.label(
                            RichText::new("代理/TUN 运行中，已锁定内核修改")
                                .size(13.0)
                                .color(Palette::AMBER),
                        );
                    }
                });
                ui.label(
                    RichText::new("支持随时替换为任意官方原版 sing-box / Xray 可执行文件")
                        .color(Palette::TEXT_MUTED),
                );
                #[cfg(windows)]
                let (sb_def_name, xr_def_name) = ("sing-box.exe", "xray.exe");
                #[cfg(not(windows))]
                let (sb_def_name, xr_def_name) = ("sing-box", "xray");
                let sb_ok = backend
                    .shared
                    .paths
                    .resolve_binary(&modal.singbox_path, sb_def_name)
                    .exists();
                let xr_ok = backend
                    .shared
                    .paths
                    .resolve_binary(&modal.xray_path, xr_def_name)
                    .exists();

                egui::Grid::new("settings_bin_grid")
                    .num_columns(3)
                    .spacing([10.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("sing-box:");
                        ui.add_enabled_ui(!core_locked, |ui| {
                            ui.add_sized(
                                [340.0, 28.0],
                                egui::TextEdit::singleline(&mut modal.singbox_path),
                            );
                        });
                        ui.label(if sb_ok {
                            RichText::new("● 已就绪").color(Palette::GREEN).strong()
                        } else {
                            RichText::new("× 未找到").color(Palette::RED).strong()
                        });
                        ui.end_row();

                        ui.label("Xray:");
                        ui.add_enabled_ui(!core_locked, |ui| {
                            ui.add_sized(
                                [340.0, 28.0],
                                egui::TextEdit::singleline(&mut modal.xray_path),
                            );
                        });
                        ui.label(if xr_ok {
                            RichText::new("● 已就绪").color(Palette::GREEN).strong()
                        } else {
                            RichText::new("× 未找到").color(Palette::RED).strong()
                        });
                        ui.end_row();

                        ui.label("规则集目录:");
                        ui.add_sized(
                            [340.0, 28.0],
                            egui::TextEdit::singleline(&mut modal.rule_set_dir),
                        );
                        ui.label(RichText::new("可选").color(Palette::TEXT_MUTED));
                        ui.end_row();
                    });

                ui.separator();
                ui.heading("TUN 模式");
                ui.horizontal(|ui| {
                    if backend.shared.is_admin {
                        ui.label(
                            RichText::new("● 管理员权限已就绪 — 热键可免弹窗直接切换 TUN")
                                .color(Palette::GREEN)
                                .strong(),
                        );
                    } else {
                        ui.label(
                            RichText::new("○ 当前为普通权限 — 开启 TUN 需管理员权限")
                                .color(Palette::AMBER)
                                .strong(),
                        );
                        if ui.button("🛡 以管理员身份重启").clicked() {
                            backend.send(BackendCmd::RelaunchAsAdmin);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("TUN MTU:");
                    ui.add(egui::DragValue::new(&mut modal.tun_mtu).range(1280..=65535));
                    ui.label("协议栈:");
                    egui::ComboBox::from_id_salt("tun_stack_combo")
                        .selected_text(&modal.tun_stack)
                        .show_ui(ui, |ui| {
                            for st in ["mixed", "system", "gvisor"] {
                                ui.selectable_value(&mut modal.tun_stack, st.to_string(), st);
                            }
                        });
                });

                ui.separator();
                ui.horizontal(|ui| {
                    ui.heading("全局热键");
                    if ui.small_button("清空全部").clicked() {
                        modal.hotkeys = HotkeyBindings::default();
                    }
                });
                ui.label(
                    RichText::new("默认留空以避免与其他软件热键冲突，按需填写如 Ctrl+Alt+T")
                        .color(Palette::TEXT_MUTED),
                );
                egui::Grid::new("settings_hk_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("切换 TUN 模式:");
                        ui.add_sized(
                            [220.0, 28.0],
                            egui::TextEdit::singleline(&mut modal.hotkeys.toggle_tun)
                                .hint_text("例如 Ctrl+Alt+T"),
                        );
                        ui.end_row();

                        ui.label("切换系统代理:");
                        ui.add_sized(
                            [220.0, 28.0],
                            egui::TextEdit::singleline(&mut modal.hotkeys.toggle_system_proxy)
                                .hint_text("例如 Ctrl+Alt+P"),
                        );
                        ui.end_row();

                        ui.label("显示 / 隐藏主窗口:");
                        ui.add_sized(
                            [220.0, 28.0],
                            egui::TextEdit::singleline(&mut modal.hotkeys.toggle_window)
                                .hint_text("例如 Ctrl+Alt+V"),
                        );
                        ui.end_row();

                        ui.label("从剪贴板导入:");
                        ui.add_sized(
                            [220.0, 28.0],
                            egui::TextEdit::singleline(&mut modal.hotkeys.import_clipboard)
                                .hint_text("例如 Ctrl+Alt+I"),
                        );
                        ui.end_row();

                        ui.label("重载内核:");
                        ui.add_sized(
                            [220.0, 28.0],
                            egui::TextEdit::singleline(&mut modal.hotkeys.reload_core)
                                .hint_text("例如 Ctrl+Alt+R"),
                        );
                        ui.end_row();
                    });

                ui.separator();
                ui.heading("AI Agent 代理优化");
                ui.checkbox(
                    &mut modal.ai_agent_optimize,
                    "启用 Gemini & Antigravity（反重力）专项优化规则（推荐）",
                );
                ui.label(
                    RichText::new("自动锁定 Gemini / AI Studio / Antigravity（含 Google Code Assist 后端）域名走代理与远程 DNS，拦截其 UDP/443 QUIC 强制走稳定 TCP/H2/gRPC 流，并自动保活长思考连接。可在规则集目录放置 ai-agent-gemini-antigravity.json 追加自定义规则。")
                        .size(12.5)
                        .color(Palette::TEXT_MUTED),
                );

                ui.separator();
                ui.heading("DNS");
                ui.label(
                    RichText::new("远程 DNS 优先推荐 IP 形式 DoH（免 bootstrap 域名解析依赖，稳定走代理隧道）")
                        .color(Palette::TEXT_MUTED),
                );
                const REMOTE_DNS_PRESETS: &[(&str, &str)] = &[
                    ("Cloudflare DoH (1.1.1.1 · 推荐)", "https://1.1.1.1/dns-query"),
                    ("Cloudflare DoH 备用 (1.0.0.1)", "https://1.0.0.1/dns-query"),
                    ("Google DoH (8.8.8.8 · ECS)", "https://8.8.8.8/dns-query"),
                    ("Google DoH 备用 (8.8.4.4 · ECS)", "https://8.8.4.4/dns-query"),
                    ("Quad9 DoH (9.9.9.9 · 安全过滤)", "https://9.9.9.9/dns-query"),
                ];
                const DIRECT_DNS_PRESETS: &[(&str, &str)] = &[
                    ("阿里 DNS (223.5.5.5 · 推荐)", "223.5.5.5"),
                    ("腾讯 DNSPod (119.29.29.29)", "119.29.29.29"),
                    ("阿里 DoH (223.5.5.5)", "https://223.5.5.5/dns-query"),
                    ("腾讯 DoH (1.12.12.12)", "https://1.12.12.12/dns-query"),
                ];

                egui::Grid::new("settings_dns_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("远程 DNS 预设:");
                        let remote_selected = REMOTE_DNS_PRESETS
                            .iter()
                            .find(|(_, v)| *v == modal.dns_remote.trim())
                            .map(|(lbl, _)| *lbl)
                            .unwrap_or("自定义");
                        egui::ComboBox::from_id_salt("dns_remote_preset")
                            .selected_text(remote_selected)
                            .width(290.0)
                            .show_ui(ui, |ui| {
                                for (label, value) in REMOTE_DNS_PRESETS {
                                    if ui
                                        .selectable_label(modal.dns_remote.trim() == *value, *label)
                                        .clicked()
                                    {
                                        modal.dns_remote = (*value).to_string();
                                    }
                                }
                            });
                        ui.end_row();

                        ui.label("远程 DNS 地址:");
                        ui.add_sized(
                            [310.0, 28.0],
                            egui::TextEdit::singleline(&mut modal.dns_remote),
                        );
                        ui.end_row();

                        ui.label("直连 DNS 预设:");
                        let direct_selected = DIRECT_DNS_PRESETS
                            .iter()
                            .find(|(_, v)| *v == modal.dns_direct.trim())
                            .map(|(lbl, _)| *lbl)
                            .unwrap_or("自定义");
                        egui::ComboBox::from_id_salt("dns_direct_preset")
                            .selected_text(direct_selected)
                            .width(290.0)
                            .show_ui(ui, |ui| {
                                for (label, value) in DIRECT_DNS_PRESETS {
                                    if ui
                                        .selectable_label(modal.dns_direct.trim() == *value, *label)
                                        .clicked()
                                    {
                                        modal.dns_direct = (*value).to_string();
                                    }
                                }
                            });
                        ui.end_row();

                        ui.label("直连 DNS 地址:");
                        ui.add_sized(
                            [310.0, 28.0],
                            egui::TextEdit::singleline(&mut modal.dns_direct),
                        );
                        ui.end_row();
                    });
            });

            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("💾 保存设置").clicked() {
                    let mut next = state.clone();
                    next.settings.mixed_port = modal.mixed_port;
                    next.settings.allow_lan = modal.allow_lan;
                    next.settings.routing_mode = modal.routing_mode;
                    next.settings.close_to_tray = modal.close_to_tray;
                    next.settings.start_minimized = modal.start_minimized;
                    next.settings.singbox_path = modal.singbox_path.trim().to_string();
                    next.settings.xray_path = modal.xray_path.trim().to_string();
                    next.settings.rule_set_dir = modal.rule_set_dir.trim().to_string();
                    next.settings.tun_mtu = modal.tun_mtu;
                    next.settings.tun_stack = modal.tun_stack.clone();
                    next.settings.dns_remote = modal.dns_remote.trim().to_string();
                    next.settings.dns_direct = modal.dns_direct.trim().to_string();
                    next.settings.ai_agent_optimize = modal.ai_agent_optimize;
                    let hk = modal.hotkeys.clone();
                    next.settings.hotkeys = hk.clone();
                    backend.send(BackendCmd::SaveState(next));
                    backend.send(BackendCmd::RebindHotkeys(hk));
                    close_now = true;
                }
                if ui.button("取消").clicked() {
                    close_now = true;
                }
            });
        });

    keep_open && !close_now
}
