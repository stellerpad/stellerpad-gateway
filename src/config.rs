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
    #[serde(default = "default_request_timeout")]
    pub request_timeout_secs: u64,
}

fn default_health_check_interval() -> u64 { 10 }
fn default_health_check_timeout() -> u64 { 5 }
fn default_retry_count() -> usize { 2 }
fn default_request_timeout() -> u64 { 30 }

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
    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<Self, crate::errors::GatewayError> {
        let content = fs::read_to_string(path)
            .map_err(|e| crate::errors::GatewayError::ConfigError(format!("Failed to read config file: {}", e)))?;
        let mut config: Config = toml::from_str(&content)
            .map_err(|e| crate::errors::GatewayError::ConfigError(format!("Failed to parse config TOML: {}", e)))?;
        config.validate()
            .map_err(|e| crate::errors::GatewayError::ConfigError(e))?;
        Ok(config)
    }

    pub fn validate(&mut self) -> Result<(), String> {
        if self.horizon.upstreams.is_empty() {
            return Err("At least one Horizon upstream must be configured".to_string());
        }
        if self.rpc.upstreams.is_empty() {
            return Err("At least one RPC upstream must be configured".to_string());
        }
        for (i, upstream) in self.horizon.upstreams.iter_mut().enumerate() {
            if upstream.name.trim().is_empty() {
                return Err(format!("Horizon upstream #{} name cannot be empty", i + 1));
            }
            upstream.url = normalize_url(&upstream.url)
                .map_err(|e| format!("Horizon upstream #{} has an invalid URL: {}", i + 1, e))?;
        }
        for (i, upstream) in self.rpc.upstreams.iter_mut().enumerate() {
            if upstream.name.trim().is_empty() {
                return Err(format!("RPC upstream #{} name cannot be empty", i + 1));
            }
            upstream.url = normalize_url(&upstream.url)
                .map_err(|e| format!("RPC upstream #{} has an invalid URL: {}", i + 1, e))?;
        }
        Ok(())
    }
}

fn normalize_url(url_str: &str) -> Result<String, String> {
    let mut url = reqwest::Url::parse(url_str)
        .map_err(|e| format!("Invalid URL '{}': {}", url_str, e))?;
    
    if !url.path().ends_with('/') {
        let new_path = format!("{}/", url.path());
        url.set_path(&new_path);
    }
    
    Ok(url.into())
}
