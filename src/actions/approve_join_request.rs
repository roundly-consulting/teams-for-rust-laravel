//! Approves a join request.

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::AddMember;
use crate::config::TeamsConfig;
use crate::data;
use crate::enums::JoinRequestStatus;
use crate::error::TeamsError;
use crate::events::JoinRequestApproved;
use crate::models::{JoinRequest, Member, Team, host_key, now};
use crate::settings::TeamSettings;
use crate::support::transaction;

/// Approves a pending request and seats the requester (PHP `ApproveJoinRequestAction`), with
/// `role`, else the role asked for, else the team's default member role, else
/// `TEAMS_DEFAULT_ROLE`. The claim is a conditional update, so two responders can't both decide.
#[derive(Debug, Clone, Copy, Default)]
pub struct ApproveJoinRequest {
    add_member: AddMember,
}

impl ApproveJoinRequest {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// [`TeamsError::JoinRequestNotPending`] for a decided request, or a pending one past its
    /// `expires_at` (the expiry sweep declines it), and the writes'.
    pub async fn execute(
        &self,
        request: &JoinRequest,
        by: &ModelRef,
        role: Option<&str>,
    ) -> Result<Member, TeamsError> {
        let responder_id = host_key(by)?;
        transaction(async || {
            let claimed = JoinRequest::query()
                .filter(JoinRequest::id.eq(request.id))
                .filter(JoinRequest::deleted_at.is_null())
                .filter(JoinRequest::status.eq(JoinRequestStatus::Pending))
                .filter(JoinRequest::expires_at.is_null() | JoinRequest::expires_at.gt(now()))
                .update()
                .status(JoinRequestStatus::Approved)
                .responded_by_type(Some(by.kind.clone()))
                .responded_by_id(Some(responder_id))
                .responded_at(Some(now()))
                .await?;
            if claimed == 0 {
                return Err(TeamsError::JoinRequestNotPending { id: request.id });
            }
            let team = request
                .load_team()
                .await?
                .ok_or(TeamsError::JoinRequestNotInTeam { id: request.id })?;
            let requester = request.requester();
            let member = match team.find_member(&requester).await? {
                Some(member) if !member.is_expired() => member,
                _ => {
                    let role = match role.map(str::to_owned).or_else(|| request.requested_role.clone()) {
                        Some(role) => role,
                        None => default_role(&team).await?,
                    };
                    Box::pin(self.add_member.execute(&team, data::AddMember::new(requester, role))).await?
                }
            };
            let fresh = JoinRequest::find(request.id).await?.unwrap_or_else(|| request.clone());
            JoinRequestApproved { join_request: fresh }.dispatch().await?;
            Ok(member)
        })
        .await
    }
}

/// The team's default member role, else `TEAMS_DEFAULT_ROLE`.
pub(crate) async fn default_role(team: &Team) -> Result<String, TeamsError> {
    let fallback = TeamsConfig::current().default_role();
    if !crate::settings::owns_sibling_rows(team) {
        return Ok(fallback);
    }
    Ok(TeamSettings::new(team).default_member_role().await?.unwrap_or(fallback))
}
