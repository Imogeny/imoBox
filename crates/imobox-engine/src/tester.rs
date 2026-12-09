use std::sync::Arc;
use std::time::{Duration, Instant};

use imobox_core::AppState;
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::time::timeout;
use uuid::Uuid;

/// Performs concurrent TCPing latency tests against each profile's first reachable endpoint.
/// Returns `(profile_id, latency_ms)` where `-1` indicates timeout or failure.
pub async fn tcping_profiles(
    state: &AppState,
    profile_ids: Vec<Uuid>,
    per_host_timeout: Duration,
    max_concurrency: usize,
) -> Vec<(Uuid, i32)> {
    let mut targets: Vec<(Uuid, Option<(String, u16)>)> = Vec::with_capacity(profile_ids.len());
    for id in profile_ids {
        let ep = state.resolve_hops(id).ok().and_then(|hops| {
            hops.first()
                .filter(|h| !h.node.server.is_empty() && h.node.server_port > 0)
                .map(|h| (h.node.server.clone(), h.node.server_port))
        });
        targets.push((id, ep));
    }

    let sem = Arc::new(Semaphore::new(max_concurrency.max(1)));
    let mut handles = Vec::with_capacity(targets.len());

    for (id, ep) in targets {
        let sem = sem.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await.ok();
            let Some((host, port)) = ep else {
                return (id, -1);
            };
            let rtt = measure_tcp_rtt(&host, port, per_host_timeout).await;
            (id, rtt)
        }));
    }

    let mut results = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(res) = h.await {
            results.push(res);
        }
    }
    results
}

pub async fn measure_tcp_rtt(host: &str, port: u16, limit: Duration) -> i32 {
    let start = Instant::now();
    match timeout(limit, TcpStream::connect((host, port))).await {
        Ok(Ok(_stream)) => {
            let ms = start.elapsed().as_millis();
            i32::try_from(ms).unwrap_or(9999).max(1)
        }
        _ => -1,
    }
}
