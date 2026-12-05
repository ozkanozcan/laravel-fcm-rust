//! Typed errors for the FCM HTTP v1 API and the OAuth2 token exchange.

use std::time::Duration;

use serde_json::Value;

/// Result type used across the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong while sending through FCM.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// FCM answered with a non-2xx status.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// Google's OAuth2 token endpoint refused the service account assertion.
    #[error("FCM authentication failed: {0}")]
    Auth(String),
    /// The service account credentials cannot be read or used to sign.
    #[error("Invalid FCM credentials: {0}")]
    Credentials(String),
    /// The message cannot be sent, for example because it has no target.
    #[error("Invalid FCM message: {0}")]
    Message(String),
    /// The request never produced an answer (connection, timeout, TLS, invalid body).
    #[error("FCM request failed: {0}")]
    Http(#[source] reqwest::Error),
    /// The client or a named project is not configured correctly.
    #[error("Invalid FCM configuration: {0}")]
    Config(String),
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::Http(error.without_url())
    }
}

impl Error {
    /// The FCM error code when this is an [`ApiError`].
    #[must_use]
    pub fn error_code(&self) -> Option<&ErrorCode> {
        match self {
            Self::Api(error) => Some(error.code()),
            _ => None,
        }
    }
}

/// The `errorCode` values of the FCM HTTP v1 API (`google.firebase.fcm.v1.ErrorCode`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// `UNSPECIFIED_ERROR`: no more information is available.
    Unspecified,
    /// `INVALID_ARGUMENT` (HTTP 400): the request parameters were invalid.
    InvalidArgument,
    /// `UNREGISTERED` (HTTP 404): the app instance is no longer registered, so the token is dead.
    Unregistered,
    /// `SENDER_ID_MISMATCH` (HTTP 403): the token belongs to another sender.
    SenderIdMismatch,
    /// `QUOTA_EXCEEDED` (HTTP 429): a sending limit was exceeded.
    QuotaExceeded,
    /// `UNAVAILABLE` (HTTP 503): the server is overloaded.
    Unavailable,
    /// `INTERNAL` (HTTP 500): an unknown internal error.
    Internal,
    /// `THIRD_PARTY_AUTH_ERROR` (HTTP 401): the APNs certificate or web push key is invalid.
    ThirdPartyAuthError,
    /// `THIRD_PARTY_PERMISSION_DENIED` (HTTP 403): the push service denied the sender.
    ThirdPartyPermissionDenied,
    /// A code this crate does not know yet.
    Other(String),
}

impl ErrorCode {
    /// Parse the wire name, such as `UNREGISTERED`.
    #[must_use]
    pub fn parse(name: &str) -> Self {
        match name {
            "UNSPECIFIED_ERROR" => Self::Unspecified,
            "INVALID_ARGUMENT" => Self::InvalidArgument,
            "UNREGISTERED" => Self::Unregistered,
            "SENDER_ID_MISMATCH" => Self::SenderIdMismatch,
            "QUOTA_EXCEEDED" => Self::QuotaExceeded,
            "UNAVAILABLE" => Self::Unavailable,
            "INTERNAL" => Self::Internal,
            "THIRD_PARTY_AUTH_ERROR" => Self::ThirdPartyAuthError,
            "THIRD_PARTY_PERMISSION_DENIED" => Self::ThirdPartyPermissionDenied,
            other => Self::Other(other.to_owned()),
        }
    }

    /// The wire name, such as `UNREGISTERED`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Unspecified => "UNSPECIFIED_ERROR",
            Self::InvalidArgument => "INVALID_ARGUMENT",
            Self::Unregistered => "UNREGISTERED",
            Self::SenderIdMismatch => "SENDER_ID_MISMATCH",
            Self::QuotaExceeded => "QUOTA_EXCEEDED",
            Self::Unavailable => "UNAVAILABLE",
            Self::Internal => "INTERNAL",
            Self::ThirdPartyAuthError => "THIRD_PARTY_AUTH_ERROR",
            Self::ThirdPartyPermissionDenied => "THIRD_PARTY_PERMISSION_DENIED",
            Self::Other(name) => name,
        }
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An error answered by the FCM HTTP v1 API.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("FCM API Error [{http_status} {code}]: {message}")]
pub struct ApiError {
    http_status: u16,
    code: ErrorCode,
    message: String,
    status: Option<String>,
    fields: Vec<String>,
    retry_after: Option<Duration>,
}

impl ApiError {
    /// Create an API error from an HTTP status, an FCM code and a message.
    #[must_use]
    pub fn new(http_status: u16, code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            http_status,
            code,
            message: message.into(),
            status: None,
            fields: Vec::new(),
            retry_after: None,
        }
    }

    /// Attach the `Retry-After` delay FCM sent with a 429 or 503.
    #[must_use]
    pub fn with_retry_after(mut self, delay: Duration) -> Self {
        self.retry_after = Some(delay);
        self
    }

    /// Parse the body of a failed response.
    ///
    /// The FCM error code comes from the `google.firebase.fcm.v1.FcmError` detail. Without one it
    /// is derived from the canonical `status`, and falls back to `UNSPECIFIED_ERROR`.
    #[must_use]
    pub fn from_response(http_status: u16, body: &[u8], retry_after: Option<Duration>) -> Self {
        let parsed: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
        let error = &parsed["error"];
        let status = error["status"].as_str().map(str::to_owned);
        let message = error["message"].as_str().map_or_else(
            || {
                let text = String::from_utf8_lossy(body);

                if text.trim().is_empty() {
                    format!("HTTP {http_status}")
                } else {
                    text.chars().take(500).collect()
                }
            },
            str::to_owned,
        );

        let mut code = None;
        let mut fields = Vec::new();

        for detail in error["details"].as_array().into_iter().flatten() {
            let kind = detail["@type"].as_str().unwrap_or_default();

            if kind.ends_with("google.firebase.fcm.v1.FcmError")
                && let Some(name) = detail["errorCode"].as_str()
            {
                code = Some(ErrorCode::parse(name));
            }

            if kind.ends_with("google.rpc.BadRequest") {
                fields.extend(
                    detail["fieldViolations"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|violation| violation["field"].as_str().map(str::to_owned)),
                );
            }
        }

        let code = code.unwrap_or(match status.as_deref() {
            Some("INVALID_ARGUMENT") => ErrorCode::InvalidArgument,
            Some("RESOURCE_EXHAUSTED") => ErrorCode::QuotaExceeded,
            Some("UNAVAILABLE") => ErrorCode::Unavailable,
            Some("INTERNAL") => ErrorCode::Internal,
            _ => ErrorCode::Unspecified,
        });

        Self {
            http_status,
            code,
            message,
            status,
            fields,
            retry_after,
        }
    }

    /// The HTTP status of the response.
    #[must_use]
    pub fn http_status(&self) -> u16 {
        self.http_status
    }

    /// The FCM error code.
    #[must_use]
    pub fn code(&self) -> &ErrorCode {
        &self.code
    }

    /// The human readable message FCM sent.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The canonical Google status, such as `NOT_FOUND`, when FCM sent one.
    #[must_use]
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// The request fields a `google.rpc.BadRequest` detail blamed, such as `message.token`.
    #[must_use]
    pub fn invalid_fields(&self) -> &[String] {
        &self.fields
    }

    /// How long FCM asked us to wait before retrying, when it said so.
    #[must_use]
    pub fn retry_after(&self) -> Option<Duration> {
        self.retry_after
    }

    /// `UNREGISTERED`: the token is no longer valid. Delete it.
    #[must_use]
    pub fn is_unregistered(&self) -> bool {
        self.code == ErrorCode::Unregistered
    }

    /// `INVALID_ARGUMENT`: FCM rejected the request. See [`is_invalid_token`](Self::is_invalid_token).
    #[must_use]
    pub fn is_invalid_argument(&self) -> bool {
        self.code == ErrorCode::InvalidArgument
    }

    /// `QUOTA_EXCEEDED`: a sending limit was hit.
    #[must_use]
    pub fn is_quota_exceeded(&self) -> bool {
        self.code == ErrorCode::QuotaExceeded
    }

    /// The token itself is unusable and safe to delete: it is `UNREGISTERED`, or FCM refused it
    /// as `INVALID_ARGUMENT` and blamed `message.token`.
    #[must_use]
    pub fn is_invalid_token(&self) -> bool {
        self.is_unregistered()
            || (self.is_invalid_argument() && self.fields.iter().any(|field| field == "message.token"))
    }

    /// Sending the same message again later may succeed: `UNAVAILABLE`, `INTERNAL` or
    /// `QUOTA_EXCEEDED`.
    #[must_use]
    pub fn is_retryable(&self) -> bool {
        matches!(
            self.code,
            ErrorCode::Unavailable | ErrorCode::Internal | ErrorCode::QuotaExceeded
        )
    }
}
