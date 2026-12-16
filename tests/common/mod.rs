//! Host fixtures (`User`, the team-scoped `Project`, an unindexed `Note`) and the test
//! application: options, approvals, contacts, addresses, connections and teams (and
//! permissions with the `permissions` feature) on an in-memory database or the CI leg's
//! PostgreSQL.

#![allow(dead_code)]

use approvals_for_rust_laravel::{ApprovalsServiceProvider, GivesApprovals};
use laravel::auth::{Authenticatable, RememberToken};
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::model::{Changes, Draft, Hooks, create, model};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::database::SoftDeletable;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;
use teams_for_rust_laravel::{
    BelongsToTeam, HasTeams, JoinRequest, ScopedToTeam, TeamId, TeamsServiceProvider, guard_delete, guard_update,
    stamp_team,
};

laravel::db::migrations!(fn fixture_migrations = "tests/migrations");

pub const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[model(table = "users", morph = "user")]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    #[default]
    #[auth(username)]
    pub name: String,
    pub email: Option<String>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub current_team_id: Option<TeamId>,
    pub deleted_at: Option<Timestamp>,
}

// The soft-delete column is declared once, on the toolkit's `SoftDeletable`: a trashed user acts
// in no team.
impl HasTeams for User {}

impl BelongsToTeam for User {
    type TeamKey = Option<TeamId>;
    const TEAM: laravel::model::Column<Self, Option<TeamId>> = User::current_team_id;
}

impl GivesApprovals for User {}

impl SoftDeletable for User {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

#[model(table = "projects", morph = "project", hooks)]
pub struct Project {
    pub id: i64,
    pub team_id: TeamId,
    #[default]
    pub name: String,
    pub slug: Option<String>,
    pub deleted_at: Option<Timestamp>,
}

impl ScopedToTeam for Project {
    type TeamKey = TeamId;
    const TEAM: laravel::model::Column<Self, TeamId> = Project::team_id;
}

// Trashed projects free their values for `UniqueInTeam`, as PHP's rule keeps the soft-delete scope.
impl SoftDeletable for Project {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

// A scoped model may also point at its team through `BelongsToTeam`: its `switch_team_to` then
// runs the write guard.
impl BelongsToTeam for Project {
    type TeamKey = TeamId;
    const TEAM: laravel::model::Column<Self, TeamId> = Project::team_id;
}

impl Hooks for Project {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        stamp_team(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        guard_update(self, changes).await
    }

    async fn deleting(&self) -> laravel::Result<()> {
        guard_delete(self).await
    }
}

/// A team-scoped model whose table has no index on its team column: the doctor flags it.
#[model(table = "unindexed_notes", morph = "note")]
pub struct Note {
    pub id: i64,
    pub team_id: Option<TeamId>,
    #[default]
    pub body: String,
}

impl ScopedToTeam for Note {
    type TeamKey = Option<TeamId>;
    const TEAM: laravel::model::Column<Self, Option<TeamId>> = Note::team_id;
}

impl SoftDeletable for Note {}

pub fn provider() -> TeamsServiceProvider {
    TeamsServiceProvider::new()
        .member::<User>()
        .scoped::<Project>()
        .scoped::<Note>()
}

pub fn database_envs() -> Vec<(String, String)> {
    vec![
        (
            "DB_CONNECTION".to_owned(),
            std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned()),
        ),
        (
            "DATABASE_URL".to_owned(),
            std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned()),
        ),
        ("QUEUE_CONNECTION".to_owned(), "sync".to_owned()),
        ("BCRYPT_ROUNDS".to_owned(), "4".to_owned()),
    ]
}

/// Whether the tests run on SQLite (no CI database leg).
pub fn on_sqlite() -> bool {
    std::env::var("DB_CONNECTION").map_or(true, |connection| connection == "sqlite")
}

/// A test application on a real database its tasks share (no per-test transaction): a
/// database of its own, named after `name`, on PostgreSQL and MySQL. Call `migrate:fresh --force`
/// first. On SQLite it is the usual in-memory application.
pub fn shared(name: &str, envs: &[(&str, &str)]) -> Application {
    if on_sqlite() {
        return create_with(envs);
    }
    let url = std::env::var("DATABASE_URL").unwrap_or_default();
    let url = match url.rfind('/') {
        Some(slash) => format!("{}/teams_{name}", &url[..slash]),
        None => url,
    };
    let mut all = database_envs();
    all.retain(|(key, _)| key != "DATABASE_URL");
    all.push(("DATABASE_URL".to_owned(), url));
    all.extend(envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())));
    base(provider()).with_envs(all).create()
}

/// The test application with extra env values and another teams provider.
pub fn configure_with(envs: &[(&str, &str)], teams: TeamsServiceProvider) -> ApplicationBuilder {
    let mut all = database_envs();
    all.extend(envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())));
    base(teams).with_envs(all).refresh_database()
}

fn base(teams: TeamsServiceProvider) -> ApplicationBuilder {
    Application::configure()
        .for_testing(DIR)
        .with_providers(move |providers| {
            providers.add(options_for_rust_laravel::OptionsServiceProvider::new());
            providers.add(
                ApprovalsServiceProvider::new()
                    .approver::<User>()
                    .approvable::<JoinRequest>(),
            );
            providers.add(contacts_for_rust_laravel::ContactsServiceProvider);
            providers.add(addresses_for_rust_laravel::AddressesServiceProvider);
            providers.add(connections_for_rust_laravel::ConnectionsServiceProvider);
            #[cfg(feature = "permissions")]
            providers.add(
                permissions_for_rust_laravel::PermissionsServiceProvider::new()
                    .with_morph::<User>()
                    .with_morph::<teams_for_rust_laravel::Team>(),
            );
            providers.add(teams);
        })
        .with_migrations(fixture_migrations())
        .with_auth(|auth, _| {
            auth.session::<laravel::model::Users<User>>();
        })
}

pub fn configure() -> ApplicationBuilder {
    configure_with(&[], provider())
}

pub fn create() -> Application {
    configure().create()
}

pub fn create_with(envs: &[(&str, &str)]) -> Application {
    configure_with(envs, provider()).create()
}

/// A user.
pub async fn user(name: &str) -> laravel::Result<User> {
    create!(User {
        name: name.to_owned(),
        password: "secret",
        ..
    })
    .await
}

pub fn reference(user: &User) -> ModelRef {
    ModelRef::new("user", user.id)
}

/// PHP's `json_encode(..., JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE)."\n"`.
pub fn php_json(value: &Value) -> String {
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
    serde::Serialize::serialize(value, &mut serializer).unwrap_or_else(|error| panic!("{error}"));
    let mut text = String::from_utf8(out).unwrap_or_default();
    text.push('\n');
    text
}

/// Whole-second "now", so stored timestamps compare exactly on every driver.
pub fn whole_second() -> Timestamp {
    Timestamp::from_second(laravel::now().timestamp().as_second()).unwrap_or_default()
}
