//! Denies lapsed join requests.

use crate::enums::JoinRequestStatus;
use crate::error::TeamsError;
use crate::events::JoinRequestExpired;
use crate::models::{JoinRequest, now};

/// Denies every pending request whose expiry passed, with no responder (PHP
/// `ExpireJoinRequestsAction`). Each claim is conditional on the request still being pending,
/// so a responder who decided it meanwhile keeps their decision.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExpireJoinRequests;

impl ExpireJoinRequests {
    /// Runs it, returning how many lapsed.
    ///
    /// # Errors
    ///
    /// When a write fails.
    pub async fn execute(&self) -> Result<u64, TeamsError> {
        let mut count = 0;
        for request in JoinRequest::expired_pending(JoinRequest::not_trashed())
            .order_by(JoinRequest::id)
            .get()
            .await?
        {
            let claimed = JoinRequest::query()
                .filter(JoinRequest::id.eq(request.id))
                .filter(JoinRequest::status.eq(JoinRequestStatus::Pending))
                .update()
                .status(JoinRequestStatus::Denied)
                .responded_by_type(None::<String>)
                .responded_by_id(None::<crate::key::HostKey>)
                .responded_at(Some(now()))
                .await?;
            if claimed == 0 {
                continue;
            }
            let fresh = JoinRequest::find(request.id).await?.unwrap_or(request);
            JoinRequestExpired { request: fresh }.dispatch().await?;
            count += 1;
        }
        Ok(count)
    }
}
