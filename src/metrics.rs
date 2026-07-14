use once_cell::sync::Lazy;
use std::time::Instant;
use prometheus::{
    register_gauge, register_gauge_vec, register_histogram_vec, register_int_counter_vec, Gauge,
    GaugeVec, HistogramVec, IntCounterVec,
};

// ---------------------------------------------------------------------------
// Gateway-level request metrics
// ---------------------------------------------------------------------------

/// Total HTTP requests handled by the gateway, labelled by service, method, path, status.
pub static HTTP_REQUESTS_TOTAL: Lazy<IntCounterVec> = Lazy::new(|| {
    register_int_counter_vec!(
        "stellerpad_requests_total",
        "Total number of HTTP requests processed by the gateway",
        &["service", "method", "path", "status"]
    )
    .unwrap()
});

/// End-to-end client-request latency observed at the router layer, per service.
pub static HTTP_REQUEST_DURATION: Lazy<HistogramVec> = Lazy::new(|| {
    register_histogram_vec!(
        "stellerpad_request_duration_seconds",
        "Latency of HTTP requests processed by the gateway",
        &["service"],
        vec![0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]
    )
    .unwrap()
});

// ---------------------------------------------------------------------------
// Per-upstream health / status metrics
// ---------------------------------------------------------------------------

/// 1 = healthy, 0 = unhealthy; updated by the background health-checker.
pub static UPSTREAM_STATUS: Lazy<GaugeVec> = Lazy::new(|| {
    register_gauge_vec!(
        "stellerpad_upstream_status",
        "Health status of the upstream nodes (1 = healthy, 0 = unhealthy)",
        &["service", "upstream_name"]
    )
    .unwrap()
});

/// Round-trip latency of the most recent health-check ping, in seconds.
pub static UPSTREAM_LATENCY: Lazy<GaugeVec> = Lazy::new(|| {
    register_gauge_vec!(
        "stellerpad_upstream_latency_seconds",
        "Latency of the upstream nodes health check pings",
        &["service", "upstream_name"]
    )
    .unwrap()
});

/// Total proxy requests routed to each upstream, labelled by outcome status.
pub static UPSTREAM_REQUESTS_TOTAL: Lazy<IntCounterVec> = Lazy::new(|| {
    register_int_counter_vec!(
        "stellerpad_upstream_requests_total",
        "Total requests sent to each upstream node",
        &["service", "upstream_name", "status"]
    )
    .unwrap()
});

// ---------------------------------------------------------------------------
// Per-upstream proxy latency histogram (measured inside the proxy loop)
// ---------------------------------------------------------------------------

/// Distribution of actual upstream response times, per service + upstream.
/// Buckets are tuned for Stellar node response characteristics.
pub static UPSTREAM_REQUEST_DURATION: Lazy<HistogramVec> = Lazy::new(|| {
    register_histogram_vec!(
        "stellerpad_upstream_request_duration_seconds",
        "Latency of requests forwarded to upstream nodes",
        &["service", "upstream_name"],
        vec![0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]
    )
    .unwrap()
});

// ---------------------------------------------------------------------------
// Error and retry counters
// ---------------------------------------------------------------------------

/// Upstream requests that ended with a network/protocol error (not HTTP error codes).
pub static UPSTREAM_ERRORS_TOTAL: Lazy<IntCounterVec> = Lazy::new(|| {
    register_int_counter_vec!(
        "stellerpad_upstream_errors_total",
        "Total upstream connection/network errors (timeouts, refused, etc.)",
        &["service", "upstream_name", "error_kind"]
    )
    .unwrap()
});

/// Number of times the gateway retried a request on an alternative upstream.
pub static UPSTREAM_RETRIES_TOTAL: Lazy<IntCounterVec> = Lazy::new(|| {
    register_int_counter_vec!(
        "stellarpad_upstream_retries_total",
        "Total number of upstream failover retries",
        &["service", "upstream_name"]
    )
    .unwrap()
});

// ---------------------------------------------------------------------------
// Process-level gauge
// ---------------------------------------------------------------------------

/// Seconds since the gateway process started.
pub static UPTIME_SECONDS: Lazy<Gauge> = Lazy::new(|| {
    register_gauge!(
        "stellerpad_uptime_seconds",
        "Number of seconds the gateway has been running"
    )
    .unwrap()
});

static PROCESS_START_TIME: Lazy<Instant> = Lazy::new(Instant::now);

// ---------------------------------------------------------------------------
// Scrape helpers
// ---------------------------------------------------------------------------

/// Gather all Prometheus metrics and encode them as plain text.
pub fn gather() -> String {
    use prometheus::Encoder;

    // Refresh the uptime gauge on every scrape.
    let uptime = PROCESS_START_TIME.elapsed().as_secs_f64();
    UPTIME_SECONDS.set(uptime);

    let encoder = prometheus::TextEncoder::new();
    let metric_families = prometheus::gather();
    let mut buffer = Vec::new();
    encoder.encode(&metric_families, &mut buffer).unwrap();
    String::from_utf8(buffer).unwrap()
}
