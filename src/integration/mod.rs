//! The Laravel Rust integration, behind the `laravel` feature.
//!
//! Everything that touches the framework's API lives in this module so beta changes stay local.
//! The core ([`crate::FcmClient`], [`crate::FcmMessage`]) never depends on it.

mod channel;
mod command;
mod config;
mod provider;

pub use channel::{Fcm, FcmNotificationFailed, FcmTopic};
pub use config::{FcmConfig, ProjectSettings};
pub use provider::FcmServiceProvider;
