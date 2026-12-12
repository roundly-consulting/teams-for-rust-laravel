//! The permissions bridge (feature `permissions`, `TEAMS_PERMISSIONS_BRIDGE`): grants scoped to
//! a team, the union with membership roles, the ambient scope and the cleanup.
#![cfg(feature = "permissions")]
// Integer host keys and a free team key type: the `uuid-keys` / `ulid-keys` / `uuid-ids` /
// `ulid-ids` builds run tests/string_keys.rs.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use common::{User, reference, user};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use permissions_for_rust_laravel::{Holder, permissions};
use teams_for_rust_laravel::data::{AddMember, CreateTeam};
use teams_for_rust_laravel::{Team, TeamsApi, TeamsError, TeamsFake, for_team, members, teams, with_ambient_scopes};

fn bridged() -> Application {
    common::create_with(&[
        ("TEAMS_PERMISSIONS_BRIDGE", "true"),
        ("PERMISSIONS_ASSIGNMENTS", "true"),
    ])
}

fn bridged_nested() -> Application {
    common::create_with(&[
        ("TEAMS_PERMISSIONS_BRIDGE", "true"),
        ("PERMISSIONS_ASSIGNMENTS", "true"),
        ("TEAMS_NESTING", "true"),
        ("TEAMS_INHERIT_ROLES_DOWN", "true"),
    ])
}

struct Setup {
    user: User,
    team: Team,
    other: Team,
}

async fn setup() -> laravel::Result<Setup> {
    let api = permissions().await?;
    for name in ["posts.edit", "posts.publish", "posts.review"] {
        api.permission(name).await?;
    }
    for name in ["reviewer", "editor"] {
        api.role(name).await?;
    }
    let user = user("member").await?;
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let other = teams().await?.create_team(CreateTeam::new("Globex")).await?;
    for_team(&team).members().add(&reference(&user), "user").await?;
    for_team(&other).members().add(&reference(&user), "user").await?;
    Ok(Setup { user, team, other })
}

async fn names(team: &Team, member: &ModelRef) -> Result<Vec<String>, TeamsError> {
    let mut names: Vec<String> = for_team(team)
        .members()
        .grant(member)
        .assignments()
        .await?
        .into_iter()
        .map(|assignment| assignment.name)
        .collect();
    names.sort();
    Ok(names)
}

#[laravel::test(app = bridged)]
async fn a_grant_counts_beside_the_membership_role(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let Setup { user, team, other } = setup().await?;
    let member = reference(&user);
    assert!(!team.member_has_permission(&member, "posts.edit").await?);
    for_team(&team)
        .members()
        .grant(&member)
        .give_permission_to(["posts.edit"])
        .await?;
    for_team(&team)
        .members()
        .grant(&member)
        .assign_role(["reviewer"])
        .await?;
    assert!(team.member_has_permission(&member, "posts.edit").await?);
    assert!(team.member_has_role(&member, "reviewer").await?);
    assert!(team.member_has_role(&member, "user").await?);
    assert!(!other.member_has_permission(&member, "posts.edit").await?);
    assert!(!other.member_has_role(&member, "reviewer").await?);
    let grants = for_team(&team).members().grant(&member);
    assert!(grants.has_role("reviewer").await?);
    assert!(grants.has_permission_to("posts.edit").await?);
    assert!(!grants.has_role("editor").await?);
    Ok(())
}

#[laravel::test(app = bridged)]
async fn grants_end_with_the_membership_unless_told_otherwise(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let Setup { user, team, .. } = setup().await?;
    let member = reference(&user);
    let expiry = laravel::now().timestamp() + (30 * 24).hours();
    for_team(&team)
        .members()
        .add_with(AddMember::new(member.clone(), "user").expires_at(expiry))
        .await?;
    for_team(&team)
        .members()
        .grant(&member)
        .assign_role(["reviewer"])
        .await?;
    let week = laravel::now().timestamp() + (7 * 24).hours();
    for_team(&team)
        .members()
        .grant(&member)
        .until(Some(week))
        .assign_role(["editor"])
        .await?;
    for_team(&team)
        .members()
        .grant(&member)
        .until(None)
        .give_permission_to(["posts.edit"])
        .await?;
    let tomorrow = laravel::now().timestamp() + 24.hours();
    for_team(&team)
        .members()
        .grant(&member)
        .from(Some(tomorrow))
        .give_permission_to(["posts.publish"])
        .await?;
    let ends: Vec<(String, Option<i64>, Option<i64>)> = for_team(&team)
        .members()
        .grant(&member)
        .assignments()
        .await?
        .into_iter()
        .map(|grant| {
            (
                grant.name,
                grant.valid_from.map(laravel::time::Timestamp::as_second),
                grant.valid_until.map(laravel::time::Timestamp::as_second),
            )
        })
        .collect();
    assert!(
        ends.contains(&("reviewer".into(), None, Some(expiry.as_second()))),
        "{ends:?}"
    );
    assert!(
        ends.contains(&("editor".into(), None, Some(week.as_second()))),
        "{ends:?}"
    );
    assert!(ends.contains(&("posts.edit".into(), None, None)), "{ends:?}");
    assert!(
        ends.contains(&(
            "posts.publish".into(),
            Some(tomorrow.as_second()),
            Some(expiry.as_second())
        )),
        "{ends:?}"
    );
    assert!(
        !for_team(&team)
            .members()
            .grant(&member)
            .has_permission_to("posts.publish")
            .await?
    );
    app.travel(25.hours());
    assert!(
        for_team(&team)
            .members()
            .grant(&member)
            .has_permission_to("posts.publish")
            .await?
    );
    Ok(())
}

#[laravel::test(app = bridged)]
async fn only_an_unexpired_member_of_the_team_is_granted(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let Setup { team, other, .. } = setup().await?;
    let stranger = reference(&common::user("stranger").await?);
    let refused = for_team(&team)
        .members()
        .grant(&stranger)
        .assign_role(["reviewer"])
        .await;
    assert!(matches!(refused, Err(TeamsError::MemberNotFound { .. })), "{refused:?}");
    let outsider = reference(&user("outsider").await?);
    for_team(&other).members().add(&outsider, "user").await?;
    let refused = for_team(&team)
        .members()
        .grant(&outsider)
        .give_permission_to(["posts.edit"])
        .await;
    assert!(matches!(refused, Err(TeamsError::MemberNotFound { .. })));
    let lapsed = reference(&user("lapsed").await?);
    for_team(&team)
        .members()
        .add_with(AddMember::new(lapsed.clone(), "user").expires_at(laravel::now().timestamp() - 1.minute()))
        .await?;
    let refused = for_team(&team).members().grant(&lapsed).assign_role(["reviewer"]).await;
    assert!(matches!(refused, Err(TeamsError::MemberNotFound { .. })));
    Ok(())
}

#[laravel::test(app = bridged)]
async fn syncs_removes_and_forgets_within_the_team(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let Setup { user, team, other } = setup().await?;
    let member = reference(&user);
    for_team(&other)
        .members()
        .grant(&member)
        .assign_role(["reviewer"])
        .await?;
    let grants = for_team(&team).members().grant(&member);
    grants.assign_role(["reviewer", "editor"]).await?;
    grants.sync_roles(["editor"]).await?;
    grants.give_permission_to(["posts.edit"]).await?;
    grants.sync_permissions(["posts.publish"]).await?;
    assert_eq!(names(&team, &member).await?, ["editor", "posts.publish"]);
    assert!(for_team(&other).members().grant(&member).has_role("reviewer").await?);

    grants.assign_role(["reviewer"]).await?;
    grants.give_permission_to(["posts.edit"]).await?;
    grants.remove_role(["editor"]).await?;
    grants.revoke_permission_to(["posts.publish"]).await?;
    assert_eq!(names(&team, &member).await?, ["posts.edit", "reviewer"]);
    grants.forget_all_authorization().await?;
    assert_eq!(names(&team, &member).await?, [] as [std::string::String; 0]);
    assert_eq!(names(&other, &member).await?, ["reviewer"]);
    Ok(())
}

#[laravel::test(app = bridged)]
async fn removal_prune_and_revival_forget_the_teams_grants(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let Setup { user, team, other } = setup().await?;
    let member = reference(&user);
    for name in [&team, &other] {
        for_team(name)
            .members()
            .grant(&member)
            .assign_role(["reviewer"])
            .await?;
    }
    for_team(&team).members().remove(&member).await?;
    assert_eq!(names(&team, &member).await?, [] as [std::string::String; 0]);
    assert_eq!(names(&other, &member).await?, ["reviewer"]);

    // A lapsed membership revived starts afresh.
    let mut seat = other.find_member(&member).await?.ok_or_else(|| laravel::abort(500))?;
    update!(seat {
        expires_at: Some(laravel::now().timestamp() - 24.hours())
    })
    .await?;
    for_team(&other).members().add(&member, "user").await?;
    assert_eq!(names(&other, &member).await?, [] as [std::string::String; 0]);

    // A pruned membership is forgotten too.
    for_team(&other)
        .members()
        .grant(&member)
        .assign_role(["reviewer"])
        .await?;
    let mut seat = other.find_member(&member).await?.ok_or_else(|| laravel::abort(500))?;
    update!(seat {
        expires_at: Some(laravel::now().timestamp() - (400 * 24).hours())
    })
    .await?;
    members().prune().await?;
    assert_eq!(names(&other, &member).await?, [] as [std::string::String; 0]);

    // What was granted ahead of a brand-new membership stays, also on an idempotent re-add.
    let newcomer = reference(&common::user("newcomer").await?);
    permissions_for_rust_laravel::grants(Holder::roles(newcomer.clone()))
        .in_scope(ModelRef::new("team", team.id.as_int().unwrap_or_default()))
        .assign_role(["reviewer"])
        .await?;
    for_team(&team).members().add(&newcomer, "user").await?;
    for_team(&team).members().add(&newcomer, "admin").await?;
    assert!(team.member_has_role(&newcomer, "reviewer").await?);
    Ok(())
}

#[laravel::test(app = bridged)]
async fn a_hard_deleted_team_takes_its_grants_along(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let Setup { user, team, other } = setup().await?;
    let member = reference(&user);
    for name in [&team, &other] {
        for_team(name)
            .members()
            .grant(&member)
            .assign_role(["reviewer"])
            .await?;
    }
    let scope = ModelRef::new("team", team.id.as_int().unwrap_or_default());
    team.clone().delete().await?;
    let left = permissions_for_rust_laravel::grants(Holder::roles(member.clone()))
        .in_scope(scope)
        .assignments()
        .await?;
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(names(&other, &member).await?, ["reviewer"]);
    Ok(())
}

#[laravel::test(app = bridged)]
async fn the_ambient_scope_is_the_current_team_only(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let Setup { user, team, other } = setup().await?;
    let member = reference(&user);
    for_team(&team)
        .members()
        .grant(&member)
        .give_permission_to(["posts.edit"])
        .await?;
    let can = || async {
        permissions_for_rust_laravel::gate::check_holder(Holder::roles(member.clone()), "posts.edit", None)
            .await
            .map(|verdict| verdict == Some(true))
    };
    assert!(!with_ambient_scopes(&member, can()).await??);
    let api = teams().await?;
    api.switch_to(&team, Some(&member)).await?;
    assert!(with_ambient_scopes(&member, can()).await??);
    api.switch_to(&other, Some(&member)).await?;
    assert!(!with_ambient_scopes(&member, can()).await??);
    // Several teams at once: no ambient scope.
    api.set_current_many(&[team.clone(), other.clone()], Some(&member))
        .await?;
    assert!(!with_ambient_scopes(&member, can()).await??);
    // A stranger in the team's context gets none either.
    let stranger = reference(&common::user("stranger").await?);
    permissions_for_rust_laravel::grants(Holder::roles(stranger.clone()))
        .in_scope(ModelRef::new("team", team.id.as_int().unwrap_or_default()))
        .give_permission_to(["posts.edit"])
        .await?;
    api.set_current(Some(&team)).await?;
    let stranger_can =
        permissions_for_rust_laravel::gate::check_holder(Holder::roles(stranger.clone()), "posts.edit", None);
    assert_eq!(with_ambient_scopes(&stranger, stranger_can).await??, None);
    Ok(())
}

#[laravel::test(app = bridged)]
async fn the_ambient_scope_follows_the_context_it_was_computed_for(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let Setup { user, team, other } = setup().await?;
    let member = reference(&user);
    for_team(&team)
        .members()
        .grant(&member)
        .give_permission_to(["posts.edit"])
        .await?;
    let can = || async {
        permissions_for_rust_laravel::gate::check_holder(Holder::roles(member.clone()), "posts.edit", None)
            .await
            .map(|verdict| verdict == Some(true))
    };
    let api = teams().await?;
    api.switch_to(&team, Some(&member)).await?;
    let (route, inside_other, after_switch) = with_ambient_scopes(&member, async {
        let route = can().await?;
        // Inside `run_as(other)`, a scope-less check answers for `other`, not the route's team.
        let inside_other = teams_for_rust_laravel::run_as(&other, can()).await??;
        // After a switch, the route team's grants no longer apply either.
        api.switch_to(&other, Some(&member)).await?;
        let after_switch = can().await?;
        Ok::<_, laravel::Error>((route, inside_other, after_switch))
    })
    .await??;
    assert!(route);
    assert!(!inside_other);
    assert!(!after_switch);
    // And a team the member can edit in is answered inside its own `run_as`.
    api.switch_to(&other, Some(&member)).await?;
    let inside_team = with_ambient_scopes(&member, teams_for_rust_laravel::run_as(&team, can())).await???;
    assert!(inside_team);
    Ok(())
}

#[laravel::test(app = bridged_nested)]
async fn the_ambient_scope_includes_the_teams_above(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let Setup { user, team, .. } = setup().await?;
    let member = reference(&user);
    for_team(&team)
        .members()
        .grant(&member)
        .give_permission_to(["posts.edit"])
        .await?;
    let squad = teams().await?.create_team(CreateTeam::new("Squad")).await?;
    let squad = for_team(&squad).move_under(&team).await?;
    teams().await?.set_current(Some(&squad)).await?;
    let verdict = with_ambient_scopes(
        &member,
        permissions_for_rust_laravel::gate::check_holder(Holder::roles(member.clone()), "posts.edit", None),
    )
    .await??;
    assert_eq!(verdict, Some(true));
    Ok(())
}

#[laravel::test(app = bridged)]
async fn the_fake_records_grants(app: Application) -> laravel::Result<()> {
    let Setup { user, team, .. } = setup().await?;
    let member = reference(&user);
    let fake = TeamsFake::new();
    app.swap_as(fake.clone() as std::sync::Arc<dyn TeamsApi>);
    fake.assert_nothing_granted();
    fake.assert_no_grant_revoked();
    for_team(&team)
        .members()
        .grant(&member)
        .assign_role(["reviewer"])
        .await?;
    for_team(&team)
        .members()
        .grant(&member)
        .remove_role(["reviewer"])
        .await?;
    let stranger = reference(&common::user("stranger").await?);
    let _ = for_team(&team)
        .members()
        .grant(&stranger)
        .assign_role(["reviewer"])
        .await;
    fake.assert_member_granted(&team, &member, Some("reviewer"));
    fake.assert_member_grant_revoked(&team, &member, Some("reviewer"));
    assert_eq!(
        fake.recorded(Some(teams_for_rust_laravel::TeamOperation::GrantMemberAuthorization))
            .len(),
        1
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_bridge_is_off_by_default(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let Setup { user, team, .. } = setup().await?;
    let refused = for_team(&team)
        .members()
        .grant(&reference(&user))
        .assign_role(["reviewer"])
        .await;
    assert!(matches!(refused, Err(TeamsError::PermissionsBridgeOff)), "{refused:?}");
    Ok(())
}
