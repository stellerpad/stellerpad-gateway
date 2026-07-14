use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;
// Standard error implementation is done manually below to minimize dependencies
use std::fmt;

#[derive(Debug, Clone)]
pub enum GatewayError {
    NoHealthyUpstream(String),
    UpstreamTimeout(String),
    UpstreamConnectionFailed(String),
    InvalidUpstreamResponse(String),
    ConfigError(String),
    Internal(String),
}

impl std::error::Error for GatewayError {}

impl fmt::Display for GatewayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GatewayError::NoHealthyUpstream(s) => write!(f, "No healthy upstream available: {s}"),
            GatewayError::UpstreamTimeout(s) => write!(f, "Upstream timeout: {s}"),
            GatewayError::UpstreamConnectionFailed(s) => write!(f, "Upstream connection failed: {s}"),
            GatewayError::InvalidUpstreamResponse(s) => write!(f, "Invalid upstream response: {s}"),
            GatewayError::ConfigError(s) => write!(f, "Configuration error: {s}"),
            GatewayError::Internal(s) => write!(f, "Internal server error: {s}"),
        }
    }
}

#[derive(Serialize)]
pub struct ErrorResponse {
    pub error: String,
    pub message: String,
    pub status_code: u16,
}

impl IntoResponse for GatewayError {
    fn into_response(self) -> Response {
        let (status, error_name, message) = match self {
            GatewayError::NoHealthyUpstream(msg) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "NoHealthyUpstream",
                msg,
            ),
            GatewayError::UpstreamTimeout(msg) => (
                StatusCode::GATEWAY_TIMEOUT,
                "UpstreamTimeout",
                msg,
            ),
            GatewayError::UpstreamConnectionFailed(msg) => (
                StatusCode::BAD_GATEWAY,
                "UpstreamConnectionFailed",
                msg,
            ),
            GatewayError::InvalidUpstreamResponse(msg) => (
                StatusCode::BAD_GATEWAY,
                "InvalidUpstreamResponse",
                msg,
            ),
            GatewayError::ConfigError(msg) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "ConfigError",
                msg,
            ),
            GatewayError::Internal(msg) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "InternalError",
                msg,
            ),
        };

        let body = Json(ErrorResponse {
            error: error_name.to_string(),
            message,
            status_code: status.as_u16(),
        });

        (status, body).into_response()
    }
}
