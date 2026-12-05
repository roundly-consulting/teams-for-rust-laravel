//! Grants a member roles or permissions in a team (permissions bridge).

use crate::data;
use crate::error::TeamsError;
use crate::models::Team;

/// Writes a grant in the team's scope (PHP `GrantMemberAuthorizationAction`): the membership
/// must be unexpired, and the grant ends with it unless an end is given.
#[derive(Debug, Clone, Copy, Default)]
pub struct GrantMemberAuthorization;

impl GrantMemberAuthorization {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// [`TeamsError::MemberNotFound`] without an unexpired membership,
    /// [`TeamsError::PermissionsBridgeOff`] with the bridge off, and the permissions package's.
    pub async fn execute(&self, team: &Team, input: data::GrantMemberAuthorization) -> Result<(), TeamsError> {
        if !crate::bridge::enabled() {
            return Err(TeamsError::PermissionsBridgeOff);
        }
        crate::bridge::grant(team, input).await
    }
}
