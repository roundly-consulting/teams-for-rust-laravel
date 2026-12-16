//! The `team_join_requests` row: someone asking to join a team.

use laravel::db::Builder;
use laravel::model::Model;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::enums::JoinRequestStatus;
use crate::error::TeamsError;
use crate::key::{HostKey, TeamId};
use crate::models::{Team, host, meta_map, now};

/// A request to join a team: who asks, for which role, and how it was decided. Its morph name
/// is `team_join_request` (the approvals engine stores it as the subject of a sign-off round).
#[model(table = "team_join_requests", morph = "team_join_request")]
pub struct JoinRequest {
    /// The key.
    pub id: i64,
    /// The team.
    pub team_id: TeamId,
    /// The requester's morph name.
    pub requester_type: String,
    /// The requester's key.
    pub requester_id: HostKey,
    /// The role asked for.
    pub requested_role: Option<String>,
    /// Where it stands.
    #[default]
    pub status: JoinRequestStatus,
    /// The requester's message.
    pub message: Option<String>,
    /// Free-form data.
    pub meta: Option<Value>,
    /// The responder's morph name (`None` for a lapse).
    pub responded_by_type: Option<String>,
    /// The responder's key.
    pub responded_by_id: Option<HostKey>,
    /// When it was decided.
    pub responded_at: Option<Timestamp>,
    /// When it lapses (opt-in).
    pub expires_at: Option<Timestamp>,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it was last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was trashed.
    pub deleted_at: Option<Timestamp>,

    /// The team (a relationship, loaded on request).
    #[belongs_to]
    pub team: BelongsTo<Team>,
}

crate::models::soft_deletes!(JoinRequest);

impl JoinRequest {
    /// Requests not trashed: PHP's default `JoinRequest::query()`.
    pub fn not_trashed() -> Builder<Self> {
        Self::query().filter(Self::deleted_at.is_null())
    }

    /// Narrows `query` to pending requests.
    pub fn pending(query: Builder<Self>) -> Builder<Self> {
        query.filter(Self::status.eq(JoinRequestStatus::Pending))
    }

    /// Narrows `query` to pending requests whose expiry has passed.
    pub fn expired_pending(query: Builder<Self>) -> Builder<Self> {
        Self::pending(query).filter(Self::expires_at.le(now()))
    }

    /// The requester.
    #[must_use]
    pub fn requester(&self) -> ModelRef {
        host(&self.requester_type, self.requester_id)
    }

    /// The responder, if a person decided.
    #[must_use]
    pub fn responded_by(&self) -> Option<ModelRef> {
        match (&self.responded_by_type, self.responded_by_id) {
            (Some(kind), Some(id)) => Some(host(kind, id)),
            _ => None,
        }
    }

    /// Its `meta` as a map.
    #[must_use]
    pub fn meta_map(&self) -> serde_json::Map<String, Value> {
        meta_map(self.meta.as_ref())
    }

    /// Whether it waits for a decision.
    #[must_use]
    pub fn is_pending(&self) -> bool {
        self.status == JoinRequestStatus::Pending
    }

    /// Whether its expiry has passed.
    #[must_use]
    pub fn is_expired(&self) -> bool {
        self.expires_at.is_some_and(|at| at <= now())
    }

    /// The reference the approvals engine stores it under.
    #[must_use]
    pub fn reference(&self) -> ModelRef {
        ModelRef::new(Self::META.morph, self.id)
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
}

/// Builds pending requests of the `user` #1 to a new team.
#[factory(JoinRequest)]
pub struct JoinRequestFactory;

impl JoinRequestFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<JoinRequest> {
        create!(JoinRequest {
            team: Team::factory(),
            requester_type: "user",
            requester_id: crate::key::first_host_key(),
            status: JoinRequestStatus::Pending,
            meta: Some(Value::Array(Vec::new())),
        })
    }

    /// To `team`.
    #[must_use]
    pub fn in_team(self, team: &Team) -> Self {
        let id = team.id.clone();
        self.state(move |request, _| request.team_id(id.clone()))
    }

    /// From `requester`.
    #[must_use]
    pub fn from_requester(self, requester: &ModelRef) -> Self {
        let kind = requester.kind.clone();
        let id = crate::models::host_key(requester).unwrap_or_else(|_| crate::key::zero_host_key());
        self.state(move |request, _| request.requester_type(kind.clone()).requester_id(id))
    }
}

/// A join request can need sign-offs (`TEAMS_APPROVALS`): its rounds live in
/// approvals-for-rust-laravel.
impl approvals_for_rust_laravel::HasApprovals for JoinRequest {}

impl approvals_for_rust_laravel::RequiresApproval for JoinRequest {}
