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

use crate::config::{Config, LogFormat};
use crate::gateway::GatewayState;
use crate::health::start_health_checker;
use crate::router::create_router;

#[tokio::main]
async fn main() {
    // 1. Parse CLI args for config file path (must happen before any logging).
    let args: Vec<String> = env::args().collect();
    let config_path = if args.len() > 1 {
        args[1].clone()
    } else {
        "config.toml".to_string()
    };

    // 2. Load config (uses eprintln because tracing is not yet initialised).
    let config = match Config::load_from_file(&config_path) {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("ERROR: Failed to load configuration: {}", e);
            std::process::exit(1);
        }
    };

    // 3. Initialise logging + optional OpenTelemetry tracing pipeline.
    let tracer_provider = init_observability(&config);

    info!("Starting StellerPad RPC Gateway…");
    info!("Loaded configuration from: {}", config_path);

    // 4. Build gateway state.
    let state = Arc::new(GatewayState::new(&config));

    // 5. Start background health checkers.
    info!(
        horizon_interval_secs = config.horizon.health_check_interval_secs,
        rpc_interval_secs    = config.rpc.health_check_interval_secs,
        "Initialising background health checks"
    );
    start_health_checker(Arc::clone(&state));

    // 6. Build router + middleware stack.
    let app = create_router(Arc::clone(&state));

    let cors = tower_http::cors::CorsLayer::new()
        .allow_origin(tower_http::cors::Any)
        .allow_methods(tower_http::cors::Any)
        .allow_headers(tower_http::cors::Any);
    let app = app.layer(cors);

    let app = app.layer(
        tower_http::trace::TraceLayer::new_for_http()
            .make_span_with(
                tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO),
            )
            .on_response(
                tower_http::trace::DefaultOnResponse::new().level(tracing::Level::INFO),
            ),
    );

    // 7. Bind and serve.
    let bind_addr: SocketAddr = format!("{}:{}", config.server.host, config.server.port)
        .parse()
        .unwrap_or_else(|e| {
            error!(
                host = %config.server.host,
                port = config.server.port,
                error = %e,
                "Failed to parse bind address"
            );
            std::process::exit(1);
        });

    info!(address = %bind_addr, "Gateway listening");

    let listener = match tokio::net::TcpListener::bind(&bind_addr).await {
        Ok(l) => l,
        Err(e) => {
            error!(address = %bind_addr, error = %e, "Failed to bind TCP listener");
            std::process::exit(1);
        }
    };

    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        error!(error = %e, "Server error");
    }

    // 8. Flush and shut down the OpenTelemetry pipeline on exit.
    if let Some(provider) = tracer_provider {
        info!("Flushing OpenTelemetry spans…");
        if let Err(e) = provider.shutdown() {
            error!(error = %e, "OpenTelemetry shutdown error");
        }
    }

    info!("Shutdown complete.");
}

// ---------------------------------------------------------------------------
// Observability initialisation
// ---------------------------------------------------------------------------

/// Initialise `tracing-subscriber` with the log format chosen in config, and
/// optionally attach an OpenTelemetry OTLP span exporter.
///
/// Returns `Some(TracerProvider)` when OTLP is configured so the caller
/// can call `shutdown()` on graceful exit.
fn init_observability(
    config: &Config,
) -> Option<opentelemetry_sdk::trace::TracerProvider> {
    use opentelemetry::global;
    use opentelemetry_sdk::propagation::TraceContextPropagator;

    let obs = &config.observability;
    let service_name = obs
        .service_name
        .clone()
        .unwrap_or_else(|| "stellerpad-rpc".to_string());

    // Build the OTLP tracer provider if an endpoint is configured.
    let maybe_provider: Option<opentelemetry_sdk::trace::TracerProvider> =
        if let Some(endpoint) = &obs.otlp_endpoint {
            use opentelemetry::KeyValue;
            use opentelemetry_otlp::{SpanExporter, WithExportConfig};
            use opentelemetry_sdk::{
                resource::Resource,
                trace::TracerProvider,
            };

            let exporter = SpanExporter::builder()
                .with_http()
                .with_endpoint(endpoint)
                .build()
                .expect("Failed to build OTLP span exporter");

            let resource = Resource::new_with_defaults([KeyValue::new(
                opentelemetry_semantic_conventions::resource::SERVICE_NAME,
                service_name.clone(),
            )]);

            let provider = TracerProvider::builder()
                .with_resource(resource)
                .with_batch_exporter(exporter, opentelemetry_sdk::runtime::Tokio)
                .build();

            global::set_text_map_propagator(TraceContextPropagator::new());
            global::set_tracer_provider(provider.clone());

            Some(provider)
        } else {
            None
        };

    // Build the env-filter.
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "stellerpad_rpc=info,tower_http=info".into());

    // Assemble the subscriber depending on log format and whether OTel is active.
    match (&obs.log_format, &maybe_provider) {
        // JSON + OTLP
        (LogFormat::Json, Some(_)) => {
            let otel_layer = tracing_opentelemetry::layer();
            tracing_subscriber::registry()
                .with(filter)
                .with(tracing_subscriber::fmt::layer().json())
                .with(otel_layer)
                .init();
        }
        // JSON only
        (LogFormat::Json, None) => {
            tracing_subscriber::registry()
                .with(filter)
                .with(tracing_subscriber::fmt::layer().json())
                .init();
        }
        // Pretty + OTLP
        (LogFormat::Pretty, Some(_)) => {
            let otel_layer = tracing_opentelemetry::layer();
            tracing_subscriber::registry()
                .with(filter)
                .with(tracing_subscriber::fmt::layer())
                .with(otel_layer)
                .init();
        }
        // Pretty only (default)
        (LogFormat::Pretty, None) => {
            tracing_subscriber::registry()
                .with(filter)
                .with(tracing_subscriber::fmt::layer())
                .init();
        }
    }

    maybe_provider
}

// ---------------------------------------------------------------------------
// Graceful shutdown signal handler
// ---------------------------------------------------------------------------

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            info!("Received Ctrl+C – shutting down gracefully…");
        },
        _ = terminate => {
            info!("Received SIGTERM – shutting down gracefully…");
        },
    }
}
