//! Accepts an invite.

use laravel::db::col;
use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::AddMember;
use crate::data;
use crate::error::TeamsError;
use crate::events::InviteAccepted;
use crate::models::{Invite, Member, Team, host_key, invite_email, now};
use crate::support::transaction;

/// Seats `member` through an invite (PHP `AcceptInviteAction`), atomically: the invite row is
/// locked, checked (lapsed, out of seats, revoked, addressed to another email), and a seat is
/// claimed with a conditional increment, so two people can't both take the last seat. An
/// active member keeps their membership and consumes no seat. A single-use invite is consumed
/// (trashed) by its one acceptance.
#[derive(Debug, Clone, Copy, Default)]
pub struct AcceptInvite {
    add_member: AddMember,
}

impl AcceptInvite {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// [`TeamsError::InviteExpired`], [`TeamsError::InviteExhausted`],
    /// [`TeamsError::InviteUnavailable`], [`TeamsError::InviteEmailMismatch`],
    /// [`TeamsError::InviteTeamMissing`], and [`AddMember`]'s errors.
    pub async fn execute(&self, invite: &Invite, member: &ModelRef, email: Option<&str>) -> Result<Member, TeamsError> {
        let member_id = host_key(member)?;
        Box::pin(transaction(async || {
            let current = Invite::query()
                .filter(Invite::id.eq(invite.id))
                .lock_for_update()
                .first()
                .await?
                .ok_or(TeamsError::InviteUnavailable { id: invite.id })?;
            if current.is_expired() {
                return Err(TeamsError::InviteExpired { code: current.code });
            }
            if current.is_exhausted() {
                return Err(TeamsError::InviteExhausted { code: current.code });
            }
            if current.is_trashed() {
                return Err(TeamsError::InviteUnavailable { id: current.id });
            }
            if let Some(invited) = &current.email
                && email.is_none_or(|given| invite_email(given) != invite_email(invited))
            {
                return Err(TeamsError::InviteEmailMismatch { email: invited.clone() });
            }
            let team = Team::not_trashed()
                .filter(Team::id.eq(current.team_id.clone()))
                .first()
                .await?
                .ok_or(TeamsError::InviteTeamMissing { id: current.id })?;
            let membership = team
                .members()
                .filter(Member::member_type.eq(member.kind.clone()))
                .filter(Member::member_id.eq(member_id))
                .lock_for_update()
                .first()
                .await?;
            if let Some(membership) = membership
                && !membership.is_expired()
            {
                return Ok(membership);
            }
            claim_seat(&current).await?;
            let seated = self
                .add_member
                .execute(
                    &team,
                    data::AddMember::new(member.clone(), current.role.clone()).accepted_invite(current.id),
                )
                .await?;
            let mut current = Invite::find(current.id).await?.unwrap_or(current);
            if current.is_exhausted() {
                update!(current {
                    deleted_at: Some(now())
                })
                .await?;
            }
            InviteAccepted {
                invite: current,
                member: seated.clone(),
            }
            .dispatch()
            .await?;
            Ok(seated)
        }))
        .await
    }
}

/// Takes one seat, or refuses when none is left.
async fn claim_seat(invite: &Invite) -> Result<(), TeamsError> {
    let claimed = Invite::query()
        .filter(Invite::id.eq(invite.id))
        .filter(Invite::max_uses.is_null() | col("uses").lt(col("max_uses")))
        .increment(Invite::uses, 1)
        .await?;
    if claimed == 0 {
        return Err(TeamsError::InviteExhausted {
            code: invite.code.clone(),
        });
    }
    Ok(())
}
