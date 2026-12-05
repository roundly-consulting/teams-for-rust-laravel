//! Deletes long-lapsed memberships.

use crate::config::TeamsConfig;
use crate::error::TeamsError;
use crate::events::MembershipExpired;
use crate::models::{Member, before};

/// Hard-deletes memberships (removed ones included) that lapsed over
/// `TEAMS_MEMBERS_PRUNE_AFTER` ago, announcing each with [`MembershipExpired`] first (PHP
/// `PruneExpiredMembersAction` + `Member::pruning()`).
#[derive(Debug, Clone, Copy, Default)]
pub struct PruneExpiredMembers;

impl PruneExpiredMembers {
    /// Runs it, returning how many were deleted.
    ///
    /// # Errors
    ///
    /// When a write fails.
    pub async fn execute(&self) -> Result<u64, TeamsError> {
        let cutoff = before(TeamsConfig::current().members_prune_after())?;
        let mut count = 0;
        let lapsed = Member::query()
            .filter(Member::expires_at.le(cutoff))
            .order_by(Member::id)
            .get()
            .await?;
        for member in lapsed {
            MembershipExpired { member: member.clone() }.dispatch().await?;
            Member::query().filter(Member::id.eq(member.id)).delete().await?;
            count += 1;
        }
        Ok(count)
    }
}
