//! Rotates an invite's code and extends it.

use laravel::model::update;

use crate::config::TeamsConfig;
use crate::error::TeamsError;
use crate::events::InviteResent;
use crate::models::{Invite, after};

/// Gives an invite a new code and `TEAMS_INVITES_EXPIRES_AFTER` from now (PHP
/// `ResendInviteAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct ResendInvite;

impl ResendInvite {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// When the write fails.
    pub async fn execute(&self, invite: &Invite) -> Result<Invite, TeamsError> {
        let config = TeamsConfig::current();
        let mut invite = invite.clone();
        let expires_at = after(config.invite_expires_after())?;
        update!(invite {
            code: laravel::str::random(config.invite_code_length()),
            expires_at: expires_at,
        })
        .await?;
        InviteResent { invite: invite.clone() }.dispatch().await?;
        Ok(invite)
    }
}
