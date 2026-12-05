//! Membership-based access: roles, permissions and "may act inside" (the PHP `Team` methods).

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::config::TeamsConfig;
use crate::error::TeamsError;
use crate::hierarchy;
use crate::key::TeamId;
use crate::models::{Member, Team, host_key};

/// The keys of the teams whose memberships govern `team`: itself and, with
/// `TEAMS_INHERIT_ROLES_DOWN`, every live team above it.
pub(crate) async fn governing_keys(team: &Team) -> Result<Vec<TeamId>, TeamsError> {
    if TeamsConfig::current().inherit_roles_down() {
        Ok(hierarchy::governing(team)
            .await?
            .into_iter()
            .map(|team| team.id)
            .collect())
    } else {
        Ok(vec![team.id.clone()])
    }
}

/// `member`'s active memberships among `teams`.
async fn active_in(teams: Vec<TeamId>, member: &ModelRef) -> Result<Vec<Member>, TeamsError> {
    // A host key the morph column can't hold matches no membership, as in PHP.
    let Ok(id) = host_key(member) else {
        return Ok(Vec::new());
    };
    Ok(Member::active(Member::not_trashed())
        .filter(Member::team_id.is_in(teams))
        .filter(Member::member_type.eq(member.kind.clone()))
        .filter(Member::member_id.eq(id))
        .order_by(Member::id)
        .get()
        .await?)
}

pub(crate) async fn member_has_role(team: &Team, member: &ModelRef, role: &str) -> Result<bool, TeamsError> {
    let held = active_in(governing_keys(team).await?, member)
        .await?
        .iter()
        .any(|membership| membership.role.as_deref() == Some(role));
    if held {
        return Ok(true);
    }
    bridged_role(team, member, role).await
}

pub(crate) async fn member_has_permission(
    team: &Team,
    member: &ModelRef,
    permission: &str,
) -> Result<bool, TeamsError> {
    for membership in active_in(governing_keys(team).await?, member).await? {
        if membership
            .resolved_role()
            .await?
            .is_some_and(|role| role.has_permission(permission))
        {
            return Ok(true);
        }
    }
    bridged_permission(team, member, permission).await
}

pub(crate) async fn is_accessible_by(team: &Team, user: &ModelRef) -> Result<bool, TeamsError> {
    Ok(!active_in(governing_keys(team).await?, user).await?.is_empty())
}

#[cfg(feature = "permissions")]
async fn bridged_role(team: &Team, member: &ModelRef, role: &str) -> Result<bool, TeamsError> {
    crate::bridge::member_has_role(team, member, role).await
}

#[cfg(not(feature = "permissions"))]
#[allow(clippy::unused_async)] // Mirrors the bridged build's signature.
async fn bridged_role(_team: &Team, _member: &ModelRef, _role: &str) -> Result<bool, TeamsError> {
    Ok(false)
}

#[cfg(feature = "permissions")]
async fn bridged_permission(team: &Team, member: &ModelRef, permission: &str) -> Result<bool, TeamsError> {
    crate::bridge::member_has_permission(team, member, permission).await
}

#[cfg(not(feature = "permissions"))]
#[allow(clippy::unused_async)] // Mirrors the bridged build's signature.
async fn bridged_permission(_team: &Team, _member: &ModelRef, _permission: &str) -> Result<bool, TeamsError> {
    Ok(false)
}
