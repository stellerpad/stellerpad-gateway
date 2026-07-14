use crate::gateway::GatewayState;
use crate::metrics::{UPSTREAM_LATENCY, UPSTREAM_STATUS};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::time::sleep;
use tracing::{error, warn};

pub fn start_health_checker(state: Arc<GatewayState>) {
    let state_horizon = Arc::clone(&state);
    let horizon_interval = Duration::from_secs(state.config.horizon.health_check_interval_secs);
    tokio::spawn(async move {
        loop {
            check_horizon_upstreams(&state_horizon).await;
            sleep(horizon_interval).await;
        }
    });

    let state_rpc = Arc::clone(&state);
    let rpc_interval = Duration::from_secs(state.config.rpc.health_check_interval_secs);
    tokio::spawn(async move {
        loop {
            check_rpc_upstreams(&state_rpc).await;
            sleep(rpc_interval).await;
        }
    });
}

async fn check_horizon_upstreams(state: &GatewayState) {
    let timeout_duration = Duration::from_secs(state.config.horizon.health_check_timeout_secs);
    for node in &state.horizon.upstreams {
        let node = Arc::clone(node);
        let client = state.http_client.clone();
        tokio::spawn(async move {
            let start = Instant::now();
            let health_url = match node.url.join("health") {
                Ok(url) => url,
                Err(e) => {
                    error!("Failed to append '/health' to upstream URL: {}", e);
                    node.mark_unhealthy();
                    UPSTREAM_STATUS.with_label_values(&["horizon", &node.name]).set(0.0);
                    return;
                }
            };

            match client.get(health_url).timeout(timeout_duration).send().await {
                Ok(resp) => {
                    let status_code = resp.status();
                    if status_code.is_success() {
                        match resp.json::<serde_json::Value>().await {
                            Ok(json) => {
                                let is_healthy = json
                                    .get("status")
                                    .and_then(|v| v.as_str())
                                    .map(|s| s == "healthy")
                                    .unwrap_or(false);

                                if is_healthy {
                                    let latency = start.elapsed().as_millis() as u64;
                                    node.mark_healthy(latency);
                                    UPSTREAM_STATUS.with_label_values(&["horizon", &node.name]).set(1.0);
                                    UPSTREAM_LATENCY
                                        .with_label_values(&["horizon", &node.name])
                                        .set(latency as f64 / 1000.0);
                                    return;
                                } else {
                                    warn!(
                                        "Horizon node {} health check returned unhealthy status: {:?}",
                                        node.name, json.get("status")
                                    );
                                }
                            }
                            Err(e) => {
                                let err = crate::errors::GatewayError::InvalidUpstreamResponse(format!(
                                    "Horizon node {} health check returned invalid JSON: {}",
                                    node.name, e
                                ));
                                warn!("{}", err);
                            }
                        }
                    } else {
                        warn!(
                            "Horizon node {} health check returned status code {}",
                            node.name, status_code
                        );
                    }
                    node.mark_unhealthy();
                    UPSTREAM_STATUS.with_label_values(&["horizon", &node.name]).set(0.0);
                }
                Err(e) => {
                    warn!("Horizon node {} health check failed: {}", node.name, e);
                    node.mark_unhealthy();
                    UPSTREAM_STATUS.with_label_values(&["horizon", &node.name]).set(0.0);
                }
            }
        });
    }
}

async fn check_rpc_upstreams(state: &GatewayState) {
    let timeout_duration = Duration::from_secs(state.config.rpc.health_check_timeout_secs);
    for node in &state.rpc.upstreams {
        let node = Arc::clone(node);
        let client = state.http_client.clone();
        tokio::spawn(async move {
            let start = Instant::now();
            let body = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "getHealth"
            });

            match client.post(node.url.clone()).timeout(timeout_duration).json(&body).send().await {
                Ok(resp) => {
                    let status_code = resp.status();
                    if status_code.is_success() {
                        match resp.json::<serde_json::Value>().await {
                            Ok(json) => {
                                let is_healthy = json
                                    .get("result")
                                    .and_then(|r| r.get("status"))
                                    .and_then(|s| s.as_str())
                                    .map(|s| s == "healthy")
                                    .unwrap_or(false);

                                if is_healthy {
                                    let latency = start.elapsed().as_millis() as u64;
                                    node.mark_healthy(latency);
                                    UPSTREAM_STATUS.with_label_values(&["rpc", &node.name]).set(1.0);
                                    UPSTREAM_LATENCY
                                        .with_label_values(&["rpc", &node.name])
                                        .set(latency as f64 / 1000.0);
                                    return;
                                } else {
                                    warn!(
                                        "RPC node {} health check returned unhealthy status: {:?}",
                                        node.name, json.get("result")
                                    );
                                }
                            }
                            Err(e) => {
                                let err = crate::errors::GatewayError::InvalidUpstreamResponse(format!(
                                    "RPC node {} health check returned invalid JSON: {}",
                                    node.name, e
                                ));
                                warn!("{}", err);
                            }
                        }
                    } else {
                        warn!(
                            "RPC node {} health check returned status code {}",
                            node.name, status_code
                        );
                    }
                    node.mark_unhealthy();
                    UPSTREAM_STATUS.with_label_values(&["rpc", &node.name]).set(0.0);
                }
                Err(e) => {
                    warn!("RPC node {} health check failed: {}", node.name, e);
                    node.mark_unhealthy();
                    UPSTREAM_STATUS.with_label_values(&["rpc", &node.name]).set(0.0);
                }
            }
        });
    }
}
