use std::collections::{BTreeMap, HashMap};

use base64::Engine;
use imobox_core::{
    NodeConfig, Profile, ProtocolConfig, TlsConfig, TransportConfig,
};
use percent_encoding::percent_decode_str;
use serde_json::Value;
use url::Url;
use uuid::Uuid;

pub fn decode_base64_flexible(input: &str) -> Option<Vec<u8>> {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    if cleaned.is_empty() {
        return None;
    }

    let engines = [
        &base64::engine::general_purpose::STANDARD,
        &base64::engine::general_purpose::STANDARD_NO_PAD,
        &base64::engine::general_purpose::URL_SAFE,
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
    ];

    for engine in engines {
        if let Ok(bytes) = engine.decode(&cleaned) {
            return Some(bytes);
        }
    }

    // Try padding manually if length % 4 != 0
    let rem = cleaned.len() % 4;
    if rem != 0 {
        let mut padded = cleaned;
        padded.extend(std::iter::repeat_n('=', 4 - rem));
        for engine in [
            &base64::engine::general_purpose::STANDARD,
            &base64::engine::general_purpose::URL_SAFE,
        ] {
            if let Ok(bytes) = engine.decode(&padded) {
                return Some(bytes);
            }
        }
    }

    None
}

fn percent_decode(s: &str) -> String {
    percent_decode_str(s).decode_utf8_lossy().into_owned()
}

fn query_map(url: &Url) -> HashMap<String, String> {
    url.query_pairs()
        .map(|(k, v)| (k.to_lowercase(), v.into_owned()))
        .collect()
}

fn parse_bool(val: Option<&String>) -> bool {
    matches!(
        val.map(|s| s.to_lowercase()).as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

fn non_empty(val: Option<&String>) -> Option<String> {
    val.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn parse_csv(val: Option<&String>) -> Vec<String> {
    val.map(|s| {
        s.split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect()
    })
    .unwrap_or_default()
}

fn parse_transport_from_query(q: &HashMap<String, String>) -> TransportConfig {
    let net = q
        .get("type")
        .or_else(|| q.get("net"))
        .map(|s| s.to_lowercase())
        .unwrap_or_else(|| "tcp".to_string());

    let path = q
        .get("path")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let host = non_empty(q.get("host"));

    match net.as_str() {
        "ws" | "websocket" => {
            let mut headers = BTreeMap::new();
            if let Some(h) = &host {
                headers.insert("Host".to_string(), h.clone());
            }
            let max_early_data = q.get("ed").and_then(|v| v.parse::<u32>().ok());
            let early_data_header_name = non_empty(q.get("eh")).or_else(|| {
                max_early_data.map(|_| "Sec-WebSocket-Protocol".to_string())
            });
            TransportConfig::Ws {
                path: if path.is_empty() { "/".to_string() } else { path },
                host,
                headers,
                max_early_data,
                early_data_header_name,
            }
        }
        "grpc" => {
            let service_name = non_empty(q.get("servicename"))
                .or_else(|| non_empty(q.get("service_name")))
                .or_else(|| (!path.is_empty()).then_some(path))
                .unwrap_or_default();
            let multi_mode = q
                .get("mode")
                .map(|m| m.eq_ignore_ascii_case("multi"))
                .unwrap_or(false);
            TransportConfig::Grpc {
                service_name,
                multi_mode,
            }
        }
        "httpupgrade" => {
            let mut headers = BTreeMap::new();
            if let Some(h) = &host {
                headers.insert("Host".to_string(), h.clone());
            }
            TransportConfig::HttpUpgrade {
                path: if path.is_empty() { "/".to_string() } else { path },
                host,
                headers,
            }
        }
        "xhttp" | "splithttp" => {
            let mode = non_empty(q.get("mode"));
            let extra = q
                .get("extra")
                .and_then(|s| serde_json::from_str::<Value>(s).ok());
            TransportConfig::Xhttp {
                path: if path.is_empty() { "/".to_string() } else { path },
                host,
                mode,
                extra,
            }
        }
        "h2" | "http" => {
            let hosts = host
                .map(|h| {
                    h.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            TransportConfig::Http {
                host: hosts,
                path: if path.is_empty() { "/".to_string() } else { path },
            }
        }
        _ => {
            // Check TCP HTTP header camouflage
            if q.get("headertype")
                .map(|s| s.eq_ignore_ascii_case("http"))
                .unwrap_or(false)
            {
                let hosts = host
                    .map(|h| {
                        h.split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                TransportConfig::Http {
                    host: hosts,
                    path: if path.is_empty() { "/".to_string() } else { path },
                }
            } else {
                TransportConfig::Tcp
            }
        }
    }
}

fn parse_tls_from_query(
    q: &HashMap<String, String>,
    default_tls: bool,
    fallback_sni: &str,
) -> TlsConfig {
    let security = q
        .get("security")
        .map(|s| s.to_lowercase())
        .unwrap_or_else(|| {
            if default_tls {
                "tls".to_string()
            } else {
                "none".to_string()
            }
        });

    let sni = non_empty(q.get("sni"))
        .or_else(|| non_empty(q.get("peer")))
        .or_else(|| non_empty(q.get("servername")));
    let fp = non_empty(q.get("fp")).or_else(|| non_empty(q.get("fingerprint")));
    let alpn = parse_csv(q.get("alpn"));
    let insecure = parse_bool(
        q.get("allowinsecure")
            .or_else(|| q.get("allow_insecure"))
            .or_else(|| q.get("insecure")),
    );

    match security.as_str() {
        "reality" => TlsConfig::Reality {
            server_name: sni.unwrap_or_else(|| fallback_sni.to_string()),
            fingerprint: fp.or_else(|| Some("chrome".to_string())),
            public_key: q
                .get("pbk")
                .or_else(|| q.get("publickey"))
                .cloned()
                .unwrap_or_default(),
            short_id: non_empty(q.get("sid")).or_else(|| non_empty(q.get("shortid"))),
            spider_x: non_empty(q.get("spx")).or_else(|| non_empty(q.get("spiderx"))),
        },
        "tls" | "xtls" => TlsConfig::Tls {
            server_name: sni.or_else(|| Some(fallback_sni.to_string())),
            alpn,
            fingerprint: fp,
            insecure,
        },
        _ => TlsConfig::None,
    }
}

pub fn parse_uri_line(group_id: Uuid, line: &str) -> Result<Profile, String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Err("empty line".to_string());
    }

    let lower = trimmed.to_lowercase();
    let mut profile = if lower.starts_with("vless://") {
        parse_vless(group_id, trimmed)?
    } else if lower.starts_with("vmess://") {
        parse_vmess(group_id, trimmed)?
    } else if lower.starts_with("trojan://") {
        parse_trojan(group_id, trimmed)?
    } else if lower.starts_with("ss://") {
        parse_ss(group_id, trimmed)?
    } else if lower.starts_with("hysteria2://") || lower.starts_with("hy2://") {
        parse_hysteria2(group_id, trimmed)?
    } else if lower.starts_with("tuic://") {
        parse_tuic(group_id, trimmed)?
    } else if lower.starts_with("socks://") || lower.starts_with("socks5://") {
        parse_socks(group_id, trimmed)?
    } else if lower.starts_with("http://") || lower.starts_with("https://") {
        parse_http_proxy(group_id, trimmed)?
    } else {
        return Err(format!("unsupported URI scheme: {}", &trimmed[..trimmed.len().min(20)]));
    };

    profile.raw_uri = Some(trimmed.to_string());
    Ok(profile)
}

fn extract_host_port(url: &Url, default_port: u16) -> Result<(String, u16), String> {
    let host = url
        .host_str()
        .ok_or_else(|| "missing host".to_string())?
        .trim_matches(|c| c == '[' || c == ']')
        .to_string();
    let port = url.port().unwrap_or(default_port);
    if host.is_empty() || port == 0 {
        return Err("invalid host or port".to_string());
    }
    Ok((host, port))
}

fn remark_or_default(url: &Url, host: &str, port: u16, proto: &str) -> String {
    url.fragment()
        .map(percent_decode)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{proto}-{host}:{port}"))
}

fn parse_vless(group_id: Uuid, uri: &str) -> Result<Profile, String> {
    let url = Url::parse(uri).map_err(|e| format!("invalid vless url: {e}"))?;
    let (server, server_port) = extract_host_port(&url, 443)?;
    let uuid = percent_decode(url.username());
    if uuid.is_empty() {
        return Err("vless missing uuid".to_string());
    }
    let q = query_map(&url);
    let flow = non_empty(q.get("flow"));
    let encryption = non_empty(q.get("encryption"));
    let packet_encoding = non_empty(q.get("packetencoding"));
    let transport = parse_transport_from_query(&q);
    let tls = parse_tls_from_query(&q, false, &server);
    let name = remark_or_default(&url, &server, server_port, "VLESS");

    Ok(Profile::new_node(
        group_id,
        name,
        NodeConfig {
            server,
            server_port,
            protocol: ProtocolConfig::Vless {
                uuid,
                flow,
                encryption,
                packet_encoding,
            },
            transport,
            tls,
        },
    ))
}

fn json_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|val| match val {
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() { None } else { Some(t.to_string()) }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

fn json_u16(v: &Value, key: &str) -> Option<u16> {
    v.get(key).and_then(|val| match val {
        Value::Number(n) => n.as_u64().and_then(|x| u16::try_from(x).ok()),
        Value::String(s) => s.trim().parse::<u16>().ok(),
        _ => None,
    })
}

fn parse_vmess(group_id: Uuid, uri: &str) -> Result<Profile, String> {
    let payload = uri
        .get(8..)
        .ok_or_else(|| "invalid vmess uri".to_string())?
        .trim();

    // Standard v2rayN Base64 JSON format
    let bytes = decode_base64_flexible(payload)
        .ok_or_else(|| "vmess payload is not valid base64".to_string())?;
    let json_text = String::from_utf8(bytes)
        .map_err(|_| "vmess decoded payload is not valid UTF-8".to_string())?;
    let v: Value =
        serde_json::from_str(&json_text).map_err(|e| format!("vmess invalid json: {e}"))?;

    let server = json_str(&v, "add").ok_or_else(|| "vmess missing add".to_string())?;
    let server_port = json_u16(&v, "port").ok_or_else(|| "vmess missing port".to_string())?;
    let uuid = json_str(&v, "id").ok_or_else(|| "vmess missing id".to_string())?;
    let alter_id = json_u16(&v, "aid").unwrap_or(0);
    let security = json_str(&v, "scy").unwrap_or_else(|| "auto".to_string());
    let name = json_str(&v, "ps").unwrap_or_else(|| format!("VMess-{server}:{server_port}"));

    let net = json_str(&v, "net")
        .unwrap_or_else(|| "tcp".to_string())
        .to_lowercase();
    let header_type = json_str(&v, "type").unwrap_or_default().to_lowercase();
    let host = json_str(&v, "host");
    let path = json_str(&v, "path").unwrap_or_default();

    let transport = match net.as_str() {
        "ws" => {
            let mut headers = BTreeMap::new();
            if let Some(h) = &host {
                headers.insert("Host".to_string(), h.clone());
            }
            TransportConfig::Ws {
                path: if path.is_empty() { "/".to_string() } else { path },
                host,
                headers,
                max_early_data: None,
                early_data_header_name: None,
            }
        }
        "grpc" => TransportConfig::Grpc {
            service_name: path,
            multi_mode: header_type == "multi",
        },
        "httpupgrade" => {
            let mut headers = BTreeMap::new();
            if let Some(h) = &host {
                headers.insert("Host".to_string(), h.clone());
            }
            TransportConfig::HttpUpgrade {
                path: if path.is_empty() { "/".to_string() } else { path },
                host,
                headers,
            }
        }
        "h2" | "http" => TransportConfig::Http {
            host: host
                .map(|h| h.split(',').map(|s| s.trim().to_string()).collect())
                .unwrap_or_default(),
            path: if path.is_empty() { "/".to_string() } else { path },
        },
        _ if header_type == "http" => TransportConfig::Http {
            host: host
                .map(|h| h.split(',').map(|s| s.trim().to_string()).collect())
                .unwrap_or_default(),
            path: if path.is_empty() { "/".to_string() } else { path },
        },
        _ => TransportConfig::Tcp,
    };

    let tls_flag = json_str(&v, "tls").unwrap_or_default().to_lowercase();
    let tls = if tls_flag == "tls" {
        let sni = json_str(&v, "sni")
            .or_else(|| json_str(&v, "host"))
            .or_else(|| Some(server.clone()));
        let alpn = json_str(&v, "alpn")
            .map(|s| {
                s.split(',')
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let fingerprint = json_str(&v, "fp");
        let insecure = v
            .get("allowInsecure")
            .or_else(|| v.get("skip-cert-verify"))
            .map(|val| match val {
                Value::Bool(b) => *b,
                Value::Number(n) => n.as_i64() == Some(1),
                Value::String(s) => matches!(s.as_str(), "1" | "true"),
                _ => false,
            })
            .unwrap_or(false);
        TlsConfig::Tls {
            server_name: sni,
            alpn,
            fingerprint,
            insecure,
        }
    } else {
        TlsConfig::None
    };

    Ok(Profile::new_node(
        group_id,
        name,
        NodeConfig {
            server,
            server_port,
            protocol: ProtocolConfig::Vmess {
                uuid,
                alter_id,
                security,
            },
            transport,
            tls,
        },
    ))
}

fn parse_trojan(group_id: Uuid, uri: &str) -> Result<Profile, String> {
    let url = Url::parse(uri).map_err(|e| format!("invalid trojan url: {e}"))?;
    let (server, server_port) = extract_host_port(&url, 443)?;
    let password = percent_decode(url.username());
    if password.is_empty() {
        return Err("trojan missing password".to_string());
    }
    let q = query_map(&url);
    let transport = parse_transport_from_query(&q);
    let tls = parse_tls_from_query(&q, true, &server);
    let name = remark_or_default(&url, &server, server_port, "Trojan");

    Ok(Profile::new_node(
        group_id,
        name,
        NodeConfig {
            server,
            server_port,
            protocol: ProtocolConfig::Trojan { password },
            transport,
            tls,
        },
    ))
}

fn parse_ss(group_id: Uuid, uri: &str) -> Result<Profile, String> {
    let rest = uri.get(5..).ok_or_else(|| "invalid ss uri".to_string())?;
    let (main_part, fragment) = match rest.split_once('#') {
        Some((m, f)) => (m, Some(percent_decode(f))),
        None => (rest, None),
    };

    let (without_query, query_str) = match main_part.split_once('?') {
        Some((a, q)) => (a, Some(q)),
        None => (main_part, None),
    };

    let (method, password, server, server_port) = if let Some((userinfo, hostport)) =
        without_query.rsplit_once('@')
    {
        // SIP002 or plaintext method:pass@host:port
        let decoded_user = if userinfo.contains(':') {
            percent_decode(userinfo)
        } else {
            decode_base64_flexible(&percent_decode(userinfo))
                .and_then(|b| String::from_utf8(b).ok())
                .unwrap_or_else(|| percent_decode(userinfo))
        };
        let (m, p) = decoded_user
            .split_once(':')
            .ok_or_else(|| "ss userinfo missing method:password".to_string())?;
        let (h, port) = split_host_port(hostport)?;
        (m.to_string(), p.to_string(), h, port)
    } else {
        // Legacy full-base64: ss://BASE64(method:password@host:port)
        let decoded = decode_base64_flexible(without_query)
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or_else(|| "ss legacy base64 decode failed".to_string())?;
        let (userinfo, hostport) = decoded
            .rsplit_once('@')
            .ok_or_else(|| "ss legacy missing @".to_string())?;
        let (m, p) = userinfo
            .split_once(':')
            .ok_or_else(|| "ss legacy missing method:password".to_string())?;
        let (h, port) = split_host_port(hostport)?;
        (m.to_string(), p.to_string(), h, port)
    };

    let (plugin, plugin_opts) = if let Some(qs) = query_str {
        let fake_url = Url::parse(&format!("http://dummy/?{qs}")).ok();
        let plugin_raw = fake_url
            .as_ref()
            .and_then(|u| u.query_pairs().find(|(k, _)| k == "plugin").map(|(_, v)| v.into_owned()));
        if let Some(pr) = plugin_raw {
            match pr.split_once(';') {
                Some((pl, opts)) => (Some(pl.to_string()), Some(opts.to_string())),
                None => (Some(pr), None),
            }
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    let name = fragment
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("SS-{server}:{server_port}"));

    Ok(Profile::new_node(
        group_id,
        name,
        NodeConfig {
            server,
            server_port,
            protocol: ProtocolConfig::Shadowsocks {
                method,
                password,
                plugin,
                plugin_opts,
            },
            transport: TransportConfig::Tcp,
            tls: TlsConfig::None,
        },
    ))
}

fn split_host_port(hostport: &str) -> Result<(String, u16), String> {
    let trimmed = hostport.trim().trim_end_matches('/');
    if let Some(stripped) = trimmed.strip_prefix('[') {
        let (host, rest) = stripped
            .split_once(']')
            .ok_or_else(|| "invalid IPv6 host".to_string())?;
        let port_str = rest
            .strip_prefix(':')
            .ok_or_else(|| "missing port after IPv6 host".to_string())?;
        let port = port_str
            .parse::<u16>()
            .map_err(|_| "invalid port number".to_string())?;
        Ok((host.to_string(), port))
    } else {
        let (host, port_str) = trimmed
            .rsplit_once(':')
            .ok_or_else(|| "missing host:port".to_string())?;
        let port = port_str
            .parse::<u16>()
            .map_err(|_| "invalid port number".to_string())?;
        Ok((host.to_string(), port))
    }
}

fn parse_hysteria2(group_id: Uuid, uri: &str) -> Result<Profile, String> {
    let normalized = if uri.to_lowercase().starts_with("hy2://") {
        format!("hysteria2://{}", &uri[6..])
    } else {
        uri.to_string()
    };
    let url = Url::parse(&normalized).map_err(|e| format!("invalid hysteria2 url: {e}"))?;
    let (server, server_port) = extract_host_port(&url, 443)?;

    let password = if let Some(p) = url.password() {
        format!("{}:{}", percent_decode(url.username()), percent_decode(p))
    } else {
        percent_decode(url.username())
    };
    if password.is_empty() {
        return Err("hysteria2 missing password".to_string());
    }

    let q = query_map(&url);
    let obfs = non_empty(q.get("obfs"));
    let obfs_password = non_empty(q.get("obfs-password")).or_else(|| non_empty(q.get("obfspassword")));
    let up_mbps = q.get("upmbps").or_else(|| q.get("up")).and_then(|s| s.parse::<u32>().ok());
    let down_mbps = q.get("downmbps").or_else(|| q.get("down")).and_then(|s| s.parse::<u32>().ok());
    let ports = non_empty(q.get("mport")).or_else(|| non_empty(q.get("ports")));

    let tls = parse_tls_from_query(&q, true, &server);
    let name = remark_or_default(&url, &server, server_port, "Hy2");

    Ok(Profile::new_node(
        group_id,
        name,
        NodeConfig {
            server,
            server_port,
            protocol: ProtocolConfig::Hysteria2 {
                password,
                obfs,
                obfs_password,
                up_mbps,
                down_mbps,
                ports,
            },
            transport: TransportConfig::Tcp,
            tls,
        },
    ))
}

fn parse_tuic(group_id: Uuid, uri: &str) -> Result<Profile, String> {
    let url = Url::parse(uri).map_err(|e| format!("invalid tuic url: {e}"))?;
    let (server, server_port) = extract_host_port(&url, 443)?;
    let uuid = percent_decode(url.username());
    let password = url.password().map(percent_decode).unwrap_or_default();
    if uuid.is_empty() {
        return Err("tuic missing uuid".to_string());
    }
    let q = query_map(&url);
    let congestion_control = non_empty(q.get("congestion_control"))
        .or_else(|| non_empty(q.get("congestion-control")));
    let udp_relay_mode = non_empty(q.get("udp_relay_mode"))
        .or_else(|| non_empty(q.get("udp-relay-mode")));
    let zero_rtt_handshake = parse_bool(q.get("reduce_rtt").or_else(|| q.get("zero_rtt_handshake")));

    let tls = parse_tls_from_query(&q, true, &server);
    let name = remark_or_default(&url, &server, server_port, "TUIC");

    Ok(Profile::new_node(
        group_id,
        name,
        NodeConfig {
            server,
            server_port,
            protocol: ProtocolConfig::Tuic {
                uuid,
                password,
                congestion_control,
                udp_relay_mode,
                zero_rtt_handshake,
            },
            transport: TransportConfig::Tcp,
            tls,
        },
    ))
}

fn parse_socks(group_id: Uuid, uri: &str) -> Result<Profile, String> {
    let normalized = if uri.to_lowercase().starts_with("socks://") {
        format!("socks5://{}", &uri[8..])
    } else {
        uri.to_string()
    };
    let url = Url::parse(&normalized).map_err(|e| format!("invalid socks url: {e}"))?;
    let (server, server_port) = extract_host_port(&url, 1080)?;

    let (username, password) = if !url.username().is_empty() {
        if url.password().is_some() {
            (
                Some(percent_decode(url.username())),
                url.password().map(percent_decode),
            )
        } else if let Some(decoded) = decode_base64_flexible(&percent_decode(url.username()))
            .and_then(|b| String::from_utf8(b).ok())
        {
            if let Some((u, p)) = decoded.split_once(':') {
                (Some(u.to_string()), Some(p.to_string()))
            } else {
                (Some(percent_decode(url.username())), None)
            }
        } else {
            (Some(percent_decode(url.username())), None)
        }
    } else {
        (None, None)
    };

    let name = remark_or_default(&url, &server, server_port, "SOCKS");
    Ok(Profile::new_node(
        group_id,
        name,
        NodeConfig {
            server,
            server_port,
            protocol: ProtocolConfig::Socks {
                username,
                password,
                version: "5".to_string(),
            },
            transport: TransportConfig::Tcp,
            tls: TlsConfig::None,
        },
    ))
}

fn parse_http_proxy(group_id: Uuid, uri: &str) -> Result<Profile, String> {
    let url = Url::parse(uri).map_err(|e| format!("invalid http proxy url: {e}"))?;
    let is_https = url.scheme().eq_ignore_ascii_case("https");
    let (server, server_port) = extract_host_port(&url, if is_https { 443 } else { 8080 })?;

    let username = (!url.username().is_empty()).then(|| percent_decode(url.username()));
    let password = url.password().map(percent_decode);
    let tls = if is_https {
        TlsConfig::Tls {
            server_name: Some(server.clone()),
            alpn: vec![],
            fingerprint: None,
            insecure: false,
        }
    } else {
        TlsConfig::None
    };

    let name = remark_or_default(&url, &server, server_port, "HTTP");
    Ok(Profile::new_node(
        group_id,
        name,
        NodeConfig {
            server,
            server_port,
            protocol: ProtocolConfig::Http { username, password },
            transport: TransportConfig::Tcp,
            tls,
        },
    ))
}
