//! Sends a push notification through the `fcm` channel.
//!
//! ```shell
//! FCM_CREDENTIALS=service-account.json DEVICE_TOKEN=... cargo run --example notification
//! ```
//!
//! In a real application the provider is registered in `src/app.rs` and notifications are sent
//! from handlers or jobs; this example boots a minimal application and sends one directly.

use laravel::Application;
use laravel::notification;
use laravel::notification::Receives;
use laravel_fcm::{Fcm, FcmMessage, FcmNotification, FcmServiceProvider};
use serde_json::json;

/// A notifiable. Real applications usually implement `Receives<Fcm>` on their `User` model.
struct User {
    device_tokens: Vec<String>,
}

impl Receives<Fcm> for User {
    fn route(&self) -> Option<Vec<String>> {
        Some(self.device_tokens.clone())
    }
}

struct AccountActivated;

#[notification]
impl AccountActivated {
    #[via(Fcm)]
    fn fcm(&self, _user: &User) -> FcmMessage {
        FcmMessage::create()
            .notification(FcmNotification::create(
                "Account Activated",
                "Your account has been activated.",
            ))
            .data([("screen", "home")])
            .android(json!({ "notification": { "sound": "default" } }))
    }
}

#[tokio::main]
async fn main() -> laravel::Result<()> {
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(FcmServiceProvider);
        })
        .create();

    let user = User {
        device_tokens: vec![std::env::var("DEVICE_TOKEN").unwrap_or_default()],
    };

    app.scope(async || notification::to(&user).send(AccountActivated).await)
        .await?;

    println!("Notification sent.");

    Ok(())
}
