use std::fs;
use std::process::Command;

use imobox_config::{
    compile_android_plan, compile_android_plan_ex, compile_android_plan_with_assets, compile_plan,
};
use imobox_core::{
    AppState, CoreType, Group, NodeConfig, Profile, ProtocolConfig, TlsConfig, TransportConfig,
};

fn find_singbox() -> Option<std::path::PathBuf> {
    let local = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../bin/sing-box.exe");
    if local.exists() {
        return Some(local);
    }
    None
}

fn find_xray() -> Option<std::path::PathBuf> {
    let local = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../bin/xray.exe");
    if local.exists() {
        return Some(local);
    }
    None
}

fn sample_vless_reality() -> NodeConfig {
    NodeConfig {
        server: "reality.example.com".into(),
        server_port: 443,
        protocol: ProtocolConfig::Vless {
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            flow: Some("xtls-rprx-vision".into()),
            encryption: Some("none".into()),
            packet_encoding: Some("xudp".into()),
        },
        transport: TransportConfig::Tcp,
        tls: TlsConfig::Reality {
            server_name: "www.microsoft.com".into(),
            fingerprint: Some("chrome".into()),
            public_key: "rO7F3b0Q4J-1111111111111111111111111111111A".into(),
            short_id: Some("abcd".into()),
            spider_x: Some("/".into()),
        },
    }
}

fn sample_hy2() -> NodeConfig {
    NodeConfig {
        server: "hy2.example.com".into(),
        server_port: 443,
        protocol: ProtocolConfig::Hysteria2 {
            password: "strong-password".into(),
            obfs: Some("salamander".into()),
            obfs_password: Some("obfs-pw".into()),
            up_mbps: Some(50),
            down_mbps: Some(200),
            ports: None,
        },
        transport: TransportConfig::Tcp,
        tls: TlsConfig::Tls {
            server_name: Some("hy2.example.com".into()),
            alpn: vec![],
            fingerprint: None,
            insecure: false,
        },
    }
}

fn sample_xray_xhttp() -> NodeConfig {
    NodeConfig {
        server: "xhttp.example.com".into(),
        server_port: 443,
        protocol: ProtocolConfig::Vless {
            uuid: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".into(),
            flow: None,
            encryption: Some("none".into()),
            packet_encoding: None,
        },
        transport: TransportConfig::Xhttp {
            path: "/xhttp".into(),
            host: Some("xhttp.example.com".into()),
            mode: Some("auto".into()),
            extra: None,
        },
        tls: TlsConfig::Tls {
            server_name: Some("xhttp.example.com".into()),
            alpn: vec!["h2".into()],
            fingerprint: Some("chrome".into()),
            insecure: false,
        },
    }
}

#[test]
fn generated_configs_pass_real_singbox_and_xray_check_if_installed() {
    let mut state = AppState::default_initialized();
    let sb_group = state.groups[0].id;
    let xr_group = Group::new("Xray-Group", CoreType::Xray);
    let xr_group_id = xr_group.id;
    state.groups.push(xr_group);

    let p_sb = Profile::new_node(sb_group, "SB-Reality", sample_vless_reality());
    let p_hy2 = Profile::new_node(sb_group, "SB-Hy2", sample_hy2());
    let p_xr = Profile::new_node(xr_group_id, "XR-XHTTP", sample_xray_xhttp());
    let p_cross = Profile::new_chain(sb_group, "Cross-Hy2-XHTTP", vec![p_hy2.id, p_xr.id]);

    let sb_id = p_sb.id;
    let xr_id = p_xr.id;
    let cross_id = p_cross.id;
    state.profiles.extend([p_sb, p_hy2, p_xr, p_cross]);

    let tmp_dir = std::env::temp_dir().join("imobox_config_validation");
    let _ = fs::create_dir_all(&tmp_dir);

    let sb_bin = find_singbox();
    let xr_bin = find_xray();

    // Test 1: sing-box single node with TUN
    state.settings.tun_enabled = true;
    let mut port = 35000u16;
    let plan_sb = compile_plan(&state, sb_id, None, None, || {
        port += 1;
        Ok(port)
    })
    .unwrap();

    // Test 2: Xray single node without TUN
    state.settings.tun_enabled = false;
    let plan_xr = compile_plan(&state, xr_id, None, None, || {
        port += 1;
        Ok(port)
    })
    .unwrap();

    // Test 3: Cross-core Hy2 (sing-box) -> XHTTP (Xray) WITH TUN gateway (sing-box)
    state.settings.tun_enabled = true;
    let plan_cross = compile_plan(&state, cross_id, None, None, || {
        port += 1;
        Ok(port)
    })
    .unwrap();

    // Test 4-6: Android plans (single sing-box, single Xray with DoH hijack, cross-core)
    let plan_and_sb = compile_android_plan(&state, sb_id, || {
        port += 1;
        Ok(port)
    })
    .unwrap();
    assert_eq!(plan_and_sb.processes.len(), 1);

    let plan_and_xr = compile_android_plan(&state, xr_id, || {
        port += 1;
        Ok(port)
    })
    .unwrap();
    assert_eq!(plan_and_xr.processes.len(), 1);

    // Verify Xray Android config fixes: routeOnly sniffing, dns-direct rule, Google .cn proxy rule, 0.0.0.0/8 block, KeepAlive
    let xr_cfg = &plan_and_xr.processes[0].config;
    assert_eq!(xr_cfg["inbounds"][0]["sniffing"]["routeOnly"], true);
    assert_eq!(xr_cfg["dns"]["disableFallbackIfMatch"], true);
    assert_eq!(xr_cfg["dns"]["serveStale"], true);
    let xr_rules = xr_cfg["routing"]["rules"].as_array().unwrap();
    assert!(xr_rules.iter().any(|r| {
        r["inboundTag"] == serde_json::json!(["dns-direct"]) && r["outboundTag"] == "direct"
    }));
    assert!(xr_rules.iter().any(|r| {
        r["ip"] == serde_json::json!(["0.0.0.0/8"]) && r["outboundTag"] == "block"
    }));
    // Verify Gemini & Antigravity AI Agent rules are active by default on both Xray & sing-box
    assert!(xr_rules.iter().any(|r| {
        r["domain"]
            .as_array()
            .map(|arr| arr.iter().any(|v| v == "domain:antigravity.google"))
            .unwrap_or(false)
            && r["outboundTag"] == "hop_0"
    }));
    let sb_cfg = &plan_and_sb.processes[0].config;
    let sb_rules = sb_cfg["route"]["rules"].as_array().unwrap();
    assert!(sb_rules.iter().any(|r| {
        r["domain"]
            .as_array()
            .map(|arr| arr.iter().any(|v| v == "cloudcode-pa.googleapis.com"))
            .unwrap_or(false)
            && r["outbound"] == "hop_0"
    }));

    // Test 7-8: Android plans WITH bundled geo assets + domain-based DoH in sing-box
    let android_assets_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../android/app/src/main/assets/rules");
    let assets_opt = android_assets_dir.exists().then_some(android_assets_dir.as_path());

    let mut domain_doh_state = state.clone();
    domain_doh_state.settings.dns_remote = "https://dns.google/dns-query".into();
    domain_doh_state.settings.dns_direct = "https://dns.alidns.com/dns-query".into();
    let plan_and_sb_geo = compile_android_plan_ex(
        &domain_doh_state,
        sb_id,
        assets_opt,
        Some("/data/user/0/com.imobox.android/cache/imobox_runtime/protect.sock"),
        || {
            port += 1;
            Ok(port)
        },
    )
    .unwrap();
    // Verify protect_path & connect_timeout & explicit port 53 hijack on Android sing-box
    let sb_geo_cfg = &plan_and_sb_geo.processes[0].config;
    assert_eq!(
        sb_geo_cfg["outbounds"][0]["protect_path"],
        "/data/user/0/com.imobox.android/cache/imobox_runtime/protect.sock"
    );
    assert_eq!(sb_geo_cfg["outbounds"][0]["connect_timeout"], "15s");
    assert_eq!(sb_geo_cfg["dns"]["strategy"], "prefer_ipv4");
    assert!(sb_geo_cfg["route"]["rules"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["port"] == 53 && r["action"] == "hijack-dns"));
    let plan_and_xr_geo = compile_android_plan_with_assets(&state, xr_id, assets_opt, || {
        port += 1;
        Ok(port)
    })
    .unwrap();

    let plan_and_cross = compile_android_plan(&state, cross_id, || {
        port += 1;
        Ok(port)
    })
    .unwrap();
    assert_eq!(plan_and_cross.processes.len(), 2);

    for (plan_name, plan) in [
        ("sb_tun", plan_sb),
        ("xr_plain", plan_xr),
        ("cross_tun", plan_cross),
        ("android_sb", plan_and_sb),
        ("android_xr", plan_and_xr),
        ("android_sb_geo", plan_and_sb_geo),
        ("android_xr_geo", plan_and_xr_geo),
        ("android_cross", plan_and_cross),
    ] {
        for spec in &plan.processes {
            let file = tmp_dir.join(format!("{plan_name}_{}.json", spec.id));
            fs::write(&file, serde_json::to_string_pretty(&spec.config).unwrap()).unwrap();

            match spec.core {
                CoreType::SingBox => {
                    if let Some(bin) = &sb_bin {
                        let out = Command::new(bin)
                            .args(["check", "-c"])
                            .arg(&file)
                            .output()
                            .expect("failed executing sing-box check");
                        assert!(
                            out.status.success(),
                            "sing-box check failed for {plan_name}/{}: stdout={} stderr={}",
                            spec.id,
                            String::from_utf8_lossy(&out.stdout),
                            String::from_utf8_lossy(&out.stderr)
                        );
                    }
                }
                CoreType::Xray => {
                    if let Some(bin) = &xr_bin {
                        let mut cmd = Command::new(bin);
                        cmd.args(["run", "-test", "-c"]).arg(&file);
                        if let Some(dir) = assets_opt {
                            cmd.env("XRAY_LOCATION_ASSET", dir);
                        }
                        let out = cmd
                            .output()
                            .expect("failed executing xray run -test");
                        assert!(
                            out.status.success(),
                            "xray run -test failed for {plan_name}/{}: stdout={} stderr={}",
                            spec.id,
                            String::from_utf8_lossy(&out.stdout),
                            String::from_utf8_lossy(&out.stderr)
                        );
                    }
                }
            }
        }
    }
}
