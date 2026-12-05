//! Changes a member's role.

use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TeamsError;
use crate::events::TeamMemberRoleChanged;
use crate::models::{Member, Team};

/// Gives `member` another role (PHP `ChangeMemberRoleAction`); the same role changes nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct ChangeMemberRole;

impl ChangeMemberRole {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// [`TeamsError::MemberNotFound`] when `member` isn't a member.
    pub async fn execute(&self, team: &Team, member: &ModelRef, role: &str) -> Result<Member, TeamsError> {
        let mut membership = team
            .find_member(member)
            .await?
            .ok_or_else(|| TeamsError::MemberNotFound {
                team: team.id.to_string(),
            })?;
        let previous_role = membership.role.clone();
        if previous_role.as_deref() == Some(role) {
            return Ok(membership);
        }
        update!(membership {
            role: Some(role.to_owned())
        })
        .await?;
        TeamMemberRoleChanged {
            member: membership.clone(),
            previous_role,
        }
        .dispatch()
        .await?;
        Ok(membership)
    }
}
