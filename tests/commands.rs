//! The console commands: same names, arguments and messages as the PHP twin's.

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
use laravel::time::ToSpan;
use teams_for_rust_laravel::data::{AddMember, CreateInvite, CreateTeam, RequestToJoin};
use teams_for_rust_laravel::{Invite, JoinRequest, Permission, Team, TeamsError, for_team, teams};

async fn acme() -> Result<Team, TeamsError> {
    teams().await?.create_team(CreateTeam::new("Acme")).await
}

#[laravel::test(app = common::create)]
async fn roles_and_permissions_are_listed(app: Application) -> laravel::Result<()> {
    app.command("teams:roles")
        .await
        .assert_successful()
        .assert_error_output_contains("No roles are registered.");
    app.command("teams:permissions")
        .await
        .assert_successful()
        .assert_error_output_contains("No permissions are registered.");
    teams()
        .await?
        .register_role("editor", "Editor", vec![Permission::from("posts.edit")], "Edits posts")
        .await?;
    teams()
        .await?
        .permissions()
        .await?
        .register("posts.edit", "Edit posts", "Posts");
    app.command("teams:roles")
        .await
        .assert_successful()
        .assert_output_contains("editor")
        .assert_output_contains("Editor")
        .assert_output_contains("posts.edit");
    app.command("teams:permissions")
        .await
        .assert_successful()
        .assert_output_contains("posts.edit")
        .assert_output_contains("Edit posts")
        .assert_output_contains("Posts");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn invites_are_pruned_and_resent(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let team = acme().await?;
    let now = laravel::now().timestamp();
    for_team(&team)
        .invites()
        .create_with(CreateInvite::new("member").expires_at(now - (40 * 24).hours()))
        .await?;
    let live = for_team(&team).invites().create("member").await?;
    app.command("teams:invites:prune")
        .await
        .assert_successful()
        .assert_error_output_contains("Pruned 1 expired invite(s).");
    app.command(&format!("teams:invites:resend {}", live.code))
        .await
        .assert_successful()
        .assert_error_output_contains("Invite resent. New code: ");
    let rotated = Invite::find(live.id).await?.ok_or_else(|| laravel::abort(500))?;
    assert_ne!(rotated.code, live.code);
    app.command("teams:invites:resend nope")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("No invite found for code \"nope\".");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn members_are_pruned_and_reported(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let team = acme().await?;
    let (bob, carol) = (user("bob").await?, user("carol").await?);
    let now = laravel::now().timestamp();
    app.command("teams:members:expiring")
        .await
        .assert_successful()
        .assert_error_output_contains("No memberships are expiring within 7 day(s).");
    for_team(&team)
        .members()
        .add_with(AddMember::new(reference(&bob), "member").expires_at(now + 48.hours()))
        .await?;
    for_team(&team)
        .members()
        .add_with(AddMember::new(reference(&carol), "member").expires_at(now - (40 * 24).hours()))
        .await?;
    app.command("teams:members:expiring --days=3")
        .await
        .assert_successful()
        .assert_output_contains(&format!("user #{}", bob.id))
        .assert_output_contains("2 days from now")
        .assert_output_missing(&format!("user #{}", carol.id));
    app.command("teams:members:expiring --days=3 --notify")
        .await
        .assert_successful()
        .assert_error_output_contains("Dispatched MembershipExpiringSoon for 1 membership(s).");
    app.command("teams:members:prune")
        .await
        .assert_successful()
        .assert_error_output_contains("Pruned 1 expired member(s).");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn join_requests_are_declined_and_purged(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let team = acme().await?;
    let bob = user("bob").await?;
    for_team(&team)
        .join_requests()
        .open_with(RequestToJoin::new(reference(&bob)).expires_at(laravel::now().timestamp() - 1.second()))
        .await?;
    app.command("teams:join-requests:prune")
        .await
        .assert_successful()
        .assert_error_output_contains("Auto-declined 1 expired join request(s).");
    app.travel(31.days());
    app.command("teams:join-requests:purge")
        .await
        .assert_successful()
        .assert_error_output_contains("Pruned 1 resolved join request(s).");
    assert_eq!(JoinRequest::query().count().await?, 0);
    Ok(())
}

fn scratch_base() -> Application {
    let base = std::env::temp_dir().join(format!("teams-policy-{}", std::process::id()));
    let base = base.to_string_lossy().into_owned();
    common::create_with(&[("APP_BASE_PATH", base.as_str())])
}

#[laravel::test(app = scratch_base)]
async fn a_policy_is_generated_once(app: Application) -> laravel::Result<()> {
    let base = laravel::config().app.base_path.clone();
    let path = base.join("src/policies/project_policy.rs");
    let _ = tokio::fs::remove_file(&path).await;
    app.command("teams:policy ProjectPolicy")
        .await
        .assert_successful()
        .assert_error_output_contains("created successfully");
    let source = tokio::fs::read_to_string(&path).await?;
    assert!(source.contains("ProjectPolicy"), "{source}");
    assert!(source.contains("gate::"), "{source}");
    app.command("teams:policy ProjectPolicy")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("Policy ProjectPolicy already exists. Use --force to overwrite.");
    app.command("teams:policy ProjectPolicy --force")
        .await
        .assert_successful();
    app.command_args(["teams:policy", "../evil"]).await.assert_successful();
    assert!(!base.join("evil.rs").exists());
    app.command_args(["teams:policy", "!!"])
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("[!!] is not a valid policy name.");
    let _ = tokio::fs::remove_dir_all(&base).await;
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_doctor_checks_keys_and_scopes(app: Application) -> laravel::Result<()> {
    // The fixtures register `unindexed_notes`, whose team column has no index on purpose.
    app.command("teams:doctor")
        .await
        .assert_exit_code(1)
        .assert_output_contains("teams.primary_key_type")
        .assert_output_contains("projects")
        .assert_output_contains("unindexed_notes")
        .assert_error_output_contains("The team key is bigint everywhere.")
        .assert_error_output_contains("1 team-scoped model(s) are not safe to query.")
        .assert_error_output_contains("Team notifications queue on the default connection.");
    Ok(())
}

fn notifying() -> Application {
    common::create_with(&[("TEAMS_NOTIFY_CONNECTION", "redis")])
}

#[laravel::test(app = notifying)]
async fn the_doctor_names_the_notification_queue(app: Application) -> laravel::Result<()> {
    assert_eq!(
        teams_for_rust_laravel::TeamsConfig::current()
            .notification_connection()
            .as_deref(),
        Some("redis")
    );
    app.command("teams:doctor")
        .await
        .assert_error_output_contains("Team notifications queue on [redis].");
    Ok(())
}
