//! Per-team data isolation: the read root fails closed, writes stay in the team, and nothing an
//! unscoped caller can reach through the package leaks another team's rows.

// Integer host keys and a free team key type: the `uuid-keys` / `ulid-keys` / `uuid-ids` /
// `ulid-ids` builds run tests/string_keys.rs.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use common::{Project, reference, user};
use std::future::IntoFuture;

use laravel::model::{create, update};
use laravel::testing::prelude::*;
use teams_for_rust_laravel::data::CreateTeam;
use teams_for_rust_laravel::{
    Team, TeamsError, for_team, run_as, scoped, scoped_for, teams, without_context, without_team_scope,
};

async fn team(name: &str) -> Result<Team, TeamsError> {
    teams().await?.create_team(CreateTeam::new(name)).await
}

async fn project(team: &Team, name: &str) -> laravel::Result<Project> {
    run_as(team, create!(Project { name: name, .. }).into_future()).await?
}

async fn names() -> Result<Vec<String>, TeamsError> {
    let mut names: Vec<String> = scoped::<Project>()
        .await?
        .get()
        .await?
        .into_iter()
        .map(|project| project.name)
        .collect();
    names.sort();
    Ok(names)
}

fn throwing() -> Application {
    common::create_with(&[("TEAMS_SCOPING_WITHOUT_CONTEXT", "throw")])
}

fn rechecking() -> Application {
    common::create_with(&[("TEAMS_CONTEXT_RECHECK_QUEUED_JOBS", "true")])
}

fn lifted(error: laravel::Error) -> TeamsError {
    TeamsError::lift(error)
}

#[laravel::test(app = common::create)]
async fn reads_see_only_the_current_team(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, globex) = (team("Acme").await?, team("Globex").await?);
    project(&acme, "rocket").await?;
    project(&acme, "anvil").await?;
    project(&globex, "secret").await?;

    assert_eq!(run_as(&acme, names()).await??, ["anvil", "rocket"]);
    assert_eq!(run_as(&globex, names()).await??, ["secret"]);
    assert_eq!(
        scoped_for::<Project>([&globex])
            .get()
            .await?
            .into_iter()
            .map(|project| project.name)
            .collect::<Vec<_>>(),
        ["secret"]
    );
    assert!(scoped_for::<Project>(Vec::<&Team>::new()).get().await?.is_empty());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn reads_without_a_context_match_nothing(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let acme = team("Acme").await?;
    project(&acme, "rocket").await?;
    assert_eq!(names().await?, [] as [std::string::String; 0]);
    assert_eq!(scoped::<Project>().await?.count().await?, 0);
    let inside = Box::pin(run_as(&acme, without_context(names()))).await??;
    assert_eq!(inside, [] as [std::string::String; 0]);
    Ok(())
}

#[laravel::test(app = throwing)]
async fn reads_without_a_context_can_throw(app: Application) -> laravel::Result<()> {
    let _ = &app;
    assert!(matches!(scoped::<Project>().await, Err(TeamsError::ContextMissing)));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn bypassing_the_scope_sees_everything(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, globex) = (team("Acme").await?, team("Globex").await?);
    project(&acme, "rocket").await?;
    project(&globex, "secret").await?;
    let all = Box::pin(run_as(&acme, without_team_scope(names()))).await??;
    assert_eq!(all, ["rocket", "secret"]);
    // Bypassed writes go unchecked: a seeder writes into any team.
    without_team_scope(
        create!(Project {
            team_id: globex.id.clone(),
            name: "seeded",
            ..
        })
        .into_future(),
    )
    .await?;
    assert_eq!(run_as(&globex, names()).await??, ["secret", "seeded"]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn writes_are_stamped_and_kept_in_the_team(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, globex) = (team("Acme").await?, team("Globex").await?);

    let stamped = project(&acme, "rocket").await?;
    assert_eq!(stamped.team_id, acme.id);

    let missing = create!(Project { name: "orphan", .. }).await.map_err(lifted);
    assert!(matches!(missing, Err(TeamsError::ContextMissing)), "{missing:?}");

    let outside = run_as(
        &acme,
        create!(Project {
            team_id: globex.id.clone(),
            name: "smuggled",
            ..
        })
        .into_future(),
    )
    .await?
    .map_err(lifted);
    assert!(matches!(outside, Err(TeamsError::ContextOutside { .. })), "{outside:?}");

    let secret = project(&globex, "secret").await?;
    let (mut moving, mut editing) = (stamped.clone(), secret.clone());
    let moved = run_as(
        &acme,
        update!(moving {
            team_id: globex.id.clone()
        })
        .into_future(),
    )
    .await?
    .map_err(lifted);
    assert!(matches!(moved, Err(TeamsError::ContextOutside { .. })), "{moved:?}");
    let foreign_edit = run_as(
        &acme,
        update!(editing {
            name: "stolen".to_owned()
        })
        .into_future(),
    )
    .await?
    .map_err(lifted);
    assert!(
        matches!(foreign_edit, Err(TeamsError::ContextOutside { .. })),
        "{foreign_edit:?}"
    );
    let foreign_delete = run_as(&acme, secret.clone().delete()).await?.map_err(lifted);
    assert!(
        matches!(foreign_delete, Err(TeamsError::ContextOutside { .. })),
        "{foreign_delete:?}"
    );

    let mut renamed = stamped;
    run_as(
        &acme,
        update!(renamed {
            name: "falcon".to_owned()
        })
        .into_future(),
    )
    .await??;
    assert_eq!(renamed.name, "falcon");
    run_as(&acme, renamed.delete()).await??;
    assert_eq!(run_as(&globex, names()).await??, ["secret"]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn several_teams_read_together_but_writes_must_name_one(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let owner = user("owner").await?;
    let api = teams().await?;
    let acme = api
        .create_team(CreateTeam::new("Acme").owner(reference(&owner)))
        .await?;
    let globex = api
        .create_team(CreateTeam::new("Globex").owner(reference(&owner)))
        .await?;
    let initech = team("Initech").await?;
    project(&acme, "rocket").await?;
    project(&globex, "secret").await?;
    project(&initech, "stapler").await?;

    api.set_current_many(&[acme.clone(), globex.clone()], Some(&reference(&owner)))
        .await?;
    assert_eq!(names().await?, ["rocket", "secret"]);
    let ambiguous = create!(Project { name: "which", .. }).await.map_err(lifted);
    assert!(matches!(ambiguous, Err(TeamsError::ContextAmbiguous)), "{ambiguous:?}");
    let named = create!(Project {
        team_id: globex.id.clone(),
        name: "named",
        ..
    })
    .await?;
    assert_eq!(named.team_id, globex.id);

    api.set_current_many(&[], Some(&reference(&owner))).await?;
    assert_eq!(names().await?, [] as [std::string::String; 0]);
    let refused = api
        .set_current_many(&[acme.clone(), initech.clone()], Some(&reference(&owner)))
        .await;
    assert!(matches!(refused, Err(TeamsError::ContextNotAccessible { .. })));
    assert!(matches!(
        api.set_current_many(&[acme], None).await,
        Err(TeamsError::ContextNoUser)
    ));
    Ok(())
}

#[laravel::test(app = rechecking)]
async fn a_context_whose_member_left_fails_closed(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let bob = user("bob").await?;
    let acme = team("Acme").await?;
    project(&acme, "rocket").await?;
    for_team(&acme).members().add(&reference(&bob), "member").await?;
    let api = teams().await?;

    api.switch_to(&acme, Some(&reference(&bob))).await?;
    for_team(&acme).members().remove(&reference(&bob)).await?;
    let revoked = scoped::<Project>().await;
    assert!(matches!(revoked, Err(TeamsError::ContextRevoked { .. })), "{revoked:?}");
    let write = create!(Project { name: "late", .. }).await.map_err(lifted);
    assert!(matches!(write, Err(TeamsError::ContextRevoked { .. })), "{write:?}");
    assert!(matches!(
        api.recheck_context().await,
        Err(TeamsError::ContextRevoked { .. })
    ));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_recheck_is_off_by_default(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let bob = user("bob").await?;
    let acme = team("Acme").await?;
    for_team(&acme).members().add(&reference(&bob), "member").await?;
    teams().await?.switch_to(&acme, Some(&reference(&bob))).await?;
    for_team(&acme).members().remove(&reference(&bob)).await?;
    assert_eq!(names().await?, [] as [std::string::String; 0]);
    Ok(())
}

#[laravel::test(app = rechecking)]
async fn a_deleted_member_fails_the_recheck(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut bob = user("bob").await?;
    let acme = team("Acme").await?;
    for_team(&acme).members().add(&reference(&bob), "member").await?;
    teams().await?.switch_to(&acme, Some(&reference(&bob))).await?;
    update!(bob {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await?;
    assert!(matches!(
        scoped::<Project>().await,
        Err(TeamsError::ContextActorMissing)
    ));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn switching_is_checked_and_a_refusal_keeps_the_context(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (bob, eve) = (user("bob").await?, user("eve").await?);
    let acme = team("Acme").await?;
    let globex = team("Globex").await?;
    for_team(&acme).members().add(&reference(&bob), "member").await?;
    let api = teams().await?;
    assert!(matches!(
        api.switch_to(&acme, None).await,
        Err(TeamsError::ContextSwitchNoUser)
    ));
    api.switch_to(&acme, Some(&reference(&bob))).await?;
    let refused = api.switch_to(&globex, Some(&reference(&bob))).await;
    assert!(matches!(refused, Err(TeamsError::ContextNotAccessible { .. })));
    let refused = api.switch_to(&acme, Some(&reference(&eve))).await;
    assert!(matches!(refused, Err(TeamsError::ContextNotAccessible { .. })));
    assert_eq!(api.current().await?.map(|team| team.id), Some(acme.id.clone()));
    api.set_current(None).await?;
    assert!(api.current().await?.is_none());
    assert!(api.current_many().await?.is_empty());
    Ok(())
}
