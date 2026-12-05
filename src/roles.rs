//! Roles and permissions: the resolved [`Role`], the [`Permission`] catalog, the global role
//! providers (in code, in the database, cached) and the per-team overrides on top.

use std::sync::{Arc, PoisonError, RwLock};

use laravel::cache;
use laravel::model::update;
use laravel::time::SignedDuration;
use package_toolkit_for_rust_laravel::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::TeamsConfig;
use crate::error::TeamsError;
use crate::key::TeamId;
use crate::models::{RoleDefinition, TeamRole};

/// A permission of the catalog: its key, display name and UI group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permission {
    /// The key (`posts.publish`).
    pub key: String,
    /// The display name.
    pub name: String,
    /// The UI group.
    pub group: String,
}

impl Permission {
    /// A permission with a name and a group.
    pub fn new(key: impl Into<String>, name: impl Into<String>, group: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            group: group.into(),
        }
    }
}

impl From<&str> for Permission {
    fn from(key: &str) -> Self {
        Self::new(key, "", "")
    }
}

impl From<String> for Permission {
    fn from(key: String) -> Self {
        Self::new(key, "", "")
    }
}

/// A resolved role. Built by a role provider: define or change one through
/// `teams().register_role(..)` (or a per-team override), never by changing this copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    /// The key.
    pub key: String,
    /// The display name.
    pub name: String,
    /// The permission keys (`*` grants every permission).
    pub permissions: Vec<String>,
    /// The permissions with their names and groups, as registered.
    pub permission_objects: Vec<Permission>,
    /// The description.
    pub description: String,
}

impl Role {
    /// A role from its permissions.
    pub fn new<P: Into<Permission>>(
        key: &str,
        name: &str,
        permissions: impl IntoIterator<Item = P>,
        description: &str,
    ) -> Self {
        let permission_objects: Vec<Permission> = permissions.into_iter().map(Into::into).collect();
        Self {
            key: key.to_owned(),
            name: name.to_owned(),
            permissions: permission_objects
                .iter()
                .map(|permission| permission.key.clone())
                .collect(),
            permission_objects,
            description: description.to_owned(),
        }
    }

    /// Whether it grants `name` (an empty name never).
    #[must_use]
    pub fn has_permission(&self, name: &str) -> bool {
        !name.is_empty()
            && self
                .permissions
                .iter()
                .any(|permission| permission == "*" || permission == name)
    }

    /// Whether it grants any of `names`.
    #[must_use]
    pub fn has_any_permission(&self, names: &[&str]) -> bool {
        names.iter().any(|name| self.has_permission(name))
    }

    /// Whether it grants all of `names`.
    #[must_use]
    pub fn has_all_permissions(&self, names: &[&str]) -> bool {
        names.iter().all(|name| self.has_permission(name))
    }
}

/// The permission keys of a stored `permissions` JSON list.
pub(crate) fn permission_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect(),
        Some(Value::Object(items)) => items
            .values()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

/// Where the global roles live (the PHP `RoleProvider` contract). Registering a key again
/// replaces its name, permissions and description, whichever provider backs it. Implement it
/// to keep roles elsewhere (an API, a config service) and hand it to
/// [`TeamsServiceProvider::role_provider`](crate::TeamsServiceProvider::role_provider).
#[async_trait]
pub trait RoleProvider: Send + Sync {
    /// Defines a role (an upsert on `key`).
    async fn register(
        &self,
        key: &str,
        name: &str,
        permissions: Vec<Permission>,
        description: &str,
    ) -> Result<Role, TeamsError>;

    /// The role of `key`.
    async fn find(&self, key: &str) -> Result<Option<Role>, TeamsError> {
        Ok(self.all().await?.into_iter().find(|role| role.key == key))
    }

    /// Every role, in definition order.
    async fn all(&self) -> Result<Vec<Role>, TeamsError>;
}

/// Roles defined in code (`TEAMS_ROLES_PROVIDER=array`): fast and version controlled. One per
/// application, registered by the service provider.
#[derive(Debug, Default)]
pub struct InMemoryRoleProvider {
    roles: RwLock<Vec<Role>>,
}

#[async_trait]
impl RoleProvider for InMemoryRoleProvider {
    async fn register(
        &self,
        key: &str,
        name: &str,
        permissions: Vec<Permission>,
        description: &str,
    ) -> Result<Role, TeamsError> {
        let role = Role::new(key, name, permissions, description);
        let mut roles = self.roles.write().unwrap_or_else(PoisonError::into_inner);
        match roles.iter_mut().find(|existing| existing.key == key) {
            Some(existing) => *existing = role.clone(),
            None => roles.push(role.clone()),
        }
        Ok(role)
    }

    async fn all(&self) -> Result<Vec<Role>, TeamsError> {
        Ok(self.roles.read().unwrap_or_else(PoisonError::into_inner).clone())
    }
}

/// Roles stored in `team_roles` (`TEAMS_ROLES_PROVIDER=database`), read live.
#[derive(Debug, Clone, Copy, Default)]
pub struct DatabaseRoleProvider;

#[async_trait]
impl RoleProvider for DatabaseRoleProvider {
    async fn register(
        &self,
        key: &str,
        name: &str,
        permissions: Vec<Permission>,
        description: &str,
    ) -> Result<Role, TeamsError> {
        let keys: Vec<Value> = permissions
            .into_iter()
            .map(|permission| Value::String(permission.key))
            .collect();
        // Trashed rows included: the unique key index covers them, so a deleted definition is
        // restored and redefined rather than re-inserted.
        let existing = RoleDefinition::query()
            .filter(RoleDefinition::key.eq(key.to_owned()))
            .first()
            .await?;
        let definition = match existing {
            Some(mut definition) => {
                update!(definition {
                    name: name.to_owned(),
                    permissions: Some(Value::Array(keys)),
                    description: description.to_owned(),
                    deleted_at: None,
                })
                .await?;
                definition
            }
            None => {
                laravel::model::create!(RoleDefinition {
                    key: key.to_owned(),
                    name: name.to_owned(),
                    permissions: Some(Value::Array(keys)),
                    description: description.to_owned(),
                })
                .await?
            }
        };
        Ok(definition.to_role())
    }

    async fn all(&self) -> Result<Vec<Role>, TeamsError> {
        Ok(RoleDefinition::not_trashed()
            .order_by(RoleDefinition::id)
            .get()
            .await?
            .iter()
            .map(RoleDefinition::to_role)
            .collect())
    }
}

/// The database provider's role map, kept in the cache (`TEAMS_ROLES_CACHE`) under
/// `TEAMS_ROLES_CACHE_KEY` for `TEAMS_ROLES_CACHE_TTL` seconds, and forgotten on every write.
#[derive(Debug, Clone, Copy, Default)]
pub struct CachedRoleProvider;

impl CachedRoleProvider {
    fn store(config: &TeamsConfig) -> Result<cache::Repository, TeamsError> {
        let manager = cache::manager();
        Ok(match config.cache_store() {
            Some(name) => manager.store(&name),
            None => manager.default_store(),
        }?)
    }

    /// Forgets the cached map.
    ///
    /// # Errors
    ///
    /// When the store fails.
    pub async fn flush(&self) -> Result<(), TeamsError> {
        let config = TeamsConfig::current();
        Self::store(&config)?.forget(&config.cache_key()).await?;
        Ok(())
    }
}

#[async_trait]
impl RoleProvider for CachedRoleProvider {
    async fn register(
        &self,
        key: &str,
        name: &str,
        permissions: Vec<Permission>,
        description: &str,
    ) -> Result<Role, TeamsError> {
        let role = DatabaseRoleProvider
            .register(key, name, permissions, description)
            .await?;
        self.flush().await?;
        Ok(role)
    }

    async fn all(&self) -> Result<Vec<Role>, TeamsError> {
        let config = TeamsConfig::current();
        let ttl = SignedDuration::from_secs(config.cache_ttl());
        let roles: Vec<Role> = Self::store(&config)?
            .remember(&config.cache_key(), ttl, async || {
                DatabaseRoleProvider.all().await.map_err(TeamsError::into_framework)
            })
            .await?;
        Ok(roles)
    }
}

/// The permission catalog: permissions are code constants, so there is no database driver.
#[derive(Debug, Default)]
pub struct PermissionRegistry {
    permissions: RwLock<Vec<Permission>>,
}

impl PermissionRegistry {
    /// Registers a permission (an upsert on `key`).
    pub fn register(&self, key: &str, name: &str, group: &str) -> Permission {
        let permission = Permission::new(key, name, group);
        self.put(permission.clone());
        permission
    }

    fn put(&self, permission: Permission) {
        let mut permissions = self.permissions.write().unwrap_or_else(PoisonError::into_inner);
        match permissions.iter_mut().find(|existing| existing.key == permission.key) {
            Some(existing) => *existing = permission,
            None => permissions.push(permission),
        }
    }

    /// Tags permissions with a UI group; an existing registration keeps its name.
    pub fn group<P: Into<Permission>>(&self, group: &str, permissions: impl IntoIterator<Item = P>) {
        for permission in permissions {
            let permission: Permission = permission.into();
            let name = if permission.name.is_empty() {
                self.find(&permission.key)
                    .map_or_else(String::new, |existing| existing.name)
            } else {
                permission.name
            };
            self.put(Permission::new(permission.key, name, group));
        }
    }

    /// The permission of `key`.
    #[must_use]
    pub fn find(&self, key: &str) -> Option<Permission> {
        self.permissions
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|permission| permission.key == key)
            .cloned()
    }

    /// Every registered permission, in registration order.
    #[must_use]
    pub fn all(&self) -> Vec<Permission> {
        self.permissions.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The registered permissions plus every permission the global roles name, for hosts that
    /// declared permissions only on roles.
    ///
    /// # Errors
    ///
    /// When the role store fails.
    pub async fn from_roles(&self) -> Result<Vec<Permission>, TeamsError> {
        let mut harvested = self.all();
        for role in provider().await?.all().await? {
            for permission in role.permission_objects {
                if !harvested.iter().any(|existing| existing.key == permission.key) {
                    harvested.push(permission);
                }
            }
        }
        Ok(harvested)
    }
}

/// The global role provider: a custom one bound as `Arc<dyn RoleProvider>` (see
/// [`TeamsServiceProvider::role_provider`](crate::TeamsServiceProvider::role_provider)), else
/// the one `TEAMS_ROLES_PROVIDER` (and `TEAMS_ROLES_CACHE`) selects.
///
/// # Errors
///
/// When the provider isn't registered.
pub async fn provider() -> Result<Arc<dyn RoleProvider>, TeamsError> {
    if let Ok(custom) = laravel::resolve::<dyn RoleProvider>().await {
        return Ok(custom.into());
    }
    let config = TeamsConfig::current();
    if config.uses_database_roles() {
        return Ok(if config.roles_cached() {
            Arc::new(CachedRoleProvider)
        } else {
            Arc::new(DatabaseRoleProvider)
        });
    }
    let roles: Arc<InMemoryRoleProvider> = laravel::resolve::<InMemoryRoleProvider>().await?.into();
    Ok(roles)
}

/// The permission catalog.
///
/// # Errors
///
/// When the provider isn't registered.
pub async fn permissions() -> Result<Arc<PermissionRegistry>, TeamsError> {
    Ok(laravel::resolve::<PermissionRegistry>().await?.into())
}

/// `key` resolved for `team`: its per-team override (with `TEAMS_PER_TEAM_ROLES`), else the
/// global role.
///
/// # Errors
///
/// When the role store fails.
pub async fn resolve(team: &TeamId, key: &str) -> Result<Option<Role>, TeamsError> {
    if TeamsConfig::current().per_team_roles()
        && let Some(found) = TeamRole::not_trashed()
            .filter(TeamRole::team_id.eq(team.clone()))
            .filter(TeamRole::key.eq(key.to_owned()))
            .first()
            .await?
    {
        return Ok(Some(found.to_role()));
    }
    provider().await?.find(key).await
}

/// The effective roles of `team`: the global ones, with the team's overrides winning on key.
///
/// # Errors
///
/// When the role store fails.
pub async fn for_team(team: &TeamId) -> Result<Vec<Role>, TeamsError> {
    let mut roles = provider().await?.all().await?;
    if !TeamsConfig::current().per_team_roles() {
        return Ok(roles);
    }
    let overrides = TeamRole::not_trashed()
        .filter(TeamRole::team_id.eq(team.clone()))
        .order_by(TeamRole::id)
        .get()
        .await?;
    for row in overrides {
        let role = row.to_role();
        match roles.iter_mut().find(|existing| existing.key == role.key) {
            Some(existing) => *existing = role,
            None => roles.push(role),
        }
    }
    Ok(roles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wildcard_grants_everything_but_the_empty_name() {
        let admin = Role::new("admin", "Admin", ["*"], "");
        assert!(admin.has_permission("posts.delete"));
        assert!(!admin.has_permission(""));
        let editor = Role::new("editor", "Editor", ["posts.edit", "posts.view"], "");
        assert!(editor.has_all_permissions(&["posts.edit", "posts.view"]));
        assert!(editor.has_any_permission(&["nope", "posts.view"]));
        assert!(!editor.has_any_permission(&["nope"]));
    }

    #[test]
    fn the_registry_groups_and_keeps_names() {
        let registry = PermissionRegistry::default();
        registry.register("posts.edit", "Edit posts", "");
        registry.group("Content", ["posts.edit", "posts.view"]);
        assert_eq!(
            registry.all(),
            vec![
                Permission::new("posts.edit", "Edit posts", "Content"),
                Permission::new("posts.view", "", "Content"),
            ]
        );
    }

    #[test]
    fn stored_permission_lists_read_back() {
        assert_eq!(
            permission_list(Some(&serde_json::json!(["a", "b", 3]))),
            vec!["a".to_owned(), "b".to_owned()]
        );
        assert_eq!(permission_list(None), [] as [std::string::String; 0]);
    }
}
