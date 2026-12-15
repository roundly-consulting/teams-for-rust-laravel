//! Deletes long-resolved join requests.

use crate::config::TeamsConfig;
use crate::enums::JoinRequestStatus;
use crate::error::TeamsError;
use crate::models::{JoinRequest, before};

/// Hard-deletes approved and denied requests untouched for `TEAMS_JOIN_REQUESTS_PRUNE_AFTER`
/// (the PHP `JoinRequest::prunable()`, run by `model:prune`).
#[derive(Debug, Clone, Copy, Default)]
pub struct PruneJoinRequests;

impl PruneJoinRequests {
    /// Runs it, returning how many were deleted.
    ///
    /// # Errors
    ///
    /// When the delete fails.
    pub async fn execute(&self) -> Result<u64, TeamsError> {
        let cutoff = before(TeamsConfig::current().join_requests_prune_after())?;
        // Trashed rows too, as PHP's `Prunable` prunes `withTrashed()` for a soft-deleting model.
        Ok(JoinRequest::query()
            .filter(JoinRequest::status.ne(JoinRequestStatus::Pending))
            .filter(JoinRequest::updated_at.le(cutoff))
            .delete()
            .await?)
    }
}
