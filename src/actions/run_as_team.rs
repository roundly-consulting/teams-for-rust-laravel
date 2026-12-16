//! Runs work as a team.

use crate::actions::set_current_team::announce;
use crate::context::{self, ContextSnapshot};
use crate::error::TeamsError;
use crate::models::Team;
use std::future::IntoFuture;

/// Runs `work` as `team`, then announces the context the caller is back in, also when the work
/// fails (PHP `RunAsTeamAction`). Unlike PHP, jobs dispatched inside do not carry `team`: they
/// carry an empty team set and scope to nothing (see [`context`](crate::context)).
///
/// The team is held in a scope of `work`'s own future, never in the request's shared context:
/// futures running beside it keep theirs, and a task spawned inside doesn't inherit it (see
/// [`context`](crate::context) for how both fail closed).
#[derive(Debug, Clone, Copy, Default)]
pub struct RunAsTeam;

impl RunAsTeam {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// With the permissions bridge, when the member's permission scopes for `team` can't be
    /// read (the work doesn't run); the work's own result is returned as is.
    pub fn execute<F: IntoFuture>(&self, team: &Team, work: F) -> impl Future<Output = Result<F::Output, TeamsError>> {
        // Boxed at once, so nesting `run_as` calls doesn't nest whole copies of each other.
        let work = Box::pin(work.into_future());
        let team = team.clone();
        async move {
            let previous_multiple = context::is_multiple();
            let scope = ContextSnapshot {
                keys: Some(vec![team.id.clone()]),
                multiple: false,
                actor: None,
            };
            let output = context::scoped(
                scope,
                Box::pin(async move {
                    announce(vec![team], false).await;
                    rescoped(work).await
                }),
            )
            .await;
            announce(current_teams().await?, previous_multiple).await;
            output
        }
    }
}

/// `work` with the permissions bridge's ambient scopes recomputed for the scope's team.
#[cfg(feature = "permissions")]
async fn rescoped<F: IntoFuture>(work: F) -> Result<F::Output, TeamsError> {
    crate::bridge::rescoped(work).await
}

#[cfg(not(feature = "permissions"))]
async fn rescoped<F: IntoFuture>(work: F) -> Result<F::Output, TeamsError> {
    Ok(work.await)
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
