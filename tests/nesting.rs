//! Nested teams: the tree, its guards and roles inherited down it.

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
use teams_for_rust_laravel::data::{AddMember, CreateTeam};
use teams_for_rust_laravel::events::TeamMoved;
use teams_for_rust_laravel::{HasTeams, Permission, Team, TeamsError, for_team, teams};

async fn team(name: &str) -> Result<Team, TeamsError> {
    teams().await?.create_team(CreateTeam::new(name)).await
}

async fn fresh(team: &Team) -> Result<Team, TeamsError> {
    Ok(Team::find(team.id.clone()).await?.unwrap_or_else(|| team.clone()))
}

/// company → department → squad.
async fn company_tree() -> Result<(Team, Team, Team), TeamsError> {
    let (company, department, squad) = (team("Company").await?, team("Department").await?, team("Squad").await?);
    for_team(&department).move_under(&company).await?;
    for_team(&squad).move_under(&department).await?;
    Ok((fresh(&company).await?, fresh(&department).await?, fresh(&squad).await?))
}

fn keys(teams: &[Team]) -> Vec<String> {
    teams.iter().map(|team| team.id.to_string()).collect()
}

fn nested() -> Application {
    common::create_with(&[("TEAMS_NESTING", "true")])
}

fn shallow() -> Application {
    common::create_with(&[("TEAMS_NESTING", "true"), ("TEAMS_NESTING_MAX_DEPTH", "2")])
}

fn inheriting() -> Application {
    common::create_with(&[("TEAMS_NESTING", "true"), ("TEAMS_INHERIT_ROLES_DOWN", "true")])
}

#[laravel::test(app = common::create)]
async fn nesting_is_off_by_default(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (company, mut flat) = (team("Company").await?, team("Flat").await?);
    let refused = for_team(&flat).move_under(&company).await;
    assert!(matches!(refused, Err(TeamsError::NestingDisabled)), "{refused:?}");
    let direct = update!(flat {
        parent_id: Some(company.id.clone())
    })
    .await;
    assert!(matches!(
        direct.map_err(TeamsError::lift),
        Err(TeamsError::NestingDisabled)
    ));
    let flat = fresh(&flat).await?;
    assert!(flat.parent_id.is_none());
    assert_eq!(flat.root().await?.id, flat.id);
    assert!(flat.ancestors().await?.is_empty());
    assert!(company.descendants().await?.is_empty());
    assert_eq!(flat.depth().await?, 0);
    assert!(for_team(&flat).move_to_root().await?.parent_id.is_none());
    Ok(())
}

#[laravel::test(app = nested)]
async fn the_tree_is_walked_both_ways(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (company, department, squad) = company_tree().await?;
    assert_eq!(squad.root().await?.id, company.id);
    assert_eq!(
        keys(&squad.ancestors().await?),
        keys(&[department.clone(), company.clone()])
    );
    assert_eq!(
        keys(&company.descendants().await?),
        keys(&[department.clone(), squad.clone()])
    );
    assert_eq!(squad.depth().await?, 2);
    assert_eq!(company.depth().await?, 0);
    assert_eq!(
        department.parent().await?.map(|parent| parent.id),
        Some(company.id.clone())
    );
    assert_eq!(
        keys(&company.children().await?),
        keys(std::slice::from_ref(&department))
    );

    // A soft-deleted team cuts the chain.
    let mut gone = department.clone();
    update!(gone {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await?;
    assert!(squad.ancestors().await?.is_empty());
    assert_eq!(squad.root().await?.id, squad.id);
    assert!(squad.parent().await?.is_none(), "a trashed parent is no parent");
    // ...and still closes a cycle.
    let refused = for_team(&company).move_under(&squad).await;
    assert!(matches!(refused, Err(TeamsError::NestingCycle { .. })), "{refused:?}");
    Ok(())
}

#[laravel::test(app = nested)]
async fn cycles_are_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (company, mut department, squad) = company_tree().await?;
    let under_leaf = for_team(&company).move_under(&squad).await;
    assert!(
        matches!(under_leaf, Err(TeamsError::NestingCycle { .. })),
        "{under_leaf:?}"
    );
    let under_self = for_team(&company).move_under(&company).await;
    assert!(matches!(under_self, Err(TeamsError::NestingCycle { .. })));
    let direct = update!(department {
        parent_id: Some(squad.id.clone())
    })
    .await;
    assert!(matches!(
        direct.map_err(TeamsError::lift),
        Err(TeamsError::NestingCycle { .. })
    ));
    assert!(fresh(&company).await?.parent_id.is_none());
    Ok(())
}

#[laravel::test(app = shallow)]
async fn the_depth_limit_counts_the_moved_subtree(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (company, department, squad) = company_tree().await?;
    let tiny = team("Tiny").await?;
    let too_deep = for_team(&tiny).move_under(&squad).await;
    assert!(
        matches!(too_deep, Err(TeamsError::NestingTooDeep { max_depth: 2 })),
        "{too_deep:?}"
    );
    let holding = team("Holding").await?;
    for_team(&holding).move_under(&team("Group").await?).await?;
    let subtree = for_team(&company).move_under(&holding).await;
    assert!(matches!(subtree, Err(TeamsError::NestingTooDeep { .. })), "{subtree:?}");
    for_team(&tiny).move_under(&department).await?;
    assert_eq!(fresh(&tiny).await?.depth().await?, 2);
    Ok(())
}

#[test]
fn an_out_of_range_depth_is_a_config_error() {
    let config = teams_for_rust_laravel::TeamsConfig {
        nesting_max_depth: "0".into(),
        ..teams_for_rust_laravel::TeamsConfig::default()
    };
    assert!(config.validate().is_err());
}

#[laravel::test(app = nested)]
async fn moves_are_announced(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = laravel::event::fake();
    let (company, other, child) = (team("Company").await?, team("Other").await?, team("Child").await?);
    for_team(&child).move_under(&company).await?;
    for_team(&child).move_under(&other).await?;
    let root = teams().await?.move_team(&child, None).await?;
    assert!(root.parent_id.is_none());
    events.assert_dispatched_where::<TeamMoved>(|event| {
        event.parent.as_ref().map(|parent| &parent.id) == Some(&other.id)
            && event.previous_parent_key.as_ref() == Some(&company.id)
    });
    events.assert_dispatched_where::<TeamMoved>(|event| {
        event.parent.is_none() && event.previous_parent_key.as_ref() == Some(&other.id)
    });
    Ok(())
}

async fn editor() -> Result<teams_for_rust_laravel::Role, TeamsError> {
    teams()
        .await?
        .register_role("editor", "Editor", vec![Permission::from("posts.edit")], "")
        .await
}

#[laravel::test(app = nested)]
async fn a_parent_role_grants_nothing_below_by_default(app: Application) -> laravel::Result<()> {
    let _ = &app;
    editor().await?;
    let (company, department, squad) = company_tree().await?;
    let bob = user("bob").await?;
    for_team(&company).members().add(&reference(&bob), "editor").await?;
    assert!(!squad.member_has_permission(&reference(&bob), "posts.edit").await?);
    assert!(!squad.member_has_role(&reference(&bob), "editor").await?);
    assert!(!squad.is_accessible_by(&reference(&bob)).await?);
    assert!(company.member_has_permission(&reference(&bob), "posts.edit").await?);
    assert!(!department.has_member(&reference(&bob)).await?);
    assert!(!bob.belongs_to_team(&department).await?);
    Ok(())
}

#[laravel::test(app = inheriting)]
async fn an_inherited_role_applies_on_every_team_below(app: Application) -> laravel::Result<()> {
    let _ = &app;
    editor().await?;
    let (company, department, squad) = company_tree().await?;
    let bob: User = user("bob").await?;
    for_team(&company).members().add(&reference(&bob), "editor").await?;
    assert!(squad.member_has_permission(&reference(&bob), "posts.edit").await?);
    assert!(!squad.member_has_permission(&reference(&bob), "posts.delete").await?);
    assert!(squad.member_has_role(&reference(&bob), "editor").await?);
    assert!(squad.is_accessible_by(&reference(&bob)).await?);
    assert!(bob.has_team_permission(&department, "posts.edit").await?);
    assert!(teams_for_rust_laravel::gate::allows(&reference(&bob), &squad, "posts.edit").await?);
    // Never upward.
    assert!(
        !team("Elsewhere")
            .await?
            .member_has_permission(&reference(&bob), "posts.edit")
            .await?
    );
    let carol = user("carol").await?;
    for_team(&squad).members().add(&reference(&carol), "editor").await?;
    assert!(!company.member_has_permission(&reference(&carol), "posts.edit").await?);
    assert!(!company.is_accessible_by(&reference(&carol)).await?);

    // An expired parent seat grants nothing.
    let dave = user("dave").await?;
    for_team(&company)
        .members()
        .add_with(AddMember::new(reference(&dave), "editor").expires_at(laravel::now().timestamp() - 1.minute()))
        .await?;
    assert!(!squad.member_has_permission(&reference(&dave), "posts.edit").await?);
    assert!(!squad.is_accessible_by(&reference(&dave)).await?);
    Ok(())
}

fn racing() -> Application {
    common::shared("nesting_race", &[("TEAMS_NESTING", "true")])
}

/// Two moves that each pass alone but close a ring together (A→B and C→D, then B under C while D
/// goes under A) can't both commit: each move locks the chain above its new parent, so the
/// second waits for the first and then sees the cycle. PostgreSQL and MySQL only (SQLite has one
/// writer at a time).
#[laravel::test(app = racing)]
async fn concurrent_moves_never_close_a_cycle(app: Application) -> laravel::Result<()> {
    if common::on_sqlite() {
        return Ok(());
    }
    app.command("migrate:fresh --force").await.assert_successful();
    let (a, b, c, d) = (team("A").await?, team("B").await?, team("C").await?, team("D").await?);
    for_team(&a).move_under(&b).await?;
    for_team(&c).move_under(&d).await?;
    let (b, c, d, a) = (fresh(&b).await?, fresh(&c).await?, fresh(&d).await?, fresh(&a).await?);

    // The first move holds its transaction open until told to commit.
    let (moved_tx, moved_rx) = tokio::sync::oneshot::channel::<()>();
    let (commit_tx, commit_rx) = tokio::sync::oneshot::channel::<()>();
    let first = {
        let (b, c) = (b.clone(), c.clone());
        laravel::task::spawn(async move {
            laravel::db::transaction(async |_tx| {
                teams().await?.move_team(&b, Some(&c)).await?;
                let _ = moved_tx.send(());
                let _ = commit_rx.await;
                Ok(())
            })
            .await
        })
    };
    moved_rx.await.map_err(|_| laravel::abort(500))?;
    let second = {
        let (d, a) = (d.clone(), a.clone());
        laravel::task::spawn(async move { teams().await?.move_team(&d, Some(&a)).await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let _ = commit_tx.send(());
    first.await??;
    let second = second.await?;
    assert!(
        matches!(second, Err(TeamsError::NestingCycle { .. })),
        "the second move must see the first: {second:?}"
    );
    // No ring: walking up from D ends at a root.
    let mut cursor = fresh(&d).await?.parent_id;
    let mut steps = 0;
    while let Some(key) = cursor {
        steps += 1;
        assert!(steps <= 4, "the hierarchy holds a cycle");
        cursor = Team::find(key).await?.and_then(|team| team.parent_id);
    }
    Ok(())
}
