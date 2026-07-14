use std::env;
use std::net::SocketAddr;
use std::sync::Arc;
use tracing::{error, info};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

mod config;
mod errors;
mod gateway;
mod health;
mod load_balancer;
mod metrics;
mod proxy;
mod router;
mod tests;

use crate::config::Config;
use crate::gateway::GatewayState;
use crate::health::start_health_checker;
use crate::router::create_router;

#[tokio::main]
async fn main() {
    // 1. Initialize logging
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "stellerpad_rpc=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    info!("Starting StellerPad RPC Gateway...");

    // 2. Parse command-line arguments for configuration file path
    let args: Vec<String> = env::args().collect();
    let config_path = if args.len() > 1 {
        &args[1]
    } else {
        "config.toml"
    };

    info!("Loading configuration from: {}", config_path);

    // 3. Load config
    let config = match Config::load_from_file(config_path) {
        Ok(cfg) => cfg,
        Err(e) => {
            error!("Failed to load configuration: {}", e);
            std::process::exit(1);
        }
    };

    // 4. Create gateway state
    let state = Arc::new(GatewayState::new(&config));

    // 5. Start background health checking
    info!(
        "Initializing background health checks: Horizon (every {}s), RPC (every {}s)",
        config.horizon.health_check_interval_secs, config.rpc.health_check_interval_secs
    );
    start_health_checker(Arc::clone(&state));

    // 6. Setup router and middleware
    let app = create_router(state);

    // Add CORS layer allowing DApps/browser clients to query endpoints
    let cors = tower_http::cors::CorsLayer::new()
        .allow_origin(tower_http::cors::Any)
        .allow_methods(tower_http::cors::Any)
        .allow_headers(tower_http::cors::Any);
    let app = app.layer(cors);

    // Add logging and timeout middleware if desired
    let app = app.layer(
        tower_http::trace::TraceLayer::new_for_http()
            .make_span_with(tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO))
            .on_response(tower_http::trace::DefaultOnResponse::new().level(tracing::Level::INFO)),
    );

    // 7. Bind address and run server
    let bind_addr: SocketAddr = format!("{}:{}", config.server.host, config.server.port)
        .parse()
        .unwrap_or_else(|e| {
            error!(
                "Failed to parse bind address {}:{}: {}",
                config.server.host, config.server.port, e
            );
            std::process::exit(1);
        });

    info!("Gateway listening on http://{}", bind_addr);

    let listener = match tokio::net::TcpListener::bind(&bind_addr).await {
        Ok(l) => l,
        Err(e) => {
            error!("Failed to bind to socket address {}: {}", bind_addr, e);
            std::process::exit(1);
        }
    };

    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        error!("Server error: {}", e);
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            info!("Received Ctrl+C. Shutting down gracefully...");
        },
        _ = terminate => {
            info!("Received SIGTERM. Shutting down gracefully...");
        },
    }
}
