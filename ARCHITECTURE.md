# StellerPad RPC Architecture

This document describes the high-level design and architectural choices of the **StellerPad RPC Gateway**.

## Design Philosophy

StellerPad RPC is designed to be a lightweight, ultra-high-performance gateway for Stellar services. It focuses on the following pillars:
1. **Low Latency**: Lock-free concurrency on the request path minimizes thread synchronization overhead.
2. **Resilience**: Background health checks and active failover ensure high availability even when upstreams fail.
3. **Transparency**: Clients query standard Stellar Horizon and Stellar RPC endpoints without knowing they are behind a gateway.
4. **Developer Experience**: Extensive metrics and logging out-of-the-box make it simple to monitor node health.

---

## Component Layout

```mermaid
graph TD
    Client[Client Request] --> Listener[axum::Router]
    Listener --> Routing{Path Prefix Router}
    
    Routing -- "/horizon/*" --> HorizonLB[Horizon Load Balancer]
    Routing -- "/rpc" --> RpcLB[RPC Load Balancer]
    Routing -- "/status | /metrics" --> GatewayAdmin[Gateway Admin Router]
    
    HorizonLB --> HorizonNodes[Horizon Upstreams]
    RpcLB --> RpcNodes[Stellar RPC Upstreams]
    
    subgraph Background System
        Checker[Async Health Checker] -.->|Atomic Write| HorizonNodes
        Checker -.->|Atomic Write| RpcNodes
    end
```

---

## Lock-Free State Management

Unlike traditional implementations that guard the list of upstreams behind a heavy `RwLock` or `Mutex` (which causes thread contention on the hot request path), StellerPad RPC uses **lock-free atomic state variables** inside `UpstreamNode`:

- **`is_healthy: AtomicBool`**: Represents whether the node is healthy (using `Ordering::Acquire` / `Ordering::Release`).
- **`latency_ms: AtomicU64`**: Latency in milliseconds of the last successful health ping.
- **`failure_count: AtomicUsize`**: Track sequential failures before recovery.

The **Request Path** reads these variables concurrently. Since there are no locks, proxy threads execute with zero locking overhead.
The **Background Checker** runs on separate Tokio threads and updates these variables via atomic stores.

---

## Reverse Proxy & SSE Streaming

Horizon relies heavily on Server-Sent Events (SSE) for streaming ledgers, transactions, operations, and effects (e.g. `GET /transactions?cursor=now&stream=true`).

StellerPad RPC fully supports streaming:
1. When a client requests a streaming endpoint, the gateway connects to the selected upstream.
2. It strips hop-by-hop headers and updates the `Host` header.
3. It converts the `reqwest` response body into a stream using `.bytes_stream()`.
4. It wraps this stream in Axum's `Body::from_stream` and streams chunks back to the client immediately.
5. No buffering occurs inside the gateway, resulting in near-zero memory allocation during streaming.

---

## Reactive Failover & Retries

If an upstream returns a `502 Bad Gateway`, `503 Service Unavailable`, `504 Gateway Timeout`, or fails to establish a TCP connection:

1. The gateway captures the failure.
2. It reactively marks the offending node as **unhealthy** immediately (without waiting for the next scheduled health check).
3. It selects another healthy node from the load balancer.
4. It retries the request up to the configured `retry_count`.
5. Only if all retries on all nodes fail does the gateway return a client error (e.g. `503 Service Unavailable`).
