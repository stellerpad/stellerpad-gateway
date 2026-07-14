use serde::Deserialize;
use std::path::Path;
use std::fs;

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum RoutingStrategy {
    RoundRobin,
    LowestLatency,
    Failover,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpstreamConfig {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServiceConfig {
    pub upstreams: Vec<UpstreamConfig>,
    pub routing_strategy: RoutingStrategy,
    #[serde(default = "default_health_check_interval")]
    pub health_check_interval_secs: u64,
    #[serde(default = "default_health_check_timeout")]
    pub health_check_timeout_secs: u64,
    #[serde(default = "default_retry_count")]
    pub retry_count: usize,
}

fn default_health_check_interval() -> u64 { 10 }
fn default_health_check_timeout() -> u64 { 5 }
fn default_retry_count() -> usize { 2 }

#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
}

fn default_host() -> String { "0.0.0.0".to_string() }
fn default_port() -> u16 { 8080 }

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub server: ServerConfig,
    pub horizon: ServiceConfig,
    pub rpc: ServiceConfig,
}

impl Config {
    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<Self, Box<dyn std::error::Error>> {
        let content = fs::read_to_string(path)?;
        let config: Config = toml::from_str(&content)?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.horizon.upstreams.is_empty() {
            return Err("At least one Horizon upstream must be configured".to_string());
        }
        if self.rpc.upstreams.is_empty() {
            return Err("At least one RPC upstream must be configured".to_string());
        }
        for (i, upstream) in self.horizon.upstreams.iter().enumerate() {
            if upstream.name.trim().is_empty() {
                return Err(format!("Horizon upstream #{} name cannot be empty", i + 1));
            }
            if reqwest::Url::parse(&upstream.url).is_err() {
                return Err(format!("Horizon upstream #{} has an invalid URL: {}", i + 1, upstream.url));
            }
        }
        for (i, upstream) in self.rpc.upstreams.iter().enumerate() {
            if upstream.name.trim().is_empty() {
                return Err(format!("RPC upstream #{} name cannot be empty", i + 1));
            }
            if reqwest::Url::parse(&upstream.url).is_err() {
                return Err(format!("RPC upstream #{} has an invalid URL: {}", i + 1, upstream.url));
            }
        }
        Ok(())
    }
}
