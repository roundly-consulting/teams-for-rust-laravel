//! `TEAMS_PRIMARY_KEY_TYPE`: uuid and ulid team keys reach every team column, and the doctor
//! checks them.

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
use laravel::model::create;
use laravel::testing::prelude::*;
use teams_for_rust_laravel::data::{CreateInvite, CreateTeam};
use teams_for_rust_laravel::{
    KeyType, Member, Team, TeamId, TeamsConfig, TeamsError, for_team, invites, run_as, scoped, teams,
};

/// The database URL for a key type's schema. SQLite gives every test its own in-memory database;
/// PostgreSQL and MySQL keep migrated copies per database name, so a uuid or ulid schema needs
/// its own name instead of reusing the bigint copies.
fn database_for(kind: &str) -> String {
    let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned());
    if url.starts_with("sqlite") {
        return url;
    }
    let (base, query) = url
        .split_once('?')
        .map_or((url.as_str(), None), |(base, query)| (base, Some(query)));
    let named = format!("{base}_{kind}");
    query.map_or(named.clone(), |query| format!("{named}?{query}"))
}

fn uuid_keys() -> Application {
    common::create_with(&[
        ("DATABASE_URL", &database_for("uuid")),
        ("TEAMS_PRIMARY_KEY_TYPE", "uuid"),
        ("TEAMS_PER_TEAM_ROLES", "true"),
        ("TEAMS_NESTING", "true"),
    ])
}

fn ulid_keys() -> Application {
    common::create_with(&[
        ("DATABASE_URL", &database_for("ulid")),
        ("TEAMS_PRIMARY_KEY_TYPE", "ulid"),
        ("TEAMS_PER_TEAM_ROLES", "true"),
        ("TEAMS_NESTING", "true"),
    ])
}

/// PHP's "carries a string team key through members, invites, join requests, roles and nesting".
async fn carries_a_string_key(kind: KeyType) -> laravel::Result<()> {
    let api = teams().await?;
    let company = api.create_team(CreateTeam::new("Company")).await?;
    let department = api.create_team(CreateTeam::new("Department")).await?;
    match kind {
        KeyType::Uuid => assert!(matches!(company.id, TeamId::Uuid(_)), "{:?}", company.id),
        _ => assert!(
            matches!(&company.id, TeamId::Text(text) if text.len() == 26),
            "{:?}",
            company.id
        ),
    }
    let bob = user("bob").await?;
    let handle = for_team(&department);
    handle.move_under(&company).await?;
    handle.members().add(&reference(&bob), "user").await?;
    let invite = handle
        .invites()
        .create_with(CreateInvite::new("user").email("someone@example.com"))
        .await?;
    let invited = invites()
        .accept_code(
            &invite.code,
            &reference(&user("invited").await?),
            Some("someone@example.com"),
        )
        .await?;
    let request = handle.join_requests().open(&reference(&user("asker").await?)).await?;
    let approved = handle.join_requests().approve(&request, &reference(&bob), None).await?;
    let role = handle.roles().define("editor", "Editor", ["posts.edit"], "").await?;

    let stored = Team::find(department.id.clone())
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    assert_eq!(stored.parent_id, Some(company.id.clone()));
    assert_eq!(
        Member::query()
            .filter(Member::team_id.eq(department.id.clone()))
            .count()
            .await?,
        3
    );
    for team_id in [
        &invite.team_id,
        &invited.team_id,
        &request.team_id,
        &approved.team_id,
        &role.team_id,
    ] {
        assert_eq!(team_id, &department.id);
    }
    assert!(handle.roles().find("editor").await?.is_some());
    let below: Vec<TeamId> = company.descendants().await?.into_iter().map(|team| team.id).collect();
    assert_eq!(below, std::slice::from_ref(&department.id));

    // Scoped models carry the string key too.
    run_as(&department, async { create!(Project { name: "rocket", .. }).await }).await??;
    let names: Vec<String> = run_as(&department, async {
        scoped::<Project>().await?.get().await.map_err(TeamsError::from)
    })
    .await??
    .into_iter()
    .map(|project| project.name)
    .collect();
    assert_eq!(names, ["rocket"]);
    assert!(
        run_as(&company, async {
            scoped::<Project>().await?.get().await.map_err(TeamsError::from)
        })
        .await??
        .is_empty()
    );

    // The sibling packages key their owners as bigint.
    assert!(matches!(handle.contacts(), Err(TeamsError::UnsupportedTeamKey { .. })));
    assert!(matches!(handle.addresses(), Err(TeamsError::UnsupportedTeamKey { .. })));
    assert!(matches!(
        handle.connections(),
        Err(TeamsError::UnsupportedTeamKey { .. })
    ));
    Ok(())
}

#[laravel::test(app = uuid_keys)]
async fn uuid_keys_reach_every_team_column(app: Application) -> laravel::Result<()> {
    carries_a_string_key(KeyType::Uuid).await?;
    app.command("teams:doctor")
        .await
        .assert_output_contains("uuid")
        .assert_error_output_contains("The team key is uuid everywhere.");
    Ok(())
}

#[laravel::test(app = ulid_keys)]
async fn ulid_keys_reach_every_team_column(app: Application) -> laravel::Result<()> {
    carries_a_string_key(KeyType::Ulid).await?;
    // Lower case, as PHP's `HasUlids` writes them: rows either side wrote match.
    for (table, column) in [("teams", "id"), ("teams", "parent_id"), ("team_members", "team_id")] {
        let keys: Vec<String> = laravel::db::table(table)
            .filter(laravel::db::col(column).is_not_null())
            .select([column])
            .pluck(column)
            .await?;
        assert!(
            !keys.is_empty() && keys.iter().all(|key| *key == key.to_ascii_lowercase()),
            "{table}.{column}: {keys:?}"
        );
    }
    app.command("teams:doctor")
        .await
        .assert_error_output_contains("The team key is ulid everywhere.");
    Ok(())
}

/// The approvals round is keyed on the join request (a bigint row), not the team: a uuid team
/// routes join requests through the approvals engine like a bigint one.
fn uuid_approvals() -> Application {
    common::create_with(&[
        ("DATABASE_URL", &database_for("uuid")),
        ("TEAMS_PRIMARY_KEY_TYPE", "uuid"),
        ("TEAMS_APPROVALS", "true"),
    ])
}

#[laravel::test(app = uuid_approvals)]
async fn approvals_decide_join_requests_of_a_uuid_team(app: Application) -> laravel::Result<()> {
    use approvals_for_rust_laravel::GivesApprovals;
    let _ = &app;
    let (admin, bob) = (user("admin").await?, user("bob").await?);
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    assert!(matches!(team.id, TeamId::Uuid(_)));
    let request = for_team(&team)
        .join_requests()
        .require_approval_from([reference(&admin)])
        .open(&reference(&bob))
        .await?;
    assert!(request.is_pending());
    admin.approve(&request.reference(), None).await?;
    assert!(for_team(&team).members().has_active(&reference(&bob)).await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn bigint_teams_reach_the_sibling_packages(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let handle = for_team(&team);
    let email = handle.contacts()?.email("hello@acme.test").add().await?;
    assert_eq!(email.value.as_deref(), Some("hello@acme.test"));
    assert_eq!(handle.contacts()?.owner().kind, "team");
    assert!(handle.addresses()?.primary().await?.is_none());
    let _pending = handle.connections()?;
    Ok(())
}

#[test]
fn key_settings_are_validated() {
    for (setting, valid) in [
        ("bigint", true),
        ("uuid", true),
        ("ulid", true),
        ("", true),
        ("guid", false),
    ] {
        let config = TeamsConfig {
            primary_key_type: setting.to_owned(),
            ..TeamsConfig::default()
        };
        assert_eq!(config.validate().is_ok(), valid, "{setting}");
    }
    let config = TeamsConfig {
        key_type: "uuid".to_owned(),
        ..TeamsConfig::default()
    };
    assert!(config.validate().is_err());
}

#[test]
fn team_ids_parse_canonically() {
    assert_eq!("7".parse::<TeamId>(), Ok(TeamId::Int(7)));
    // Not canonical, so not an integer key: a route binding refuses it on bigint teams.
    assert!(matches!("05".parse::<TeamId>(), Ok(TeamId::Text(_))));
    let uuid = "0190A1C4-7A1E-7C3A-9F4E-1B2C3D4E5F60";
    let hyphenated = uuid.parse::<TeamId>().map(|id| id.to_string());
    assert_eq!(hyphenated.as_deref(), Ok(uuid.to_ascii_lowercase().as_str()));
    let sortable = "01J0A1C47A1E7C3A9F4E1B2C3D";
    assert_eq!(
        sortable.parse::<TeamId>().map(|id| id.to_string()),
        Ok(sortable.to_ascii_lowercase())
    );
    assert!("".parse::<TeamId>().is_err());
}
