//! Per-team data isolation for host models (the PHP `ScopedToTeam` trait, `TeamScope` and
//! `TeamWriteGuard`).
//!
//! Laravel Rust has no global scopes, so isolation is a **read root** plus **write hooks**:
//!
//! - [`scoped::<M>()`](scoped) is the query every team-scoped read starts from. It narrows to
//!   the team(s) in context and fails closed: without a context it errors (or, with
//!   `TEAMS_SCOPING_WITHOUT_CONTEXT=empty`, the default, matches no rows). `M::query()` stays the unscoped
//!   escape hatch, like PHP's `withoutTeamScope()`; [`scoped_for`] reads named teams.
//! - [`stamp_team`], [`guard_update`] and [`guard_delete`] go in the model's `Hooks`: a new row
//!   gets the current team, and a write for a team outside the context is refused.
//!
//! ```ignore
//! use laravel::model::{Changes, Draft, Hooks, model};
//! use teams_for_rust_laravel::{ScopedToTeam, SoftDeletable, TeamId, guard_delete, guard_update, stamp_team};
//!
//! #[model(hooks)]
//! pub struct Project {
//!     pub id: i64,
//!     pub team_id: TeamId,
//!     pub name: String,
//! }
//!
//! impl ScopedToTeam for Project {
//!     type TeamKey = TeamId;
//!     const TEAM: laravel::model::Column<Self, TeamId> = Project::team_id;
//! }
//!
//! // No soft deletes; `const DELETED_AT: Option<&'static str> = Some("deleted_at");` otherwise.
//! impl SoftDeletable for Project {}
//!
//! impl Hooks for Project {
//!     async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
//!         stamp_team(draft).await
//!     }
//!     async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
//!         guard_update(self, changes).await
//!     }
//!     async fn deleting(&self) -> laravel::Result<()> {
//!         guard_delete(self).await
//!     }
//! }
//!
//! let projects = teams_for_rust_laravel::scoped::<Project>().await?.get().await?;
//! ```
//!
//! Bulk query writes (`update!` / `delete` on a query) skip model hooks: start them from
//! [`scoped`] so they stay inside the team.

use std::sync::{Arc, PoisonError, RwLock};

use laravel::db::{Builder, Decode, IntoExpr};
use laravel::model::{Changes, Column, Draft, Model};
use package_toolkit_for_rust_laravel::database::SoftDeletable;

use crate::config::TeamsConfig;
use crate::context;
use crate::error::TeamsError;
use crate::key::TeamId;

/// A team column's Rust type: [`TeamId`] for a `NOT NULL` column, `Option<TeamId>` for a
/// nullable one.
pub trait TeamField: Clone + IntoExpr + Decode + Send + Sync + 'static {
    /// The team it holds, if any.
    fn team(&self) -> Option<&TeamId>;

    /// The value holding `team`.
    fn holding(team: TeamId) -> Self;
}

impl TeamField for TeamId {
    fn team(&self) -> Option<&TeamId> {
        Some(self)
    }

    fn holding(team: TeamId) -> Self {
        team
    }
}

impl TeamField for Option<TeamId> {
    fn team(&self) -> Option<&TeamId> {
        self.as_ref()
    }

    fn holding(team: TeamId) -> Self {
        Some(team)
    }
}

/// A host model whose rows belong to one team. `TEAM` names the column (PHP's `TEAM_COLUMN`,
/// `team_id` by convention). Add the column with [`team_column`](crate::team_column) and index
/// it; `laravel teams:doctor` checks both.
///
/// Its [`SoftDeletable`] impl names the soft-delete column, if any, so
/// [`UniqueInTeam`](crate::UniqueInTeam) ignores trashed rows, as PHP's `SoftDeletingScope` does.
/// [`scoped`] doesn't hide them (Laravel Rust has no global scopes, and a host can't take a filter
/// back off a builder): chain `without_trashed` for that.
pub trait ScopedToTeam: Model + SoftDeletable {
    /// The column's Rust type.
    type TeamKey: TeamField;

    /// The column holding the row's team.
    const TEAM: Column<Self, Self::TeamKey>;
}

/// The read root of a team-scoped model: `M`'s rows in the team(s) in context.
///
/// With `TEAMS_CONTEXT_RECHECK_QUEUED_JOBS` on, a context carrying a member is checked again
/// once per context first (see [`restore_team_context`](crate::restore_team_context)).
///
/// # Errors
///
/// [`TeamsError::ContextMissing`] without a context (unless `TEAMS_SCOPING_WITHOUT_CONTEXT` is
/// `empty`, which matches no rows instead), and the recheck's refusals.
pub async fn scoped<M: ScopedToTeam>() -> Result<Builder<M>, TeamsError> {
    let query = package_toolkit_for_rust_laravel::database::query::<M>();
    if context::is_bypassed() {
        return Ok(query);
    }
    crate::recheck::lazily().await?;
    match context::keys() {
        None if TeamsConfig::current().throw_without_context() => Err(TeamsError::ContextMissing),
        None => Ok(query.filter(M::TEAM.expr().is_in(Vec::<laravel::db::Expr>::new()))),
        Some(keys) => Ok(narrow(query, keys)),
    }
}

/// `M`'s rows in the named teams, whatever the context. An empty list matches nothing.
pub fn scoped_for<M: ScopedToTeam>(teams: impl IntoIterator<Item = impl Into<TeamId>>) -> Builder<M> {
    let mut keys: Vec<TeamId> = Vec::new();
    for team in teams {
        let team = team.into();
        if !keys.iter().any(|key| key.to_string() == team.to_string()) {
            keys.push(team);
        }
    }
    narrow(package_toolkit_for_rust_laravel::database::query::<M>(), keys)
}

fn narrow<M: ScopedToTeam>(query: Builder<M>, keys: Vec<TeamId>) -> Builder<M> {
    if let [only] = keys.as_slice() {
        return query.filter(M::TEAM.expr().eq(only.clone()));
    }
    let keys: Vec<laravel::db::Expr> = keys.into_iter().map(IntoExpr::into_expr).collect();
    query.filter(M::TEAM.expr().is_in(keys))
}

/// The `creating` hook: a row without a team gets the current one; a row naming a team must
/// name one in context.
///
/// # Errors
///
/// [`TeamsError::ContextMissing`] without a context, [`TeamsError::ContextAmbiguous`] for a row
/// without a team in a multi-team context, [`TeamsError::ContextOutside`] for a team outside
/// it (each as a framework error, which stops the write).
pub async fn stamp_team<M: ScopedToTeam>(draft: &mut Draft<M>) -> laravel::Result<()> {
    stamp(draft).await.map_err(TeamsError::into_framework)
}

async fn stamp<M: ScopedToTeam>(draft: &mut Draft<M>) -> Result<(), TeamsError> {
    if context::is_bypassed() {
        return Ok(());
    }
    crate::recheck::lazily().await?;
    let keys = context::keys().ok_or(TeamsError::ContextMissing)?;
    let given = draft.get(M::TEAM).and_then(|value| value.team().cloned());
    match given {
        None => {
            let first = match keys.as_slice() {
                [first] if !context::is_multiple() => first.clone(),
                _ => return Err(TeamsError::ContextAmbiguous),
            };
            draft.set(M::TEAM, M::TeamKey::holding(first));
            Ok(())
        }
        Some(team) => allowed(Some(&team)),
    }
}

/// The `updating` hook: the row's team, and a new one it moves to, must be in context.
///
/// # Errors
///
/// As [`stamp_team`].
pub async fn guard_update<M: ScopedToTeam>(model: &M, changes: &Changes<M>) -> laravel::Result<()> {
    if context::is_bypassed() {
        return Ok(());
    }
    let checked = async {
        crate::recheck::lazily().await?;
        if changes.has(M::TEAM) {
            allowed(changes.old(M::TEAM).team())?;
            allowed(changes.new(M::TEAM).team())
        } else {
            allowed(M::TEAM.get(model).team())
        }
    };
    checked.await.map_err(TeamsError::into_framework)
}

/// The `deleting` hook: the row's team must be in context.
///
/// # Errors
///
/// As [`stamp_team`].
pub async fn guard_delete<M: ScopedToTeam>(model: &M) -> laravel::Result<()> {
    if context::is_bypassed() {
        return Ok(());
    }
    let checked = async {
        crate::recheck::lazily().await?;
        allowed(M::TEAM.get(model).team())
    };
    checked.await.map_err(TeamsError::into_framework)
}

fn allowed(team: Option<&TeamId>) -> Result<(), TeamsError> {
    if !context::has() {
        return Err(TeamsError::ContextMissing);
    }
    let Some(team) = team else {
        return Err(TeamsError::ContextOutside { team: "?".to_owned() });
    };
    if context::allows(team) {
        Ok(())
    } else {
        Err(TeamsError::ContextOutside { team: team.to_string() })
    }
}

/// A registered team-scoped model, for `teams:doctor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopedModel {
    /// The model's name (its morph name).
    pub name: &'static str,
    /// Its table.
    pub table: &'static str,
    /// Its team column.
    pub column: &'static str,
}

impl ScopedModel {
    /// The entry of `M`.
    #[must_use]
    pub fn of<M: ScopedToTeam>() -> Self {
        Self {
            name: M::META.morph,
            table: M::META.table,
            column: M::TEAM.name(),
        }
    }
}

/// The team-scoped models the host registered with
/// [`TeamsServiceProvider::scoped`](crate::TeamsServiceProvider::scoped) (a container service).
#[derive(Debug, Default)]
pub struct ScopedModels(RwLock<Vec<ScopedModel>>);

impl ScopedModels {
    /// Registers a model (once).
    pub fn add(&self, model: ScopedModel) {
        let mut models = self.0.write().unwrap_or_else(PoisonError::into_inner);
        if !models.contains(&model) {
            models.push(model);
        }
    }

    /// Every registered model.
    #[must_use]
    pub fn all(&self) -> Vec<ScopedModel> {
        self.0.read().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// The registered team-scoped models (none outside an application).
pub(crate) async fn scoped_models() -> Vec<ScopedModel> {
    if laravel::context::Context::current().is_none() {
        return Vec::new();
    }
    laravel::resolve::<ScopedModels>()
        .await
        .map_or_else(|_| Vec::new(), |models| Arc::<ScopedModels>::from(models).all())
}

/// The registered team-scoped model of `morph` (the lifecycle bridge asks which subjects run as
/// their own team).
pub async fn scoped_model(morph: &str) -> Option<ScopedModel> {
    scoped_models().await.into_iter().find(|model| model.name == morph)
}
