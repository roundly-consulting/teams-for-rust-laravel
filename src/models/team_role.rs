//! The `team_role_overrides` row: a per-team role (PHP's `TeamRole`).

use laravel::db::Builder;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde_json::Value;

use crate::key::TeamId;
use crate::models::Team;
use crate::roles::{Role, permission_list};

/// A team's own definition of a role key (`TEAMS_PER_TEAM_ROLES`): it wins over the global
/// definition inside that team. One row per (team, key), trashed rows included.
#[model(table = "team_role_overrides", morph = "team_role")]
pub struct TeamRole {
    /// The key.
    pub id: i64,
    /// The team.
    pub team_id: TeamId,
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

    /// The team (a relationship, loaded on request).
    #[belongs_to]
    pub team: BelongsTo<Team>,
}

crate::models::soft_deletes!(TeamRole);

impl TeamRole {
    /// Overrides not trashed.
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

/// Builds an `editor` override in a new team.
#[factory(TeamRole)]
pub struct TeamRoleFactory;

impl TeamRoleFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<TeamRole> {
        create!(TeamRole {
            team: Team::factory(),
            key: "editor",
            name: "Editor",
            permissions: Some(Value::Array(Vec::new())),
            description: "",
        })
    }

    /// In `team`.
    #[must_use]
    pub fn in_team(self, team: &Team) -> Self {
        let id = team.id.clone();
        self.state(move |role, _| role.team_id(id.clone()))
    }
}
