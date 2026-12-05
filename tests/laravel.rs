//! The Laravel Rust integration: provider, config section, container, channels, events and `fcm:test`.
#![cfg(feature = "laravel")]

mod common;

use std::sync::Arc;

use laravel::event;
use laravel::foundation::ApplicationBuilder;
use laravel::notification;
use laravel::notification::Receives;
use laravel::testing::prelude::*;
use laravel_fcm::{
    Fcm, FcmConfig, FcmManager, FcmMessage, FcmNotification, FcmNotificationFailed, FcmServiceProvider, FcmTopic,
    Target,
};
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

struct User {
    tokens: Option<Vec<&'static str>>,
}

impl Receives<Fcm> for User {
    fn route(&self) -> Option<Vec<String>> {
        self.tokens
            .as_ref()
            .map(|tokens| tokens.iter().map(|token| (*token).to_owned()).collect())
    }
}

struct Topic(Option<&'static str>);

impl Receives<FcmTopic> for Topic {
    fn route(&self) -> Option<String> {
        self.0.map(str::to_owned)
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

struct AdminAlert;

#[notification]
impl AdminAlert {
    #[via(Fcm)]
    fn fcm(&self, _user: &User) -> FcmMessage {
        FcmMessage::create()
            .notification(FcmNotification::create("Alert", "Check the dashboard"))
            .using_project("admin")
    }
}

struct Empty;

#[notification]
impl Empty {
    #[via(Fcm)]
    fn fcm(&self, _user: &User) -> FcmMessage {
        FcmMessage::create()
    }
}

struct BlogCreated;

#[notification]
impl BlogCreated {
    #[via(FcmTopic)]
    fn fcm_topic(&self, _topic: &Topic) -> FcmMessage {
        FcmMessage::create()
            .notification(FcmNotification::create("New post", "Read it now"))
            .topic("message-topic")
    }
}

fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(FcmServiceProvider);
        })
        .with_env("FCM_CREDENTIALS_JSON", common::service_account_json())
}

fn mocked(server: &MockServer) -> ApplicationBuilder {
    configure()
        .with_env("FCM_API_URL", server.uri())
        .with_env("FCM_TOKEN_URL", format!("{}/token", server.uri()))
}

fn create() -> Application {
    configure().create()
}

async fn mount_token(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(common::token_response(3600))
        .mount(server)
        .await;
}

async fn bodies(server: &MockServer, request_path: &str) -> Vec<Value> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|request| request.url.path() == request_path)
        .filter_map(|request| serde_json::from_slice(&request.body).ok())
        .collect()
}

#[laravel::test(app = create)]
async fn the_manager_is_resolved_from_the_container_and_is_a_singleton(app: Application) -> laravel::Result<()> {
    let first: Arc<FcmManager> = app.resolve::<FcmManager>().await.into();
    let second: Arc<FcmManager> = app.resolve::<FcmManager>().await.into();

    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(first.client(None)?.project_id(), common::PROJECT);

    Ok(())
}

#[laravel::test]
async fn the_config_section_reads_the_environment_variables() {
    let app = configure()
        .with_envs([
            ("FCM_PROJECT_ID", "override-id"),
            ("FCM_API_URL", "https://mirror.example"),
            ("FCM_TOKEN_URL", "https://auth.example/token"),
            ("FCM_TIMEOUT", "5"),
            ("FCM_CONNECT_TIMEOUT", "2"),
            ("FCM_MAX_CONCURRENCY", "4"),
            ("FCM_LOGGING", "true"),
            ("FCM_PROJECTS", "admin, eu-west"),
            ("FCM_ADMIN_PROJECT_ID", "admin-project"),
            ("FCM_ADMIN_CREDENTIALS", "/secrets/admin.json"),
            ("FCM_EU_WEST_CREDENTIALS_JSON", "{}"),
        ])
        .create();

    let section = app.config().section::<FcmConfig>().clone();
    let settings = section.client_config();

    assert_eq!(settings.project_id.as_deref(), Some("override-id"));
    assert_eq!(settings.api_url, "https://mirror.example");
    assert_eq!(settings.token_url.as_deref(), Some("https://auth.example/token"));
    assert_eq!(settings.timeout.as_secs(), 5);
    assert_eq!(settings.connect_timeout.as_secs(), 2);
    assert_eq!(settings.max_concurrency, 4);
    assert!(settings.logging);

    let named = section.named_client_configs();

    assert_eq!(named.keys().collect::<Vec<_>>(), ["admin", "eu-west"]);
    assert_eq!(named["admin"].project_id.as_deref(), Some("admin-project"));
    assert_eq!(named["admin"].api_url, "https://mirror.example");
    assert!(format!("{:?}", named["admin"].credentials).contains("/secrets/admin.json"));
    assert!(format!("{:?}", named["eu-west"].credentials).contains("redacted"));
    assert!(!format!("{section:?}").contains("PRIVATE KEY"));
}

#[laravel::test]
async fn the_config_section_has_defaults_and_accepts_the_firebase_variable_names() {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(FcmServiceProvider);
        })
        .with_env("FIREBASE_CREDENTIALS", "/secrets/firebase.json")
        .create();

    let settings = app.config().section::<FcmConfig>().client_config();

    assert_eq!(settings.api_url, "https://fcm.googleapis.com");
    assert_eq!(settings.timeout.as_secs(), 30);
    assert_eq!(settings.connect_timeout.as_secs(), 10);
    assert_eq!(settings.max_concurrency, 20);
    assert!(settings.token_url.is_none());
    assert!(!settings.logging);
    assert!(format!("{:?}", settings.credentials).contains("/secrets/firebase.json"));
    assert!(app.config().section::<FcmConfig>().named_client_configs().is_empty());
}

#[laravel::test]
async fn an_application_without_credentials_boots_and_fails_when_sending() {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(FcmServiceProvider);
        })
        .create();

    let manager = app.resolve::<FcmManager>().await;

    assert!(
        manager
            .client(None)
            .is_err_and(|error| error.to_string().contains("credentials"))
    );
    assert!(
        manager
            .client(Some("nope"))
            .is_err_and(|error| error.to_string().contains("[nope]"))
    );
}

#[laravel::test(app = create)]
async fn the_channel_sends_the_notification_message_to_the_notifiable(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let fake = notification::fake();
    let user = User {
        tokens: Some(vec!["t1", "t2"]),
    };

    notification::to(&user).send(AccountActivated).await?;

    fake.assert_sent_to::<AccountActivated>(&user);
    fake.assert_sent_to_where::<AccountActivated>(&user, |sent| {
        sent.message::<Fcm>().is_some_and(|message| {
            message.get_data().get("screen").map(String::as_str) == Some("home")
                && message
                    .get_notification()
                    .is_some_and(|n| n.title.as_deref() == Some("Account Activated"))
        })
    });

    Ok(())
}

#[laravel::test(app = create)]
async fn a_notifiable_without_tokens_is_skipped(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let fake = notification::fake();

    notification::to(&User { tokens: None }).send(AccountActivated).await?;

    fake.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn a_real_send_posts_one_request_per_token() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_token(&server).await;
    Mock::given(method("POST"))
        .and(path(common::send_path()))
        .respond_with(common::ok_response("1"))
        .expect(2)
        .mount(&server)
        .await;

    let app = mocked(&server).create();
    let user = User {
        tokens: Some(vec!["t1", "t2"]),
    };

    app.scope(async || notification::to(&user).send(AccountActivated).await)
        .await?;

    let sent = bodies(&server, &common::send_path()).await;
    let mut tokens: Vec<&str> = sent
        .iter()
        .filter_map(|body| body["message"]["token"].as_str())
        .collect();

    tokens.sort_unstable();

    assert_eq!(tokens, ["t1", "t2"]);
    assert_eq!(sent[0]["message"]["data"], json!({ "screen": "home" }));
    assert_eq!(
        sent[0]["message"]["android"],
        json!({ "notification": { "sound": "default" } })
    );
    assert_eq!(sent[0]["message"]["notification"]["title"], "Account Activated");

    Ok(())
}

#[laravel::test]
async fn failed_tokens_dispatch_events_with_the_report_and_the_notification_still_succeeds() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_token(&server).await;
    Mock::given(method("POST"))
        .and(path(common::send_path()))
        .and(body_partial_json(json!({ "message": { "token": "dead" } })))
        .respond_with(common::fcm_error(
            404,
            "NOT_FOUND",
            "UNREGISTERED",
            "Requested entity was not found.",
        ))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(common::send_path()))
        .and(body_partial_json(json!({ "message": { "token": "alive" } })))
        .respond_with(common::ok_response("1"))
        .mount(&server)
        .await;

    let app = mocked(&server).create();
    let user = User {
        tokens: Some(vec!["alive", "dead"]),
    };

    app.scope(async || -> laravel::Result<()> {
        let events = event::fake();

        notification::to(&user).send(AccountActivated).await?;

        events.assert_dispatched_where::<FcmNotificationFailed>(|failed| {
            failed.channel == "fcm"
                && failed.project.is_none()
                && failed.report.target() == &Target::Token("dead".to_owned())
                && failed.report.has_invalid_token()
        });
        assert_eq!(events.dispatched::<FcmNotificationFailed>().len(), 1);

        Ok(())
    })
    .await
}

#[laravel::test]
async fn a_message_can_use_a_named_project() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_token(&server).await;
    Mock::given(method("POST"))
        .and(path("/v1/projects/admin-project/messages:send"))
        .respond_with(common::ok_response("1"))
        .expect(1)
        .mount(&server)
        .await;

    let app = mocked(&server)
        .with_envs([("FCM_PROJECTS", "admin"), ("FCM_ADMIN_PROJECT_ID", "admin-project")])
        .with_env("FCM_ADMIN_CREDENTIALS_JSON", common::service_account_json())
        .create();
    let user = User {
        tokens: Some(vec!["t1"]),
    };

    app.scope(async || notification::to(&user).send(AdminAlert).await).await
}

#[laravel::test]
async fn an_unknown_named_project_fails_the_send() {
    let server = MockServer::start().await;
    let app = mocked(&server).create();
    let user = User {
        tokens: Some(vec!["t1"]),
    };

    let result = app.scope(async || notification::to(&user).send(AdminAlert).await).await;

    assert!(result.is_err_and(|error| error.to_string().contains("[admin]")));
    assert!(server.received_requests().await.unwrap_or_default().is_empty());
}

#[laravel::test]
async fn a_message_without_content_is_refused_before_anything_is_sent() {
    let server = MockServer::start().await;
    let app = mocked(&server).create();
    let user = User {
        tokens: Some(vec!["t1"]),
    };

    let result = app.scope(async || notification::to(&user).send(Empty).await).await;

    assert!(result.is_err_and(|error| error.to_string().contains("needs a notification")));
    assert!(server.received_requests().await.unwrap_or_default().is_empty());
}

#[laravel::test]
async fn the_topic_channel_prefers_the_route_and_falls_back_to_the_message_topic() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_token(&server).await;
    Mock::given(method("POST"))
        .and(path(common::send_path()))
        .respond_with(common::ok_response("1"))
        .expect(2)
        .mount(&server)
        .await;

    let app = mocked(&server).create();

    app.scope(async || -> laravel::Result<()> {
        notification::to(&Topic(Some("news"))).send(BlogCreated).await?;
        notification::to(&Topic(Some(FcmTopic::MESSAGE_ROUTE)))
            .send(BlogCreated)
            .await?;
        notification::to(&Topic(None)).send(BlogCreated).await
    })
    .await?;

    let sent = bodies(&server, &common::send_path()).await;

    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["message"]["topic"], "news");
    assert_eq!(sent[1]["message"]["topic"], "message-topic");
    assert!(sent[0]["message"].get("token").is_none());

    Ok(())
}

#[laravel::test]
async fn a_refused_topic_send_dispatches_a_failure_event() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_token(&server).await;
    Mock::given(method("POST"))
        .and(path(common::send_path()))
        .respond_with(common::fcm_error(503, "UNAVAILABLE", "UNAVAILABLE", "try later"))
        .mount(&server)
        .await;

    let app = mocked(&server).create();

    app.scope(async || -> laravel::Result<()> {
        let events = event::fake();

        notification::to(&Topic(Some("news"))).send(BlogCreated).await?;

        events.assert_dispatched_where::<FcmNotificationFailed>(|failed| {
            failed.channel == "fcm-topic"
                && failed.report.target() == &Target::Topic("news".to_owned())
                && failed.report.api_error().is_some_and(|error| error.is_retryable())
        });

        Ok(())
    })
    .await
}

#[laravel::test]
async fn the_test_command_validates_a_message_without_delivering_it() {
    let server = MockServer::start().await;

    mount_token(&server).await;
    Mock::given(method("POST"))
        .and(path(common::send_path()))
        .and(body_partial_json(
            json!({ "validate_only": true, "message": { "token": "abc" } }),
        ))
        .respond_with(common::ok_response("v"))
        .expect(1)
        .mount(&server)
        .await;

    mocked(&server)
        .create()
        .command("fcm:test --token=abc")
        .await
        .assert_successful()
        .assert_output_contains("Project: test-project")
        .assert_error_output_contains("validated");
}

#[laravel::test]
async fn the_test_command_can_send_for_real() {
    let server = MockServer::start().await;

    mount_token(&server).await;
    Mock::given(method("POST"))
        .and(path(common::send_path()))
        .respond_with(common::ok_response("9"))
        .expect(1)
        .mount(&server)
        .await;

    mocked(&server)
        .create()
        .command("fcm:test --topic=news --send")
        .await
        .assert_successful()
        .assert_error_output_contains("projects/test-project/messages/9");

    let sent = bodies(&server, &common::send_path()).await;

    assert!(sent[0].get("validate_only").is_none());
    assert_eq!(sent[0]["message"]["topic"], "news");
}

#[laravel::test]
async fn the_test_command_without_a_target_only_checks_authentication() {
    let server = MockServer::start().await;

    mount_token(&server).await;

    mocked(&server)
        .create()
        .command("fcm:test")
        .await
        .assert_successful()
        .assert_error_output_contains("No target provided");
}

#[laravel::test]
async fn the_test_command_fails_when_google_refuses_the_key() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({ "error": "invalid_grant" })))
        .mount(&server)
        .await;

    mocked(&server)
        .create()
        .command("fcm:test")
        .await
        .assert_failed()
        .assert_error_output_contains("Could not get an FCM access token");
}
