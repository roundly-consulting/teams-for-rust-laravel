//! The handles (the PHP `Handles\*`): thin groupings of [`TeamsApi`](crate::TeamsApi) calls,
//! so a fake sees every call.

use addresses_for_rust_laravel::AddressBook;
use approvals_for_rust_laravel::ApprovalRule;
use connections_for_rust_laravel::PendingConnection;
use contacts_for_rust_laravel::ContactBook;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use std::future::IntoFuture;

use crate::data;
use crate::error::TeamsError;
use crate::helper::api;
use crate::models::{Invite, JoinRequest, Member, Team, TeamRole};
use crate::roles::{self, Permission, Role};
use crate::settings::{TeamSettings, integer_owner_ref, owner_ref};

/// One team: `teams_for_rust_laravel::for_team(&team)`.
#[derive(Debug, Clone)]
pub struct TeamHandle {
    team: Team,
}

impl TeamHandle {
    pub(crate) const fn new(team: Team) -> Self {
        Self { team }
    }

    /// The team.
    #[must_use]
    pub const fn team(&self) -> &Team {
        &self.team
    }

    /// Its members.
    #[must_use]
    pub fn members(&self) -> TeamMembers {
        TeamMembers {
            team: self.team.clone(),
        }
    }

    /// Its invites.
    #[must_use]
    pub fn invites(&self) -> TeamInvites {
        TeamInvites {
            team: self.team.clone(),
        }
    }

    /// Its join requests.
    #[must_use]
    pub fn join_requests(&self) -> TeamJoinRequests {
        TeamJoinRequests {
            team: self.team.clone(),
            approvers: Vec::new(),
            rule: None,
            quorum: None,
        }
    }

    /// Its own roles (`TEAMS_PER_TEAM_ROLES`).
    #[must_use]
    pub fn roles(&self) -> TeamRoles {
        TeamRoles {
            team: self.team.clone(),
        }
    }

    /// Its settings.
    #[must_use]
    pub fn settings(&self) -> TeamSettings {
        TeamSettings::new(&self.team)
    }

    /// Its contacts (contacts-for-rust-laravel, team as owner).
    ///
    /// # Errors
    ///
    /// [`TeamsError::UnsupportedTeamKey`] for a team the siblings can't key (see
    /// [`sibling_team_key_type`](crate::sibling_team_key_type)).
    pub fn contacts(&self) -> Result<ContactBook, TeamsError> {
        Ok(ContactBook::new(owner_ref(&self.team, "contacts")?))
    }

    /// Its addresses (addresses-for-rust-laravel, team as owner).
    ///
    /// # Errors
    ///
    /// [`TeamsError::UnsupportedTeamKey`] for a UUID or ULID team: addresses stay integer-owned.
    pub fn addresses(&self) -> Result<AddressBook, TeamsError> {
        Ok(AddressBook::new(integer_owner_ref(&self.team, "addresses")?))
    }

    /// A connection from the team (connections-for-rust-laravel).
    ///
    /// # Errors
    ///
    /// [`TeamsError::UnsupportedTeamKey`] for a UUID or ULID team: connections stay
    /// integer-owned.
    pub fn connections(&self) -> Result<PendingConnection, TeamsError> {
        Ok(connections_for_rust_laravel::from(&integer_owner_ref(
            &self.team,
            "connections",
        )?))
    }

    /// Hands the team to `owner`.
    ///
    /// # Errors
    ///
    /// As [`TransferOwnership`](crate::actions::TransferOwnership).
    pub async fn transfer_ownership_to(&self, owner: &ModelRef) -> Result<Team, TeamsError> {
        api().await?.transfer_ownership(&self.team, owner).await
    }

    /// Moves the team under `parent`.
    ///
    /// # Errors
    ///
    /// As [`MoveTeam`](crate::actions::MoveTeam).
    pub async fn move_under(&self, parent: &Team) -> Result<Team, TeamsError> {
        api().await?.move_team(&self.team, Some(parent)).await
    }

    /// Moves the team to the top.
    ///
    /// # Errors
    ///
    /// As [`MoveTeam`](crate::actions::MoveTeam).
    pub async fn move_to_root(&self) -> Result<Team, TeamsError> {
        api().await?.move_team(&self.team, None).await
    }

    /// Runs `work` as the team.
    ///
    /// # Errors
    ///
    /// As [`run_as`](crate::run_as): a permissions-bridge read that fails (the work then doesn't
    /// run), or the outer context's teams that can't be read back.
    pub fn run<F: IntoFuture>(&self, work: F) -> impl Future<Output = Result<F::Output, TeamsError>> {
        crate::run_as(&self.team, work)
    }
}

/// A team's members: `for_team(&team).members()`.
#[derive(Debug, Clone)]
pub struct TeamMembers {
    team: Team,
}

impl TeamMembers {
    /// Adds `member` with `role` (or revives or updates them).
    ///
    /// # Errors
    ///
    /// As [`AddMember`](crate::actions::AddMember).
    pub async fn add(&self, member: &ModelRef, role: &str) -> Result<Member, TeamsError> {
        self.add_with(data::AddMember::new(member.clone(), role)).await
    }

    /// Adds a member with meta, an expiry or a start date.
    ///
    /// # Errors
    ///
    /// As [`AddMember`](crate::actions::AddMember).
    pub async fn add_with(&self, input: data::AddMember) -> Result<Member, TeamsError> {
        api().await?.add_member(&self.team, input).await
    }

    /// Removes `member`; `false` when they weren't one.
    ///
    /// # Errors
    ///
    /// When the write fails.
    pub async fn remove(&self, member: &ModelRef) -> Result<bool, TeamsError> {
        api().await?.remove_member(&self.team, member).await
    }

    /// Gives `member` another role.
    ///
    /// # Errors
    ///
    /// [`TeamsError::MemberNotFound`] when they aren't a member.
    pub async fn change_role(&self, member: &ModelRef, role: &str) -> Result<Member, TeamsError> {
        api().await?.change_member_role(&self.team, member, role).await
    }

    /// `member`'s grants in the team (permissions bridge).
    #[cfg(feature = "permissions")]
    #[must_use]
    pub fn grant(&self, member: &ModelRef) -> crate::bridge::MemberGrants {
        crate::bridge::MemberGrants::new(self.team.clone(), member.clone())
    }

    /// Every membership (removed ones excluded, lapsed ones included).
    ///
    /// # Errors
    ///
    /// When the read fails.
    pub async fn all(&self) -> Result<Vec<Member>, TeamsError> {
        Ok(self.team.members().get().await?)
    }

    /// Whether a membership row exists for `member`, a lapsed one included.
    ///
    /// # Errors
    ///
    /// When the read fails.
    pub async fn has(&self, member: &ModelRef) -> Result<bool, TeamsError> {
        self.team.has_member(member).await
    }

    /// Whether `member` is a member right now.
    ///
    /// # Errors
    ///
    /// When the read fails.
    pub async fn has_active(&self, member: &ModelRef) -> Result<bool, TeamsError> {
        self.team.has_active_member(member).await
    }

    /// `member`'s membership row.
    ///
    /// # Errors
    ///
    /// When the read fails.
    pub async fn find(&self, member: &ModelRef) -> Result<Option<Member>, TeamsError> {
        self.team.find_member(member).await
    }
}

/// A team's invites: `for_team(&team).invites()`.
#[derive(Debug, Clone)]
pub struct TeamInvites {
    team: Team,
}

impl TeamInvites {
    /// A single-use invite for `role`, lapsing after `TEAMS_INVITES_EXPIRES_AFTER`.
    ///
    /// # Errors
    ///
    /// As [`CreateInvite`](crate::actions::CreateInvite).
    pub async fn create(&self, role: &str) -> Result<Invite, TeamsError> {
        self.create_with(data::CreateInvite::new(role)).await
    }

    /// An invite with an expiry, a target email, an inviter, meta or a seat count.
    ///
    /// # Errors
    ///
    /// As [`CreateInvite`](crate::actions::CreateInvite).
    pub async fn create_with(&self, input: data::CreateInvite) -> Result<Invite, TeamsError> {
        api().await?.create_invite(&self.team, input).await
    }

    /// Gives `invite` a new code and expiry.
    ///
    /// # Errors
    ///
    /// [`TeamsError::InviteNotInTeam`] for another team's invite.
    pub async fn resend(&self, invite: &Invite) -> Result<Invite, TeamsError> {
        api().await?.resend_invite(&self.team, invite).await
    }

    /// Revokes `invite`.
    ///
    /// # Errors
    ///
    /// [`TeamsError::InviteNotInTeam`] for another team's invite.
    pub async fn revoke(&self, invite: &Invite) -> Result<bool, TeamsError> {
        api().await?.revoke_invite(&self.team, invite).await
    }

    /// The invites that haven't lapsed (revoked ones excluded).
    ///
    /// # Errors
    ///
    /// When the read fails.
    pub async fn pending(&self) -> Result<Vec<Invite>, TeamsError> {
        Ok(Invite::pending(self.team.invites()).get().await?)
    }
}

/// A team's join requests: `for_team(&team).join_requests()`.
#[derive(Debug, Clone)]
pub struct TeamJoinRequests {
    team: Team,
    approvers: Vec<ModelRef>,
    rule: Option<ApprovalRule>,
    quorum: Option<i64>,
}

impl TeamJoinRequests {
    /// Requests opened from here need a sign-off from `approvers` (with `TEAMS_APPROVALS`).
    #[must_use]
    pub fn require_approval_from(mut self, approvers: impl IntoIterator<Item = ModelRef>) -> Self {
        self.approvers = approvers.into_iter().collect();
        self
    }

    /// Under `rule` instead of `TEAMS_APPROVALS_RULE`.
    #[must_use]
    pub const fn rule(mut self, rule: ApprovalRule) -> Self {
        self.rule = Some(rule);
        self
    }

    /// With `quorum` instead of `TEAMS_APPROVALS_QUORUM`.
    #[must_use]
    pub const fn quorum(mut self, quorum: Option<i64>) -> Self {
        self.quorum = quorum;
        self
    }

    /// `requester` asks to join.
    ///
    /// # Errors
    ///
    /// As [`RequestToJoin`](crate::actions::RequestToJoin).
    pub async fn open(&self, requester: &ModelRef) -> Result<JoinRequest, TeamsError> {
        self.open_with(data::RequestToJoin::new(requester.clone())).await
    }

    /// A request with a role, a message, meta or an expiry; this handle's approvers, rule and
    /// quorum apply unless the input names its own.
    ///
    /// # Errors
    ///
    /// As [`RequestToJoin`](crate::actions::RequestToJoin).
    pub async fn open_with(&self, mut input: data::RequestToJoin) -> Result<JoinRequest, TeamsError> {
        if input.approvers.is_empty() {
            input.approvers.clone_from(&self.approvers);
        }
        input.approval_rule = input.approval_rule.or(self.rule);
        input.approval_quorum = input.approval_quorum.or(self.quorum);
        api().await?.request_to_join(&self.team, input).await
    }

    /// Approves `request`, with `role` or the role asked for.
    ///
    /// # Errors
    ///
    /// [`TeamsError::JoinRequestNotInTeam`], [`TeamsError::JoinRequestNotPending`], and the
    /// writes'.
    pub async fn approve(
        &self,
        request: &JoinRequest,
        by: &ModelRef,
        role: Option<&str>,
    ) -> Result<Member, TeamsError> {
        api().await?.approve_join_request(&self.team, request, by, role).await
    }

    /// Denies `request`.
    ///
    /// # Errors
    ///
    /// [`TeamsError::JoinRequestNotInTeam`], [`TeamsError::JoinRequestNotPending`].
    pub async fn deny(&self, request: &JoinRequest, by: &ModelRef) -> Result<JoinRequest, TeamsError> {
        api().await?.deny_join_request(&self.team, request, by).await
    }

    /// The pending requests.
    ///
    /// # Errors
    ///
    /// When the read fails.
    pub async fn pending(&self) -> Result<Vec<JoinRequest>, TeamsError> {
        Ok(JoinRequest::pending(self.team.join_requests()).get().await?)
    }
}

/// A team's own roles: `for_team(&team).roles()`.
#[derive(Debug, Clone)]
pub struct TeamRoles {
    team: Team,
}

impl TeamRoles {
    /// Defines (or redefines) the team's role of `key`.
    ///
    /// # Errors
    ///
    /// When the write fails.
    pub async fn define<P: Into<Permission>>(
        &self,
        key: &str,
        name: &str,
        permissions: impl IntoIterator<Item = P>,
        description: &str,
    ) -> Result<TeamRole, TeamsError> {
        let input = data::DefineTeamRole::new(key, name)
            .permissions(permissions)
            .description(description);
        api().await?.define_team_role(&self.team, input).await
    }

    /// The team's effective roles: the global ones, its own winning on key.
    ///
    /// # Errors
    ///
    /// When the role store fails.
    pub async fn all(&self) -> Result<Vec<Role>, TeamsError> {
        roles::for_team(&self.team.id).await
    }

    /// The role of `key` as the team sees it.
    ///
    /// # Errors
    ///
    /// When the role store fails.
    pub async fn find(&self, key: &str) -> Result<Option<Role>, TeamsError> {
        roles::resolve(&self.team.id, key).await
    }
}

/// Invites across teams: `invites()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Invites;

impl Invites {
    /// Accepts `invite` as `member`, with the email they accept with.
    ///
    /// # Errors
    ///
    /// As [`AcceptInvite`](crate::actions::AcceptInvite).
    pub async fn accept(&self, invite: &Invite, member: &ModelRef, email: Option<&str>) -> Result<Member, TeamsError> {
        api().await?.accept_invite(invite, member, email).await
    }

    /// Accepts the invite of `code`.
    ///
    /// # Errors
    ///
    /// [`TeamsError::InviteNotFound`] for an unknown, revoked or consumed code, and
    /// [`accept`](Self::accept)'s.
    pub async fn accept_code(&self, code: &str, member: &ModelRef, email: Option<&str>) -> Result<Member, TeamsError> {
        let invite = self
            .find(code)
            .await?
            .ok_or_else(|| TeamsError::InviteNotFound { code: code.to_owned() })?;
        self.accept(&invite, member, email).await
    }

    /// The live invite of `code`.
    ///
    /// # Errors
    ///
    /// When the read fails.
    pub async fn find(&self, code: &str) -> Result<Option<Invite>, TeamsError> {
        api().await?.find_invite(code).await
    }

    /// Deletes invites that lapsed over a month ago.
    ///
    /// # Errors
    ///
    /// When the delete fails.
    pub async fn prune(&self) -> Result<u64, TeamsError> {
        api().await?.prune_invites().await
    }
}

/// Memberships across teams: `members()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Members;

impl Members {
    /// The active memberships lapsing within `days` (`TEAMS_MEMBERS_EXPIRING_WITHIN`).
    ///
    /// # Errors
    ///
    /// When the read fails.
    pub async fn expiring(&self, days: Option<i64>) -> Result<Vec<Member>, TeamsError> {
        api().await?.expiring_members(days).await
    }

    /// As [`expiring`](Self::expiring), announcing each with `MembershipExpiringSoon`.
    ///
    /// # Errors
    ///
    /// When the read fails.
    pub async fn notify_expiring(&self, days: Option<i64>) -> Result<Vec<Member>, TeamsError> {
        api().await?.notify_expiring_members(days).await
    }

    /// Deletes memberships lapsed over `TEAMS_MEMBERS_PRUNE_AFTER` ago.
    ///
    /// # Errors
    ///
    /// When the delete fails.
    pub async fn prune(&self) -> Result<u64, TeamsError> {
        api().await?.prune_members().await
    }
}

/// Join requests across teams: `join_requests()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct JoinRequests;

impl JoinRequests {
    /// Denies pending requests whose expiry passed.
    ///
    /// # Errors
    ///
    /// When a write fails.
    pub async fn expire(&self) -> Result<u64, TeamsError> {
        api().await?.expire_join_requests().await
    }

    /// Deletes requests resolved over `TEAMS_JOIN_REQUESTS_PRUNE_AFTER` ago.
    ///
    /// # Errors
    ///
    /// When the delete fails.
    pub async fn prune(&self) -> Result<u64, TeamsError> {
        api().await?.prune_join_requests().await
    }
}
