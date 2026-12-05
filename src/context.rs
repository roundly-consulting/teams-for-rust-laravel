//! The current team(s) of this request, job or command.
//!
//! The team keys live in Laravel Rust's **hidden** context, under the PHP twin's keys
//! ([`KEYS`], [`MULTIPLE`], [`ACTOR`]). That is the whole queue story: the context is stored in
//! every job dispatched while it is set and restored, in a fresh context, when the job runs, so a
//! job runs as exactly the team(s) of the code that dispatched it, and a job dispatched without
//! one runs without one. Hidden, so the keys never reach a log line.
//!
//! A context set through a membership check ([`switch_to`](crate::TeamsApi::switch_to),
//! [`set_current_many`](crate::TeamsApi::set_current_many), the
//! [`SetTeamContext`](crate::SetTeamContext) middleware) also records the member it was checked
//! for, so a job can check that member again when it starts
//! (`TEAMS_CONTEXT_RECHECK_QUEUED_JOBS`, see [`restore_team_context`](crate::restore_team_context)).
//!
//! The [`without_team_scope`] bypass is a tokio task-local: per task, so it never travels into a
//! job or a spawned task.
//!
//! Every function here is safe outside an application: it reads as "no context".

use laravel::context::{self, Context};
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use serde_json::Value;
use std::future::IntoFuture;

use crate::key::TeamId;

/// Hidden context key holding the current team keys (a list).
pub const KEYS: &str = "roundly-teams.context.keys";

/// Hidden context key holding whether the keys are a multi-team set.
pub const MULTIPLE: &str = "roundly-teams.context.multiple";

/// Hidden context key holding the member the context was checked for (`{type, id}`).
pub const ACTOR: &str = "roundly-teams.context.actor";

tokio::task_local! {
    static BYPASS: ();
}

fn inside() -> bool {
    Context::current().is_some()
}

/// The team keys in context, or `None` without a context. An empty list is a multi-team context
/// holding no team: it scopes to nothing.
#[must_use]
pub fn keys() -> Option<Vec<TeamId>> {
    if !inside() {
        return None;
    }
    let Some(Value::Array(items)) = context::get_hidden::<Value>(KEYS) else {
        return None;
    };
    Some(
        items
            .iter()
            .filter_map(|item| match item {
                Value::Number(number) => number.as_i64().map(TeamId::Int),
                Value::String(text) => text.parse().ok(),
                _ => None,
            })
            .collect(),
    )
}

/// Whether a team context is set.
#[must_use]
pub fn has() -> bool {
    keys().is_some()
}

/// Whether the context is a multi-team set.
#[must_use]
pub fn is_multiple() -> bool {
    has() && context::get_hidden::<bool>(MULTIPLE) == Some(true)
}

/// Whether a write for `team` is inside the context.
#[must_use]
pub fn allows(team: &TeamId) -> bool {
    keys().is_some_and(|keys| keys.iter().any(|key| key.to_string() == team.to_string()))
}

/// The member the context was checked for, or `None` for an unchecked context.
#[must_use]
pub fn actor() -> Option<ModelRef> {
    if !inside() {
        return None;
    }
    let Some(Value::Object(stored)) = context::get_hidden::<Value>(ACTOR) else {
        return None;
    };
    let kind = stored
        .get("type")
        .and_then(Value::as_str)
        .filter(|kind| !kind.is_empty())?;
    let id = match stored.get("id")? {
        Value::Number(number) => RefKey::Int(number.as_i64()?),
        Value::String(text) if !text.is_empty() => RefKey::String(text.clone()),
        _ => return None,
    };
    Some(ModelRef::new(kind, id))
}

/// The context at one moment, so [`run_as`](crate::run_as) can put it back exactly: no context,
/// one team or a multi-team set, with the member it was checked for.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ContextSnapshot {
    /// The keys; `None` when no context was set.
    pub keys: Option<Vec<TeamId>>,
    /// Whether it was a multi-team set.
    pub multiple: bool,
    /// The member it was checked for.
    pub actor: Option<ModelRef>,
}

/// The context now.
#[must_use]
pub fn snapshot() -> ContextSnapshot {
    ContextSnapshot {
        keys: keys(),
        multiple: is_multiple(),
        actor: actor(),
    }
}

/// Puts a snapshot back (outside an application, nothing happens).
pub fn restore(snapshot: &ContextSnapshot) {
    match &snapshot.keys {
        None => clear(),
        Some(keys) => set(keys, snapshot.multiple, snapshot.actor.as_ref()),
    }
}

/// Sets the context: the keys, whether they are a multi-team set, and the member they were
/// checked for. Unchecked: the actions decide who may.
pub(crate) fn set(keys: &[TeamId], multiple: bool, actor: Option<&ModelRef>) {
    if !inside() {
        return;
    }
    context::add_hidden(KEYS, keys);
    context::add_hidden(MULTIPLE, multiple);
    match actor {
        Some(actor) => context::add_hidden(ACTOR, actor),
        None => context::forget_hidden(ACTOR),
    }
}

/// Clears the context.
pub(crate) fn clear() {
    if !inside() {
        return;
    }
    context::forget_hidden(KEYS);
    context::forget_hidden(MULTIPLE);
    context::forget_hidden(ACTOR);
}

/// Runs `future` with team scoping off: scoped reads see every team and scoped writes go
/// unchecked. Per task: a job dispatched inside, or a task spawned inside, doesn't inherit it.
pub async fn without_team_scope<F: IntoFuture>(future: F) -> F::Output {
    BYPASS.scope((), future.into_future()).await
}

/// Whether scoping is off for this task ([`without_team_scope`]).
#[must_use]
pub fn is_bypassed() -> bool {
    BYPASS.try_with(|()| ()).is_ok()
}

/// Restores a snapshot when dropped: a cancelled or panicking [`run_as`](crate::run_as) still
/// puts the previous context back.
pub(crate) struct Restore(pub(crate) Option<ContextSnapshot>);

impl Restore {
    /// Restores now and disarms the guard.
    pub(crate) fn now(mut self) -> ContextSnapshot {
        let snapshot = self.0.take().unwrap_or_default();
        restore(&snapshot);
        snapshot
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        if let Some(snapshot) = self.0.take() {
            restore(&snapshot);
        }
    }
}
