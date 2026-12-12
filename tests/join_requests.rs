//! Join requests: the policies, approval and denial, the approvals engine and housekeeping.

// Integer host keys and a free team key type: the `uuid-keys` / `ulid-keys` / `uuid-ids` /
// `ulid-ids` builds run tests/string_keys.rs.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use approvals_for_rust_laravel::GivesApprovals;
use common::{reference, user};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use teams_for_rust_laravel::data::{CreateTeam, RequestToJoin};
use teams_for_rust_laravel::events::{JoinRequestApproved, JoinRequestCreated, JoinRequestDenied, JoinRequestExpired};
use teams_for_rust_laravel::{
    JoinPolicy, JoinRequest, JoinRequestStatus, Team, TeamsError, for_team, join_requests, teams,
};

async fn acme() -> Result<Team, TeamsError> {
    teams().await?.create_team(CreateTeam::new("Acme")).await
}

#[laravel::test(app = common::create)]
async fn a_request_waits_for_a_decision(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = laravel::event::fake();
    let (admin, bob) = (user("admin").await?, user("bob").await?);
    let team = acme().await?;
    let requests = for_team(&team).join_requests();
    let request = requests.open(&reference(&bob)).await?;
    events.assert_dispatched::<JoinRequestCreated>();
    assert!(request.is_pending());
    assert_eq!(request.requester(), reference(&bob));
    let seat = requests.approve(&request, &reference(&admin), Some("admin")).await?;
    assert_eq!(seat.role.as_deref(), Some("admin"));
    events.assert_dispatched::<JoinRequestApproved>();
    let stored = JoinRequest::find(request.id)
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    assert_eq!(stored.status, JoinRequestStatus::Approved);
    assert_eq!(stored.responded_by(), Some(reference(&admin)));
    let again = requests.approve(&stored, &reference(&admin), None).await;
    assert!(matches!(again, Err(TeamsError::JoinRequestNotPending { .. })));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_denied_request_seats_nobody(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = laravel::event::fake();
    let (admin, bob) = (user("admin").await?, user("bob").await?);
    let team = acme().await?;
    let other = teams().await?.create_team(CreateTeam::new("Globex")).await?;
    let request = for_team(&team).join_requests().open(&reference(&bob)).await?;
    let foreign = for_team(&other)
        .join_requests()
        .deny(&request, &reference(&admin))
        .await;
    assert!(matches!(foreign, Err(TeamsError::JoinRequestNotInTeam { .. })));
    let denied = for_team(&team)
        .join_requests()
        .deny(&request, &reference(&admin))
        .await?;
    assert_eq!(denied.status, JoinRequestStatus::Denied);
    events.assert_dispatched::<JoinRequestDenied>();
    assert!(!for_team(&team).members().has(&reference(&bob)).await?);
    // A denied requester may ask again.
    let fresh = for_team(&team).join_requests().open(&reference(&bob)).await?;
    assert_ne!(fresh.id, request.id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_open_team_seats_requests_for_the_default_role(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (bob, carol, dave) = (user("bob").await?, user("carol").await?, user("dave").await?);
    let team = acme().await?;
    let settings = for_team(&team).settings();
    settings.set_join_policy(JoinPolicy::Open).await?;
    settings.set_default_member_role(Some("viewer")).await?;
    let request = for_team(&team).join_requests().open(&reference(&bob)).await?;
    assert_eq!(request.status, JoinRequestStatus::Approved);
    let seat = team.find_member(&reference(&bob)).await?.and_then(|seat| seat.role);
    assert_eq!(seat.as_deref(), Some("viewer"));
    let other_role = for_team(&team)
        .join_requests()
        .open_with(RequestToJoin::new(reference(&carol)).role("admin"))
        .await?;
    assert!(other_role.is_pending());
    settings.set_require_approval_to_join(true).await?;
    assert!(
        for_team(&team)
            .join_requests()
            .open(&reference(&dave))
            .await?
            .is_pending()
    );
    let already = for_team(&team).join_requests().open(&reference(&bob)).await;
    assert!(matches!(already, Err(TeamsError::AlreadyMember { .. })));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn lapsed_requests_are_declined_and_old_ones_pruned(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let events = laravel::event::fake();
    let (bob, carol, admin) = (user("bob").await?, user("carol").await?, user("admin").await?);
    let team = acme().await?;
    let now = laravel::now().timestamp();
    let lapsed = for_team(&team)
        .join_requests()
        .open_with(RequestToJoin::new(reference(&bob)).expires_at(now - 1.second()))
        .await?;
    assert!(lapsed.is_expired());
    let live = for_team(&team)
        .join_requests()
        .open_with(RequestToJoin::new(reference(&carol)).expires_at(now + 1.hour()))
        .await?;
    assert_eq!(join_requests().expire().await?, 1);
    events.assert_dispatched_times::<JoinRequestExpired>(1);
    let declined = JoinRequest::find(lapsed.id).await?.ok_or_else(|| laravel::abort(500))?;
    assert_eq!(declined.status, JoinRequestStatus::Denied);
    assert_eq!(declined.responded_by(), None);
    assert_eq!(join_requests().expire().await?, 0);

    for_team(&team).join_requests().deny(&live, &reference(&admin)).await?;
    assert_eq!(join_requests().prune().await?, 0);
    app.travel(31.days());
    assert_eq!(join_requests().prune().await?, 2);
    assert_eq!(JoinRequest::query().count().await?, 0);
    Ok(())
}

fn with_approvals() -> Application {
    common::create_with(&[("TEAMS_APPROVALS", "true")])
}

#[laravel::test(app = with_approvals)]
async fn the_approvals_engine_decides_a_request(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (admin, bob, carol) = (user("admin").await?, user("bob").await?, user("carol").await?);
    let team = acme().await?;
    let requests = for_team(&team)
        .join_requests()
        .require_approval_from([reference(&admin)]);
    let request = requests.open(&reference(&bob)).await?;
    assert!(request.is_pending());
    admin.approve(&request.reference(), None).await?;
    let decided = JoinRequest::find(request.id)
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    assert_eq!(decided.status, JoinRequestStatus::Approved);
    assert_eq!(decided.responded_by(), Some(reference(&admin)));
    assert!(for_team(&team).members().has_active(&reference(&bob)).await?);

    let request = requests.open(&reference(&carol)).await?;
    admin.reject(&request.reference(), Some("no".into())).await?;
    let decided = JoinRequest::find(request.id)
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    assert_eq!(decided.status, JoinRequestStatus::Denied);
    assert!(!for_team(&team).members().has(&reference(&carol)).await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn without_the_engine_named_approvers_are_ignored(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (admin, bob) = (user("admin").await?, user("bob").await?);
    let team = acme().await?;
    let request = for_team(&team)
        .join_requests()
        .require_approval_from([reference(&admin)])
        .open(&reference(&bob))
        .await?;
    // No round was opened, so an approval of the request decides nothing here.
    admin.approve(&request.reference(), None).await?;
    let stored = JoinRequest::find(request.id)
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    assert!(stored.is_pending());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_failed_auto_approval_leaves_no_request_behind(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (bob, carol) = (user("bob").await?, user("carol").await?);
    let team = acme().await?;
    let handle = for_team(&team);
    handle.settings().set_join_policy(JoinPolicy::Open).await?;
    handle.members().add(&reference(&bob), "member").await?;
    handle.settings().set_max_seats(Some(1)).await?;
    let full = handle.join_requests().open(&reference(&carol)).await;
    assert!(
        matches!(full, Err(TeamsError::MaxSeatsReached { count: 1 })),
        "{full:?}"
    );
    // All or nothing: no pending request is left for a retry to return as "already asked".
    assert_eq!(team.join_requests().count().await?, 0);
    handle.settings().set_max_seats(None).await?;
    let request = handle.join_requests().open(&reference(&carol)).await?;
    assert_eq!(request.status, JoinRequestStatus::Approved);
    Ok(())
}

fn racing() -> Application {
    common::shared("join_race", &[])
}

/// Concurrent requests from one requester serialise on the team's row: one pending request.
/// PostgreSQL and MySQL only (SQLite has one writer at a time).
#[laravel::test(app = racing)]
async fn racing_requests_leave_one_pending_row(app: Application) -> laravel::Result<()> {
    if common::on_sqlite() {
        return Ok(());
    }
    app.command("migrate:fresh --force").await.assert_successful();
    let bob = reference(&user("bob").await?);
    let team = acme().await?;
    let tasks: Vec<_> = (0..6)
        .map(|_| {
            let (team, bob) = (team.clone(), bob.clone());
            laravel::task::spawn(async move { for_team(&team).join_requests().open(&bob).await })
        })
        .collect();
    let mut ids = Vec::new();
    for task in tasks {
        ids.push(task.await??.id);
    }
    ids.dedup();
    assert_eq!(ids.len(), 1, "every call returns the one pending request");
    assert_eq!(team.join_requests().count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_trashed_team_seats_nobody(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (admin, bob, carol) = (user("admin").await?, user("bob").await?, user("carol").await?);
    let mut team = acme().await?;
    let request = for_team(&team).join_requests().open(&reference(&bob)).await?;
    for_team(&team).members().add(&reference(&carol), "member").await?;
    let invite = for_team(&team).invites().create("member").await?;
    team.trash().await?;

    // PHP's `$request->team` is null for a trashed team: nobody is seated, the request stays.
    let approved = for_team(&team)
        .join_requests()
        .approve(&request, &reference(&admin), None)
        .await;
    assert!(approved.is_err(), "{approved:?}");
    assert!(!team.has_member(&reference(&bob)).await?);
    assert_eq!(
        JoinRequest::find(request.id).await?.map(|stored| stored.status),
        Some(JoinRequestStatus::Pending)
    );
    assert!(request.load_team().await?.is_none());
    // The other per-row helpers don't act on a trashed team either.
    assert!(invite.load_team().await?.is_none());
    assert!(matches!(
        invite.revoke().await,
        Err(TeamsError::InviteTeamMissing { .. })
    ));
    let membership = teams_for_rust_laravel::Member::not_trashed()
        .filter(teams_for_rust_laravel::Member::team_id.eq(team.id.clone()))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    assert!(membership.load_team().await?.is_none());
    assert!(!membership.remove_from_team().await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_lapsed_pending_request_can_no_longer_be_decided(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let (admin, bob, carol) = (user("admin").await?, user("bob").await?, user("carol").await?);
    let team = acme().await?;
    let requests = for_team(&team).join_requests();
    let lapsing = laravel::now().timestamp() + 1.hours();
    let late = requests
        .open_with(RequestToJoin::new(reference(&bob)).expires_at(lapsing))
        .await?;
    let also_late = requests
        .open_with(RequestToJoin::new(reference(&carol)).expires_at(lapsing))
        .await?;
    app.travel(2.hours());
    // Past its expiry, before the sweep ran: still `pending`, but neither decision takes it.
    let approved = requests.approve(&late, &reference(&admin), None).await;
    assert!(
        matches!(approved, Err(TeamsError::JoinRequestNotPending { .. })),
        "{approved:?}"
    );
    assert!(!team.has_member(&reference(&bob)).await?);
    let denied = requests.deny(&also_late, &reference(&admin)).await;
    assert!(
        matches!(denied, Err(TeamsError::JoinRequestNotPending { .. })),
        "{denied:?}"
    );
    for id in [late.id, also_late.id] {
        assert_eq!(
            JoinRequest::find(id).await?.map(|stored| stored.status),
            Some(JoinRequestStatus::Pending)
        );
    }
    Ok(())
}
