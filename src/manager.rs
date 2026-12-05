//! `FcmManager`: the default Firebase project and any named ones.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use crate::client::{ClientConfig, FcmClient};
use crate::error::{Error, Result};

/// Holds the settings of the default project and of named projects, and builds each
/// [`FcmClient`] the first time it is used.
///
/// Building lazily means an application without FCM credentials still boots; the error appears
/// when something tries to send. A message picks a named project with
/// [`FcmMessage::using_project`](crate::FcmMessage::using_project), the counterpart of the PHP
/// package's `usingClient()`.
pub struct FcmManager {
    default: ClientConfig,
    projects: BTreeMap<String, ClientConfig>,
    clients: Mutex<HashMap<Option<String>, Arc<FcmClient>>>,
}

impl std::fmt::Debug for FcmManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FcmManager")
            .field("default", &self.default)
            .field("projects", &self.projects.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl FcmManager {
    /// A manager with a default project and no named ones.
    #[must_use]
    pub fn new(default: ClientConfig) -> Self {
        Self {
            default,
            projects: BTreeMap::new(),
            clients: Mutex::new(HashMap::new()),
        }
    }

    /// Add a named project.
    #[must_use]
    pub fn with_project(mut self, name: impl Into<String>, config: ClientConfig) -> Self {
        self.projects.insert(name.into(), config);
        self
    }

    /// Add several named projects.
    #[must_use]
    pub fn with_projects(mut self, projects: BTreeMap<String, ClientConfig>) -> Self {
        self.projects.extend(projects);
        self
    }

    /// The names of the configured named projects.
    #[must_use]
    pub fn project_names(&self) -> Vec<&str> {
        self.projects.keys().map(String::as_str).collect()
    }

    /// The client of the default project (`None`) or of a named one.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] for an unknown name or a project without credentials, and the errors of
    /// [`FcmClient::new`].
    pub fn client(&self, project: Option<&str>) -> Result<Arc<FcmClient>> {
        let key = project.map(str::to_owned);
        let mut clients = self.clients.lock().unwrap_or_else(PoisonError::into_inner);

        if let Some(client) = clients.get(&key) {
            return Ok(Arc::clone(client));
        }

        let config = match project {
            None => self.default.clone(),
            Some(name) => self
                .projects
                .get(name)
                .cloned()
                .ok_or_else(|| Error::Config(format!("the FCM project [{name}] is not configured")))?,
        };
        let client = Arc::new(FcmClient::new(config)?);

        clients.insert(key, Arc::clone(&client));

        Ok(client)
    }
}
