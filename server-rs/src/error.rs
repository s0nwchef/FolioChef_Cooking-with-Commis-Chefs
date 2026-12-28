//! Application wide error type and its HTTP representation.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;

/// Every failure that can surface from an HTTP handler.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// The requested tab (or session) does not exist.
    #[error("not found: {0}")]
    NotFound(String),
    /// The supplied tab id is not a valid UUID (path traversal attempt).
    #[error("invalid tab id: {0}")]
    InvalidTabId(String),
    /// A bearer token is required but missing or wrong.
    #[error("unauthorized")]
    Unauthorized,
    /// Filesystem failure.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// JSON (de)serialization failure.
    #[error("json error: {0}")]
    Serde(#[from] serde_json::Error),
    /// Failure while talking to the pseudo terminal.
    #[error("pty error: {0}")]
    Pty(#[from] anyhow::Error),
    /// Any other unrecoverable condition.
    #[error("{0}")]
    Internal(String),
}

/// JSON body returned for every error response.
#[derive(Debug, Serialize)]
pub struct ErrorBody {
    /// Human readable error message.
    pub error: String,
}

impl AppError {
    /// HTTP status code matching this error.
    pub fn status(&self) -> StatusCode {
        match self {
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::InvalidTabId(_) => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::Io(_) | Self::Serde(_) | Self::Pty(_) | Self::Internal(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status();
        if status.is_server_error() {
            tracing::error!(error = %self, "request failed");
        } else {
            tracing::debug!(error = %self, "request rejected");
        }

        (status, Json(ErrorBody { error: self.to_string() })).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_codes_match_the_contract() {
        assert_eq!(
            AppError::NotFound("tab".into()).status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            AppError::InvalidTabId("../etc".into()).status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(AppError::Unauthorized.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            AppError::Internal("boom".into()).status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }
}
