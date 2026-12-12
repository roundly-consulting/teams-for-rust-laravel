//! Members, invites and ownership: the rules, the events and the housekeeping.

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
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, json};
use teams_for_rust_laravel::data::{AddMember, CreateInvite, CreateTeam};
use teams_for_rust_laravel::events::{
    InviteAccepted, InviteCreated, InviteResent, InviteRevoked, MembershipExpired, MembershipExpiringSoon,
    TeamMemberAdded, TeamMemberDeleted, TeamMemberRoleChanged, TeamOwnershipTransferred,
};
use teams_for_rust_laravel::{HasTeams, Invite, Member, Team, TeamsError, for_team, invites, members, teams};

async fn acme(owner: &User) -> Result<Team, TeamsError> {
    teams()
        .await?
        .create_team(CreateTeam::new("Acme").owner(reference(owner)))
        .await
}

#[laravel::test(app = common::create)]
async fn a_new_team_seats_its_owner(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = laravel::event::fake();
    let owner = user("owner").await?;
    let mut meta = Map::new();
    meta.insert("plan".into(), json!("pro"));
    let team = teams()
        .await?
        .create_team(CreateTeam::new("Acme").owner(reference(&owner)).meta(meta))
        .await?;
    assert_eq!(team.meta_map().get("plan"), Some(&json!("pro")));
    assert!(team.is_owned_by(&reference(&owner)));
    let seat = team
        .find_member(&reference(&owner))
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    assert_eq!(seat.role.as_deref(), Some("owner"));
    events.assert_dispatched_where::<TeamMemberAdded>(|event| !event.revived);

    let ownerless = teams().await?.create_team(CreateTeam::new("Nobody's")).await?;
    assert!(ownerless.owner().is_none());
    assert!(ownerless.members().get().await?.is_empty());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn adding_updates_an_active_member_in_place(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = laravel::event::fake();
    let (owner, bob) = (user("owner").await?, user("bob").await?);
    let team = acme(&owner).await?;
    let first = for_team(&team).members().add(&reference(&bob), "member").await?;
    let again = for_team(&team).members().add(&reference(&bob), "admin").await?;
    assert_eq!(first.id, again.id);
    assert_eq!(again.role.as_deref(), Some("admin"));
    events.assert_dispatched_where::<TeamMemberRoleChanged>(|event| {
        event.previous_role.as_deref() == Some("member") && event.member.role.as_deref() == Some("admin")
    });
    // Same role: nothing changes, nothing is announced.
    for_team(&team).members().add(&reference(&bob), "admin").await?;
    events.assert_dispatched_times::<TeamMemberRoleChanged>(1);
    // "5" and 5 are one member; "05", "+5" and " 5" are refused, never aliased.
    assert!(
        for_team(&team)
            .members()
            .has(&ModelRef::new("user", bob.id.to_string()))
            .await?
    );
    for alias in [format!("0{}", bob.id), format!("+{}", bob.id), format!(" {}", bob.id)] {
        assert!(
            matches!(
                for_team(&team)
                    .members()
                    .has(&ModelRef::new("user", alias.clone()))
                    .await,
                Err(TeamsError::UnsupportedKey(_))
            ),
            "{alias}"
        );
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn removing_soft_deletes_and_adding_again_revives(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = laravel::event::fake();
    let (owner, bob) = (user("owner").await?, user("bob").await?);
    let team = acme(&owner).await?;
    let seat = for_team(&team).members().add(&reference(&bob), "member").await?;
    assert!(for_team(&team).members().remove(&reference(&bob)).await?);
    events.assert_dispatched::<TeamMemberDeleted>();
    assert!(!for_team(&team).members().has(&reference(&bob)).await?);
    assert!(!for_team(&team).members().remove(&reference(&bob)).await?);
    let revived = for_team(&team).members().add(&reference(&bob), "admin").await?;
    assert_eq!(revived.id, seat.id);
    assert!(revived.deleted_at.is_none());
    events.assert_dispatched_where::<TeamMemberAdded>(|event| event.revived);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn role_changes_need_a_member(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (owner, bob) = (user("owner").await?, user("bob").await?);
    let team = acme(&owner).await?;
    let missing = for_team(&team).members().change_role(&reference(&bob), "admin").await;
    assert!(matches!(missing, Err(TeamsError::MemberNotFound { .. })));
    for_team(&team).members().add(&reference(&bob), "member").await?;
    let changed = for_team(&team).members().change_role(&reference(&bob), "admin").await?;
    assert_eq!(changed.role.as_deref(), Some("admin"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_seat_cap_counts_active_members(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (owner, bob, carol) = (user("owner").await?, user("bob").await?, user("carol").await?);
    let team = acme(&owner).await?;
    for_team(&team).settings().set_max_seats(Some(2)).await?;
    for_team(&team).members().add(&reference(&bob), "member").await?;
    let full = for_team(&team).members().add(&reference(&carol), "member").await;
    assert!(matches!(full, Err(TeamsError::MaxSeatsReached { count: 2 })));
    // A lapsed seat frees its place.
    let mut seat = team
        .find_member(&reference(&bob))
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    update!(seat {
        expires_at: Some(laravel::now().timestamp() - 1.second())
    })
    .await?;
    for_team(&team).members().add(&reference(&carol), "member").await?;
    assert!(for_team(&team).members().has_active(&reference(&carol)).await?);
    assert!(!for_team(&team).members().has_active(&reference(&bob)).await?);
    Ok(())
}

fn with_start_dates() -> Application {
    common::create_with(&[("TEAMS_MEMBERS_START_DATES", "true")])
}

#[laravel::test(app = common::create)]
async fn start_dates_are_off_by_default(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (owner, bob) = (user("owner").await?, user("bob").await?);
    let team = acme(&owner).await?;
    let later = laravel::now().timestamp() + 24.hours();
    let refused = for_team(&team)
        .members()
        .add_with(AddMember::new(reference(&bob), "member").starts_at(later))
        .await;
    assert!(matches!(refused, Err(TeamsError::StartDatesDisabled)));
    Ok(())
}

#[laravel::test(app = with_start_dates)]
async fn a_membership_can_start_later(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let (owner, bob) = (user("owner").await?, user("bob").await?);
    let team = acme(&owner).await?;
    let now = laravel::now().timestamp();
    let window = for_team(&team)
        .members()
        .add_with(
            AddMember::new(reference(&bob), "member")
                .starts_at(now + 48.hours())
                .expires_at(now + 24.hours()),
        )
        .await;
    assert!(matches!(window, Err(TeamsError::MembershipWindow)));
    let upcoming = for_team(&team)
        .members()
        .add_with(AddMember::new(reference(&bob), "member").starts_at(now + 24.hours()))
        .await?;
    assert!(!upcoming.has_started());
    assert!(!upcoming.is_active());
    assert!(for_team(&team).members().has(&reference(&bob)).await?);
    assert!(!for_team(&team).members().has_active(&reference(&bob)).await?);
    assert!(!team.is_accessible_by(&reference(&bob)).await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_invite_is_single_use_by_default(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = laravel::event::fake();
    let (owner, bob, carol) = (user("owner").await?, user("bob").await?, user("carol").await?);
    let team = acme(&owner).await?;
    let invite = for_team(&team)
        .invites()
        .create_with(CreateInvite::new("member").invited_by(reference(&owner)))
        .await?;
    events.assert_dispatched::<InviteCreated>();
    assert_eq!(invite.invited_by(), Some(reference(&owner)));
    assert_eq!(invite.remaining_seats(), Some(1));
    let seat = invites().accept_code(&invite.code, &reference(&bob), None).await?;
    assert_eq!(seat.accepted_invite_id, Some(invite.id));
    events.assert_dispatched::<InviteAccepted>();
    let used = invites().accept_code(&invite.code, &reference(&carol), None).await;
    assert!(matches!(used, Err(TeamsError::InviteNotFound { .. })), "{used:?}");
    // PHP order: a used-up invite reports exhausted before unavailable.
    let stale = invites().accept(&invite, &reference(&carol), None).await;
    assert!(matches!(stale, Err(TeamsError::InviteExhausted { .. })), "{stale:?}");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn concurrent_accepts_seat_exactly_the_uses_left(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let owner = user("owner").await?;
    let team = acme(&owner).await?;
    let invite = for_team(&team)
        .invites()
        .create_with(CreateInvite::new("member").max_uses(Some(2)))
        .await?;
    let mut people = Vec::new();
    for name in ["a", "b", "c", "d", "e"] {
        people.push(reference(&user(name).await?));
    }
    let handle = invites();
    let attempts = people.iter().map(|person| handle.accept(&invite, person, None));
    let outcomes = futures_util::future::join_all(attempts).await;
    let seated = outcomes.iter().filter(|outcome| outcome.is_ok()).count();
    assert_eq!(seated, 2, "{outcomes:?}");
    let stored = Invite::query().filter(Invite::id.eq(invite.id)).first().await?;
    let stored = stored.ok_or_else(|| laravel::abort(500))?;
    assert_eq!(stored.uses, 2);
    assert!(stored.deleted_at.is_some());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_unlimited_invite_seats_everyone_and_counts(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let owner = user("owner").await?;
    let team = acme(&owner).await?;
    let invite = for_team(&team)
        .invites()
        .create_with(CreateInvite::new("member").max_uses(None))
        .await?;
    assert_eq!(invite.remaining_seats(), None);
    assert!(invite.has_remaining_seats());
    for name in ["a", "b", "c"] {
        invites()
            .accept_code(&invite.code, &reference(&user(name).await?), None)
            .await?;
    }
    let stored = invites().find(&invite.code).await?.ok_or_else(|| laravel::abort(500))?;
    assert_eq!(stored.uses, 3);
    assert_eq!(stored.accepted_members().count().await?, 3);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn invites_resend_revoke_and_stay_in_their_team(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let events = laravel::event::fake();
    let owner = user("owner").await?;
    let team = acme(&owner).await?;
    let other = teams().await?.create_team(CreateTeam::new("Globex")).await?;
    let invite = for_team(&team)
        .invites()
        .create_with(CreateInvite::new("member").expires_at(laravel::now().timestamp() + 1.hour()))
        .await?;
    let resent = for_team(&team).invites().resend(&invite).await?;
    assert_eq!(
        resent.expires_at.as_second(),
        (laravel::now().timestamp() + 168.hours()).as_second()
    );
    events.assert_dispatched::<InviteResent>();
    let foreign = for_team(&other).invites().revoke(&invite).await;
    assert!(matches!(foreign, Err(TeamsError::InviteNotInTeam { .. })));
    assert!(for_team(&team).invites().revoke(&invite).await?);
    events.assert_dispatched::<InviteRevoked>();
    // Like PHP's soft delete, revoking again stamps again and reports true.
    assert!(for_team(&team).invites().revoke(&invite).await?);
    assert!(for_team(&team).invites().pending().await?.is_empty());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_invite_to_a_deleted_team_is_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (owner, bob) = (user("owner").await?, user("bob").await?);
    let team = acme(&owner).await?;
    let invite = for_team(&team).invites().create("member").await?;
    let mut doomed = team.clone();
    update!(doomed {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await?;
    let refused = invites().accept(&invite, &reference(&bob), None).await;
    assert!(
        matches!(refused, Err(TeamsError::InviteTeamMissing { .. })),
        "{refused:?}"
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn pruning_clears_spent_invites_and_old_members(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let events = laravel::event::fake();
    let (owner, bob, carol) = (user("owner").await?, user("bob").await?, user("carol").await?);
    let team = acme(&owner).await?;
    let now = laravel::now().timestamp();
    for_team(&team)
        .invites()
        .create_with(CreateInvite::new("member").expires_at(now - (40 * 24).hours()))
        .await?;
    for_team(&team)
        .invites()
        .create_with(CreateInvite::new("member").expires_at(now - 1.second()))
        .await?;
    for_team(&team).invites().create("member").await?;
    // A revoked invite (trashed) that lapsed over a month ago goes too; a recently revoked one stays.
    let revoked = for_team(&team)
        .invites()
        .create_with(CreateInvite::new("member").expires_at(now - (40 * 24).hours()))
        .await?;
    for_team(&team).invites().revoke(&revoked).await?;
    let recently_revoked = for_team(&team).invites().create("member").await?;
    for_team(&team).invites().revoke(&recently_revoked).await?;
    // Only invites lapsed for over a month go; a fresh lapse stays for the record.
    assert_eq!(invites().prune().await?, 2);
    assert_eq!(Invite::not_trashed().count().await?, 2);
    assert_eq!(Invite::only_trashed().count().await?, 1);

    for_team(&team)
        .members()
        .add_with(AddMember::new(reference(&bob), "member").expires_at(now - 960.hours()))
        .await?;
    for_team(&team)
        .members()
        .add_with(AddMember::new(reference(&carol), "member").expires_at(now - 24.hours()))
        .await?;
    assert_eq!(members().prune().await?, 1);
    events.assert_dispatched_times::<MembershipExpired>(1);
    assert!(!for_team(&team).members().has(&reference(&bob)).await?);
    assert!(for_team(&team).members().has(&reference(&carol)).await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn expiring_members_are_found_and_notified(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let events = laravel::event::fake();
    let (owner, bob, carol) = (user("owner").await?, user("bob").await?, user("carol").await?);
    let team = acme(&owner).await?;
    let now = laravel::now().timestamp();
    for_team(&team)
        .members()
        .add_with(AddMember::new(reference(&bob), "member").expires_at(now + 48.hours()))
        .await?;
    for_team(&team)
        .members()
        .add_with(AddMember::new(reference(&carol), "member").expires_at(now + 480.hours()))
        .await?;
    let soon: Vec<ModelRef> = members().expiring(None).await?.iter().map(Member::member).collect();
    assert_eq!(soon, [reference(&bob)]);
    assert_eq!(members().expiring(Some(30)).await?.len(), 2);
    assert_eq!(members().notify_expiring(Some(3)).await?.len(), 1);
    events.assert_dispatched_times::<MembershipExpiringSoon>(1);
    // A window past the calendar's end lists everything still to lapse; a negative one, nothing.
    assert_eq!(members().expiring(Some(10_000_000)).await?.len(), 2);
    assert_eq!(members().expiring(Some(i64::MAX)).await?.len(), 2);
    assert_eq!(members().expiring(Some(-5)).await?.len(), 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn ownership_moves_between_members(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = laravel::event::fake();
    let (owner, bob, eve) = (user("owner").await?, user("bob").await?, user("eve").await?);
    let team = acme(&owner).await?;
    for_team(&team).members().add(&reference(&bob), "member").await?;
    let moved = for_team(&team).transfer_ownership_to(&reference(&bob)).await?;
    assert!(moved.is_owned_by(&reference(&bob)));
    events.assert_dispatched_where::<TeamOwnershipTransferred>(|event| {
        event.previous_owner == Some(reference(&owner)) && event.new_owner == reference(&bob)
    });
    let previous = team.find_member(&reference(&owner)).await?.and_then(|seat| seat.role);
    assert_eq!(previous.as_deref(), Some("admin"));
    // A stale copy of the team still transfers from the stored owner.
    let back = for_team(&team).transfer_ownership_to(&reference(&owner)).await?;
    assert!(back.is_owned_by(&reference(&owner)));
    let stored = Team::find(team.id.clone()).await?.ok_or_else(|| laravel::abort(500))?;
    assert!(stored.is_owned_by(&reference(&owner)));
    let demoted = team.find_member(&reference(&bob)).await?.and_then(|seat| seat.role);
    assert_eq!(demoted.as_deref(), Some("admin"));
    events.assert_dispatched_where::<TeamOwnershipTransferred>(|event| {
        event.previous_owner == Some(reference(&bob)) && event.new_owner == reference(&owner)
    });
    let moved = back;
    // Like PHP, a new owner from outside is seated as owner.
    let outsider = for_team(&moved).transfer_ownership_to(&reference(&eve)).await?;
    assert!(outsider.is_owned_by(&reference(&eve)));
    let seat = moved.find_member(&reference(&eve)).await?.and_then(|seat| seat.role);
    assert_eq!(seat.as_deref(), Some("owner"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn host_models_see_their_teams(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (owner, bob) = (user("owner").await?, user("bob").await?);
    let team = acme(&owner).await?;
    let other = teams()
        .await?
        .create_team(CreateTeam::new("Globex").owner(reference(&bob)))
        .await?;
    for_team(&team).members().add(&reference(&bob), "member").await?;
    let teams_of = |seats: Vec<Member>| {
        let mut keys: Vec<String> = seats.into_iter().map(|seat| seat.team_id.to_string()).collect();
        keys.sort();
        keys
    };
    let mut both = vec![team.id.to_string(), other.id.to_string()];
    both.sort();
    assert_eq!(teams_of(bob.teams().await?), both);
    let names_owned: Vec<String> = bob.owned_teams().await?.into_iter().map(|team| team.name).collect();
    assert_eq!(names_owned, ["Globex"]);
    assert!(bob.belongs_to_team(&team).await?);
    assert!(bob.is_member_of(&team).await?);
    assert!(bob.is_active_member_of(&team).await?);
    assert!(bob.owns_team(&other));
    assert!(!bob.owns_team(&team));
    assert!(bob.has_team_role(&team, "member").await?);
    assert_eq!(bob.team_role(&team).await?.map(|role| role.key), None);
    assert_eq!(teams_of(bob.teams_with_role("member").await?), [team.id.to_string()]);
    assert!(bob.has_team().await?);
    assert!(!user("loner").await?.has_team().await?);
    Ok(())
}

fn starting_later() -> Application {
    common::create_with(&[("TEAMS_MEMBERS_START_DATES", "true")])
}

/// A date after 2038-01-19 fits every expiry and start date. On MySQL, Laravel Rust's
/// `timestamp()` is already a `DATETIME` column, so the port needs no counterpart of PHP's
/// `0009_change_expiry_columns_to_datetime`; this pins it.
#[laravel::test(app = starting_later)]
async fn far_expiries_and_start_dates_are_stored(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (owner, bob, carol) = (user("owner").await?, user("bob").await?, user("carol").await?);
    let team = acme(&owner).await?;
    let far: laravel::time::Timestamp = "2040-01-01T00:00:00Z".parse().map_err(laravel::Error::from)?;
    let member = for_team(&team)
        .members()
        .add_with(
            AddMember::new(reference(&bob), "member")
                .expires_at(far)
                .starts_at(far - 1.hour()),
        )
        .await?;
    assert_eq!(member.expires_at, Some(far));
    let invite = for_team(&team)
        .invites()
        .create_with(CreateInvite::new("member").expires_at(far))
        .await?;
    assert_eq!(invite.expires_at, far);
    let request = for_team(&team)
        .join_requests()
        .open_with(teams_for_rust_laravel::data::RequestToJoin::new(reference(&carol)).expires_at(far))
        .await?;
    assert_eq!(request.expires_at, Some(far));
    let stored = Member::find(member.id).await?.ok_or_else(|| laravel::abort(500))?;
    assert_eq!((stored.expires_at, stored.starts_at), (Some(far), Some(far - 1.hour())));
    Ok(())
}
