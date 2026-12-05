//! Deletes long-lapsed invites.

use laravel::time::ToSpan;

use crate::error::TeamsError;
use crate::models::{Invite, before};

/// Hard-deletes invites that lapsed over a month ago, revoked and used-up (trashed) ones
/// included (PHP `PruneInvitesAction`, whose `forceDelete()` skips the soft-delete scope).
#[derive(Debug, Clone, Copy, Default)]
pub struct PruneInvites;

impl PruneInvites {
    /// Runs it, returning how many were deleted.
    ///
    /// # Errors
    ///
    /// When the delete fails.
    pub async fn execute(&self) -> Result<u64, TeamsError> {
        let cutoff = before(1.month())?;
        Ok(Invite::query().filter(Invite::expires_at.le(cutoff)).delete().await?)
    }
}
