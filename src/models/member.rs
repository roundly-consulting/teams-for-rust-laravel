//! The `team_members` row: one membership of a host model in a team.

use laravel::db::Builder;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::{Span, Timestamp, ToSpan};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::config::TeamsConfig;
use crate::error::TeamsError;
use crate::key::{HostKey, TeamId};
use crate::models::{Team, after, before, host, host_key, meta_map, now};
use crate::roles::Role;

/// One membership: who, in which team, with which role, from when and until when. A team holds
/// one row per member (trashed rows included): a removed or lapsed membership is revived in
/// place. Soft-deleted like the PHP twin's.
#[model(table = "team_members", morph = "team_member")]
pub struct Member {
    /// The key.
    pub id: i64,
    /// The team.
    pub team_id: TeamId,
    /// The member's morph name.
    pub member_type: String,
    /// The member's key.
    pub member_id: HostKey,
    /// The role key.
    pub role: Option<String>,
    /// The invite the member joined through.
    pub accepted_invite_id: Option<i64>,
    /// Free-form data.
    pub meta: Option<Value>,
    /// When it lapses.
    pub expires_at: Option<Timestamp>,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it was last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was removed.
    pub deleted_at: Option<Timestamp>,
    /// When it starts (`TEAMS_MEMBERS_START_DATES`).
    pub starts_at: Option<Timestamp>,

    /// The team (a relationship, loaded on request).
    #[belongs_to]
    pub team: BelongsTo<Team>,
}

crate::models::soft_deletes!(Member);

impl Member {
    /// Memberships not removed: PHP's default `Member::query()`.
    pub fn not_trashed() -> Builder<Self> {
        Self::query().filter(Self::deleted_at.is_null())
    }

    /// Narrows `query` to memberships that have not expired, started or not: every seat taken
    /// or booked (PHP `scopeUnexpired`).
    pub fn unexpired(query: Builder<Self>) -> Builder<Self> {
        query.filter(Self::expires_at.is_null() | Self::expires_at.gt(now()))
    }

    /// Narrows `query` to memberships that count right now: not expired and, with
    /// `TEAMS_MEMBERS_START_DATES`, started (PHP `scopeActive`).
    pub fn active(query: Builder<Self>) -> Builder<Self> {
        let query = Self::unexpired(query);
        if TeamsConfig::current().member_start_dates() {
            query.filter(Self::starts_at.is_null() | Self::starts_at.le(now()))
        } else {
            query
        }
    }

    /// Narrows `query` to memberships booked to start later; none while start dates are off.
    pub fn upcoming(query: Builder<Self>) -> Builder<Self> {
        if TeamsConfig::current().member_start_dates() {
            Self::unexpired(query).filter(Self::starts_at.gt(now()))
        } else {
            query.filter(laravel::db::any(Vec::<laravel::db::Condition>::new()))
        }
    }

    /// Narrows `query` to lapsed memberships.
    pub fn expired(query: Builder<Self>) -> Builder<Self> {
        query.filter(Self::expires_at.le(now()))
    }

    /// Narrows `query` to active memberships lapsing within the next `days`. A window past the
    /// calendar's end reaches every future expiry; a negative one matches nothing.
    pub fn expiring_within(query: Builder<Self>, days: i64) -> Builder<Self> {
        let start = now();
        let end = Span::new()
            .try_days(days)
            .ok()
            .and_then(|span| after(span).ok())
            .unwrap_or(if days > 0 { Timestamp::MAX } else { start });
        Self::active(query).filter(Self::expires_at.between(start, end))
    }

    /// The member.
    #[must_use]
    pub fn member(&self) -> ModelRef {
        host(&self.member_type, self.member_id)
    }

    /// Whether it is `member`'s.
    #[must_use]
    pub fn is_of(&self, member: &ModelRef) -> bool {
        self.member_type == member.kind && host_key(member).is_ok_and(|id| id == self.member_id)
    }

    /// Its `meta` as a map.
    #[must_use]
    pub fn meta_map(&self) -> serde_json::Map<String, Value> {
        meta_map(self.meta.as_ref())
    }

    /// Whether it was removed.
    #[must_use]
    pub const fn is_trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Whether it has lapsed.
    #[must_use]
    pub fn is_expired(&self) -> bool {
        self.expires_at.is_some_and(|at| at <= now())
    }

    /// Whether it has begun: always while start dates are off, and without a start date.
    #[must_use]
    pub fn has_started(&self) -> bool {
        !TeamsConfig::current().member_start_dates() || self.starts_at.is_none_or(|at| at <= now())
    }

    /// Whether it counts right now: started and not expired.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.has_started() && !self.is_expired()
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

    /// The role, layering per-team overrides over the global roles; `None` for an expired or
    /// not-yet-started membership, or a role nobody defined.
    ///
    /// # Errors
    ///
    /// When the role store fails.
    pub async fn resolved_role(&self) -> Result<Option<Role>, TeamsError> {
        let Some(key) = self.role.as_deref() else {
            return Ok(None);
        };
        if !self.is_active() {
            return Ok(None);
        }
        crate::roles::resolve(&self.team_id, key).await
    }

    /// Removes this membership: `teams::for_team(&team).members().remove(&member)`.
    ///
    /// # Errors
    ///
    /// As [`TeamMembers::remove`](crate::TeamMembers::remove).
    pub async fn remove_from_team(&self) -> Result<bool, TeamsError> {
        let Some(team) = self.load_team().await? else {
            return Ok(false);
        };
        crate::for_team(&team).members().remove(&self.member()).await
    }
}

/// Builds memberships of the `user` #1 in a new team, as a `member`.
#[factory(Member)]
pub struct MemberFactory;

impl MemberFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Member> {
        create!(Member {
            team: Team::factory(),
            member_type: "user",
            member_id: crate::key::first_host_key(),
            role: Some("member".to_owned()),
            meta: Some(Value::Array(Vec::new())),
        })
    }

    /// In `team`.
    #[must_use]
    pub fn in_team(self, team: &Team) -> Self {
        let id = team.id.clone();
        self.state(move |member, _| member.team_id(id.clone()))
    }

    /// Of `member`.
    #[must_use]
    pub fn of(self, member: &ModelRef) -> Self {
        let kind = member.kind.clone();
        let id = host_key(member).unwrap_or_else(|_| crate::key::zero_host_key());
        self.state(move |row, _| row.member_type(kind.clone()).member_id(id))
    }

    /// With `role`.
    #[must_use]
    pub fn role(self, role: &str) -> Self {
        let role = role.to_owned();
        self.state(move |member, _| member.role(Some(role.clone())))
    }

    /// Lapsed a day ago.
    #[must_use]
    pub fn expired(self) -> Self {
        self.state(|member, _| member.expires_at(Some(before(1.day()).unwrap_or_else(|_| now()))))
    }
}
