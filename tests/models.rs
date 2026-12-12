//! The models' factories, query roots and helpers.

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
use teams_for_rust_laravel::data::CreateTeam;
use teams_for_rust_laravel::{
    Invite, JoinRequest, Member, RoleDefinition, Team, TeamRole, TeamsError, for_team, teams,
};

#[laravel::test(app = common::create)]
async fn the_team_factory_and_helpers(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let owner = reference(&user("owner").await?);
    let public = Team::factory().public().owned_by(&owner).create().await?;
    let private = Team::factory().create().await?;
    assert!(public.is_owned_by(&owner));
    assert_eq!(public.owner(), Some(owner.clone()));
    assert_eq!(private.owner(), None);
    assert!(!public.is_trashed());
    assert!(public.meta_map().is_empty());
    let listed: Vec<_> = Team::public().get().await?.into_iter().map(|team| team.id).collect();
    assert_eq!(listed, std::slice::from_ref(&public.id));

    let team = teams()
        .await?
        .create_team(CreateTeam::new("Acme").owner(owner.clone()))
        .await?;
    let bob = reference(&user("bob").await?);
    for_team(&team).members().add(&bob, "admin").await?;
    assert_eq!(Team::with_member(&bob).await?.len(), 1);
    assert!(team.has_member(&bob).await?);
    assert!(team.has_active_member(&bob).await?);
    assert!(team.member_has_role(&bob, "admin").await?);
    assert!(!team.member_has_role(&bob, "owner").await?);
    assert!(team.is_accessible_by(&bob).await?);
    assert!(team.find_member(&bob).await?.is_some());
    assert_eq!(team.members().count().await?, 2);
    assert_eq!(team.invites().count().await?, 0);
    assert_eq!(team.join_requests().count().await?, 0);
    assert_eq!(team.team_roles().count().await?, 0);
    assert_eq!(team.scoped_key("")?, format!("teams/{}", team.id));
    assert_eq!(team.scoped_key("/files/")?, format!("teams/{}/files", team.id));
    assert!(matches!(
        team.scoped_key("files/../../secrets"),
        Err(TeamsError::UnsafeScopedKey { .. })
    ));
    // Not nested: its own root, at depth 0.
    assert!(team.parent().await?.is_none());
    assert!(team.children().await?.is_empty());
    assert_eq!(team.root().await?.id, team.id);
    assert_eq!(team.depth().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_invite_factory_and_helpers(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let open = Invite::factory().in_team(&team).create().await?;
    let lapsed = Invite::factory().in_team(&team).expired().create().await?;
    let addressed = Invite::factory()
        .in_team(&team)
        .for_email(" Jane@Acme.test ")
        .unlimited()
        .create()
        .await?;
    assert_eq!(addressed.email.as_deref(), Some("jane@acme.test"));
    assert!(lapsed.is_expired());
    assert!(!open.is_expired());
    assert!(!open.is_trashed());
    assert!(open.invited_by().is_none());
    assert!(open.meta_map().is_empty());
    assert_eq!(open.remaining_seats(), Some(1));
    assert!(open.has_remaining_seats());
    assert_eq!(addressed.remaining_seats(), None);
    assert_eq!(Invite::pending(Invite::not_trashed()).count().await?, 2);
    assert_eq!(
        Invite::for_email(Invite::not_trashed(), "JANE@acme.test")
            .count()
            .await?,
        1
    );
    assert_eq!(open.load_team().await?.map(|team| team.id), Some(team.id.clone()));

    let bob = reference(&user("bob").await?);
    open.accept_by(&bob, None).await?;
    let used = Invite::find(open.id).await?.ok_or_else(|| laravel::abort(500))?;
    assert!(used.is_exhausted());
    assert_eq!(used.consumed_seats(), 1);
    assert_eq!(used.accepted_members().count().await?, 1);
    let resent = addressed.resend().await?;
    assert_ne!(resent.code, addressed.code);
    assert!(resent.revoke().await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_member_factory_and_helpers(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let bob = reference(&user("bob").await?);
    let carol = reference(&user("carol").await?);
    let current = Member::factory().in_team(&team).of(&bob).role("admin").create().await?;
    let lapsed = Member::factory().in_team(&team).of(&carol).expired().create().await?;
    assert!(current.is_of(&bob));
    assert_eq!(current.member(), bob);
    assert!(current.is_active());
    assert!(current.has_started());
    assert!(!current.is_trashed());
    assert!(current.meta_map().is_empty());
    assert!(lapsed.is_expired());
    assert!(!lapsed.is_active());
    assert_eq!(Member::active(Member::not_trashed()).count().await?, 1);
    assert_eq!(Member::expired(Member::not_trashed()).count().await?, 1);
    assert_eq!(Member::upcoming(Member::not_trashed()).count().await?, 0);
    assert_eq!(Member::expiring_within(Member::not_trashed(), 7).count().await?, 0);
    assert_eq!(current.load_team().await?.map(|team| team.id), Some(team.id.clone()));
    assert!(current.resolved_role().await?.is_none());
    assert!(current.remove_from_team().await?);
    assert!(!team.has_member(&bob).await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_join_request_and_role_factories(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let team = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let bob = reference(&user("bob").await?);
    let request = JoinRequest::factory()
        .in_team(&team)
        .from_requester(&bob)
        .create()
        .await?;
    assert_eq!(request.requester(), bob);
    assert!(request.is_pending());
    assert!(!request.is_expired());
    assert!(request.responded_by().is_none());
    assert!(request.meta_map().is_empty());
    assert_eq!(request.reference().kind, "team_join_request");
    assert_eq!(request.load_team().await?.map(|team| team.id), Some(team.id.clone()));
    assert_eq!(JoinRequest::pending(JoinRequest::not_trashed()).count().await?, 1);
    assert_eq!(
        JoinRequest::expired_pending(JoinRequest::not_trashed()).count().await?,
        0
    );

    let role = TeamRole::factory().in_team(&team).create().await?;
    assert_eq!(TeamRole::not_trashed().count().await?, 1);
    assert_eq!(role.to_role().key, role.key);
    let global = RoleDefinition::factory().create().await?;
    assert_eq!(RoleDefinition::not_trashed().count().await?, 1);
    assert_eq!(global.to_role().key, global.key);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_host_model_points_at_its_current_team(app: Application) -> laravel::Result<()> {
    use teams_for_rust_laravel::BelongsToTeam;
    let _ = &app;
    let ada = user("ada").await?;
    assert!(ada.team().await?.is_none());
    let acme = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let events = laravel::event::fake();
    let ada = ada.switch_team_to(&acme).await?;
    assert_eq!(ada.current_team_id, Some(acme.id.clone()));
    assert_eq!(ada.team().await?.map(|team| team.id), Some(acme.id));
    // A model write, as PHP's `save()`: the model's events fire.
    events.assert_dispatched::<laravel::model::Updated<common::User>>();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn switching_a_scoped_row_runs_the_write_guard(app: Application) -> laravel::Result<()> {
    use teams_for_rust_laravel::BelongsToTeam;
    let _ = &app;
    let api = teams().await?;
    let acme = api.create_team(CreateTeam::new("Acme")).await?;
    let globex = api.create_team(CreateTeam::new("Globex")).await?;
    let project = teams_for_rust_laravel::run_as(&acme, async {
        laravel::model::create!(common::Project { name: "rocket", .. }).await
    })
    .await??;
    // Moving a row into a team outside the context is refused, as `update!` refuses it.
    let moved = teams_for_rust_laravel::run_as(&acme, project.switch_team_to(&globex)).await?;
    assert!(moved.is_err(), "{moved:?}");
    let stored = teams_for_rust_laravel::without_team_scope(common::Project::find(project.id)).await?;
    assert_eq!(stored.map(|row| row.team_id), Some(acme.id.clone()));
    // Without a context at all, too.
    assert!(project.switch_team_to(&globex).await.is_err());
    // Inside both teams' context it moves.
    let bob = reference(&user("bob").await?);
    for team in [&acme, &globex] {
        for_team(team).members().add(&bob, "member").await?;
    }
    api.set_current_many(&[acme.clone(), globex.clone()], Some(&bob))
        .await?;
    let moved = project.switch_team_to(&globex).await?;
    assert_eq!(moved.team_id, globex.id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn every_model_soft_deletes_like_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let owner = reference(&user("owner").await?);
    let mut team = teams()
        .await?
        .create_team(CreateTeam::new("Acme").owner(owner.clone()))
        .await?;
    let bob = reference(&user("bob").await?);
    for_team(&team).members().add(&bob, "member").await?;

    // Trashing a team keeps its memberships: it only leaves the live readers.
    team.trash().await?;
    assert!(team.is_trashed());
    assert!(
        Team::not_trashed()
            .filter(Team::id.eq(team.id.clone()))
            .first()
            .await?
            .is_none()
    );
    assert_eq!(Team::only_trashed().count().await?, 1);
    assert_eq!(
        Member::not_trashed()
            .filter(Member::team_id.eq(team.id.clone()))
            .count()
            .await?,
        2
    );
    team.restore().await?;
    assert!(!team.is_trashed());
    assert_eq!(Team::only_trashed().count().await?, 0);
    assert!(
        Team::not_trashed()
            .filter(Team::id.eq(team.id.clone()))
            .first()
            .await?
            .is_some()
    );

    // Each model: trash → only_trashed, restore → live, force_delete → gone.
    let mut member = team.find_member(&bob).await?.ok_or_else(|| laravel::abort(500))?;
    member.trash().await?;
    assert_eq!(Member::only_trashed().count().await?, 1);
    member.restore().await?;
    assert_eq!(Member::only_trashed().count().await?, 0);
    let mut invite = Invite::factory().create().await?;
    invite.trash().await?;
    assert_eq!(Invite::only_trashed().count().await?, 1);
    invite.restore().await?;
    invite.force_delete().await?;
    assert_eq!(Invite::query().count().await?, 0);
    let mut request = JoinRequest::factory().create().await?;
    request.trash().await?;
    request.trash().await?;
    assert_eq!(JoinRequest::only_trashed().count().await?, 1);
    request.force_delete().await?;
    let mut definition = RoleDefinition::factory().create().await?;
    definition.trash().await?;
    assert_eq!(RoleDefinition::only_trashed().count().await?, 1);
    definition.force_delete().await?;
    let mut role = TeamRole::factory().create().await?;
    role.trash().await?;
    assert_eq!(TeamRole::only_trashed().count().await?, 1);
    role.restore().await?;
    role.force_delete().await?;

    // Force-deleting the team removes it and, through the foreign keys, its memberships.
    let id = team.id.clone();
    team.force_delete().await?;
    assert!(Team::query().filter(Team::id.eq(id.clone())).first().await?.is_none());
    assert_eq!(Member::query().filter(Member::team_id.eq(id)).count().await?, 0);
    Ok(())
}

fn per_team_roles() -> Application {
    common::create_with(&[("TEAMS_PER_TEAM_ROLES", "true")])
}

#[laravel::test(app = per_team_roles)]
async fn the_team_shortcuts_reach_the_handles(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let acme = teams().await?.create_team(CreateTeam::new("Acme")).await?;
    let ada = reference(&user("ada").await?);
    let role = acme
        .define_role("reviewer", "Reviewer", ["posts.review"], "Reviews posts")
        .await?;
    assert_eq!(role.key, "reviewer");
    let seat = acme.add_member(&ada, "reviewer").await?;
    assert_eq!(seat.role.as_deref(), Some("reviewer"));
    assert!(acme.member_has_permission(&ada, "posts.review").await?);
    let invite = acme.invite("member").await?;
    assert_eq!(invite.team_id, acme.id);
    assert_eq!(invite.role, "member");
    Ok(())
}
