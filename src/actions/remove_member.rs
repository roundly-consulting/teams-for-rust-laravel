//! Removes a member.

use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TeamsError;
use crate::events::TeamMemberDeleted;
use crate::models::{Team, now};

/// Removes `member` from a team (a soft delete: re-adding revives the row). `false` when they
/// weren't a member (PHP `RemoveMemberAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RemoveMember;

impl RemoveMember {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// When the write fails.
    pub async fn execute(&self, team: &Team, member: &ModelRef) -> Result<bool, TeamsError> {
        let Some(mut found) = team.find_member(member).await? else {
            return Ok(false);
        };
        update!(found {
            deleted_at: Some(now())
        })
        .await?;
        TeamMemberDeleted { member: found }.dispatch().await?;
        Ok(true)
    }
}
