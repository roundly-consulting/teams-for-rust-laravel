# Changelog

All notable changes to `teams-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-17

### Changed

- Builds on Laravel Rust 0.4 (`laravel-rust = "0.4"`) and the 0.2 roundly crates.
- **Breaking:** with `ulid-keys`, `HostKey` is the framework's `laravel::str::Ulid` (lower case, as PHP's
  `HasUlids` stores it) instead of the toolkit's removed `LowerUlid`. Keys still read all lower or all
  upper case; mixed case is still refused.
- Jobs still never inherit a `run_as` team: Laravel Rust 0.4 has no per-dispatch context hook either, so the
  fail-closed behaviour stays.

## 0.1.0 - 2026-12-16

### Changed

- Builds on Laravel Rust 0.3 (`laravel-rust = "0.3"`); migrations take 0.3's `Transaction`. With the lower crates on 0.3, a member model that gives approvals (`GivesApprovals`) also implements the toolkit's `SoftDeletable`.
- ULID host keys (`ulid-keys`, owner Q28): `HostKey` is the toolkit's `LowerUlid`, so the member, owner, inviter, requester and responder columns are bound and stored lower case, as PHP's `HasUlids` writes them. References print lower case and still read either case (mixed case is refused). ULID teams (`ulid-ids`) reach options, contacts and the permission scopes lower case, the spelling the teams table already held. Rows an earlier build stored upper case need a one-time `lower(...)` update.
- Soft deletes go through the toolkit's shared `SoftDeletable` (owner Q25, re-exported as `teams_for_rust_laravel::SoftDeletable`): `HasTeams` and `ScopedToTeam` require it, and their own `DELETED_AT` constants are gone. Declare the column once, `impl SoftDeletable for User { const DELETED_AT: Option<&'static str> = Some("deleted_at"); }` (or `impl SoftDeletable for Project {}` without soft deletes): a trashed member fails the context recheck and trashed rows free a `UniqueInTeam` value, as PHP's `SoftDeletes` scope does. `scoped::<M>()` still returns trashed rows; chain `without_trashed`.
- **Security (owner Q39):** jobs never inherit a `run_as` team. The hidden context is shared by every future and task of a request, so a scope's team there could reach a job another task dispatched at that moment (a cross-tenant leak). While any scope runs, a dispatched job now carries the empty team set and scopes to nothing (inside `without_context`: no context, as before). A parity break with PHP: give the job its team as data and call `run_as` inside `handle`.
- The owner shortcut needs a live membership and a team that is not trashed (owner Q18, as PHP's `Team::ownerCanAct`): `gate::owns`, `gate::before` and the owner ability in `gate::check` refuse an owner removed as a member and the owner of a trashed team, and `gate::check` grants nothing on a trashed team. `gate::before` and `gate::owns` are now `async` and return `Result`; the `teams:policy` stub awaits them.
- `TeamsError::InviteEmailMismatch` is a unit variant and its message no longer names the invited address (owner Q17; en + sk, as PHP).

### Fixed

- The `teams:policy` stub imports `ModelRef` from teams-for-rust-laravel, so it compiles without a direct toolkit dependency.
- A trashed join request can't be approved or denied (`JoinRequestNotPending`, as PHP); pruning removes trashed decided requests too.
- With `TEAMS_CONTEXT_RECHECK_QUEUED_JOBS` on, the boot refuses a provider without a member model, and a context member of an unregistered type is an `InvalidConfiguration` error instead of `ContextActorMissing`.
- `UniqueInTeam` ignores trashed rows of a model whose `SoftDeletable` impl declares `DELETED_AT`, as PHP's rule keeps the soft-delete scope.

### Added

- Teams with owners, members, roles and permissions: the Rust twin of `teams-for-laravel` 2.4.0, on the
  same tables (`teams.primary_key_type` bigint, uuid or ulid).
- Single-use (or n-use) invites with an atomic accept, email matching, resend, revoke and pruning.
- Join requests with open / request / invite-only policies, seat caps, expiry and optional approval rounds
  through approvals-for-rust-laravel.
- Nested teams with a depth limit, cycle guard and roles inherited down the tree.
- Per-team data isolation: the `ScopedToTeam` read root that fails closed, write guards, the
  `SetTeamContext` middleware, `run_as` / `without_context` / `without_team_scope`, and the team context in
  queued jobs with an optional membership recheck.
- Array, database and cached role providers, per-team role overrides, the permission registry and gate
  helpers.
- The `permissions` feature: team-scoped grants through permissions-for-rust-laravel.
- Team settings (options), contacts, addresses and connections handles.
- Commands `teams:roles`, `teams:permissions`, `teams:invites:prune`, `teams:invites:resend`,
  `teams:members:prune`, `teams:members:expiring`, `teams:join-requests:prune`, `teams:join-requests:purge`,
  `teams:policy` and `teams:doctor`.
- `TeamsFake` with the PHP twin's assertions; English and Slovak messages.
- UUID and ULID host keys (`teams.key_type`): the `uuid-keys` / `ulid-keys` features type the owner,
  member, inviter, requester and responder columns, forward to permissions' holder keys, and the boot
  stops when `TEAMS_KEY_TYPE` names another type.
- The `uuid-ids` / `ulid-ids` features: UUID or ULID teams own settings (options), contacts and the
  bridge's permission scopes (forwarded as options / contacts `*-keys` and permissions `*-scope-keys`).
