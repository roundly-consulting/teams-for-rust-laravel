//! The PHP twin's contract fixtures: the schema, every message in both languages, the hidden
//! context, the stored team options and the flows, matched value for value.

// Integer host keys and a free team key type: the `uuid-keys` / `ulid-keys` / `uuid-ids` /
// `ulid-ids` builds run tests/string_keys.rs.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use common::{DIR, User, reference, user};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use options_for_rust_laravel::models::StoredOption;
use package_toolkit_for_rust_laravel::locale;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value, json};
use teams_for_rust_laravel::context::{self, ContextSnapshot};
use teams_for_rust_laravel::data::{AddMember, CreateInvite, CreateTeam, RequestToJoin};
use teams_for_rust_laravel::{
    JoinPolicy, Permission, Team, TeamId, TeamsConfig, TeamsError, for_team, invites, run_as, teams, without_context,
};

#[laravel::test(app = common::create)]
async fn the_schema_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    // The golden is the PHP twin's SQLite dump; the PostgreSQL leg checks behaviour only.
    if laravel::db::default_connection()?.driver() != laravel::db::Driver::Sqlite {
        return Ok(());
    }
    testing_for_rust_laravel::schema::assert_matches_golden(
        DIR,
        "contract/schema.sqlite.json",
        &[
            "teams",
            "team_roles",
            "team_invites",
            "team_members",
            "team_join_requests",
            "team_role_overrides",
        ],
    )
    .await
}

fn invalid(change: impl FnOnce(&mut TeamsConfig)) -> String {
    let mut config = TeamsConfig::current();
    change(&mut config);
    config.validate().err().unwrap_or_default()
}

// `#[laravel::test]` with an app runs async; one table of every message, like the golden.
#[allow(clippy::unused_async, clippy::too_many_lines)]
#[laravel::test(app = common::create)]
async fn the_messages_match_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut messages = Map::new();
    for language in ["en", "sk"] {
        locale::set(language);
        let text = |error: TeamsError| Value::String(error.to_string());
        let team = || "7".to_owned();
        let entries = [
            ("already_member", text(TeamsError::AlreadyMember { team: team() })),
            (
                "invite_expired",
                text(TeamsError::InviteExpired { code: "Xy7pQ2".into() }),
            ),
            (
                "invite_email_mismatch",
                text(TeamsError::InviteEmailMismatch {
                    email: "jane@acme.test".into(),
                }),
            ),
            (
                "invite_exhausted",
                text(TeamsError::InviteExhausted { code: "Xy7pQ2".into() }),
            ),
            (
                "invite_not_found",
                text(TeamsError::InviteNotFound { code: "Xy7pQ2".into() }),
            ),
            ("invite_team_missing", text(TeamsError::InviteTeamMissing { id: 12 })),
            ("invite_unavailable", text(TeamsError::InviteUnavailable { id: 12 })),
            ("invite_not_in_team", text(TeamsError::InviteNotInTeam { id: 12 })),
            (
                "join_request_not_pending",
                text(TeamsError::JoinRequestNotPending { id: 5 }),
            ),
            (
                "join_request_not_in_team",
                text(TeamsError::JoinRequestNotInTeam { id: 5 }),
            ),
            ("member_not_found", text(TeamsError::MemberNotFound { team: team() })),
            (
                "join_policy_forbids_requests",
                text(TeamsError::JoinPolicyForbidsRequests),
            ),
            (
                "invalid_config_positive",
                Value::String(invalid(|config| config.invites_expires_after = "-1 day".into())),
            ),
            (
                "invalid_config_non_negative",
                Value::String(invalid(|config| config.members_prune_after = "soon".into())),
            ),
            ("max_seats_reached_1", text(TeamsError::MaxSeatsReached { count: 1 })),
            ("max_seats_reached_5", text(TeamsError::MaxSeatsReached { count: 5 })),
            ("context_missing", text(TeamsError::ContextMissing)),
            ("context_ambiguous", text(TeamsError::ContextAmbiguous)),
            ("context_outside", text(TeamsError::ContextOutside { team: "9".into() })),
            (
                "context_not_accessible",
                text(TeamsError::ContextNotAccessible { team: team() }),
            ),
            ("context_no_user", text(TeamsError::ContextNoUser)),
            ("context_unsaved_team", text(TeamsError::ContextUnsavedTeam)),
            (
                "context_route_parameter",
                text(TeamsError::ContextRouteParameter {
                    parameter: "company".into(),
                }),
            ),
            ("context_switch_no_user", text(TeamsError::ContextSwitchNoUser)),
            ("context_revoked", text(TeamsError::ContextRevoked { team: team() })),
            ("context_actor_missing", text(TeamsError::ContextActorMissing)),
            ("start_dates_disabled", text(TeamsError::StartDatesDisabled)),
            ("membership_window", text(TeamsError::MembershipWindow)),
            ("nesting_disabled", text(TeamsError::NestingDisabled)),
            ("nesting_cycle", text(TeamsError::NestingCycle { team: team() })),
            ("nesting_too_deep_1", text(TeamsError::NestingTooDeep { max_depth: 1 })),
            ("nesting_too_deep_4", text(TeamsError::NestingTooDeep { max_depth: 4 })),
            (
                "unsafe_scoped_key",
                text(TeamsError::UnsafeScopedKey {
                    suffix: "files/../other".into(),
                }),
            ),
            ("permissions_bridge_off", text(TeamsError::PermissionsBridgeOff)),
            (
                "unique_in_team",
                Value::String(teams_for_rust_laravel::UniqueInTeam::<common::Project>::new("slug").message("slug")),
            ),
        ];
        messages.insert(
            language.to_owned(),
            Value::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| (key.to_owned(), value))
                    .collect(),
            ),
        );
    }
    locale::set("en");
    testing_for_rust_laravel::goldens::assert_json_matches(DIR, "contract/messages.json", &Value::Object(messages));
    Ok(())
}

fn hidden() -> Value {
    let mut payload = Map::new();
    for key in [context::KEYS, context::MULTIPLE, context::ACTOR] {
        if let Some(value) = laravel::context::get_hidden::<Value>(key) {
            payload.insert(key.to_owned(), value);
        }
    }
    if payload.is_empty() {
        return json!([]);
    }
    Value::Object(payload)
}

// `#[laravel::test]` with an app runs async.
#[allow(clippy::unused_async)]
#[laravel::test(app = common::create)]
async fn the_hidden_context_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let actor = ModelRef::new("user", 3);
    let mut payloads = Map::new();
    context::restore(&ContextSnapshot {
        keys: Some(vec![TeamId::Int(7)]),
        multiple: false,
        actor: None,
    });
    payloads.insert("one_team".into(), hidden());
    context::restore(&ContextSnapshot {
        keys: Some(vec![TeamId::Int(7), TeamId::Int(9)]),
        multiple: true,
        actor: Some(actor.clone()),
    });
    payloads.insert("several_teams_with_actor".into(), hidden());
    context::restore(&ContextSnapshot {
        keys: Some(Vec::new()),
        multiple: true,
        actor: Some(actor),
    });
    payloads.insert("empty_set".into(), hidden());
    context::restore(&ContextSnapshot::default());
    payloads.insert("cleared".into(), hidden());
    testing_for_rust_laravel::goldens::assert_json_matches(DIR, "contract/context.json", &Value::Object(payloads));
    Ok(())
}

async fn stored_options() -> laravel::Result<Vec<StoredOption>> {
    StoredOption::query().order_by(StoredOption::key).get().await
}

#[laravel::test(app = common::create)]
async fn the_stored_options_match_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let settings = for_team(&team).settings();
    let defaults = json!({
        "join_policy": settings.join_policy().await?.as_str(),
        "max_seats": settings.max_seats().await?,
        "default_member_role": settings.default_member_role().await?,
        "require_approval_to_join": settings.require_approval_to_join().await?,
    });
    settings.set_join_policy(JoinPolicy::InviteOnly).await?;
    settings.set_max_seats(Some(5)).await?;
    settings.set_default_member_role(Some("editor")).await?;
    settings.set_require_approval_to_join(true).await?;
    let stored: Vec<Value> = stored_options()
        .await?
        .into_iter()
        .map(|row| json!({"key": row.key, "value": row.value}))
        .collect();
    settings.set_max_seats(None).await?;
    settings.set_default_member_role(None).await?;
    let after: Vec<String> = stored_options().await?.into_iter().map(|row| row.key).collect();
    testing_for_rust_laravel::goldens::assert_json_matches(
        DIR,
        "contract/options.json",
        &json!({"defaults": defaults, "stored": stored, "after_clearing": after}),
    );
    Ok(())
}

/// PHP's `teamsOutcome`: the value, or the message with keys and generated codes masked.
fn outcome<T: Into<Value>>(result: Result<T, TeamsError>) -> Value {
    match result {
        Ok(value) => json!({"ok": value.into()}),
        Err(error) => json!({"error": mask(&error.to_string())}),
    }
}

/// `#<key>` → `#{id}`, `"<32 alphanumerics>"` → `"{code}"`.
fn mask(message: &str) -> String {
    let mut out = String::new();
    let mut chars = message.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '#'
            && chars
                .peek()
                .is_some_and(|next| next.is_ascii_alphanumeric() || *next == '-')
        {
            while chars
                .peek()
                .is_some_and(|next| next.is_ascii_alphanumeric() || *next == '-')
            {
                chars.next();
            }
            out.push_str("{id}");
        }
    }
    let mut masked = String::new();
    let mut rest = out.as_str();
    while let Some(start) = rest.find('"') {
        masked.push_str(&rest[..=start]);
        rest = &rest[start + 1..];
        let code: String = rest.chars().take(33).collect();
        if code.len() == 33 && code.ends_with('"') && code[..32].chars().all(|c| c.is_ascii_alphanumeric()) {
            masked.push_str("{code}\"");
            rest = &rest[33..];
        } else if let Some(end) = rest.find('"') {
            masked.push_str(&rest[..=end]);
            rest = &rest[end + 1..];
        }
    }
    masked.push_str(rest);
    masked
}

async fn role(team: &Team, member: &User) -> Result<Option<String>, TeamsError> {
    Ok(team
        .find_member(&reference(member))
        .await?
        .and_then(|member| member.role))
}

async fn is_current(team: &Team) -> Result<bool, TeamsError> {
    Ok(teams()
        .await?
        .current()
        .await?
        .is_some_and(|current| current.id == team.id))
}

// One linear replay of the PHP twin's flows scenario; splitting it hides the order.
#[allow(clippy::too_many_lines)]
#[laravel::test(app = common::create)]
async fn the_flows_match_the_php_twin(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let api = teams().await?;
    api.register_role("admin", "Admin", vec![Permission::from("*")], "")
        .await?;
    api.register_role("user", "User", Vec::new(), "").await?;
    let [owner, bob, carol, dave, erin, frank, grace, heidi] = [
        user("owner").await?,
        user("bob").await?,
        user("carol").await?,
        user("dave").await?,
        user("erin").await?,
        user("frank").await?,
        user("grace").await?,
        user("heidi").await?,
    ];
    let r = reference;

    let team = api.create_team(CreateTeam::new("Acme").owner(r(&owner))).await?;
    let handle = for_team(&team);
    let mut flows = Map::new();
    flows.insert(
        "create".into(),
        json!({
            "owner_role": role(&team, &owner).await?,
            "owned": team.is_owned_by(&r(&owner)),
            "members": handle.members().all().await?.len(),
            "is_public": team.is_public,
        }),
    );

    let single = handle.invites().create("user").await?;
    let expires_in = single.expires_at.as_second() - laravel::now().timestamp().as_second();
    flows.insert(
        "invite".into(),
        json!({
            "role": single.role,
            "uses": single.uses,
            "max_uses": single.max_uses,
            "code_length": single.code.len(),
            "email": single.email,
            "expires_in_seconds": expires_in,
        }),
    );
    let accepted = invites().accept(&single, &r(&bob), None).await;
    let single_after = teams_for_rust_laravel::Invite::query()
        .filter(teams_for_rust_laravel::Invite::id.eq(single.id))
        .first()
        .await?
        .unwrap_or_else(|| single.clone());
    let bob_role = role(&team, &bob).await?;
    flows.insert(
        "accept_single_use".into(),
        outcome(accepted.map(|member| {
            json!({
                "role": member.role,
                "linked_to_invite": member.accepted_invite_id == Some(single.id),
                "uses": single_after.uses,
                "trashed": single_after.deleted_at.is_some(),
                "bob_role": bob_role,
            })
        })),
    );
    flows.insert(
        "accept_consumed".into(),
        outcome(invites().accept(&single_after, &r(&carol), None).await.map(|m| m.role)),
    );
    flows.insert(
        "find_consumed_code".into(),
        json!(invites().find(&single.code).await?.is_none()),
    );

    let targeted = handle
        .invites()
        .create_with(CreateInvite::new("user").email(" Jane@Acme.TEST "))
        .await?;
    flows.insert("targeted_email".into(), json!(targeted.email));
    flows.insert(
        "accept_wrong_email".into(),
        outcome(
            invites()
                .accept(&targeted, &r(&dave), Some("other@acme.test"))
                .await
                .map(|m| m.role),
        ),
    );
    flows.insert(
        "accept_no_email".into(),
        outcome(invites().accept(&targeted, &r(&dave), None).await.map(|m| m.role)),
    );
    flows.insert(
        "accept_matching_email".into(),
        outcome(
            invites()
                .accept(&targeted, &r(&dave), Some("JANE@acme.test "))
                .await
                .map(|m| m.role),
        ),
    );

    let multi = handle
        .invites()
        .create_with(CreateInvite::new("admin").max_uses(Some(2)))
        .await?;
    let accepted = invites().accept(&multi, &r(&bob), None).await;
    let multi_after = teams_for_rust_laravel::Invite::find(multi.id).await?.unwrap_or(multi);
    flows.insert(
        "accept_as_active_member".into(),
        outcome(accepted.map(
            |member| json!({"role": member.role, "uses": multi_after.uses, "remaining": multi_after.remaining_seats()}),
        )),
    );

    let expired = handle
        .invites()
        .create_with(CreateInvite::new("user").expires_at(laravel::now().timestamp() - 1.second()))
        .await?;
    flows.insert(
        "accept_expired".into(),
        outcome(invites().accept(&expired, &r(&carol), None).await.map(|m| m.role)),
    );
    let revoked = handle.invites().create("user").await?;
    flows.insert("revoke".into(), json!(handle.invites().revoke(&revoked).await?));
    flows.insert(
        "accept_revoked".into(),
        outcome(invites().accept(&revoked, &r(&carol), None).await.map(|m| m.role)),
    );
    let pending: Vec<String> = handle
        .invites()
        .pending()
        .await?
        .into_iter()
        .map(|invite| invite.role)
        .collect();
    flows.insert("pending_invites".into(), json!(pending));

    flows.insert(
        "change_role".into(),
        outcome(handle.members().change_role(&r(&bob), "admin").await.map(|m| m.role)),
    );
    flows.insert(
        "change_role_stranger".into(),
        outcome(handle.members().change_role(&r(&heidi), "admin").await.map(|m| m.role)),
    );
    flows.insert(
        "permissions".into(),
        json!({
            "admin_has_anything": team.member_has_permission(&r(&bob), "posts.delete").await?,
            "user_has_nothing": team.member_has_permission(&r(&dave), "posts.delete").await?,
            "owner_role_unregistered": team.member_has_permission(&r(&owner), "posts.delete").await?,
            "bob_is_admin": team.member_has_role(&r(&bob), "admin").await?,
            "dave_is_admin": team.member_has_role(&r(&dave), "admin").await?,
        }),
    );

    handle.settings().set_max_seats(Some(3)).await?;
    flows.insert(
        "add_over_seat_cap".into(),
        outcome(handle.members().add(&r(&erin), "user").await.map(|m| m.role)),
    );
    flows.insert(
        "re_add_within_cap".into(),
        outcome(handle.members().add(&r(&bob), "admin").await.map(|m| m.role)),
    );
    handle.settings().set_max_seats(None).await?;

    let requests = handle.join_requests();
    let pending = requests.open_with(RequestToJoin::new(r(&erin)).message("Hi")).await?;
    flows.insert(
        "request_default_policy".into(),
        json!({"status": pending.status.as_str(), "message": pending.message}),
    );
    flows.insert(
        "request_again".into(),
        json!(requests.open(&r(&erin)).await?.id == pending.id),
    );
    let approved = requests.approve(&pending, &r(&owner), None).await;
    let pending_after = teams_for_rust_laravel::JoinRequest::find(pending.id)
        .await?
        .unwrap_or_else(|| pending.clone());
    let erin_role = role(&team, &erin).await?;
    flows.insert(
        "approve".into(),
        outcome(approved.map(|member| {
            json!({
                "role": member.role,
                "status": pending_after.status.as_str(),
                "responded": pending_after.responded_by_id == Some(owner.id),
                "erin_role": erin_role,
            })
        })),
    );
    flows.insert(
        "approve_again".into(),
        outcome(requests.approve(&pending_after, &r(&owner), None).await.map(|m| m.role)),
    );

    handle.settings().set_join_policy(JoinPolicy::Open).await?;
    let frank_request = requests.open(&r(&frank)).await;
    let frank_role = role(&team, &frank).await?;
    flows.insert(
        "request_open_policy".into(),
        outcome(frank_request.map(|request| json!({"status": request.status.as_str(), "frank_role": frank_role}))),
    );
    let grace_request = requests.open_with(RequestToJoin::new(r(&grace)).role("admin")).await;
    let grace_role = role(&team, &grace).await?;
    flows.insert(
        "request_open_policy_other_role".into(),
        outcome(grace_request.map(|request| json!({"status": request.status.as_str(), "grace_role": grace_role}))),
    );
    let grace_pending = requests
        .pending()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(500))?;
    flows.insert(
        "deny".into(),
        outcome(
            requests
                .deny(&grace_pending, &r(&owner))
                .await
                .map(|request| request.status.as_str()),
        ),
    );
    flows.insert(
        "deny_again".into(),
        outcome(
            requests
                .deny(&grace_pending, &r(&owner))
                .await
                .map(|request| request.status.as_str()),
        ),
    );

    handle.settings().set_join_policy(JoinPolicy::InviteOnly).await?;
    flows.insert(
        "request_invite_only".into(),
        outcome(requests.open(&r(&heidi)).await.map(|request| request.status.as_str())),
    );
    handle.settings().set_join_policy(JoinPolicy::Request).await?;
    flows.insert(
        "request_as_member".into(),
        outcome(requests.open(&r(&bob)).await.map(|request| request.status.as_str())),
    );

    flows.insert("remove".into(), json!(handle.members().remove(&r(&dave)).await?));
    flows.insert("remove_again".into(), json!(handle.members().remove(&r(&dave)).await?));
    let mut meta = Map::new();
    meta.insert("source".into(), json!("revive"));
    flows.insert(
        "revive".into(),
        outcome(
            handle
                .members()
                .add_with(AddMember::new(r(&dave), "user").meta(meta))
                .await
                .map(|member| {
                    json!({
                        "role": member.role,
                        "meta": member.meta.clone().unwrap_or(json!({})),
                        "trashed": member.deleted_at.is_some(),
                    })
                }),
        ),
    );

    let transferred = handle.transfer_ownership_to(&r(&dave)).await;
    let refreshed = Team::find(team.id.clone()).await?.unwrap_or_else(|| team.clone());
    let previous_owner_role = role(&team, &owner).await?;
    let new_owner_role = role(&team, &dave).await?;
    flows.insert(
        "transfer".into(),
        outcome(transferred.map(|_| {
            json!({
                "previous_owner_role": previous_owner_role,
                "new_owner_role": new_owner_role,
                "owned_by_new": refreshed.is_owned_by(&r(&dave)),
            })
        })),
    );

    flows.insert(
        "switch_non_member".into(),
        outcome(api.switch_to(&team, Some(&r(&heidi))).await.map(|()| true)),
    );
    let switched = api.switch_to(&team, Some(&r(&bob))).await;
    let current_is_team = is_current(&team).await?;
    let multiple = api.current_many().await?.len();
    flows.insert(
        "switch_member".into(),
        outcome(switched.map(|()| json!({"current_is_team": current_is_team, "multiple": multiple}))),
    );
    let other = api.create_team(CreateTeam::new("Globex")).await?;
    flows.insert(
        "set_many_with_outsider".into(),
        outcome(
            api.set_current_many(&[team.clone(), other.clone()], Some(&r(&bob)))
                .await
                .map(|()| true),
        ),
    );
    flows.insert("context_after_refusal".into(), json!(is_current(&team).await?));
    let inside = run_as(&other, is_current(&other)).await??;
    flows.insert(
        "run_as".into(),
        json!({"inside": inside, "restored": is_current(&team).await?}),
    );
    let inside = without_context(async { Ok::<_, TeamsError>(teams().await?.current().await?.is_none()) }).await?;
    flows.insert(
        "without_context".into(),
        json!({"inside": inside, "restored": is_current(&team).await?}),
    );
    api.set_current(None).await?;

    let mut active: Vec<Option<String>> = handle
        .members()
        .all()
        .await?
        .into_iter()
        .filter(teams_for_rust_laravel::Member::is_active)
        .map(|member| member.role)
        .collect();
    active.sort();
    flows.insert("active_members".into(), json!(active));

    testing_for_rust_laravel::goldens::assert_json_matches(DIR, "contract/flows.json", &Value::Object(flows));
    Ok(())
}
