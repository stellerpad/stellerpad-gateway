#[cfg(test)]
mod integration_tests {
    use axum::{
        body::Body,
        http::{Request, StatusCode},
        routing::{get, post},
        Json, Router,
    };
    use serde_json::Value;
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::net::TcpListener as TokioTcpListener;
    use tower::ServiceExt;

    use crate::config::{Config, ServerConfig, ServiceConfig, UpstreamConfig, RoutingStrategy};
    use crate::gateway::GatewayState;
    use crate::router::create_router;

    #[tokio::test]
    async fn test_gateway_endpoints_and_proxying() {
        // 1. Create mock Horizon server on ephemeral port
        let horizon_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        horizon_listener.set_nonblocking(true).unwrap();
        let horizon_addr = horizon_listener.local_addr().unwrap();
        tokio::spawn(async move {
            let app = Router::new()
                .route(
                    "/health",
                    get(|| async {
                        Json(serde_json::json!({
                            "status": "healthy",
                            "core_synced": true
                        }))
                    }),
                )
                .route(
                    "/accounts/G_TEST",
                    get(|| async {
                        Json(serde_json::json!({
                            "id": "G_TEST",
                            "balance": "100.0"
                        }))
                    }),
                );
            let listener = TokioTcpListener::from_std(horizon_listener).unwrap();
            axum::serve(listener, app).await.unwrap();
        });

        // 2. Create mock RPC server on ephemeral port
        let rpc_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        rpc_listener.set_nonblocking(true).unwrap();
        let rpc_addr = rpc_listener.local_addr().unwrap();
        tokio::spawn(async move {
            let app = Router::new().route(
                "/",
                post(|Json(req): Json<Value>| async move {
                    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
                    if method == "getHealth" {
                        Json(serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": 1,
                            "result": {
                                "status": "healthy"
                            }
                        }))
                    } else {
                        Json(serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": 1,
                            "result": {
                                "hello": "world"
                            }
                        }))
                    }
                }),
            );
            let listener = TokioTcpListener::from_std(rpc_listener).unwrap();
            axum::serve(listener, app).await.unwrap();
        });

        // 3. Configure gateway pointing to mock upstreams
        let config = Config {
            server: ServerConfig {
                host: "127.0.0.1".to_string(),
                port: 8080,
            },
            horizon: ServiceConfig {
                upstreams: vec![UpstreamConfig {
                    name: "mock-horizon".to_string(),
                    url: format!("http://{}", horizon_addr),
                }],
                routing_strategy: RoutingStrategy::Failover,
                health_check_interval_secs: 1,
                health_check_timeout_secs: 1,
                retry_count: 1,
                request_timeout_secs: 30,
            },
            rpc: ServiceConfig {
                upstreams: vec![UpstreamConfig {
                    name: "mock-rpc".to_string(),
                    url: format!("http://{}", rpc_addr),
                }],
                routing_strategy: RoutingStrategy::Failover,
                health_check_interval_secs: 1,
                health_check_timeout_secs: 1,
                retry_count: 1,
                request_timeout_secs: 30,
            },
            observability: Default::default(),
        };

        let state = Arc::new(GatewayState::new(&config));

        // Start background checker and give it a moment to run once
        crate::health::start_health_checker(Arc::clone(&state));
        tokio::time::sleep(Duration::from_millis(500)).await;

        let app = create_router(state.clone());

        // 4. Test Local /health
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        // 5. Test Local /status
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let status_json: Value = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(status_json["status"], "healthy");
        assert_eq!(
            status_json["services"]["horizon"]["upstreams"][0]["name"],
            "mock-horizon"
        );
        assert_eq!(
            status_json["services"]["horizon"]["upstreams"][0]["healthy"],
            true
        );

        // 6. Test Local /metrics
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/metrics")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        // 7. Test Proxy Horizon `/accounts/G_TEST`
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/horizon/accounts/G_TEST")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let res_json: Value = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(res_json["id"], "G_TEST");
        assert_eq!(res_json["balance"], "100.0");

        // 8. Test Proxy RPC `/rpc`
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/rpc")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"jsonrpc":"2.0","method":"getLatestLedger","id":1}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let res_json: Value = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(res_json["result"]["hello"], "world");

        // 9. Test Proxy RPC Gateway Error (exhast all upstreams and check JSON-RPC error mapping)
        state.rpc.upstreams[0].mark_unhealthy();
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/rpc")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"jsonrpc":"2.0","method":"getLatestLedger","id":42}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let res_json: Value = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(res_json["jsonrpc"], "2.0");
        assert_eq!(res_json["id"], 42);
        assert_eq!(res_json["error"]["code"], -32603);
        assert!(res_json["error"]["message"].as_str().unwrap().contains("No healthy upstreams"));
    }
}
