//! The queued-job recheck (`TEAMS_CONTEXT_RECHECK_QUEUED_JOBS`, PHP
//! `RecheckTeamContextAction` + its `ContextHydrated` / `JobProcessing` listeners).
//!
//! A job restores its dispatcher's hidden context, team keys and the member they were checked
//! for included. With the recheck on, that member is checked again against the database as it
//! is now, so a membership removed or lapsed after dispatch is caught:
//!
//! - the [`restore_team_context`](crate::restore_team_context) job middleware checks before
//!   `handle`, fails the job for good (no retry) when the check fails, and otherwise announces
//!   the restored context with [`TeamContextSet`](crate::TeamContextSet) `{restored: true}`;
//! - every scoped read and write checks too, once per context, so a job without the middleware
//!   still fails closed.

use crate::config::TeamsConfig;
use crate::context;
use crate::error::TeamsError;
use crate::key::TeamId;
use crate::models::Team;

/// Checks the context's member again, once per context and context value, when the recheck is
/// on and the context carries a member.
pub(crate) async fn lazily() -> Result<(), TeamsError> {
    if !TeamsConfig::current().recheck_queued_jobs() {
        return Ok(());
    }
    let (Some(actor), Some(keys)) = (context::actor(), context::keys()) else {
        return Ok(());
    };
    let fingerprint: (String, String, Vec<String>) = (
        actor.kind.clone(),
        actor.id.to_string(),
        keys.iter().map(ToString::to_string).collect(),
    );
    laravel::context::once_for(fingerprint, |_| async { now().await }).await
}

/// Checks the context's member again now (PHP `RecheckTeamContextAction::execute`). An
/// unchecked context (no member) or no context passes.
pub(crate) async fn now() -> Result<(), TeamsError> {
    let (Some(actor), Some(keys)) = (context::actor(), context::keys()) else {
        return Ok(());
    };
    let members = crate::host::host_models().await;
    // A member type the provider never registered is a setup error, not a vanished member.
    if !members.is_registered(&actor.kind) {
        return Err(TeamsError::InvalidConfiguration(
            package_toolkit_for_rust_laravel::translation::trans_with(
                // A Rust-only line (`features.json`, no PHP twin): it names the provider call.
                "teams::features.member_not_registered",
                &[("type", &actor.kind)],
            ),
        ));
    }
    if !members.exists(&actor).await? {
        return Err(TeamsError::ContextActorMissing);
    }
    let teams = Team::not_trashed().filter(Team::id.is_in(keys.clone())).get().await?;
    for key in keys {
        let found = teams.iter().find(|team| same(&team.id, &key));
        let accessible = match found {
            Some(team) => team.is_accessible_by(&actor).await?,
            None => false,
        };
        if !accessible {
            return Err(TeamsError::ContextRevoked { team: key.to_string() });
        }
    }
    Ok(())
}

fn same(left: &TeamId, right: &TeamId) -> bool {
    left.to_string() == right.to_string()
}
