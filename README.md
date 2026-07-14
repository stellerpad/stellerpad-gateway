# StellerPad RPC

A high-performance, open-source gateway for Stellar RPC and Horizon.

[![Rust](https://img.shields.io/badge/rust-stable-orange.svg)](https://www.rust-lang.org)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![CI Status](https://github.com/StellerPad/stellerpad-rpc/workflows/CI/badge.svg)](https://github.com/StellerPad/stellerpad-rpc/actions)
[![Registry Release](https://img.shields.io/github/v/release/StellerPad/stellerpad-rpc)](https://github.com/StellerPad/stellerpad-rpc/releases)
[![API Documentation](https://img.shields.io/badge/docs-rs-blue.svg)](https://docs.rs/stellerpad-rpc)

---

## Overview

**StellerPad RPC** is a unified, high-performance gateway designed to sit in front of Stellar infrastructure nodes. In the Stellar ecosystem, developers interact with two primary HTTP service types: **Horizon** (the RESTful history and ledger exploration API) and **Stellar RPC** (the JSON-RPC 2.0 endpoint for Soroban smart contracts). 

Managing multiple upstream nodes for load distribution, checking node synchronization status in real-time, handling failovers, and collecting telemetry can rapidly complicate client-side application code.

StellerPad RPC solves this by acting as a high-performance reverse proxy that routes REST and JSON-RPC queries to pools of upstreams. It performs background health monitoring (verifying sync states and pings), implements smart routing policies, automatically retries failed requests on alternative upstreams, and exposes industry-standard Prometheus metrics.

---

## Features

* **Stellar RPC Gateway**: Transparent reverse proxying for JSON-RPC 2.0 contract queries, fully spec-compliant.
* **Horizon Gateway**: Reverse proxying for REST queries, supporting Server-Sent Events (SSE) streaming without buffering.
* **Intelligent Routing**: Strategies including Round-Robin, Least Latency, and static Failover.
* **Health Monitoring**: Scheduled background health probes (`GET /health` for Horizon, `getHealth` JSON-RPC method for Soroban) with strict timeout boundaries.
* **Automatic Failover**: Immediate reactive failover if an upstream returns transport or 5xx server errors, dynamically updating node status.
* **Observability**: Raw telemetry metrics in Prometheus format and instant gateway diagnostic status reports.
* **Security Hardening**: Integrated CORS middleware configurations for browser wallet (like Freighter) and DApp client queries.
* **Lock-Free Concurrency**: Shared upstream state uses atomic variables (`AtomicBool`, `AtomicU64`) to eliminate thread contention on the hot request path.
* **Docker Ready**: Pre-built multi-stage `Dockerfile` and `docker-compose.yml` for self-hosting.

---

## Architecture

```
                                +---------------------------+
                                |      Client Request       |
                                +---------------------------+
                                              |
                                              v
                                +---------------------------+
                                |   Axum HTTP Router & CORS |
                                +---------------------------+
                                              |
                     +------------------------+------------------------+
                     | Path: /horizon/*                                | Path: /rpc
                     v                                                 v
       +----------------------------+                    +----------------------------+
       |   Horizon Load Balancer    |                    |     RPC Load Balancer      |
       +----------------------------+                    +----------------------------+
         |            |            |                       |            |            |
         v            v            v                       v            v            v
    +---------+  +---------+  +---------+             +---------+  +---------+  +---------+
    | Node 1  |  | Node 2  |  | Node N  |             | Node 1  |  | Node 2  |  | Node N  |
    +---------+  +---------+  +---------+             +---------+  +---------+  +---------+
         ^            ^            ^                       ^            ^            ^
         :............:............:                       :............:............:
                                     .-------------------.
                                    ( Health Check Loop   )
                                     '-------------------'
```

### Request Flow
1. **Routing**: The client queries `/horizon/...` or `/rpc` on the gateway port.
2. **Selection**: The gateway resolves the query's service type, uses the configured `RoutingStrategy` to query atomic node statistics, and selects the optimal upstream.
3. **Execution**: The gateway forwards the HTTP headers, method, path, query parameters, and body, bounding the request time with `request_timeout_secs`.
4. **Retry Loop**: If a network failure occurs or a 502/503/504 error is returned, the gateway reactively flags the node unhealthy, increments the retry index, and redirects the query to an alternative upstream.
5. **Streaming (SSE)**: For Horizon event stream endpoints, the gateway forwards response byte chunks dynamically to prevent memory accumulation.

---

## Getting Started

### Requirements
- Rust stable (1.75+)
- (Optional) Docker & Docker Compose

### 1. Running Locally
Clone the repository and build:
```bash
git clone https://github.com/StellerPad/stellerpad-rpc.git
cd stellerpad-rpc
cargo build --release
```

Run the binary, supplying a configuration file:
```bash
./target/release/stellerpad-rpc config.toml
```

### 2. Running with Docker Compose
To compile and run inside a containerized layout:
```bash
docker-compose up -d --build
```
This binds the gateway to `http://localhost:8080`.

---

## Configuration

The gateway loads configurations from a standard TOML file:

```toml
[server]
host = "0.0.0.0"
port = 8080

[horizon]
routing_strategy = "lowest-latency" # "round-robin", "lowest-latency", "failover"
health_check_interval_secs = 10
health_check_timeout_secs = 5
request_timeout_secs = 30
retry_count = 2

[[horizon.upstreams]]
name = "stellar-org-public"
url = "https://horizon.stellar.org"

[[horizon.upstreams]]
name = "stellar-org-testnet"
url = "https://horizon-testnet.stellar.org"

[rpc]
routing_strategy = "round-robin"
health_check_interval_secs = 10
health_check_timeout_secs = 5
request_timeout_secs = 30
retry_count = 2

[[rpc.upstreams]]
name = "stellar-org-rpc"
url = "https://soroban-testnet.stellar.org"
```

---

## API Endpoints

### 1. `GET /health`
Returns gateway readiness/liveness status:
```json
{
  "status": "healthy",
  "name": "stellerpad-rpc",
  "version": "0.1.0"
}
```

### 2. `GET /status`
Provides a detailed JSON status report detailing performance statistics and upstreams' state:
```json
{
  "status": "healthy",
  "services": {
    "horizon": {
      "routing_strategy": "LowestLatency",
      "upstreams": [
        {
          "name": "stellar-org-public",
          "url": "https://horizon.stellar.org/",
          "healthy": true,
          "latency_ms": 115,
          "success_count": 12,
          "failure_count": 0
        }
      ]
    },
    "rpc": {
      "routing_strategy": "RoundRobin",
      "upstreams": [
        {
          "name": "stellar-org-rpc",
          "url": "https://soroban-testnet.stellar.org/",
          "healthy": true,
          "latency_ms": 95,
          "success_count": 24,
          "failure_count": 0
        }
      ]
    }
  }
}
```

### 3. `GET /metrics`
Returns raw telemetry data in Prometheus text format:
```prometheus
# HELP stellerpad_requests_total Total number of HTTP requests processed by the gateway
# TYPE stellerpad_requests_total counter
stellerpad_requests_total{method="POST",path="/rpc",service="rpc",status="200"} 24
# HELP stellerpad_upstream_status Health status of the upstream nodes (1 = healthy, 0 = unhealthy)
# TYPE stellerpad_upstream_status gauge
stellerpad_upstream_status{service="rpc",upstream_name="stellar-org-rpc"} 1
# HELP stellerpad_uptime_seconds Number of seconds the gateway has been running
# TYPE stellerpad_uptime_seconds gauge
stellerpad_uptime_seconds 45.2
```

---

## Project Structure

```
.
├── .github/
│   ├── workflows/
│   │   └── ci.yml             # Github Actions CI configuration
│   └── FUNDING.json           # Sponsorship settings
├── src/
│   ├── config.rs              # TOML Configuration loading & validation
│   ├── errors.rs              # Mappings and serialization for GatewayError
│   ├── gateway.rs             # ServiceGateway & UpstreamNode representations
│   ├── health.rs              # Background async health check tasks
│   ├── load_balancer.rs       # Load balancer strategy implementations
│   ├── main.rs                # Startup bootstrap, middleware, and entrypoint
│   ├── metrics.rs             # Prometheus static registry and helpers
│   ├── proxy.rs               # Reverse proxy engine and retries
│   ├── router.rs              # Endpoint mappings and proxy handlers
│   └── tests.rs               # In-process mock integration tests
├── Cargo.toml                 # Cargo dependencies and binary targets
├── Dockerfile                 # Multi-stage slim Docker runtime build
├── docker-compose.yml         # Container configuration
└── config.toml                # Server configuration reference file
```

---

## Development

### Building
```bash
cargo build
```

### Testing
To execute both the unit test suites and in-process mock integration tests (ephemeral listener tests):
```bash
cargo test
```

### Formatting
Verify standard formatting constraints:
```bash
cargo fmt --check
```

### Linting
Validate codebase syntax and warnings:
```bash
cargo clippy -- -D warnings
```

---

## Roadmap

- **Phase 2: Security Hardening** (Active)
  - [x] CORS middleware implementations.
  - [ ] Built-in rate limiting thresholds based on API tokens.
- **Phase 3: Telemetry Extensions**
  - [ ] Active ledger-lag verification (flagging nodes that fall out of sync with the network tip).
  - [ ] Visual telemetry dashboard for node traffic monitoring.
- **Phase 4: Distributed State**
  - [ ] Shared memory caching layer (Redis) to sync metrics across clusters of gateways.

---

## Contributing

We welcome community contributions. Please review [CONTRIBUTING.md](CONTRIBUTING.md) for details on code style, formatting, and Pull Request submission workflows. All participants are expected to adhere to our [Code of Conduct](CODE_OF_CONDUCT.md).

---

## Security

Please report vulnerabilities directly to the security team at **contact@stellerpad.com**. Do not create public GitHub issues for security matters.

---

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.

---

## Acknowledgements

- Built with inspiration from the Stellar Core and Horizon architectures.
- Special thanks to the builders of Axum, Tokio, and Tower.

---

## Future Vision

Our long-term goal is to establish **StellerPad RPC** as a standard, community-driven gateway for Stellar node operators. By keeping the proxy code lightweight and lock-free, we aim to provide an open-source gateway that matches the performance of proprietary load balancing layers.
