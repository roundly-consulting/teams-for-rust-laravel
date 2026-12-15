//! Denies a join request.

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::JoinRequestStatus;
use crate::error::TeamsError;
use crate::events::JoinRequestDenied;
use crate::models::{JoinRequest, host_key, now};

/// Denies a pending request (PHP `DenyJoinRequestAction`), with a conditional update.
#[derive(Debug, Clone, Copy, Default)]
pub struct DenyJoinRequest;

impl DenyJoinRequest {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// [`TeamsError::JoinRequestNotPending`] for a decided request, or a pending one past its
    /// `expires_at` (the expiry sweep declines it).
    pub async fn execute(&self, request: &JoinRequest, by: &ModelRef) -> Result<JoinRequest, TeamsError> {
        let responder_id = host_key(by)?;
        let claimed = JoinRequest::query()
            .filter(JoinRequest::id.eq(request.id))
            .filter(JoinRequest::deleted_at.is_null())
            .filter(JoinRequest::status.eq(JoinRequestStatus::Pending))
            .filter(JoinRequest::expires_at.is_null() | JoinRequest::expires_at.gt(now()))
            .update()
            .status(JoinRequestStatus::Denied)
            .responded_by_type(Some(by.kind.clone()))
            .responded_by_id(Some(responder_id))
            .responded_at(Some(now()))
            .await?;
        if claimed == 0 {
            return Err(TeamsError::JoinRequestNotPending { id: request.id });
        }
        let fresh = JoinRequest::find(request.id).await?.unwrap_or_else(|| request.clone());
        JoinRequestDenied {
            join_request: fresh.clone(),
        }
        .dispatch()
        .await?;
        Ok(fresh)
    }
}
