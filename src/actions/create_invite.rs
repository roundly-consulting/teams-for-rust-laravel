//! Creates an invite.

use laravel::model::create;

use crate::config::TeamsConfig;
use crate::data;
use crate::error::TeamsError;
use crate::events::InviteCreated;
use crate::models::{Invite, Team, after, host_key, invite_email, meta};

/// Creates an invite with a random `TEAMS_INVITES_CODE_LENGTH` code, lapsing after
/// `TEAMS_INVITES_EXPIRES_AFTER` unless given an expiry (PHP `CreateInviteAction`). A target
/// email is stored lower-cased and trimmed.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateInvite;

impl CreateInvite {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// When the inviter's key isn't an integer, or the write fails.
    pub async fn execute(&self, team: &Team, input: data::CreateInvite) -> Result<Invite, TeamsError> {
        let config = TeamsConfig::current();
        let expires_at = match input.expires_at {
            Some(at) => at,
            None => after(config.invite_expires_after())?,
        };
        let inviter_id = input.invited_by.as_ref().map(host_key).transpose()?;
        let invite = create!(Invite {
            team_id: team.id.clone(),
            code: laravel::str::random(config.invite_code_length()),
            role: input.role.clone(),
            email: input.email.as_deref().map(invite_email),
            invited_by_type: input.invited_by.as_ref().map(|inviter| inviter.kind.clone()),
            invited_by_id: inviter_id,
            meta: Some(meta(&input.meta)),
            uses: 0_i64,
            max_uses: input.max_uses,
            expires_at: expires_at,
        })
        .await?;
        InviteCreated { invite: invite.clone() }.dispatch().await?;
        Ok(invite)
    }
}
