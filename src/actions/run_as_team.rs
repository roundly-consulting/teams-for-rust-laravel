//! Runs work as a team.

use crate::actions::set_current_team::announce;
use crate::context::{self, ContextSnapshot, Restore};
use crate::error::TeamsError;
use crate::models::Team;
use std::future::IntoFuture;

/// Runs `work` as `team`, then puts the previous context back, also when the work fails, is
/// cancelled or panics (PHP `RunAsTeamAction`). Jobs dispatched inside carry `team`.
#[derive(Debug, Clone, Copy, Default)]
pub struct RunAsTeam;

impl RunAsTeam {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// [`TeamsError::ContextUnsavedTeam`] never in practice (a loaded team is saved); the
    /// work's own result is returned as is.
    pub async fn execute<F: IntoFuture>(&self, team: &Team, work: F) -> Result<F::Output, TeamsError> {
        let guard = Restore(Some(enter(team).await));
        let output = work.await;
        let previous = guard.now();
        announce(current_teams().await?, previous.multiple).await;
        Ok(output)
    }
}

/// Makes `team` the current team (unchecked, as [`RunAsTeam`] does) and returns the context it
/// replaced, for [`leave_team`]. For integrations whose work can't be one future (the lifecycle
/// bridge enters before a step and leaves after it); prefer [`run_as`](crate::run_as).
pub async fn enter_team(team: &Team) -> ContextSnapshot {
    enter(team).await
}

/// Puts back the context [`enter_team`] replaced, and announces it.
///
/// # Errors
///
/// When the restored teams can't be read for the announcement.
pub async fn leave_team(previous: &ContextSnapshot) -> Result<(), TeamsError> {
    context::restore(previous);
    announce(current_teams().await?, previous.multiple).await;
    Ok(())
}

async fn enter(team: &Team) -> ContextSnapshot {
    let previous = context::snapshot();
    context::set(std::slice::from_ref(&team.id), false, None);
    announce(vec![team.clone()], false).await;
    previous
}

/// The teams in context, in context order.
pub(crate) async fn current_teams() -> Result<Vec<Team>, TeamsError> {
    let Some(keys) = context::keys() else {
        return Ok(Vec::new());
    };
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let found = Team::not_trashed().filter(Team::id.is_in(keys.clone())).get().await?;
    Ok(keys
        .iter()
        .filter_map(|key| {
            found
                .iter()
                .find(|team| team.id.to_string() == key.to_string())
                .cloned()
        })
        .collect())
}
