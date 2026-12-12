//! The closed sets, the error statuses and the input builders.

// Integer host keys and a free team key type: the `uuid-keys` / `ulid-keys` / `uuid-ids` /
// `ulid-ids` builds run tests/string_keys.rs.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use enums_for_rust_laravel::Helpers;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, json};
use teams_for_rust_laravel::data::{AddMember, CreateInvite, CreateTeam, DefineTeamRole, RequestToJoin};
use teams_for_rust_laravel::{JoinPolicy, JoinRequestStatus, Team, TeamOperation, TeamsError, teams};

#[test]
fn the_closed_sets_keep_the_php_values() {
    let policies: Vec<&str> = JoinPolicy::cases().iter().map(|policy| policy.as_str()).collect();
    assert_eq!(policies, ["open", "request", "invite_only"]);
    assert_eq!(JoinPolicy::default(), JoinPolicy::Request);
    let statuses: Vec<&str> = JoinRequestStatus::cases()
        .iter()
        .map(|status| status.as_str())
        .collect();
    assert_eq!(statuses, ["pending", "approved", "denied"]);
    for operation in TeamOperation::cases() {
        assert_eq!(serde_json::to_value(operation).ok(), Some(json!(operation.as_str())));
    }
    assert_eq!(TeamOperation::cases().len(), 20);
    assert_eq!(
        serde_json::to_value(JoinPolicy::InviteOnly).ok(),
        Some(json!("invite_only"))
    );
}

#[test]
fn errors_map_to_http_statuses() {
    let status = |error: TeamsError| laravel::Error::from(error).status().as_u16();
    assert_eq!(status(TeamsError::AlreadyMember { team: "1".into() }), 409);
    assert_eq!(status(TeamsError::JoinPolicyForbidsRequests), 403);
    assert_eq!(status(TeamsError::InviteExpired { code: "x".into() }), 410);
    assert_eq!(status(TeamsError::InviteNotFound { code: "x".into() }), 404);
    assert_eq!(status(TeamsError::JoinRequestNotPending { id: 1 }), 409);
    assert_eq!(status(TeamsError::ContextMissing), 403);
    assert_eq!(status(TeamsError::ContextAmbiguous), 422);
    assert_eq!(status(TeamsError::NestingDisabled), 422);
    assert_eq!(status(TeamsError::InvalidConfiguration("x".into())), 500);
    assert!(TeamsError::ContextRevoked { team: "1".into() }.is_context());
    assert!(!TeamsError::NestingDisabled.is_context());
    // A package error survives a trip through the framework error.
    let lifted = TeamsError::lift(TeamsError::ContextAmbiguous.into_framework());
    assert!(matches!(lifted, TeamsError::ContextAmbiguous));
    let framework = TeamsError::lift(laravel::abort(418));
    assert!(matches!(framework, TeamsError::Framework(_)));
    // `into_framework` hands the wrapped error back with its own status.
    assert_eq!(framework.into_framework().status().as_u16(), 418);
    let unsupported = TeamsError::UnsupportedTeamKey {
        feature: "contacts",
        team: "abc".into(),
    };
    assert!(unsupported.to_string().contains("TEAMS_PRIMARY_KEY_TYPE"));
    assert!(TeamsError::UnsupportedKey("abc".into()).to_string().contains("[abc]"));
}

#[test]
fn the_builders_fill_every_field() {
    let member = ModelRef::new("user", 1);
    let mut meta = Map::new();
    meta.insert("source".into(), json!("import"));
    let at = laravel::time::Timestamp::UNIX_EPOCH + 1.hour();

    let team = CreateTeam::new("Acme").owner(member.clone()).meta(meta.clone());
    assert_eq!((team.name.as_str(), team.owner.as_ref()), ("Acme", Some(&member)));
    let add = AddMember::new(member.clone(), "admin")
        .meta(meta.clone())
        .expires_at(at)
        .starts_at(at)
        .accepted_invite(7);
    assert_eq!(
        (add.expires_at, add.starts_at, add.accepted_invite_id),
        (Some(at), Some(at), Some(7))
    );
    let invite = CreateInvite::new("member")
        .email("a@b.test")
        .invited_by(member.clone())
        .meta(meta.clone())
        .expires_at(at)
        .max_uses(None);
    assert_eq!(invite.max_uses, None);
    assert_eq!(invite.invited_by, Some(member.clone()));
    let role = DefineTeamRole::new("editor", "Editor")
        .permissions(["posts.edit"])
        .description("Edits");
    assert_eq!(role.description, "Edits");
    let request = RequestToJoin::new(member.clone())
        .role("admin")
        .message("Hi")
        .meta(meta)
        .expires_at(at)
        .approvers([member])
        .approval_rule(approvals_for_rust_laravel::ApprovalRule::Any)
        .approval_quorum(Some(2));
    assert_eq!(request.approval_quorum, Some(2));
    assert_eq!(request.requested_role.as_deref(), Some("admin"));
}

#[laravel::test(app = common::create)]
async fn running_as_a_team_restores_the_context(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = teams().await?;
    let (acme, globex) = (
        api.create_team(CreateTeam::new("Acme")).await?,
        api.create_team(CreateTeam::new("Globex")).await?,
    );
    api.set_current(Some(&acme)).await?;
    let inside = teams_for_rust_laravel::run_as(&globex, async { api.current().await }).await??;
    assert_eq!(inside.map(|team: Team| team.id), Some(globex.id.clone()));
    assert_eq!(api.current().await?.map(|team| team.id), Some(acme.id.clone()));
    // Several teams come back as several teams.
    let bob = common::user("bob").await?;
    for team in [&acme, &globex] {
        teams_for_rust_laravel::for_team(team)
            .members()
            .add(&common::reference(&bob), "member")
            .await?;
    }
    api.set_current_many(&[acme.clone(), globex.clone()], Some(&common::reference(&bob)))
        .await?;
    teams_for_rust_laravel::run_as(&acme, async {}).await?;
    assert!(teams_for_rust_laravel::context::is_multiple());
    assert_eq!(teams_for_rust_laravel::context::keys().map(|keys| keys.len()), Some(2));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn acting_in_team_sets_the_team_and_its_member(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = laravel::event::fake();
    let ada = common::user("ada").await?;
    let acme = teams_for_rust_laravel::teams()
        .await?
        .create_team(teams_for_rust_laravel::data::CreateTeam::new("Acme"))
        .await?;
    teams_for_rust_laravel::testing::acting_in_team(&ada, &acme).await?;
    assert_eq!(teams_for_rust_laravel::context::keys(), Some(vec![acme.id.clone()]));
    assert_eq!(teams_for_rust_laravel::context::actor(), Some(common::reference(&ada)));
    assert_eq!(
        teams_for_rust_laravel::teams()
            .await?
            .current()
            .await?
            .map(|team| team.id),
        Some(acme.id.clone())
    );
    events.assert_dispatched::<teams_for_rust_laravel::events::TeamContextSet>();
    let project = laravel::model::create!(common::Project { name: "rocket", .. }).await?;
    assert_eq!(project.team_id, acme.id);
    Ok(())
}
