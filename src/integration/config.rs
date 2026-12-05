use std::collections::BTreeMap;
use std::fmt;

use ::laravel::config::{Env, Section};
use ::laravel::time::ExactDuration;

use crate::auth::Credentials;
use crate::client::ClientConfig;

/// Credentials of one named Firebase project.
#[derive(Clone, Default)]
pub struct ProjectSettings {
    /// Project id; defaults to the `project_id` of the key file.
    pub project_id: Option<String>,
    /// Path of the service account JSON file.
    pub credentials: Option<String>,
    /// The service account JSON text. Wins over `credentials`.
    pub credentials_json: Option<String>,
}

impl fmt::Debug for ProjectSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectSettings")
            .field("project_id", &self.project_id)
            .field("credentials", &self.credentials)
            .field(
                "credentials_json",
                &self.credentials_json.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

impl ProjectSettings {
    fn credentials(&self) -> Option<Credentials> {
        let non_empty = |value: &Option<String>| value.clone().filter(|value| !value.is_empty());

        non_empty(&self.credentials_json)
            .map(Credentials::Json)
            .or_else(|| non_empty(&self.credentials).map(|path| Credentials::File(path.into())))
    }
}

/// The `fcm` configuration section, read from the environment.
///
/// The default project uses `FCM_PROJECT_ID`, `FCM_CREDENTIALS` and `FCM_CREDENTIALS_JSON`, with
/// the `FIREBASE_PROJECT` and `FIREBASE_CREDENTIALS` names of `kreait/laravel-firebase` as
/// fallbacks. Named projects are listed in `FCM_PROJECTS` (comma separated) and configured with
/// `FCM_<NAME>_PROJECT_ID`, `FCM_<NAME>_CREDENTIALS` and `FCM_<NAME>_CREDENTIALS_JSON`, where
/// `<NAME>` is the upper-cased name with every non-alphanumeric character turned into `_`.
///
/// Override single fields in `src/app.rs` with `config.section_mut::<FcmConfig>().logging = true`.
#[derive(Clone, Section)]
pub struct FcmConfig {
    /// Firebase project id of the default project.
    #[env("FCM_PROJECT_ID", "FIREBASE_PROJECT")]
    pub project_id: Option<String>,
    /// Path of the service account JSON file of the default project.
    #[env("FCM_CREDENTIALS", "FIREBASE_CREDENTIALS")]
    pub credentials: Option<String>,
    /// Service account JSON text of the default project. Wins over `credentials`.
    #[env("FCM_CREDENTIALS_JSON")]
    pub credentials_json: Option<String>,
    /// Named projects, from `FCM_PROJECTS` and the `FCM_<NAME>_*` variables.
    #[env(with = projects_from_env)]
    pub projects: BTreeMap<String, ProjectSettings>,
    /// API base URL, for proxies and tests.
    #[env("FCM_API_URL", default = "https://fcm.googleapis.com")]
    pub api_url: String,
    /// Token endpoint override; defaults to the `token_uri` of the key file.
    #[env("FCM_TOKEN_URL")]
    pub token_url: Option<String>,
    /// Request timeout.
    #[env("FCM_TIMEOUT", seconds, default = 30)]
    pub timeout: ExactDuration,
    /// Connect timeout.
    #[env("FCM_CONNECT_TIMEOUT", seconds, default = 10)]
    pub connect_timeout: ExactDuration,
    /// How many tokens a multicast sends to at the same time.
    #[env("FCM_MAX_CONCURRENCY", default = 20)]
    pub max_concurrency: usize,
    /// Optional proxy URL.
    #[env("FCM_PROXY")]
    pub proxy: Option<String>,
    /// Emit a debug log line for every sent message.
    #[env("FCM_LOGGING", default = false)]
    pub logging: bool,
}

fn projects_from_env(env: &Env) -> Option<BTreeMap<String, ProjectSettings>> {
    let names: String = env.get("FCM_PROJECTS")?;
    let projects: BTreeMap<String, ProjectSettings> = names
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(|name| {
            let key: String = name
                .chars()
                .map(|character| {
                    if character.is_ascii_alphanumeric() {
                        character.to_ascii_uppercase()
                    } else {
                        '_'
                    }
                })
                .collect();

            (
                name.to_owned(),
                ProjectSettings {
                    project_id: env.get(&format!("FCM_{key}_PROJECT_ID")),
                    credentials: env.get(&format!("FCM_{key}_CREDENTIALS")),
                    credentials_json: env.get(&format!("FCM_{key}_CREDENTIALS_JSON")),
                },
            )
        })
        .collect();

    Some(projects)
}

impl fmt::Debug for FcmConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FcmConfig")
            .field("project_id", &self.project_id)
            .field("credentials", &self.credentials)
            .field(
                "credentials_json",
                &self.credentials_json.as_ref().map(|_| "<redacted>"),
            )
            .field("projects", &self.projects)
            .field("api_url", &self.api_url)
            .finish_non_exhaustive()
    }
}

impl FcmConfig {
    /// The framework-independent settings of the default project.
    #[must_use]
    pub fn client_config(&self) -> ClientConfig {
        self.apply(&ProjectSettings {
            project_id: self.project_id.clone(),
            credentials: self.credentials.clone(),
            credentials_json: self.credentials_json.clone(),
        })
    }

    /// The framework-independent settings of every named project, sharing the HTTP settings.
    #[must_use]
    pub fn named_client_configs(&self) -> BTreeMap<String, ClientConfig> {
        self.projects
            .iter()
            .map(|(name, project)| (name.clone(), self.apply(project)))
            .collect()
    }

    fn apply(&self, project: &ProjectSettings) -> ClientConfig {
        ClientConfig {
            credentials: project.credentials(),
            project_id: project.project_id.clone().filter(|id| !id.is_empty()),
            api_url: self.api_url.clone(),
            token_url: self.token_url.clone().filter(|url| !url.is_empty()),
            timeout: self.timeout.into(),
            connect_timeout: self.connect_timeout.into(),
            max_concurrency: self.max_concurrency,
            proxy: self.proxy.clone().filter(|proxy| !proxy.is_empty()),
            logging: self.logging,
        }
    }
}
