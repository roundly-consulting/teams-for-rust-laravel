//! The permissions bridge (`TEAMS_PERMISSIONS_BRIDGE`, cargo feature `permissions`): a team is a
//! permissions-for-rust-laravel scope, so a member can hold roles and permissions granted *in
//! that team*, counted only while the membership is active (the PHP `Bridges\Permissions`).
//!
//! - [`MemberGrants`] (`teams().for_team(&team).members().grant(&member)`) writes grants in the
//!   team, time-boxed to the membership by default;
//! - [`Team::member_has_role`] / [`Team::member_has_permission`] count them;
//! - a removed, pruned or revived membership loses the grants made in the team, and a deleted
//!   team forgets its scope;
//! - a scope-less gate check inside [`SetTeamContext`](crate::SetTeamContext) is scoped to the
//!   current team (and, with roles inheriting down, the teams above it).

use std::future::IntoFuture;
use std::sync::Arc;

use laravel::event::Event;
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use permissions_for_rust_laravel::{
    Assignment, Holder, HolderGrants, PermissionArg, PermissionsConfig, RoleArg, ScopeResolver, grants,
};

use crate::config::TeamsConfig;
use crate::error::TeamsError;
use crate::events::{MembershipExpired, TeamMemberAdded, TeamMemberDeleted};
use crate::hierarchy;
use crate::key::TeamId;
use crate::models::{Member, Team, host_key};
use crate::settings::owner_ref;

/// Whether the bridge is on.
pub(crate) fn enabled() -> bool {
    TeamsConfig::current().permissions_bridge()
}

/// Refuses to boot with the bridge on while permissions keeps no scoped assignments.
pub(crate) fn misconfiguration() -> Option<TeamsError> {
    if !enabled() {
        return None;
    }
    (!PermissionsConfig::current().assignments_enabled()).then(|| {
        TeamsError::InvalidConfiguration(package_toolkit_for_rust_laravel::translation::trans(
            "teams::errors.permissions_bridge_assignments_off",
        ))
    })
}

fn holder(member: &ModelRef) -> Holder {
    Holder::roles(crate::models::canonical_host(member))
}

fn scope(team: &Team) -> Result<ModelRef, TeamsError> {
    owner_ref(team, "permissions bridge")
}

/// The teams whose grants count for `member` in `team`: `team` (and, with roles inheriting
/// down, every team above it) where the member's membership is active.
pub(crate) async fn scopes_for(team: &Team, member: &ModelRef) -> Result<Vec<ModelRef>, TeamsError> {
    let Ok(member_id) = host_key(member) else {
        return Ok(Vec::new());
    };
    let governing = if TeamsConfig::current().inherit_roles_down() {
        hierarchy::governing(team).await?
    } else {
        vec![team.clone()]
    };
    let keys: Vec<TeamId> = governing.iter().map(|team| team.id.clone()).collect();
    let active: Vec<String> = Member::active(Member::not_trashed())
        .filter(Member::team_id.is_in(keys))
        .filter(Member::member_type.eq(member.kind.clone()))
        .filter(Member::member_id.eq(member_id))
        .get()
        .await?
        .iter()
        .map(|membership| membership.team_id.to_string())
        .collect();
    governing
        .iter()
        .filter(|governed| active.contains(&governed.id.to_string()))
        .map(scope)
        .collect()
}

pub(crate) async fn member_has_role(team: &Team, member: &ModelRef, role: &str) -> Result<bool, TeamsError> {
    if !enabled() {
        return Ok(false);
    }
    let scopes = scopes_for(team, member).await?;
    if scopes.is_empty() {
        return Ok(false);
    }
    Ok(grants(holder(member)).in_scope(scopes).has_role([role]).await?)
}

pub(crate) async fn member_has_permission(
    team: &Team,
    member: &ModelRef,
    permission: &str,
) -> Result<bool, TeamsError> {
    if !enabled() {
        return Ok(false);
    }
    let scopes = scopes_for(team, member).await?;
    if scopes.is_empty() {
        return Ok(false);
    }
    Ok(grants(holder(member))
        .in_scope(scopes)
        .has_permission_to(permission)
        .await?)
}

/// Forgets every grant and role the team's scope holds (the team is being deleted).
pub(crate) async fn forget_team(team: &Team) -> Result<(), TeamsError> {
    if !enabled() || !crate::settings::owns_sibling_rows(team) {
        return Ok(());
    }
    permissions_for_rust_laravel::permissions()
        .await?
        .forget_scope(scope(team)?)
        .await?;
    Ok(())
}

/// Forgets what `membership`'s member was granted in its team.
async fn forget_membership(membership: &Member) -> Result<(), TeamsError> {
    if !enabled() {
        return Ok(());
    }
    let Some(team) = Team::find(membership.team_id.clone()).await? else {
        return Ok(());
    };
    if !crate::settings::owns_sibling_rows(&team) {
        return Ok(());
    }
    grants(holder(&membership.member()))
        .in_scope(scope(&team)?)
        .forget_all_authorization()
        .await?;
    Ok(())
}

/// A removed membership loses its grants in the team.
pub(crate) async fn forget_removed_member_grants(event: Event<TeamMemberDeleted>) -> laravel::Result<()> {
    forget_membership(&event.member)
        .await
        .map_err(TeamsError::into_framework)
}

/// A pruned membership loses its grants in the team.
pub(crate) async fn forget_pruned_member_grants(event: Event<MembershipExpired>) -> laravel::Result<()> {
    forget_membership(&event.member)
        .await
        .map_err(TeamsError::into_framework)
}

/// A revived membership starts without the grants of its previous life (a brand-new one has
/// none: its row was just created).
pub(crate) async fn forget_revived_member_grants(event: Event<TeamMemberAdded>) -> laravel::Result<()> {
    if !event.revived {
        return Ok(());
    }
    forget_membership(&event.member)
        .await
        .map_err(TeamsError::into_framework)
}

/// What a [`MemberGrants`] grant does (the PHP `MemberGrant` enum).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberGrant {
    /// Additively assigns roles.
    AssignRole,
    /// Additively gives permissions.
    GivePermission,
    /// Makes roles the complete set in the team.
    SyncRoles,
    /// Makes permissions the complete set in the team.
    SyncPermissions,
}

impl MemberGrant {
    /// The PHP backing value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AssignRole => "assign-role",
            Self::GivePermission => "give-permission",
            Self::SyncRoles => "sync-roles",
            Self::SyncPermissions => "sync-permissions",
        }
    }
}

/// What a [`MemberGrants`] revoke does (the PHP `MemberRevoke` enum).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberRevoke {
    /// Removes roles.
    RemoveRole,
    /// Revokes permissions.
    RevokePermission,
    /// Forgets everything granted in the team.
    ForgetAll,
}

impl MemberRevoke {
    /// The PHP backing value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RemoveRole => "remove-role",
            Self::RevokePermission => "revoke-permission",
            Self::ForgetAll => "forget-all",
        }
    }
}

/// A grant to a member in a team (the PHP `GrantMemberAuthorizationData`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantMemberAuthorization {
    /// The member.
    pub member: ModelRef,
    /// What it does.
    pub verb: MemberGrant,
    /// The role or permission names.
    pub names: Vec<String>,
    /// When it starts.
    pub from: Option<Timestamp>,
    /// When it ends; the membership's expiry unless given.
    pub until: Option<Timestamp>,
    /// Whether `until` was given (a given `None` means "never").
    pub until_given: bool,
}

/// A revoke from a member in a team (the PHP `RevokeMemberAuthorizationData`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokeMemberAuthorization {
    /// The member.
    pub member: ModelRef,
    /// What it does.
    pub verb: MemberRevoke,
    /// The role or permission names.
    pub names: Vec<String>,
}

/// One member's grants in one team: `teams().for_team(&team).members().grant(&member)`.
#[derive(Clone)]
pub struct MemberGrants {
    team: Team,
    member: ModelRef,
    from: Option<Timestamp>,
    until: Option<Timestamp>,
    until_given: bool,
}

impl std::fmt::Debug for MemberGrants {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MemberGrants")
            .field("team", &self.team.id)
            .field("member", &self.member)
            .finish_non_exhaustive()
    }
}

impl MemberGrants {
    pub(crate) fn new(team: Team, member: ModelRef) -> Self {
        Self {
            team,
            member,
            from: None,
            until: None,
            until_given: false,
        }
    }

    /// Starting at `from`.
    #[must_use]
    pub fn from(mut self, from: Option<Timestamp>) -> Self {
        self.from = from;
        self
    }

    /// Ending at `until` (`None`: never), instead of with the membership.
    #[must_use]
    pub fn until(mut self, until: Option<Timestamp>) -> Self {
        self.until = until;
        self.until_given = true;
        self
    }

    /// Between `from` and `until`.
    #[must_use]
    pub fn between(self, from: Option<Timestamp>, until: Option<Timestamp>) -> Self {
        self.from(from).until(until)
    }

    fn grant(&self, verb: MemberGrant, names: Vec<String>) -> GrantMemberAuthorization {
        GrantMemberAuthorization {
            member: self.member.clone(),
            verb,
            names,
            from: self.from,
            until: self.until,
            until_given: self.until_given,
        }
    }

    fn revoke(&self, verb: MemberRevoke, names: Vec<String>) -> RevokeMemberAuthorization {
        RevokeMemberAuthorization {
            member: self.member.clone(),
            verb,
            names,
        }
    }

    /// Additively assigns roles in the team.
    ///
    /// # Errors
    ///
    /// [`TeamsError::MemberNotFound`] without an unexpired membership, and the permissions
    /// package's errors.
    pub async fn assign_role<S: Into<String>>(&self, roles: impl IntoIterator<Item = S>) -> Result<(), TeamsError> {
        let input = self.grant(MemberGrant::AssignRole, names(roles));
        crate::helper::api().await?.grant_member(&self.team, input).await
    }

    /// Additively gives permissions in the team.
    ///
    /// # Errors
    ///
    /// As [`assign_role`](Self::assign_role).
    pub async fn give_permission_to<S: Into<String>>(
        &self,
        permissions: impl IntoIterator<Item = S>,
    ) -> Result<(), TeamsError> {
        let input = self.grant(MemberGrant::GivePermission, names(permissions));
        crate::helper::api().await?.grant_member(&self.team, input).await
    }

    /// Makes `roles` the member's complete set in the team.
    ///
    /// # Errors
    ///
    /// As [`assign_role`](Self::assign_role).
    pub async fn sync_roles<S: Into<String>>(&self, roles: impl IntoIterator<Item = S>) -> Result<(), TeamsError> {
        let input = self.grant(MemberGrant::SyncRoles, names(roles));
        crate::helper::api().await?.grant_member(&self.team, input).await
    }

    /// Makes `permissions` the member's complete set in the team.
    ///
    /// # Errors
    ///
    /// As [`assign_role`](Self::assign_role).
    pub async fn sync_permissions<S: Into<String>>(
        &self,
        permissions: impl IntoIterator<Item = S>,
    ) -> Result<(), TeamsError> {
        let input = self.grant(MemberGrant::SyncPermissions, names(permissions));
        crate::helper::api().await?.grant_member(&self.team, input).await
    }

    /// Removes roles in the team.
    ///
    /// # Errors
    ///
    /// The permissions package's errors.
    pub async fn remove_role<S: Into<String>>(&self, roles: impl IntoIterator<Item = S>) -> Result<(), TeamsError> {
        let input = self.revoke(MemberRevoke::RemoveRole, names(roles));
        crate::helper::api().await?.revoke_member(&self.team, input).await
    }

    /// Revokes permissions in the team.
    ///
    /// # Errors
    ///
    /// As [`remove_role`](Self::remove_role).
    pub async fn revoke_permission_to<S: Into<String>>(
        &self,
        permissions: impl IntoIterator<Item = S>,
    ) -> Result<(), TeamsError> {
        let input = self.revoke(MemberRevoke::RevokePermission, names(permissions));
        crate::helper::api().await?.revoke_member(&self.team, input).await
    }

    /// Forgets everything granted to the member in the team.
    ///
    /// # Errors
    ///
    /// As [`remove_role`](Self::remove_role).
    pub async fn forget_all_authorization(&self) -> Result<(), TeamsError> {
        let input = self.revoke(MemberRevoke::ForgetAll, Vec::new());
        crate::helper::api().await?.revoke_member(&self.team, input).await
    }

    /// Whether the member holds `role` through a grant in the team (or a team above it).
    ///
    /// # Errors
    ///
    /// The lookups'.
    pub async fn has_role(&self, role: &str) -> Result<bool, TeamsError> {
        member_has_role(&self.team, &self.member, role).await
    }

    /// Whether the member holds `permission` through a grant in the team (or a team above).
    ///
    /// # Errors
    ///
    /// The lookups'.
    pub async fn has_permission_to(&self, permission: &str) -> Result<bool, TeamsError> {
        member_has_permission(&self.team, &self.member, permission).await
    }

    /// The member's assignments in the team.
    ///
    /// # Errors
    ///
    /// The lookup's.
    pub async fn assignments(&self) -> Result<Vec<Assignment>, TeamsError> {
        Ok(grants(holder(&self.member))
            .in_scope(scope(&self.team)?)
            .assignments()
            .await?)
    }
}

fn names<S: Into<String>>(items: impl IntoIterator<Item = S>) -> Vec<String> {
    items.into_iter().map(Into::into).collect()
}

/// Writes a grant: the membership must be unexpired; the grant ends with it unless told
/// otherwise.
pub(crate) async fn grant(team: &Team, input: GrantMemberAuthorization) -> Result<(), TeamsError> {
    let membership = team
        .find_member(&input.member)
        .await?
        .filter(|membership| !membership.is_expired())
        .ok_or_else(|| TeamsError::MemberNotFound {
            team: team.id.to_string(),
        })?;
    let until = if input.until_given {
        input.until
    } else {
        membership.expires_at
    };
    let handle: HolderGrants = grants(holder(&input.member))
        .in_scope(scope(team)?)
        .between(input.from, until);
    match input.verb {
        MemberGrant::AssignRole => handle.assign_role(roles(&input.names)).await?,
        MemberGrant::GivePermission => handle.give_permission_to(permissions(&input.names)).await?,
        MemberGrant::SyncRoles => handle.sync_roles(roles(&input.names)).await?,
        MemberGrant::SyncPermissions => handle.sync_permissions(permissions(&input.names)).await?,
    }
    Ok(())
}

/// Removes a member's grants in a team (PHP `RevokeMemberAuthorizationAction`); no membership
/// needed.
pub(crate) async fn revoke(team: &Team, input: RevokeMemberAuthorization) -> Result<(), TeamsError> {
    let handle = grants(holder(&input.member)).in_scope(scope(team)?);
    match input.verb {
        MemberRevoke::RemoveRole => handle.remove_role(roles(&input.names)).await?,
        MemberRevoke::RevokePermission => handle.revoke_permission_to(permissions(&input.names)).await?,
        MemberRevoke::ForgetAll => handle.forget_all_authorization().await?,
    }
    Ok(())
}

fn roles(names: &[String]) -> Vec<RoleArg> {
    names.iter().map(RoleArg::from).collect()
}

fn permissions(names: &[String]) -> Vec<PermissionArg> {
    names.iter().map(|name| PermissionArg::from(name.as_str())).collect()
}

tokio::task_local! {
    static AMBIENT: Ambient;
}

/// A user's ambient scopes and the team keys of the context they were computed for.
#[derive(Debug, Clone)]
struct Ambient {
    user: ModelRef,
    scopes: Vec<ModelRef>,
    keys: Option<Vec<String>>,
}

fn context_keys() -> Option<Vec<String>> {
    crate::context::keys().map(|keys| keys.iter().map(ToString::to_string).collect())
}

/// Runs `work` with `user`'s ambient permission scopes (the current team's governing teams it
/// is an active member of): a scope-less gate check for `user` inside is scoped to them. The
/// [`SetTeamContext`](crate::SetTeamContext) middleware wraps every request it sets a team for,
/// and [`run_as`](crate::run_as) computes them again for its team. Once the context moves to
/// other teams (a `switch_to` inside), the scopes no longer apply: a scope-less check answers
/// with no ambient scope rather than with the old team's grants.
///
/// # Errors
///
/// When the scopes can't be read.
pub async fn with_ambient_scopes<F: IntoFuture>(user: &ModelRef, work: F) -> Result<F::Output, TeamsError> {
    let scopes = match (enabled(), crate::actions::current_teams().await?.as_slice()) {
        (true, [team]) if !crate::context::is_multiple() => scopes_for(team, user).await?,
        _ => Vec::new(),
    };
    let ambient = Ambient {
        user: user.clone(),
        scopes,
        keys: context_keys(),
    };
    Ok(AMBIENT.scope(ambient, work.into_future()).await)
}

/// `work` with the ambient scopes of the current task's user recomputed for the current
/// context (`run_as` calls it inside its scope); without ambient scopes, `work` as is.
pub(crate) async fn rescoped<F: IntoFuture>(work: F) -> Result<F::Output, TeamsError> {
    match AMBIENT.try_with(|ambient| ambient.user.clone()) {
        Ok(user) => with_ambient_scopes(&user, work).await,
        Err(_) => Ok(work.await),
    }
}

/// The resolver the bridge registers with permissions: the ambient scopes of the user the
/// current task's are for, while the context is still the one they were computed for.
pub(crate) fn resolver() -> ScopeResolver {
    Arc::new(|user: &ModelRef, _ability: &str| {
        AMBIENT
            .try_with(|ambient| {
                (ambient.user == *user && !ambient.scopes.is_empty() && ambient.keys == context_keys())
                    .then(|| ambient.scopes.clone())
            })
            .ok()
            .flatten()
    })
}
