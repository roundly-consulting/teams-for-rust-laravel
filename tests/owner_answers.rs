//! The owner's answers of 2026-12-16 (Q17, Q18), each pinned by the scenario that raised it.

// Integer host keys and a free team key type: the `uuid-keys` / `ulid-keys` / `uuid-ids` /
// `ulid-ids` builds run tests/string_keys.rs.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use common::{reference, user};
use laravel::testing::prelude::*;
use package_toolkit_for_rust_laravel::locale;
use teams_for_rust_laravel::data::{CreateInvite, CreateTeam};
use teams_for_rust_laravel::{Permission, TeamsError, for_team, gate, invites, teams};

/// Q17: the mismatch error never names the invited address, whoever holds the code.
#[laravel::test(app = common::create)]
async fn the_email_mismatch_error_does_not_name_the_invited_address(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let invite = for_team(&team)
        .invites()
        .create_with(CreateInvite::new("user").email("jane@acme.test"))
        .await?;
    let dave = reference(&user("dave").await?);
    for (language, message) in [
        ("en", "This invite is addressed to a different email address."),
        ("sk", "Táto pozvánka je určená pre inú e-mailovú adresu."),
    ] {
        locale::set(language);
        for given in [Some("other@acme.test"), None] {
            let error = invites().accept(&invite, &dave, given).await.map(|member| member.role);
            let Err(error @ TeamsError::InviteEmailMismatch) = error else {
                panic!("expected a mismatch, got {error:?}");
            };
            assert_eq!(error.to_string(), message);
            assert!(!error.to_string().contains("jane"), "{error}");
        }
    }
    Ok(())
}

/// Q18: the owner shortcut needs a live membership and a team that is not trashed.
#[laravel::test(app = common::create)]
async fn the_owner_shortcut_needs_a_live_membership_and_team(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = teams().await?;
    api.register_role("editor", "Editor", vec![Permission::from("posts.edit")], "")
        .await?;
    let (owner, bob) = (user("owner").await?, user("bob").await?);
    let mut acme = api
        .create_team(CreateTeam::new("Acme").owner(reference(&owner)))
        .await?;
    let (owner, bob) = (reference(&owner), reference(&bob));
    for_team(&acme).members().add(&bob, "editor").await?;

    assert_eq!(gate::check(&owner, "teams.owner", &acme).await?, Some(true));
    assert_eq!(gate::before(&owner, &acme).await?, Some(true));
    assert!(gate::owns(&owner, &acme).await?);

    // Removed as a member: still the recorded owner, no longer the shortcut.
    for_team(&acme).members().remove(&owner).await?;
    assert!(acme.is_owned_by(&owner));
    assert_eq!(gate::check(&owner, "teams.owner", &acme).await?, None);
    assert_eq!(gate::before(&owner, &acme).await?, None);
    assert!(!gate::owns(&owner, &acme).await?);

    // Back as a member, then the team is trashed: nothing is granted on it.
    for_team(&acme).members().add(&owner, "admin").await?;
    assert!(gate::owns(&owner, &acme).await?);
    assert_eq!(gate::check(&bob, "teams.posts.edit", &acme).await?, Some(true));
    acme.trash().await?;
    assert_eq!(gate::check(&owner, "teams.owner", &acme).await?, None);
    assert_eq!(gate::check(&bob, "teams.posts.edit", &acme).await?, None);
    assert_eq!(gate::before(&owner, &acme).await?, None);
    assert!(!gate::owns(&owner, &acme).await?);
    Ok(())
}
