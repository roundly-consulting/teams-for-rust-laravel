//! Adds a member, revives a removed or lapsed one, or updates an existing one.

use laravel::model::{create, update};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::config::TeamsConfig;
use crate::data;
use crate::error::TeamsError;
use crate::events::{TeamMemberAdded, TeamMemberRoleChanged};
use crate::key::HostKey;
use crate::models::{Member, Team, host_key, meta};
use crate::settings::TeamSettings;
use crate::support::transaction;

/// Seats a member (PHP `AddMemberAction`). A team holds one row per member: an active one is
/// updated in place (expiry and start only when given, the accepted invite only when it has
/// none, the role with [`TeamMemberRoleChanged`]); a removed or lapsed one is revived; a new
/// one is created. Reviving or creating takes a seat (`MaxSeats`), checked under the team's row
/// lock so two adds can't both take the last seat.
#[derive(Debug, Clone, Copy, Default)]
pub struct AddMember;

impl AddMember {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Runs it.
    ///
    /// # Errors
    ///
    /// [`TeamsError::StartDatesDisabled`] / [`TeamsError::MembershipWindow`] for a bad start
    /// date, [`TeamsError::MaxSeatsReached`] for a full team, [`TeamsError::UnsupportedKey`] for a
    /// member key that isn't an integer.
    pub async fn execute(&self, team: &Team, input: data::AddMember) -> Result<Member, TeamsError> {
        guard_start_date(&input)?;
        let member_id = host_key(&input.member)?;
        transaction(async || {
            Team::query()
                .filter(Team::id.eq(team.id.clone()))
                .lock_for_update()
                .first()
                .await?;
            if let Some(existing) = find(team, &input.member, member_id).await? {
                return resolve(team, existing, &input).await;
            }
            guard_seat_limit(team).await?;
            // A savepoint, so a lost insert race leaves the outer transaction usable.
            let created = transaction(async || create_row(team, &input, member_id).await).await;
            match created {
                Ok(created) => {
                    TeamMemberAdded {
                        member: created.clone(),
                        revived: false,
                    }
                    .dispatch()
                    .await?;
                    Ok(created)
                }
                Err(error) if error.is_unique_violation() => {
                    let found = find(team, &input.member, member_id).await?.ok_or(error)?;
                    resolve(team, found, &input).await
                }
                Err(error) => Err(error),
            }
        })
        .await
    }
}

async fn resolve(team: &Team, existing: Member, input: &data::AddMember) -> Result<Member, TeamsError> {
    if existing.is_trashed() || existing.is_expired() {
        guard_seat_limit(team).await?;
        return revive(existing, input).await;
    }
    refresh_active(existing, input).await
}

async fn refresh_active(mut existing: Member, input: &data::AddMember) -> Result<Member, TeamsError> {
    // The window is checked against the expiry the membership will have, which an idempotent
    // re-add without one keeps.
    let expires_at = input.expires_at.or(existing.expires_at);
    if let (Some(starts), Some(expires)) = (input.starts_at, expires_at)
        && starts >= expires
    {
        return Err(TeamsError::MembershipWindow);
    }
    // Only overwrite the expiry when one is given, so an idempotent re-add doesn't clear it.
    if let Some(expires) = input.expires_at {
        update!(existing {
            expires_at: Some(expires)
        })
        .await?;
    }
    if let Some(starts) = input.starts_at {
        update!(existing {
            starts_at: Some(starts)
        })
        .await?;
    }
    // Keep the originally accepted invite: a re-add never rewrites the seat link.
    if let Some(invite) = input.accepted_invite_id
        && existing.accepted_invite_id.is_none()
    {
        update!(existing {
            accepted_invite_id: Some(invite)
        })
        .await?;
    }
    if existing.role.as_deref() != Some(input.role.as_str()) {
        let previous_role = existing.role.clone();
        update!(existing {
            role: Some(input.role.clone())
        })
        .await?;
        TeamMemberRoleChanged {
            member: existing.clone(),
            previous_role,
        }
        .dispatch()
        .await?;
    }
    Ok(existing)
}

async fn revive(mut existing: Member, input: &data::AddMember) -> Result<Member, TeamsError> {
    let starts_at = if TeamsConfig::current().member_start_dates() {
        input.starts_at
    } else {
        existing.starts_at
    };
    update!(existing {
        role: Some(input.role.clone()),
        meta: Some(meta(&input.meta)),
        expires_at: input.expires_at,
        accepted_invite_id: input.accepted_invite_id,
        starts_at: starts_at,
        deleted_at: None,
    })
    .await?;
    TeamMemberAdded {
        member: existing.clone(),
        revived: true,
    }
    .dispatch()
    .await?;
    Ok(existing)
}

async fn create_row(team: &Team, input: &data::AddMember, member_id: HostKey) -> Result<Member, TeamsError> {
    let starts_at = if TeamsConfig::current().member_start_dates() {
        input.starts_at
    } else {
        None
    };
    Ok(create!(Member {
        team_id: team.id.clone(),
        member_type: input.member.kind.clone(),
        member_id: member_id,
        role: Some(input.role.clone()),
        meta: Some(meta(&input.meta)),
        expires_at: input.expires_at,
        accepted_invite_id: input.accepted_invite_id,
        starts_at: starts_at,
    })
    .await?)
}

fn guard_start_date(input: &data::AddMember) -> Result<(), TeamsError> {
    let Some(starts) = input.starts_at else {
        return Ok(());
    };
    if !TeamsConfig::current().member_start_dates() {
        return Err(TeamsError::StartDatesDisabled);
    }
    if input.expires_at.is_some_and(|expires| starts >= expires) {
        return Err(TeamsError::MembershipWindow);
    }
    Ok(())
}

/// The membership row of `member`, trashed included, locked.
async fn find(team: &Team, member: &ModelRef, member_id: HostKey) -> Result<Option<Member>, TeamsError> {
    Ok(Member::query()
        .filter(Member::team_id.eq(team.id.clone()))
        .filter(Member::member_type.eq(member.kind.clone()))
        .filter(Member::member_id.eq(member_id))
        .lock_for_update()
        .first()
        .await?)
}

async fn guard_seat_limit(team: &Team) -> Result<(), TeamsError> {
    let Some(max) = seat_limit(team).await? else {
        return Ok(());
    };
    // Rows, not COUNT(*): PostgreSQL refuses FOR UPDATE on an aggregate. Unexpired, not active:
    // a membership booked to start later already holds its seat.
    let taken = Member::unexpired(team.members()).lock_for_update().get().await?.len();
    if i64::try_from(taken).unwrap_or(i64::MAX) >= max {
        return Err(TeamsError::MaxSeatsReached { count: max });
    }
    Ok(())
}

/// The team's seat cap. A team options can't key can't hold settings: no cap.
async fn seat_limit(team: &Team) -> Result<Option<i64>, TeamsError> {
    if !crate::settings::owns_sibling_rows(team) {
        return Ok(None);
    }
    TeamSettings::new(team).max_seats().await
}
