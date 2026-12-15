//! The service provider: config, translations, the API, migrations, commands, listeners, the
//! host's member and team-scoped models, and the permissions bridge.

use std::fmt;
use std::sync::Arc;

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::embed::Embedded;
use laravel::foundation::ServiceProvider;
use package_toolkit_for_rust_laravel::translation;

use crate::NAMESPACE;
use crate::config::TeamsConfig;
use crate::contract::TeamsApi;
use crate::error::TeamsError;
use crate::host::HostModels;
use crate::manager::TeamsManager;
use crate::roles::{InMemoryRoleProvider, PermissionRegistry, RoleProvider};
use crate::scoping::{ScopedModel, ScopedModels, ScopedToTeam};
use crate::traits::HasTeams;

static LANG: Embedded = laravel::embed!("resources/lang");

laravel::db::migrations!(fn migrations = "database/migrations");

type MemberRegistration = Arc<dyn Fn(&HostModels) + Send + Sync>;

/// Registers the package. Name the host's member models (so a queued job's context can be
/// checked again) and its team-scoped models (so `teams:doctor` checks them):
///
/// ```ignore
/// providers.add(
///     TeamsServiceProvider::new()
///         .member::<User>()
///         .scoped::<Project>(),
/// );
/// ```
#[derive(Clone, Default)]
pub struct TeamsServiceProvider {
    members: Vec<MemberRegistration>,
    scoped: Vec<ScopedModel>,
    roles: Option<Arc<dyn RoleProvider>>,
}

impl fmt::Debug for TeamsServiceProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TeamsServiceProvider")
            .field("members", &self.members.len())
            .field("scoped", &self.scoped)
            .field("custom_roles", &self.roles.is_some())
            .finish()
    }
}

impl TeamsServiceProvider {
    /// A provider without host models.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers the member model `M`.
    #[must_use]
    pub fn member<M: HasTeams>(mut self) -> Self {
        self.members.push(Arc::new(HostModels::member::<M>));
        self
    }

    /// Registers the team-scoped model `M` for `teams:doctor`.
    #[must_use]
    pub fn scoped<M: ScopedToTeam>(mut self) -> Self {
        self.scoped.push(ScopedModel::of::<M>());
        self
    }

    /// Keeps the global roles in `roles` instead of the provider `TEAMS_ROLES_PROVIDER` selects
    /// (PHP: rebinding the `RoleProvider` contract). The same as binding
    /// `Arc<dyn RoleProvider>` in the container yourself.
    #[must_use]
    pub fn role_provider(mut self, roles: impl RoleProvider + 'static) -> Self {
        self.roles = Some(Arc::new(roles));
        self
    }
}

impl ServiceProvider for TeamsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        package_toolkit_for_rust_laravel::configure(config, env);
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        translation::register(NAMESPACE, &LANG);
        app.instance_as(Arc::new(TeamsManager) as Arc<dyn TeamsApi>);
        app.instance(InMemoryRoleProvider::default());
        if let Some(roles) = &self.roles {
            app.instance_as(Arc::clone(roles));
        }
        app.instance(PermissionRegistry::default());
        let members = HostModels::default();
        for registration in &self.members {
            registration(&members);
        }
        app.instance(members);
        let scoped = ScopedModels::default();
        for model in &self.scoped {
            scoped.add(model.clone());
        }
        app.instance(scoped);
        app.events()
            .listen(crate::listeners::sync_join_request_status_from_approval);
        app.events().listen_at_dispatch(crate::listeners::flush_roles_on_create);
        app.events().listen_at_dispatch(crate::listeners::flush_roles_on_update);
        app.events().listen_at_dispatch(crate::listeners::flush_roles_on_delete);
        #[cfg(feature = "permissions")]
        {
            app.events().listen(crate::bridge::forget_removed_member_grants);
            app.events().listen(crate::bridge::forget_pruned_member_grants);
            app.events().listen(crate::bridge::forget_revived_member_grants);
        }
        if app.config().section::<TeamsConfig>().run_migrations {
            app.migrations().add(migrations());
        }
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        let config = app.config().section::<TeamsConfig>().clone();
        config.validate().map_err(TeamsError::InvalidConfiguration)?;
        // The recheck looks the context's member up through the registered member models.
        if config.recheck_queued_jobs() && self.members.is_empty() {
            return Err(TeamsError::InvalidConfiguration(translation::trans(
                // A Rust-only line (`features.json`, no PHP twin): it names the provider call.
                "teams::features.recheck_without_member",
            ))
            .into());
        }
        if config.permissions_bridge() {
            boot_bridge().await?;
        }
        Ok(())
    }
}

/// Wires the bridge, or refuses to boot when it can't run (the PHP `PermissionsBridge::boot`).
#[cfg(feature = "permissions")]
async fn boot_bridge() -> Result<(), TeamsError> {
    if let Some(error) = crate::bridge::misconfiguration() {
        return Err(error);
    }
    permissions_for_rust_laravel::permissions()
        .await?
        .resolve_scope_using(Some(crate::bridge::resolver()))
        .await?;
    Ok(())
}

#[cfg(not(feature = "permissions"))]
#[allow(clippy::unused_async)] // Mirrors the feature-on signature.
async fn boot_bridge() -> Result<(), TeamsError> {
    Err(TeamsError::InvalidConfiguration(translation::trans(
        // A Rust-only line (`features.json`, no PHP twin): it names the Cargo feature.
        "teams::features.permissions_feature_off",
    )))
}
