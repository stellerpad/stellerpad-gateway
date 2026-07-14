# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-07-14

### Added
- **Reverse Proxy**: Support for Stellar Horizon (REST) and Stellar RPC (JSON-RPC) protocols with path prefix mapping.
- **Intelligent Routing**: Load balancing strategies including Round Robin, Lowest Latency, and Failover routing.
- **Failover & Retries**: Automatic transient failure retries and client redirection to healthy nodes.
- **Health Checks**: Async background monitoring for Horizon `/health` and Stellar RPC `getHealth`.
- **Metrics**: Integrated Prometheus metrics endpoint `/metrics` for latency, errors, requests, and node state.
- **Status Endpoint**: `/status` JSON response summarizing the health and latency of all upstreams.
- **Streaming support**: Direct Server-Sent Events (SSE) streaming for transaction/ledger streams.
- **Dockerization**: Provided `Dockerfile` and `docker-compose.yml` for self-hosting.
