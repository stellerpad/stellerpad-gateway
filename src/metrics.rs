use once_cell::sync::Lazy;
use std::time::Instant;
use prometheus::{
    register_gauge, register_gauge_vec, register_histogram_vec, register_int_counter_vec, Gauge,
    GaugeVec, HistogramVec, IntCounterVec,
};

pub static HTTP_REQUESTS_TOTAL: Lazy<IntCounterVec> = Lazy::new(|| {
    register_int_counter_vec!(
        "stellerpad_requests_total",
        "Total number of HTTP requests processed by the gateway",
        &["service", "method", "path", "status"]
    )
    .unwrap()
});

pub static HTTP_REQUEST_DURATION: Lazy<HistogramVec> = Lazy::new(|| {
    register_histogram_vec!(
        "stellerpad_request_duration_seconds",
        "Latency of HTTP requests processed by the gateway",
        &["service"],
        vec![0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]
    )
    .unwrap()
});

pub static UPSTREAM_STATUS: Lazy<GaugeVec> = Lazy::new(|| {
    register_gauge_vec!(
        "stellerpad_upstream_status",
        "Health status of the upstream nodes (1 = healthy, 0 = unhealthy)",
        &["service", "upstream_name"]
    )
    .unwrap()
});

pub static UPSTREAM_LATENCY: Lazy<GaugeVec> = Lazy::new(|| {
    register_gauge_vec!(
        "stellerpad_upstream_latency_seconds",
        "Latency of the upstream nodes health check pings",
        &["service", "upstream_name"]
    )
    .unwrap()
});

pub static UPSTREAM_REQUESTS_TOTAL: Lazy<IntCounterVec> = Lazy::new(|| {
    register_int_counter_vec!(
        "stellerpad_upstream_requests_total",
        "Total requests sent to each upstream node",
        &["service", "upstream_name", "status"]
    )
    .unwrap()
});

pub static UPTIME_SECONDS: Lazy<Gauge> = Lazy::new(|| {
    register_gauge!(
        "stellerpad_uptime_seconds",
        "Number of seconds the gateway has been running"
    )
    .unwrap()
});

static PROCESS_START_TIME: Lazy<Instant> = Lazy::new(Instant::now);

pub fn gather() -> String {
    use prometheus::Encoder;

    // Update the uptime gauge dynamically on gather
    let uptime = PROCESS_START_TIME.elapsed().as_secs_f64();
    UPTIME_SECONDS.set(uptime);

    let encoder = prometheus::TextEncoder::new();
    let metric_families = prometheus::gather();
    let mut buffer = Vec::new();
    encoder.encode(&metric_families, &mut buffer).unwrap();
    String::from_utf8(buffer).unwrap()
}
