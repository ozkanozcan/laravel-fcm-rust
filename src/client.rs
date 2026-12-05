//! The FCM HTTP v1 client (`FcmClient`) and the send reports it returns.

use std::fmt;
use std::sync::Once;
use std::time::Duration;

use futures_util::future::join_all;
use serde_json::{Value, json};

use crate::auth::{Credentials, TokenSource};
use crate::error::{ApiError, Error, Result};
use crate::message::{FcmMessage, Target};

/// The public FCM API base URL.
pub const DEFAULT_API_URL: &str = "https://fcm.googleapis.com";

/// Settings of an [`FcmClient`].
#[derive(Clone)]
pub struct ClientConfig {
    /// The service account key. Required to build a client.
    pub credentials: Option<Credentials>,
    /// The Firebase project id. Defaults to the `project_id` of the service account key.
    pub project_id: Option<String>,
    /// API base URL, overridable for proxies and tests (`FCM_API_URL`).
    pub api_url: String,
    /// Token endpoint override. Defaults to the key file's `token_uri`
    /// (`https://oauth2.googleapis.com/token`) (`FCM_TOKEN_URL`).
    pub token_url: Option<String>,
    /// Total request timeout (`FCM_TIMEOUT`).
    pub timeout: Duration,
    /// Connect timeout (`FCM_CONNECT_TIMEOUT`).
    pub connect_timeout: Duration,
    /// How many tokens a multicast sends to at the same time (`FCM_MAX_CONCURRENCY`).
    pub max_concurrency: usize,
    /// Optional proxy URL (`FCM_PROXY`).
    pub proxy: Option<String>,
    /// Emit a `tracing` debug event for every sent message (`FCM_LOGGING`).
    pub logging: bool,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            credentials: None,
            project_id: None,
            api_url: DEFAULT_API_URL.to_owned(),
            token_url: None,
            timeout: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(10),
            max_concurrency: 20,
            proxy: None,
            logging: false,
        }
    }
}

impl fmt::Debug for ClientConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientConfig")
            .field("credentials", &self.credentials)
            .field("project_id", &self.project_id)
            .field("api_url", &self.api_url)
            .field("token_url", &self.token_url)
            .field("timeout", &self.timeout)
            .field("connect_timeout", &self.connect_timeout)
            .field("max_concurrency", &self.max_concurrency)
            .field("proxy", &self.proxy.as_ref().map(|_| "<redacted>"))
            .field("logging", &self.logging)
            .finish()
    }
}

impl ClientConfig {
    /// A configuration with the given credentials and the defaults.
    #[must_use]
    pub fn new(credentials: Credentials) -> Self {
        Self {
            credentials: Some(credentials),
            ..Self::default()
        }
    }

    /// Credentials from the path of a service account JSON file.
    #[must_use]
    pub fn from_file(path: impl Into<std::path::PathBuf>) -> Self {
        Self::new(Credentials::File(path.into()))
    }

    /// Credentials from the service account JSON text.
    #[must_use]
    pub fn from_json(json: impl Into<String>) -> Self {
        Self::new(Credentials::Json(json.into()))
    }

    /// Override the project id taken from the key file.
    #[must_use]
    pub fn project_id(mut self, project_id: impl Into<String>) -> Self {
        self.project_id = Some(project_id.into());
        self
    }

    /// Set the API base URL.
    #[must_use]
    pub fn api_url(mut self, url: impl Into<String>) -> Self {
        self.api_url = url.into();
        self
    }

    /// Set the token endpoint.
    #[must_use]
    pub fn token_url(mut self, url: impl Into<String>) -> Self {
        self.token_url = Some(url.into());
        self
    }

    /// Set the total and connect timeouts.
    #[must_use]
    pub fn timeouts(mut self, timeout: Duration, connect_timeout: Duration) -> Self {
        self.timeout = timeout;
        self.connect_timeout = connect_timeout;
        self
    }

    /// Set how many tokens a multicast sends to at the same time (at least 1).
    #[must_use]
    pub fn max_concurrency(mut self, concurrency: usize) -> Self {
        self.max_concurrency = concurrency;
        self
    }

    /// Route requests through a proxy.
    #[must_use]
    pub fn proxy(mut self, url: impl Into<String>) -> Self {
        self.proxy = Some(url.into());
        self
    }

    /// Turn the debug event on or off.
    #[must_use]
    pub fn logging(mut self, enabled: bool) -> Self {
        self.logging = enabled;
        self
    }
}

/// The outcome of sending one message to one target (`SendReport`).
#[derive(Debug)]
pub struct SendReport {
    target: Target,
    result: Result<String>,
}

impl SendReport {
    /// A report for a target and the result of sending to it.
    #[must_use]
    pub fn new(target: Target, result: Result<String>) -> Self {
        Self { target, result }
    }

    /// The token, topic or condition the message went to (`$report->target()`).
    #[must_use]
    pub fn target(&self) -> &Target {
        &self.target
    }

    /// Whether FCM accepted the message.
    #[must_use]
    pub fn is_success(&self) -> bool {
        self.result.is_ok()
    }

    /// Whether sending failed.
    #[must_use]
    pub fn is_failure(&self) -> bool {
        self.result.is_err()
    }

    /// The message name FCM returned, such as `projects/my-app/messages/0:1234`.
    #[must_use]
    pub fn message_name(&self) -> Option<&str> {
        self.result.as_deref().ok()
    }

    /// The error when sending failed.
    #[must_use]
    pub fn error(&self) -> Option<&Error> {
        self.result.as_ref().err()
    }

    /// Take the error out of a failed report.
    #[must_use]
    pub fn into_error(self) -> Option<Error> {
        self.result.err()
    }

    /// The FCM API error when FCM refused the message.
    #[must_use]
    pub fn api_error(&self) -> Option<&ApiError> {
        match self.error() {
            Some(Error::Api(error)) => Some(error),
            _ => None,
        }
    }

    /// The token should be deleted: FCM answered `UNREGISTERED`, or `INVALID_ARGUMENT` blaming
    /// `message.token`. Always `false` for topics and conditions.
    #[must_use]
    pub fn has_invalid_token(&self) -> bool {
        matches!(self.target, Target::Token(_)) && self.api_error().is_some_and(ApiError::is_invalid_token)
    }
}

/// The per-token results of a multicast (`MulticastSendReport`), in the order of the tokens.
#[derive(Debug, Default)]
pub struct MulticastReport {
    reports: Vec<SendReport>,
}

impl MulticastReport {
    /// A report from per-target results.
    #[must_use]
    pub fn new(reports: Vec<SendReport>) -> Self {
        Self { reports }
    }

    /// Every result.
    #[must_use]
    pub fn items(&self) -> &[SendReport] {
        &self.reports
    }

    /// The accepted sends.
    pub fn successes(&self) -> impl Iterator<Item = &SendReport> {
        self.reports.iter().filter(|report| report.is_success())
    }

    /// The failed sends.
    pub fn failures(&self) -> impl Iterator<Item = &SendReport> {
        self.reports.iter().filter(|report| report.is_failure())
    }

    /// Take the failed results out of the report.
    #[must_use]
    pub fn into_failures(self) -> Vec<SendReport> {
        self.reports.into_iter().filter(SendReport::is_failure).collect()
    }

    /// Whether any send failed.
    #[must_use]
    pub fn has_failures(&self) -> bool {
        self.reports.iter().any(SendReport::is_failure)
    }

    /// The tokens FCM accepted.
    #[must_use]
    pub fn valid_tokens(&self) -> Vec<&str> {
        self.successes().map(|report| report.target().value()).collect()
    }

    /// The tokens that should be deleted (see [`SendReport::has_invalid_token`]).
    #[must_use]
    pub fn invalid_tokens(&self) -> Vec<&str> {
        self.reports
            .iter()
            .filter(|report| report.has_invalid_token())
            .map(|report| report.target().value())
            .collect()
    }
}

/// An async client for the FCM HTTP v1 API of one Firebase project.
///
/// It signs a JWT with the service account key, trades it for an access token and keeps the token
/// until shortly before it expires. Cloning is not offered; share it in an `Arc`.
pub struct FcmClient {
    config: ClientConfig,
    project_id: String,
    http: reqwest::Client,
    tokens: TokenSource,
}

impl fmt::Debug for FcmClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FcmClient")
            .field("project_id", &self.project_id)
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl FcmClient {
    /// Build a client, reading and checking the service account key.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] without credentials or when the HTTP client cannot be built,
    /// [`Error::Credentials`] when the key cannot be read or used.
    pub fn new(mut config: ClientConfig) -> Result<Self> {
        install_tls_provider();

        config.api_url = config.api_url.trim_end_matches('/').to_owned();

        let account = config
            .credentials
            .as_ref()
            .ok_or_else(|| Error::Config("no service account credentials are configured".to_owned()))?
            .load()?;

        let project_id = config
            .project_id
            .clone()
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| account.project_id.clone());

        if project_id.is_empty() {
            return Err(Error::Config("no Firebase project id is configured".to_owned()));
        }

        let mut builder = reqwest::Client::builder()
            .timeout(config.timeout)
            .connect_timeout(config.connect_timeout);

        if let Some(proxy) = config.proxy.as_deref().filter(|proxy| !proxy.is_empty()) {
            let proxy = reqwest::Proxy::all(proxy).map_err(|error| Error::Config(error.without_url().to_string()))?;
            builder = builder.proxy(proxy);
        }

        let http = builder
            .build()
            .map_err(|error| Error::Config(error.without_url().to_string()))?;
        let tokens = TokenSource::new(&account, config.token_url.as_deref(), http.clone())?;

        Ok(Self {
            config,
            project_id,
            http,
            tokens,
        })
    }

    /// The settings this client was built with.
    #[must_use]
    pub fn config(&self) -> &ClientConfig {
        &self.config
    }

    /// The Firebase project this client sends through.
    #[must_use]
    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    /// The full send URL, `<api>/v1/projects/<project>/messages:send`.
    #[must_use]
    pub fn endpoint(&self) -> String {
        format!("{}/v1/projects/{}/messages:send", self.config.api_url, self.project_id)
    }

    /// A valid OAuth2 access token for FCM, fetched at most once until it nears expiry.
    ///
    /// # Errors
    ///
    /// [`Error::Auth`] when Google refuses the assertion, [`Error::Http`] when it cannot be reached.
    pub async fn access_token(&self) -> Result<String> {
        self.tokens.token().await
    }

    /// Forget the cached access token, so the next send fetches a new one.
    pub async fn forget_access_token(&self) {
        self.tokens.forget().await;
    }

    /// Send a message to the target it carries (`token`, `topic` or `condition`) and return the
    /// message name FCM assigned.
    ///
    /// # Errors
    ///
    /// [`Error::Message`] when the message has no target, [`Error::Api`] when FCM refuses it,
    /// [`Error::Auth`] and [`Error::Http`] for token and transport failures.
    pub async fn send(&self, message: &FcmMessage) -> Result<String> {
        let token = self.access_token().await?;

        self.deliver(message, &token, false).await
    }

    /// Ask FCM to check the message without delivering it (`validate_only`).
    ///
    /// # Errors
    ///
    /// The same as [`send`](Self::send).
    pub async fn validate(&self, message: &FcmMessage) -> Result<()> {
        let token = self.access_token().await?;

        self.deliver(message, &token, true).await.map(drop)
    }

    /// Send the message to several device tokens, one request per token, and report each result
    /// (`sendMulticast`). Empty tokens are skipped. A failing token never stops the others.
    ///
    /// # Errors
    ///
    /// Only a failure to get an access token is an error, because then nothing can be sent.
    /// Everything else is in the report.
    pub async fn send_multicast<T: AsRef<str>>(&self, message: &FcmMessage, tokens: &[T]) -> Result<MulticastReport> {
        let access = self.access_token().await?;
        let targets: Vec<Target> = tokens
            .iter()
            .map(AsRef::as_ref)
            .filter(|token| !token.is_empty())
            .map(|token| Target::Token(token.to_owned()))
            .collect();
        let mut reports = Vec::with_capacity(targets.len());

        for chunk in targets.chunks(self.config.max_concurrency.max(1)) {
            reports.extend(
                join_all(chunk.iter().map(|target| async {
                    let result = self.deliver(&message.aimed_at(target), &access, false).await;

                    SendReport::new(target.clone(), result)
                }))
                .await,
            );
        }

        Ok(MulticastReport::new(reports))
    }

    /// Send the message to one target and report the result instead of returning an error.
    ///
    /// # Errors
    ///
    /// Only a failure to get an access token is an error.
    pub async fn send_report(&self, message: &FcmMessage, target: &Target) -> Result<SendReport> {
        let access = self.access_token().await?;
        let result = self.deliver(&message.aimed_at(target), &access, false).await;

        Ok(SendReport::new(target.clone(), result))
    }

    async fn deliver(&self, message: &FcmMessage, access_token: &str, validate_only: bool) -> Result<String> {
        let target = message
            .target()
            .ok_or_else(|| Error::Message("the message needs a token, topic or condition".to_owned()))?;

        let mut body = json!({ "message": message.payload() });

        if validate_only {
            body["validate_only"] = Value::Bool(true);
        }

        if self.config.logging {
            tracing::debug!(
                project = %self.project_id,
                target = target.kind(),
                validate_only,
                "[LaravelFcm] Sending message"
            );
        }

        let response = self
            .http
            .post(self.endpoint())
            .bearer_auth(access_token)
            .json(&body)
            .send()
            .await?;
        let status = response.status();
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok())
            .map(Duration::from_secs);
        let bytes = response.bytes().await?;

        if !status.is_success() {
            return Err(ApiError::from_response(status.as_u16(), &bytes, retry_after).into());
        }

        let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

        Ok(parsed["name"].as_str().unwrap_or_default().to_owned())
    }
}

// rustls 0.23.48 deprecates the ring provider because it lacks post-quantum key exchange, but the
// alternative compiles aws-lc's C sources, which laravel-rust avoids too.
#[allow(deprecated)]
fn install_tls_provider() {
    static INSTALL: Once = Once::new();

    // reqwest is built without a crypto provider and panics building any client without one, so
    // install ring unless the application already chose a provider.
    INSTALL.call_once(|| {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            let _ = rustls::crypto::ring::default_provider().install_default();
        }
    });
}
