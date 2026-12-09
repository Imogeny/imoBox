use std::collections::BTreeMap;

use egui::RichText;
use imobox_core::{
    AppState, NodeConfig, Profile, ProfileKind, ProtocolConfig, TlsConfig, TransportConfig,
};
use uuid::Uuid;

use crate::backend::{BackendCmd, BackendHandle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeProtoTemplate {
    Vless,
    Vmess,
    Trojan,
    Shadowsocks,
    Hysteria2,
    Tuic,
    Socks,
    Http,
}

impl NodeProtoTemplate {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Vless => "VLESS",
            Self::Vmess => "VMess",
            Self::Trojan => "Trojan",
            Self::Shadowsocks => "Shadowsocks",
            Self::Hysteria2 => "Hysteria2",
            Self::Tuic => "TUIC",
            Self::Socks => "SOCKS5",
            Self::Http => "HTTP",
        }
    }

    pub fn all() -> [Self; 8] {
        [
            Self::Vless,
            Self::Vmess,
            Self::Trojan,
            Self::Shadowsocks,
            Self::Hysteria2,
            Self::Tuic,
            Self::Socks,
            Self::Http,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransportKind {
    Tcp,
    Ws,
    Grpc,
    HttpUpgrade,
    Xhttp,
    Http,
}

impl TransportKind {
    fn label(&self) -> &'static str {
        match self {
            Self::Tcp => "TCP",
            Self::Ws => "WebSocket",
            Self::Grpc => "gRPC",
            Self::HttpUpgrade => "HTTPUpgrade",
            Self::Xhttp => "XHTTP",
            Self::Http => "HTTP/2",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TlsKind {
    None,
    Tls,
    Reality,
}

impl TlsKind {
    fn label(&self) -> &'static str {
        match self {
            Self::None => "无",
            Self::Tls => "TLS",
            Self::Reality => "REALITY",
        }
    }
}

#[derive(Debug, Clone)]
pub struct NodeEditorModal {
    pub editing_id: Option<Uuid>,
    pub target_group_id: Uuid,
    pub name: String,
    pub proto: NodeProtoTemplate,
    pub server: String,
    pub port_str: String,

    // Protocol credentials
    pub uuid: String,
    pub password: String,
    pub username: String,
    pub flow: String,
    pub alter_id_str: String,
    pub security: String,
    pub ss_method: String,
    pub obfs: String,
    pub obfs_password: String,
    pub up_mbps: String,
    pub down_mbps: String,
    pub congestion_control: String,
    pub udp_relay_mode: String,

    // Transport
    transport_kind: TransportKind,
    pub path: String,
    pub host: String,
    pub grpc_service_name: String,
    pub xhttp_mode: String,

    // TLS / REALITY
    tls_kind: TlsKind,
    pub sni: String,
    pub alpn: String,
    pub fingerprint: String,
    pub insecure: bool,
    pub reality_pbk: String,
    pub reality_sid: String,
    pub reality_spx: String,
}

impl NodeEditorModal {
    pub fn new_template(group_id: Uuid, proto: NodeProtoTemplate) -> Self {
        let default_port = match proto {
            NodeProtoTemplate::Socks => "1080",
            NodeProtoTemplate::Http => "8080",
            NodeProtoTemplate::Shadowsocks => "8388",
            _ => "443",
        };
        let default_tls = match proto {
            NodeProtoTemplate::Trojan
            | NodeProtoTemplate::Hysteria2
            | NodeProtoTemplate::Tuic
            | NodeProtoTemplate::Vless => TlsKind::Tls,
            _ => TlsKind::None,
        };
        Self {
            editing_id: None,
            target_group_id: group_id,
            name: format!("新建 {}", proto.label()),
            proto,
            server: String::new(),
            port_str: default_port.to_string(),
            uuid: String::new(),
            password: String::new(),
            username: String::new(),
            flow: String::new(),
            alter_id_str: "0".to_string(),
            security: "auto".to_string(),
            ss_method: "aes-256-gcm".to_string(),
            obfs: String::new(),
            obfs_password: String::new(),
            up_mbps: String::new(),
            down_mbps: String::new(),
            congestion_control: "bbr".to_string(),
            udp_relay_mode: "native".to_string(),
            transport_kind: TransportKind::Tcp,
            path: "/".to_string(),
            host: String::new(),
            grpc_service_name: String::new(),
            xhttp_mode: "auto".to_string(),
            tls_kind: default_tls,
            sni: String::new(),
            alpn: String::new(),
            fingerprint: "chrome".to_string(),
            insecure: false,
            reality_pbk: String::new(),
            reality_sid: String::new(),
            reality_spx: String::new(),
        }
    }

    pub fn from_profile(profile: &Profile) -> Option<Self> {
        let ProfileKind::Node(n) = &profile.kind else {
            return None;
        };

        let proto = match &n.protocol {
            ProtocolConfig::Vless { .. } => NodeProtoTemplate::Vless,
            ProtocolConfig::Vmess { .. } => NodeProtoTemplate::Vmess,
            ProtocolConfig::Trojan { .. } => NodeProtoTemplate::Trojan,
            ProtocolConfig::Shadowsocks { .. } => NodeProtoTemplate::Shadowsocks,
            ProtocolConfig::Hysteria2 { .. } => NodeProtoTemplate::Hysteria2,
            ProtocolConfig::Tuic { .. } => NodeProtoTemplate::Tuic,
            ProtocolConfig::Socks { .. } => NodeProtoTemplate::Socks,
            ProtocolConfig::Http { .. } => NodeProtoTemplate::Http,
            ProtocolConfig::RawOutbound { .. } => return None,
        };

        let mut m = Self::new_template(profile.group_id, proto);
        m.editing_id = Some(profile.id);
        m.name = profile.name.clone();
        m.server = n.server.clone();
        m.port_str = n.server_port.to_string();

        match &n.protocol {
            ProtocolConfig::Vless { uuid, flow, .. } => {
                m.uuid = uuid.clone();
                m.flow = flow.clone().unwrap_or_default();
            }
            ProtocolConfig::Vmess {
                uuid,
                alter_id,
                security,
            } => {
                m.uuid = uuid.clone();
                m.alter_id_str = alter_id.to_string();
                m.security = security.clone();
            }
            ProtocolConfig::Trojan { password } => {
                m.password = password.clone();
            }
            ProtocolConfig::Shadowsocks {
                method, password, ..
            } => {
                m.ss_method = method.clone();
                m.password = password.clone();
            }
            ProtocolConfig::Hysteria2 {
                password,
                obfs,
                obfs_password,
                up_mbps,
                down_mbps,
                ..
            } => {
                m.password = password.clone();
                m.obfs = obfs.clone().unwrap_or_default();
                m.obfs_password = obfs_password.clone().unwrap_or_default();
                m.up_mbps = up_mbps.map(|v| v.to_string()).unwrap_or_default();
                m.down_mbps = down_mbps.map(|v| v.to_string()).unwrap_or_default();
            }
            ProtocolConfig::Tuic {
                uuid,
                password,
                congestion_control,
                udp_relay_mode,
                ..
            } => {
                m.uuid = uuid.clone();
                m.password = password.clone();
                m.congestion_control = congestion_control.clone().unwrap_or_else(|| "bbr".into());
                m.udp_relay_mode = udp_relay_mode.clone().unwrap_or_else(|| "native".into());
            }
            ProtocolConfig::Socks {
                username, password, ..
            }
            | ProtocolConfig::Http { username, password } => {
                m.username = username.clone().unwrap_or_default();
                m.password = password.clone().unwrap_or_default();
            }
            ProtocolConfig::RawOutbound { .. } => {}
        }

        match &n.transport {
            TransportConfig::Tcp => m.transport_kind = TransportKind::Tcp,
            TransportConfig::Ws { path, host, .. } => {
                m.transport_kind = TransportKind::Ws;
                m.path = path.clone();
                m.host = host.clone().unwrap_or_default();
            }
            TransportConfig::Grpc { service_name, .. } => {
                m.transport_kind = TransportKind::Grpc;
                m.grpc_service_name = service_name.clone();
            }
            TransportConfig::HttpUpgrade { path, host, .. } => {
                m.transport_kind = TransportKind::HttpUpgrade;
                m.path = path.clone();
                m.host = host.clone().unwrap_or_default();
            }
            TransportConfig::Xhttp {
                path, host, mode, ..
            } => {
                m.transport_kind = TransportKind::Xhttp;
                m.path = path.clone();
                m.host = host.clone().unwrap_or_default();
                m.xhttp_mode = mode.clone().unwrap_or_else(|| "auto".into());
            }
            TransportConfig::Http { host, path } => {
                m.transport_kind = TransportKind::Http;
                m.path = path.clone();
                m.host = host.join(",");
            }
        }

        match &n.tls {
            TlsConfig::None => m.tls_kind = TlsKind::None,
            TlsConfig::Tls {
                server_name,
                alpn,
                fingerprint,
                insecure,
            } => {
                m.tls_kind = TlsKind::Tls;
                m.sni = server_name.clone().unwrap_or_default();
                m.alpn = alpn.join(",");
                m.fingerprint = fingerprint.clone().unwrap_or_default();
                m.insecure = *insecure;
            }
            TlsConfig::Reality {
                server_name,
                fingerprint,
                public_key,
                short_id,
                spider_x,
            } => {
                m.tls_kind = TlsKind::Reality;
                m.sni = server_name.clone();
                m.fingerprint = fingerprint.clone().unwrap_or_else(|| "chrome".into());
                m.reality_pbk = public_key.clone();
                m.reality_sid = short_id.clone().unwrap_or_default();
                m.reality_spx = spider_x.clone().unwrap_or_default();
            }
        }

        Some(m)
    }

    fn build_node_config(&self) -> Result<NodeConfig, String> {
        let server = self.server.trim().to_string();
        if server.is_empty() {
            return Err("服务器地址不能为空".to_string());
        }
        let server_port = self
            .port_str
            .trim()
            .parse::<u16>()
            .map_err(|_| "端口必须是 1~65535 的整数".to_string())?;
        if server_port == 0 {
            return Err("端口不能为 0".to_string());
        }

        let opt = |s: &str| {
            let t = s.trim();
            if t.is_empty() { None } else { Some(t.to_string()) }
        };

        let protocol = match self.proto {
            NodeProtoTemplate::Vless => {
                let uuid = self.uuid.trim().to_string();
                if uuid.is_empty() {
                    return Err("UUID 不能为空".to_string());
                }
                ProtocolConfig::Vless {
                    uuid,
                    flow: opt(&self.flow),
                    encryption: Some("none".to_string()),
                    packet_encoding: Some("xudp".to_string()),
                }
            }
            NodeProtoTemplate::Vmess => {
                let uuid = self.uuid.trim().to_string();
                if uuid.is_empty() {
                    return Err("UUID 不能为空".to_string());
                }
                ProtocolConfig::Vmess {
                    uuid,
                    alter_id: self.alter_id_str.trim().parse().unwrap_or(0),
                    security: opt(&self.security).unwrap_or_else(|| "auto".to_string()),
                }
            }
            NodeProtoTemplate::Trojan => {
                let password = self.password.trim().to_string();
                if password.is_empty() {
                    return Err("密码不能为空".to_string());
                }
                ProtocolConfig::Trojan { password }
            }
            NodeProtoTemplate::Shadowsocks => {
                let method = self.ss_method.trim().to_string();
                let password = self.password.trim().to_string();
                if method.is_empty() || password.is_empty() {
                    return Err("加密方式和密码不能为空".to_string());
                }
                ProtocolConfig::Shadowsocks {
                    method,
                    password,
                    plugin: None,
                    plugin_opts: None,
                }
            }
            NodeProtoTemplate::Hysteria2 => {
                let password = self.password.trim().to_string();
                if password.is_empty() {
                    return Err("密码不能为空".to_string());
                }
                ProtocolConfig::Hysteria2 {
                    password,
                    obfs: opt(&self.obfs),
                    obfs_password: opt(&self.obfs_password),
                    up_mbps: self.up_mbps.trim().parse().ok(),
                    down_mbps: self.down_mbps.trim().parse().ok(),
                    ports: None,
                }
            }
            NodeProtoTemplate::Tuic => {
                let uuid = self.uuid.trim().to_string();
                if uuid.is_empty() {
                    return Err("UUID 不能为空".to_string());
                }
                ProtocolConfig::Tuic {
                    uuid,
                    password: self.password.trim().to_string(),
                    congestion_control: opt(&self.congestion_control),
                    udp_relay_mode: opt(&self.udp_relay_mode),
                    zero_rtt_handshake: false,
                }
            }
            NodeProtoTemplate::Socks => ProtocolConfig::Socks {
                username: opt(&self.username),
                password: opt(&self.password),
                version: "5".to_string(),
            },
            NodeProtoTemplate::Http => ProtocolConfig::Http {
                username: opt(&self.username),
                password: opt(&self.password),
            },
        };

        let supports_transport = matches!(
            self.proto,
            NodeProtoTemplate::Vless | NodeProtoTemplate::Vmess | NodeProtoTemplate::Trojan
        );
        let transport = if !supports_transport {
            TransportConfig::Tcp
        } else {
            let host_opt = opt(&self.host);
            let path = if self.path.trim().is_empty() {
                "/".to_string()
            } else {
                self.path.trim().to_string()
            };
            match self.transport_kind {
                TransportKind::Tcp => TransportConfig::Tcp,
                TransportKind::Ws => {
                    let mut headers = BTreeMap::new();
                    if let Some(h) = &host_opt {
                        headers.insert("Host".to_string(), h.clone());
                    }
                    TransportConfig::Ws {
                        path,
                        host: host_opt,
                        headers,
                        max_early_data: None,
                        early_data_header_name: None,
                    }
                }
                TransportKind::Grpc => TransportConfig::Grpc {
                    service_name: self.grpc_service_name.trim().to_string(),
                    multi_mode: false,
                },
                TransportKind::HttpUpgrade => {
                    let mut headers = BTreeMap::new();
                    if let Some(h) = &host_opt {
                        headers.insert("Host".to_string(), h.clone());
                    }
                    TransportConfig::HttpUpgrade {
                        path,
                        host: host_opt,
                        headers,
                    }
                }
                TransportKind::Xhttp => TransportConfig::Xhttp {
                    path,
                    host: host_opt,
                    mode: opt(&self.xhttp_mode),
                    extra: None,
                },
                TransportKind::Http => TransportConfig::Http {
                    host: host_opt
                        .map(|h| h.split(',').map(|s| s.trim().to_string()).collect())
                        .unwrap_or_default(),
                    path,
                },
            }
        };

        let supports_tls = !matches!(
            self.proto,
            NodeProtoTemplate::Shadowsocks | NodeProtoTemplate::Socks
        );
        let tls = if !supports_tls {
            TlsConfig::None
        } else {
            let alpn: Vec<String> = self
                .alpn
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            match self.tls_kind {
                TlsKind::None => TlsConfig::None,
                TlsKind::Tls => TlsConfig::Tls {
                    server_name: opt(&self.sni).or_else(|| Some(server.clone())),
                    alpn,
                    fingerprint: opt(&self.fingerprint),
                    insecure: self.insecure,
                },
                TlsKind::Reality => {
                    let pbk = self.reality_pbk.trim().to_string();
                    if pbk.is_empty() {
                        return Err("REALITY 公钥 (PublicKey) 不能为空".to_string());
                    }
                    TlsConfig::Reality {
                        server_name: opt(&self.sni).unwrap_or_else(|| server.clone()),
                        fingerprint: opt(&self.fingerprint).or_else(|| Some("chrome".to_string())),
                        public_key: pbk,
                        short_id: opt(&self.reality_sid),
                        spider_x: opt(&self.reality_spx),
                    }
                }
            }
        };

        Ok(NodeConfig {
            server,
            server_port,
            protocol,
            transport,
            tls,
        })
    }
}

pub fn show_node_editor(
    ctx: &egui::Context,
    modal: &mut NodeEditorModal,
    state: &AppState,
    backend: &BackendHandle,
) -> bool {
    let mut keep_open = true;
    let mut close_now = false;

    let title = if modal.editing_id.is_some() {
        "编辑节点"
    } else {
        "新建节点"
    };

    let screen = ctx.screen_rect();
    let max_h = (screen.height() - 36.0).max(300.0);
    let default_h = max_h.min(490.0);
    let max_scroll_h = (max_h - 108.0).max(140.0);

    egui::Window::new(title)
        .collapsible(false)
        .resizable(true)
        .constrain(true)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(screen.center())
        .default_width(560.0)
        .default_height(default_h)
        .min_width(480.0)
        .min_height(300.0)
        .max_height(max_h)
        .open(&mut keep_open)
        .show(ctx, |ui| {
            let dyn_scroll_h = (ui.available_height() - 52.0).clamp(140.0, max_scroll_h);
            egui::ScrollArea::vertical()
                .max_height(dyn_scroll_h)
                .show(ui, |ui| {
                egui::Grid::new("node_basic_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("节点名称:");
                        ui.add(egui::TextEdit::singleline(&mut modal.name).desired_width(320.0));
                        ui.end_row();

                        ui.label("所属分组:");
                        let grp_name = state
                            .get_group(modal.target_group_id)
                            .map(|g| g.name.as_str())
                            .unwrap_or("默认分组");
                        egui::ComboBox::from_id_salt("node_editor_group")
                            .selected_text(grp_name)
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for g in &state.groups {
                                    ui.selectable_value(&mut modal.target_group_id, g.id, &g.name);
                                }
                            });
                        ui.end_row();

                        ui.label("协议类型:");
                        egui::ComboBox::from_id_salt("node_editor_proto")
                            .selected_text(modal.proto.label())
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for p in NodeProtoTemplate::all() {
                                    ui.selectable_value(&mut modal.proto, p, p.label());
                                }
                            });
                        ui.end_row();

                        ui.label("服务器地址:");
                        ui.add(
                            egui::TextEdit::singleline(&mut modal.server)
                                .hint_text("域名或 IP")
                                .desired_width(320.0),
                        );
                        ui.end_row();

                        ui.label("端口:");
                        ui.add(egui::TextEdit::singleline(&mut modal.port_str).desired_width(120.0));
                        ui.end_row();
                    });

                ui.separator();
                ui.label(RichText::new("认证与协议参数").strong());
                egui::Grid::new("node_auth_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| match modal.proto {
                        NodeProtoTemplate::Vless => {
                            ui.label("UUID:");
                            ui.add(egui::TextEdit::singleline(&mut modal.uuid).desired_width(320.0));
                            ui.end_row();
                            ui.label("Flow:");
                            ui.add(
                                egui::TextEdit::singleline(&mut modal.flow)
                                    .hint_text("留空或 xtls-rprx-vision")
                                    .desired_width(320.0),
                            );
                            ui.end_row();
                        }
                        NodeProtoTemplate::Vmess => {
                            ui.label("UUID:");
                            ui.add(egui::TextEdit::singleline(&mut modal.uuid).desired_width(320.0));
                            ui.end_row();
                            ui.label("加密方式:");
                            ui.add(egui::TextEdit::singleline(&mut modal.security).desired_width(180.0));
                            ui.end_row();
                            ui.label("AlterId:");
                            ui.add(egui::TextEdit::singleline(&mut modal.alter_id_str).desired_width(120.0));
                            ui.end_row();
                        }
                        NodeProtoTemplate::Trojan => {
                            ui.label("密码:");
                            ui.add(egui::TextEdit::singleline(&mut modal.password).desired_width(320.0));
                            ui.end_row();
                        }
                        NodeProtoTemplate::Shadowsocks => {
                            ui.label("加密方式:");
                            ui.add(
                                egui::TextEdit::singleline(&mut modal.ss_method)
                                    .hint_text("aes-256-gcm / 2022-blake3-aes-128-gcm")
                                    .desired_width(320.0),
                            );
                            ui.end_row();
                            ui.label("密码:");
                            ui.add(egui::TextEdit::singleline(&mut modal.password).desired_width(320.0));
                            ui.end_row();
                        }
                        NodeProtoTemplate::Hysteria2 => {
                            ui.label("密码:");
                            ui.add(egui::TextEdit::singleline(&mut modal.password).desired_width(320.0));
                            ui.end_row();
                            ui.label("混淆类型:");
                            ui.add(
                                egui::TextEdit::singleline(&mut modal.obfs)
                                    .hint_text("留空或 salamander")
                                    .desired_width(200.0),
                            );
                            ui.end_row();
                            ui.label("混淆密码:");
                            ui.add(egui::TextEdit::singleline(&mut modal.obfs_password).desired_width(320.0));
                            ui.end_row();
                            ui.label("上行 / 下行 Mbps:");
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut modal.up_mbps).desired_width(80.0));
                                ui.label("/");
                                ui.add(egui::TextEdit::singleline(&mut modal.down_mbps).desired_width(80.0));
                            });
                            ui.end_row();
                        }
                        NodeProtoTemplate::Tuic => {
                            ui.label("UUID:");
                            ui.add(egui::TextEdit::singleline(&mut modal.uuid).desired_width(320.0));
                            ui.end_row();
                            ui.label("密码:");
                            ui.add(egui::TextEdit::singleline(&mut modal.password).desired_width(320.0));
                            ui.end_row();
                            ui.label("拥塞控制:");
                            ui.add(egui::TextEdit::singleline(&mut modal.congestion_control).desired_width(160.0));
                            ui.end_row();
                            ui.label("UDP 中继模式:");
                            ui.add(egui::TextEdit::singleline(&mut modal.udp_relay_mode).desired_width(160.0));
                            ui.end_row();
                        }
                        NodeProtoTemplate::Socks | NodeProtoTemplate::Http => {
                            ui.label("用户名:");
                            ui.add(egui::TextEdit::singleline(&mut modal.username).desired_width(240.0));
                            ui.end_row();
                            ui.label("密码:");
                            ui.add(egui::TextEdit::singleline(&mut modal.password).desired_width(240.0));
                            ui.end_row();
                        }
                    });

                // Transport section for VLESS/VMess/Trojan
                if matches!(
                    modal.proto,
                    NodeProtoTemplate::Vless | NodeProtoTemplate::Vmess | NodeProtoTemplate::Trojan
                ) {
                    ui.separator();
                    ui.label(RichText::new("传输层").strong());
                    egui::Grid::new("node_transport_grid")
                        .num_columns(2)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("传输协议:");
                            egui::ComboBox::from_id_salt("node_transport_combo")
                                .selected_text(modal.transport_kind.label())
                                .show_ui(ui, |ui| {
                                    for tk in [
                                        TransportKind::Tcp,
                                        TransportKind::Ws,
                                        TransportKind::Grpc,
                                        TransportKind::HttpUpgrade,
                                        TransportKind::Xhttp,
                                        TransportKind::Http,
                                    ] {
                                        ui.selectable_value(&mut modal.transport_kind, tk, tk.label());
                                    }
                                });
                            ui.end_row();

                            match modal.transport_kind {
                                TransportKind::Tcp => {}
                                TransportKind::Grpc => {
                                    ui.label("ServiceName:");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut modal.grpc_service_name)
                                            .desired_width(320.0),
                                    );
                                    ui.end_row();
                                }
                                TransportKind::Ws
                                | TransportKind::HttpUpgrade
                                | TransportKind::Http => {
                                    ui.label("Path:");
                                    ui.add(egui::TextEdit::singleline(&mut modal.path).desired_width(320.0));
                                    ui.end_row();
                                    ui.label("Host:");
                                    ui.add(egui::TextEdit::singleline(&mut modal.host).desired_width(320.0));
                                    ui.end_row();
                                }
                                TransportKind::Xhttp => {
                                    ui.label("Path:");
                                    ui.add(egui::TextEdit::singleline(&mut modal.path).desired_width(320.0));
                                    ui.end_row();
                                    ui.label("Host:");
                                    ui.add(egui::TextEdit::singleline(&mut modal.host).desired_width(320.0));
                                    ui.end_row();
                                    ui.label("Mode:");
                                    ui.add(egui::TextEdit::singleline(&mut modal.xhttp_mode).desired_width(180.0));
                                    ui.end_row();
                                }
                            }
                        });
                }

                // TLS / REALITY section
                if !matches!(
                    modal.proto,
                    NodeProtoTemplate::Shadowsocks | NodeProtoTemplate::Socks
                ) {
                    ui.separator();
                    ui.label(RichText::new("TLS 安全层").strong());
                    egui::Grid::new("node_tls_grid")
                        .num_columns(2)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("安全类型:");
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut modal.tls_kind, TlsKind::None, TlsKind::None.label());
                                ui.radio_value(&mut modal.tls_kind, TlsKind::Tls, TlsKind::Tls.label());
                                if matches!(modal.proto, NodeProtoTemplate::Vless | NodeProtoTemplate::Trojan) {
                                    ui.radio_value(
                                        &mut modal.tls_kind,
                                        TlsKind::Reality,
                                        TlsKind::Reality.label(),
                                    );
                                }
                            });
                            ui.end_row();

                            if modal.tls_kind != TlsKind::None {
                                ui.label("SNI:");
                                ui.add(egui::TextEdit::singleline(&mut modal.sni).desired_width(320.0));
                                ui.end_row();

                                ui.label("Fingerprint:");
                                ui.add(egui::TextEdit::singleline(&mut modal.fingerprint).desired_width(200.0));
                                ui.end_row();
                            }

                            if modal.tls_kind == TlsKind::Tls {
                                ui.label("ALPN:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut modal.alpn)
                                        .hint_text("如 h2,http/1.1")
                                        .desired_width(240.0),
                                );
                                ui.end_row();

                                ui.label("跳过证书验证:");
                                ui.checkbox(&mut modal.insecure, "允许不安全证书");
                                ui.end_row();
                            }

                            if modal.tls_kind == TlsKind::Reality {
                                ui.label("PublicKey:");
                                ui.add(egui::TextEdit::singleline(&mut modal.reality_pbk).desired_width(320.0));
                                ui.end_row();

                                ui.label("ShortId:");
                                ui.add(egui::TextEdit::singleline(&mut modal.reality_sid).desired_width(200.0));
                                ui.end_row();

                                ui.label("SpiderX:");
                                ui.add(egui::TextEdit::singleline(&mut modal.reality_spx).desired_width(200.0));
                                ui.end_row();
                            }
                        });
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("💾 保存节点").clicked() {
                    match modal.build_node_config() {
                        Ok(node_cfg) => {
                            let name = if modal.name.trim().is_empty() {
                                format!("{}-{}", modal.proto.label(), node_cfg.endpoint_display())
                            } else {
                                modal.name.trim().to_string()
                            };
                            let mut next = state.clone();
                            if let Some(id) = modal.editing_id {
                                if let Some(p) = next.get_profile_mut(id) {
                                    p.name = name;
                                    p.group_id = modal.target_group_id;
                                    p.kind = ProfileKind::Node(node_cfg);
                                    p.raw_uri = None;
                                    p.updated_at = chrono::Utc::now();
                                }
                            } else {
                                let profile = Profile::new_node(modal.target_group_id, name, node_cfg);
                                next.profiles.push(profile);
                            }
                            backend.send(BackendCmd::SaveState(next));
                            backend.shared.set_toast("节点已保存", false, false);
                            close_now = true;
                        }
                        Err(msg) => {
                            backend.shared.set_toast(msg, true, false);
                        }
                    }
                }
                if ui.button("取消").clicked() {
                    close_now = true;
                }
            });
        });

    keep_open && !close_now
}
