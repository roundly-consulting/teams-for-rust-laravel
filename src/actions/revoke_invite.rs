//! Revokes an invite.

use laravel::model::update;

use crate::error::TeamsError;
use crate::events::InviteRevoked;
use crate::models::{Invite, now};

/// Revokes an invite (a soft delete, stamped again for an already revoked one, as PHP's
/// `delete()` does) (PHP `RevokeInviteAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RevokeInvite;

impl RevokeInvite {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// When the write fails.
    pub async fn execute(&self, invite: &Invite) -> Result<bool, TeamsError> {
        let mut invite = invite.clone();
        update!(invite {
            deleted_at: Some(now())
        })
        .await?;
        InviteRevoked { invite }.dispatch().await?;
        Ok(true)
    }
}
