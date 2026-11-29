//! The error response and extractors that answer with it instead of axum's plain-text
//! rejections.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Json, extract};
use mailroom_api::{ApiError, ErrorBody, ErrorCode};
use mailroom_store::StoreError;
use serde::de::DeserializeOwned;
use serde_json::json;

/// The JSON request body limit from the API contract.
pub const JSON_LIMIT: usize = 1024 * 1024;

/// Any failed request. Renders as `{ error: { code, message, details } }` with the code's
/// status.
#[derive(Debug)]
pub struct Failure(pub ApiError);

impl Failure {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self(ApiError::new(code, message))
    }

    pub fn invalid_request(message: impl Into<String>, field: Option<&str>) -> Self {
        Self(
            ApiError::new(ErrorCode::InvalidRequest, message)
                .with_details(json!({ "field": field })),
        )
    }

    pub fn not_found(resource: &str, message: impl Into<String>) -> Self {
        Self(
            ApiError::new(ErrorCode::NotFound, message)
                .with_details(json!({ "resource": resource })),
        )
    }

    pub fn unauthorized() -> Self {
        Self::new(
            ErrorCode::Unauthorized,
            "This Mailroom needs its access token: send Authorization: Bearer <token>, or sign in through the UI.",
        )
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let code = self.0.code;
        let status =
            StatusCode::from_u16(code.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut response = (status, Json(ErrorBody { error: self.0 })).into_response();
        let headers = response.headers_mut();
        match code {
            ErrorCode::Unauthorized => {
                headers.insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            }
            ErrorCode::IngestBusy => {
                headers.insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
            }
            _ => {}
        }
        response
    }
}

impl From<StoreError> for Failure {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::InvalidQuery {
                message,
                position,
                length,
                expected,
            } => Self(
                ApiError::new(ErrorCode::InvalidQuery, message).with_details(json!({
                    "position": position,
                    "length": length,
                    "expected": expected,
                })),
            ),
            StoreError::InsufficientStorage => Self::new(
                ErrorCode::InsufficientStorage,
                "Free disk is below the reserve. Free some space or lower --disk-reserve.",
            ),
            StoreError::Busy => Self::new(
                ErrorCode::IngestBusy,
                "The ingest queue is full. Retry in a second.",
            ),
            StoreError::TooManyTags => Self::invalid_request(
                "A message has at most 32 tags. Remove some before adding more.",
                Some("add_tags"),
            ),
            other => {
                tracing::error!("store: {other}");
                Self::new(
                    ErrorCode::Internal,
                    "Storage failed. The server log has the details.",
                )
            }
        }
    }
}

/// `axum::Json` whose rejections are API errors: `payload_too_large` over [`JSON_LIMIT`],
/// `invalid_request` for anything that does not parse.
pub struct JsonBody<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for JsonBody<T> {
    type Rejection = Failure;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(rejection) => Err(json_failure(&rejection)),
        }
    }
}

fn json_failure(rejection: &JsonRejection) -> Failure {
    if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return Failure(
            ApiError::new(
                ErrorCode::PayloadTooLarge,
                "The JSON body is over its limit.",
            )
            .with_details(json!({ "limit": JSON_LIMIT })),
        );
    }
    if let JsonRejection::MissingJsonContentType(_) = rejection {
        return Failure::invalid_request(
            "Send the body as JSON with Content-Type: application/json.",
            None,
        );
    }
    Failure::invalid_request(rejection.body_text(), None)
}

/// `axum::extract::Query` whose rejection is `invalid_request`.
pub struct QueryArgs<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for QueryArgs<T> {
    type Rejection = Failure;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match extract::Query::<T>::from_request_parts(parts, state).await {
            Ok(extract::Query(value)) => Ok(Self(value)),
            Err(rejection) => Err(query_failure(&rejection)),
        }
    }
}

fn query_failure(rejection: &QueryRejection) -> Failure {
    Failure::invalid_request(rejection.body_text(), None)
}
