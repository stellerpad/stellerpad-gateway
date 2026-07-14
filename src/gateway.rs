use crate::config::{Config, ServiceConfig};
use crate::errors::GatewayError;
use crate::load_balancer::LoadBalancer;
use reqwest::Url;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub struct UpstreamNode {
    pub name: String,
    pub url: Url,
    pub is_healthy: AtomicBool,
    pub latency_ms: AtomicU64,
    pub failure_count: AtomicUsize,
    pub success_count: AtomicUsize,
    /// Unix timestamp (seconds) of the most recent health-check result.
    /// 0 means no check has completed yet.
    pub last_check_unix_secs: AtomicU64,
}

impl UpstreamNode {
    pub fn new(name: String, url: Url) -> Self {
        Self {
            name,
            url,
            is_healthy: AtomicBool::new(true), // assume healthy at start
            latency_ms: AtomicU64::new(u64::MAX), // default high latency until pinged
            failure_count: AtomicUsize::new(0),
            success_count: AtomicUsize::new(0),
            last_check_unix_secs: AtomicU64::new(0),
        }
    }

    /// Record a successful health-check result.
    pub fn mark_healthy(&self, latency: u64) {
        self.is_healthy.store(true, Ordering::Release);
        self.latency_ms.store(latency, Ordering::Release);
        self.success_count.fetch_add(1, Ordering::Relaxed);
        self.failure_count.store(0, Ordering::Relaxed);
        self.last_check_unix_secs.store(now_unix_secs(), Ordering::Relaxed);
    }

    /// Record a failed health-check result.
    pub fn mark_unhealthy(&self) {
        self.is_healthy.store(false, Ordering::Release);
        self.latency_ms.store(u64::MAX, Ordering::Release);
        self.failure_count.fetch_add(1, Ordering::Relaxed);
        self.success_count.store(0, Ordering::Relaxed);
        self.last_check_unix_secs.store(now_unix_secs(), Ordering::Relaxed);
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub struct ServiceGateway {
    pub upstreams: Vec<Arc<UpstreamNode>>,
    pub load_balancer: LoadBalancer,
    pub retry_count: usize,
    pub request_timeout_secs: u64,
    pub service_name: String,
}

impl ServiceGateway {
    pub fn new(config: &ServiceConfig, service_name: &str) -> Self {
        let upstreams = config
            .upstreams
            .iter()
            .map(|u| {
                Arc::new(UpstreamNode::new(
                    u.name.clone(),
                    Url::parse(&u.url).expect("Already validated URL"),
                ))
            })
            .collect();

        Self {
            upstreams,
            load_balancer: LoadBalancer::new(config.routing_strategy.clone()),
            retry_count: config.retry_count,
            request_timeout_secs: config.request_timeout_secs,
            service_name: service_name.to_string(),
        }
    }

    pub fn select_upstream(&self) -> Result<Arc<UpstreamNode>, GatewayError> {
        self.load_balancer
            .select(&self.upstreams)
            .cloned()
            .ok_or_else(|| {
                GatewayError::NoHealthyUpstream(format!(
                    "No healthy upstreams available for service: {}",
                    self.service_name
                ))
            })
    }
}

pub struct GatewayState {
    pub horizon: ServiceGateway,
    pub rpc: ServiceGateway,
    pub http_client: reqwest::Client,
    pub config: Config,
}

impl GatewayState {
    pub fn new(config: &Config) -> Self {
        let http_client = reqwest::Client::builder()
            .pool_idle_timeout(std::time::Duration::from_secs(30))
            .pool_max_idle_per_host(32)
            .connect_timeout(std::time::Duration::from_secs(5))
            .build()
            .expect("Failed to build HTTP client");

        Self {
            horizon: ServiceGateway::new(&config.horizon, "horizon"),
            rpc: ServiceGateway::new(&config.rpc, "rpc"),
            http_client,
            config: config.clone(),
        }
    }
}
