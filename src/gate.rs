//! Team abilities for policies (the PHP `Gate::before` hook, `AbstractTeamPolicy` and
//! `HasTeamPolicies`).
//!
//! Laravel Rust has no global gate hook, so a policy asks here: [`check`] answers every ability
//! under `TEAMS_GATE_PREFIX` (`team.posts.publish` → the member's `posts.publish` permission;
//! `team.<TEAMS_GATE_OWNER_ABILITY>` → ownership) and returns `None` for everything else, so the
//! policy's own methods still decide. A "no" is `None` too: it falls through, never denies.
//!
//! ```ignore
//! #[policy]
//! impl ProjectPolicy {
//!     async fn before(user: &User, ability: &str) -> Option<bool> {
//!         let team = teams_for_rust_laravel::teams().await.ok()?.current().await.ok()??;
//!         teams_for_rust_laravel::gate::check(&ModelRef::of(user), ability, &team).await.ok()?
//!     }
//! }
//! ```

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::config::TeamsConfig;
use crate::error::TeamsError;
use crate::models::Team;

/// The answer for `ability` on `team`: `Some(true)` for a granted ability under the prefix,
/// `None` for anything else (with `TEAMS_GATE_REGISTER` off, always `None`).
///
/// # Errors
///
/// When a lookup fails.
pub async fn check(user: &ModelRef, ability: &str, team: &Team) -> Result<Option<bool>, TeamsError> {
    let config = TeamsConfig::current();
    if !config.gate_registered() {
        return Ok(None);
    }
    let prefix = format!("{}.", config.gate_prefix());
    let Some(permission) = ability.strip_prefix(&prefix) else {
        return Ok(None);
    };
    let granted = if permission == config.gate_owner_ability() {
        team.is_owned_by(user)
    } else {
        team.member_has_permission(user, permission).await?
    };
    Ok(granted.then_some(true))
}

/// A team policy's `before` (PHP `AbstractTeamPolicy::before`): the owner may do everything;
/// anyone else falls through to the policy's methods.
#[must_use]
pub fn before(user: &ModelRef, team: &Team) -> Option<bool> {
    owns(user, team).then_some(true)
}

/// Whether `user` owns `team`.
#[must_use]
pub fn owns(user: &ModelRef, team: &Team) -> bool {
    team.is_owned_by(user)
}

/// Whether `user`'s role in `team` grants `permission`.
///
/// # Errors
///
/// When a lookup fails.
pub async fn allows(user: &ModelRef, team: &Team, permission: &str) -> Result<bool, TeamsError> {
    team.member_has_permission(user, permission).await
}

/// Whether `user` holds `role` in `team` (the PHP `@teamRole` Blade condition).
///
/// # Errors
///
/// When a lookup fails.
pub async fn has_role(user: &ModelRef, team: &Team, role: &str) -> Result<bool, TeamsError> {
    team.member_has_role(user, role).await
}
