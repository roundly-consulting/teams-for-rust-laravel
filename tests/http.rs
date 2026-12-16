//! The route middleware, the `UniqueInTeam` rule, the gate helpers and the wire: no class names.

// Integer host keys and a free team key type: the `uuid-keys` / `ulid-keys` / `uuid-ids` /
// `ulid-ids` builds run tests/string_keys.rs.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use common::{Project, User, reference, user};
use laravel::http::Request;
use laravel::model::create;
use laravel::testing::prelude::*;
use teams_for_rust_laravel::data::CreateTeam;
use teams_for_rust_laravel::{
    Permission, SetTeamContext, Team, TeamsError, UniqueInTeam, for_team, gate, run_as, scoped, teams,
};

async fn projects(_request: Request) -> laravel::Result<String> {
    let mut names: Vec<String> = scoped::<Project>()
        .await
        .map_err(TeamsError::into_framework)?
        .get()
        .await?
        .into_iter()
        .map(|project| project.name)
        .collect();
    names.sort();
    Ok(names.join(","))
}

fn routed(envs: &[(&str, &str)]) -> Application {
    common::configure_with(envs, common::provider())
        .with_routing(|routing, _| {
            routing.web(|route| {
                route
                    .get("/teams/{team}/projects", projects)
                    .middleware(SetTeamContext::<User>::new());
                route
                    .get("/companies/{company}/projects", projects)
                    .middleware(SetTeamContext::<User>::parameter("company"));
                route
                    .get("/misconfigured", projects)
                    .middleware(SetTeamContext::<User>::new());
            });
        })
        .create()
}

fn app() -> Application {
    routed(&[])
}

/// A database URL of its own for a key type's schema (see `tests/keys.rs`).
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

fn uuid_routed() -> Application {
    let url = database_for("uuid");
    routed(&[("DATABASE_URL", &url), ("TEAMS_PRIMARY_KEY_TYPE", "uuid")])
}

fn ulid_routed() -> Application {
    let url = database_for("ulid");
    routed(&[("DATABASE_URL", &url), ("TEAMS_PRIMARY_KEY_TYPE", "ulid")])
}

/// Values a key column of the configured type can't hold are teams that don't exist: the deny
/// status, never a database error (PostgreSQL refuses `uuid = 'abc'` outright).
async fn malformed_keys_are_not_found(app: &Application, malformed: &[&str]) -> laravel::Result<()> {
    let (bob, acme, _) = seeded().await?;
    app.get(format!("/teams/{}/projects", acme.id))
        .acting_as(&bob)
        .await
        .assert_ok()
        .assert_see("rocket");
    for value in malformed {
        app.get(format!("/teams/{value}/projects"))
            .acting_as(&bob)
            .await
            .assert_not_found();
    }
    Ok(())
}

#[laravel::test(app = uuid_routed)]
async fn a_malformed_uuid_is_not_found(app: Application) -> laravel::Result<()> {
    malformed_keys_are_not_found(
        &app,
        &[
            "abc",
            "42",
            "01hzx3v5q8m2k7c4b9n6t1r0wa",
            "0190f5e2-zzzz-7000-8000-000000000000",
        ],
    )
    .await
}

#[laravel::test(app = ulid_routed)]
async fn a_malformed_ulid_is_not_found(app: Application) -> laravel::Result<()> {
    malformed_keys_are_not_found(
        &app,
        &[
            "abc",
            "42",
            "0190f5e2-7b3c-7000-8000-000000000000",
            "01hzx3v5q8m2k7c4b9n6t1r0wu",
            "01hzx3v5q8m2k7c4b9n6t1r0w",
        ],
    )
    .await
}

fn forbidding() -> Application {
    routed(&[("TEAMS_CONTEXT_DENY_STATUS", "403")])
}

async fn seeded() -> laravel::Result<(User, Team, Team)> {
    let bob = user("bob").await?;
    let api = teams().await?;
    let acme = api.create_team(CreateTeam::new("Acme").owner(reference(&bob))).await?;
    let globex = api.create_team(CreateTeam::new("Globex")).await?;
    run_as(&acme, async { create!(Project { name: "rocket", .. }).await }).await??;
    run_as(&globex, async { create!(Project { name: "secret", .. }).await }).await??;
    Ok((bob, acme, globex))
}

#[laravel::test(app = app)]
async fn a_member_reads_the_routes_team_only(app: Application) -> laravel::Result<()> {
    let (bob, acme, _) = seeded().await?;
    app.get(format!("/teams/{}/projects", acme.id))
        .acting_as(&bob)
        .await
        .assert_ok()
        .assert_see("rocket")
        .assert_dont_see("secret");
    app.get(format!("/companies/{}/projects", acme.id))
        .acting_as(&bob)
        .await
        .assert_ok()
        .assert_see("rocket");
    Ok(())
}

#[laravel::test(app = app)]
async fn anything_else_is_not_found(app: Application) -> laravel::Result<()> {
    let (bob, acme, globex) = seeded().await?;
    // Another team, a padded or unknown key, a guest: all 404, nothing about the team leaks.
    app.get(format!("/teams/{}/projects", globex.id))
        .acting_as(&bob)
        .await
        .assert_not_found();
    app.get(format!("/teams/0{}/projects", acme.id))
        .acting_as(&bob)
        .await
        .assert_not_found();
    app.get("/teams/999/projects").acting_as(&bob).await.assert_not_found();
    app.get("/teams/abc/projects").acting_as(&bob).await.assert_not_found();
    app.get(format!("/teams/{}/projects", acme.id)).await.assert_not_found();
    app.get("/misconfigured").acting_as(&bob).await.assert_server_error();
    Ok(())
}

#[laravel::test(app = forbidding)]
async fn the_deny_status_is_configurable(app: Application) -> laravel::Result<()> {
    let (bob, _, globex) = seeded().await?;
    app.get(format!("/teams/{}/projects", globex.id))
        .acting_as(&bob)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_value_is_unique_within_the_team(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = teams().await?;
    let (acme, globex) = (
        api.create_team(CreateTeam::new("Acme")).await?,
        api.create_team(CreateTeam::new("Globex")).await?,
    );
    let rocket = run_as(&acme, async {
        create!(Project {
            name: "rocket",
            slug: Some("rocket".to_owned()),
            ..
        })
        .await
    })
    .await??;
    let rule = UniqueInTeam::<Project>::new("slug").in_team(&acme);
    assert!(!rule.passes("rocket").await?);
    assert!(rule.passes("falcon").await?);
    assert!(
        UniqueInTeam::<Project>::new("slug")
            .in_team(&globex)
            .passes("rocket")
            .await?
    );
    assert!(
        UniqueInTeam::<Project>::new("slug")
            .in_team(&acme)
            .ignore(rocket.id)
            .passes("rocket")
            .await?
    );
    // Without a named team the rule reads the current one, and needs exactly one.
    assert!(!run_as(&acme, UniqueInTeam::<Project>::new("slug").passes("rocket")).await??);
    assert!(matches!(
        UniqueInTeam::<Project>::new("slug").passes("rocket").await,
        Err(TeamsError::ContextMissing)
    ));
    assert_eq!(rule.message("slug"), "The slug has already been taken in this team.");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_gate_helpers_answer_per_team(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = teams().await?;
    api.register_role("editor", "Editor", vec![Permission::from("posts.edit")], "")
        .await?;
    let (owner, bob, eve) = (user("owner").await?, user("bob").await?, user("eve").await?);
    let acme = api
        .create_team(CreateTeam::new("Acme").owner(reference(&owner)))
        .await?;
    for_team(&acme).members().add(&reference(&bob), "editor").await?;
    let (owner, bob, eve) = (reference(&owner), reference(&bob), reference(&eve));

    assert_eq!(gate::before(&owner, &acme).await?, Some(true));
    assert_eq!(gate::before(&bob, &acme).await?, None);
    assert!(gate::owns(&owner, &acme).await?);
    assert!(gate::allows(&bob, &acme, "posts.edit").await?);
    assert!(!gate::allows(&bob, &acme, "posts.delete").await?);
    assert!(!gate::allows(&eve, &acme, "posts.edit").await?);
    assert!(gate::has_role(&bob, &acme, "editor").await?);

    assert_eq!(gate::check(&bob, "teams.posts.edit", &acme).await?, Some(true));
    assert_eq!(gate::check(&bob, "teams.posts.delete", &acme).await?, None);
    assert_eq!(gate::check(&owner, "teams.owner", &acme).await?, Some(true));
    assert_eq!(gate::check(&bob, "teams.owner", &acme).await?, None);
    assert_eq!(gate::check(&bob, "posts.edit", &acme).await?, None);
    Ok(())
}

fn gate_off() -> Application {
    common::create_with(&[("TEAMS_REGISTER_GATE", "false")])
}

#[laravel::test(app = gate_off)]
async fn the_gate_can_be_switched_off(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let owner = user("owner").await?;
    let acme = teams()
        .await?
        .create_team(CreateTeam::new("Acme").owner(reference(&owner)))
        .await?;
    assert_eq!(gate::check(&reference(&owner), "teams.owner", &acme).await?, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn no_class_name_reaches_the_wire(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (bob, acme, _) = seeded().await?;
    let carol = user("carol").await?;
    let seat = for_team(&acme).members().add(&reference(&carol), "member").await?;
    let invite = for_team(&acme).invites().create("member").await?;
    let request = for_team(&acme)
        .join_requests()
        .open(&reference(&user("dave").await?))
        .await?;
    let payloads = [
        serde_json::to_string(&acme)?,
        serde_json::to_string(&seat)?,
        serde_json::to_string(&invite)?,
        serde_json::to_string(&request)?,
    ];
    for payload in payloads {
        assert!(!payload.contains("::"), "{payload}");
        assert!(!payload.contains("common"), "{payload}");
        assert!(!payload.contains("User\""), "{payload}");
    }
    assert!(serde_json::to_string(&acme)?.contains("\"owner_type\":\"user\""));
    let _ = bob;
    Ok(())
}
