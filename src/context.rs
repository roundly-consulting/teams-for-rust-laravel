//! The current team(s) of this request, job or command.
//!
//! The team keys live in Laravel Rust's **hidden** context, under the PHP twin's keys
//! ([`KEYS`], [`MULTIPLE`], [`ACTOR`]). That is the whole queue story: the context is stored in
//! every job dispatched while it is set and restored, in a fresh context, when the job runs, so a
//! job runs as the request's own team(s), and a job dispatched without one runs without one. A
//! [`run_as`](crate::run_as) team is never carried (see "Scopes" below). Hidden, so the keys
//! never reach a log line.
//!
//! A context set through a membership check ([`switch_to`](crate::TeamsApi::switch_to),
//! [`set_current_many`](crate::TeamsApi::set_current_many), the
//! [`SetTeamContext`](crate::SetTeamContext) middleware) also records the member it was checked
//! for, so a job can check that member again when it starts
//! (`TEAMS_CONTEXT_RECHECK_QUEUED_JOBS`, see [`restore_team_context`](crate::restore_team_context)).
//!
//! # Scopes: `run_as` and `without_context`
//!
//! The hidden context is one value per request, shared by every future and every
//! `laravel::task::spawn` task of it. PHP runs one thing at a time; Rust doesn't, so
//! [`run_as`](crate::run_as) and [`without_context`](crate::without_context) never change that
//! shared value. Each holds its team in a scope of its own future (a tokio task-local), which
//! every read and write inside it sees first; a `switch_to` inside one changes that scope only.
//! Two `run_as` calls joined in one request each see their own team.
//!
//! Code that can't tell which team it runs for **fails closed**: while a scope is running, a
//! read or write outside every scope of the same context (a sibling future, or a task spawned
//! inside a scope: task-locals don't travel) sees a multi-team context holding no team, so
//! scoped reads match nothing and scoped writes are refused. Once the scopes end, the request's
//! own context is back.
//!
//! Jobs **never inherit a scope's team** (a deliberate break from PHP, where `runAs` jobs carry
//! the team). The hidden context is what a dispatched job carries, and it is shared by every
//! future and task of the request: if it held a scope's team while that scope's future was
//! polled, a task running beside it on another thread could dispatch a job carrying the wrong
//! team. So while any scope runs, the hidden context holds the empty multi-team set (inside a
//! `without_context` scope's own poll: no context at all), and a job dispatched then scopes to
//! nothing. A job that must work for a team gets the team as data and calls `run_as` inside
//! `handle`. Wrap work you spawn inside a scope in its own `run_as`.
//!
//! The acting member ([`ACTOR`]) travels with the keys, so it never leaks either; the
//! [`without_team_scope`] bypass and the permissions bridge's scopes are task-locals and never
//! reach the hidden context.
//!
//! The [`without_team_scope`] bypass is a tokio task-local: per task, so it never travels into a
//! job or a spawned task.
//!
//! Every function here is safe outside an application: it reads as "no context".

use std::future::IntoFuture;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::Poll;

use futures_util::FutureExt;
use laravel::context::{self, Context};
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use serde_json::Value;

use crate::key::TeamId;

/// Hidden context key holding the current team keys (a list).
pub const KEYS: &str = "roundly-teams.context.keys";

/// Hidden context key holding whether the keys are a multi-team set.
pub const MULTIPLE: &str = "roundly-teams.context.multiple";

/// Hidden context key holding the member the context was checked for (`{type, id}`).
pub const ACTOR: &str = "roundly-teams.context.actor";

tokio::task_local! {
    static BYPASS: ();
    static SCOPE: Scope;
}

fn inside() -> bool {
    Context::current().is_some()
}

/// The team keys in context, or `None` without a context. An empty list is a multi-team context
/// holding no team: it scopes to nothing.
#[must_use]
pub fn keys() -> Option<Vec<TeamId>> {
    snapshot().keys
}

/// Whether a team context is set.
#[must_use]
pub fn has() -> bool {
    keys().is_some()
}

/// Whether the context is a multi-team set.
#[must_use]
pub fn is_multiple() -> bool {
    let now = snapshot();
    now.keys.is_some() && now.multiple
}

/// Whether a write for `team` is inside the context.
#[must_use]
pub fn allows(team: &TeamId) -> bool {
    keys().is_some_and(|keys| keys.iter().any(|key| key.to_string() == team.to_string()))
}

/// The member the context was checked for, or `None` for an unchecked context.
#[must_use]
pub fn actor() -> Option<ModelRef> {
    snapshot().actor
}

/// The context as the hidden values hold it.
fn hidden() -> ContextSnapshot {
    let keys = match context::get_hidden::<Value>(KEYS) {
        Some(Value::Array(items)) => Some(
            items
                .iter()
                .filter_map(|item| match item {
                    Value::Number(number) => number.as_i64().map(TeamId::Int),
                    Value::String(text) => text.parse().ok(),
                    _ => None,
                })
                .collect(),
        ),
        _ => None,
    };
    if keys.is_none() {
        return ContextSnapshot::default();
    }
    ContextSnapshot {
        keys,
        multiple: context::get_hidden::<bool>(MULTIPLE) == Some(true),
        actor: hidden_actor(),
    }
}

fn hidden_actor() -> Option<ModelRef> {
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

fn write_hidden(snapshot: &ContextSnapshot) {
    match &snapshot.keys {
        None => {
            context::forget_hidden(KEYS);
            context::forget_hidden(MULTIPLE);
            context::forget_hidden(ACTOR);
        }
        Some(keys) => {
            context::add_hidden(KEYS, keys);
            context::add_hidden(MULTIPLE, snapshot.multiple);
            match &snapshot.actor {
                Some(actor) => context::add_hidden(ACTOR, actor),
                None => context::forget_hidden(ACTOR),
            }
        }
    }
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

/// The context now, as the code calling it sees it: its own scope's, else the context's (or,
/// while another future of the context runs a scope, the empty multi-team set).
#[must_use]
pub fn snapshot() -> ContextSnapshot {
    if !inside() {
        return ContextSnapshot::default();
    }
    let Some(registry) = Registry::ready() else {
        return hidden();
    };
    let own = registry.own_scope();
    let state = registry.lock();
    if let Some(id) = own {
        return state
            .live
            .iter()
            .find(|live| live.id == id)
            .map_or_else(contested, |live| live.snapshot.clone());
    }
    if state.live.is_empty() { hidden() } else { contested() }
}

/// Puts a snapshot back (outside an application, nothing happens).
pub fn restore(snapshot: &ContextSnapshot) {
    write(snapshot.clone());
}

/// Sets the context: the keys, whether they are a multi-team set, and the member they were
/// checked for. Unchecked: the actions decide who may. Inside a scope, it sets that scope's.
pub(crate) fn set(keys: &[TeamId], multiple: bool, actor: Option<&ModelRef>) {
    write(ContextSnapshot {
        keys: Some(keys.to_vec()),
        multiple,
        actor: actor.cloned(),
    });
}

/// Clears the context (inside a scope, that scope's).
pub(crate) fn clear() {
    write(ContextSnapshot::default());
}

fn write(snapshot: ContextSnapshot) {
    if !inside() {
        return;
    }
    let Some(registry) = Registry::ready() else {
        write_hidden(&snapshot);
        return;
    };
    let own = registry.own_scope();
    let mut state = registry.lock();
    if let Some(id) = own {
        if let Some(live) = state.live.iter_mut().find(|live| live.id == id) {
            live.snapshot = snapshot;
        }
    } else if state.live.is_empty() {
        write_hidden(&snapshot);
        return;
    } else {
        // Another future runs a scope: the context's own value comes back when the scopes end.
        state.base = Some(snapshot);
    }
    state.sync();
}

/// What code that can't tell its team apart sees: a multi-team set holding no team.
fn contested() -> ContextSnapshot {
    ContextSnapshot {
        keys: Some(Vec::new()),
        multiple: true,
        actor: None,
    }
}

/// Runs `work` in a scope of its own holding `snapshot` (see the module docs). Outside an
/// application it just runs `work`.
pub(crate) fn scoped<F: IntoFuture>(snapshot: ContextSnapshot, work: F) -> impl Future<Output = F::Output> {
    // Boxed at once: nested scopes would otherwise nest whole copies of each other's futures.
    let work = Box::pin(work.into_future());
    async move {
        if !inside() {
            return work.await;
        }
        let registry = Registry::shared().await;
        let parent = registry.own_scope();
        let id = registry.open(parent, snapshot);
        let _live = Live(Arc::clone(&registry), id);
        let scope = Scope {
            id,
            registry: Arc::clone(&registry),
        };
        Polled {
            work: Box::pin(SCOPE.scope(scope, work)),
            registry,
            id,
        }
        .await
    }
}

/// The scopes of one context. One per context (a request, a job, a command): `laravel::once`
/// keeps it, so a job's fresh context starts with none.
#[derive(Debug, Default)]
struct Registry {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    next: u64,
    /// The scopes running now, in the order they started.
    live: Vec<Entry>,
    /// The scopes whose future is being polled now, innermost last.
    polling: Vec<u64>,
    /// The context's own value, saved while scopes run.
    base: Option<ContextSnapshot>,
    /// What the hidden values hold while scopes run.
    written: Option<ContextSnapshot>,
}

#[derive(Debug)]
struct Entry {
    id: u64,
    parent: Option<u64>,
    snapshot: ContextSnapshot,
}

/// The scope a future runs in: its id in its context's registry.
#[derive(Debug, Clone)]
struct Scope {
    id: u64,
    registry: Arc<Registry>,
}

impl Registry {
    fn shared() -> impl Future<Output = Arc<Self>> {
        laravel::once(|| async { Arc::new(Self::default()) })
    }

    /// The registry of the current context. A context no scope ever ran in may have none yet:
    /// then the hidden values are the whole truth.
    fn ready() -> Option<Arc<Self>> {
        Self::shared().now_or_never()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The scope the calling future runs in, when it belongs to this context (a job run inline
    /// inside a scope has a context, and a registry, of its own).
    fn own_scope(self: &Arc<Self>) -> Option<u64> {
        SCOPE
            .try_with(|scope| Arc::ptr_eq(&scope.registry, self).then_some(scope.id))
            .ok()
            .flatten()
    }

    fn open(&self, parent: Option<u64>, snapshot: ContextSnapshot) -> u64 {
        let mut state = self.lock();
        if state.live.is_empty() {
            let base = hidden();
            state.written = Some(base.clone());
            state.base = Some(base);
        }
        state.next += 1;
        let id = state.next;
        state.live.push(Entry { id, parent, snapshot });
        state.sync();
        id
    }

    fn close(&self, id: u64) {
        let mut state = self.lock();
        state.live.retain(|live| live.id != id);
        state.polling.retain(|polled| *polled != id);
        state.sync();
    }

    fn poll_started(&self, id: u64) {
        let mut state = self.lock();
        state.polling.push(id);
        state.sync();
    }

    fn poll_ended(&self, id: u64) {
        let mut state = self.lock();
        if let Some(at) = state.polling.iter().rposition(|polled| *polled == id) {
            state.polling.remove(at);
        }
        state.sync();
    }
}

impl State {
    /// Whether the running scopes nest inside each other (one runs at a time), rather than run
    /// side by side.
    fn nested(&self) -> bool {
        let running = |id: u64| self.live.iter().any(|live| live.id == id);
        let roots = self
            .live
            .iter()
            .filter(|live| live.parent.is_none_or(|parent| !running(parent)))
            .count();
        let mut parents = std::collections::HashSet::new();
        let single_child = self
            .live
            .iter()
            .filter_map(|live| live.parent.filter(|parent| running(*parent)))
            .all(|parent| parents.insert(parent));
        roots == 1 && single_child
    }

    /// Writes what a job dispatched now carries into the hidden values.
    fn sync(&mut self) {
        if self.live.is_empty() {
            self.polling.clear();
            self.written = None;
            if let Some(base) = self.base.take() {
                write_hidden(&base);
            }
            return;
        }
        // The hidden values are shared by every future and task of the context, so they never
        // hold a scope's team: another task of the request could dispatch a job while the scope's
        // future is polled and hand it that team (a cross-tenant leak). A job dispatched inside a
        // scope carries the empty team set, and inside `without_context` no context at all.
        let suspended = self.polling.last().is_some_and(|id| {
            self.nested()
                && self
                    .live
                    .iter()
                    .any(|live| live.id == *id && live.snapshot.keys.is_none())
        });
        let target = if suspended {
            ContextSnapshot::default()
        } else {
            contested()
        };
        if self.written.as_ref() != Some(&target) {
            write_hidden(&target);
            self.written = Some(target);
        }
    }
}

/// Ends a scope when dropped: finished, failed, cancelled or panicking.
struct Live(Arc<Registry>, u64);

impl Drop for Live {
    fn drop(&mut self) {
        self.0.close(self.1);
    }
}

/// A scope's future: marks it polled while it runs, so a job dispatched inside a `without_context`
/// scope carries no context.
struct Polled<F> {
    work: Pin<Box<F>>,
    registry: Arc<Registry>,
    id: u64,
}

impl<F: Future> Future for Polled<F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> Poll<F::Output> {
        let this = &mut *self;
        this.registry.poll_started(this.id);
        let _ended = PollEnded(&this.registry, this.id);
        this.work.as_mut().poll(cx)
    }
}

struct PollEnded<'a>(&'a Registry, u64);

impl Drop for PollEnded<'_> {
    fn drop(&mut self) {
        self.0.poll_ended(self.1);
    }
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
