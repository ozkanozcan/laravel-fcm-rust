use ::laravel::console::{Console, command};
use ::laravel::container::Inject;

use crate::manager::FcmManager;
use crate::message::{FcmMessage, FcmNotification};

/// Check the FCM credentials, and optionally validate or send a test message.
#[command("fcm:test")]
pub async fn fcm_test(
    /// Named project to use instead of the default one.
    #[arg(long)]
    project: Option<String>,
    /// Device token to send the test message to.
    #[arg(long)]
    token: Option<String>,
    /// Topic to send the test message to.
    #[arg(long)]
    topic: Option<String>,
    /// Deliver the message. Without this flag FCM only validates it (`validate_only`).
    #[arg(long)]
    send: bool,
    console: &mut Console,
    manager: Inject<FcmManager>,
) -> u8 {
    console.info("Testing FCM connection...");

    let client = match manager.client(project.as_deref().filter(|name| !name.is_empty())) {
        Ok(client) => client,
        Err(error) => {
            console.error(format!("Could not configure FCM: {error}"));

            return 1;
        }
    };

    if let Err(error) = client.access_token().await {
        console.error(format!("Could not get an FCM access token: {error}"));

        return 1;
    }

    console.line(format!("Project: {}", client.project_id()));
    console.line("Access token: obtained");

    let message = FcmMessage::create().notification(FcmNotification::create(
        "Laravel FCM",
        "Your FCM notification channel is configured correctly.",
    ));
    let message = match (
        token.filter(|value| !value.is_empty()),
        topic.filter(|value| !value.is_empty()),
    ) {
        (Some(token), _) => message.token(token),
        (None, Some(topic)) => message.topic(topic),
        (None, None) => {
            console.warn("No target provided. Pass --token=... or --topic=... to send a test message.");

            return 0;
        }
    };

    let result = if send {
        client.send(&message).await.map(Some)
    } else {
        client.validate(&message).await.map(|()| None)
    };

    match result {
        Ok(Some(name)) => console.info(format!("Test message sent: {name}")),
        Ok(None) => console.info("Test message validated by FCM; nothing was delivered. Pass --send to deliver it."),
        Err(error) => {
            console.error(format!("Failed to send test message: {error}"));

            return 1;
        }
    }

    0
}
