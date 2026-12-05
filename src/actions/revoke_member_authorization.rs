//! Removes a member's roles or permissions in a team (permissions bridge).

use crate::data;
use crate::error::TeamsError;
use crate::models::Team;

/// Removes grants from the team's scope (PHP `RevokeMemberAuthorizationAction`); no membership
/// needed, so a former member's leftovers can be cleaned up.
#[derive(Debug, Clone, Copy, Default)]
pub struct RevokeMemberAuthorization;

impl RevokeMemberAuthorization {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// [`TeamsError::PermissionsBridgeOff`] with the bridge off, and the permissions package's.
    pub async fn execute(&self, team: &Team, input: data::RevokeMemberAuthorization) -> Result<(), TeamsError> {
        if !crate::bridge::enabled() {
            return Err(TeamsError::PermissionsBridgeOff);
        }
        crate::bridge::revoke(team, input).await
    }
}
