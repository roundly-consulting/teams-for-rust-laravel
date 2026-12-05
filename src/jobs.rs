//! Job middleware for the team context a job restores.

use laravel::queue::{Attempt, Next, middleware};

use crate::config::TeamsConfig;
use crate::context;
use crate::error::TeamsError;

/// Checks a restored team context before the job runs (PHP's `ContextHydrated` /
/// `JobProcessing` listeners). With `TEAMS_CONTEXT_RECHECK_QUEUED_JOBS` on, the member the
/// context was set for is checked again; a failed check clears the context and fails the job for
/// good (a revoked membership doesn't come back on a retry). A restored context is announced
/// with [`TeamContextSet`](crate::events::TeamContextSet) `{restored: true}`.
///
/// ```ignore
/// #[job]
/// impl ExportProjects {
///     fn middleware(&self) -> impl IntoMiddleware {
///         teams_for_rust_laravel::restore_team_context
///     }
///     async fn handle(self) -> laravel::Result<()> { /* scoped reads */ Ok(()) }
/// }
/// ```
#[middleware]
pub async fn restore_team_context(attempt: &Attempt, next: Next) -> laravel::Result<()> {
    if context::has() {
        if TeamsConfig::current().recheck_queued_jobs()
            && let Err(revoked) = crate::recheck::now().await
        {
            context::clear();
            attempt.fail(TeamsError::into_framework(revoked));
            return Ok(());
        }
        let teams = crate::actions::current_teams()
            .await
            .map_err(TeamsError::into_framework)?;
        crate::actions::set_current_team::announce_restored(teams, context::is_multiple(), true).await;
    }
    next.run().await
}

/// Runs the job without the team context it was dispatched with (the job-side form of PHP's
/// `WithoutTeamContext` marker; dispatching inside [`without_context`](crate::without_context)
/// keeps it out of the payload altogether).
#[middleware]
pub async fn clear_team_context(next: Next) -> laravel::Result<()> {
    context::clear();
    next.run().await
}
