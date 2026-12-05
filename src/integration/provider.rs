use ::laravel::config::{Config, Env};
use ::laravel::container::Registrar;
use ::laravel::foundation::ServiceProvider;

use crate::integration::config::FcmConfig;
use crate::manager::FcmManager;

/// Registers the `fcm` config section, the [`FcmManager`] singleton and `fcm:test`.
///
/// ```ignore
/// Application::configure().with_providers(|providers| {
///     providers.add(laravel_fcm::FcmServiceProvider);
/// })
/// ```
///
/// Resolve the manager anywhere with `laravel::resolve::<FcmManager>().await?` or
/// `Inject<FcmManager>`, then call `manager.client(None)` for the default project.
#[derive(Debug, Clone, Copy, Default)]
pub struct FcmServiceProvider;

impl ServiceProvider for FcmServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.singleton(async |app| {
            let settings = app.config().section::<FcmConfig>();

            Ok(FcmManager::new(settings.client_config()).with_projects(settings.named_client_configs()))
        });

        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
