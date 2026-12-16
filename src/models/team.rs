//! The `teams` row.

use laravel::db::Builder;
use laravel::model::{Changes, Draft, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::error::TeamsError;
use crate::key::{HostKey, TeamId};
use crate::models::{Invite, JoinRequest, Member, TeamRole, host, host_key, meta_map};

/// A team: its name, owner, parent (nested teams) and free-form `meta`. Soft-deleted like the
/// PHP twin's: [`Team::not_trashed`] is PHP's default `Team::query()`; the generated
/// `query()`/`find()` read trashed rows too. [`Team::trash`] is PHP's `$team->delete()` (the
/// memberships stay; [`Team::restore`] brings it back); the generated `delete()` and
/// [`Team::force_delete`] are PHP's `forceDelete()`: the foreign keys remove its memberships,
/// invites, join requests and role overrides, and the permissions bridge forgets its grants.
///
/// The key is a [`TeamId`]: an integer, a UUID or a ULID, as `TEAMS_PRIMARY_KEY_TYPE` says.
#[model(table = "teams", morph = "team", hooks)]
pub struct Team {
    /// The key.
    pub id: TeamId,
    /// The name.
    pub name: String,
    /// Whether it is listed publicly.
    #[default]
    pub is_public: bool,
    /// The owner's morph name.
    pub owner_type: Option<String>,
    /// The owner's key.
    pub owner_id: Option<HostKey>,
    /// Free-form data (`[]` when empty, as PHP's collection cast writes it).
    pub meta: Option<Value>,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it was last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was trashed.
    pub deleted_at: Option<Timestamp>,
    /// The parent team (nested teams).
    pub parent_id: Option<TeamId>,
}

crate::models::soft_deletes!(Team);

impl Hooks for Team {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        let parent = draft.get(Team::parent_id).cloned().flatten();
        crate::hierarchy::guard(None, parent.as_ref())
            .await
            .map_err(TeamsError::into_framework)
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        if !changes.has(Team::parent_id) {
            return Ok(());
        }
        crate::hierarchy::guard(Some(&self.id), self.parent_id.as_ref())
            .await
            .map_err(TeamsError::into_framework)
    }

    // Without the bridge there is nothing to forget.
    #[cfg_attr(not(feature = "permissions"), allow(clippy::unused_async_trait_impl))]
    async fn deleting(&self) -> laravel::Result<()> {
        #[cfg(feature = "permissions")]
        crate::bridge::forget_team(self)
            .await
            .map_err(TeamsError::into_framework)?;
        Ok(())
    }
}

impl Team {
    /// Teams not trashed: PHP's default `Team::query()`.
    pub fn not_trashed() -> Builder<Self> {
        Self::query().filter(Self::deleted_at.is_null())
    }

    /// Public teams (PHP `scopePublic`).
    pub fn public() -> Builder<Self> {
        Self::not_trashed().filter(Self::is_public.eq(true))
    }

    /// Teams `member` holds a membership row of (PHP `scopeWithMember`), expired ones included.
    ///
    /// # Errors
    ///
    /// When the member's key isn't an integer, or the query fails.
    pub async fn with_member(member: &ModelRef) -> Result<Vec<Self>, TeamsError> {
        let ids: Vec<TeamId> = Member::not_trashed()
            .filter(Member::member_type.eq(member.kind.clone()))
            .filter(Member::member_id.eq(host_key(member)?))
            .get()
            .await?
            .into_iter()
            .map(|membership| membership.team_id)
            .collect();
        Ok(Self::not_trashed().filter(Self::id.is_in(ids)).get().await?)
    }

    /// Whether it was trashed.
    #[must_use]
    pub const fn is_trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// The owner, if any.
    #[must_use]
    pub fn owner(&self) -> Option<ModelRef> {
        match (&self.owner_type, self.owner_id) {
            (Some(kind), Some(id)) => Some(host(kind, id)),
            _ => None,
        }
    }

    /// Whether `owner` owns it. `"05"` and `5` name the same owner.
    #[must_use]
    pub fn is_owned_by(&self, owner: &ModelRef) -> bool {
        self.owner_type.as_deref() == Some(owner.kind.as_str())
            && host_key(owner).is_ok_and(|id| self.owner_id == Some(id))
    }

    /// Its `meta` as a map.
    #[must_use]
    pub fn meta_map(&self) -> serde_json::Map<String, Value> {
        meta_map(self.meta.as_ref())
    }

    /// Its memberships (trashed ones excluded), oldest first.
    pub fn members(&self) -> Builder<Member> {
        Member::not_trashed()
            .filter(Member::team_id.eq(self.id.clone()))
            .order_by(Member::id)
    }

    /// Its invites (revoked ones excluded).
    pub fn invites(&self) -> Builder<Invite> {
        Invite::not_trashed()
            .filter(Invite::team_id.eq(self.id.clone()))
            .order_by(Invite::id)
    }

    /// Its join requests.
    pub fn join_requests(&self) -> Builder<JoinRequest> {
        JoinRequest::not_trashed()
            .filter(JoinRequest::team_id.eq(self.id.clone()))
            .order_by(JoinRequest::id)
    }

    /// Its per-team role overrides.
    pub fn team_roles(&self) -> Builder<TeamRole> {
        TeamRole::not_trashed()
            .filter(TeamRole::team_id.eq(self.id.clone()))
            .order_by(TeamRole::id)
    }

    /// Seats `member` with `role`: `for_team(&team).members().add(..)` (PHP `addMember`).
    ///
    /// # Errors
    ///
    /// As [`TeamMembers::add`](crate::TeamMembers::add).
    pub async fn add_member(&self, member: &ModelRef, role: &str) -> Result<Member, TeamsError> {
        crate::for_team(self).members().add(member, role).await
    }

    /// Creates a single-use invite as `role`: `for_team(&team).invites().create(..)` (PHP
    /// `invite`).
    ///
    /// # Errors
    ///
    /// As [`TeamInvites::create`](crate::TeamInvites::create).
    pub async fn invite(&self, role: &str) -> Result<Invite, TeamsError> {
        crate::for_team(self).invites().create(role).await
    }

    /// Defines (or redefines) the team's own `key` role, with `TEAMS_PER_TEAM_ROLES`:
    /// `for_team(&team).roles().define(..)` (PHP `defineRole`).
    ///
    /// # Errors
    ///
    /// As [`TeamRoles::define`](crate::TeamRoles::define).
    pub async fn define_role<P: Into<crate::Permission>>(
        &self,
        key: &str,
        name: &str,
        permissions: impl IntoIterator<Item = P>,
        description: &str,
    ) -> Result<TeamRole, TeamsError> {
        crate::for_team(self)
            .roles()
            .define(key, name, permissions, description)
            .await
    }

    /// `member`'s membership row (an expired one included, a removed one not).
    ///
    /// # Errors
    ///
    /// When the member's key isn't an integer, or the query fails.
    pub async fn find_member(&self, member: &ModelRef) -> Result<Option<Member>, TeamsError> {
        Ok(self
            .members()
            .filter(Member::member_type.eq(member.kind.clone()))
            .filter(Member::member_id.eq(host_key(member)?))
            .first()
            .await?)
    }

    /// Whether a membership row exists for `member`, an expired one included. Not an access
    /// check: see [`Team::has_active_member`].
    ///
    /// # Errors
    ///
    /// As [`Team::find_member`].
    pub async fn has_member(&self, member: &ModelRef) -> Result<bool, TeamsError> {
        Ok(self.find_member(member).await?.is_some())
    }

    /// Whether `member` is a member right now (not expired and, with start dates on, started).
    ///
    /// # Errors
    ///
    /// As [`Team::find_member`].
    pub async fn has_active_member(&self, member: &ModelRef) -> Result<bool, TeamsError> {
        Ok(Member::active(self.members())
            .filter(Member::member_type.eq(member.kind.clone()))
            .filter(Member::member_id.eq(host_key(member)?))
            .exists()
            .await?)
    }

    /// Whether `member` holds `role` here right now; with `TEAMS_INHERIT_ROLES_DOWN`, on a team
    /// above too; with the permissions bridge, a bridged role counts as well.
    ///
    /// # Errors
    ///
    /// As [`Team::find_member`].
    pub async fn member_has_role(&self, member: &ModelRef, role: &str) -> Result<bool, TeamsError> {
        crate::support::access::member_has_role(self, member, role).await
    }

    /// Whether `member`'s role here grants `permission`; with `TEAMS_INHERIT_ROLES_DOWN`, a role
    /// on a team above counts (resolved against that team's roles); with the permissions bridge,
    /// a bridged grant counts as well.
    ///
    /// # Errors
    ///
    /// As [`Team::find_member`].
    pub async fn member_has_permission(&self, member: &ModelRef, permission: &str) -> Result<bool, TeamsError> {
        crate::support::access::member_has_permission(self, member, permission).await
    }

    /// Whether `user` may act inside this team: an active membership here or, with
    /// `TEAMS_INHERIT_ROLES_DOWN`, on a team above.
    ///
    /// # Errors
    ///
    /// As [`Team::find_member`].
    pub async fn is_accessible_by(&self, user: &ModelRef) -> Result<bool, TeamsError> {
        crate::support::access::is_accessible_by(self, user).await
    }

    /// A key or path prefix unique to this team: `teams/42/files`. A `.` or `..` segment is
    /// refused, so a scoped path can't climb into another team's.
    ///
    /// # Errors
    ///
    /// [`TeamsError::UnsafeScopedKey`] for a climbing suffix.
    pub fn scoped_key(&self, suffix: &str) -> Result<String, TeamsError> {
        let suffix = suffix.trim_matches('/');
        if suffix
            .split(['/', '\\'])
            .any(|segment| segment == "." || segment == ".." || segment.contains('\0'))
        {
            return Err(TeamsError::UnsafeScopedKey {
                suffix: suffix.to_owned(),
            });
        }
        Ok(if suffix.is_empty() {
            format!("teams/{}", self.id)
        } else {
            format!("teams/{}/{suffix}", self.id)
        })
    }

    /// The parent team, if any; `None` while it is trashed (PHP's soft-deleting relation).
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn parent(&self) -> Result<Option<Self>, TeamsError> {
        match &self.parent_id {
            Some(parent) => Ok(Self::not_trashed().filter(Self::id.eq(parent.clone())).first().await?),
            None => Ok(None),
        }
    }

    /// The teams right below this one.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn children(&self) -> Result<Vec<Self>, TeamsError> {
        Ok(Self::not_trashed()
            .filter(Self::parent_id.eq(self.id.clone()))
            .get()
            .await?)
    }

    /// The teams above this one, nearest first (none with nesting off).
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn ancestors(&self) -> Result<Vec<Self>, TeamsError> {
        crate::hierarchy::ancestors(self).await
    }

    /// Every team below this one, level by level (none with nesting off).
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn descendants(&self) -> Result<Vec<Self>, TeamsError> {
        crate::hierarchy::descendants(self).await
    }

    /// The topmost team above this one, or this team.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn root(&self) -> Result<Self, TeamsError> {
        Ok(self.ancestors().await?.pop().unwrap_or_else(|| self.clone()))
    }

    /// How far below its root this team sits; a root is 0.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn depth(&self) -> Result<usize, TeamsError> {
        Ok(self.ancestors().await?.len())
    }
}

/// Builds teams: a company name, not public, no owner.
#[factory(Team)]
pub struct TeamFactory;

impl TeamFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Team> {
        create!(Team {
            name: fake.company(),
            is_public: false,
            meta: Some(Value::Array(Vec::new())),
        })
    }

    /// A public team.
    #[must_use]
    pub fn public(self) -> Self {
        self.state(|team, _| team.is_public(true))
    }

    /// Owned by `owner` (no membership is added: create teams through the API for that).
    #[must_use]
    pub fn owned_by(self, owner: &ModelRef) -> Self {
        let kind = owner.kind.clone();
        let id = host_key(owner).unwrap_or_else(|_| crate::key::zero_host_key());
        self.state(move |team, _| team.owner_type(Some(kind.clone())).owner_id(Some(id)))
    }
}
