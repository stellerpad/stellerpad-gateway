# StellerPad RPC Roadmap

This roadmap outlines the planned development path for the StellerPad RPC Gateway.

## Phase 1: Core Functionality (Current)
- [x] High-performance reverse proxy for Horizon and Stellar RPC
- [x] Multi-upstream background health checks
- [x] Intelligent load balancing strategies (Round Robin, Lowest Latency, Failover)
- [x] Prometheus metrics & JSON status endpoints
- [x] Server-Sent Events (SSE) streaming support
- [x] Production Docker packaging

## Phase 2: Gateway Security & Optimization (Q3 2026)
- **Rate Limiting**: Built-in token bucket and sliding window rate limiting based on client IP or API key.
- **Authentication**: Bearer token and API key validation for gateway access.
- **Horizon Cache**: Optional caching layer for idempotent REST calls (e.g. account details, ledger info) to reduce upstream load.
- **Request Compression**: Automatic gzip/brotli compression for JSON responses.

## Phase 3: Advanced Node Telemetry (Q4 2026)
- **Ledger Lag Detection**: Actively track `history_latest_ledger` vs `core_latest_ledger` to detect and route away from lagging nodes.
- **Dynamic Weighting**: Automatically scale routing weights based on node performance and error rates.
- **Admin Dashboard**: A secure, visual web interface to monitor active node state, performance, and bandwidth.

## Phase 4: Scaling & High Availability (2027)
- **Distributed State**: Support Redis/Consul integration to share health checks and metrics across multiple gateway instances.
- **Soroban Simulation Optimizations**: Parallel pre-flight transaction simulation with load distribution.
