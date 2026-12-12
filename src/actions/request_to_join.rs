//! Asks to join a team.

use approvals_for_rust_laravel::OpenRequest;
use laravel::model::{create, update};

use crate::actions::AddMember;
use crate::config::TeamsConfig;
use crate::data;
use crate::enums::{JoinPolicy, JoinRequestStatus};
use crate::error::TeamsError;
use crate::events::{JoinRequestApproved, JoinRequestCreated};
use crate::models::{JoinRequest, Team, host_key, meta, now};
use crate::settings::TeamSettings;
use crate::support::transaction;

/// Records a join request (PHP `RequestToJoinAction`). An invite-only team refuses; an active
/// member is refused; a pending request is returned as is. An open team that needs no sign-off
/// approves a request for its default role at once. With approvers (and `TEAMS_APPROVALS`), a
/// still-pending request opens an approvals round, which decides it.
///
/// All or nothing: the whole flow is one transaction holding the team's row lock, so a refused
/// auto-approval (a full team) or a failed approvals round leaves no request behind, and two
/// concurrent requests from one requester leave one pending row.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestToJoin {
    add_member: AddMember,
}

impl RequestToJoin {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// [`TeamsError::JoinPolicyForbidsRequests`], [`TeamsError::AlreadyMember`], and the writes'.
    pub async fn execute(&self, team: &Team, input: data::RequestToJoin) -> Result<JoinRequest, TeamsError> {
        let input = &input;
        transaction(async || {
            Team::query()
                .filter(Team::id.eq(team.id.clone()))
                .lock_for_update()
                .first()
                .await?;
            Box::pin(self.run(team, input)).await
        })
        .await
    }

    async fn run(&self, team: &Team, input: &data::RequestToJoin) -> Result<JoinRequest, TeamsError> {
        let requester_id = host_key(&input.requester)?;
        let settings = Settings::read(team).await?;
        if settings.policy == JoinPolicy::InviteOnly {
            return Err(TeamsError::JoinPolicyForbidsRequests);
        }
        if let Some(membership) = team.find_member(&input.requester).await?
            && !membership.is_expired()
        {
            return Err(TeamsError::AlreadyMember {
                team: team.id.to_string(),
            });
        }
        if let Some(existing) = JoinRequest::pending(team.join_requests())
            .filter(JoinRequest::requester_type.eq(input.requester.kind.clone()))
            .filter(JoinRequest::requester_id.eq(requester_id))
            .first()
            .await?
        {
            return Ok(existing);
        }
        let mut request = create!(JoinRequest {
            team_id: team.id.clone(),
            requester_type: input.requester.kind.clone(),
            requester_id: requester_id,
            requested_role: input.requested_role.clone(),
            status: JoinRequestStatus::Pending,
            message: input.message.clone(),
            meta: Some(meta(&input.meta)),
            expires_at: input.expires_at,
        })
        .await?;
        JoinRequestCreated {
            join_request: request.clone(),
        }
        .dispatch()
        .await?;

        let asks_default = input
            .requested_role
            .as_deref()
            .is_none_or(|role| role == settings.default_role);
        if settings.policy == JoinPolicy::Open && !settings.requires_approval && asks_default {
            self.add_member
                .execute(
                    team,
                    data::AddMember::new(input.requester.clone(), settings.default_role.clone()),
                )
                .await?;
            update!(request {
                status: JoinRequestStatus::Approved,
                responded_at: Some(now()),
            })
            .await?;
            JoinRequestApproved {
                join_request: request.clone(),
            }
            .dispatch()
            .await?;
        }

        let config = TeamsConfig::current();
        if !input.approvers.is_empty() && config.approvals_enabled() && request.is_pending() {
            let rule = input.approval_rule.unwrap_or_else(|| config.approval_rule());
            let quorum = input.approval_quorum.or_else(|| config.approval_quorum());
            let open = OpenRequest::new(request.reference())
                .from(input.approvers.clone())
                .rule(rule, quorum);
            approvals_for_rust_laravel::approvals()
                .await?
                .open_request(open)
                .await?;
        }
        Ok(request)
    }
}

/// The team settings a join request reads.
struct Settings {
    policy: JoinPolicy,
    requires_approval: bool,
    default_role: String,
}

impl Settings {
    /// A team options can't key can't hold settings: the package defaults apply.
    async fn read(team: &Team) -> Result<Self, TeamsError> {
        let fallback = TeamsConfig::current().default_role();
        if !crate::settings::owns_sibling_rows(team) {
            return Ok(Self {
                policy: JoinPolicy::Request,
                requires_approval: false,
                default_role: fallback,
            });
        }
        let settings = TeamSettings::new(team);
        Ok(Self {
            policy: settings.join_policy().await?,
            requires_approval: settings.require_approval_to_join().await?,
            default_role: settings.default_member_role().await?.unwrap_or(fallback),
        })
    }
}
