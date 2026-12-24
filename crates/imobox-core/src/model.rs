use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum CoreType {
    #[default]
    SingBox,
    Xray,
}

impl CoreType {
    pub fn as_str(&self) -> &'static str {
        match self {
            CoreType::SingBox => "sing-box",
            CoreType::Xray => "xray",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            CoreType::SingBox => "sing-box",
            CoreType::Xray => "Xray",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RoutingMode {
    #[default]
    BypassCn,
    Global,
    Direct,
}

impl RoutingMode {
    pub fn label_zh(&self) -> &'static str {
        match self {
            RoutingMode::BypassCn => "绕过大陆",
            RoutingMode::Global => "全局代理",
            RoutingMode::Direct => "全局直连",
        }
    }

    pub fn all() -> [RoutingMode; 3] {
        [RoutingMode::BypassCn, RoutingMode::Global, RoutingMode::Direct]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum TransportConfig {
    #[default]
    Tcp,
    Http {
        #[serde(default)]
        host: Vec<String>,
        #[serde(default)]
        path: String,
    },
    Ws {
        #[serde(default)]
        path: String,
        #[serde(default)]
        host: Option<String>,
        #[serde(default)]
        headers: BTreeMap<String, String>,
        #[serde(default)]
        max_early_data: Option<u32>,
        #[serde(default)]
        early_data_header_name: Option<String>,
    },
    Grpc {
        #[serde(default)]
        service_name: String,
        #[serde(default)]
        multi_mode: bool,
    },
    HttpUpgrade {
        #[serde(default)]
        path: String,
        #[serde(default)]
        host: Option<String>,
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
    /// Xray-native XHTTP (SplitHTTP) transport
    Xhttp {
        #[serde(default)]
        path: String,
        #[serde(default)]
        host: Option<String>,
        #[serde(default)]
        mode: Option<String>,
        #[serde(default)]
        extra: Option<serde_json::Value>,
    },
}

impl TransportConfig {
    pub fn label(&self) -> &'static str {
        match self {
            TransportConfig::Tcp => "tcp",
            TransportConfig::Http { .. } => "http",
            TransportConfig::Ws { .. } => "ws",
            TransportConfig::Grpc { .. } => "grpc",
            TransportConfig::HttpUpgrade { .. } => "httpupgrade",
            TransportConfig::Xhttp { .. } => "xhttp",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum TlsConfig {
    #[default]
    None,
    Tls {
        #[serde(default)]
        server_name: Option<String>,
        #[serde(default)]
        alpn: Vec<String>,
        #[serde(default)]
        fingerprint: Option<String>,
        #[serde(default)]
        insecure: bool,
    },
    Reality {
        server_name: String,
        #[serde(default)]
        fingerprint: Option<String>,
        public_key: String,
        #[serde(default)]
        short_id: Option<String>,
        #[serde(default)]
        spider_x: Option<String>,
    },
}

impl TlsConfig {
    pub fn label(&self) -> &'static str {
        match self {
            TlsConfig::None => "none",
            TlsConfig::Tls { .. } => "tls",
            TlsConfig::Reality { .. } => "reality",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "protocol", rename_all = "kebab-case")]
pub enum ProtocolConfig {
    Vless {
        uuid: String,
        #[serde(default)]
        flow: Option<String>,
        #[serde(default)]
        encryption: Option<String>,
        #[serde(default)]
        packet_encoding: Option<String>,
    },
    Vmess {
        uuid: String,
        #[serde(default)]
        alter_id: u16,
        #[serde(default = "default_vmess_security")]
        security: String,
    },
    Trojan {
        password: String,
    },
    Shadowsocks {
        method: String,
        password: String,
        #[serde(default)]
        plugin: Option<String>,
        #[serde(default)]
        plugin_opts: Option<String>,
    },
    Hysteria2 {
        password: String,
        #[serde(default)]
        obfs: Option<String>,
        #[serde(default)]
        obfs_password: Option<String>,
        #[serde(default)]
        up_mbps: Option<u32>,
        #[serde(default)]
        down_mbps: Option<u32>,
        #[serde(default)]
        ports: Option<String>,
    },
    Tuic {
        uuid: String,
        password: String,
        #[serde(default)]
        congestion_control: Option<String>,
        #[serde(default)]
        udp_relay_mode: Option<String>,
        #[serde(default)]
        zero_rtt_handshake: bool,
    },
    Socks {
        #[serde(default)]
        username: Option<String>,
        #[serde(default)]
        password: Option<String>,
        #[serde(default = "default_socks_version")]
        version: String,
    },
    Http {
        #[serde(default)]
        username: Option<String>,
        #[serde(default)]
        password: Option<String>,
    },
    /// Pass-through raw outbound JSON for either sing-box or Xray
    RawOutbound {
        core: CoreType,
        outbound: serde_json::Value,
    },
}

fn default_vmess_security() -> String {
    "auto".to_string()
}

fn default_socks_version() -> String {
    "5".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeConfig {
    pub server: String,
    pub server_port: u16,
    pub protocol: ProtocolConfig,
    #[serde(default)]
    pub transport: TransportConfig,
    #[serde(default)]
    pub tls: TlsConfig,
}

impl NodeConfig {
    pub fn protocol_label(&self) -> &'static str {
        match &self.protocol {
            ProtocolConfig::Vless { .. } => "VLESS",
            ProtocolConfig::Vmess { .. } => "VMess",
            ProtocolConfig::Trojan { .. } => "Trojan",
            ProtocolConfig::Shadowsocks { .. } => "SS",
            ProtocolConfig::Hysteria2 { .. } => "Hy2",
            ProtocolConfig::Tuic { .. } => "TUIC",
            ProtocolConfig::Socks { .. } => "SOCKS",
            ProtocolConfig::Http { .. } => "HTTP",
            ProtocolConfig::RawOutbound { core, .. } => match core {
                CoreType::SingBox => "RAW-SB",
                CoreType::Xray => "RAW-XR",
            },
        }
    }

    pub fn endpoint_display(&self) -> String {
        if self.server.is_empty() && self.server_port == 0 {
            return "(custom)".to_string();
        }
        if self.server.contains(':') && !self.server.starts_with('[') {
            format!("[{}]:{}", self.server, self.server_port)
        } else {
            format!("{}:{}", self.server, self.server_port)
        }
    }

    /// Returns a required core if the protocol/transport is strictly exclusive to one core.
    pub fn required_core(&self) -> Option<CoreType> {
        match &self.protocol {
            ProtocolConfig::Hysteria2 { .. } | ProtocolConfig::Tuic { .. } => {
                Some(CoreType::SingBox)
            }
            ProtocolConfig::RawOutbound { core, .. } => Some(*core),
            _ => match &self.transport {
                TransportConfig::Xhttp { .. } => Some(CoreType::Xray),
                _ => None,
            },
        }
    }

    /// Resolves the actual core to run this node under, falling back to `group_core`
    /// unless the protocol/transport strictly requires a specific core.
    pub fn resolve_core(&self, preferred: CoreType) -> CoreType {
        self.required_core().unwrap_or(preferred)
    }

    pub fn compatibility_note(&self, configured_core: CoreType) -> Option<String> {
        if let Some(req) = self.required_core() {
            if req != configured_core {
                return Some(format!(
                    "{} ({}) 仅支持 {}，运行时将自动切换至 {}",
                    self.protocol_label(),
                    self.transport.label(),
                    req.display_name(),
                    req.display_name()
                ));
            }
        }
        None
    }
}

/// NekoBox-style chain proxy entry.
/// Traffic flows through `hops[0]` (entry/前置) -> ... -> `hops[last]` (exit/落地).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainConfig {
    pub hops: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ProfileKind {
    Node(NodeConfig),
    Chain(ChainConfig),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: Uuid,
    pub group_id: Uuid,
    pub name: String,
    pub kind: ProfileKind,
    #[serde(default)]
    pub core_override: Option<CoreType>,
    #[serde(default)]
    pub raw_uri: Option<String>,
    /// None = untested, Some(-1) = unreachable/timeout, Some(ms) = RTT ms
    #[serde(default)]
    pub latency_ms: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Profile {
    pub fn new_node(group_id: Uuid, name: impl Into<String>, node: NodeConfig) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4(),
            group_id,
            name: name.into(),
            kind: ProfileKind::Node(node),
            core_override: None,
            raw_uri: None,
            latency_ms: None,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn new_chain(group_id: Uuid, name: impl Into<String>, hops: Vec<Uuid>) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4(),
            group_id,
            name: name.into(),
            kind: ProfileKind::Chain(ChainConfig { hops }),
            core_override: None,
            raw_uri: None,
            latency_ms: None,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn is_chain(&self) -> bool {
        matches!(self.kind, ProfileKind::Chain(_))
    }

    pub fn type_label(&self) -> String {
        match &self.kind {
            ProfileKind::Node(n) => n.protocol_label().to_string(),
            ProfileKind::Chain(c) => format!("CHAIN ({}跳)", c.hops.len()),
        }
    }

    pub fn endpoint_display(&self) -> String {
        match &self.kind {
            ProfileKind::Node(n) => n.endpoint_display(),
            ProfileKind::Chain(c) => format!("{} 跳链式代理", c.hops.len()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SubscriptionUserInfo {
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    pub expire: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub core: CoreType,
    #[serde(default)]
    pub subscription_url: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub sub_info: Option<SubscriptionUserInfo>,
    #[serde(default)]
    pub last_updated: Option<DateTime<Utc>>,
    #[serde(default)]
    pub order: i32,
}

impl Group {
    pub fn new(name: impl Into<String>, core: CoreType) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            core,
            subscription_url: None,
            user_agent: None,
            sub_info: None,
            last_updated: None,
            order: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HotkeyBindings {
    #[serde(default)]
    pub toggle_tun: String,
    #[serde(default)]
    pub toggle_system_proxy: String,
    #[serde(default)]
    pub toggle_window: String,
    #[serde(default)]
    pub import_clipboard: String,
    #[serde(default)]
    pub reload_core: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default = "default_mixed_port")]
    pub mixed_port: u16,
    #[serde(default)]
    pub allow_lan: bool,
    #[serde(default)]
    pub routing_mode: RoutingMode,
    #[serde(default)]
    pub system_proxy_enabled: bool,
    #[serde(default)]
    pub tun_enabled: bool,
    #[serde(default = "default_tun_mtu")]
    pub tun_mtu: u16,
    #[serde(default = "default_tun_stack")]
    pub tun_stack: String,
    #[serde(default = "default_singbox_path")]
    pub singbox_path: String,
    #[serde(default = "default_xray_path")]
    pub xray_path: String,
    #[serde(default = "default_rule_set_dir")]
    pub rule_set_dir: String,
    #[serde(default)]
    pub start_minimized: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default)]
    pub hotkeys: HotkeyBindings,
    #[serde(default = "default_proxy_bypass")]
    pub proxy_bypass: String,
    #[serde(default = "default_test_url")]
    pub test_url: String,
    #[serde(default = "default_dns_remote")]
    pub dns_remote: String,
    #[serde(default = "default_dns_direct")]
    pub dns_direct: String,
    #[serde(default = "default_log_level")]
    pub log_level: String,
    #[serde(default = "default_true")]
    pub ai_agent_optimize: bool,
    #[serde(default)]
    pub dirty_system_proxy: bool,
}

fn default_mixed_port() -> u16 {
    20808
}
fn default_tun_mtu() -> u16 {
    1500
}
fn default_tun_stack() -> String {
    "mixed".to_string()
}
fn default_singbox_path() -> String {
    #[cfg(windows)]
    {
        "bin/sing-box.exe".to_string()
    }
    #[cfg(not(windows))]
    {
        "bin/sing-box".to_string()
    }
}
fn default_xray_path() -> String {
    #[cfg(windows)]
    {
        "bin/xray.exe".to_string()
    }
    #[cfg(not(windows))]
    {
        "bin/xray".to_string()
    }
}
fn default_rule_set_dir() -> String {
    "bin/rules".to_string()
}
fn default_true() -> bool {
    true
}
fn default_proxy_bypass() -> String {
    "localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*;<local>".to_string()
}
fn default_test_url() -> String {
    "http://www.gstatic.com/generate_204".to_string()
}
fn default_dns_remote() -> String {
    "https://1.1.1.1/dns-query".to_string()
}
fn default_dns_direct() -> String {
    "223.5.5.5".to_string()
}
fn default_log_level() -> String {
    "warning".to_string()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            mixed_port: default_mixed_port(),
            allow_lan: false,
            routing_mode: RoutingMode::BypassCn,
            system_proxy_enabled: false,
            tun_enabled: false,
            tun_mtu: default_tun_mtu(),
            tun_stack: default_tun_stack(),
            singbox_path: default_singbox_path(),
            xray_path: default_xray_path(),
            rule_set_dir: default_rule_set_dir(),
            start_minimized: false,
            close_to_tray: true,
            hotkeys: HotkeyBindings::default(),
            proxy_bypass: default_proxy_bypass(),
            test_url: default_test_url(),
            dns_remote: default_dns_remote(),
            dns_direct: default_dns_direct(),
            log_level: default_log_level(),
            ai_agent_optimize: true,
            dirty_system_proxy: false,
        }
    }
}

/// Flattened, validated hop ready for config compilation.
#[derive(Debug, Clone)]
pub struct ResolvedHop {
    pub profile_id: Uuid,
    pub name: String,
    pub core: CoreType,
    pub node: NodeConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppState {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub groups: Vec<Group>,
    pub profiles: Vec<Profile>,
    pub active_group_id: Option<Uuid>,
    pub selected_profile_id: Option<Uuid>,
    #[serde(default)]
    pub settings: AppSettings,
}

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

impl Default for AppState {
    fn default() -> Self {
        Self::default_initialized()
    }
}

impl AppState {
    pub fn default_initialized() -> Self {
        let default_group = Group::new("默认分组", CoreType::SingBox);
        let group_id = default_group.id;
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            groups: vec![default_group],
            profiles: Vec::new(),
            active_group_id: Some(group_id),
            selected_profile_id: None,
            settings: AppSettings::default(),
        }
    }

    pub fn ensure_default_group(&mut self) -> Uuid {
        if self.groups.is_empty() {
            let g = Group::new("默认分组", CoreType::SingBox);
            let id = g.id;
            self.groups.push(g);
            self.active_group_id = Some(id);
            return id;
        }
        if let Some(active) = self.active_group_id {
            if self.groups.iter().any(|g| g.id == active) {
                return active;
            }
        }
        let first = self.groups[0].id;
        self.active_group_id = Some(first);
        first
    }

    pub fn get_group(&self, id: Uuid) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn get_group_mut(&mut self, id: Uuid) -> Option<&mut Group> {
        self.groups.iter_mut().find(|g| g.id == id)
    }

    pub fn get_profile(&self, id: Uuid) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn get_profile_mut(&mut self, id: Uuid) -> Option<&mut Profile> {
        self.profiles.iter_mut().find(|p| p.id == id)
    }

    pub fn profiles_in_group(&self, group_id: Uuid) -> Vec<&Profile> {
        self.profiles
            .iter()
            .filter(|p| p.group_id == group_id)
            .collect()
    }

    /// Returns the configured core for a profile (profile override -> group default -> SingBox),
    /// adjusted for protocol-exclusive requirements on single nodes.
    pub fn effective_core(&self, profile: &Profile) -> CoreType {
        let group_core = self
            .get_group(profile.group_id)
            .map(|g| g.core)
            .unwrap_or(CoreType::SingBox);
        let preferred = profile.core_override.unwrap_or(group_core);
        match &profile.kind {
            ProfileKind::Node(n) => n.resolve_core(preferred),
            ProfileKind::Chain(_) => preferred,
        }
    }

    /// Expands a profile (single node or multi-hop chain, including nested chains)
    /// into a linear ordered sequence of hops: `[front, ..., exit]`.
    pub fn resolve_hops(&self, profile_id: Uuid) -> Result<Vec<ResolvedHop>, CoreError> {
        let mut visiting = HashSet::new();
        let mut out = Vec::new();
        self.resolve_hops_inner(profile_id, &mut visiting, &mut out)?;
        Ok(out)
    }

    fn resolve_hops_inner(
        &self,
        profile_id: Uuid,
        visiting: &mut HashSet<Uuid>,
        out: &mut Vec<ResolvedHop>,
    ) -> Result<(), CoreError> {
        if !visiting.insert(profile_id) {
            return Err(CoreError::ChainCycleDetected(profile_id));
        }

        let profile = self
            .get_profile(profile_id)
            .ok_or(CoreError::ProfileNotFound(profile_id))?;

        match &profile.kind {
            ProfileKind::Node(node) => {
                let core = self.effective_core(profile);
                out.push(ResolvedHop {
                    profile_id: profile.id,
                    name: profile.name.clone(),
                    core,
                    node: node.clone(),
                });
            }
            ProfileKind::Chain(chain) => {
                if chain.hops.len() < 2 {
                    visiting.remove(&profile_id);
                    return Err(CoreError::ChainTooShort(chain.hops.len()));
                }
                for hop_id in &chain.hops {
                    if self.get_profile(*hop_id).is_none() {
                        visiting.remove(&profile_id);
                        return Err(CoreError::ChainHopMissing(*hop_id));
                    }
                    self.resolve_hops_inner(*hop_id, visiting, out)?;
                }
            }
        }

        visiting.remove(&profile_id);
        Ok(())
    }

    /// Replaces non-chain profiles in `group_id` with newly fetched subscription profiles,
    /// preserving any user-defined Chain profiles and trying to maintain active selection.
    pub fn replace_subscription_profiles(
        &mut self,
        group_id: Uuid,
        mut incoming: Vec<Profile>,
        sub_info: Option<SubscriptionUserInfo>,
    ) -> Result<usize, CoreError> {
        if self.get_group(group_id).is_none() {
            return Err(CoreError::GroupNotFound(group_id));
        }

        let prev_selected_key: Option<(String, String)> = self
            .selected_profile_id
            .and_then(|id| self.get_profile(id))
            .filter(|p| p.group_id == group_id && !p.is_chain())
            .map(|p| (p.name.clone(), p.endpoint_display()));

        // Keep profiles from other groups + user-created Chain profiles in this group
        self.profiles
            .retain(|p| p.group_id != group_id || p.is_chain());

        for p in &mut incoming {
            p.group_id = group_id;
        }

        let count = incoming.len();

        // Restore selection if a matching node still exists
        if let Some((prev_name, prev_ep)) = prev_selected_key {
            let matched = incoming
                .iter()
                .find(|p| p.name == prev_name && p.endpoint_display() == prev_ep)
                .or_else(|| incoming.iter().find(|p| p.name == prev_name));
            if let Some(m) = matched {
                self.selected_profile_id = Some(m.id);
            } else {
                self.selected_profile_id = incoming.first().map(|p| p.id);
            }
        }

        self.profiles.extend(incoming);

        if let Some(group) = self.get_group_mut(group_id) {
            group.last_updated = Some(Utc::now());
            if sub_info.is_some() {
                group.sub_info = sub_info;
            }
        }

        Ok(count)
    }

    pub fn delete_profile(&mut self, profile_id: Uuid) -> bool {
        let before = self.profiles.len();
        self.profiles.retain(|p| p.id != profile_id);
        if self.selected_profile_id == Some(profile_id) {
            self.selected_profile_id = None;
        }
        // Clean dangling references from chains? Keep them visible or prune:
        // We prune deleted hop IDs only if explicitly edited, or keep error clear in resolve_hops.
        self.profiles.len() != before
    }

    pub fn delete_group(&mut self, group_id: Uuid) -> bool {
        if self.groups.len() <= 1 {
            return false;
        }
        let before = self.groups.len();
        self.groups.retain(|g| g.id != group_id);
        self.profiles.retain(|p| p.group_id != group_id);
        if let Some(sel) = self.selected_profile_id {
            if self.get_profile(sel).is_none() {
                self.selected_profile_id = None;
            }
        }
        self.ensure_default_group();
        self.groups.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_node(server: &str, port: u16) -> NodeConfig {
        NodeConfig {
            server: server.to_string(),
            server_port: port,
            protocol: ProtocolConfig::Trojan {
                password: "secret".to_string(),
            },
            transport: TransportConfig::Tcp,
            tls: TlsConfig::Tls {
                server_name: Some(server.to_string()),
                alpn: vec![],
                fingerprint: None,
                insecure: false,
            },
        }
    }

    #[test]
    fn resolves_multihop_and_detects_cycles() {
        let mut state = AppState::default_initialized();
        let g1 = state.groups[0].id;
        let g2 = Group::new("Xray组", CoreType::Xray);
        let g2_id = g2.id;
        state.groups.push(g2);

        let p1 = Profile::new_node(g1, "前置-SB", sample_node("front.example.com", 443));
        let p2 = Profile::new_node(g2_id, "落地-XR", sample_node("exit.example.com", 443));
        let chain = Profile::new_chain(g1, "双核链", vec![p1.id, p2.id]);
        let chain_id = chain.id;
        let p1_id = p1.id;
        let p2_id = p2.id;

        state.profiles.extend([p1, p2, chain]);

        let hops = state.resolve_hops(chain_id).unwrap();
        assert_eq!(hops.len(), 2);
        assert_eq!(hops[0].profile_id, p1_id);
        assert_eq!(hops[0].core, CoreType::SingBox);
        assert_eq!(hops[1].profile_id, p2_id);
        assert_eq!(hops[1].core, CoreType::Xray);

        // Introduce cycle: chain -> chain
        if let Some(c) = state.get_profile_mut(chain_id) {
            c.kind = ProfileKind::Chain(ChainConfig {
                hops: vec![p1_id, chain_id],
            });
        }
        assert!(matches!(
            state.resolve_hops(chain_id),
            Err(CoreError::ChainCycleDetected(_))
        ));
    }

    #[test]
    fn exclusive_protocols_auto_resolve_core() {
        let hy2 = NodeConfig {
            server: "hy2.example.com".into(),
            server_port: 443,
            protocol: ProtocolConfig::Hysteria2 {
                password: "pw".into(),
                obfs: None,
                obfs_password: None,
                up_mbps: None,
                down_mbps: None,
                ports: None,
            },
            transport: TransportConfig::Tcp,
            tls: TlsConfig::Tls {
                server_name: Some("hy2.example.com".into()),
                alpn: vec![],
                fingerprint: None,
                insecure: false,
            },
        };
        assert_eq!(hy2.resolve_core(CoreType::Xray), CoreType::SingBox);

        let xhttp = NodeConfig {
            server: "x.example.com".into(),
            server_port: 443,
            protocol: ProtocolConfig::Vless {
                uuid: "11111111-1111-1111-1111-111111111111".into(),
                flow: None,
                encryption: None,
                packet_encoding: None,
            },
            transport: TransportConfig::Xhttp {
                path: "/x".into(),
                host: None,
                mode: Some("auto".into()),
                extra: None,
            },
            tls: TlsConfig::None,
        };
        assert_eq!(xhttp.resolve_core(CoreType::SingBox), CoreType::Xray);
    }
}
