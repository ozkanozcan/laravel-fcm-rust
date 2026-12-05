//! Firebase Cloud Messaging (FCM HTTP v1) push notifications for
//! [Laravel Rust](https://laravel.com/rust).
//!
//! The crate has two layers:
//!
//! - The **core** ([`FcmClient`], [`FcmManager`], [`FcmMessage`], [`Error`]) does not depend on
//!   any framework and compiles with `--no-default-features`. It signs a service account JWT
//!   (RS256), exchanges it for an OAuth2 access token, caches the token and calls
//!   `POST /v1/projects/{project}/messages:send`.
//! - The **`laravel` feature** (on by default) adds the integration in [`integration`]: a config
//!   section, the [`FcmServiceProvider`], the [`Fcm`] and [`FcmTopic`] notification channels, the
//!   [`FcmNotificationFailed`] event and the `fcm:test` command.
//!
//! The service account private key is never logged and is redacted from `Debug` output.

mod auth;
mod client;
mod error;
mod manager;
mod message;

#[cfg(feature = "laravel")]
pub mod integration;

pub use auth::{Credentials, DEFAULT_TOKEN_URL, SCOPE, ServiceAccount};
pub use client::{ClientConfig, DEFAULT_API_URL, FcmClient, MulticastReport, SendReport};
pub use error::{ApiError, Error, ErrorCode, Result};
pub use manager::FcmManager;
pub use message::{FcmMessage, FcmNotification, Target};

#[cfg(feature = "laravel")]
pub use integration::{Fcm, FcmConfig, FcmNotificationFailed, FcmServiceProvider, FcmTopic, ProjectSettings};
