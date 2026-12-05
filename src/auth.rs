//! Service account credentials and the OAuth2 JWT bearer grant that turns them into access tokens.

use std::fmt;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::rand::SystemRandom;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::error::{Error, Result};

/// The OAuth2 scope FCM requires.
pub const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";

/// The token endpoint used when the service account file names none.
pub const DEFAULT_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

/// A token is renewed this long before Google says it expires.
const EXPIRY_MARGIN: Duration = Duration::from_secs(60);

/// How long each signed assertion is valid. Google allows at most one hour.
const ASSERTION_LIFETIME: u64 = 3600;

/// Where the service account JSON comes from.
#[derive(Clone)]
pub enum Credentials {
    /// A path to the service account JSON file (`FCM_CREDENTIALS`).
    File(PathBuf),
    /// The service account JSON itself (`FCM_CREDENTIALS_JSON`).
    Json(String),
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) => f.debug_tuple("File").field(path).finish(),
            Self::Json(_) => f.write_str("Json(<redacted>)"),
        }
    }
}

impl Credentials {
    /// Read and parse the service account.
    ///
    /// # Errors
    ///
    /// [`Error::Credentials`] when the file cannot be read or the JSON is not a service account.
    pub fn load(&self) -> Result<ServiceAccount> {
        match self {
            Self::File(path) => {
                let json = std::fs::read_to_string(path).map_err(|error| {
                    Error::Credentials(format!("cannot read service account file {}: {error}", path.display()))
                })?;

                ServiceAccount::from_json(&json)
            }
            Self::Json(json) => ServiceAccount::from_json(json),
        }
    }
}

/// The fields of a Google service account key that FCM needs.
#[derive(Clone, Deserialize)]
pub struct ServiceAccount {
    /// The Firebase project the key belongs to.
    pub project_id: String,
    /// The service account email, the JWT issuer.
    pub client_email: String,
    /// The PEM encoded RSA private key.
    pub private_key: String,
    /// The key id, sent as the JWT `kid`.
    #[serde(default)]
    pub private_key_id: Option<String>,
    /// The token endpoint named in the key file.
    #[serde(default)]
    pub token_uri: Option<String>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
}

impl fmt::Debug for ServiceAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceAccount")
            .field("project_id", &self.project_id)
            .field("client_email", &self.client_email)
            .field("private_key", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl ServiceAccount {
    /// Parse a service account key.
    ///
    /// # Errors
    ///
    /// [`Error::Credentials`] when the JSON is invalid, is not a `service_account` key or lacks
    /// `project_id`, `client_email` or `private_key`.
    pub fn from_json(json: &str) -> Result<Self> {
        let account: Self = serde_json::from_str(json)
            .map_err(|error| Error::Credentials(format!("not a service account key: {error}")))?;

        if account.kind.as_deref().is_some_and(|kind| kind != "service_account") {
            return Err(Error::Credentials("the key is not of type service_account".to_owned()));
        }

        Ok(account)
    }
}

/// Signs JWT assertions with a service account's RSA key.
struct Signer {
    key: RsaKeyPair,
    email: String,
    key_id: Option<String>,
    audience: String,
}

impl Signer {
    fn new(account: &ServiceAccount) -> Result<Self> {
        let der = pem_to_der(&account.private_key)?;
        let key = RsaKeyPair::from_pkcs8(&der)
            .or_else(|_| RsaKeyPair::from_der(&der))
            .map_err(|error| Error::Credentials(format!("unusable RSA private key: {error}")))?;

        Ok(Self {
            key,
            email: account.client_email.clone(),
            key_id: account.private_key_id.clone().filter(|id| !id.is_empty()),
            audience: account
                .token_uri
                .clone()
                .filter(|uri| !uri.is_empty())
                .unwrap_or_else(|| DEFAULT_TOKEN_URL.to_owned()),
        })
    }

    fn assertion(&self, scope: &str, issued_at: u64) -> Result<String> {
        let mut header = json!({ "alg": "RS256", "typ": "JWT" });

        if let Some(key_id) = &self.key_id {
            header["kid"] = Value::String(key_id.clone());
        }

        let claims = json!({
            "iss": self.email,
            "scope": scope,
            "aud": self.audience,
            "iat": issued_at,
            "exp": issued_at + ASSERTION_LIFETIME,
        });

        let encode = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
        let signing_input = format!("{}.{}", encode(&header), encode(&claims));
        let mut signature = vec![0; self.key.public().modulus_len()];

        self.key
            .sign(
                &RSA_PKCS1_SHA256,
                &SystemRandom::new(),
                signing_input.as_bytes(),
                &mut signature,
            )
            .map_err(|error| Error::Credentials(format!("cannot sign the JWT: {error}")))?;

        Ok(format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(signature)))
    }
}

fn pem_to_der(pem: &str) -> Result<Vec<u8>> {
    let body: String = pem
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("-----"))
        .collect();

    STANDARD
        .decode(body)
        .map_err(|error| Error::Credentials(format!("the private key is not valid PEM: {error}")))
}

struct CachedToken {
    value: String,
    expires_at: SystemTime,
}

/// Fetches access tokens and keeps each until shortly before it expires.
pub(crate) struct TokenSource {
    signer: Signer,
    token_url: String,
    http: reqwest::Client,
    cache: Mutex<Option<CachedToken>>,
}

impl TokenSource {
    pub(crate) fn new(account: &ServiceAccount, token_url: Option<&str>, http: reqwest::Client) -> Result<Self> {
        let signer = Signer::new(account)?;
        let token_url = token_url
            .filter(|url| !url.is_empty())
            .map_or_else(|| signer.audience.clone(), str::to_owned);

        Ok(Self {
            signer,
            token_url,
            http,
            cache: Mutex::new(None),
        })
    }

    /// A valid access token, from the cache or from the token endpoint.
    pub(crate) async fn token(&self) -> Result<String> {
        let mut cache = self.cache.lock().await;

        if let Some(cached) = cache.as_ref()
            && cached.expires_at > SystemTime::now() + EXPIRY_MARGIN
        {
            return Ok(cached.value.clone());
        }

        let fresh = self.fetch().await?;
        let value = fresh.value.clone();

        *cache = Some(fresh);

        Ok(value)
    }

    /// Drop the cached token so the next call fetches a new one.
    pub(crate) async fn forget(&self) {
        *self.cache.lock().await = None;
    }

    async fn fetch(&self) -> Result<CachedToken> {
        let now = SystemTime::now();
        let issued_at = now.duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
        let assertion = self.signer.assertion(SCOPE, issued_at)?;

        let response = self
            .http
            .post(&self.token_url)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .send()
            .await?;
        let status = response.status();
        let body = response.bytes().await?;
        let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);

        if !status.is_success() {
            let error = parsed["error"].as_str().unwrap_or("unknown_error");
            let description = parsed["error_description"].as_str().unwrap_or_default();

            return Err(Error::Auth(
                format!("HTTP {status}: {error} {description}").trim_end().to_owned(),
            ));
        }

        let value = parsed["access_token"]
            .as_str()
            .filter(|token| !token.is_empty())
            .ok_or_else(|| Error::Auth("the token endpoint answered without an access_token".to_owned()))?
            .to_owned();
        let lifetime = parsed["expires_in"].as_u64().unwrap_or(ASSERTION_LIFETIME);

        Ok(CachedToken {
            value,
            expires_at: now + Duration::from_secs(lifetime),
        })
    }
}
