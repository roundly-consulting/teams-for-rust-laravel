//! The README's usage example, run as written.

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
use teams_for_rust_laravel::data::CreateTeam;
use teams_for_rust_laravel::{TeamsError, for_team, invites, run_as, scoped, teams};

#[laravel::test(app = common::create)]
async fn the_readme_example_works(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (owner, ada, grace) = (
        reference(&user("owner").await?),
        reference(&user("ada").await?),
        reference(&user("grace").await?),
    );

    let acme = teams()
        .await?
        .create_team(CreateTeam::new("Acme").owner(owner.clone()))
        .await?;

    // A single-use invite: the first accept seats the member, a second one is refused.
    let invite = for_team(&acme).invites().create("member").await?;
    invites().accept_code(&invite.code, &ada, None).await?;
    assert!(invites().accept_code(&invite.code, &grace, None).await.is_err());

    // Team-scoped rows: stamped on create, and read through `scoped`, which fails closed.
    run_as(&acme, async { create!(Project { name: "Rocket", .. }).await }).await??;
    let inside = run_as(&acme, async {
        scoped::<Project>().await?.count().await.map_err(TeamsError::from)
    })
    .await??;
    let outside = scoped::<Project>().await?.count().await?;
    assert_eq!((inside, outside), (1, 0));

    // Switching is checked against the membership.
    teams().await?.switch_to(&acme, Some(&ada)).await?;
    assert!(teams().await?.switch_to(&acme, Some(&grace)).await.is_err());
    Ok(())
}
