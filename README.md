# StellerPad RPC

[![CI](https://github.com/StellerPad/stellerpad-rpc/actions/workflows/ci.yml/badge.svg)](https://github.com/StellerPad/stellerpad-rpc/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

**StellerPad RPC** is a high-performance, open-source infrastructure gateway designed for the Stellar blockchain ecosystem. Built entirely in async Rust using Axum and Tokio, it integrates access to both **Stellar RPC** (JSON-RPC) and **Horizon** (REST) through a single endpoint. 

StellerPad RPC balances traffic across multiple nodes, monitors upstream health asynchronously in the background, reactively redirects queries upon failure, and exposes detailed Prometheus performance metrics.

---

## Key Features

- **Dual Protocol Proxy**: Routes both Stellar RPC (Soroban) and Horizon REST requests transparently.
- **Background Health Checking**:
  - Periodically pings Horizon nodes via `GET /health` and validates sync/health status.
  - Periodically queries Stellar RPC nodes via JSON-RPC `getHealth`.
- **Intelligent Load Balancing**:
  - **Round Robin**: Distributes requests sequentially among healthy nodes.
  - **Lowest Latency**: Dynamic selection of the node with the fastest health ping response.
  - **Failover**: Prefers the primary node and falls back sequentially.
- **Failover & Retries**: Automatically retries failed requests on alternative healthy nodes.
- **SSE Streaming Support**: Direct chunk-by-chunk streaming of Server-Sent Events (SSE) from Horizon without buffering.
- **High Performance**: Lock-free state checking for minimum thread synchronization overhead.
- **Prometheus Metrics**: Detailed request counts, latencies, failure rates, and active node status.
- **Self-Hostable**: Simple Docker and Docker Compose integrations.

---

## Project Structure

- `/horizon/*`: Proxies to Stellar Horizon upstreams (removing `/horizon` prefix).
- `/rpc`: Proxies to Stellar RPC upstreams.
- `/health`: Gateway readiness/liveness status.
- `/status`: Full JSON diagnostic report of all upstreams (latency, success/failure counts).
- `/metrics`: Prometheus metrics.

---

## Getting Started

### Prerequisites

- [Rust](https://www.rust-lang.org/) stable (1.75+)
- OR [Docker](https://www.docker.com/) & [Docker Compose](https://docs.docker.com/compose/)

### 1. Configuration

Create or modify `config.toml` in your working directory. Below is a sample configuration:

```toml
[server]
host = "0.0.0.0"
port = 8080

[horizon]
routing_strategy = "lowest-latency" # "round-robin", "lowest-latency", "failover"
health_check_interval_secs = 10
health_check_timeout_secs = 5
retry_count = 2
request_timeout_secs = 30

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
retry_count = 2
request_timeout_secs = 30

[[rpc.upstreams]]
name = "stellar-org-rpc"
url = "https://soroban-testnet.stellar.org"
```

### 2. Run Locally

Compile and run the binary, passing your configuration file:

```bash
cargo run -- config.toml
```

### 3. Run with Docker Compose

Build and spin up the gateway:

```bash
docker-compose up -d --build
```

---

## Verifying the Gateway

Once running, you can test the gateway with standard tools:

### Uptime Health Check
```bash
curl http://localhost:8080/health
```

### Upstreams Status Report
```bash
curl http://localhost:8080/status
```

### Prometheus Metrics
```bash
curl http://localhost:8080/metrics
```

### Stream Horizon Transactions (SSE)
```bash
curl -N http://localhost:8080/horizon/transactions
```

---

## Documentation

- **[Architecture & Design Details](ARCHITECTURE.md)**
- **[Development & Contribution Guide](CONTRIBUTING.md)**
- **[Project Roadmap](ROADMAP.md)**
- **[Code of Conduct](CODE_OF_CONDUCT.md)**

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.
