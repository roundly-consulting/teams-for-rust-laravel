//! Teams for Laravel Rust: teams with members, roles and permissions, invites, join requests,
//! nested teams and per-team data isolation.
//!
//! The public API comes in three layers that run the same code:
//!
//! - [`teams()`] (and [`for_team`], [`invites`], [`members`], [`join_requests`]): the facade
//!   stand-in, resolving the [`TeamsApi`] contract from the container (a test swaps in
//!   [`TeamsFake`]);
//! - [`TeamsManager`]: the contract's implementation, for dependency injection;
//! - [`actions`]: the use cases themselves.
//!
//! Register [`TeamsServiceProvider`] in your application, naming your member model and your
//! team-scoped models:
//!
//! ```ignore
//! Application::configure().with_providers(|providers| {
//!     providers.add(TeamsServiceProvider::new().member::<User>().scoped::<Project>());
//! });
//! ```
//!
//! # Tenancy
//!
//! Laravel Rust has no global scopes, so isolation is explicit and fails closed:
//!
//! - read a team-scoped model through [`scoped::<M>()`](scoped), never `M::query()`: without a
//!   team context it matches no rows (or errors, with `TEAMS_SCOPING_WITHOUT_CONTEXT=throw`);
//! - call [`stamp_team`], [`guard_update`] and [`guard_delete`] from the model's hooks, so a
//!   row is written to, moved within and deleted from the current team only;
//! - the context lives in hidden context values, so a job dispatched inside a request carries
//!   the request's own team; add [`restore_team_context`] to a job to check the member again
//!   before it runs. A [`run_as`] team is never carried (a job dispatched inside scopes to
//!   nothing): give the job its team as data and call `run_as` inside `handle`.

// The manager's async blocks nest deep enough to pass rustc 1.99's default query depth.
#![recursion_limit = "256"]

use std::future::IntoFuture;

pub mod actions;
#[cfg(feature = "permissions")]
mod bridge;
mod commands;
mod config;
pub mod context;
mod contract;
pub mod data;
mod enums;
mod error;
pub mod events;
mod fake;
pub mod gate;
mod handles;
mod helper;
mod hierarchy;
mod host;
mod jobs;
mod key;
mod listeners;
mod manager;
mod middleware;
pub mod models;
mod provider;
mod recheck;
mod roles;
mod rules;
mod schema;
mod scoping;
mod settings;
mod support;
pub mod testing;
mod traits;

#[cfg(feature = "permissions")]
pub use bridge::{MemberGrants, with_ambient_scopes};
pub use config::TeamsConfig;
pub use contract::TeamsApi;
pub use enums::{JoinPolicy, JoinRequestStatus, TeamOperation};
pub use error::TeamsError;
pub use fake::{OperationContext, RecordedTeamOperation, TeamsFake};
pub use handles::{Invites, JoinRequests, Members, TeamHandle, TeamInvites, TeamJoinRequests, TeamMembers, TeamRoles};
pub use helper::{for_team, invites, join_requests, members, run_as, teams, without_context};
pub use host::HostModels;
pub use jobs::{clear_team_context, restore_team_context};
pub use key::{HostKey, InvalidTeamId, KeyType, TeamId, host_key_type, sibling_team_key_type};
pub use manager::TeamsManager;
pub use middleware::SetTeamContext;
pub use models::{Invite, JoinRequest, Member, RoleDefinition, Team, TeamRole};
pub use provider::TeamsServiceProvider;
pub use roles::{
    CachedRoleProvider, DatabaseRoleProvider, InMemoryRoleProvider, Permission, PermissionRegistry, Role, RoleProvider,
};
pub use rules::UniqueInTeam;
pub use schema::{team_column, team_scope};
pub use scoping::{
    ScopedModel, ScopedModels, ScopedToTeam, TeamField, guard_delete, guard_update, scoped, scoped_for, scoped_model,
    stamp_team,
};
pub use settings::{DefaultMemberRole, JoinPolicySetting, MaxSeats, RequireApprovalToJoin, TeamSettings};
pub use traits::{BelongsToTeam, HasTeams};

// Hosts pass members (`ModelRef`), implement the contracts such as `RoleProvider` (`async_trait`)
// and read the enums' labels (`Helpers`) without adding the toolkit or the enums crate themselves.
pub use enums_for_rust_laravel::Helpers;
pub use package_toolkit_for_rust_laravel::async_trait;
pub use package_toolkit_for_rust_laravel::database::SoftDeletable;
pub use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

/// The translation namespace: `teams::errors.context_missing`.
pub const NAMESPACE: &str = "teams";

/// Runs `work` with team scoping off: [`scoped`] reads see every team's rows and the write
/// guards let everything through. For admin tooling and seeders; keep it greppable.
pub async fn without_team_scope<F: IntoFuture>(work: F) -> F::Output {
    context::without_team_scope(work).await
}
