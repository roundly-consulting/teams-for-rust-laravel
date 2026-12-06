//! A recording test double for the API (the PHP `TeamsFake`): every write runs for real through
//! the [`TeamsManager`] and is recorded, so a test can assert what happened.

use std::sync::{Arc, Mutex};

use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::contract::TeamsApi;
use crate::data::{self, ScopedModelReport, TeamKeyReport};
use crate::enums::TeamOperation;
use crate::error::TeamsError;
use crate::key::TeamId;
use crate::manager::TeamsManager;
use crate::models::{Invite, JoinRequest, Member, Team, TeamRole};
use crate::roles::{Permission, PermissionRegistry, Role, RoleProvider};

/// What a recorded operation was about (the PHP `RecordedTeamOperation` context).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct OperationContext {
    /// The team.
    pub team: Option<TeamId>,
    /// The member, requester or acceptor.
    pub member: Option<ModelRef>,
    /// The role.
    pub role: Option<String>,
    /// The team's name (create).
    pub name: Option<String>,
    /// The owner (create, transfer).
    pub owner: Option<ModelRef>,
    /// The email (invite, accept).
    pub email: Option<String>,
    /// The invite.
    pub invite: Option<i64>,
    /// The join request.
    pub request: Option<i64>,
    /// Who responded to a join request.
    pub by: Option<ModelRef>,
    /// The new parent (move).
    pub parent: Option<TeamId>,
    /// The role key (define).
    pub key: Option<String>,
    /// The role or permission names (bridge grants).
    pub names: Vec<String>,
    /// The days window (expiring).
    pub days: Option<i64>,
}

/// One recorded call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedTeamOperation {
    /// What ran.
    pub operation: TeamOperation,
    /// What it was about.
    pub context: OperationContext,
}

/// The recording fake: swap it in with
/// `app.swap_as(fake.clone() as Arc<dyn TeamsApi>)`.
///
/// ```ignore
/// let fake = Arc::new(TeamsFake::default());
/// app.swap_as(fake.clone() as Arc<dyn TeamsApi>);
/// teams_for_rust_laravel::for_team(&team).members().add(&user, "member").await?;
/// fake.assert_member_added(&team, &user, Some("member"));
/// ```
#[derive(Debug, Default)]
pub struct TeamsFake {
    inner: TeamsManager,
    recorded: Mutex<Vec<RecordedTeamOperation>>,
}

impl TeamsFake {
    /// A fresh fake.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn record<T>(
        &self,
        operation: TeamOperation,
        context: OperationContext,
        result: Result<T, TeamsError>,
    ) -> Result<T, TeamsError> {
        if result.is_ok()
            && let Ok(mut recorded) = self.recorded.lock()
        {
            recorded.push(RecordedTeamOperation { operation, context });
        }
        result
    }

    /// Every recorded operation, or only those of `operation`, in call order.
    #[must_use]
    pub fn recorded(&self, operation: Option<TeamOperation>) -> Vec<RecordedTeamOperation> {
        self.recorded.lock().map_or_else(
            |_| Vec::new(),
            |recorded| {
                recorded
                    .iter()
                    .filter(|op| operation.is_none_or(|wanted| op.operation == wanted))
                    .cloned()
                    .collect()
            },
        )
    }

    fn matching(&self, operation: TeamOperation, filter: impl Fn(&OperationContext) -> bool) -> usize {
        self.recorded(Some(operation))
            .iter()
            .filter(|op| filter(&op.context))
            .count()
    }

    #[track_caller]
    fn assert_recorded(&self, operation: TeamOperation, filter: impl Fn(&OperationContext) -> bool, message: &str) {
        assert!(self.matching(operation, filter) > 0, "{message}");
    }

    #[track_caller]
    fn assert_none(&self, operations: &[TeamOperation], message: &str) {
        let count = self
            .recorded(None)
            .iter()
            .filter(|op| operations.contains(&op.operation))
            .count();
        assert_eq!(count, 0, "{}", message.replace("%d", &count.to_string()));
    }

    /// Asserts nothing was recorded.
    ///
    /// # Panics
    ///
    /// When something was.
    #[track_caller]
    pub fn assert_nothing_recorded(&self) {
        let count = self.recorded(None).len();
        assert_eq!(count, 0, "Expected no team operations, but {count} were recorded.");
    }

    /// Asserts a team (named `name`) was created.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_team_created(&self, name: Option<&str>) {
        let message = name.map_or_else(
            || "Expected a team to be created, but none were.".to_owned(),
            |name| format!("Expected a team named [{name}] to be created."),
        );
        self.assert_recorded(
            TeamOperation::CreateTeam,
            |op| name.is_none_or(|name| op.name.as_deref() == Some(name)),
            &message,
        );
    }

    /// Asserts no team was created.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_created(&self) {
        self.assert_none(
            &[TeamOperation::CreateTeam],
            "Expected no teams to be created, but %d were.",
        );
    }

    /// Asserts `team` changed hands (to `to`).
    ///
    /// # Panics
    ///
    /// When it didn't.
    #[track_caller]
    pub fn assert_ownership_transferred(&self, team: &Team, to: Option<&ModelRef>) {
        let message = format!(
            "Expected the team ownership to be transferred{}",
            if to.is_none() { "." } else { " to the given model." }
        );
        self.assert_recorded(
            TeamOperation::TransferOwnership,
            |op| is_team(op, team) && to.is_none_or(|to| op.owner.as_ref() == Some(to)),
            &message,
        );
    }

    /// Asserts no ownership changed.
    ///
    /// # Panics
    ///
    /// When one did.
    #[track_caller]
    pub fn assert_nothing_transferred(&self) {
        self.assert_none(
            &[TeamOperation::TransferOwnership],
            "Expected no ownership transfer, but %d were recorded.",
        );
    }

    /// Asserts `member` was added to `team` (as `role`).
    ///
    /// # Panics
    ///
    /// When they weren't.
    #[track_caller]
    pub fn assert_member_added(&self, team: &Team, member: &ModelRef, role: Option<&str>) {
        let message = format!(
            "Expected the model to be added to the team{}",
            role.map_or_else(|| ".".to_owned(), |role| format!(" as [{role}]."))
        );
        self.assert_recorded(TeamOperation::AddMember, member_op(team, member, role), &message);
    }

    /// Asserts `member` wasn't added to `team`.
    ///
    /// # Panics
    ///
    /// When they were.
    #[track_caller]
    pub fn assert_member_not_added(&self, team: &Team, member: &ModelRef) {
        assert_eq!(
            self.matching(TeamOperation::AddMember, member_op(team, member, None)),
            0,
            "Expected the model not to be added to the team, but it was."
        );
    }

    /// Asserts nobody was added.
    ///
    /// # Panics
    ///
    /// When somebody was.
    #[track_caller]
    pub fn assert_nothing_added(&self) {
        self.assert_none(
            &[TeamOperation::AddMember],
            "Expected no members to be added, but %d were.",
        );
    }

    /// Asserts `member` was removed from `team`.
    ///
    /// # Panics
    ///
    /// When they weren't.
    #[track_caller]
    pub fn assert_member_removed(&self, team: &Team, member: &ModelRef) {
        self.assert_recorded(
            TeamOperation::RemoveMember,
            member_op(team, member, None),
            "Expected the model to be removed from the team, but it was not.",
        );
    }

    /// Asserts nobody was removed.
    ///
    /// # Panics
    ///
    /// When somebody was.
    #[track_caller]
    pub fn assert_nothing_removed(&self) {
        self.assert_none(
            &[TeamOperation::RemoveMember],
            "Expected no members to be removed, but %d were.",
        );
    }

    /// Asserts `member`'s role in `team` changed (to `role`).
    ///
    /// # Panics
    ///
    /// When it didn't.
    #[track_caller]
    pub fn assert_role_changed(&self, team: &Team, member: &ModelRef, role: Option<&str>) {
        let message = format!(
            "Expected the member's role to be changed{}",
            role.map_or_else(|| ".".to_owned(), |role| format!(" to [{role}]."))
        );
        self.assert_recorded(TeamOperation::ChangeRole, member_op(team, member, role), &message);
    }

    /// Asserts no role changed.
    ///
    /// # Panics
    ///
    /// When one did.
    #[track_caller]
    pub fn assert_no_role_changed(&self) {
        self.assert_none(
            &[TeamOperation::ChangeRole],
            "Expected no role changes, but %d were recorded.",
        );
    }

    /// Asserts expiring memberships were announced.
    ///
    /// # Panics
    ///
    /// When they weren't.
    #[track_caller]
    pub fn assert_expiring_members_notified(&self) {
        self.assert_recorded(
            TeamOperation::NotifyExpiringMembers,
            |_| true,
            "Expected expiring memberships to be notified, but they were not.",
        );
    }

    /// Asserts no expiring memberships were announced.
    ///
    /// # Panics
    ///
    /// When some were.
    #[track_caller]
    pub fn assert_nothing_notified(&self) {
        self.assert_none(
            &[TeamOperation::NotifyExpiringMembers],
            "Expected no expiry notifications, but %d runs were recorded.",
        );
    }

    /// Asserts an invite was created for `team` (addressed to `email`).
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_invite_created(&self, team: &Team, email: Option<&str>) {
        let message = format!(
            "Expected an invite to be created for the team{}",
            email.map_or_else(|| ".".to_owned(), |email| format!(" addressed to [{email}]."))
        );
        self.assert_recorded(
            TeamOperation::CreateInvite,
            |op| is_team(op, team) && email.is_none_or(|email| op.email.as_deref() == Some(email)),
            &message,
        );
    }

    /// Asserts no invite was created.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_invited(&self) {
        self.assert_none(
            &[TeamOperation::CreateInvite],
            "Expected no invites to be created, but %d were.",
        );
    }

    /// Asserts `invite` was resent.
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_invite_resent(&self, invite: &Invite) {
        self.assert_recorded(
            TeamOperation::ResendInvite,
            |op| op.invite == Some(invite.id),
            "Expected the invite to be resent, but it was not.",
        );
    }

    /// Asserts no invite was resent.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_resent(&self) {
        self.assert_none(
            &[TeamOperation::ResendInvite],
            "Expected no invites to be resent, but %d were.",
        );
    }

    /// Asserts `invite` was revoked.
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_invite_revoked(&self, invite: &Invite) {
        self.assert_recorded(
            TeamOperation::RevokeInvite,
            |op| op.invite == Some(invite.id),
            "Expected the invite to be revoked, but it was not.",
        );
    }

    /// Asserts no invite was revoked.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_revoked(&self) {
        self.assert_none(
            &[TeamOperation::RevokeInvite],
            "Expected no invites to be revoked, but %d were.",
        );
    }

    /// Asserts an invite (`invite`) was accepted (by `by`).
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_invite_accepted(&self, invite: Option<&Invite>, by: Option<&ModelRef>) {
        self.assert_recorded(
            TeamOperation::AcceptInvite,
            |op| {
                invite.is_none_or(|invite| op.invite == Some(invite.id))
                    && by.is_none_or(|by| op.member.as_ref() == Some(by))
            },
            "Expected the invite to be accepted, but it was not.",
        );
    }

    /// Asserts no invite was accepted.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_accepted(&self) {
        self.assert_none(
            &[TeamOperation::AcceptInvite],
            "Expected no invites to be accepted, but %d were.",
        );
    }

    /// Asserts someone (`requester`) asked to join `team`.
    ///
    /// # Panics
    ///
    /// When nobody did.
    #[track_caller]
    pub fn assert_join_requested(&self, team: &Team, requester: Option<&ModelRef>) {
        self.assert_recorded(
            TeamOperation::RequestToJoin,
            |op| is_team(op, team) && requester.is_none_or(|requester| op.member.as_ref() == Some(requester)),
            "Expected a request to join the team, but none was recorded.",
        );
    }

    /// Asserts nobody asked to join.
    ///
    /// # Panics
    ///
    /// When somebody did.
    #[track_caller]
    pub fn assert_nothing_requested(&self) {
        self.assert_none(
            &[TeamOperation::RequestToJoin],
            "Expected no join requests, but %d were recorded.",
        );
    }

    /// Asserts `request` was approved (by `by`).
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_join_request_approved(&self, request: &JoinRequest, by: Option<&ModelRef>) {
        self.assert_recorded(
            TeamOperation::ApproveJoinRequest,
            response_op(request, by),
            "Expected the join request to be approved, but it was not.",
        );
    }

    /// Asserts no request was approved.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_approved(&self) {
        self.assert_none(
            &[TeamOperation::ApproveJoinRequest],
            "Expected no join requests to be approved, but %d were.",
        );
    }

    /// Asserts `request` was denied (by `by`).
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_join_request_denied(&self, request: &JoinRequest, by: Option<&ModelRef>) {
        self.assert_recorded(
            TeamOperation::DenyJoinRequest,
            response_op(request, by),
            "Expected the join request to be denied, but it was not.",
        );
    }

    /// Asserts no request was denied.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_denied(&self) {
        self.assert_none(
            &[TeamOperation::DenyJoinRequest],
            "Expected no join requests to be denied, but %d were.",
        );
    }

    /// Asserts `team` defined a role (under `key`).
    ///
    /// # Panics
    ///
    /// When it didn't.
    #[track_caller]
    pub fn assert_role_defined(&self, team: &Team, key: Option<&str>) {
        let message = format!(
            "Expected a role to be defined for the team{}",
            key.map_or_else(|| ".".to_owned(), |key| format!(" under [{key}]."))
        );
        self.assert_recorded(
            TeamOperation::DefineRole,
            |op| is_team(op, team) && key.is_none_or(|key| op.key.as_deref() == Some(key)),
            &message,
        );
    }

    /// Asserts no per-team role was defined.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_defined(&self) {
        self.assert_none(
            &[TeamOperation::DefineRole],
            "Expected no per-team roles to be defined, but %d were.",
        );
    }

    /// Asserts `team` moved (under `under`).
    ///
    /// # Panics
    ///
    /// When it didn't.
    #[track_caller]
    pub fn assert_team_moved(&self, team: &Team, under: Option<&Team>) {
        let message = format!(
            "Expected the team to be moved{}, but it was not.",
            if under.is_none() { "" } else { " under the given parent" }
        );
        self.assert_recorded(
            TeamOperation::MoveTeam,
            |op| is_team(op, team) && under.is_none_or(|under| op.parent.as_ref() == Some(&under.id)),
            &message,
        );
    }

    /// Asserts no team moved.
    ///
    /// # Panics
    ///
    /// When one did.
    #[track_caller]
    pub fn assert_nothing_moved(&self) {
        self.assert_none(&[TeamOperation::MoveTeam], "Expected no team to be moved, but %d were.");
    }

    /// Asserts `member` was granted (`name`) in `team` through the permissions bridge.
    ///
    /// # Panics
    ///
    /// When they weren't.
    #[track_caller]
    pub fn assert_member_granted(&self, team: &Team, member: &ModelRef, name: Option<&str>) {
        let message = format!(
            "Expected the member to be granted {} in the team, but it was not.",
            name.map_or_else(|| "roles or permissions".to_owned(), |name| format!("[{name}]"))
        );
        self.assert_recorded(
            TeamOperation::GrantMemberAuthorization,
            grant_op(team, member, name),
            &message,
        );
    }

    /// Asserts no bridge grant was made.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_granted(&self) {
        self.assert_none(
            &[TeamOperation::GrantMemberAuthorization],
            "Expected no member grants, but %d were recorded.",
        );
    }

    /// Asserts `member`'s grants (`name`) in `team` were removed.
    ///
    /// # Panics
    ///
    /// When they weren't.
    #[track_caller]
    pub fn assert_member_grant_revoked(&self, team: &Team, member: &ModelRef, name: Option<&str>) {
        let message = format!(
            "Expected the member's {} in the team to be removed, but they were not.",
            name.map_or_else(|| "roles or permissions".to_owned(), |name| format!("[{name}]"))
        );
        self.assert_recorded(
            TeamOperation::RevokeMemberAuthorization,
            grant_op(team, member, name),
            &message,
        );
    }

    /// Asserts no bridge grant was removed.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_no_grant_revoked(&self) {
        self.assert_none(
            &[TeamOperation::RevokeMemberAuthorization],
            "Expected no member grants to be removed, but %d were recorded.",
        );
    }

    /// Asserts invites were pruned.
    ///
    /// # Panics
    ///
    /// When they weren't.
    #[track_caller]
    pub fn assert_invites_pruned(&self) {
        self.assert_recorded(
            TeamOperation::PruneInvites,
            |_| true,
            "Expected invites to be pruned, but they were not.",
        );
    }

    /// Asserts memberships were pruned.
    ///
    /// # Panics
    ///
    /// When they weren't.
    #[track_caller]
    pub fn assert_members_pruned(&self) {
        self.assert_recorded(
            TeamOperation::PruneMembers,
            |_| true,
            "Expected memberships to be pruned, but they were not.",
        );
    }

    /// Asserts join requests were expired.
    ///
    /// # Panics
    ///
    /// When they weren't.
    #[track_caller]
    pub fn assert_join_requests_expired(&self) {
        self.assert_recorded(
            TeamOperation::ExpireJoinRequests,
            |_| true,
            "Expected join requests to be expired, but they were not.",
        );
    }

    /// Asserts no invite prune, member prune or join-request expiry ran.
    ///
    /// # Panics
    ///
    /// When one did.
    #[track_caller]
    pub fn assert_nothing_pruned(&self) {
        self.assert_none(
            &[
                TeamOperation::PruneInvites,
                TeamOperation::PruneMembers,
                TeamOperation::ExpireJoinRequests,
            ],
            "Expected no pruning, but %d runs were recorded.",
        );
    }
}

fn is_team(op: &OperationContext, team: &Team) -> bool {
    op.team.as_ref() == Some(&team.id)
}

fn member_op<'a>(
    team: &'a Team,
    member: &'a ModelRef,
    role: Option<&'a str>,
) -> impl Fn(&OperationContext) -> bool + 'a {
    move |op| {
        is_team(op, team)
            && op.member.as_ref().is_some_and(|recorded| same(recorded, member))
            && role.is_none_or(|role| op.role.as_deref() == Some(role))
    }
}

fn grant_op<'a>(
    team: &'a Team,
    member: &'a ModelRef,
    name: Option<&'a str>,
) -> impl Fn(&OperationContext) -> bool + 'a {
    move |op| {
        is_team(op, team)
            && op.member.as_ref().is_some_and(|recorded| same(recorded, member))
            && name.is_none_or(|name| op.names.iter().any(|recorded| recorded == name))
    }
}

fn response_op<'a>(request: &'a JoinRequest, by: Option<&'a ModelRef>) -> impl Fn(&OperationContext) -> bool + 'a {
    move |op| {
        op.request == Some(request.id) && by.is_none_or(|by| op.by.as_ref().is_some_and(|recorded| same(recorded, by)))
    }
}

/// The same host model: same type, same key (`"5"` is `5`; `"05"` is neither).
fn same(left: &ModelRef, right: &ModelRef) -> bool {
    left.kind == right.kind
        && match (crate::models::host_key(left), crate::models::host_key(right)) {
            (Ok(left), Ok(right)) => left == right,
            _ => left.id == right.id,
        }
}

fn on(team: &Team) -> OperationContext {
    OperationContext {
        team: Some(team.id.clone()),
        ..OperationContext::default()
    }
}

#[async_trait]
impl TeamsApi for TeamsFake {
    async fn create_team(&self, input: data::CreateTeam) -> Result<Team, TeamsError> {
        let context = OperationContext {
            name: Some(input.name.clone()),
            owner: input.owner.clone(),
            ..OperationContext::default()
        };
        let result = self.inner.create_team(input).await;
        let context = OperationContext {
            team: result.as_ref().ok().map(|team| team.id.clone()),
            ..context
        };
        self.record(TeamOperation::CreateTeam, context, result)
    }

    async fn add_member(&self, team: &Team, input: data::AddMember) -> Result<Member, TeamsError> {
        let context = OperationContext {
            member: Some(input.member.clone()),
            role: Some(input.role.clone()),
            ..on(team)
        };
        let result = self.inner.add_member(team, input).await;
        self.record(TeamOperation::AddMember, context, result)
    }

    async fn remove_member(&self, team: &Team, member: &ModelRef) -> Result<bool, TeamsError> {
        let context = OperationContext {
            member: Some(member.clone()),
            ..on(team)
        };
        let result = self.inner.remove_member(team, member).await;
        self.record(TeamOperation::RemoveMember, context, result)
    }

    async fn change_member_role(&self, team: &Team, member: &ModelRef, role: &str) -> Result<Member, TeamsError> {
        let context = OperationContext {
            member: Some(member.clone()),
            role: Some(role.to_owned()),
            ..on(team)
        };
        let result = self.inner.change_member_role(team, member, role).await;
        self.record(TeamOperation::ChangeRole, context, result)
    }

    async fn create_invite(&self, team: &Team, input: data::CreateInvite) -> Result<Invite, TeamsError> {
        let context = OperationContext {
            role: Some(input.role.clone()),
            email: input.email.clone(),
            member: input.invited_by.clone(),
            ..on(team)
        };
        let result = self.inner.create_invite(team, input).await;
        let context = OperationContext {
            invite: result.as_ref().ok().map(|invite| invite.id),
            ..context
        };
        self.record(TeamOperation::CreateInvite, context, result)
    }

    async fn resend_invite(&self, team: &Team, invite: &Invite) -> Result<Invite, TeamsError> {
        let context = OperationContext {
            invite: Some(invite.id),
            ..on(team)
        };
        let result = self.inner.resend_invite(team, invite).await;
        self.record(TeamOperation::ResendInvite, context, result)
    }

    async fn revoke_invite(&self, team: &Team, invite: &Invite) -> Result<bool, TeamsError> {
        let context = OperationContext {
            invite: Some(invite.id),
            ..on(team)
        };
        let result = self.inner.revoke_invite(team, invite).await;
        self.record(TeamOperation::RevokeInvite, context, result)
    }

    async fn accept_invite(
        &self,
        invite: &Invite,
        member: &ModelRef,
        email: Option<&str>,
    ) -> Result<Member, TeamsError> {
        let context = OperationContext {
            team: Some(invite.team_id.clone()),
            invite: Some(invite.id),
            member: Some(member.clone()),
            email: email.map(str::to_owned),
            ..OperationContext::default()
        };
        let result = self.inner.accept_invite(invite, member, email).await;
        self.record(TeamOperation::AcceptInvite, context, result)
    }

    async fn find_invite(&self, code: &str) -> Result<Option<Invite>, TeamsError> {
        self.inner.find_invite(code).await
    }

    async fn prune_invites(&self) -> Result<u64, TeamsError> {
        let result = self.inner.prune_invites().await;
        self.record(TeamOperation::PruneInvites, OperationContext::default(), result)
    }

    async fn request_to_join(&self, team: &Team, input: data::RequestToJoin) -> Result<JoinRequest, TeamsError> {
        let context = OperationContext {
            member: Some(input.requester.clone()),
            role: input.requested_role.clone(),
            ..on(team)
        };
        let result = self.inner.request_to_join(team, input).await;
        let context = OperationContext {
            request: result.as_ref().ok().map(|request| request.id),
            ..context
        };
        self.record(TeamOperation::RequestToJoin, context, result)
    }

    async fn approve_join_request(
        &self,
        team: &Team,
        request: &JoinRequest,
        by: &ModelRef,
        role: Option<&str>,
    ) -> Result<Member, TeamsError> {
        let context = OperationContext {
            request: Some(request.id),
            by: Some(by.clone()),
            role: role.map(str::to_owned),
            ..on(team)
        };
        let result = self.inner.approve_join_request(team, request, by, role).await;
        self.record(TeamOperation::ApproveJoinRequest, context, result)
    }

    async fn deny_join_request(
        &self,
        team: &Team,
        request: &JoinRequest,
        by: &ModelRef,
    ) -> Result<JoinRequest, TeamsError> {
        let context = OperationContext {
            request: Some(request.id),
            by: Some(by.clone()),
            ..on(team)
        };
        let result = self.inner.deny_join_request(team, request, by).await;
        self.record(TeamOperation::DenyJoinRequest, context, result)
    }

    async fn expire_join_requests(&self) -> Result<u64, TeamsError> {
        let result = self.inner.expire_join_requests().await;
        self.record(TeamOperation::ExpireJoinRequests, OperationContext::default(), result)
    }

    async fn prune_join_requests(&self) -> Result<u64, TeamsError> {
        self.inner.prune_join_requests().await
    }

    async fn define_team_role(&self, team: &Team, input: data::DefineTeamRole) -> Result<TeamRole, TeamsError> {
        let context = OperationContext {
            key: Some(input.key.clone()),
            ..on(team)
        };
        let result = self.inner.define_team_role(team, input).await;
        self.record(TeamOperation::DefineRole, context, result)
    }

    async fn transfer_ownership(&self, team: &Team, owner: &ModelRef) -> Result<Team, TeamsError> {
        let context = OperationContext {
            owner: Some(owner.clone()),
            ..on(team)
        };
        let result = self.inner.transfer_ownership(team, owner).await;
        self.record(TeamOperation::TransferOwnership, context, result)
    }

    async fn move_team(&self, team: &Team, parent: Option<&Team>) -> Result<Team, TeamsError> {
        let context = OperationContext {
            parent: parent.map(|parent| parent.id.clone()),
            ..on(team)
        };
        let result = self.inner.move_team(team, parent).await;
        self.record(TeamOperation::MoveTeam, context, result)
    }

    async fn expiring_members(&self, days: Option<i64>) -> Result<Vec<Member>, TeamsError> {
        self.inner.expiring_members(days).await
    }

    async fn notify_expiring_members(&self, days: Option<i64>) -> Result<Vec<Member>, TeamsError> {
        let context = OperationContext {
            days,
            ..OperationContext::default()
        };
        let result = self.inner.notify_expiring_members(days).await;
        self.record(TeamOperation::NotifyExpiringMembers, context, result)
    }

    async fn prune_members(&self) -> Result<u64, TeamsError> {
        let result = self.inner.prune_members().await;
        self.record(TeamOperation::PruneMembers, OperationContext::default(), result)
    }

    async fn roles(&self) -> Result<Arc<dyn RoleProvider>, TeamsError> {
        self.inner.roles().await
    }

    async fn register_role(
        &self,
        key: &str,
        name: &str,
        permissions: Vec<Permission>,
        description: &str,
    ) -> Result<Role, TeamsError> {
        self.inner.register_role(key, name, permissions, description).await
    }

    async fn permissions(&self) -> Result<Arc<PermissionRegistry>, TeamsError> {
        self.inner.permissions().await
    }

    async fn current(&self) -> Result<Option<Team>, TeamsError> {
        self.inner.current().await
    }

    async fn current_many(&self) -> Result<Vec<Team>, TeamsError> {
        self.inner.current_many().await
    }

    async fn set_current(&self, team: Option<&Team>) -> Result<(), TeamsError> {
        self.inner.set_current(team).await
    }

    async fn switch_to(&self, team: &Team, user: Option<&ModelRef>) -> Result<(), TeamsError> {
        self.inner.switch_to(team, user).await
    }

    async fn set_current_many(&self, teams: &[Team], user: Option<&ModelRef>) -> Result<(), TeamsError> {
        self.inner.set_current_many(teams, user).await
    }

    async fn recheck_context(&self) -> Result<(), TeamsError> {
        self.inner.recheck_context().await
    }

    async fn scoped_models(&self) -> Result<Vec<ScopedModelReport>, TeamsError> {
        self.inner.scoped_models().await
    }

    async fn team_keys(&self) -> Result<TeamKeyReport, TeamsError> {
        self.inner.team_keys().await
    }

    #[cfg(feature = "permissions")]
    async fn grant_member(&self, team: &Team, input: data::GrantMemberAuthorization) -> Result<(), TeamsError> {
        let context = OperationContext {
            member: Some(input.member.clone()),
            names: input.names.clone(),
            ..on(team)
        };
        let result = self.inner.grant_member(team, input).await;
        self.record(TeamOperation::GrantMemberAuthorization, context, result)
    }

    #[cfg(feature = "permissions")]
    async fn revoke_member(&self, team: &Team, input: data::RevokeMemberAuthorization) -> Result<(), TeamsError> {
        let context = OperationContext {
            member: Some(input.member.clone()),
            names: input.names.clone(),
            ..on(team)
        };
        let result = self.inner.revoke_member(team, input).await;
        self.record(TeamOperation::RevokeMemberAuthorization, context, result)
    }
}
