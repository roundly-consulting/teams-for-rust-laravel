//! The team context in queued jobs: a job carries its dispatcher's own context and nothing else,
//! never a `run_as` team; `without_context` keeps it out, and `restore_team_context` checks the
//! member again.

#![allow(missing_docs)]
// Integer host keys and a free team key type: the `uuid-keys` / `ulid-keys` / `uuid-ids` /
// `ulid-ids` builds run tests/string_keys.rs.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use std::sync::{LazyLock, Mutex};

use common::{Project, reference, user};
use laravel::model::create;
use laravel::queue::{IntoMiddleware, Queueable, job};
use laravel::testing::prelude::*;
use teams_for_rust_laravel::data::CreateTeam;
use teams_for_rust_laravel::events::TeamContextSet;
use teams_for_rust_laravel::{
    Team, TeamsError, clear_team_context, context, for_team, restore_team_context, run_as, scoped, teams,
    without_context,
};

/// What each job saw, by label: the context's team keys and the projects it could read.
type Sighting = (String, Option<Vec<String>>, Vec<String>);

static SEEN: LazyLock<Mutex<Vec<Sighting>>> = LazyLock::new(Mutex::default);

fn seen(label: &str) -> Option<(Option<Vec<String>>, Vec<String>)> {
    SEEN.lock()
        .ok()?
        .iter()
        .find(|(seen, _, _)| seen == label)
        .map(|(_, keys, names)| (keys.clone(), names.clone()))
}

async fn record(label: String) -> laravel::Result<()> {
    let keys = context::keys().map(|keys| keys.iter().map(ToString::to_string).collect());
    let names = match scoped::<Project>().await {
        Ok(query) => query.get().await?.into_iter().map(|project| project.name).collect(),
        Err(error) => vec![format!("error: {error}")],
    };
    if let Ok(mut seen) = SEEN.lock() {
        seen.push((label, keys, names));
    }
    Ok(())
}

#[derive(Queueable)]
pub struct ReadProjects {
    pub label: String,
}

#[job]
impl ReadProjects {
    async fn handle(self) -> laravel::Result<()> {
        record(self.label).await
    }
}

#[derive(Queueable)]
pub struct CheckedReadProjects {
    pub label: String,
}

#[job]
impl CheckedReadProjects {
    // The `#[job]` hook signature takes `&self`.
    #[allow(clippy::unused_self)]
    fn middleware(&self) -> impl IntoMiddleware {
        restore_team_context
    }

    async fn handle(self) -> laravel::Result<()> {
        record(self.label).await
    }
}

#[derive(Queueable)]
pub struct ContextFreeReadProjects {
    pub label: String,
}

#[job]
impl ContextFreeReadProjects {
    // The `#[job]` hook signature takes `&self`.
    #[allow(clippy::unused_self)]
    fn middleware(&self) -> impl IntoMiddleware {
        clear_team_context
    }

    async fn handle(self) -> laravel::Result<()> {
        record(self.label).await
    }
}

async fn setup() -> Result<(Team, Team), TeamsError> {
    let api = teams().await?;
    let acme = api.create_team(CreateTeam::new("Acme")).await?;
    let globex = api.create_team(CreateTeam::new("Globex")).await?;
    run_as(&acme, async { create!(Project { name: "rocket", .. }).await }).await??;
    run_as(&globex, async { create!(Project { name: "secret", .. }).await }).await??;
    Ok((acme, globex))
}

fn label(name: &str) -> String {
    format!("{name}-{}", laravel::str::random(12))
}

#[derive(Queueable)]
pub struct ReadProjectsAs {
    pub label: String,
    pub team: Team,
}

#[job]
impl ReadProjectsAs {
    async fn handle(self) -> laravel::Result<()> {
        run_as(&self.team, record(self.label))
            .await
            .map_err(TeamsError::into_framework)?
    }
}

#[laravel::test(app = common::create)]
async fn a_job_carries_its_dispatchers_own_context(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, _) = setup().await?;
    teams().await?.set_current(Some(&acme)).await?;
    let inside = label("inside");
    ReadProjects { label: inside.clone() }.dispatch().await?;
    let (keys, names) = seen(&inside).ok_or_else(|| laravel::abort(500))?;
    assert_eq!(keys, Some(vec![acme.id.to_string()]));
    assert_eq!(names, ["rocket"]);

    teams().await?.set_current(None).await?;
    let outside = label("outside");
    ReadProjects { label: outside.clone() }.dispatch().await?;
    let (keys, names) = seen(&outside).ok_or_else(|| laravel::abort(500))?;
    assert_eq!(keys, None);
    assert!(names.is_empty(), "{names:?}");
    Ok(())
}

/// Q39: the request's hidden context is shared by all of its code, so it never holds a
/// `run_as` team. A job dispatched inside carries an empty team set (fail closed), whatever the
/// request's own context.
#[laravel::test(app = common::create)]
async fn a_job_dispatched_inside_run_as_does_not_see_the_team(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, globex) = setup().await?;
    let bare = label("bare");
    run_as(&acme, ReadProjects { label: bare.clone() }.dispatch()).await??;
    let (keys, names) = seen(&bare).ok_or_else(|| laravel::abort(500))?;
    assert_eq!(keys, Some(Vec::new()));
    assert!(names.is_empty(), "{names:?}");

    teams().await?.set_current(Some(&globex)).await?;
    let over = label("over");
    run_as(&acme, ReadProjects { label: over.clone() }.dispatch()).await??;
    let (keys, names) = seen(&over).ok_or_else(|| laravel::abort(500))?;
    assert_eq!(keys, Some(Vec::new()));
    assert!(names.is_empty(), "{names:?}");
    // Outside the scope, the request's own context is back for its jobs.
    let after = label("after");
    ReadProjects { label: after.clone() }.dispatch().await?;
    let (keys, names) = seen(&after).ok_or_else(|| laravel::abort(500))?;
    assert_eq!(keys, Some(vec![globex.id.to_string()]));
    assert!(names.is_empty() || names == ["secret"], "{names:?}");
    Ok(())
}

/// The host pattern: the job gets its team as data and runs as it inside `handle`.
#[laravel::test(app = common::create)]
async fn a_job_given_its_team_runs_as_it_in_handle(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, globex) = setup().await?;
    let given = label("given");
    run_as(
        &globex,
        ReadProjectsAs {
            label: given.clone(),
            team: acme.clone(),
        }
        .dispatch(),
    )
    .await??;
    let (keys, names) = seen(&given).ok_or_else(|| laravel::abort(500))?;
    assert_eq!(keys, Some(vec![acme.id.to_string()]));
    assert_eq!(names, ["rocket"]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_job_dispatched_without_context_carries_none(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, _) = setup().await?;
    let stripped = label("stripped");
    run_as(
        &acme,
        without_context(
            ReadProjects {
                label: stripped.clone(),
            }
            .dispatch(),
        ),
    )
    .await??;
    let (keys, names) = seen(&stripped).ok_or_else(|| laravel::abort(500))?;
    assert_eq!(keys, None);
    assert_eq!(names, [] as [std::string::String; 0]);

    let cleared = label("cleared");
    run_as(&acme, ContextFreeReadProjects { label: cleared.clone() }.dispatch()).await??;
    let (keys, names) = seen(&cleared).ok_or_else(|| laravel::abort(500))?;
    assert_eq!(keys, None);
    assert_eq!(names, [] as [std::string::String; 0]);
    // The dispatcher keeps its own context.
    assert_eq!(teams().await?.current().await?.map(|team| team.id), None);
    Ok(())
}

fn rechecking() -> Application {
    common::create_with(&[("TEAMS_CONTEXT_RECHECK_QUEUED_JOBS", "true")])
}

#[laravel::test(app = rechecking)]
async fn a_checked_job_announces_the_restored_context(_app: Application) -> laravel::Result<()> {
    let events = laravel::event::fake();
    let (acme, _) = setup().await?;
    let bob = user("bob").await?;
    for_team(&acme).members().add(&reference(&bob), "member").await?;
    teams().await?.switch_to(&acme, Some(&reference(&bob))).await?;
    let checked = label("checked");
    CheckedReadProjects { label: checked.clone() }.dispatch().await?;
    let (keys, names) = seen(&checked).ok_or_else(|| laravel::abort(500))?;
    assert_eq!(keys, Some(vec![acme.id.to_string()]));
    assert_eq!(names, ["rocket"]);
    events.assert_dispatched_where::<TeamContextSet>(|event| event.restored && !event.multiple);
    Ok(())
}

#[laravel::test(app = rechecking)]
async fn a_checked_job_fails_when_the_member_left(app: Application) -> laravel::Result<()> {
    let (acme, _) = setup().await?;
    let bob = user("bob").await?;
    for_team(&acme).members().add(&reference(&bob), "member").await?;
    teams().await?.switch_to(&acme, Some(&reference(&bob))).await?;
    for_team(&acme).members().remove(&reference(&bob)).await?;
    let refused = label("refused");
    let dispatched = CheckedReadProjects { label: refused.clone() }.dispatch().await;
    assert!(seen(&refused).is_none(), "the job ran: {dispatched:?}");
    // An unchecked job still fails closed on its first scoped read.
    let unchecked = label("unchecked");
    ReadProjects {
        label: unchecked.clone(),
    }
    .dispatch()
    .await?;
    let (_, names) = seen(&unchecked).ok_or_else(|| laravel::abort(500))?;
    assert_eq!(names.len(), 1);
    assert!(names[0].starts_with("error: "), "{names:?}");
    // A test attempt starts from a fresh context: nothing to check, nothing to read.
    app.job(CheckedReadProjects { label: label("fresh") })
        .await
        .assert_succeeded();
    Ok(())
}
