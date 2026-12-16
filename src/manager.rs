//! The manager: one thin method per use case, each running its action.

use std::future::IntoFuture;
use std::sync::Arc;

use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::{
    AcceptInvite, AddMember, ApproveJoinRequest, ChangeMemberRole, CreateInvite, CreateTeam, DefineTeamRole,
    DenyJoinRequest, DispatchExpiringMemberships, ExpireJoinRequests, InspectTeamKeys, InspectTeamScopes, MoveTeam,
    PruneExpiredMembers, PruneInvites, PruneJoinRequests, RecheckTeamContext, RemoveMember, RequestToJoin,
    ResendInvite, RevokeInvite, RunAsTeam, RunWithoutTeamContext, SetCurrentTeam, SetCurrentTeams, SwitchTeam,
    TransferOwnership, current_teams,
};
#[cfg(feature = "permissions")]
use crate::actions::{GrantMemberAuthorization, RevokeMemberAuthorization};
use crate::context;
use crate::contract::TeamsApi;
use crate::data::{self, ScopedModelReport, TeamKeyReport};
use crate::error::TeamsError;
use crate::models::{Invite, JoinRequest, Member, Team, TeamRole};
use crate::roles::{self, Permission, PermissionRegistry, Role, RoleProvider};

/// The package's API (the PHP `TeamsManager`): each method runs one action.
#[derive(Debug, Clone, Copy, Default)]
pub struct TeamsManager;

impl TeamsManager {
    /// Runs `work` as `team`, then puts the previous context back (also when it fails, is
    /// cancelled or panics). Jobs dispatched inside do **not** carry `team` (they carry an empty
    /// team set): give a job its team as data and call `run_as` inside its `handle`.
    ///
    /// # Errors
    ///
    /// With the `permissions` feature, when the member's permission scopes can't be read through
    /// the permissions bridge (the work then doesn't run); when the outer context's teams can't be
    /// read back afterwards. The work's own output comes back as is.
    pub fn run_as<F: IntoFuture>(&self, team: &Team, work: F) -> impl Future<Output = Result<F::Output, TeamsError>> {
        RunAsTeam.execute(team, work)
    }

    /// Runs `work` with the team context suspended, then puts it back. Jobs dispatched inside
    /// carry no team context.
    pub fn without_context<F: IntoFuture>(&self, work: F) -> impl Future<Output = F::Output> {
        RunWithoutTeamContext.execute(work)
    }

    /// Runs `work` with team scoping off: scoped reads see every team's rows and scoped writes
    /// go unchecked. For admin tooling and seeders; keep it greppable.
    pub async fn without_team_scope<F: IntoFuture>(&self, work: F) -> F::Output {
        context::without_team_scope(work).await
    }
}

fn invite_in(team: &Team, invite: &Invite) -> Result<(), TeamsError> {
    if invite.team_id.to_string() == team.id.to_string() {
        Ok(())
    } else {
        Err(TeamsError::InviteNotInTeam { id: invite.id })
    }
}

fn request_in(team: &Team, request: &JoinRequest) -> Result<(), TeamsError> {
    if request.team_id.to_string() == team.id.to_string() {
        Ok(())
    } else {
        Err(TeamsError::JoinRequestNotInTeam { id: request.id })
    }
}

#[async_trait]
impl TeamsApi for TeamsManager {
    async fn create_team(&self, input: data::CreateTeam) -> Result<Team, TeamsError> {
        CreateTeam::default().execute(input).await
    }

    async fn add_member(&self, team: &Team, input: data::AddMember) -> Result<Member, TeamsError> {
        AddMember.execute(team, input).await
    }

    async fn remove_member(&self, team: &Team, member: &ModelRef) -> Result<bool, TeamsError> {
        RemoveMember.execute(team, member).await
    }

    async fn change_member_role(&self, team: &Team, member: &ModelRef, role: &str) -> Result<Member, TeamsError> {
        ChangeMemberRole.execute(team, member, role).await
    }

    async fn create_invite(&self, team: &Team, input: data::CreateInvite) -> Result<Invite, TeamsError> {
        CreateInvite.execute(team, input).await
    }

    async fn resend_invite(&self, team: &Team, invite: &Invite) -> Result<Invite, TeamsError> {
        invite_in(team, invite)?;
        ResendInvite.execute(invite).await
    }

    async fn revoke_invite(&self, team: &Team, invite: &Invite) -> Result<bool, TeamsError> {
        invite_in(team, invite)?;
        RevokeInvite.execute(invite).await
    }

    async fn accept_invite(
        &self,
        invite: &Invite,
        member: &ModelRef,
        email: Option<&str>,
    ) -> Result<Member, TeamsError> {
        Box::pin(AcceptInvite::default().execute(invite, member, email)).await
    }

    async fn find_invite(&self, code: &str) -> Result<Option<Invite>, TeamsError> {
        Ok(Invite::not_trashed()
            .filter(Invite::code.eq(code.to_owned()))
            .first()
            .await?)
    }

    async fn prune_invites(&self) -> Result<u64, TeamsError> {
        PruneInvites.execute().await
    }

    async fn request_to_join(&self, team: &Team, input: data::RequestToJoin) -> Result<JoinRequest, TeamsError> {
        RequestToJoin::default().execute(team, input).await
    }

    async fn approve_join_request(
        &self,
        team: &Team,
        request: &JoinRequest,
        by: &ModelRef,
        role: Option<&str>,
    ) -> Result<Member, TeamsError> {
        request_in(team, request)?;
        Box::pin(ApproveJoinRequest::default().execute(request, by, role)).await
    }

    async fn deny_join_request(
        &self,
        team: &Team,
        request: &JoinRequest,
        by: &ModelRef,
    ) -> Result<JoinRequest, TeamsError> {
        request_in(team, request)?;
        DenyJoinRequest.execute(request, by).await
    }

    async fn expire_join_requests(&self) -> Result<u64, TeamsError> {
        ExpireJoinRequests.execute().await
    }

    async fn prune_join_requests(&self) -> Result<u64, TeamsError> {
        PruneJoinRequests.execute().await
    }

    async fn define_team_role(&self, team: &Team, input: data::DefineTeamRole) -> Result<TeamRole, TeamsError> {
        DefineTeamRole.execute(team, input).await
    }

    async fn transfer_ownership(&self, team: &Team, owner: &ModelRef) -> Result<Team, TeamsError> {
        Box::pin(TransferOwnership::default().execute(team, owner)).await
    }

    async fn move_team(&self, team: &Team, parent: Option<&Team>) -> Result<Team, TeamsError> {
        MoveTeam.execute(team, parent).await
    }

    async fn expiring_members(&self, days: Option<i64>) -> Result<Vec<Member>, TeamsError> {
        DispatchExpiringMemberships.execute(days, false).await
    }

    async fn notify_expiring_members(&self, days: Option<i64>) -> Result<Vec<Member>, TeamsError> {
        DispatchExpiringMemberships.execute(days, true).await
    }

    async fn prune_members(&self) -> Result<u64, TeamsError> {
        PruneExpiredMembers.execute().await
    }

    async fn roles(&self) -> Result<Arc<dyn RoleProvider>, TeamsError> {
        roles::provider().await
    }

    async fn register_role(
        &self,
        key: &str,
        name: &str,
        permissions: Vec<Permission>,
        description: &str,
    ) -> Result<Role, TeamsError> {
        roles::provider()
            .await?
            .register(key, name, permissions, description)
            .await
    }

    async fn permissions(&self) -> Result<Arc<PermissionRegistry>, TeamsError> {
        roles::permissions().await
    }

    async fn current(&self) -> Result<Option<Team>, TeamsError> {
        if context::is_multiple() {
            return Ok(None);
        }
        Ok(current_teams().await?.into_iter().next())
    }

    async fn current_many(&self) -> Result<Vec<Team>, TeamsError> {
        current_teams().await
    }

    async fn set_current(&self, team: Option<&Team>) -> Result<(), TeamsError> {
        SetCurrentTeam.execute(team).await
    }

    async fn switch_to(&self, team: &Team, user: Option<&ModelRef>) -> Result<(), TeamsError> {
        SwitchTeam.execute(team, user).await
    }

    async fn set_current_many(&self, teams: &[Team], user: Option<&ModelRef>) -> Result<(), TeamsError> {
        SetCurrentTeams.execute(teams, user).await
    }

    async fn recheck_context(&self) -> Result<(), TeamsError> {
        RecheckTeamContext.execute().await
    }

    async fn scoped_models(&self) -> Result<Vec<ScopedModelReport>, TeamsError> {
        InspectTeamScopes.execute().await
    }

    async fn team_keys(&self) -> Result<TeamKeyReport, TeamsError> {
        InspectTeamKeys.execute().await
    }

    #[cfg(feature = "permissions")]
    async fn grant_member(&self, team: &Team, input: data::GrantMemberAuthorization) -> Result<(), TeamsError> {
        GrantMemberAuthorization.execute(team, input).await
    }

    #[cfg(feature = "permissions")]
    async fn revoke_member(&self, team: &Team, input: data::RevokeMemberAuthorization) -> Result<(), TeamsError> {
        RevokeMemberAuthorization.execute(team, input).await
    }
}
