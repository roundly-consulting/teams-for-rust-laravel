//! Runs work without a team context.

use crate::actions::current_teams;
use crate::actions::set_current_team::announce;
use crate::context::{self, ContextSnapshot};
use std::future::IntoFuture;

/// Runs `work` with the team context suspended, then puts it back, also when the work fails,
/// is cancelled or panics (PHP `RunWithoutTeamContextAction`). Like PHP, a suspended context is
/// announced ([`TeamContextSet`](crate::events::TeamContextSet) with no team) and so is the
/// restored one. Jobs dispatched inside carry no team context (the Rust form of PHP's
/// `WithoutTeamContext` marker): nothing is restored or rechecked when they start, so they must
/// scope every query by the team they receive.
///
/// The suspension is a scope of `work`'s own future, as [`RunAsTeam`](crate::actions::RunAsTeam)'s is.
#[derive(Debug, Clone, Copy, Default)]
pub struct RunWithoutTeamContext;

impl RunWithoutTeamContext {
    /// Runs it.
    pub fn execute<F: IntoFuture>(&self, work: F) -> impl Future<Output = F::Output> {
        let work = Box::pin(work.into_future());
        async move {
            let previous = context::snapshot();
            let suspended = previous.keys.is_some();
            let output = context::scoped(
                ContextSnapshot::default(),
                Box::pin(async move {
                    if suspended {
                        announce(Vec::new(), false).await;
                    }
                    work.await
                }),
            )
            .await;
            if suspended {
                match current_teams().await {
                    Ok(teams) => announce(teams, previous.multiple).await,
                    Err(error) => laravel::report(error.into_framework()),
                }
            }
            output
        }
    }
}
