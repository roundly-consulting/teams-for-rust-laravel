//! Roles: the array, database and cached providers, per-team overrides and the permission
//! registry.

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
use teams_for_rust_laravel::data::{CreateTeam, DefineTeamRole};
use teams_for_rust_laravel::events::TeamMemberRoleChanged;
use teams_for_rust_laravel::{
    CachedRoleProvider, Permission, Role, RoleDefinition, TeamRole, TeamsError, for_team, teams,
};

#[test]
fn a_role_answers_for_its_permissions() {
    let editor = Role::new("editor", "Editor", ["posts.edit", "posts.view"], "");
    assert!(editor.has_permission("posts.edit"));
    assert!(!editor.has_permission("posts.delete"));
    assert!(editor.has_any_permission(&["posts.delete", "posts.view"]));
    assert!(editor.has_all_permissions(&["posts.edit", "posts.view"]));
    assert!(!editor.has_all_permissions(&["posts.edit", "posts.delete"]));
    let admin = Role::new("admin", "Admin", ["*"], "");
    assert!(admin.has_permission("anything.at.all"));
    // Like PHP, only a bare `*` is a wildcard.
    let posts = Role::new("posts", "Posts", ["posts.*"], "");
    assert!(!posts.has_permission("posts.delete"));
    assert!(!admin.has_permission(""));
}

#[laravel::test(app = common::create)]
async fn roles_live_in_memory_by_default(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = teams().await?;
    api.register_role("editor", "Editor", vec![Permission::from("posts.edit")], "Edits")
        .await?;
    api.register_role("editor", "Editor", vec![Permission::from("posts.view")], "Views")
        .await?;
    let roles = api.roles().await?.all().await?;
    assert_eq!(roles.len(), 1);
    assert!(roles[0].has_permission("posts.view"));
    assert!(RoleDefinition::query().get().await?.is_empty());
    let registry = api.permissions().await?;
    registry.register("posts.edit", "Edit posts", "Posts");
    registry.group("Comments", ["comments.edit", "comments.delete"]);
    assert_eq!(
        registry.find("posts.edit").map(|permission| permission.group),
        Some("Posts".to_owned())
    );
    assert_eq!(registry.all().len(), 3);
    assert!(registry.find("nope").is_none());
    Ok(())
}

fn database() -> Application {
    common::create_with(&[("TEAMS_ROLES_PROVIDER", "database")])
}

fn cached() -> Application {
    common::create_with(&[("TEAMS_ROLES_PROVIDER", "database"), ("TEAMS_ROLES_CACHE", "true")])
}

#[laravel::test(app = database)]
async fn roles_can_live_in_the_database(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = teams().await?;
    api.register_role("editor", "Editor", vec![Permission::from("posts.edit")], "")
        .await?;
    api.register_role("editor", "Editor", vec![Permission::from("posts.view")], "Views")
        .await?;
    let rows = RoleDefinition::query().get().await?;
    assert_eq!(rows.len(), 1);
    let role = api
        .roles()
        .await?
        .find("editor")
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    assert!(role.has_permission("posts.view"));
    assert_eq!(role.description, "Views");
    let from_roles = api.permissions().await?.from_roles().await?;
    assert_eq!(
        from_roles
            .iter()
            .map(|permission| permission.key.as_str())
            .collect::<Vec<_>>(),
        ["posts.view"]
    );
    Ok(())
}

#[laravel::test(app = cached)]
async fn the_database_roles_can_be_cached(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = teams().await?;
    api.register_role("editor", "Editor", vec![Permission::from("posts.edit")], "")
        .await?;
    assert_eq!(api.roles().await?.all().await?.len(), 1);
    // Written straight to the model: the cache forgets at once (PHP's `saved` hook).
    laravel::model::create!(RoleDefinition {
        key: "viewer".to_owned(),
        name: "Viewer".to_owned(),
        permissions: None,
        description: String::new(),
    })
    .await?;
    assert_eq!(api.roles().await?.all().await?.len(), 2);
    CachedRoleProvider.flush().await?;
    assert_eq!(api.roles().await?.all().await?.len(), 2);
    // Registering through the provider flushes.
    api.register_role("admin", "Admin", vec![Permission::from("*")], "")
        .await?;
    assert_eq!(api.roles().await?.all().await?.len(), 3);
    Ok(())
}

#[laravel::test(app = cached)]
async fn editing_a_cached_role_definition_takes_effect_at_once(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = teams().await?;
    let team = api.create_team(CreateTeam::new("Acme")).await?;
    let bob = reference(&user("bob").await?);
    api.register_role("editor", "Editor", vec![Permission::from("posts.edit")], "")
        .await?;
    for_team(&team).members().add(&bob, "editor").await?;
    assert!(team.member_has_permission(&bob, "posts.edit").await?);
    // An admin screen revokes the permission through the model.
    let mut definition = RoleDefinition::not_trashed()
        .filter(RoleDefinition::key.eq("editor"))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    laravel::model::update!(definition {
        permissions: Some(serde_json::json!([])),
    })
    .await?;
    assert!(!team.member_has_permission(&bob, "posts.edit").await?);
    // Trashing it drops the role at once too.
    laravel::model::update!(definition {
        permissions: Some(serde_json::json!(["posts.edit"])),
    })
    .await?;
    assert!(team.member_has_permission(&bob, "posts.edit").await?);
    definition.trash().await?;
    assert!(!team.member_has_permission(&bob, "posts.edit").await?);
    definition.restore().await?;
    assert!(team.member_has_permission(&bob, "posts.edit").await?);
    definition.force_delete().await?;
    assert!(api.roles().await?.find("editor").await?.is_none());
    Ok(())
}

fn per_team() -> Application {
    common::create_with(&[("TEAMS_PER_TEAM_ROLES", "true")])
}

#[laravel::test(app = per_team)]
async fn a_team_can_redefine_a_role_for_itself(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = teams().await?;
    api.register_role("editor", "Editor", vec![Permission::from("posts.edit")], "")
        .await?;
    let (acme, globex) = (
        api.create_team(CreateTeam::new("Acme")).await?,
        api.create_team(CreateTeam::new("Globex")).await?,
    );
    let bob = reference(&user("bob").await?);
    for team in [&acme, &globex] {
        for_team(team).members().add(&bob, "editor").await?;
    }
    for_team(&acme)
        .roles()
        .define("editor", "Editor+", ["posts.edit", "posts.publish"], "")
        .await?;
    assert!(acme.member_has_permission(&bob, "posts.publish").await?);
    assert!(!globex.member_has_permission(&bob, "posts.publish").await?);
    assert!(teams_for_rust_laravel::gate::allows(&bob, &acme, "posts.publish").await?);
    // Idempotent: a second define updates the row in place.
    let again = api
        .define_team_role(
            &acme,
            DefineTeamRole::new("editor", "Editor").permissions(["posts.view"]),
        )
        .await?;
    assert_eq!(TeamRole::query().count().await?, 1);
    assert_eq!(again.name, "Editor");
    let roles = for_team(&acme).roles().all().await?;
    assert_eq!(roles.len(), 1);
    assert!(roles[0].has_permission("posts.view"));
    for_team(&acme)
        .roles()
        .define("auditor", "Auditor", ["audit.read"], "Reads")
        .await?;
    assert_eq!(for_team(&acme).roles().all().await?.len(), 2);
    assert_eq!(for_team(&globex).roles().all().await?.len(), 1);
    assert!(for_team(&globex).roles().find("auditor").await?.is_none());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn per_team_roles_are_off_by_default(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = teams().await?;
    api.register_role("editor", "Editor", vec![Permission::from("posts.edit")], "")
        .await?;
    let acme = api.create_team(CreateTeam::new("Acme")).await?;
    let bob = reference(&user("bob").await?);
    for_team(&acme).members().add(&bob, "editor").await?;
    for_team(&acme)
        .roles()
        .define("editor", "Editor+", ["posts.publish"], "")
        .await?;
    assert!(!acme.member_has_permission(&bob, "posts.publish").await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_owner_role_answers_through_the_registry(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = laravel::event::fake();
    let api = teams().await?;
    api.register_role("owner", "Owner", vec![Permission::from("*")], "")
        .await?;
    let owner = reference(&user("owner").await?);
    let acme = api.create_team(CreateTeam::new("Acme").owner(owner.clone())).await?;
    assert!(acme.member_has_permission(&owner, "billing.manage").await?);
    let role = for_team(&acme)
        .members()
        .find(&owner)
        .await?
        .ok_or_else(|| laravel::abort(500))?
        .resolved_role()
        .await?;
    assert_eq!(role.map(|role| role.name), Some("Owner".to_owned()));
    let refused: Result<_, TeamsError> = for_team(&acme).members().change_role(&owner, "owner").await;
    assert!(refused.is_ok());
    events.assert_dispatched_times::<TeamMemberRoleChanged>(0);
    Ok(())
}

/// A host's own role store: fixed roles, registrations refused.
struct FixedRoles;

#[package_toolkit_for_rust_laravel::async_trait]
impl teams_for_rust_laravel::RoleProvider for FixedRoles {
    async fn register(
        &self,
        key: &str,
        _name: &str,
        _permissions: Vec<Permission>,
        _description: &str,
    ) -> Result<Role, TeamsError> {
        Err(TeamsError::InvalidConfiguration(format!("[{key}] is read-only here.")))
    }

    async fn all(&self) -> Result<Vec<Role>, TeamsError> {
        Ok(vec![Role::new("auditor", "Auditor", ["books.read"], "From the host")])
    }
}

fn custom_roles() -> Application {
    common::configure_with(&[], common::provider().role_provider(FixedRoles)).create()
}

#[laravel::test(app = custom_roles)]
async fn a_custom_role_provider_replaces_the_configured_one(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = teams().await?;
    let roles = api.roles().await?.all().await?;
    assert_eq!(
        roles.iter().map(|role| role.key.as_str()).collect::<Vec<_>>(),
        ["auditor"]
    );
    assert!(api.register_role("editor", "Editor", Vec::new(), "").await.is_err());
    let team = api.create_team(CreateTeam::new("Acme")).await?;
    let ada = reference(&user("ada").await?);
    for_team(&team).members().add(&ada, "auditor").await?;
    assert!(team.member_has_permission(&ada, "books.read").await?);
    assert!(!team.member_has_permission(&ada, "books.write").await?);
    Ok(())
}
