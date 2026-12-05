use ::laravel::notification;

use crate::client::SendReport;
use crate::error::Error;
use crate::manager::FcmManager;
use crate::message::{FcmMessage, Target};

/// Dispatched once for every target FCM refused, like the PHP package's `NotificationFailed`
/// event with its `report`.
///
/// Listen for it to delete dead device tokens: when
/// [`report.has_invalid_token()`](SendReport::has_invalid_token) is true,
/// `report.target().value()` is the token to remove. The channel still finishes successfully, as
/// the PHP channel does, so one dead token never fails a notification that reached other devices.
#[derive(Debug)]
pub struct FcmNotificationFailed {
    /// The channel that sent the message, `fcm` or `fcm-topic`.
    pub channel: &'static str,
    /// The name of the project the message went through, `None` for the default project.
    pub project: Option<String>,
    /// The failed result for one target.
    pub report: SendReport,
}

/// The `fcm` notification channel: device tokens, one request per token.
///
/// A notification builds an [`FcmMessage`] with `#[via(Fcm)]`, and the notifiable implements
/// `Receives<Fcm>` to return its device tokens (`routeNotificationForFcm`): one token is a vector
/// of one, several tokens are sent as a multicast. Return `None`, or no tokens, to skip FCM for
/// that notifiable. Use [`FcmMessage::using_project`] to send through a named project.
#[derive(Debug, Clone, Copy)]
pub struct Fcm;

#[notification::channel(name = "fcm")]
impl Fcm {
    async fn send(route: Vec<String>, message: FcmMessage) -> ::laravel::Result<()> {
        let tokens: Vec<&String> = route.iter().filter(|token| !token.is_empty()).collect();

        if tokens.is_empty() {
            return Ok(());
        }

        let manager = ::laravel::resolve::<FcmManager>().await?;
        let client = manager.client(message.get_project())?;
        let report = client.send_multicast(&message, &tokens).await?;

        for failed in report.into_failures() {
            dispatch_failed("fcm", &message, failed).await?;
        }

        Ok(())
    }

    fn check(message: &FcmMessage) -> ::laravel::Result<()> {
        check_content(message)
    }
}

/// The `fcm-topic` notification channel: a topic or condition, one request.
///
/// The topic is the notifiable's route from `Receives<FcmTopic>` (the PHP `fcm-topic` route of an
/// on-demand notification), or else the topic or condition set on the message itself. An empty
/// route means "use the message's own topic or condition"; `None` skips the channel.
#[derive(Debug, Clone, Copy)]
pub struct FcmTopic;

impl FcmTopic {
    /// A route that means "use the topic or condition set on the message".
    pub const MESSAGE_ROUTE: &'static str = "";
}

#[notification::channel(name = "fcm-topic")]
impl FcmTopic {
    async fn send(route: String, message: FcmMessage) -> ::laravel::Result<()> {
        let target = if route.is_empty() {
            message
                .get_topic()
                .filter(|topic| !topic.is_empty())
                .map(|topic| Target::Topic(topic.to_owned()))
                .or_else(|| {
                    message
                        .get_condition()
                        .filter(|condition| !condition.is_empty())
                        .map(|condition| Target::Condition(condition.to_owned()))
                })
        } else {
            Some(Target::Topic(route))
        };

        let Some(target) = target else {
            return Ok(());
        };

        let manager = ::laravel::resolve::<FcmManager>().await?;
        let client = manager.client(message.get_project())?;
        let report = client.send_report(&message, &target).await?;

        if report.is_failure() && matches!(report.error(), Some(Error::Api(_) | Error::Http(_))) {
            dispatch_failed("fcm-topic", &message, report).await?;
        } else if let Some(error) = report.into_error() {
            return Err(error.into());
        }

        Ok(())
    }

    fn check(message: &FcmMessage) -> ::laravel::Result<()> {
        check_content(message)
    }
}

fn check_content(message: &FcmMessage) -> ::laravel::Result<()> {
    if message.has_content() {
        Ok(())
    } else {
        Err(::laravel::abort_with(
            500,
            "an FCM message needs a notification, data or custom payload",
        ))
    }
}

async fn dispatch_failed(channel: &'static str, message: &FcmMessage, report: SendReport) -> ::laravel::Result<()> {
    ::laravel::event::dispatch(FcmNotificationFailed {
        channel,
        project: message.get_project().map(str::to_owned),
        report,
    })
    .await
}
