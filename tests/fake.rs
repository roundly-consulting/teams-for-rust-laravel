//! `TeamsFake`: swapped in for the contract, it still performs every operation and records the
//! successful ones for the PHP twin's assertions.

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

use approvals_for_rust_laravel::GivesApprovals;
use common::{reference, user};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use teams_for_rust_laravel::data::{AddMember, CreateTeam, DefineTeamRole};
use teams_for_rust_laravel::{
    Team, TeamOperation, TeamsApi, TeamsFake, for_team, invites, join_requests, members, teams,
};

fn swap(app: &Application) -> Arc<TeamsFake> {
    let fake = TeamsFake::new();
    app.swap_as(fake.clone() as Arc<dyn TeamsApi>);
    fake
}

#[track_caller]
fn fails(assertion: impl FnOnce()) {
    assert!(
        catch_unwind(AssertUnwindSafe(assertion)).is_err(),
        "the assertion passed"
    );
}

fn nested() -> Application {
    common::create_with(&[("TEAMS_NESTING", "true"), ("TEAMS_PER_TEAM_ROLES", "true")])
}

// One linear pass over every assertion pair, as the PHP twin's fake test runs them.
#[allow(clippy::too_many_lines)]
#[laravel::test(app = nested)]
async fn it_records_and_still_performs(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let fake = swap(&app);
    fake.assert_nothing_recorded();
    fake.assert_nothing_created();
    fake.assert_nothing_added();
    fake.assert_nothing_removed();
    fake.assert_no_role_changed();
    fake.assert_nothing_invited();
    fake.assert_nothing_resent();
    fake.assert_nothing_revoked();
    fake.assert_nothing_accepted();
    fake.assert_nothing_requested();
    fake.assert_nothing_approved();
    fake.assert_nothing_denied();
    fake.assert_nothing_defined();
    fake.assert_nothing_moved();
    fake.assert_nothing_transferred();
    fake.assert_nothing_notified();
    fake.assert_nothing_pruned();

    let (owner, bob, carol, dave) = (
        reference(&user("owner").await?),
        reference(&user("bob").await?),
        reference(&user("carol").await?),
        reference(&user("dave").await?),
    );
    let team = teams()
        .await?
        .create_team(CreateTeam::new("Acme").owner(owner.clone()))
        .await?;
    assert!(
        Team::find(team.id.clone()).await?.is_some(),
        "the team was really created"
    );
    fake.assert_team_created(None);
    fake.assert_team_created(Some("Acme"));
    fails(|| fake.assert_team_created(Some("Globex")));
    fails(|| fake.assert_nothing_created());
    fails(|| fake.assert_nothing_recorded());

    let handle = for_team(&team);
    // "05" is not a spelling of 5: it would let one member answer to many keys.
    let padded = ModelRef::new("user", format!("0{}", bob.id));
    handle.members().add(&bob, "member").await?;
    fails(|| fake.assert_member_added(&team, &padded, Some("member")));
    fake.assert_member_added(&team, &ModelRef::new("user", bob.id.to_string()), Some("member"));
    fake.assert_member_added(&team, &bob, None);
    fails(|| fake.assert_member_added(&team, &bob, Some("admin")));
    fake.assert_member_not_added(&team, &carol);
    fails(|| fake.assert_member_not_added(&team, &bob));
    fails(|| fake.assert_nothing_added());

    handle.members().change_role(&bob, "admin").await?;
    fake.assert_role_changed(&team, &bob, Some("admin"));
    fails(|| fake.assert_role_changed(&team, &bob, Some("viewer")));
    fails(|| fake.assert_no_role_changed());

    handle.members().remove(&bob).await?;
    fake.assert_member_removed(&team, &bob);
    fails(|| fake.assert_member_removed(&team, &carol));
    fails(|| fake.assert_nothing_removed());

    let invite = handle
        .invites()
        .create_with(teams_for_rust_laravel::data::CreateInvite::new("member").email("jane@acme.test"))
        .await?;
    fake.assert_invite_created(&team, Some("jane@acme.test"));
    fake.assert_invite_created(&team, None);
    fails(|| fake.assert_invite_created(&team, Some("joe@acme.test")));
    fails(|| fake.assert_nothing_invited());
    let invite = handle.invites().resend(&invite).await?;
    fake.assert_invite_resent(&invite);
    fails(|| fake.assert_nothing_resent());
    invites().accept(&invite, &carol, Some("jane@acme.test")).await?;
    fake.assert_invite_accepted(Some(&invite), Some(&carol));
    fake.assert_invite_accepted(None, None);
    fails(|| fake.assert_invite_accepted(None, Some(&dave)));
    fails(|| fake.assert_nothing_accepted());
    let other = handle.invites().create("member").await?;
    handle.invites().revoke(&other).await?;
    fake.assert_invite_revoked(&other);
    fails(|| fake.assert_invite_revoked(&invite));
    fails(|| fake.assert_nothing_revoked());

    let request = handle.join_requests().open(&dave).await?;
    fake.assert_join_requested(&team, Some(&dave));
    fake.assert_join_requested(&team, None);
    fails(|| fake.assert_join_requested(&team, Some(&owner)));
    fails(|| fake.assert_nothing_requested());
    handle.join_requests().approve(&request, &owner, None).await?;
    fake.assert_join_request_approved(&request, Some(&owner));
    fails(|| fake.assert_join_request_approved(&request, Some(&dave)));
    fails(|| fake.assert_nothing_approved());
    let eve = reference(&user("eve").await?);
    let denied = handle.join_requests().open(&eve).await?;
    handle.join_requests().deny(&denied, &owner).await?;
    fake.assert_join_request_denied(&denied, None);
    fails(|| fake.assert_join_request_denied(&request, None));
    fails(|| fake.assert_nothing_denied());

    handle.roles().define("editor", "Editor", ["posts.edit"], "").await?;
    fake.assert_role_defined(&team, Some("editor"));
    fails(|| fake.assert_role_defined(&team, Some("auditor")));
    fails(|| fake.assert_nothing_defined());
    let _ = DefineTeamRole::new("x", "X");

    let parent = teams().await?.create_team(CreateTeam::new("Holding")).await?;
    handle.move_under(&parent).await?;
    fake.assert_team_moved(&team, Some(&parent));
    fake.assert_team_moved(&team, None);
    fails(|| fake.assert_team_moved(&parent, None));
    fails(|| fake.assert_nothing_moved());

    handle.transfer_ownership_to(&dave).await?;
    fake.assert_ownership_transferred(&team, Some(&dave));
    fake.assert_ownership_transferred(&team, None);
    fails(|| fake.assert_ownership_transferred(&team, Some(&eve)));
    fails(|| fake.assert_nothing_transferred());

    handle
        .members()
        .add_with(AddMember::new(eve.clone(), "member").expires_at(laravel::now().timestamp() + 24.hours()))
        .await?;
    members().notify_expiring(None).await?;
    fake.assert_expiring_members_notified();
    fails(|| fake.assert_nothing_notified());

    invites().prune().await?;
    fake.assert_invites_pruned();
    members().prune().await?;
    fake.assert_members_pruned();
    join_requests().expire().await?;
    fake.assert_join_requests_expired();
    join_requests().prune().await?;
    fails(|| fake.assert_nothing_pruned());

    assert_eq!(fake.recorded(Some(TeamOperation::AddMember)).len(), 2);
    assert!(fake.recorded(None).len() > 20);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_refused_operation_is_not_recorded(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    let api = teams().await?;
    let mine = api.create_team(CreateTeam::new("Mine")).await?;
    let theirs = api.create_team(CreateTeam::new("Theirs")).await?;
    let invite = for_team(&theirs).invites().create("member").await?;
    assert!(for_team(&mine).invites().revoke(&invite).await.is_err());
    fake.assert_nothing_revoked();
    let mut stale = invite.clone();
    update!(stale {
        expires_at: laravel::now().timestamp() - 1.second()
    })
    .await?;
    assert!(
        invites()
            .accept(&stale, &reference(&user("bob").await?), None)
            .await
            .is_err()
    );
    fake.assert_nothing_accepted();
    Ok(())
}

fn with_approvals() -> Application {
    common::create_with(&[("TEAMS_APPROVALS", "true")])
}

#[laravel::test(app = with_approvals)]
async fn it_records_decisions_driven_by_the_approvals_engine(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    let admin = user("admin").await?;
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let request = for_team(&team)
        .join_requests()
        .require_approval_from([reference(&admin)])
        .open(&reference(&user("bob").await?))
        .await?;
    admin.approve(&request.reference(), None).await?;
    fake.assert_join_request_approved(&request, Some(&reference(&admin)));
    Ok(())
}
