use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, StatusCode},
    response::Response,
};
use std::time::Instant;
use tracing::{info, instrument, warn};

use crate::errors::GatewayError;
use crate::gateway::ServiceGateway;
use crate::metrics::{
    UPSTREAM_ERRORS_TOTAL, UPSTREAM_REQUEST_DURATION, UPSTREAM_REQUESTS_TOTAL,
    UPSTREAM_RETRIES_TOTAL,
};

const HOP_BY_HOP_HEADERS: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailers",
    "transfer-encoding",
    "upgrade",
];

fn build_target_url(
    upstream_url: &reqwest::Url,
    relative_path: &str,
    query: Option<&str>,
) -> Result<reqwest::Url, GatewayError> {
    let mut url = upstream_url.clone();

    let base_path = url.path().trim_end_matches('/');
    let combined_path = format!("{}/{}", base_path, relative_path.trim_start_matches('/'));
    url.set_path(&combined_path);

    if let Some(q) = query {
        url.set_query(Some(q));
    }

    Ok(url)
}

/// Forward a client request through the gateway's retry/failover loop.
///
/// Emits a tracing span for each attempt with structured fields:
/// `service`, `upstream`, `method`, `path`, `status_code`, `latency_ms`, `attempt`.
#[instrument(
    name = "proxy_request",
    skip(gateway, client, headers, body_bytes),
    fields(
        service = %gateway.service_name,
        http.method = %method,
        http.path = %relative_path,
    )
)]
pub async fn proxy_request(
    gateway: &ServiceGateway,
    client: &reqwest::Client,
    method: Method,
    relative_path: &str,
    query: Option<&str>,
    headers: HeaderMap,
    body_bytes: axum::body::Bytes,
) -> Result<Response, GatewayError> {
    let mut retries_attempted: usize = 0;

    loop {
        // --- 1. Upstream selection -------------------------------------------
        let upstream = match gateway.select_upstream() {
            Ok(u) => u,
            Err(e) => {
                if retries_attempted > 0 {
                    return Err(GatewayError::NoHealthyUpstream(format!(
                        "Failover failed. No healthy upstreams available after {} retries.",
                        retries_attempted
                    )));
                } else {
                    return Err(e);
                }
            }
        };

        // --- 2. Build target URL ---------------------------------------------
        let target_url = build_target_url(&upstream.url, relative_path, query)?;

        info!(
            service = %gateway.service_name,
            upstream = %upstream.name,
            method = %method,
            url = %target_url,
            attempt = retries_attempted + 1,
            "Proxying request"
        );

        // --- 3. Build reqwest request ----------------------------------------
        let timeout = std::time::Duration::from_secs(gateway.request_timeout_secs);
        let mut req_builder = client
            .request(method.clone(), target_url.clone())
            .timeout(timeout);

        // Forward headers, stripping hop-by-hop and rewriting Host.
        for (name, value) in &headers {
            let name_str = name.as_str().to_lowercase();
            if HOP_BY_HOP_HEADERS.contains(&name_str.as_str()) {
                continue;
            }
            if name_str == "host" {
                if let Some(host) = target_url.host_str() {
                    if let Ok(host_val) = HeaderValue::from_str(host) {
                        req_builder = req_builder.header(name.clone(), host_val);
                        continue;
                    }
                }
            }
            req_builder = req_builder.header(name.clone(), value.clone());
        }

        req_builder = req_builder.body(body_bytes.clone());

        let start_time = Instant::now();

        // --- 4. Send request -------------------------------------------------
        match req_builder.send().await {
            Ok(resp) => {
                let status = resp.status();
                let elapsed = start_time.elapsed();
                let elapsed_secs = elapsed.as_secs_f64();
                let elapsed_ms = elapsed.as_millis() as u64;

                // Failover on gateway-error status codes when retries remain.
                if (status == StatusCode::BAD_GATEWAY
                    || status == StatusCode::SERVICE_UNAVAILABLE
                    || status == StatusCode::GATEWAY_TIMEOUT)
                    && retries_attempted < gateway.retry_count
                {
                    warn!(
                        service = %gateway.service_name,
                        upstream = %upstream.name,
                        status = status.as_u16(),
                        attempt = retries_attempted + 1,
                        max_attempts = gateway.retry_count + 1,
                        latency_ms = elapsed_ms,
                        "Upstream returned error status; retrying on next healthy node"
                    );

                    upstream.mark_unhealthy();
                    UPSTREAM_REQUESTS_TOTAL
                        .with_label_values(&[
                            &gateway.service_name,
                            &upstream.name,
                            status.as_str(),
                        ])
                        .inc();
                    UPSTREAM_REQUEST_DURATION
                        .with_label_values(&[&gateway.service_name, &upstream.name])
                        .observe(elapsed_secs);
                    UPSTREAM_RETRIES_TOTAL
                        .with_label_values(&[&gateway.service_name, &upstream.name])
                        .inc();

                    retries_attempted += 1;
                    continue;
                }

                // Success (or terminal non-5xx error) – record and return.
                info!(
                    service = %gateway.service_name,
                    upstream = %upstream.name,
                    status = status.as_u16(),
                    latency_ms = elapsed_ms,
                    "Upstream request completed"
                );

                UPSTREAM_REQUESTS_TOTAL
                    .with_label_values(&[
                        &gateway.service_name,
                        &upstream.name,
                        status.as_str(),
                    ])
                    .inc();
                UPSTREAM_REQUEST_DURATION
                    .with_label_values(&[&gateway.service_name, &upstream.name])
                    .observe(elapsed_secs);

                // Build Axum response from reqwest response.
                let mut response_builder = Response::builder().status(status.as_u16());

                if let Some(headers_mut) = response_builder.headers_mut() {
                    for (name, value) in resp.headers() {
                        let name_str = name.as_str().to_lowercase();
                        if HOP_BY_HOP_HEADERS.contains(&name_str.as_str()) {
                            continue;
                        }
                        headers_mut.insert(name.clone(), value.clone());
                    }
                }

                let body = Body::from_stream(resp.bytes_stream());
                let response = response_builder.body(body).map_err(|e| {
                    GatewayError::Internal(format!("Failed to build response body: {}", e))
                })?;

                return Ok(response);
            }
            Err(e) => {
                let elapsed = start_time.elapsed();
                let elapsed_ms = elapsed.as_millis() as u64;

                let error_kind = if e.is_timeout() { "timeout" } else { "connection" };

                warn!(
                    service = %gateway.service_name,
                    upstream = %upstream.name,
                    error = %e,
                    error_kind,
                    latency_ms = elapsed_ms,
                    attempt = retries_attempted + 1,
                    max_attempts = gateway.retry_count + 1,
                    "Upstream request failed"
                );

                upstream.mark_unhealthy();
                UPSTREAM_REQUESTS_TOTAL
                    .with_label_values(&[&gateway.service_name, &upstream.name, "error"])
                    .inc();
                UPSTREAM_REQUEST_DURATION
                    .with_label_values(&[&gateway.service_name, &upstream.name])
                    .observe(elapsed.as_secs_f64());
                UPSTREAM_ERRORS_TOTAL
                    .with_label_values(&[&gateway.service_name, &upstream.name, error_kind])
                    .inc();

                if retries_attempted < gateway.retry_count {
                    UPSTREAM_RETRIES_TOTAL
                        .with_label_values(&[&gateway.service_name, &upstream.name])
                        .inc();
                    retries_attempted += 1;
                    continue;
                }

                // All retries exhausted.
                if e.is_timeout() {
                    return Err(GatewayError::UpstreamTimeout(format!(
                        "Upstream '{}' timed out: {}",
                        upstream.name, e
                    )));
                } else {
                    return Err(GatewayError::UpstreamConnectionFailed(format!(
                        "Failed to connect to upstream '{}': {}",
                        upstream.name, e
                    )));
                }
            }
        }
    }
}
