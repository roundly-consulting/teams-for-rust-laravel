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

#[laravel::test(app = common::create)]
async fn a_trashed_join_request_can_not_be_decided(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (admin, bob, carol) = (user("admin").await?, user("bob").await?, user("carol").await?);
    let team = acme().await?;
    let requests = for_team(&team).join_requests();
    let mut approved = requests.open(&reference(&bob)).await?;
    approved.trash().await?;
    let error = requests.approve(&approved, &reference(&admin), None).await;
    assert!(
        matches!(error, Err(TeamsError::JoinRequestNotPending { .. })),
        "{error:?}"
    );
    let mut denied = requests.open(&reference(&carol)).await?;
    denied.trash().await?;
    let error = requests.deny(&denied, &reference(&admin)).await;
    assert!(
        matches!(error, Err(TeamsError::JoinRequestNotPending { .. })),
        "{error:?}"
    );
    assert!(!for_team(&team).members().has(&reference(&bob)).await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn pruning_also_removes_trashed_decided_requests(app: Application) -> laravel::Result<()> {
    let (admin, bob) = (user("admin").await?, user("bob").await?);
    let team = acme().await?;
    let request = for_team(&team).join_requests().open(&reference(&bob)).await?;
    let mut denied = for_team(&team)
        .join_requests()
        .deny(&request, &reference(&admin))
        .await?;
    denied.trash().await?;
    app.travel(40.days());
    assert_eq!(join_requests().prune().await?, 1);
    assert_eq!(JoinRequest::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn the_recheck_needs_a_member_model() {
    let error = common::configure_with(
        &[("TEAMS_CONTEXT_RECHECK_QUEUED_JOBS", "true")],
        teams_for_rust_laravel::TeamsServiceProvider::new().scoped::<Project>(),
    )
    .create()
    .boot()
    .await
    .err()
    .map_or_default(|error| error.to_string());
    assert!(error.contains("member"), "{error}");
}

fn rechecking() -> Application {
    common::create_with(&[("TEAMS_CONTEXT_RECHECK_QUEUED_JOBS", "true")])
}

#[laravel::test(app = rechecking)]
async fn an_unregistered_member_type_is_a_configuration_error(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let team = acme().await?;
    teams().await?.set_current(Some(&team)).await?;
    laravel::context::add_hidden(
        teams_for_rust_laravel::context::ACTOR,
        serde_json::json!({"type": "robot", "id": 1}),
    );
    let error = scoped::<Project>().await.err();
    assert!(
        matches!(error, Some(TeamsError::InvalidConfiguration(ref message)) if message.contains("robot")),
        "{error:?}"
    );
    Ok(())
}

fn fails(assertion: impl FnOnce()) {
    assert!(
        catch_unwind(AssertUnwindSafe(assertion)).is_err(),
        "the assertion passed"
    );
}

#[laravel::test(app = common::create)]
async fn the_fake_compares_members_by_their_canonical_key(app: Application) -> laravel::Result<()> {
    let fake = TeamsFake::new();
    app.swap_as(fake.clone() as Arc<dyn TeamsApi>);
    let (owner, dave, eve) = (user("owner").await?, user("dave").await?, user("eve").await?);
    let team = teams()
        .await?
        .create_team(CreateTeam::new("Acme").owner(reference(&owner)))
        .await?;
    let text = |id: i64| ModelRef::new("user", id.to_string());

    for_team(&team).members().add(&reference(&dave), "member").await?;
    for_team(&team).transfer_ownership_to(&text(dave.id)).await?;
    fake.assert_ownership_transferred(&team, Some(&reference(&dave)));

    let invite = for_team(&team).invites().create("member").await?;
    invites().accept(&invite, &text(eve.id), None).await?;
    fake.assert_invite_accepted(Some(&invite), Some(&reference(&eve)));

    let bob = user("bob").await?;
    for_team(&team).join_requests().open(&text(bob.id)).await?;
    fake.assert_join_requested(&team, Some(&reference(&bob)));
    fails(|| fake.assert_join_requested(&team, Some(&reference(&eve))));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn unique_in_team_ignores_trashed_rows(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let team = acme().await?;
    let mut rocket = run_as(&team, async {
        create!(Project {
            name: "rocket",
            slug: Some("rocket".to_owned()),
            ..
        })
        .await
    })
    .await??;
    let rule = UniqueInTeam::<Project>::new("slug").in_team(&team);
    assert!(!rule.passes("rocket").await?);
    run_as(&team, async {
        laravel::model::update!(rocket {
            deleted_at: Some(laravel::now().timestamp()),
        })
        .await
    })
    .await??;
    assert!(rule.passes("rocket").await?, "a trashed row frees the value, as PHP");
    Ok(())
}
