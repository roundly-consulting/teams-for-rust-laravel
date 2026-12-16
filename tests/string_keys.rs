//! Members keyed by UUID or ULID (`TEAMS_KEY_TYPE=uuid|ulid`, the `uuid-keys` / `ulid-keys`
//! builds) and teams handed to the sibling crates as UUIDs or ULIDs (`TEAMS_PRIMARY_KEY_TYPE`,
//! the `uuid-ids` / `ulid-ids` builds):
//! `cargo test --features sqlite,permissions,uuid-keys,uuid-ids --test string_keys`.

#![cfg(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
))]

use laravel::model::{create, model};
use laravel::testing::prelude::*;
use teams_for_rust_laravel::data::{CreateInvite, CreateTeam, RequestToJoin};
use teams_for_rust_laravel::{
    HasTeams, HostKey, HostModels, JoinRequest, ModelRef, RefKey, Team, TeamsError, TeamsServiceProvider, for_team,
    host_key_type, invites, sibling_team_key_type, teams,
};

laravel::db::migrations!(fn string_migrations = "tests/string_migrations");

/// A member keyed by this build's [`HostKey`].
#[model(table = "people", morph = "person")]
pub struct Person {
    /// The key.
    pub id: HostKey,
    /// The name.
    #[default]
    pub name: String,
}

impl HasTeams for Person {}

impl teams_for_rust_laravel::SoftDeletable for Person {}

/// The database URL for this build's schema and team key type: PostgreSQL and MySQL keep migrated
/// copies per database name, so each schema needs a name of its own.
fn database(primary_key_type: &str) -> String {
    let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned());
    if url.starts_with("sqlite") {
        return url;
    }
    let (base, query) = url
        .split_once('?')
        .map_or((url.as_str(), None), |(base, query)| (base, Some(query)));
    let named = format!("{base}_hk_{}_{primary_key_type}", host_key_type());
    query.map_or(named.clone(), |query| format!("{named}?{query}"))
}

fn configure(key_type: &str, primary_key_type: &str) -> laravel::foundation::ApplicationBuilder {
    let connection = std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned());
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(options_for_rust_laravel::OptionsServiceProvider::new());
            providers.add(approvals_for_rust_laravel::ApprovalsServiceProvider::new().approvable::<JoinRequest>());
            providers.add(contacts_for_rust_laravel::ContactsServiceProvider);
            providers.add(addresses_for_rust_laravel::AddressesServiceProvider);
            providers.add(connections_for_rust_laravel::ConnectionsServiceProvider);
            #[cfg(feature = "permissions")]
            providers.add(
                permissions_for_rust_laravel::PermissionsServiceProvider::new()
                    .with_morph::<Person>()
                    .with_morph::<Team>(),
            );
            providers.add(TeamsServiceProvider::new().member::<Person>());
        })
        .with_envs([
            ("DB_CONNECTION".to_owned(), connection),
            ("DATABASE_URL".to_owned(), database(primary_key_type)),
            ("QUEUE_CONNECTION".to_owned(), "sync".to_owned()),
            ("TEAMS_KEY_TYPE".to_owned(), key_type.to_owned()),
            ("TEAMS_PRIMARY_KEY_TYPE".to_owned(), primary_key_type.to_owned()),
            ("OPTIONS_KEY_TYPE".to_owned(), sibling_team_key_type().to_owned()),
            ("CONTACTS_KEY_TYPE".to_owned(), sibling_team_key_type().to_owned()),
            ("PERMISSIONS_KEY_TYPE".to_owned(), host_key_type().to_owned()),
            (
                "PERMISSIONS_SCOPE_KEY_TYPE".to_owned(),
                sibling_team_key_type().to_owned(),
            ),
            ("PERMISSIONS_ASSIGNMENTS".to_owned(), "true".to_owned()),
            (
                "TEAMS_PERMISSIONS_BRIDGE".to_owned(),
                cfg!(feature = "permissions").to_string(),
            ),
        ])
        .with_migrations(string_migrations())
        .refresh_database()
}

/// The team key type the tests run with: the siblings' one, else integer teams.
fn team_key_type() -> &'static str {
    sibling_team_key_type()
}

fn keyed() -> Application {
    configure(host_key_type(), team_key_type()).create()
}

#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
async fn person(name: &str) -> laravel::Result<Person> {
    create!(Person { name: name }).await
}

#[cfg(feature = "uuid-keys")]
async fn person(name: &str) -> laravel::Result<Person> {
    create!(Person {
        id: laravel::str::uuid7(),
        name: name
    })
    .await
}

#[cfg(feature = "ulid-keys")]
async fn person(name: &str) -> laravel::Result<Person> {
    create!(Person {
        id: HostKey::from(laravel::str::ulid()),
        name: name
    })
    .await
}

#[laravel::test(app = keyed)]
async fn string_keyed_members_own_join_invite_and_answer(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (ada, bob, cy) = (person("ada").await?, person("bob").await?, person("cy").await?);
    let (ada_ref, bob_ref, cy_ref) = (ada.team_member_ref(), bob.team_member_ref(), cy.team_member_ref());
    if host_key_type() != "bigint" {
        assert!(matches!(ada_ref.id, RefKey::String(_)), "{ada_ref:?}");
    }

    let team = teams()
        .await?
        .create_team(CreateTeam::new("Acme").owner(ada_ref.clone()))
        .await?;
    assert_eq!(team.owner(), Some(ada_ref.clone()));
    assert!(ada.owns_team(&team));
    assert_eq!(ada.owned_teams().await?.len(), 1);
    assert!(ada.is_active_member_of(&team).await?, "the owner joins as a member");

    let handle = for_team(&team);
    let invite = handle
        .invites()
        .create_with(CreateInvite::new("member").invited_by(ada_ref.clone()))
        .await?;
    assert_eq!(invite.invited_by(), Some(ada_ref.clone()));
    let joined = invites().accept_code(&invite.code, &bob_ref, None).await?;
    assert_eq!(joined.member(), bob_ref);
    assert!(joined.is_of(&bob_ref));
    assert!(bob.is_member_of(&team).await?);
    assert_eq!(bob.teams().await?.len(), 1);
    assert!(bob.has_team().await?);

    let request = handle
        .join_requests()
        .open_with(RequestToJoin::new(cy_ref.clone()))
        .await?;
    assert_eq!(request.requester(), cy_ref);
    let member = handle.join_requests().approve(&request, &ada_ref, None).await?;
    assert!(member.is_of(&cy_ref));
    let answered = JoinRequest::find(request.id)
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    assert_eq!(answered.responded_by(), Some(ada_ref.clone()));

    let moved = handle.transfer_ownership_to(&bob_ref).await?;
    assert_eq!(moved.owner(), Some(bob_ref.clone()));
    assert_eq!(Team::with_member(&cy_ref).await?.len(), 1);
    assert_eq!(cy.teams_with_role("member").await?.len(), 1);

    let hosts = laravel::resolve::<HostModels>().await?;
    assert!(hosts.exists(&cy_ref).await?);
    handle.members().remove(&cy_ref).await?;
    assert!(!cy.is_active_member_of(&team).await?);
    Ok(())
}

#[cfg(feature = "ulid-keys")]
#[laravel::test(app = keyed)]
async fn an_upper_case_ulid_names_the_same_member(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = person("ada").await?;
    let stored = ada.team_member_ref();
    let RefKey::String(lower) = &stored.id else {
        return Err(laravel::abort(500));
    };
    let upper = ModelRef::new("person", lower.to_ascii_uppercase());
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let member = for_team(&team).members().add(&upper, "member").await?;
    assert_eq!(member.member(), stored, "stored in the canonical (lower-case) spelling");
    assert!(team.has_member(&stored).await?);
    assert!(team.has_member(&upper).await?);
    let mixed = format!("{}{}", &lower[..13], lower[13..].to_ascii_uppercase());
    let refused = team.has_member(&ModelRef::new("person", mixed)).await;
    assert!(matches!(refused, Err(TeamsError::UnsupportedKey(_))), "{refused:?}");
    Ok(())
}

/// PHP's `HasUlids` stores ULIDs lower case: every host key column holds that spelling, so rows
/// PHP wrote match on PostgreSQL and SQLite, which compare text by case.
#[cfg(feature = "ulid-keys")]
#[laravel::test(app = keyed)]
async fn ulid_host_keys_are_stored_lower_case(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let lower = |values: &[String]| values.iter().all(|value| *value == value.to_ascii_lowercase());
    let (ada, bob) = (person("ada").await?, person("bob").await?);
    let (ada_ref, bob_ref) = (ada.team_member_ref(), bob.team_member_ref());
    let team = teams()
        .await?
        .create_team(CreateTeam::new("Acme").owner(ada_ref.clone()))
        .await?;
    let invite = for_team(&team)
        .invites()
        .create_with(CreateInvite::new("member").invited_by(ada_ref.clone()))
        .await?;
    invites().accept_code(&invite.code, &bob_ref, None).await?;
    for (table, column) in [
        ("people", "id"),
        ("teams", "owner_id"),
        ("team_members", "member_id"),
        ("team_invites", "invited_by_id"),
    ] {
        let keys: Vec<String> = laravel::db::table(table)
            .filter(laravel::db::col(column).is_not_null())
            .select([column])
            .pluck(column)
            .await?;
        assert!(!keys.is_empty() && lower(&keys), "{table}.{column}: {keys:?}");
    }
    let RefKey::String(key) = &ada_ref.id else {
        return Err(laravel::abort(500));
    };
    assert_eq!(*key, key.to_ascii_lowercase(), "references print the stored spelling");
    Ok(())
}

#[laravel::test(app = keyed)]
async fn a_key_of_another_type_is_refused_not_a_panic(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let wrong = if host_key_type() == "bigint" {
        ModelRef::new("person", "0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192")
    } else {
        ModelRef::new("person", 5)
    };
    let added = for_team(&team).members().add(&wrong, "member").await;
    assert!(matches!(added, Err(TeamsError::UnsupportedKey(_))), "{added:?}");
    let owned = teams()
        .await?
        .create_team(CreateTeam::new("Globex").owner(wrong.clone()))
        .await;
    assert!(matches!(owned, Err(TeamsError::UnsupportedKey(_))), "{owned:?}");
    assert!(!team.is_owned_by(&wrong));
    let hosts = laravel::resolve::<HostModels>().await?;
    assert!(!hosts.exists(&wrong).await?);
    Ok(())
}

#[laravel::test(app = keyed)]
async fn teams_own_their_settings_and_contacts(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let handle = for_team(&team);
    handle.settings().set_max_seats(Some(2)).await?;
    assert_eq!(handle.settings().max_seats().await?, Some(2));
    let email = handle.contacts()?.email("hello@acme.test").add().await?;
    assert_eq!(email.value.as_deref(), Some("hello@acme.test"));
    let book = handle.contacts()?;
    let owner = book.owner().clone();
    assert_eq!(owner.kind, "team");
    if sibling_team_key_type() == "bigint" {
        assert!(matches!(owner.id, RefKey::Int(_)));
    } else {
        // The siblings store a ULID team owner lower case, the spelling the teams table holds.
        assert_eq!(owner.id, RefKey::String(team.id.to_string()), "{owner:?}");
        // Contacts key their own address and connection rows by integer ids: those crates stay
        // integer-owned, so a string team can't own addresses or connections.
        assert!(matches!(handle.addresses(), Err(TeamsError::UnsupportedTeamKey { .. })));
        assert!(matches!(
            handle.connections(),
            Err(TeamsError::UnsupportedTeamKey { .. })
        ));
    }
    Ok(())
}

#[cfg(feature = "permissions")]
#[laravel::test(app = keyed)]
async fn the_bridge_grants_string_keyed_members_in_their_team(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = permissions_for_rust_laravel::permissions().await?;
    api.permission("posts.edit").await?;
    api.role("editor").await?;
    let ada = person("ada").await?;
    let member = ada.team_member_ref();
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let other = teams().await?.create_team(CreateTeam::new("Globex")).await?;
    for_team(&team).members().add(&member, "member").await?;
    for_team(&other).members().add(&member, "member").await?;
    let grants = for_team(&team).members().grant(&member);
    grants.give_permission_to(["posts.edit"]).await?;
    grants.assign_role(["editor"]).await?;
    assert!(team.member_has_permission(&member, "posts.edit").await?);
    assert!(grants.has_role("editor").await?);
    assert!(!other.member_has_permission(&member, "posts.edit").await?);
    assert_eq!(grants.assignments().await?.len(), 2);
    for_team(&team).members().remove(&member).await?;
    assert!(!team.member_has_permission(&member, "posts.edit").await?);
    Ok(())
}

#[laravel::test]
async fn a_key_type_other_than_the_build_stores_stops_the_boot() {
    let other = if host_key_type() == "uuid" { "ulid" } else { "uuid" };
    let error = configure(other, team_key_type())
        .create()
        .boot()
        .await
        .err()
        .map_or_default(|error| error.to_string());
    assert!(error.contains("TEAMS_KEY_TYPE"), "{error}");
    assert!(error.contains(host_key_type()), "{error}");
}

#[cfg(any(feature = "uuid-ids", feature = "ulid-ids"))]
#[laravel::test]
async fn a_team_key_type_other_than_the_siblings_store_stops_the_boot() {
    let error = configure(host_key_type(), "bigint")
        .create()
        .boot()
        .await
        .err()
        .map_or_default(|error| error.to_string());
    assert!(error.contains("TEAMS_PRIMARY_KEY_TYPE"), "{error}");
    assert!(error.contains(sibling_team_key_type()), "{error}");
}

#[cfg(not(any(feature = "uuid-ids", feature = "ulid-ids")))]
fn uuid_teams() -> Application {
    configure(host_key_type(), "uuid").create()
}

#[cfg(not(any(feature = "uuid-ids", feature = "ulid-ids")))]
#[laravel::test(app = uuid_teams)]
async fn without_an_ids_feature_a_string_team_keeps_integer_only_siblings(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let settings = for_team(&team).settings().max_seats().await;
    assert!(
        matches!(settings, Err(TeamsError::UnsupportedTeamKey { .. })),
        "{settings:?}"
    );
    let member = person("ada").await?.team_member_ref();
    // The defaults apply: no seat cap, the configured role.
    let joined = for_team(&team).members().add(&member, "member").await?;
    assert!(joined.is_of(&member));
    Ok(())
}

#[test]
fn the_build_names_its_key_types() {
    assert_eq!(
        host_key_type(),
        if cfg!(feature = "uuid-keys") {
            "uuid"
        } else if cfg!(feature = "ulid-keys") {
            "ulid"
        } else {
            "bigint"
        }
    );
}
