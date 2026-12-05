//! The package's listeners.

use approvals_for_rust_laravel::events::ApprovalRequestResolved;
use approvals_for_rust_laravel::{Approval, ApprovalStatus};
use laravel::event::Event;
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::config::TeamsConfig;
use crate::error::TeamsError;
use crate::models::JoinRequest;

/// Decides a join request whose approvals round resolved (PHP
/// `SyncJoinRequestStatusFromApproval`): approved approves it, rejected denies it, by the actor
/// of the round's latest deciding decision. A request decided meanwhile is left alone.
pub(crate) async fn sync_join_request_status_from_approval(
    event: Event<ApprovalRequestResolved>,
) -> laravel::Result<()> {
    sync(&event).await.map_err(TeamsError::into_framework)
}

async fn sync(event: &ApprovalRequestResolved) -> Result<(), TeamsError> {
    if !TeamsConfig::current().approvals_enabled() {
        return Ok(());
    }
    let round = &event.request;
    let (Some(kind), Some(id)) = (&round.subject_type, round.subject_id) else {
        return Ok(());
    };
    if kind != JoinRequest::META.morph {
        return Ok(());
    }
    let Some(request) = JoinRequest::not_trashed()
        .filter(JoinRequest::id.eq(id))
        .first()
        .await?
    else {
        return Ok(());
    };
    if !request.is_pending() {
        return Ok(());
    }
    let approve = match round.status {
        ApprovalStatus::Approved => true,
        ApprovalStatus::Rejected => false,
        _ => return Ok(()),
    };
    let Some(decision) = Approval::query()
        .filter(Approval::approval_request_id.eq(Some(round.id)))
        .filter(Approval::status.is_in([ApprovalStatus::Approved, ApprovalStatus::Rejected]))
        .order_by(Approval::id.desc())
        .first()
        .await?
    else {
        return Ok(());
    };
    let responder = ModelRef::new(decision.actor_type, decision.actor_id);
    let Some(team) = request.load_team().await? else {
        return Ok(());
    };
    let handle = crate::for_team(&team).join_requests();
    let outcome = if approve {
        handle.approve(&request, &responder, None).await.map(|_| ())
    } else {
        handle.deny(&request, &responder).await.map(|_| ())
    };
    match outcome {
        Err(TeamsError::JoinRequestNotPending { .. }) | Ok(()) => Ok(()),
        Err(error) => Err(error),
    }
}
