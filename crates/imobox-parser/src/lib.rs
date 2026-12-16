pub mod clash;
pub mod raw_json;
pub mod sub;
pub mod uri;

use imobox_core::Profile;
use uuid::Uuid;

#[cfg(feature = "fetch")]
pub use sub::fetch_subscription;
pub use sub::{parse_subscription_userinfo, SubError, SubscriptionFetchResult};

#[derive(Debug, Clone, Default)]
pub struct ParseOutput {
    pub profiles: Vec<Profile>,
    pub warnings: Vec<String>,
}

/// Auto-detects and parses clipboard text or subscription content:
/// 1. Raw sing-box / Xray outbound JSON
/// 2. Clash / Mihomo YAML (`proxies:` list)
/// 3. Plain multi-line share URIs (`vless://`, `vmess://`, `trojan://`, `ss://`, `hy2://`, `tuic://`, `socks://`, `http://`)
/// 4. Base64-encoded URI subscription list
pub fn parse_import_text(group_id: Uuid, raw: &str) -> ParseOutput {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ParseOutput::default();
    }

    // 1. Raw sing-box or Xray JSON
    if let Some(profiles) = raw_json::try_parse_raw_json(group_id, trimmed) {
        return ParseOutput {
            profiles,
            warnings: Vec::new(),
        };
    }

    // 2. Clash / Mihomo YAML
    if let Some((profiles, warnings)) = clash::try_parse_clash_yaml(group_id, trimmed) {
        if !profiles.is_empty() {
            return ParseOutput { profiles, warnings };
        }
    }

    // 3. Direct multi-line URI list
    let direct = parse_uri_lines(group_id, trimmed);
    if !direct.profiles.is_empty() {
        return direct;
    }

    // 4. Base64-encoded subscription list
    if let Some(bytes) = uri::decode_base64_flexible(trimmed) {
        if let Ok(decoded) = String::from_utf8(bytes) {
            if let Some((profiles, warnings)) = clash::try_parse_clash_yaml(group_id, &decoded) {
                if !profiles.is_empty() {
                    return ParseOutput { profiles, warnings };
                }
            }
            let from_b64 = parse_uri_lines(group_id, &decoded);
            if !from_b64.profiles.is_empty() {
                return from_b64;
            }
        }
    }

    direct
}

fn parse_uri_lines(group_id: Uuid, text: &str) -> ParseOutput {
    let mut profiles = Vec::new();
    let mut warnings = Vec::new();

    for (idx, line) in text.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') || l.starts_with("//") {
            continue;
        }
        match uri::parse_uri_line(group_id, l) {
            Ok(p) => profiles.push(p),
            Err(e) => warnings.push(format!("line {}: {e}", idx + 1)),
        }
    }

    ParseOutput { profiles, warnings }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use imobox_core::{ProtocolConfig, TlsConfig, TransportConfig};

    #[test]
    fn parses_vless_reality_and_xhttp() {
        let g = Uuid::new_v4();
        let text = "\
vless://11111111-2222-3333-4444-555555555555@example.com:443?encryption=none&flow=xtls-rprx-vision&security=reality&sni=www.microsoft.com&fp=chrome&pbk=PUBKEY123&sid=abcd&type=tcp#JP-Reality
vless://aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee@xhttp.example.com:443?security=tls&sni=xhttp.example.com&type=xhttp&path=%2Fx&mode=auto#US-XHTTP";

        let res = parse_import_text(g, text);
        assert_eq!(res.profiles.len(), 2);
        assert_eq!(res.profiles[0].name, "JP-Reality");
        assert_eq!(res.profiles[1].name, "US-XHTTP");

        if let imobox_core::ProfileKind::Node(n) = &res.profiles[0].kind {
            assert!(matches!(n.tls, TlsConfig::Reality { .. }));
        } else {
            panic!("expected node");
        }
        if let imobox_core::ProfileKind::Node(n) = &res.profiles[1].kind {
            assert!(matches!(n.transport, TransportConfig::Xhttp { .. }));
        } else {
            panic!("expected node");
        }
    }

    #[test]
    fn parses_base64_subscription_with_vmess_hy2_ss_trojan() {
        let g = Uuid::new_v4();
        let vmess_json = r#"{"v":"2","ps":"HK-VMess","add":"hk.example.com","port":"443","id":"11111111-1111-1111-1111-111111111111","aid":"0","net":"ws","type":"none","host":"hk.example.com","path":"/ws","tls":"tls"}"#;
        let vmess_uri = format!(
            "vmess://{}",
            base64::engine::general_purpose::STANDARD.encode(vmess_json)
        );
        let ss_user = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode("2022-blake3-aes-128-gcm:my:colon:pass");
        let ss_uri = format!("ss://{ss_user}@ss.example.com:8388#SG-SS2022");
        let hy2_uri = "hy2://pass123@hy2.example.com:443?sni=hy2.example.com&obfs=salamander&obfs-password=obfspw&insecure=1#JP-Hy2";
        let trojan_uri = "trojan://secretpw@tr.example.com:443?sni=tr.example.com&type=grpc&serviceName=mygrpc#TW-Trojan";

        let raw_list = format!("{vmess_uri}\n{ss_uri}\n{hy2_uri}\n{trojan_uri}");
        let encoded_sub = base64::engine::general_purpose::STANDARD.encode(raw_list);

        let res = parse_import_text(g, &encoded_sub);
        assert_eq!(res.profiles.len(), 4);
        assert_eq!(res.profiles[0].name, "HK-VMess");
        assert_eq!(res.profiles[1].name, "SG-SS2022");
        assert_eq!(res.profiles[2].name, "JP-Hy2");
        assert_eq!(res.profiles[3].name, "TW-Trojan");

        if let imobox_core::ProfileKind::Node(n) = &res.profiles[1].kind {
            if let ProtocolConfig::Shadowsocks { method, password, .. } = &n.protocol {
                assert_eq!(method, "2022-blake3-aes-128-gcm");
                assert_eq!(password, "my:colon:pass");
            } else {
                panic!("expected ss");
            }
        }
    }

    #[test]
    fn parses_clash_yaml_proxies() {
        let g = Uuid::new_v4();
        let yaml = r#"
port: 7890
proxies:
  - name: "Clash-Hy2"
    type: hysteria2
    server: hy2.clash.test
    port: 443
    password: secret
    sni: hy2.clash.test
    skip-cert-verify: true
  - name: "Clash-VLESS"
    type: vless
    server: vless.clash.test
    port: 443
    uuid: 11111111-1111-1111-1111-111111111111
    tls: true
    network: ws
    ws-opts:
      path: /vless
      headers:
        Host: vless.clash.test
"#;
        let res = parse_import_text(g, yaml);
        assert_eq!(res.profiles.len(), 2);
        assert_eq!(res.profiles[0].name, "Clash-Hy2");
        assert_eq!(res.profiles[1].name, "Clash-VLESS");
    }

    #[test]
    fn parses_raw_singbox_and_xray_outbounds() {
        let g = Uuid::new_v4();
        let sb = r#"{"type":"vless","tag":"raw-sb","server":"1.2.3.4","server_port":443,"uuid":"abc"}"#;
        let res = parse_import_text(g, sb);
        assert_eq!(res.profiles.len(), 1);
        assert_eq!(res.profiles[0].name, "raw-sb");
    }
}
