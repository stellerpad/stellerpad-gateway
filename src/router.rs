use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, Uri, StatusCode},
    response::{IntoResponse, Response},
    routing::{any, get},
    Json, Router,
};
use serde::Serialize;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use crate::errors::GatewayError;
use crate::gateway::{GatewayState, UpstreamNode};
use crate::metrics::{gather, HTTP_REQUESTS_TOTAL, HTTP_REQUEST_DURATION};
use crate::proxy::proxy_request;

pub fn create_router(state: Arc<GatewayState>) -> Router {
    Router::new()
        // Admin and metrics endpoints
        .route("/health", get(health_handler))
        .route("/status", get(status_handler))
        .route("/metrics", get(metrics_handler))
        .route("/dashboard", get(dashboard_handler))
        // Horizon reverse proxy routes
        .route("/horizon", any(horizon_root_handler))
        .route("/horizon/*path", any(horizon_proxy_handler))
        // Stellar RPC reverse proxy routes
        .route("/rpc", any(rpc_proxy_handler))
        .route("/rpc/*path", any(rpc_proxy_handler))
        .with_state(state)
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    name: &'static str,
    version: &'static str,
}

async fn health_handler() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "healthy",
        name: "stellerpad-rpc",
        version: env!("CARGO_PKG_VERSION"),
    })
}

#[derive(Serialize)]
struct UpstreamStatusDto {
    name: String,
    url: String,
    healthy: bool,
    latency_ms: u64,
    success_count: usize,
    failure_count: usize,
}

#[derive(Serialize)]
struct ServiceStatusDto {
    routing_strategy: String,
    upstreams: Vec<UpstreamStatusDto>,
}

#[derive(Serialize)]
struct ServicesStatusDto {
    horizon: ServiceStatusDto,
    rpc: ServiceStatusDto,
}

#[derive(Serialize)]
struct GatewayStatusResponse {
    status: String,
    services: ServicesStatusDto,
}

async fn status_handler(State(state): State<Arc<GatewayState>>) -> Json<GatewayStatusResponse> {
    let map_nodes = |nodes: &[Arc<UpstreamNode>]| -> Vec<UpstreamStatusDto> {
        nodes
            .iter()
            .map(|n| {
                let latency = n.latency_ms.load(Ordering::Acquire);
                UpstreamStatusDto {
                    name: n.name.clone(),
                    url: n.url.to_string(),
                    healthy: n.is_healthy.load(Ordering::Acquire),
                    latency_ms: if latency == u64::MAX { 0 } else { latency },
                    success_count: n.success_count.load(Ordering::Relaxed),
                    failure_count: n.failure_count.load(Ordering::Relaxed),
                }
            })
            .collect()
    };

    let horizon_upstreams = map_nodes(&state.horizon.upstreams);
    let rpc_upstreams = map_nodes(&state.rpc.upstreams);

    let horizon_healthy = horizon_upstreams.iter().any(|u| u.healthy);
    let rpc_healthy = rpc_upstreams.iter().any(|u| u.healthy);

    let status = match (horizon_healthy, rpc_healthy) {
        (true, true) => "healthy",
        (true, false) | (false, true) => "degraded",
        (false, false) => "unhealthy",
    };

    Json(GatewayStatusResponse {
        status: status.to_string(),
        services: ServicesStatusDto {
            horizon: ServiceStatusDto {
                routing_strategy: format!("{:?}", state.horizon.load_balancer.strategy),
                upstreams: horizon_upstreams,
            },
            rpc: ServiceStatusDto {
                routing_strategy: format!("{:?}", state.rpc.load_balancer.strategy),
                upstreams: rpc_upstreams,
            },
        },
    })
}

async fn metrics_handler() -> Response {
    let body = gather();
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /dashboard – HTML node health dashboard
// ---------------------------------------------------------------------------

async fn dashboard_handler(State(state): State<Arc<GatewayState>>) -> Response {
    let render_service = |label: &str, nodes: &[Arc<UpstreamNode>]| -> String {
        let rows: String = nodes
            .iter()
            .map(|n| {
                let healthy = n.is_healthy.load(Ordering::Acquire);
                let latency_raw = n.latency_ms.load(Ordering::Acquire);
                let latency_str = if latency_raw == u64::MAX {
                    "—".to_string()
                } else {
                    format!("{} ms", latency_raw)
                };
                let success = n.success_count.load(Ordering::Relaxed);
                let failure = n.failure_count.load(Ordering::Relaxed);
                let last_check = n.last_check_unix_secs.load(Ordering::Relaxed);
                let last_check_str = if last_check == 0 {
                    "never".to_string()
                } else {
                    format!("unix:{}", last_check)
                };
                let status_badge = if healthy {
                    r#"<span class="badge healthy">healthy</span>"#
                } else {
                    r#"<span class="badge unhealthy">unhealthy</span>"#
                };
                format!(
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    n.name,
                    n.url,
                    status_badge,
                    latency_str,
                    success,
                    failure,
                    last_check_str,
                )
            })
            .collect();

        format!(
            r#"<h2>{label}</h2>
<table>
  <thead>
    <tr>
      <th>Name</th><th>URL</th><th>Status</th>
      <th>Latency</th><th>Successes</th><th>Failures</th><th>Last Check</th>
    </tr>
  </thead>
  <tbody>{rows}</tbody>
</table>"#
        )
    };

    let horizon_html = render_service("Horizon Upstreams", &state.horizon.upstreams);
    let rpc_html = render_service("RPC Upstreams", &state.rpc.upstreams);
    let version = env!("CARGO_PKG_VERSION");

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>StellerPad RPC – Node Health Dashboard</title>
  <style>
    body  {{ font-family: system-ui, sans-serif; margin: 2rem; background: #0f172a; color: #e2e8f0; }}
    h1   {{ color: #38bdf8; margin-bottom: 0.25rem; }}
    h2   {{ color: #94a3b8; margin-top: 2rem; font-size: 1rem; text-transform: uppercase; letter-spacing: .05em; }}
    table {{ border-collapse: collapse; width: 100%; margin-top: .75rem; }}
    th   {{ background: #1e293b; padding: .5rem .75rem; text-align: left; font-size: .8rem; color: #64748b; text-transform: uppercase; }}
    td   {{ padding: .5rem .75rem; border-bottom: 1px solid #1e293b; font-size: .9rem; }}
    tr:hover td {{ background: #1e293b; }}
    .badge          {{ padding: .2rem .5rem; border-radius: 4px; font-size: .75rem; font-weight: 600; }}
    .badge.healthy   {{ background: #14532d; color: #4ade80; }}
    .badge.unhealthy {{ background: #7f1d1d; color: #f87171; }}
    footer {{ margin-top: 3rem; font-size: .75rem; color: #475569; }}
  </style>
</head>
<body>
  <h1>StellerPad RPC — Node Health Dashboard</h1>
  <p style="color:#64748b">Version {version} · <a href="/status" style="color:#38bdf8">JSON status</a> · <a href="/metrics" style="color:#38bdf8">Prometheus metrics</a></p>
  {horizon_html}
  {rpc_html}
  <footer>Data refreshes on each page load. Latency is from the last background health-check ping.</footer>
</body>
</html>"#
    );

    (
        [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response()
}

async fn horizon_root_handler(
    State(state): State<Arc<GatewayState>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, GatewayError> {
    handle_horizon_request(state, method, uri, headers, body, "/").await
}

async fn horizon_proxy_handler(
    State(state): State<Arc<GatewayState>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, GatewayError> {
    let relative_path = uri.path().strip_prefix("/horizon").unwrap_or(uri.path()).to_string();
    handle_horizon_request(state, method, uri, headers, body, &relative_path).await
}

async fn handle_horizon_request(
    state: Arc<GatewayState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
    relative_path: &str,
) -> Result<Response, GatewayError> {
    let start = Instant::now();
    let path = uri.path().to_string();

    let res = proxy_request(
        &state.horizon,
        &state.http_client,
        method.clone(),
        relative_path,
        uri.query(),
        headers,
        body,
    )
    .await;

    let status_str = match &res {
        Ok(resp) => resp.status().as_str().to_string(),
        Err(_) => "error".to_string(),
    };

    HTTP_REQUESTS_TOTAL
        .with_label_values(&["horizon", method.as_str(), &path, &status_str])
        .inc();
    HTTP_REQUEST_DURATION
        .with_label_values(&["horizon"])
        .observe(start.elapsed().as_secs_f64());

    res
}

async fn rpc_proxy_handler(
    State(state): State<Arc<GatewayState>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let start = Instant::now();
    let path = uri.path().to_string();

    // Map any sub-paths under /rpc (e.g. /rpc/v1) or just /rpc to "/" on RPC upstreams
    let res = proxy_request(
        &state.rpc,
        &state.http_client,
        method.clone(),
        "/",
        uri.query(),
        headers,
        body.clone(),
    )
    .await;

    let status_str = match &res {
        Ok(resp) => resp.status().as_str().to_string(),
        Err(_) => "error".to_string(),
    };

    HTTP_REQUESTS_TOTAL
        .with_label_values(&["rpc", method.as_str(), &path, &status_str])
        .inc();
    HTTP_REQUEST_DURATION
        .with_label_values(&["rpc"])
        .observe(start.elapsed().as_secs_f64());

    match res {
        Ok(response) => response,
        Err(err) => {
            let request_id = serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|val| val.get("id").cloned())
                .unwrap_or(serde_json::Value::Null);

            let rpc_err_body = serde_json::json!({
                "jsonrpc": "2.0",
                "id": request_id,
                "error": {
                    "code": -32603,
                    "message": format!("StellerPad RPC Gateway Error: {}", err)
                }
            });

            (
                StatusCode::OK,
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                Json(rpc_err_body),
            )
                .into_response()
        }
    }
}
