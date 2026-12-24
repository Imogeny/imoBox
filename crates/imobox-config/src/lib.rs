pub mod ai_rules;
pub mod singbox;
pub mod xray;

use std::path::Path;

use imobox_core::{AppState, CoreError, CoreType, ResolvedHop};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error(transparent)]
    Core(#[from] CoreError),

    #[error("protocol unsupported by {core}: {detail}")]
    UnsupportedProtocol { core: &'static str, detail: String },

    #[error("failed to allocate loopback bridge port: {0}")]
    PortAllocation(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProcessRole {
    /// Main user-facing proxy engine
    Primary,
    /// Lightweight loopback bridge segment in a cross-core chain
    BridgeSegment,
    /// Lightweight sing-box TUN gateway forwarding into an Xray backend
    TunGateway,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessSpec {
    pub id: String,
    pub core: CoreType,
    pub role: ProcessRole,
    pub config: Value,
    /// Local loopback port that must accept TCP connections before dependent processes launch.
    pub wait_ready_port: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionPlan {
    /// Ordered startup list: start index 0 first, wait ready, then next...
    pub processes: Vec<ProcessSpec>,
    /// User-facing local SOCKS5 port
    pub socks_port: u16,
    /// User-facing local HTTP proxy port (used by Windows System Proxy)
    pub http_port: u16,
    /// Primary display core for UI status bar
    pub primary_core: CoreType,
    pub uses_tun: bool,
    pub is_cross_core: bool,
    pub hop_summary: Vec<(String, CoreType)>,
}

#[derive(Debug)]
struct Segment {
    core: CoreType,
    hops: Vec<ResolvedHop>,
}

/// Compiles a profile (single node or multi-hop chain, same-core or cross-core, with or without TUN)
/// into an ordered `ExecutionPlan` of native `sing-box` and/or `xray` JSON configurations.
pub fn compile_plan<F>(
    state: &AppState,
    profile_id: Uuid,
    rule_set_dir: Option<&Path>,
    xray_asset_dir: Option<&Path>,
    mut alloc_port: F,
) -> Result<ExecutionPlan, ConfigError>
where
    F: FnMut() -> Result<u16, ConfigError>,
{
    let hops = state.resolve_hops(profile_id)?;
    if hops.is_empty() {
        return Err(ConfigError::Core(CoreError::ProfileNotFound(profile_id)));
    }

    let hop_summary: Vec<(String, CoreType)> =
        hops.iter().map(|h| (h.name.clone(), h.core)).collect();

    // XTLS Vision intentionally rejects UDP/443 (QUIC); reject locally at gateway to avoid wasted dials
    let uses_xtls_vision = hops.iter().any(|h| {
        matches!(
            &h.node.protocol,
            imobox_core::ProtocolConfig::Vless { flow: Some(f), .. }
                if f.to_lowercase().starts_with("xtls-")
        )
    });

    // Group consecutive hops sharing the same CoreType into segments: [front_seg, ..., exit_seg]
    let mut segments: Vec<Segment> = Vec::new();
    for hop in hops {
        if let Some(last) = segments.last_mut() {
            if last.core == hop.core {
                last.hops.push(hop);
                continue;
            }
        }
        segments.push(Segment {
            core: hop.core,
            hops: vec![hop],
        });
    }

    let is_cross_core = segments.len() > 1;
    let tun_enabled = state.settings.tun_enabled;
    let last_idx = segments.len() - 1;
    let primary_core = segments[last_idx].core;

    let mut processes: Vec<ProcessSpec> = Vec::new();
    let mut prev_bridge_port: Option<u16> = None;

    // 1. Build intermediate bridge segments (S_0 .. S_{k-2})
    for (seg_idx, seg) in segments[..last_idx].iter().enumerate() {
        let listen_port = alloc_port()?;
        let (outbounds, exit_tag) = build_segment_outbounds(seg, prev_bridge_port)?;
        let config = match seg.core {
            CoreType::SingBox => singbox::build_bridge_segment_config(
                listen_port,
                outbounds,
                &exit_tag,
                &state.settings.log_level,
            ),
            CoreType::Xray => xray::build_bridge_segment_config(
                listen_port,
                outbounds,
                &exit_tag,
                &state.settings.log_level,
            ),
        };

        processes.push(ProcessSpec {
            id: format!("bridge-{seg_idx}-{}", seg.core.as_str()),
            core: seg.core,
            role: ProcessRole::BridgeSegment,
            config,
            wait_ready_port: Some(listen_port),
        });
        prev_bridge_port = Some(listen_port);
    }

    // 2. Build the final user-facing segment S_{k-1}
    let last_seg = &segments[last_idx];
    let (final_outbounds, final_exit_tag) = build_segment_outbounds(last_seg, prev_bridge_port)?;

    // Determine downstream binary names that TUN must bypass to prevent loopback cycles
    let mut tun_bypass_procs = Vec::new();
    if tun_enabled {
        #[cfg(windows)]
        let (xray_proc, sb_proc) = ("xray.exe", "sing-box.exe");
        #[cfg(not(windows))]
        let (xray_proc, sb_proc) = ("xray", "sing-box");

        if segments.iter().any(|s| s.core == CoreType::Xray) {
            tun_bypass_procs.push(xray_proc.to_string());
        }
        if is_cross_core && segments[..last_idx].iter().any(|s| s.core == CoreType::SingBox) {
            tun_bypass_procs.push(sb_proc.to_string());
        }
    }

    let (socks_port, http_port) = match (last_seg.core, tun_enabled) {
        // Native single-process sing-box (with or without TUN)
        (CoreType::SingBox, _) => {
            let cfg = singbox::build_primary_config(
                &state.settings,
                final_outbounds,
                &final_exit_tag,
                tun_enabled,
                &tun_bypass_procs,
                rule_set_dir,
                uses_xtls_vision,
            );
            processes.push(ProcessSpec {
                id: "primary-sing-box".to_string(),
                core: CoreType::SingBox,
                role: ProcessRole::Primary,
                config: cfg,
                wait_ready_port: Some(state.settings.mixed_port),
            });
            (state.settings.mixed_port, state.settings.mixed_port)
        }

        // Pure Xray without TUN: SOCKS on mixed_port, HTTP on mixed_port + 1
        (CoreType::Xray, false) => {
            let sp = state.settings.mixed_port;
            let hp = state.settings.mixed_port.saturating_add(1);
            let cfg = xray::build_primary_config(
                &state.settings,
                sp,
                hp,
                final_outbounds,
                &final_exit_tag,
                xray_asset_dir,
                uses_xtls_vision,
            );
            processes.push(ProcessSpec {
                id: "primary-xray".to_string(),
                core: CoreType::Xray,
                role: ProcessRole::Primary,
                config: cfg,
                wait_ready_port: Some(sp),
            });
            (sp, hp)
        }

        // Xray WITH TUN: Xray runs as loopback SOCKS backend, lightweight sing-box runs as TUN + mixed gateway
        (CoreType::Xray, true) => {
            let xray_backend_port = alloc_port()?;
            let xray_cfg = xray::build_bridge_segment_config(
                xray_backend_port,
                final_outbounds,
                &final_exit_tag,
                &state.settings.log_level,
            );
            processes.push(ProcessSpec {
                id: "primary-xray-backend".to_string(),
                core: CoreType::Xray,
                role: ProcessRole::Primary,
                config: xray_cfg,
                wait_ready_port: Some(xray_backend_port),
            });

            let gw_outbound = singbox::build_socks_bridge_outbound("xray-backend", xray_backend_port);
            let gw_cfg = singbox::build_primary_config(
                &state.settings,
                vec![gw_outbound],
                "xray-backend",
                true,
                &tun_bypass_procs,
                rule_set_dir,
                uses_xtls_vision,
            );
            processes.push(ProcessSpec {
                id: "tun-gateway-sing-box".to_string(),
                core: CoreType::SingBox,
                role: ProcessRole::TunGateway,
                config: gw_cfg,
                wait_ready_port: Some(state.settings.mixed_port),
            });
            (state.settings.mixed_port, state.settings.mixed_port)
        }
    };

    Ok(ExecutionPlan {
        processes,
        socks_port,
        http_port,
        primary_core,
        uses_tun: tun_enabled,
        is_cross_core: is_cross_core || (primary_core == CoreType::Xray && tun_enabled),
        hop_summary,
    })
}

/// Compiles a profile for Android (`VpnService` + `hev-socks5-tunnel` -> local SOCKS5 core).
///
/// Key differences from Windows desktop:
/// - Pure `sing-box` AND pure `Xray` each run in a **single Go process** (saving ~40 MB RAM
///   on Android 15–17 compared to spawning an extra sing-box TUN gateway), because the ultra-light
///   C `hev-socks5-tunnel` handles Android's `VpnService` TUN fd directly.
/// - `sing-box` disables `auto_detect_interface` to avoid Android 11+ SELinux netlink denials
///   for non-root processes (`addDisallowedApplication` already prevents routing loops).
/// - `Xray` enables built-in DoH DNS + port-53 hijack (`dns-out`) so TUN UDP/53 queries are
///   resolved via the user's configured DoH server with zero DNS leak.
/// - Cross-core chains still bridge segments cleanly over `127.0.0.1` loopback SOCKS5.
pub fn compile_android_plan<F>(
    state: &AppState,
    profile_id: Uuid,
    alloc_port: F,
) -> Result<ExecutionPlan, ConfigError>
where
    F: FnMut() -> Result<u16, ConfigError>,
{
    compile_android_plan_with_assets(state, profile_id, None, alloc_port)
}

/// Compiles a profile for Android with an optional `asset_dir` containing bundled
/// `geoip-cn.srs`/`geosite-cn.srs` (sing-box) and `geoip.dat`/`geosite.dat` (Xray).
pub fn compile_android_plan_with_assets<F>(
    state: &AppState,
    profile_id: Uuid,
    asset_dir: Option<&Path>,
    alloc_port: F,
) -> Result<ExecutionPlan, ConfigError>
where
    F: FnMut() -> Result<u16, ConfigError>,
{
    compile_android_plan_ex(state, profile_id, asset_dir, None, alloc_port)
}

/// Full Android plan compiler supporting both bundled geo `asset_dir` and a Unix domain
/// socket `protect_path` for per-socket `VpnService.protect(fd)` in `sing-box`.
pub fn compile_android_plan_ex<F>(
    state: &AppState,
    profile_id: Uuid,
    asset_dir: Option<&Path>,
    protect_path: Option<&str>,
    mut alloc_port: F,
) -> Result<ExecutionPlan, ConfigError>
where
    F: FnMut() -> Result<u16, ConfigError>,
{
    let hops = state.resolve_hops(profile_id)?;
    if hops.is_empty() {
        return Err(ConfigError::Core(CoreError::ProfileNotFound(profile_id)));
    }

    let hop_summary: Vec<(String, CoreType)> =
        hops.iter().map(|h| (h.name.clone(), h.core)).collect();

    let server_domains: Vec<String> = hops
        .iter()
        .map(|h| h.node.server.trim())
        .filter(|s| {
            !s.is_empty()
                && s.trim_matches(|c| c == '[' || c == ']')
                    .parse::<std::net::IpAddr>()
                    .is_err()
        })
        .map(str::to_string)
        .collect();

    let uses_xtls_vision = hops.iter().any(|h| {
        matches!(
            &h.node.protocol,
            imobox_core::ProtocolConfig::Vless { flow: Some(f), .. }
                if f.to_lowercase().starts_with("xtls-")
        )
    });

    let mut segments: Vec<Segment> = Vec::new();
    for hop in hops {
        if let Some(last) = segments.last_mut() {
            if last.core == hop.core {
                last.hops.push(hop);
                continue;
            }
        }
        segments.push(Segment {
            core: hop.core,
            hops: vec![hop],
        });
    }

    let is_cross_core = segments.len() > 1;
    let last_idx = segments.len() - 1;
    let primary_core = segments[last_idx].core;

    let mut processes: Vec<ProcessSpec> = Vec::new();
    let mut prev_bridge_port: Option<u16> = None;

    for (seg_idx, seg) in segments[..last_idx].iter().enumerate() {
        let listen_port = alloc_port()?;
        let (outbounds, exit_tag) = build_segment_outbounds(seg, prev_bridge_port)?;
        let config = match seg.core {
            CoreType::SingBox => singbox::build_bridge_segment_config_ex(
                listen_port,
                outbounds,
                &exit_tag,
                &state.settings.log_level,
                protect_path,
            ),
            CoreType::Xray => xray::build_bridge_segment_config(
                listen_port,
                outbounds,
                &exit_tag,
                &state.settings.log_level,
            ),
        };

        processes.push(ProcessSpec {
            id: format!("bridge-{seg_idx}-{}", seg.core.as_str()),
            core: seg.core,
            role: ProcessRole::BridgeSegment,
            config,
            wait_ready_port: Some(listen_port),
        });
        prev_bridge_port = Some(listen_port);
    }

    let last_seg = &segments[last_idx];
    let (final_outbounds, final_exit_tag) = build_segment_outbounds(last_seg, prev_bridge_port)?;

    let (socks_port, http_port) = match last_seg.core {
        CoreType::SingBox => {
            let cfg = singbox::build_primary_config_ex(
                &state.settings,
                final_outbounds,
                &final_exit_tag,
                false,
                &[],
                asset_dir,
                uses_xtls_vision,
                false,
                protect_path,
            );
            processes.push(ProcessSpec {
                id: "primary-sing-box".to_string(),
                core: CoreType::SingBox,
                role: ProcessRole::Primary,
                config: cfg,
                wait_ready_port: Some(state.settings.mixed_port),
            });
            (state.settings.mixed_port, state.settings.mixed_port)
        }
        CoreType::Xray => {
            let sp = state.settings.mixed_port;
            let hp = state.settings.mixed_port.saturating_add(1);
            let cfg = xray::build_primary_config_ex(
                &state.settings,
                sp,
                hp,
                final_outbounds,
                &final_exit_tag,
                asset_dir,
                uses_xtls_vision,
                true,
                &server_domains,
            );
            processes.push(ProcessSpec {
                id: "primary-xray".to_string(),
                core: CoreType::Xray,
                role: ProcessRole::Primary,
                config: cfg,
                wait_ready_port: Some(sp),
            });
            (sp, hp)
        }
    };

    Ok(ExecutionPlan {
        processes,
        socks_port,
        http_port,
        primary_core,
        uses_tun: true,
        is_cross_core,
        hop_summary,
    })
}

fn build_segment_outbounds(
    seg: &Segment,
    prev_bridge_port: Option<u16>,
) -> Result<(Vec<Value>, String), ConfigError> {
    let mut outbounds = Vec::new();
    let mut prev_tag: Option<String> = None;

    if let Some(port) = prev_bridge_port {
        let tag = "bridge_prev".to_string();
        let ob = match seg.core {
            CoreType::SingBox => singbox::build_socks_bridge_outbound(&tag, port),
            CoreType::Xray => xray::build_socks_bridge_outbound(&tag, port),
        };
        outbounds.push(ob);
        prev_tag = Some(tag);
    }

    for (idx, hop) in seg.hops.iter().enumerate() {
        let tag = format!("hop_{idx}");
        let ob = match seg.core {
            CoreType::SingBox => singbox::build_outbound(&tag, &hop.node, prev_tag.as_deref())?,
            CoreType::Xray => xray::build_outbound(&tag, &hop.node, prev_tag.as_deref())?,
        };
        outbounds.push(ob);
        prev_tag = Some(tag);
    }

    let exit_tag = prev_tag.unwrap_or_else(|| "direct".to_string());
    Ok((outbounds, exit_tag))
}

#[cfg(test)]
mod tests {
    use super::*;
    use imobox_core::{Group, NodeConfig, Profile, ProtocolConfig, TlsConfig, TransportConfig};

    fn hy2_node() -> NodeConfig {
        NodeConfig {
            server: "front-hy2.example.com".into(),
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
                server_name: Some("front-hy2.example.com".into()),
                alpn: vec![],
                fingerprint: None,
                insecure: false,
            },
        }
    }

    fn vless_xhttp_node() -> NodeConfig {
        NodeConfig {
            server: "exit-xhttp.example.com".into(),
            server_port: 443,
            protocol: ProtocolConfig::Vless {
                uuid: "11111111-1111-1111-1111-111111111111".into(),
                flow: None,
                encryption: Some("none".into()),
                packet_encoding: None,
            },
            transport: TransportConfig::Xhttp {
                path: "/split".into(),
                host: Some("exit-xhttp.example.com".into()),
                mode: Some("auto".into()),
                extra: None,
            },
            tls: TlsConfig::Tls {
                server_name: Some("exit-xhttp.example.com".into()),
                alpn: vec![],
                fingerprint: Some("chrome".into()),
                insecure: false,
            },
        }
    }

    #[test]
    fn compiles_cross_core_chain_with_tun_bridge() {
        let mut state = AppState::default_initialized();
        state.settings.tun_enabled = true;

        let sb_group = state.groups[0].id;
        let xr_group = Group::new("Xray组", CoreType::Xray);
        let xr_group_id = xr_group.id;
        state.groups.push(xr_group);

        let p_front = Profile::new_node(sb_group, "Hy2前置", hy2_node());
        let p_exit = Profile::new_node(xr_group_id, "XHTTP落地", vless_xhttp_node());
        let chain = Profile::new_chain(sb_group, "Hy2->XHTTP", vec![p_front.id, p_exit.id]);
        let chain_id = chain.id;
        state.profiles.extend([p_front, p_exit, chain]);

        let mut next_port = 31000u16;
        let plan = compile_plan(&state, chain_id, None, None, || {
            let p = next_port;
            next_port += 1;
            Ok(p)
        })
        .unwrap();

        // Expect 3 processes:
        // 0: bridge-0-sing-box (Hy2 front listening on 31000)
        // 1: primary-xray-backend (XHTTP exit dialing 31000, listening on 31001)
        // 2: tun-gateway-sing-box (TUN + mixed forwarding to 31001, bypassing xray.exe)
        assert_eq!(plan.processes.len(), 3);
        assert_eq!(plan.processes[0].core, CoreType::SingBox);
        assert_eq!(plan.processes[0].role, ProcessRole::BridgeSegment);
        assert_eq!(plan.processes[0].wait_ready_port, Some(31000));

        assert_eq!(plan.processes[1].core, CoreType::Xray);
        assert_eq!(plan.processes[1].role, ProcessRole::Primary);
        assert_eq!(plan.processes[1].wait_ready_port, Some(31001));

        assert_eq!(plan.processes[2].core, CoreType::SingBox);
        assert_eq!(plan.processes[2].role, ProcessRole::TunGateway);
        assert!(plan.uses_tun);
        assert!(plan.is_cross_core);
    }

    #[test]
    fn compiles_same_core_singbox_chain_into_single_process() {
        let mut state = AppState::default_initialized();
        let sb_group = state.groups[0].id;
        let p1 = Profile::new_node(sb_group, "Hop1", hy2_node());
        let p2 = Profile::new_node(sb_group, "Hop2", hy2_node());
        let chain = Profile::new_chain(sb_group, "SB-2Hop", vec![p1.id, p2.id]);
        let cid = chain.id;
        state.profiles.extend([p1, p2, chain]);

        let plan = compile_plan(&state, cid, None, None, || Ok(40000)).unwrap();
        assert_eq!(plan.processes.len(), 1);
        assert_eq!(plan.processes[0].core, CoreType::SingBox);
        assert!(!plan.is_cross_core);

        let outbounds = plan.processes[0].config["outbounds"].as_array().unwrap();
        let hop1 = outbounds.iter().find(|o| o["tag"] == "hop_1").unwrap();
        assert_eq!(hop1["detour"], "hop_0");
    }
}
