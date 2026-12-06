//! The entry points: [`teams()`] and the handles.

use std::future::IntoFuture;
use std::sync::Arc;

use laravel::container::Inject;

use crate::contract::TeamsApi;
use crate::error::TeamsError;
use crate::handles::{Invites, JoinRequests, Members, TeamHandle};
use crate::models::Team;

/// The API: the [`TeamsManager`](crate::TeamsManager), or the [`TeamsFake`](crate::TeamsFake)
/// a test swapped in.
///
/// # Errors
///
/// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) outside a running
/// application (never a panic), or the container's error before the provider registered the API.
pub async fn teams() -> Result<Inject<dyn TeamsApi>, TeamsError> {
    Ok(package_toolkit_for_rust_laravel::app::resolve::<dyn TeamsApi>().await?)
}

/// The API as an `Arc`.
pub(crate) async fn api() -> Result<Arc<dyn TeamsApi>, TeamsError> {
    Ok(teams().await?.into())
}

/// One team's members, invites, join requests, roles, settings, contacts, addresses and
/// connections (the PHP `Teams::for($team)`).
#[must_use]
pub fn for_team(team: &Team) -> TeamHandle {
    TeamHandle::new(team.clone())
}

/// Invites across teams: accept, find, prune.
#[must_use]
pub const fn invites() -> Invites {
    Invites
}

/// Memberships across teams: expiring, notify, prune.
#[must_use]
pub const fn members() -> Members {
    Members
}

/// Join requests across teams: expire, prune.
#[must_use]
pub const fn join_requests() -> JoinRequests {
    JoinRequests
}

/// Runs `work` as `team` (see [`TeamsManager::run_as`](crate::TeamsManager::run_as)).
///
/// # Errors
///
/// With the `permissions` feature, when the member's permission scopes can't be read through the
/// permissions bridge (the work then doesn't run); when the outer context's teams can't be read
/// back afterwards. The work's own output comes back as is.
pub fn run_as<F: IntoFuture>(team: &Team, work: F) -> impl Future<Output = Result<F::Output, TeamsError>> {
    crate::TeamsManager.run_as(team, work)
}

/// Runs `work` without a team context; jobs dispatched inside carry none (the Rust form of
/// PHP's `WithoutTeamContext` job marker).
pub fn without_context<F: IntoFuture>(work: F) -> impl Future<Output = F::Output> {
    crate::TeamsManager.without_context(work)
}
