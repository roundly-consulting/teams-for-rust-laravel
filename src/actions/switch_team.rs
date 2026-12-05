//! Switches to a team the user may act in.

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::set_current_team::announce;
use crate::context;
use crate::error::TeamsError;
use crate::models::Team;

/// The CHECKED set-current (PHP `SwitchTeamAction`): `team` becomes the current team only when
/// `user` may act in it (an active membership, or one on a team above with roles inheriting
/// down); the context records `user` for the queued-job recheck.
#[derive(Debug, Clone, Copy, Default)]
pub struct SwitchTeam;

impl SwitchTeam {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// [`TeamsError::ContextSwitchNoUser`] without a user, [`TeamsError::ContextNotAccessible`]
    /// when the user may not act in the team; the context is left alone.
    pub async fn execute(&self, team: &Team, user: Option<&ModelRef>) -> Result<(), TeamsError> {
        let user = user.ok_or(TeamsError::ContextSwitchNoUser)?;
        if !team.is_accessible_by(user).await? {
            return Err(TeamsError::ContextNotAccessible {
                team: team.id.to_string(),
            });
        }
        context::set(std::slice::from_ref(&team.id), false, Some(user));
        announce(vec![team.clone()], false).await;
        Ok(())
    }
}
