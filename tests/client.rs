//! The FCM HTTP v1 client against mock OAuth2 and FCM servers. No network, no real credentials.

mod common;

use common::{ACCESS_TOKEN, EMAIL, PROJECT, TOKEN_URI};
use laravel_fcm::{ClientConfig, Error, ErrorCode, FcmClient, FcmMessage, FcmNotification, Target};
use serde_json::json;
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn message() -> FcmMessage {
    FcmMessage::create().notification(FcmNotification::create("Hello", "World"))
}

async fn mount_send(server: &MockServer, response: ResponseTemplate, times: u64) {
    Mock::given(method("POST"))
        .and(path(common::send_path()))
        .respond_with(response)
        .expect(times)
        .mount(server)
        .await;
}

#[tokio::test]
async fn the_token_request_is_a_signed_rs256_jwt_bearer_grant() {
    let server = MockServer::start().await;

    common::mount_token(&server, 3600, 1).await;
    mount_send(&server, common::ok_response("1"), 1).await;

    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    common::client(&server).send(&message().token("device")).await.unwrap();

    let requests = server.received_requests().await.unwrap();
    let token_request = requests.iter().find(|request| request.url.path() == "/token").unwrap();

    assert_eq!(
        token_request.headers.get("content-type").unwrap(),
        "application/x-www-form-urlencoded"
    );
    assert_eq!(
        common::form_field(&token_request.body, "grant_type").unwrap(),
        "urn:ietf:params:oauth:grant-type:jwt-bearer"
    );

    let assertion = common::form_field(&token_request.body, "assertion").unwrap();
    let (header, claims) = common::verify_jwt(&assertion);

    assert_eq!(header, json!({ "alg": "RS256", "typ": "JWT", "kid": "key-id-1" }));
    assert_eq!(claims["iss"], EMAIL);
    assert_eq!(claims["scope"], "https://www.googleapis.com/auth/firebase.messaging");
    assert_eq!(claims["aud"], TOKEN_URI);

    let iat = claims["iat"].as_u64().unwrap();

    assert!(iat >= before && iat <= before + 60, "iat is the current time");
    assert_eq!(claims["exp"].as_u64().unwrap(), iat + 3600);
}

#[tokio::test]
async fn a_token_message_is_posted_with_the_exact_documented_payload() {
    let server = MockServer::start().await;

    common::mount_token(&server, 3600, 1).await;
    Mock::given(method("POST"))
        .and(path(common::send_path()))
        .and(header("authorization", format!("Bearer {ACCESS_TOKEN}").as_str()))
        .respond_with(common::ok_response("0:1"))
        .expect(1)
        .mount(&server)
        .await;

    let message = FcmMessage::create()
        .token("device-token")
        .notification(
            FcmNotification::create("Account Activated", "Your account has been activated.")
                .image("https://example.com/i.png"),
        )
        .data([("data1", "value"), ("data2", "value2")])
        .android(json!({
            "notification": { "color": "#0A0A0A", "sound": "default" },
            "fcm_options": { "analytics_label": "analytics" },
        }))
        .apns(json!({ "payload": { "aps": { "sound": "default" } } }))
        .webpush(json!({ "headers": { "TTL": "300" } }))
        .fcm_options(json!({ "analytics_label": "global" }));

    let name = common::client(&server).send(&message).await.unwrap();

    assert_eq!(name, format!("projects/{PROJECT}/messages/0:1"));
    assert_eq!(
        common::request_json(&server, &common::send_path(), 0).await,
        json!({
            "message": {
                "token": "device-token",
                "notification": {
                    "title": "Account Activated",
                    "body": "Your account has been activated.",
                    "image": "https://example.com/i.png",
                },
                "data": { "data1": "value", "data2": "value2" },
                "android": {
                    "notification": { "color": "#0A0A0A", "sound": "default" },
                    "fcm_options": { "analytics_label": "analytics" },
                },
                "apns": { "payload": { "aps": { "sound": "default" } } },
                "webpush": { "headers": { "TTL": "300" } },
                "fcm_options": { "analytics_label": "global" },
            }
        })
    );
}

#[tokio::test]
async fn topic_and_condition_messages_carry_only_their_target() {
    let server = MockServer::start().await;

    common::mount_token(&server, 3600, 1).await;
    mount_send(&server, common::ok_response("1"), 2).await;

    let client = common::client(&server);

    client
        .send(&message().name("n").topic("news").data_item("k", "v"))
        .await
        .unwrap();
    client
        .send(&message().condition("'a' in topics && 'b' in topics"))
        .await
        .unwrap();

    assert_eq!(
        common::request_json(&server, &common::send_path(), 0).await,
        json!({ "message": {
            "name": "n",
            "topic": "news",
            "data": { "k": "v" },
            "notification": { "title": "Hello", "body": "World" },
        } })
    );
    assert_eq!(
        common::request_json(&server, &common::send_path(), 1).await,
        json!({ "message": {
            "condition": "'a' in topics && 'b' in topics",
            "notification": { "title": "Hello", "body": "World" },
        } })
    );
}

#[tokio::test]
async fn validate_sets_validate_only() {
    let server = MockServer::start().await;

    common::mount_token(&server, 3600, 1).await;
    Mock::given(method("POST"))
        .and(path(common::send_path()))
        .and(body_partial_json(json!({ "validate_only": true })))
        .respond_with(common::ok_response("v"))
        .expect(1)
        .mount(&server)
        .await;

    common::client(&server).validate(&message().token("t")).await.unwrap();
}

#[tokio::test]
async fn a_message_without_a_target_is_refused_before_any_request() {
    let server = MockServer::start().await;

    common::mount_token(&server, 3600, 1).await;
    mount_send(&server, common::ok_response("1"), 0).await;

    let error = common::client(&server).send(&message()).await.unwrap_err();

    assert!(matches!(error, Error::Message(_)));
}

#[tokio::test]
async fn the_access_token_is_cached_until_it_nears_expiry() {
    let server = MockServer::start().await;

    common::mount_token(&server, 3600, 1).await;
    mount_send(&server, common::ok_response("1"), 3).await;

    let client = common::client(&server);

    for _ in 0..3 {
        client.send(&message().token("t")).await.unwrap();
    }
}

#[tokio::test]
async fn a_token_about_to_expire_is_fetched_again() {
    let server = MockServer::start().await;

    // 30 seconds is inside the 60 second renewal margin, so every send renews the token.
    common::mount_token(&server, 30, 2).await;
    mount_send(&server, common::ok_response("1"), 2).await;

    let client = common::client(&server);

    client.send(&message().token("t")).await.unwrap();
    client.send(&message().token("t")).await.unwrap();
}

#[tokio::test]
async fn forgetting_the_token_forces_a_new_exchange() {
    let server = MockServer::start().await;

    common::mount_token(&server, 3600, 2).await;

    let client = common::client(&server);

    client.access_token().await.unwrap();
    client.forget_access_token().await;
    client.access_token().await.unwrap();
}

#[tokio::test]
async fn multicast_reports_each_token_with_mixed_results() {
    let server = MockServer::start().await;

    common::mount_token(&server, 3600, 1).await;

    let responses = [
        ("good-1", common::ok_response("a")),
        (
            "dead",
            common::fcm_error(404, "NOT_FOUND", "UNREGISTERED", "Requested entity was not found."),
        ),
        ("good-2", common::ok_response("b")),
        (
            "malformed",
            ResponseTemplate::new(400).set_body_json(json!({ "error": {
                "code": 400,
                "message": "The registration token is not a valid FCM registration token",
                "status": "INVALID_ARGUMENT",
                "details": [
                    { "@type": "type.googleapis.com/google.rpc.BadRequest",
                      "fieldViolations": [{ "field": "message.token", "description": "Invalid registration token" }] },
                    { "@type": "type.googleapis.com/google.firebase.fcm.v1.FcmError", "errorCode": "INVALID_ARGUMENT" },
                ],
            } })),
        ),
        (
            "bad-payload",
            common::fcm_error(
                400,
                "INVALID_ARGUMENT",
                "INVALID_ARGUMENT",
                "Invalid JSON payload received.",
            ),
        ),
    ];

    for (token, response) in responses {
        Mock::given(method("POST"))
            .and(path(common::send_path()))
            .and(body_partial_json(json!({ "message": { "token": token } })))
            .respond_with(response)
            .expect(1)
            .mount(&server)
            .await;
    }

    let tokens = ["good-1", "dead", "good-2", "", "malformed", "bad-payload"];
    let report = common::client(&server)
        .send_multicast(&message().topic("ignored"), &tokens)
        .await
        .unwrap();

    // The empty token is skipped; the others keep their order.
    assert_eq!(report.items().len(), 5);
    assert!(report.has_failures());
    assert_eq!(report.valid_tokens(), ["good-1", "good-2"]);
    assert_eq!(report.invalid_tokens(), ["dead", "malformed"]);
    assert_eq!(report.failures().count(), 3);

    let items = report.items();

    assert_eq!(items[0].message_name(), Some("projects/test-project/messages/a"));
    assert_eq!(items[1].target(), &Target::Token("dead".to_owned()));
    assert_eq!(items[1].api_error().unwrap().code(), &ErrorCode::Unregistered);
    assert_eq!(items[3].api_error().unwrap().invalid_fields(), ["message.token"]);
    assert!(!items[4].has_invalid_token(), "a payload problem is not a dead token");

    // The topic on the message never leaks into a token send.
    let body = common::request_json(&server, &common::send_path(), 0).await;

    assert!(body["message"].get("topic").is_none());
}

#[tokio::test]
async fn multicast_sends_in_chunks_of_the_configured_concurrency() {
    let server = MockServer::start().await;

    common::mount_token(&server, 3600, 1).await;
    mount_send(&server, common::ok_response("1"), 5).await;

    let client = FcmClient::new(common::config(&server).max_concurrency(2)).unwrap();
    let report = client
        .send_multicast(&message(), &["a", "b", "c", "d", "e"])
        .await
        .unwrap();

    assert_eq!(report.successes().count(), 5);
    assert!(report.invalid_tokens().is_empty());
}

#[tokio::test]
async fn api_errors_are_mapped_to_fcm_error_codes() {
    let cases = [
        (404, "NOT_FOUND", "UNREGISTERED", ErrorCode::Unregistered, false),
        (
            400,
            "INVALID_ARGUMENT",
            "INVALID_ARGUMENT",
            ErrorCode::InvalidArgument,
            false,
        ),
        (
            429,
            "RESOURCE_EXHAUSTED",
            "QUOTA_EXCEEDED",
            ErrorCode::QuotaExceeded,
            true,
        ),
        (503, "UNAVAILABLE", "UNAVAILABLE", ErrorCode::Unavailable, true),
        (500, "INTERNAL", "INTERNAL", ErrorCode::Internal, true),
        (
            403,
            "PERMISSION_DENIED",
            "SENDER_ID_MISMATCH",
            ErrorCode::SenderIdMismatch,
            false,
        ),
        (
            401,
            "UNAUTHENTICATED",
            "THIRD_PARTY_AUTH_ERROR",
            ErrorCode::ThirdPartyAuthError,
            false,
        ),
        (
            403,
            "PERMISSION_DENIED",
            "THIRD_PARTY_PERMISSION_DENIED",
            ErrorCode::ThirdPartyPermissionDenied,
            false,
        ),
        (500, "UNKNOWN", "UNSPECIFIED_ERROR", ErrorCode::Unspecified, false),
    ];

    for (status, canonical, code, expected, retryable) in cases {
        let server = MockServer::start().await;

        common::mount_token(&server, 3600, 1).await;
        mount_send(&server, common::fcm_error(status, canonical, code, "boom"), 1).await;

        let error = common::client(&server).send(&message().token("t")).await.unwrap_err();
        let Error::Api(api) = error else {
            panic!("expected an API error for {code}");
        };

        assert_eq!(api.http_status(), status, "{code}");
        assert_eq!(api.code(), &expected, "{code}");
        assert_eq!(api.code().as_str(), code);
        assert_eq!(api.status(), Some(canonical));
        assert_eq!(api.message(), "boom");
        assert_eq!(api.is_retryable(), retryable, "{code}");
    }
}

#[tokio::test]
async fn an_error_without_an_fcm_detail_falls_back_to_the_canonical_status() {
    let server = MockServer::start().await;

    common::mount_token(&server, 3600, 1).await;
    Mock::given(method("POST"))
        .and(path(common::send_path()))
        .respond_with(
            ResponseTemplate::new(503)
                .insert_header("Retry-After", "17")
                .set_body_json(json!({ "error": { "code": 503, "message": "overloaded", "status": "UNAVAILABLE" } })),
        )
        .mount(&server)
        .await;

    let Error::Api(api) = common::client(&server).send(&message().token("t")).await.unwrap_err() else {
        panic!("expected an API error");
    };

    assert_eq!(api.code(), &ErrorCode::Unavailable);
    assert_eq!(api.retry_after(), Some(std::time::Duration::from_secs(17)));
}

#[tokio::test]
async fn a_non_json_error_body_is_still_an_api_error() {
    let server = MockServer::start().await;

    common::mount_token(&server, 3600, 1).await;
    mount_send(&server, ResponseTemplate::new(502).set_body_string("Bad Gateway"), 1).await;

    let Error::Api(api) = common::client(&server).send(&message().token("t")).await.unwrap_err() else {
        panic!("expected an API error");
    };

    assert_eq!(api.http_status(), 502);
    assert_eq!(api.code(), &ErrorCode::Unspecified);
    assert_eq!(api.message(), "Bad Gateway");
}

#[tokio::test]
async fn a_refused_assertion_is_an_auth_error_and_nothing_is_sent() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": "invalid_grant",
            "error_description": "Invalid JWT Signature.",
        })))
        .expect(2)
        .mount(&server)
        .await;
    mount_send(&server, common::ok_response("1"), 0).await;

    let client = common::client(&server);

    let error = client.send(&message().token("t")).await.unwrap_err();

    assert!(
        matches!(&error, Error::Auth(text) if text.contains("invalid_grant") && text.contains("Invalid JWT Signature"))
    );
    assert!(client.send_multicast(&message(), &["a"]).await.is_err());
}

#[tokio::test]
async fn the_project_id_can_be_overridden() {
    let server = MockServer::start().await;

    common::mount_token(&server, 3600, 1).await;
    Mock::given(method("POST"))
        .and(path("/v1/projects/other-project/messages:send"))
        .respond_with(common::ok_response("1"))
        .expect(1)
        .mount(&server)
        .await;

    let client = FcmClient::new(common::config(&server).project_id("other-project")).unwrap();

    assert_eq!(client.project_id(), "other-project");
    client.send(&message().token("t")).await.unwrap();
}

#[test]
fn bad_credentials_are_reported_clearly() {
    assert!(matches!(FcmClient::new(ClientConfig::default()), Err(Error::Config(_))));
    assert!(matches!(
        FcmClient::new(ClientConfig::from_json("not json")),
        Err(Error::Credentials(_))
    ));
    assert!(matches!(
        FcmClient::new(ClientConfig::from_file("/nonexistent/service-account.json")),
        Err(Error::Credentials(_))
    ));

    let wrong_type = json!({ "type": "authorized_user", "project_id": "p", "client_email": "e", "private_key": "k" });

    assert!(matches!(
        FcmClient::new(ClientConfig::from_json(wrong_type.to_string())),
        Err(Error::Credentials(_))
    ));

    let bad_key = json!({ "type": "service_account", "project_id": "p", "client_email": "e", "private_key": "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n" });

    assert!(matches!(
        FcmClient::new(ClientConfig::from_json(bad_key.to_string())),
        Err(Error::Credentials(_))
    ));
}

#[test]
fn the_private_key_never_appears_in_debug_output() {
    let json = common::service_account_json();
    let config = ClientConfig::from_json(json.clone());

    assert!(!format!("{config:?}").contains("PRIVATE KEY"));
    assert!(!format!("{:?}", laravel_fcm::ServiceAccount::from_json(&json).unwrap()).contains("PRIVATE KEY"));
}

#[test]
fn credentials_load_from_a_file() {
    let path = std::env::temp_dir().join(format!("laravel-fcm-test-{}.json", std::process::id()));

    std::fs::write(&path, common::service_account_json()).unwrap();

    let client = FcmClient::new(ClientConfig::from_file(&path));

    std::fs::remove_file(&path).unwrap();

    assert_eq!(client.unwrap().project_id(), PROJECT);
}
