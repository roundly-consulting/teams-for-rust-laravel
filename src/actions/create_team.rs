//! Creates a team.

use laravel::model::create;

use crate::actions::AddMember;
use crate::config::TeamsConfig;
use crate::data;
use crate::error::TeamsError;
use crate::key::TeamId;
use crate::models::{Team, host_key, meta};

/// Creates a team; an owner is seated with `TEAMS_ROLES_OWNER` (PHP `CreateTeamAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateTeam {
    add_member: AddMember,
}

impl CreateTeam {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// When the owner's key isn't an integer, or a write fails.
    pub async fn execute(&self, input: data::CreateTeam) -> Result<Team, TeamsError> {
        let owner_id = input.owner.as_ref().map(host_key).transpose()?;
        let mut row = create!(Team {
            name: input.name.clone(),
            is_public: input.is_public,
            owner_type: input.owner.as_ref().map(|owner| owner.kind.clone()),
            owner_id: owner_id,
            meta: Some(meta(&input.meta)),
            ..
        });
        if let Some(id) = TeamId::generate() {
            row = row.id(id);
        }
        let team = row.await?;
        if let Some(owner) = input.owner {
            self.add_member
                .execute(&team, data::AddMember::new(owner, TeamsConfig::current().owner_role()))
                .await?;
        }
        Ok(team)
    }
}
