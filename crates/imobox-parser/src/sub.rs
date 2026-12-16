#[cfg(feature = "fetch")]
use std::time::Duration;

use imobox_core::{Profile, SubscriptionUserInfo};
use thiserror::Error;
#[cfg(feature = "fetch")]
use uuid::Uuid;

#[cfg(feature = "fetch")]
use crate::{parse_import_text, ParseOutput};

#[derive(Debug, Error)]
pub enum SubError {
    #[error("invalid subscription URL: {0}")]
    InvalidUrl(String),

    #[error("network error fetching subscription: {0}")]
    Network(String),

    #[error("subscription returned HTTP {0}")]
    HttpStatus(u16),

    #[error("no valid nodes parsed from subscription")]
    NoNodesFound,
}

#[derive(Debug, Clone)]
pub struct SubscriptionFetchResult {
    pub profiles: Vec<Profile>,
    pub user_info: Option<SubscriptionUserInfo>,
    pub warnings: Vec<String>,
}

/// Fetches a remote subscription URL (optionally through a local proxy like `http://127.0.0.1:20808`)
/// and parses it into unified `Profile` items.
#[cfg(feature = "fetch")]
pub async fn fetch_subscription(
    group_id: Uuid,
    url: &str,
    user_agent: Option<&str>,
    proxy_url: Option<&str>,
) -> Result<SubscriptionFetchResult, SubError> {
    let trimmed_url = url.trim();
    if !(trimmed_url.starts_with("http://") || trimmed_url.starts_with("https://")) {
        return Err(SubError::InvalidUrl(trimmed_url.to_string()));
    }

    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(user_agent.unwrap_or("imoBox/0.1 (v2rayN; sing-box)"));

    if let Some(p) = proxy_url {
        if let Ok(proxy) = reqwest::Proxy::all(p) {
            builder = builder.proxy(proxy);
        }
    }

    let client = builder
        .build()
        .map_err(|e| SubError::Network(e.to_string()))?;

    let resp = client
        .get(trimmed_url)
        .send()
        .await
        .map_err(|e| SubError::Network(e.to_string()))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(SubError::HttpStatus(status.as_u16()));
    }

    let user_info = resp
        .headers()
        .get("subscription-userinfo")
        .and_then(|v| v.to_str().ok())
        .and_then(parse_subscription_userinfo);

    let body = resp
        .text()
        .await
        .map_err(|e| SubError::Network(e.to_string()))?;

    let ParseOutput { profiles, warnings } = parse_import_text(group_id, &body);
    if profiles.is_empty() {
        return Err(SubError::NoNodesFound);
    }

    Ok(SubscriptionFetchResult {
        profiles,
        user_info,
        warnings,
    })
}

pub fn parse_subscription_userinfo(header: &str) -> Option<SubscriptionUserInfo> {
    let mut info = SubscriptionUserInfo::default();
    let mut any = false;
    for part in header.split(';') {
        let Some((k, v)) = part.trim().split_once('=') else {
            continue;
        };
        let key = k.trim().to_lowercase();
        let val = v.trim();
        match key.as_str() {
            "upload" => {
                info.upload = val.parse().ok();
                any |= info.upload.is_some();
            }
            "download" => {
                info.download = val.parse().ok();
                any |= info.download.is_some();
            }
            "total" => {
                info.total = val.parse().ok();
                any |= info.total.is_some();
            }
            "expire" => {
                info.expire = val.parse().ok();
                any |= info.expire.is_some();
            }
            _ => {}
        }
    }
    any.then_some(info)
}
