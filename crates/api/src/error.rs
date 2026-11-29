//! The error envelope `{ error: { code, message, details } }` and its stable codes.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

/// Every error response body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS, ToSchema)]
pub struct ErrorBody {
    pub error: ApiError,
}

/// What went wrong. `message` is an English sentence for people and agents. `details` is null
/// or the object the code's row in the contract names, such as `{ field }` for
/// `invalid_request`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS, ToSchema)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    #[schema(value_type = Option<Object>)]
    #[ts(type = "Record<string, unknown> | null")]
    pub details: Option<serde_json::Value>,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }
}

/// The stable error codes of the API contract, each with its HTTP status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS, ToSchema)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidRequest,
    InvalidQuery,
    Unauthorized,
    ForbiddenHost,
    NotFound,
    MethodNotAllowed,
    WaitTimeout,
    RelayNotConfigured,
    PayloadTooLarge,
    UnsupportedMediaType,
    ReleaseBlocked,
    Internal,
    RelayFailed,
    IngestBusy,
    InsufficientStorage,
}

impl ErrorCode {
    /// Every code, in the contract's order.
    pub const ALL: [Self; 15] = [
        Self::InvalidRequest,
        Self::InvalidQuery,
        Self::Unauthorized,
        Self::ForbiddenHost,
        Self::NotFound,
        Self::MethodNotAllowed,
        Self::WaitTimeout,
        Self::RelayNotConfigured,
        Self::PayloadTooLarge,
        Self::UnsupportedMediaType,
        Self::ReleaseBlocked,
        Self::Internal,
        Self::RelayFailed,
        Self::IngestBusy,
        Self::InsufficientStorage,
    ];

    /// The HTTP status code this error is sent with.
    pub fn status(self) -> u16 {
        match self {
            Self::InvalidRequest | Self::InvalidQuery => 400,
            Self::Unauthorized => 401,
            Self::ForbiddenHost => 403,
            Self::NotFound => 404,
            Self::MethodNotAllowed => 405,
            Self::WaitTimeout => 408,
            Self::RelayNotConfigured => 409,
            Self::PayloadTooLarge => 413,
            Self::UnsupportedMediaType => 415,
            Self::ReleaseBlocked => 422,
            Self::Internal => 500,
            Self::RelayFailed => 502,
            Self::IngestBusy => 503,
            Self::InsufficientStorage => 507,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn error_body_round_trips() {
        let example = json!({
            "error": {
                "code": "invalid_query",
                "message": "Unknown field \"form\". Did you mean \"from\"?",
                "details": { "position": 0, "length": 4, "expected": "a field name" }
            }
        });
        let body: ErrorBody = serde_json::from_value(example.clone()).unwrap();
        assert_eq!(body.error.code.status(), 400);
        assert_eq!(serde_json::to_value(&body).unwrap(), example);

        let plain =
            json!({ "error": { "code": "not_found", "message": "No route.", "details": null } });
        let body: ErrorBody = serde_json::from_value(plain.clone()).unwrap();
        assert_eq!(body.error.code.status(), 404);
        assert_eq!(serde_json::to_value(&body).unwrap(), plain);
    }

    #[test]
    fn error_codes_use_the_contract_names() {
        let names = [
            (ErrorCode::InvalidRequest, "invalid_request"),
            (ErrorCode::ForbiddenHost, "forbidden_host"),
            (ErrorCode::UnsupportedMediaType, "unsupported_media_type"),
            (ErrorCode::InsufficientStorage, "insufficient_storage"),
        ];
        for (code, name) in names {
            assert_eq!(serde_json::to_value(code).unwrap(), json!(name));
        }
    }
}
