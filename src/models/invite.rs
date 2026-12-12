//! The `team_invites` row: a link that seats people in a team.

use laravel::db::Builder;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, ToSpan};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::error::TeamsError;
use crate::key::{HostKey, TeamId};
use crate::models::{Member, Team, after, before, host, meta_map, now};

/// An invite: a random code, the role it seats people in, an optional target email, a seat
/// count (`max_uses`, `None` for unlimited) and an expiry. Soft-deleted like the PHP twin's: a
/// revoked or consumed invite is trashed.
#[model(table = "team_invites", morph = "team_invite", route_key = "code")]
pub struct Invite {
    /// The key.
    pub id: i64,
    /// The team.
    pub team_id: TeamId,
    /// The code (the route key).
    pub code: String,
    /// The role it seats people in.
    pub role: String,
    /// The invited address, lower-cased.
    pub email: Option<String>,
    /// The inviter's morph name.
    pub invited_by_type: Option<String>,
    /// The inviter's key.
    pub invited_by_id: Option<HostKey>,
    /// Free-form data.
    pub meta: Option<Value>,
    /// Seats taken.
    #[default]
    pub uses: i64,
    /// Seats in all; `None` for unlimited.
    pub max_uses: Option<i64>,
    /// When it lapses.
    pub expires_at: Timestamp,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it was last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was revoked or consumed.
    pub deleted_at: Option<Timestamp>,

    /// The team (a relationship, loaded on request).
    #[belongs_to]
    pub team: BelongsTo<Team>,
}

crate::models::soft_deletes!(Invite);

impl Invite {
    /// Invites not revoked: PHP's default `Invite::query()`.
    pub fn not_trashed() -> Builder<Self> {
        Self::query().filter(Self::deleted_at.is_null())
    }

    /// Narrows `query` to invites that have not lapsed (PHP `scopePending`).
    pub fn pending(query: Builder<Self>) -> Builder<Self> {
        query.filter(Self::expires_at.gt(now()))
    }

    /// Narrows `query` to invites for `email` (compared lower-cased and trimmed).
    pub fn for_email(query: Builder<Self>, email: &str) -> Builder<Self> {
        query.filter(Self::email.eq(Some(normalise_email(email))))
    }

    /// The inviter, if any.
    #[must_use]
    pub fn invited_by(&self) -> Option<ModelRef> {
        match (&self.invited_by_type, self.invited_by_id) {
            (Some(kind), Some(id)) => Some(host(kind, id)),
            _ => None,
        }
    }

    /// Its `meta` as a map.
    #[must_use]
    pub fn meta_map(&self) -> serde_json::Map<String, Value> {
        meta_map(self.meta.as_ref())
    }

    /// Whether it was revoked or consumed.
    #[must_use]
    pub const fn is_trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Whether it has lapsed.
    #[must_use]
    pub fn is_expired(&self) -> bool {
        self.expires_at <= now()
    }

    /// Whether every seat is taken.
    #[must_use]
    pub fn is_exhausted(&self) -> bool {
        self.max_uses.is_some_and(|max| self.uses >= max)
    }

    /// Seats taken.
    #[must_use]
    pub const fn consumed_seats(&self) -> i64 {
        self.uses
    }

    /// Seats left; `None` for unlimited.
    #[must_use]
    pub fn remaining_seats(&self) -> Option<i64> {
        self.max_uses.map(|max| (max - self.uses).max(0))
    }

    /// Whether a seat is left.
    #[must_use]
    pub fn has_remaining_seats(&self) -> bool {
        self.remaining_seats().is_none_or(|left| left > 0)
    }

    /// The memberships that joined through it: the seat-pool roster.
    pub fn accepted_members(&self) -> Builder<Member> {
        Member::query()
            .filter(Member::accepted_invite_id.eq(Some(self.id)))
            .order_by(Member::id)
    }

    /// The team; `None` once it is trashed (PHP's soft-deleting relation).
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn load_team(&self) -> Result<Option<Team>, TeamsError> {
        Ok(Team::not_trashed()
            .filter(Team::id.eq(self.team_id.clone()))
            .first()
            .await?)
    }

    /// Accepts it as `member`: `teams().accept_invite(..)`.
    ///
    /// # Errors
    ///
    /// As [`Invites::accept`](crate::Invites::accept).
    pub async fn accept_by(&self, member: &ModelRef, email: Option<&str>) -> Result<Member, TeamsError> {
        crate::invites().accept(self, member, email).await
    }

    /// Rotates its code and extends its expiry.
    ///
    /// # Errors
    ///
    /// As [`TeamInvites::resend`](crate::TeamInvites::resend).
    pub async fn resend(&self) -> Result<Self, TeamsError> {
        let team = self.owning_team().await?;
        crate::for_team(&team).invites().resend(self).await
    }

    /// Revokes it.
    ///
    /// # Errors
    ///
    /// As [`TeamInvites::revoke`](crate::TeamInvites::revoke).
    pub async fn revoke(&self) -> Result<bool, TeamsError> {
        let team = self.owning_team().await?;
        crate::for_team(&team).invites().revoke(self).await
    }

    async fn owning_team(&self) -> Result<Team, TeamsError> {
        self.load_team()
            .await?
            .ok_or(TeamsError::InviteTeamMissing { id: self.id })
    }
}

/// An email as invites store and compare it: trimmed and lower-cased.
pub(crate) fn normalise_email(email: &str) -> String {
    email.trim().to_lowercase()
}

/// Builds single-use invites into a new team as a `member`, lapsing in a week.
#[factory(Invite)]
pub struct InviteFactory;

impl InviteFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Invite> {
        create!(Invite {
            team: Team::factory(),
            code: laravel::str::random(32),
            role: "member",
            meta: Some(Value::Array(Vec::new())),
            uses: 0_i64,
            max_uses: Some(1_i64),
            expires_at: after(7.days()).unwrap_or_else(|_| now()),
        })
    }

    /// In `team`.
    #[must_use]
    pub fn in_team(self, team: &Team) -> Self {
        let id = team.id.clone();
        self.state(move |invite, _| invite.team_id(id.clone()))
    }

    /// Lapsed a day ago.
    #[must_use]
    pub fn expired(self) -> Self {
        self.state(|invite, _| invite.expires_at(before(1.day()).unwrap_or_else(|_| now())))
    }

    /// Addressed to `email`.
    #[must_use]
    pub fn for_email(self, email: &str) -> Self {
        let email = normalise_email(email);
        self.state(move |invite, _| invite.email(Some(email.clone())))
    }

    /// Unlimited seats.
    #[must_use]
    pub fn unlimited(self) -> Self {
        self.state(|invite, _| invite.max_uses(None::<i64>))
    }
}
