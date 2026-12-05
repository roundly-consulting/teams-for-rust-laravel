//! Hands a team to a new owner.

use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::AddMember;
use crate::config::TeamsConfig;
use crate::data;
use crate::error::TeamsError;
use crate::events::TeamOwnershipTransferred;
use crate::models::{Team, host_key};
use crate::support::transaction;

/// Makes `owner` the team's owner, seated with `TEAMS_ROLES_OWNER`; the previous owner stays
/// on with `TEAMS_ROLES_ADMIN` (PHP `TransferOwnershipAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct TransferOwnership {
    add_member: AddMember,
}

impl TransferOwnership {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// When the new owner's key isn't an integer, or a write fails.
    pub async fn execute(&self, team: &Team, owner: &ModelRef) -> Result<Team, TeamsError> {
        let config = TeamsConfig::current();
        let owner_id = host_key(owner)?;
        transaction(async || {
            // The locked row, not the caller's copy: a stale copy names the wrong previous
            // owner and could skip the owner write as "unchanged".
            let team = Team::query()
                .filter(Team::id.eq(team.id.clone()))
                .lock_for_update()
                .first()
                .await?
                .unwrap_or_else(|| team.clone());
            let team = &team;
            let previous = team.owner();
            self.add_member
                .execute(team, data::AddMember::new(owner.clone(), config.owner_role()))
                .await?;
            if let Some(previous) = &previous
                && !team.is_owned_by(owner)
            {
                self.add_member
                    .execute(team, data::AddMember::new(previous.clone(), config.admin_role()))
                    .await?;
            }
            let mut team = team.clone();
            update!(team {
                owner_type: Some(owner.kind.clone()),
                owner_id: Some(owner_id),
            })
            .await?;
            TeamOwnershipTransferred {
                team: team.clone(),
                previous_owner: previous,
                new_owner: owner.clone(),
            }
            .dispatch()
            .await?;
            Ok(team)
        })
        .await
    }
}
