//! Sets a multi-team context.

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::set_current_team::announce;
use crate::context;
use crate::error::TeamsError;
use crate::models::Team;

/// Multi-team mode ("all my teams", PHP `SetCurrentTeamsAction`): scoped models read every
/// given team's rows, and a write must name one of them. Each team must be one `user` may act
/// in; all or nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct SetCurrentTeams;

impl SetCurrentTeams {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// [`TeamsError::ContextNoUser`] without a user, [`TeamsError::ContextNotAccessible`] for
    /// the first team the user may not act in; the context is left alone.
    pub async fn execute(&self, teams: &[Team], user: Option<&ModelRef>) -> Result<(), TeamsError> {
        let user = user.ok_or(TeamsError::ContextNoUser)?;
        let mut unique: Vec<Team> = Vec::new();
        for team in teams {
            if !unique.iter().any(|kept| kept.id.to_string() == team.id.to_string()) {
                unique.push(team.clone());
            }
        }
        for team in &unique {
            if !team.is_accessible_by(user).await? {
                return Err(TeamsError::ContextNotAccessible {
                    team: team.id.to_string(),
                });
            }
        }
        let keys: Vec<_> = unique.iter().map(|team| team.id.clone()).collect();
        context::set(&keys, true, Some(user));
        announce(unique, true).await;
        Ok(())
    }
}
