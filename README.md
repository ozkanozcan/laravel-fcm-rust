# laravel-fcm

> Part of **OzSuite**, open-source packages for Laravel Rust by Özkan Özcan. A community package, not an official Laravel package. See [all OzSuite packages](https://github.com/ozkanozcan/laravel-rust-packages).

Firebase Cloud Messaging (FCM) push notifications for [Laravel Rust](https://laravel.com/rust), with a standalone
HTTP v1 client you can use without the framework. It is the Rust counterpart of the PHP package
[`laravel-notification-channels/fcm`](https://github.com/laravel-notification-channels/fcm).

> **Beta notice.** Laravel Rust (`laravel-rust` 0.1.x and 0.2.x) is in beta and its API may change before 1.0. All framework
> code in this crate lives in the `integration` module behind the `laravel` feature, so a framework change only
> touches that layer. The core client and message builders do not depend on the framework.

## Installation

```shell
cargo add laravel-fcm
```

Use only the client, without Laravel Rust:

```shell
cargo add laravel-fcm --no-default-features
```

## Register the provider

Laravel Rust has no package auto-discovery. Add the provider in `src/app.rs`:

```rust
use laravel::Application;
use laravel_fcm::FcmServiceProvider;

Application::configure().with_providers(|providers| {
    providers.add(FcmServiceProvider);
})
```

The provider registers the `fcm` config section, an `FcmManager` singleton in the container, the `fcm` and
`fcm-topic` notification channels and the `fcm:test` command.

## Configuration

Download a service account key (Firebase console, Project settings, Service accounts) and point the package at it.
Settings are read from the environment. Put them in `.env`:

| Variable | Default | Meaning |
| --- | --- | --- |
| `FCM_CREDENTIALS` (or `FIREBASE_CREDENTIALS`) | none | Path of the service account JSON file. |
| `FCM_CREDENTIALS_JSON` | none | The service account JSON itself. Wins over the path. |
| `FCM_PROJECT_ID` (or `FIREBASE_PROJECT`) | `project_id` of the key | Firebase project id. |
| `FCM_PROJECTS` | none | Names of extra projects, comma separated (see [Several Firebase projects](#several-firebase-projects)). |
| `FCM_API_URL` | `https://fcm.googleapis.com` | API base URL, for proxies and tests. |
| `FCM_TOKEN_URL` | `token_uri` of the key | OAuth2 token endpoint, for tests. |
| `FCM_TIMEOUT` | `30` | Request timeout in seconds. |
| `FCM_CONNECT_TIMEOUT` | `10` | Connect timeout in seconds. |
| `FCM_MAX_CONCURRENCY` | `20` | Tokens a multicast sends to at the same time. |
| `FCM_PROXY` | none | Proxy URL. |
| `FCM_LOGGING` | `false` | Emit a `tracing` debug event for every sent message (device tokens are never logged). |

To change one field in code, use `config.section_mut::<FcmConfig>()` in `with_config`. The private key is redacted
from `Debug` output. Credentials are read when FCM is first used, so an application without them still boots.

Authentication follows Google's service account flow: the crate signs a JWT (RS256) with the key, exchanges it at the
token endpoint for an access token with the scope `https://www.googleapis.com/auth/firebase.messaging`, and keeps the
token until 60 seconds before it expires.

## Sending a notification

Build an `FcmMessage` with a `#[via(Fcm)]` method, and implement `Receives<Fcm>` on the notifiable. `route` is
`routeNotificationForFcm`: return one token as a vector of one, or several tokens for a multicast.

```rust
use laravel::notification;
use laravel::notification::Receives;
use laravel_fcm::{Fcm, FcmMessage, FcmNotification};
use serde_json::json;

impl Receives<Fcm> for User {
    fn route(&self) -> Option<Vec<String>> {
        Some(self.device_tokens.clone())
    }
}

pub struct AccountActivated;

#[notification]
impl AccountActivated {
    #[via(Fcm)]
    fn fcm(&self, _user: &User) -> FcmMessage {
        FcmMessage::create()
            .notification(FcmNotification::create("Account Activated", "Your account has been activated.")
                .image("https://example.com/url-to-image-here.png"))
            .data([("data1", "value"), ("data2", "value2")])
            .android(json!({
                "notification": { "color": "#0A0A0A", "sound": "default" },
                "fcm_options": { "analytics_label": "analytics" },
            }))
            .apns(json!({
                "payload": { "aps": { "sound": "default" } },
                "fcm_options": { "analytics_label": "analytics" },
            }))
    }
}

notification::to(&user).queue(AccountActivated).await?;
```

`route` returning `None` or no tokens skips FCM for that notifiable. Each token is its own request; one failing token
never stops the others. A complete example is in [`examples/notification.rs`](examples/notification.rs).

### Message reference

| Method | PHP equivalent | Effect |
| --- | --- | --- |
| `FcmMessage::create()` / `new()` | `create` | New message. |
| `name(..)`, `token(..)`, `topic(..)`, `condition(..)` | same | Message name and target. |
| `data([(k, v), ..])` / `data_item(k, v)` | `data` | Replace the data map, or add one entry. Values are strings, enforced by the type. |
| `notification(FcmNotification)` | `notification` | Display notification: `title`, `body`, `image`. |
| `android(json)`, `apns(json)` / `ios(json)`, `webpush(json)`, `fcm_options(json)` | `android`, `ios` | Platform sections, free-form JSON. |
| `custom([(section, json), ..])` | `custom` | Any other top-level section. Merged last, so it wins. |
| `using_project(name)` | `usingClient` | Send through a named project. |
| `payload()` | `toArray` | The `message` object, with unset and empty fields left out. |

Messages are `Serialize + Deserialize`, so queued notifications carry them.

## Topics and conditions

Use the `FcmTopic` channel (`FcmTopicChannel` in PHP). The topic is the notifiable's route, or else the `topic` or
`condition` set on the message. A route of `FcmTopic::MESSAGE_ROUTE` (the empty string) means "use the message's own".

```rust
struct Newsletter;

impl Receives<FcmTopic> for Newsletter {
    fn route(&self) -> Option<String> {
        Some("news".to_owned())
    }
}

#[notification]
impl BlogCreated {
    #[via(FcmTopic)]
    fn fcm_topic(&self, _target: &Newsletter) -> FcmMessage {
        FcmMessage::create().notification(FcmNotification::create("New post", "Read it now"))
    }
}
```

## Several Firebase projects

The PHP package lets a message bring its own Firebase client. Here the application configures named projects and the
message names one. Add the names to `FCM_PROJECTS` and give each its own variables, where `NAME` is the upper-cased name
with every non-alphanumeric character turned into `_`:

```dotenv
FCM_PROJECTS=admin,eu-west
FCM_ADMIN_CREDENTIALS=storage/app/admin-service-account.json
FCM_EU_WEST_CREDENTIALS_JSON={"type":"service_account", ...}
FCM_EU_WEST_PROJECT_ID=my-eu-project
```

```rust
FcmMessage::create().notification(..).using_project("admin")
```

A named project shares the HTTP settings (URLs, timeouts, proxy) of the default one. An unknown name fails the send.

## Handling failed tokens

When FCM refuses a target, the channel dispatches an `FcmNotificationFailed` event, the counterpart of Laravel's
`NotificationFailed` with its `report`, and still finishes successfully so a dead token never fails a notification that
reached other devices. Use it to delete expired tokens:

```rust
use laravel::event::{Event, listener};
use laravel_fcm::FcmNotificationFailed;

#[listener]
async fn forget_dead_tokens(event: Event<FcmNotificationFailed>) -> laravel::Result<()> {
    if event.report.has_invalid_token() {
        delete_device_token(event.report.target().value()).await?;
    }

    Ok(())
}
```

The event holds `channel` (`fcm` or `fcm-topic`), `project` and the `report`. Laravel Rust passes only the route and the
message to a channel, so unlike PHP the event does not carry the notifiable; delete by token.

`has_invalid_token()` is true for `UNREGISTERED`, and for `INVALID_ARGUMENT` when FCM blames `message.token`. A payload
problem is also `INVALID_ARGUMENT`, but it does not mean the token is dead, so it is not pruned.

## Using the client directly

```rust
use laravel_fcm::{ClientConfig, FcmClient, FcmMessage, FcmNotification};

let client = FcmClient::new(ClientConfig::from_file("service-account.json"))?;
let message = FcmMessage::create().notification(FcmNotification::create("Hi", "There"));

let name = client.send(&message.clone().token("device-token")).await?;
client.validate(&message.clone().topic("news")).await?;       // validate_only, nothing delivered

let report = client.send_multicast(&message, &["token-1", "token-2"]).await?;
for token in report.invalid_tokens() {
    // delete it
}
```

With the framework, resolve the `FcmManager` and ask it for a client: `manager.client(None)` is the default project,
`manager.client(Some("admin"))` a named one. Without the framework, build an `FcmManager` yourself.

### Errors

`Error::Api(ApiError)` carries `http_status()`, the FCM `code()` (`ErrorCode::Unregistered`, `InvalidArgument`,
`QuotaExceeded`, `Unavailable`, `Internal`, `SenderIdMismatch`, `ThirdPartyAuthError`, `ThirdPartyPermissionDenied`,
`Unspecified`), `message()`, `retry_after()` (from the `Retry-After` header), `is_retryable()` and `is_invalid_token()`.
`Error::Auth` is a refused service account assertion, `Error::Credentials` an unusable key, `Error::Message` a message
without a target, `Error::Http` a transport failure and `Error::Config` a missing or unknown project.

The crate does not retry on its own. A queued notification is retried by the framework's queue.

## The `fcm:test` command

```shell
laravel fcm:test                          # gets an access token with your credentials
laravel fcm:test --token=DEVICE_TOKEN     # FCM validates a message, nothing is delivered
laravel fcm:test --topic=news --send      # delivers a test message
laravel fcm:test --project=admin
```

## Feature flags

| Feature | Default | Enables |
| --- | --- | --- |
| `laravel` | yes | `FcmConfig`, `FcmServiceProvider`, the `Fcm` and `FcmTopic` channels, `FcmNotificationFailed` and `fcm:test`. Depends on `laravel-rust` with default features off. |

With `--no-default-features` you get `FcmClient`, `FcmManager`, `FcmMessage`, `FcmNotification` and the error and report
types. The HTTP stack (`reqwest` 0.13 with rustls and the `ring` provider) matches `laravel-rust`, so applications
compile one copy.

## Not ported

- The PHP package depends on `kreait/laravel-firebase`; this crate talks to the HTTP v1 API itself.
- `usingClient(Messaging $client)` takes a client object. `using_project(name)` replaces it (see above).
- The failure event carries no notifiable, see [Handling failed tokens](#handling-failed-tokens).
- PHP splits tokens into groups of 500. The HTTP v1 API has no batch endpoint, so each token is one request and
  `FCM_MAX_CONCURRENCY` bounds how many run together.

## Testing

```shell
cargo test
cargo test --no-default-features
```

Tests use local mock servers for the token endpoint and FCM, a throwaway RSA key generated in the test, and never call
Google. In your application, use `notification::fake()` and `sent.message::<Fcm>()` to assert on notifications.

## OzSuite packages

OzSuite is a family of open-source packages for Laravel Rust, maintained by Özkan Özcan. The full, up-to-date list lives at [ozkanozcan/laravel-rust-packages](https://github.com/ozkanozcan/laravel-rust-packages).

## Support and custom work

This package is built and maintained by [Özkan Özcan](https://ozkanozcan.com). See it running in the
[live demo](https://rustdemo.ozkanozcan.com).

Need a fix sooner, a custom feature, a port of another Laravel package, or a project moved to Laravel Rust?
[Hire me](https://ozkanozcan.com/laravel-rust/?utm_source=github&utm_medium=readme&utm_campaign=laravel-fcm-rust): I reply within one working day.

## License

MIT. See [LICENSE](LICENSE).
