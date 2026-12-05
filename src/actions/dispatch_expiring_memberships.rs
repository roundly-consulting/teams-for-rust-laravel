//! Reports memberships lapsing soon.

use crate::config::TeamsConfig;
use crate::error::TeamsError;
use crate::events::MembershipExpiringSoon;
use crate::models::Member;

/// The active memberships lapsing within `days` (`TEAMS_MEMBERS_EXPIRING_WITHIN` by default),
/// each announced with [`MembershipExpiringSoon`] when `notify` (PHP
/// `DispatchExpiringMembershipsAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct DispatchExpiringMemberships;

impl DispatchExpiringMemberships {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// When the read fails.
    pub async fn execute(&self, days: Option<i64>, notify: bool) -> Result<Vec<Member>, TeamsError> {
        let days = days.unwrap_or_else(|| TeamsConfig::current().members_expiring_within());
        let members = Member::expiring_within(Member::not_trashed(), days)
            .order_by(Member::expires_at)
            .get()
            .await?;
        if notify {
            for member in &members {
                MembershipExpiringSoon { member: member.clone() }.dispatch().await?;
            }
        }
        Ok(members)
    }
}
