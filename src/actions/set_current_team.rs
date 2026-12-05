//! Sets (or clears) the current team, unchecked.

use crate::context;
use crate::error::TeamsError;
use crate::events::TeamContextSet;
use crate::models::Team;

/// Makes `team` the current team, or clears the context for `None` (PHP
/// `SetCurrentTeamAction`). UNCHECKED: no membership check, and no member recorded, for system
/// code acting for a team (a webhook, a command, a seeder).
#[derive(Debug, Clone, Copy, Default)]
pub struct SetCurrentTeam;

impl SetCurrentTeam {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// When a [`TeamContextSet`] listener fails.
    pub async fn execute(&self, team: Option<&Team>) -> Result<(), TeamsError> {
        let Some(team) = team else {
            context::clear();
            announce(Vec::new(), false).await;
            return Ok(());
        };
        context::set(std::slice::from_ref(&team.id), false, None);
        announce(vec![team.clone()], false).await;
        Ok(())
    }
}

/// Announces a context change. Outside an application there is no event bus.
pub(crate) async fn announce(teams: Vec<Team>, multiple: bool) {
    announce_restored(teams, multiple, false).await;
}

pub(crate) async fn announce_restored(teams: Vec<Team>, multiple: bool, restored: bool) {
    if laravel::context::Context::current().is_none() {
        return;
    }
    // A listener error is reported, never undoes the switch: the context is already set.
    if let Err(error) = (TeamContextSet {
        teams,
        multiple,
        restored,
    })
    .dispatch()
    .await
    {
        laravel::report(error);
    }
}
