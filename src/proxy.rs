use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, StatusCode},
    response::Response,
};
use std::time::Instant;
use tracing::{info, warn};

use crate::errors::GatewayError;
use crate::gateway::ServiceGateway;
use crate::metrics::UPSTREAM_REQUESTS_TOTAL;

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

    // Upstream URL might have a path (like "/"). We combine it with the relative path.
    let base_path = url.path().trim_end_matches('/');
    let combined_path = format!("{}/{}", base_path, relative_path.trim_start_matches('/'));
    url.set_path(&combined_path);

    if let Some(q) = query {
        url.set_query(Some(q));
    }

    Ok(url)
}

pub async fn proxy_request(
    gateway: &ServiceGateway,
    client: &reqwest::Client,
    method: Method,
    relative_path: &str,
    query: Option<&str>,
    headers: HeaderMap,
    body_bytes: axum::body::Bytes,
) -> Result<Response, GatewayError> {
    let mut retries_attempted = 0;

    loop {
        // 1. Select upstream node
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

        // 2. Build target URL
        let target_url = build_target_url(&upstream.url, relative_path, query)?;

        info!(
            "Proxying request to upstream '{}': {} {}",
            upstream.name, method, target_url
        );

        // 3. Build request
        let timeout = std::time::Duration::from_secs(gateway.request_timeout_secs);
        let mut req_builder = client
            .request(method.clone(), target_url.clone())
            .timeout(timeout);

        // Forward headers, stripping hop-by-hop and updating Host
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

        // Set request body
        req_builder = req_builder.body(body_bytes.clone());

        let start_time = Instant::now();

        // 4. Send request
        match req_builder.send().await {
            Ok(resp) => {
                let status = resp.status();

                // If upstream returns server error (502, 503, 504), and we have retries left, failover!
                if (status == StatusCode::BAD_GATEWAY
                    || status == StatusCode::SERVICE_UNAVAILABLE
                    || status == StatusCode::GATEWAY_TIMEOUT)
                    && retries_attempted < gateway.retry_count
                {
                    warn!(
                        "Upstream '{}' returned status {} (attempt {}/{}). Retrying on next healthy node.",
                        upstream.name,
                        status,
                        retries_attempted + 1,
                        gateway.retry_count + 1
                    );

                    // Mark node unhealthy reactively
                    upstream.mark_unhealthy();
                    UPSTREAM_REQUESTS_TOTAL
                        .with_label_values(&[&gateway.service_name, &upstream.name, status.as_str()])
                        .inc();

                    retries_attempted += 1;
                    continue;
                }

                // Success or terminal error status returned. Track metrics
                let elapsed = start_time.elapsed();
                info!("Upstream '{}' request completed in {:?}", upstream.name, elapsed);
                UPSTREAM_REQUESTS_TOTAL
                    .with_label_values(&[&gateway.service_name, &upstream.name, status.as_str()])
                    .inc();

                // Convert reqwest Response to Axum Response
                let mut response_builder = Response::builder().status(status.as_u16());

                // Copy headers, stripping hop-by-hop headers
                if let Some(headers_mut) = response_builder.headers_mut() {
                    for (name, value) in resp.headers() {
                        let name_str = name.as_str().to_lowercase();
                        if HOP_BY_HOP_HEADERS.contains(&name_str.as_str()) {
                            continue;
                        }
                        headers_mut.insert(name.clone(), value.clone());
                    }
                }

                // Stream the response body
                let body = Body::from_stream(resp.bytes_stream());
                let response = response_builder.body(body).map_err(|e| {
                    GatewayError::Internal(format!("Failed to build response body: {}", e))
                })?;

                return Ok(response);
            }
            Err(e) => {
                let elapsed = start_time.elapsed();
                warn!(
                    "Request to upstream '{}' failed after {:?}: {} (attempt {}/{}).",
                    upstream.name,
                    elapsed,
                    e,
                    retries_attempted + 1,
                    gateway.retry_count + 1
                );

                // Mark node unhealthy reactively
                upstream.mark_unhealthy();
                UPSTREAM_REQUESTS_TOTAL
                    .with_label_values(&[&gateway.service_name, &upstream.name, "error"])
                    .inc();

                if retries_attempted < gateway.retry_count {
                    retries_attempted += 1;
                    continue;
                }

                // Retries exhausted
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
