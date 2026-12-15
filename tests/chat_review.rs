//! Findings from the claude.ai chat review (2026-12-15), each pinned by the scenario that showed it.

// Integer host keys and a free team key type: the `uuid-keys` / `ulid-keys` / `uuid-ids` /
// `ulid-ids` builds run tests/string_keys.rs.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use common::{Project, reference, user};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use teams_for_rust_laravel::data::CreateTeam;
use teams_for_rust_laravel::{
    JoinRequest, Team, TeamsApi, TeamsError, TeamsFake, UniqueInTeam, for_team, invites, join_requests, run_as, scoped,
    teams,
};

async fn acme() -> Result<Team, TeamsError> {
    teams().await?.create_team(CreateTeam::new("Acme")).await
}

#[test]
fn the_policy_stub_imports_only_the_teams_crate() {
    let stub = include_str!("../resources/stubs/team_policy.rs.stub");
    assert!(!stub.contains("package_toolkit_for_rust_laravel"), "{stub}");
    assert!(
        stub.contains("use teams_for_rust_laravel::{ModelRef, Team, gate};"),
        "{stub}"
    );
}

fn fails(assertion: impl FnOnce()) {
    assert!(
        catch_unwind(AssertUnwindSafe(assertion)).is_err(),
        "the assertion passed"
    );
}
