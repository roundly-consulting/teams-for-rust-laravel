//! The API contract: what [`teams()`](crate::teams) resolves, implemented by the
//! [`TeamsManager`](crate::TeamsManager) and its [`TeamsFake`](crate::TeamsFake).

use std::sync::Arc;

use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::{self, ScopedModelReport, TeamKeyReport};
use crate::error::TeamsError;
use crate::models::{Invite, JoinRequest, Member, Team, TeamRole};
use crate::roles::{Permission, PermissionRegistry, Role, RoleProvider};

/// Every operation of the package (the PHP `TeamsManager` and its handles, flattened). Reach it
/// through [`teams()`](crate::teams); the [`TeamHandle`](crate::TeamHandle) (`for_team`) and
/// the cross-team handles group the same calls.
#[async_trait]
pub trait TeamsApi: Send + Sync {
    /// Creates a team.
    async fn create_team(&self, input: data::CreateTeam) -> Result<Team, TeamsError>;

    /// Adds (or revives, or updates) a member.
    async fn add_member(&self, team: &Team, input: data::AddMember) -> Result<Member, TeamsError>;

    /// Removes a member; `false` when they weren't one.
    async fn remove_member(&self, team: &Team, member: &ModelRef) -> Result<bool, TeamsError>;

    /// Changes a member's role.
    async fn change_member_role(&self, team: &Team, member: &ModelRef, role: &str) -> Result<Member, TeamsError>;

    /// Creates an invite.
    async fn create_invite(&self, team: &Team, input: data::CreateInvite) -> Result<Invite, TeamsError>;

    /// Gives an invite of `team` a new code and expiry.
    async fn resend_invite(&self, team: &Team, invite: &Invite) -> Result<Invite, TeamsError>;

    /// Revokes an invite of `team`.
    async fn revoke_invite(&self, team: &Team, invite: &Invite) -> Result<bool, TeamsError>;

    /// Accepts an invite as `member`, with the email they accept with.
    async fn accept_invite(
        &self,
        invite: &Invite,
        member: &ModelRef,
        email: Option<&str>,
    ) -> Result<Member, TeamsError>;

    /// The live invite of `code` (a revoked or consumed one is `None`).
    async fn find_invite(&self, code: &str) -> Result<Option<Invite>, TeamsError>;

    /// Deletes invites that lapsed over a month ago.
    async fn prune_invites(&self) -> Result<u64, TeamsError>;

    /// Asks to join a team.
    async fn request_to_join(&self, team: &Team, input: data::RequestToJoin) -> Result<JoinRequest, TeamsError>;

    /// Approves a join request of `team`.
    async fn approve_join_request(
        &self,
        team: &Team,
        request: &JoinRequest,
        by: &ModelRef,
        role: Option<&str>,
    ) -> Result<Member, TeamsError>;

    /// Denies a join request of `team`.
    async fn deny_join_request(
        &self,
        team: &Team,
        request: &JoinRequest,
        by: &ModelRef,
    ) -> Result<JoinRequest, TeamsError>;

    /// Denies pending join requests whose expiry passed.
    async fn expire_join_requests(&self) -> Result<u64, TeamsError>;

    /// Deletes join requests resolved over `TEAMS_JOIN_REQUESTS_PRUNE_AFTER` ago.
    async fn prune_join_requests(&self) -> Result<u64, TeamsError>;

    /// Defines a team's own role.
    async fn define_team_role(&self, team: &Team, input: data::DefineTeamRole) -> Result<TeamRole, TeamsError>;

    /// Hands a team to a new owner.
    async fn transfer_ownership(&self, team: &Team, owner: &ModelRef) -> Result<Team, TeamsError>;

    /// Moves a team under `parent`, or to the top.
    async fn move_team(&self, team: &Team, parent: Option<&Team>) -> Result<Team, TeamsError>;

    /// The active memberships lapsing within `days` (`TEAMS_MEMBERS_EXPIRING_WITHIN`).
    async fn expiring_members(&self, days: Option<i64>) -> Result<Vec<Member>, TeamsError>;

    /// As [`expiring_members`](Self::expiring_members), announcing each.
    async fn notify_expiring_members(&self, days: Option<i64>) -> Result<Vec<Member>, TeamsError>;

    /// Deletes memberships lapsed over `TEAMS_MEMBERS_PRUNE_AFTER` ago.
    async fn prune_members(&self) -> Result<u64, TeamsError>;

    /// The global role provider (`TEAMS_ROLES_PROVIDER`).
    async fn roles(&self) -> Result<Arc<dyn RoleProvider>, TeamsError>;

    /// Defines (or redefines) a global role.
    async fn register_role(
        &self,
        key: &str,
        name: &str,
        permissions: Vec<Permission>,
        description: &str,
    ) -> Result<Role, TeamsError>;

    /// The permission catalog.
    async fn permissions(&self) -> Result<Arc<PermissionRegistry>, TeamsError>;

    /// The current team; `None` without a context or in multi-team mode.
    async fn current(&self) -> Result<Option<Team>, TeamsError>;

    /// Every team in context, in context order.
    async fn current_many(&self) -> Result<Vec<Team>, TeamsError>;

    /// Sets the current team (`None` clears the context). Unchecked.
    async fn set_current(&self, team: Option<&Team>) -> Result<(), TeamsError>;

    /// Switches to `team` when `user` may act in it.
    async fn switch_to(&self, team: &Team, user: Option<&ModelRef>) -> Result<(), TeamsError>;

    /// Multi-team mode for `user`.
    async fn set_current_many(&self, teams: &[Team], user: Option<&ModelRef>) -> Result<(), TeamsError>;

    /// Checks the context's member again.
    async fn recheck_context(&self) -> Result<(), TeamsError>;

    /// The doctor's scope report.
    async fn scoped_models(&self) -> Result<Vec<ScopedModelReport>, TeamsError>;

    /// The doctor's key-type report.
    async fn team_keys(&self) -> Result<TeamKeyReport, TeamsError>;

    /// Grants a member roles or permissions in a team (permissions bridge).
    #[cfg(feature = "permissions")]
    async fn grant_member(&self, team: &Team, input: data::GrantMemberAuthorization) -> Result<(), TeamsError>;

    /// Removes a member's roles or permissions in a team (permissions bridge).
    #[cfg(feature = "permissions")]
    async fn revoke_member(&self, team: &Team, input: data::RevokeMemberAuthorization) -> Result<(), TeamsError>;
}
