//! The `team_roles` row: a global role of the database provider (PHP's `RoleDefinition`).

use laravel::db::Builder;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde_json::Value;

use crate::roles::{Role, permission_list};

/// A role stored for `TEAMS_ROLES_PROVIDER=database`. One row per key, trashed rows included.
#[model(table = "team_roles", morph = "team_role_definition")]
pub struct RoleDefinition {
    /// The key.
    pub id: i64,
    /// The role key.
    pub key: String,
    /// The display name.
    pub name: String,
    /// The permission keys.
    pub permissions: Option<Value>,
    /// The description.
    #[default]
    pub description: String,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it was last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was trashed.
    pub deleted_at: Option<Timestamp>,
}

crate::models::soft_deletes!(RoleDefinition);

impl RoleDefinition {
    /// Definitions not trashed.
    pub fn not_trashed() -> Builder<Self> {
        Self::query().filter(Self::deleted_at.is_null())
    }

    /// As a resolved role.
    #[must_use]
    pub fn to_role(&self) -> Role {
        Role::new(
            &self.key,
            &self.name,
            permission_list(self.permissions.as_ref()),
            &self.description,
        )
    }
}

/// Builds a `member` role without permissions.
#[factory(RoleDefinition)]
pub struct RoleDefinitionFactory;

impl RoleDefinitionFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<RoleDefinition> {
        let key = format!("role-{}", fake.unique().number(1..=1_000_000_i64));
        create!(RoleDefinition {
            key: key,
            name: "Role",
            permissions: Some(Value::Array(Vec::new())),
            description: "",
        })
    }
}
