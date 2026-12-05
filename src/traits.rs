//! The traits host models implement: a member ([`HasTeams`]) and a model pointing at a team
//! ([`BelongsToTeam`]). Every write goes through [`teams()`](crate::teams), so a fake sees it.

use laravel::db::Values;
use laravel::model::{Column, Model};
use package_toolkit_for_rust_laravel::database;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TeamsError;
use crate::models::{Member, Team};
use crate::roles::Role;
use crate::scoping::TeamField;

fn reference<M: Model<Key = i64>>(model: &M) -> ModelRef {
    ModelRef::new(M::META.morph, *M::META.key.get(model))
}

/// A model that joins teams (a user). Register it with
/// [`TeamsServiceProvider::member`](crate::TeamsServiceProvider::member) so the queued-job
/// recheck can tell whether it still exists.
pub trait HasTeams: Model<Key = i64> + Send + Sync + 'static {
    /// The soft-delete column, when the model has one: a trashed member can act in no team.
    const DELETED_AT: Option<&'static str> = None;

    /// This model as a reference.
    fn team_member_ref(&self) -> ModelRef {
        reference(self)
    }

    /// Its memberships (removed ones excluded, lapsed ones included).
    fn teams(&self) -> impl Future<Output = Result<Vec<Member>, TeamsError>> + Send {
        let me = reference(self);
        async move {
            Ok(Member::not_trashed()
                .filter(Member::member_type.eq(me.kind.clone()))
                .filter(Member::member_id.eq(crate::models::host_key(&me)?))
                .order_by(Member::id)
                .get()
                .await?)
        }
    }

    /// The teams it owns.
    fn owned_teams(&self) -> impl Future<Output = Result<Vec<Team>, TeamsError>> + Send {
        let me = reference(self);
        async move {
            Ok(Team::not_trashed()
                .filter(Team::owner_type.eq(me.kind.clone()))
                .filter(Team::owner_id.eq(crate::models::host_key(&me)?))
                .order_by(Team::id)
                .get()
                .await?)
        }
    }

    /// Whether a membership row exists in `team`, a lapsed one included.
    fn belongs_to_team(&self, team: &Team) -> impl Future<Output = Result<bool, TeamsError>> + Send {
        let (me, team) = (reference(self), team.clone());
        async move { team.has_member(&me).await }
    }

    /// Same as [`belongs_to_team`](Self::belongs_to_team).
    fn is_member_of(&self, team: &Team) -> impl Future<Output = Result<bool, TeamsError>> + Send {
        self.belongs_to_team(team)
    }

    /// Whether it is a member of `team` right now.
    fn is_active_member_of(&self, team: &Team) -> impl Future<Output = Result<bool, TeamsError>> + Send {
        let (me, team) = (reference(self), team.clone());
        async move { team.has_active_member(&me).await }
    }

    /// Whether it owns `team`.
    fn owns_team(&self, team: &Team) -> bool {
        team.is_owned_by(&reference(self))
    }

    /// Whether it holds any membership.
    fn has_team(&self) -> impl Future<Output = Result<bool, TeamsError>> + Send {
        let me = reference(self);
        async move {
            Ok(Member::not_trashed()
                .filter(Member::member_type.eq(me.kind.clone()))
                .filter(Member::member_id.eq(crate::models::host_key(&me)?))
                .exists()
                .await?)
        }
    }

    /// The memberships in which it holds `role` right now.
    fn teams_with_role(&self, role: &str) -> impl Future<Output = Result<Vec<Member>, TeamsError>> + Send {
        let (me, role) = (reference(self), role.to_owned());
        async move {
            Ok(Member::active(Member::not_trashed())
                .filter(Member::member_type.eq(me.kind.clone()))
                .filter(Member::member_id.eq(crate::models::host_key(&me)?))
                .filter(Member::role.eq(Some(role)))
                .order_by(Member::id)
                .get()
                .await?)
        }
    }

    /// Its role in `team`.
    fn team_role(&self, team: &Team) -> impl Future<Output = Result<Option<Role>, TeamsError>> + Send {
        let (me, team) = (reference(self), team.clone());
        async move {
            match team.find_member(&me).await? {
                Some(membership) => membership.resolved_role().await,
                None => Ok(None),
            }
        }
    }

    /// Whether it holds `role` in `team`.
    fn has_team_role(&self, team: &Team, role: &str) -> impl Future<Output = Result<bool, TeamsError>> + Send {
        let (me, team, role) = (reference(self), team.clone(), role.to_owned());
        async move { team.member_has_role(&me, &role).await }
    }

    /// Whether its role in `team` grants `permission`.
    fn has_team_permission(
        &self,
        team: &Team,
        permission: &str,
    ) -> impl Future<Output = Result<bool, TeamsError>> + Send {
        let (me, team, permission) = (reference(self), team.clone(), permission.to_owned());
        async move { team.member_has_permission(&me, &permission).await }
    }
}

/// A model pointing at a team through `TEAM` (a user's current team, a project's team).
pub trait BelongsToTeam: Model + Send + Sync + 'static {
    /// The column's Rust type.
    type TeamKey: TeamField;

    /// The column.
    const TEAM: Column<Self, Self::TeamKey>;

    /// The team (a trashed one is `None`).
    fn team(&self) -> impl Future<Output = Result<Option<Team>, TeamsError>> + Send {
        let key = Self::TEAM.get(self).team().cloned();
        async move {
            match key {
                Some(key) => Ok(Team::not_trashed().filter(Team::id.eq(key)).first().await?),
                None => Ok(None),
            }
        }
    }

    /// Points it at `team` and saves, returning the saved row. A query-level write: on a
    /// [`ScopedToTeam`](crate::ScopedToTeam) model, use `update!` instead, which runs the
    /// write guard.
    fn switch_team_to(&self, team: &Team) -> impl Future<Output = Result<Self, TeamsError>> + Send {
        let key = Self::META.key.get(self).clone();
        let team = team.id.clone();
        async move {
            database::query::<Self>()
                .filter(Self::META.key.expr().eq(key.clone()))
                .update_values(Values::new().set(Self::TEAM.name(), team))
                .await?;
            database::query::<Self>()
                .find(key)
                .await?
                .ok_or_else(|| TeamsError::Framework(laravel::abort(404)))
        }
    }
}
