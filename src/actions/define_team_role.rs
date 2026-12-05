//! Defines a per-team role.

use laravel::model::{create, update};
use serde_json::Value;

use crate::data;
use crate::error::TeamsError;
use crate::models::{Team, TeamRole};

/// Defines (or redefines, or restores) a team's own role of `key` (PHP `DefineTeamRoleAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct DefineTeamRole;

impl DefineTeamRole {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// When the write fails.
    pub async fn execute(&self, team: &Team, input: data::DefineTeamRole) -> Result<TeamRole, TeamsError> {
        let permissions = Value::Array(
            input
                .permissions
                .iter()
                .map(|permission| Value::String(permission.key.clone()))
                .collect(),
        );
        let existing = TeamRole::query()
            .filter(TeamRole::team_id.eq(team.id.clone()))
            .filter(TeamRole::key.eq(input.key.clone()))
            .first()
            .await?;
        Ok(match existing {
            Some(mut role) => {
                update!(role {
                    name: input.name.clone(),
                    permissions: Some(permissions),
                    description: input.description.clone(),
                    deleted_at: None,
                })
                .await?;
                role
            }
            None => {
                create!(TeamRole {
                    team_id: team.id.clone(),
                    key: input.key.clone(),
                    name: input.name.clone(),
                    permissions: Some(permissions),
                    description: input.description.clone(),
                })
                .await?
            }
        })
    }
}
