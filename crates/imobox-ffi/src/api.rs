use std::collections::{BTreeMap, HashMap};

use chrono::Utc;
use imobox_config::compile_android_plan_ex;
use imobox_core::{
    AppState, ChainConfig, CoreType, Group, NodeConfig, Profile, ProfileKind, ProtocolConfig,
    RoutingMode, SubscriptionUserInfo, TlsConfig, TransportConfig,
};
use imobox_parser::{parse_import_text, parse_subscription_userinfo};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

pub fn default_state_json() -> String {
    let state = AppState::default_initialized();
    serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string())
}

#[derive(Debug, Serialize)]
struct GroupDto {
    id: String,
    name: String,
    core: CoreType,
    subscription_url: Option<String>,
    user_agent: Option<String>,
    sub_info: Option<SubscriptionUserInfo>,
    last_updated: Option<String>,
    profile_count: usize,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct NodeFormDto {
    #[serde(default)]
    pub id: Option<String>,
    pub group_id: String,
    pub name: String,
    pub protocol: String,
    pub server: String,
    pub server_port: u16,
    #[serde(default)]
    pub uuid_or_password: String,
    #[serde(default)]
    pub method_or_security: String,
    #[serde(default)]
    pub flow: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub obfs: String,
    #[serde(default)]
    pub obfs_password: String,
    #[serde(default = "default_tcp")]
    pub transport: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub service_name: String,
    #[serde(default)]
    pub xhttp_mode: String,
    #[serde(default = "default_none")]
    pub tls: String,
    #[serde(default)]
    pub sni: String,
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default)]
    pub public_key: String,
    #[serde(default)]
    pub short_id: String,
    #[serde(default)]
    pub alpn: String,
    #[serde(default)]
    pub insecure: bool,
    #[serde(default)]
    pub core_override: Option<CoreType>,
}

fn default_tcp() -> String {
    "tcp".to_string()
}
fn default_none() -> String {
    "none".to_string()
}

#[derive(Debug, Serialize)]
struct ProfileDto {
    id: String,
    group_id: String,
    name: String,
    is_chain: bool,
    type_label: String,
    endpoint_display: String,
    resolved_core: CoreType,
    core_override: Option<CoreType>,
    latency_ms: Option<i32>,
    raw_uri: Option<String>,
    server: Option<String>,
    server_port: Option<u16>,
    hops: Vec<String>,
    node_form: Option<NodeFormDto>,
}

#[derive(Debug, Deserialize)]
struct GroupFormDto {
    #[serde(default)]
    id: Option<String>,
    name: String,
    core: CoreType,
    #[serde(default)]
    subscription_url: Option<String>,
    #[serde(default)]
    user_agent: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChainFormDto {
    #[serde(default)]
    id: Option<String>,
    group_id: String,
    name: String,
    hops: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct SettingsPatchDto {
    #[serde(default)]
    mixed_port: Option<u16>,
    #[serde(default)]
    allow_lan: Option<bool>,
    #[serde(default)]
    routing_mode: Option<RoutingMode>,
    #[serde(default)]
    tun_mtu: Option<u16>,
    #[serde(default)]
    dns_remote: Option<String>,
    #[serde(default)]
    dns_direct: Option<String>,
    #[serde(default)]
    log_level: Option<String>,
    #[serde(default)]
    ai_agent_optimize: Option<bool>,
    #[serde(default)]
    active_group_id: Option<String>,
    #[serde(default)]
    selected_profile_id: Option<String>,
}

fn ok_json(v: Value) -> String {
    let mut map = match v {
        Value::Object(m) => m,
        other => {
            let mut m = serde_json::Map::new();
            m.insert("data".into(), other);
            m
        }
    };
    map.insert("ok".into(), json!(true));
    Value::Object(map).to_string()
}

fn err_json(msg: impl Into<String>) -> String {
    json!({
        "ok": false,
        "error": msg.into()
    })
    .to_string()
}

fn parse_state(state_json: &str) -> Result<AppState, String> {
    let trimmed = state_json.trim();
    let mut state: AppState = if trimmed.is_empty() {
        AppState::default_initialized()
    } else {
        serde_json::from_str(trimmed).map_err(|e| format!("invalid state JSON: {e}"))?
    };
    state.ensure_default_group();
    Ok(state)
}

fn node_to_form(p: &Profile, n: &NodeConfig) -> NodeFormDto {
    let protocol;
    let mut uuid_or_password = String::new();
    let mut method_or_security = String::new();
    let mut flow = String::new();
    let mut username = String::new();
    let mut obfs = String::new();
    let mut obfs_password = String::new();

    match &n.protocol {
        ProtocolConfig::Vless {
            uuid,
            flow: f,
            encryption,
            ..
        } => {
            protocol = "vless".into();
            uuid_or_password = uuid.clone();
            flow = f.clone().unwrap_or_default();
            method_or_security = encryption.clone().unwrap_or_else(|| "none".into());
        }
        ProtocolConfig::Vmess { uuid, security, .. } => {
            protocol = "vmess".into();
            uuid_or_password = uuid.clone();
            method_or_security = security.clone();
        }
        ProtocolConfig::Trojan { password } => {
            protocol = "trojan".into();
            uuid_or_password = password.clone();
        }
        ProtocolConfig::Shadowsocks {
            method, password, ..
        } => {
            protocol = "shadowsocks".into();
            method_or_security = method.clone();
            uuid_or_password = password.clone();
        }
        ProtocolConfig::Hysteria2 {
            password,
            obfs: o,
            obfs_password: op,
            ..
        } => {
            protocol = "hysteria2".into();
            uuid_or_password = password.clone();
            obfs = o.clone().unwrap_or_default();
            obfs_password = op.clone().unwrap_or_default();
        }
        ProtocolConfig::Tuic { uuid, password, .. } => {
            protocol = "tuic".into();
            username = uuid.clone();
            uuid_or_password = password.clone();
        }
        ProtocolConfig::Socks {
            username: u,
            password: pw,
            ..
        } => {
            protocol = "socks".into();
            username = u.clone().unwrap_or_default();
            uuid_or_password = pw.clone().unwrap_or_default();
        }
        ProtocolConfig::Http {
            username: u,
            password: pw,
        } => {
            protocol = "http".into();
            username = u.clone().unwrap_or_default();
            uuid_or_password = pw.clone().unwrap_or_default();
        }
        ProtocolConfig::RawOutbound { .. } => {
            protocol = "raw".into();
        }
    }

    let (transport, path, host, service_name, xhttp_mode) = match &n.transport {
        TransportConfig::Tcp => ("tcp".into(), String::new(), String::new(), String::new(), String::new()),
        TransportConfig::Ws { path, host, .. } => (
            "ws".into(),
            path.clone(),
            host.clone().unwrap_or_default(),
            String::new(),
            String::new(),
        ),
        TransportConfig::Grpc { service_name, .. } => (
            "grpc".into(),
            String::new(),
            String::new(),
            service_name.clone(),
            String::new(),
        ),
        TransportConfig::HttpUpgrade { path, host, .. } => (
            "httpupgrade".into(),
            path.clone(),
            host.clone().unwrap_or_default(),
            String::new(),
            String::new(),
        ),
        TransportConfig::Xhttp {
            path, host, mode, ..
        } => (
            "xhttp".into(),
            path.clone(),
            host.clone().unwrap_or_default(),
            String::new(),
            mode.clone().unwrap_or_default(),
        ),
        TransportConfig::Http { host, path } => (
            "http".into(),
            path.clone(),
            host.first().cloned().unwrap_or_default(),
            String::new(),
            String::new(),
        ),
    };

    let (tls, sni, fingerprint, public_key, short_id, alpn, insecure) = match &n.tls {
        TlsConfig::None => (
            "none".into(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            false,
        ),
        TlsConfig::Tls {
            server_name,
            alpn,
            fingerprint,
            insecure,
        } => (
            "tls".into(),
            server_name.clone().unwrap_or_default(),
            fingerprint.clone().unwrap_or_default(),
            String::new(),
            String::new(),
            alpn.join(","),
            *insecure,
        ),
        TlsConfig::Reality {
            server_name,
            fingerprint,
            public_key,
            short_id,
            ..
        } => (
            "reality".into(),
            server_name.clone(),
            fingerprint.clone().unwrap_or_else(|| "chrome".into()),
            public_key.clone(),
            short_id.clone().unwrap_or_default(),
            String::new(),
            false,
        ),
    };

    NodeFormDto {
        id: Some(p.id.to_string()),
        group_id: p.group_id.to_string(),
        name: p.name.clone(),
        protocol,
        server: n.server.clone(),
        server_port: n.server_port,
        uuid_or_password,
        method_or_security,
        flow,
        username,
        obfs,
        obfs_password,
        transport,
        path,
        host,
        service_name,
        xhttp_mode,
        tls,
        sni,
        fingerprint,
        public_key,
        short_id,
        alpn,
        insecure,
        core_override: p.core_override,
    }
}

fn form_to_node(f: &NodeFormDto) -> Result<NodeConfig, String> {
    if f.server.trim().is_empty() {
        return Err("服务器地址不能为空".into());
    }
    if f.server_port == 0 {
        return Err("端口无效".into());
    }

    let protocol = match f.protocol.trim().to_lowercase().as_str() {
        "vless" => ProtocolConfig::Vless {
            uuid: f.uuid_or_password.trim().to_string(),
            flow: (!f.flow.trim().is_empty()).then(|| f.flow.trim().to_string()),
            encryption: Some(if f.method_or_security.trim().is_empty() {
                "none".to_string()
            } else {
                f.method_or_security.trim().to_string()
            }),
            packet_encoding: Some("xudp".to_string()),
        },
        "vmess" => ProtocolConfig::Vmess {
            uuid: f.uuid_or_password.trim().to_string(),
            alter_id: 0,
            security: if f.method_or_security.trim().is_empty() {
                "auto".to_string()
            } else {
                f.method_or_security.trim().to_string()
            },
        },
        "trojan" => ProtocolConfig::Trojan {
            password: f.uuid_or_password.trim().to_string(),
        },
        "shadowsocks" | "ss" => ProtocolConfig::Shadowsocks {
            method: if f.method_or_security.trim().is_empty() {
                "2022-blake3-aes-128-gcm".to_string()
            } else {
                f.method_or_security.trim().to_string()
            },
            password: f.uuid_or_password.trim().to_string(),
            plugin: None,
            plugin_opts: None,
        },
        "hysteria2" | "hy2" => ProtocolConfig::Hysteria2 {
            password: f.uuid_or_password.trim().to_string(),
            obfs: (!f.obfs.trim().is_empty()).then(|| f.obfs.trim().to_string()),
            obfs_password: (!f.obfs_password.trim().is_empty())
                .then(|| f.obfs_password.trim().to_string()),
            up_mbps: None,
            down_mbps: None,
            ports: None,
        },
        "tuic" => ProtocolConfig::Tuic {
            uuid: f.username.trim().to_string(),
            password: f.uuid_or_password.trim().to_string(),
            congestion_control: Some("bbr".to_string()),
            udp_relay_mode: Some("native".to_string()),
            zero_rtt_handshake: false,
        },
        "socks" | "socks5" => ProtocolConfig::Socks {
            username: (!f.username.trim().is_empty()).then(|| f.username.trim().to_string()),
            password: (!f.uuid_or_password.trim().is_empty())
                .then(|| f.uuid_or_password.trim().to_string()),
            version: "5".to_string(),
        },
        "http" => ProtocolConfig::Http {
            username: (!f.username.trim().is_empty()).then(|| f.username.trim().to_string()),
            password: (!f.uuid_or_password.trim().is_empty())
                .then(|| f.uuid_or_password.trim().to_string()),
        },
        other => return Err(format!("不支持的协议类型: {other}")),
    };

    let transport = match f.transport.trim().to_lowercase().as_str() {
        "ws" => TransportConfig::Ws {
            path: if f.path.trim().is_empty() {
                "/".to_string()
            } else {
                f.path.trim().to_string()
            },
            host: (!f.host.trim().is_empty()).then(|| f.host.trim().to_string()),
            headers: BTreeMap::new(),
            max_early_data: None,
            early_data_header_name: None,
        },
        "grpc" => TransportConfig::Grpc {
            service_name: f.service_name.trim().to_string(),
            multi_mode: false,
        },
        "httpupgrade" => TransportConfig::HttpUpgrade {
            path: if f.path.trim().is_empty() {
                "/".to_string()
            } else {
                f.path.trim().to_string()
            },
            host: (!f.host.trim().is_empty()).then(|| f.host.trim().to_string()),
            headers: BTreeMap::new(),
        },
        "xhttp" => TransportConfig::Xhttp {
            path: if f.path.trim().is_empty() {
                "/".to_string()
            } else {
                f.path.trim().to_string()
            },
            host: (!f.host.trim().is_empty()).then(|| f.host.trim().to_string()),
            mode: (!f.xhttp_mode.trim().is_empty()).then(|| f.xhttp_mode.trim().to_string()),
            extra: None,
        },
        "http" | "h2" => TransportConfig::Http {
            host: if f.host.trim().is_empty() {
                Vec::new()
            } else {
                vec![f.host.trim().to_string()]
            },
            path: if f.path.trim().is_empty() {
                "/".to_string()
            } else {
                f.path.trim().to_string()
            },
        },
        _ => TransportConfig::Tcp,
    };

    let alpn_list: Vec<String> = f
        .alpn
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let tls = match f.tls.trim().to_lowercase().as_str() {
        "tls" => TlsConfig::Tls {
            server_name: (!f.sni.trim().is_empty()).then(|| f.sni.trim().to_string()),
            alpn: alpn_list,
            fingerprint: (!f.fingerprint.trim().is_empty())
                .then(|| f.fingerprint.trim().to_string()),
            insecure: f.insecure,
        },
        "reality" => TlsConfig::Reality {
            server_name: f.sni.trim().to_string(),
            fingerprint: Some(if f.fingerprint.trim().is_empty() {
                "chrome".to_string()
            } else {
                f.fingerprint.trim().to_string()
            }),
            public_key: f.public_key.trim().to_string(),
            short_id: (!f.short_id.trim().is_empty()).then(|| f.short_id.trim().to_string()),
            spider_x: None,
        },
        _ => TlsConfig::None,
    };

    Ok(NodeConfig {
        server: f.server.trim().to_string(),
        server_port: f.server_port,
        protocol,
        transport,
        tls,
    })
}

pub fn view_state_json(state_json: &str) -> String {
    let state = match parse_state(state_json) {
        Ok(s) => s,
        Err(e) => return err_json(e),
    };

    let groups: Vec<GroupDto> = state
        .groups
        .iter()
        .map(|g| {
            let count = state.profiles.iter().filter(|p| p.group_id == g.id).count();
            GroupDto {
                id: g.id.to_string(),
                name: g.name.clone(),
                core: g.core,
                subscription_url: g.subscription_url.clone(),
                user_agent: g.user_agent.clone(),
                sub_info: g.sub_info.clone(),
                last_updated: g.last_updated.map(|t| t.to_rfc3339()),
                profile_count: count,
            }
        })
        .collect();

    let profiles: Vec<ProfileDto> = state
        .profiles
        .iter()
        .map(|p| {
            let group_core = state
                .get_group(p.group_id)
                .map(|g| g.core)
                .unwrap_or(CoreType::SingBox);
            let preferred = p.core_override.unwrap_or(group_core);
            let resolved_core = match &p.kind {
                ProfileKind::Node(n) => n.resolve_core(preferred),
                ProfileKind::Chain(_) => state
                    .resolve_hops(p.id)
                    .ok()
                    .and_then(|hops| hops.last().map(|h| h.core))
                    .unwrap_or(preferred),
            };
            let (server, server_port, hops, node_form) = match &p.kind {
                ProfileKind::Node(n) => (
                    Some(n.server.clone()),
                    Some(n.server_port),
                    Vec::new(),
                    Some(node_to_form(p, n)),
                ),
                ProfileKind::Chain(c) => (
                    None,
                    None,
                    c.hops.iter().map(|u| u.to_string()).collect(),
                    None,
                ),
            };

            ProfileDto {
                id: p.id.to_string(),
                group_id: p.group_id.to_string(),
                name: p.name.clone(),
                is_chain: p.is_chain(),
                type_label: p.type_label(),
                endpoint_display: p.endpoint_display(),
                resolved_core,
                core_override: p.core_override,
                latency_ms: p.latency_ms,
                raw_uri: p.raw_uri.clone(),
                server,
                server_port,
                hops,
                node_form,
            }
        })
        .collect();

    let normalized_state = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
    ok_json(json!({
        "state_json": normalized_state,
        "groups": groups,
        "profiles": profiles,
        "active_group_id": state.active_group_id.map(|u| u.to_string()),
        "selected_profile_id": state.selected_profile_id.map(|u| u.to_string()),
        "settings": state.settings
    }))
}

pub fn import_text_json(state_json: &str, group_id: &str, raw_text: &str) -> String {
    let mut state = match parse_state(state_json) {
        Ok(s) => s,
        Err(e) => return err_json(e),
    };
    let gid = Uuid::parse_str(group_id)
        .ok()
        .filter(|id| state.get_group(*id).is_some())
        .unwrap_or_else(|| state.ensure_default_group());

    let parsed = parse_import_text(gid, raw_text);
    if parsed.profiles.is_empty() {
        return err_json(if parsed.warnings.is_empty() {
            "未识别到有效节点链接或 JSON/YAML 配置".to_string()
        } else {
            format!("未导入任何节点: {}", parsed.warnings.join("; "))
        });
    }

    let first_id = parsed.profiles[0].id;
    let count = parsed.profiles.len();
    state.profiles.extend(parsed.profiles);
    if state.selected_profile_id.is_none() {
        state.selected_profile_id = Some(first_id);
    }

    let next_json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
    ok_json(json!({
        "state_json": next_json,
        "imported_count": count,
        "warnings": parsed.warnings
    }))
}

pub fn apply_subscription_json(
    state_json: &str,
    group_id: &str,
    body: &str,
    userinfo_header: &str,
) -> String {
    let mut state = match parse_state(state_json) {
        Ok(s) => s,
        Err(e) => return err_json(e),
    };
    let Ok(gid) = Uuid::parse_str(group_id) else {
        return err_json("无效的分组 ID");
    };
    if state.get_group(gid).is_none() {
        return err_json("未找到目标分组");
    }

    let parsed = parse_import_text(gid, body);
    if parsed.profiles.is_empty() {
        return err_json("订阅内容中未解析到有效节点");
    }

    let first_id = parsed.profiles[0].id;
    let count = parsed.profiles.len();
    let user_info = if userinfo_header.trim().is_empty() {
        None
    } else {
        parse_subscription_userinfo(userinfo_header)
    };

    state
        .profiles
        .retain(|p| p.group_id != gid || p.is_chain());
    state.profiles.extend(parsed.profiles);

    if let Some(g) = state.get_group_mut(gid) {
        g.last_updated = Some(Utc::now());
        if user_info.is_some() {
            g.sub_info = user_info;
        }
    }

    if let Some(sel) = state.selected_profile_id {
        if state.get_profile(sel).is_none() {
            state.selected_profile_id = Some(first_id);
        }
    } else {
        state.selected_profile_id = Some(first_id);
    }

    let next_json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
    ok_json(json!({
        "state_json": next_json,
        "imported_count": count,
        "warnings": parsed.warnings
    }))
}

pub fn upsert_group_json(state_json: &str, form_json: &str) -> String {
    let mut state = match parse_state(state_json) {
        Ok(s) => s,
        Err(e) => return err_json(e),
    };
    let form: GroupFormDto = match serde_json::from_str(form_json) {
        Ok(f) => f,
        Err(e) => return err_json(format!("分组参数错误: {e}")),
    };
    if form.name.trim().is_empty() {
        return err_json("分组名称不能为空");
    }

    let sub = form
        .subscription_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let ua = form
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let gid = if let Some(id_str) = form.id.as_deref().filter(|s| !s.is_empty()) {
        let Ok(id) = Uuid::parse_str(id_str) else {
            return err_json("无效的分组 ID");
        };
        if let Some(g) = state.get_group_mut(id) {
            g.name = form.name.trim().to_string();
            g.core = form.core;
            g.subscription_url = sub;
            g.user_agent = ua;
        }
        id
    } else {
        let mut g = Group::new(form.name.trim(), form.core);
        g.subscription_url = sub;
        g.user_agent = ua;
        let id = g.id;
        state.groups.push(g);
        state.active_group_id = Some(id);
        id
    };

    let next_json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
    ok_json(json!({
        "state_json": next_json,
        "group_id": gid.to_string()
    }))
}

pub fn delete_group_json(state_json: &str, group_id: &str) -> String {
    let mut state = match parse_state(state_json) {
        Ok(s) => s,
        Err(e) => return err_json(e),
    };
    if state.groups.len() <= 1 {
        return err_json("至少保留一个分组");
    }
    let Ok(gid) = Uuid::parse_str(group_id) else {
        return err_json("无效的分组 ID");
    };
    state.delete_group(gid);
    let next_json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
    ok_json(json!({ "state_json": next_json }))
}

pub fn upsert_node_json(state_json: &str, form_json: &str) -> String {
    let mut state = match parse_state(state_json) {
        Ok(s) => s,
        Err(e) => return err_json(e),
    };
    let form: NodeFormDto = match serde_json::from_str(form_json) {
        Ok(f) => f,
        Err(e) => return err_json(format!("节点表单格式错误: {e}")),
    };
    if form.name.trim().is_empty() {
        return err_json("节点名称不能为空");
    }
    let gid = Uuid::parse_str(&form.group_id)
        .ok()
        .filter(|id| state.get_group(*id).is_some())
        .unwrap_or_else(|| state.ensure_default_group());

    let node = match form_to_node(&form) {
        Ok(n) => n,
        Err(e) => return err_json(e),
    };

    let pid = if let Some(id_str) = form.id.as_deref().filter(|s| !s.is_empty()) {
        let Ok(id) = Uuid::parse_str(id_str) else {
            return err_json("无效的节点 ID");
        };
        if let Some(p) = state.profiles.iter_mut().find(|p| p.id == id) {
            p.group_id = gid;
            p.name = form.name.trim().to_string();
            p.kind = ProfileKind::Node(node);
            p.core_override = form.core_override;
            p.updated_at = Utc::now();
        }
        id
    } else {
        let mut p = Profile::new_node(gid, form.name.trim(), node);
        p.core_override = form.core_override;
        let id = p.id;
        state.profiles.push(p);
        if state.selected_profile_id.is_none() {
            state.selected_profile_id = Some(id);
        }
        id
    };

    let next_json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
    ok_json(json!({
        "state_json": next_json,
        "profile_id": pid.to_string()
    }))
}

pub fn upsert_chain_json(state_json: &str, form_json: &str) -> String {
    let mut state = match parse_state(state_json) {
        Ok(s) => s,
        Err(e) => return err_json(e),
    };
    let form: ChainFormDto = match serde_json::from_str(form_json) {
        Ok(f) => f,
        Err(e) => return err_json(format!("链式代理参数错误: {e}")),
    };
    if form.name.trim().is_empty() {
        return err_json("链式代理名称不能为空");
    }
    if form.hops.len() < 2 {
        return err_json("链式代理至少需要 2 跳节点");
    }

    let mut hop_uuids = Vec::with_capacity(form.hops.len());
    for h in &form.hops {
        let Ok(u) = Uuid::parse_str(h) else {
            return err_json(format!("无效的跳点 ID: {h}"));
        };
        hop_uuids.push(u);
    }

    let gid = Uuid::parse_str(&form.group_id)
        .ok()
        .filter(|id| state.get_group(*id).is_some())
        .unwrap_or_else(|| state.ensure_default_group());

    let pid = if let Some(id_str) = form.id.as_deref().filter(|s| !s.is_empty()) {
        let Ok(id) = Uuid::parse_str(id_str) else {
            return err_json("无效的链 ID");
        };
        if let Some(p) = state.profiles.iter_mut().find(|p| p.id == id) {
            p.group_id = gid;
            p.name = form.name.trim().to_string();
            p.kind = ProfileKind::Chain(ChainConfig { hops: hop_uuids });
            p.updated_at = Utc::now();
        }
        id
    } else {
        let p = Profile::new_chain(gid, form.name.trim(), hop_uuids);
        let id = p.id;
        state.profiles.push(p);
        id
    };

    if let Err(e) = state.resolve_hops(pid) {
        return err_json(format!("链式拓扑校验失败: {e}"));
    }

    let next_json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
    ok_json(json!({
        "state_json": next_json,
        "profile_id": pid.to_string()
    }))
}

pub fn delete_profile_json(state_json: &str, profile_id: &str) -> String {
    let mut state = match parse_state(state_json) {
        Ok(s) => s,
        Err(e) => return err_json(e),
    };
    let Ok(pid) = Uuid::parse_str(profile_id) else {
        return err_json("无效的节点 ID");
    };
    state.delete_profile(pid);
    let next_json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
    ok_json(json!({ "state_json": next_json }))
}

pub fn update_settings_json(state_json: &str, patch_json: &str) -> String {
    let mut state = match parse_state(state_json) {
        Ok(s) => s,
        Err(e) => return err_json(e),
    };
    let patch: SettingsPatchDto = match serde_json::from_str(patch_json) {
        Ok(p) => p,
        Err(e) => return err_json(format!("设置格式错误: {e}")),
    };

    if let Some(v) = patch.mixed_port {
        if v >= 1024 {
            state.settings.mixed_port = v;
        }
    }
    if let Some(v) = patch.allow_lan {
        state.settings.allow_lan = v;
    }
    if let Some(v) = patch.routing_mode {
        state.settings.routing_mode = v;
    }
    if let Some(v) = patch.tun_mtu {
        state.settings.tun_mtu = v.clamp(1280, 9000);
    }
    if let Some(v) = patch.dns_remote {
        if !v.trim().is_empty() {
            state.settings.dns_remote = v.trim().to_string();
        }
    }
    if let Some(v) = patch.dns_direct {
        if !v.trim().is_empty() {
            state.settings.dns_direct = v.trim().to_string();
        }
    }
    if let Some(v) = patch.log_level {
        if !v.trim().is_empty() {
            state.settings.log_level = v.trim().to_string();
        }
    }
    if let Some(v) = patch.ai_agent_optimize {
        state.settings.ai_agent_optimize = v;
    }
    if let Some(gid_str) = patch.active_group_id {
        if let Ok(gid) = Uuid::parse_str(&gid_str) {
            if state.get_group(gid).is_some() {
                state.active_group_id = Some(gid);
            }
        }
    }
    if let Some(pid_str) = patch.selected_profile_id {
        if pid_str.is_empty() {
            state.selected_profile_id = None;
        } else if let Ok(pid) = Uuid::parse_str(&pid_str) {
            if state.get_profile(pid).is_some() {
                state.selected_profile_id = Some(pid);
            }
        }
    }

    let next_json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
    ok_json(json!({ "state_json": next_json }))
}

pub fn update_latencies_json(state_json: &str, map_json: &str) -> String {
    let mut state = match parse_state(state_json) {
        Ok(s) => s,
        Err(e) => return err_json(e),
    };
    let map: HashMap<String, i32> = match serde_json::from_str(map_json) {
        Ok(m) => m,
        Err(e) => return err_json(format!("延迟数据格式错误: {e}")),
    };
    for p in &mut state.profiles {
        if let Some(ms) = map.get(&p.id.to_string()) {
            p.latency_ms = Some(*ms);
        }
    }
    let next_json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
    ok_json(json!({ "state_json": next_json }))
}

pub fn compile_android_plan_json(
    state_json: &str,
    profile_id: &str,
    base_port: u16,
    asset_dir: &str,
    protect_path: &str,
) -> String {
    let state = match parse_state(state_json) {
        Ok(s) => s,
        Err(e) => return err_json(e),
    };
    let Ok(pid) = Uuid::parse_str(profile_id) else {
        return err_json("请先选择一个有效节点");
    };

    let asset_path = (!asset_dir.trim().is_empty()).then(|| std::path::Path::new(asset_dir.trim()));
    let protect_opt = (!protect_path.trim().is_empty()).then_some(protect_path.trim());
    let mut next_port = base_port.max(20000);
    let plan = match compile_android_plan_ex(&state, pid, asset_path, protect_opt, || {
        let p = next_port;
        next_port = next_port.saturating_add(1);
        Ok(p)
    }) {
        Ok(pl) => pl,
        Err(e) => return err_json(format!("配置编译失败: {e}")),
    };

    let procs: Vec<Value> = plan
        .processes
        .iter()
        .map(|spec| {
            json!({
                "id": spec.id,
                "core": spec.core,
                "role": spec.role,
                "config_json": serde_json::to_string_pretty(&spec.config).unwrap_or_else(|_| "{}".to_string()),
                "wait_ready_port": spec.wait_ready_port,
            })
        })
        .collect();

    let hops: Vec<Value> = plan
        .hop_summary
        .iter()
        .map(|(name, core)| json!({ "name": name, "core": core }))
        .collect();

    ok_json(json!({
        "socks_port": plan.socks_port,
        "http_port": plan.http_port,
        "primary_core": plan.primary_core,
        "is_cross_core": plan.is_cross_core,
        "hops": hops,
        "processes": procs,
        "tun_mtu": state.settings.tun_mtu.clamp(1280, 9000)
    }))
}

pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for nc in chars.by_ref() {
                    if ('@'..='~').contains(&nc) {
                        break;
                    }
                }
            }
            continue;
        }
        if c != '\r' {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_end_to_end_import_chain_and_android_plan() {
        let init = default_state_json();
        let view: Value = serde_json::from_str(&view_state_json(&init)).unwrap();
        assert_eq!(view["ok"], true);
        let gid = view["active_group_id"].as_str().unwrap().to_string();

        let uri = "vless://11111111-2222-3333-4444-555555555555@example.com:443?encryption=none&flow=xtls-rprx-vision&security=reality&sni=www.microsoft.com&fp=chrome&pbk=rO7F3b0Q4J-1111111111111111111111111111111A&sid=abcd&type=tcp#JP-Vision\nhy2://pw@hy2.example.com:443?sni=hy2.example.com#SG-Hy2";
        let imp: Value = serde_json::from_str(&import_text_json(&init, &gid, uri)).unwrap();
        assert_eq!(imp["ok"], true);
        assert_eq!(imp["imported_count"], 2);

        let st1 = imp["state_json"].as_str().unwrap();
        let view1: Value = serde_json::from_str(&view_state_json(st1)).unwrap();
        let pid = view1["profiles"][0]["id"].as_str().unwrap();

        let plan: Value =
            serde_json::from_str(&compile_android_plan_json(st1, pid, 20900, "", "")).unwrap();
        assert_eq!(plan["ok"], true);
        assert_eq!(plan["processes"].as_array().unwrap().len(), 1);
    }
}
