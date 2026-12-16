//! Concurrent work inside one request: every `run_as` / `without_context` future sees its own
//! team only, and code that can't tell which team it runs for (a sibling future, a spawned task)
//! fails closed while another future of the same context runs as a team.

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

use common::Project;
use laravel::model::create;
use laravel::queue::{Queueable, job};
use laravel::testing::prelude::*;
use teams_for_rust_laravel::data::CreateTeam;
use teams_for_rust_laravel::events::TeamContextSet;
use teams_for_rust_laravel::{Team, TeamsError, context, run_as, scoped, teams, without_context};
use tokio::task::yield_now;

async fn setup() -> Result<(Team, Team), TeamsError> {
    let api = teams().await?;
    let acme = api.create_team(CreateTeam::new("Acme")).await?;
    let globex = api.create_team(CreateTeam::new("Globex")).await?;
    run_as(&acme, async { create!(Project { name: "rocket", .. }).await }).await??;
    run_as(&globex, async { create!(Project { name: "secret", .. }).await }).await??;
    Ok((acme, globex))
}

/// The projects the current code may read, after giving its siblings a turn.
async fn names_after_yield() -> Result<Vec<String>, TeamsError> {
    yield_now().await;
    let names = scoped::<Project>()
        .await?
        .get()
        .await?
        .into_iter()
        .map(|project| project.name)
        .collect();
    yield_now().await;
    Ok(names)
}

fn keys() -> Option<Vec<String>> {
    context::keys().map(|keys| keys.iter().map(ToString::to_string).collect())
}

#[laravel::test(app = common::create)]
async fn concurrent_run_as_calls_each_see_their_own_team(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, globex) = setup().await?;
    let (left, right) = tokio::join!(run_as(&acme, names_after_yield()), run_as(&globex, names_after_yield()));
    assert_eq!(left??, ["rocket"]);
    assert_eq!(right??, ["secret"]);
    assert_eq!(keys(), None, "the request's own context comes back");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn concurrent_writes_are_stamped_with_their_own_team(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, globex) = setup().await?;
    let write = |name: &'static str| async move {
        yield_now().await;
        let project: laravel::Result<Project> = create!(Project { name: name, .. }).await;
        yield_now().await;
        project
    };
    let (left, right) = tokio::join!(run_as(&acme, write("left")), run_as(&globex, write("right")));
    assert_eq!(left??.team_id.to_string(), acme.id.to_string());
    assert_eq!(right??.team_id.to_string(), globex.id.to_string());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_sibling_without_its_own_scope_fails_closed(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, globex) = setup().await?;
    teams().await?.set_current(Some(&acme)).await?;
    let (inside, sibling) = tokio::join!(run_as(&globex, names_after_yield()), names_after_yield());
    assert_eq!(inside??, ["secret"]);
    // The sibling can't tell whose team it runs for: it reads nothing rather than globex's rows.
    assert_eq!(sibling?, [] as [String; 0]);
    // Once the scope is gone, the request's own team is back.
    assert_eq!(names_after_yield().await?, ["rocket"]);
    assert_eq!(keys(), Some(vec![acme.id.to_string()]));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_sibling_write_is_refused_while_another_future_runs_as_a_team(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, globex) = setup().await?;
    teams().await?.set_current(Some(&acme)).await?;
    let (_, sibling) = tokio::join!(run_as(&globex, names_after_yield()), async {
        yield_now().await;
        create!(Project { name: "stray", .. }).await
    });
    assert!(sibling.is_err(), "a write that can't tell its team is refused");
    let stored = teams_for_rust_laravel::without_team_scope(async {
        Project::query().filter(Project::name.eq("stray")).exists().await
    })
    .await?;
    assert!(!stored);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_task_spawned_inside_run_as_fails_closed(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (_, globex) = setup().await?;
    let names = run_as(&globex, async {
        laravel::task::spawn(names_after_yield())
            .await
            .map_err(|error| TeamsError::InvalidConfiguration(error.to_string()))?
    })
    .await??;
    assert_eq!(names, [] as [String; 0]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn switching_inside_run_as_stays_inside_it(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, globex) = setup().await?;
    let names = run_as(&globex, async {
        teams().await?.set_current(Some(&acme)).await?;
        names_after_yield().await
    })
    .await??;
    assert_eq!(names, ["rocket"]);
    assert_eq!(keys(), None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn nested_scopes_restore_in_order(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, globex) = setup().await?;
    let seen = run_as(&acme, async {
        let inner = run_as(&globex, names_after_yield()).await?;
        let suspended = without_context(async { keys() }).await;
        let outer = names_after_yield().await?;
        Ok::<_, TeamsError>((inner?, suspended, outer))
    })
    .await??;
    assert_eq!(seen.0, ["secret"]);
    assert_eq!(seen.1, None);
    assert_eq!(seen.2, ["rocket"]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn without_context_announces_the_suspension_and_the_restore(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, _) = setup().await?;
    teams().await?.set_current(Some(&acme)).await?;
    let events = laravel::event::fake();
    without_context(async {}).await;
    let announced: Vec<Vec<String>> = events
        .dispatched::<TeamContextSet>()
        .iter()
        .map(|event| event.teams.iter().map(|team| team.id.to_string()).collect())
        .collect();
    assert_eq!(announced, vec![Vec::new(), vec![acme.id.to_string()]]);

    // Nothing to suspend, nothing announced.
    let events = laravel::event::fake();
    teams().await?.set_current(None).await?;
    let events_before = events.dispatched::<TeamContextSet>().len();
    without_context(async {}).await;
    assert_eq!(events.dispatched::<TeamContextSet>().len(), events_before);
    Ok(())
}

/// What each job saw, by label: the context's team keys.
type Sighting = (String, Option<Vec<String>>);

static SEEN: LazyLock<Mutex<Vec<Sighting>>> = LazyLock::new(Mutex::default);

#[derive(Queueable)]
pub struct RecordKeys {
    pub label: String,
}

#[job]
impl RecordKeys {
    // The `#[job]` signature is async.
    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
    async fn handle(self) -> laravel::Result<()> {
        if let Ok(mut seen) = SEEN.lock() {
            seen.push((self.label, keys()));
        }
        Ok(())
    }
}

/// The keys the job with `label` saw; panics when it never ran.
fn job_saw(label: &str) -> Option<Vec<String>> {
    let seen = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let found = seen.iter().find(|(seen, _)| seen == label);
    assert!(found.is_some(), "the job {label} never ran");
    found.and_then(|(_, keys)| keys.clone())
}

#[laravel::test(app = common::create)]
async fn jobs_never_carry_a_scope_team(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (acme, globex) = setup().await?;
    let label = |name: &str| format!("{name}-{}", laravel::str::random(12));
    let (alone, sibling, left, right) = (label("alone"), label("sibling"), label("left"), label("right"));

    // One scope at a time: its job still carries no team (Q39: never a `run_as` team).
    run_as(&acme, async {
        yield_now().await;
        RecordKeys { label: alone.clone() }.dispatch().await
    })
    .await??;
    assert_eq!(job_saw(&alone), Some(Vec::new()));

    // A sibling dispatching while another future runs as a team: its job carries no team.
    let (_, dispatched) = tokio::join!(run_as(&globex, names_after_yield()), async {
        yield_now().await;
        RecordKeys { label: sibling.clone() }.dispatch().await
    });
    dispatched?;
    assert_eq!(job_saw(&sibling), Some(Vec::new()));

    // Two scopes at once: neither job can be sure, so both carry no team.
    let dispatch = |team: Team, label: String| async move {
        run_as(&team, async move {
            yield_now().await;
            let dispatched = RecordKeys { label }.dispatch().await;
            yield_now().await;
            dispatched
        })
        .await
    };
    let (first, second) = tokio::join!(
        dispatch(acme.clone(), left.clone()),
        dispatch(globex.clone(), right.clone())
    );
    first??;
    second??;
    assert_eq!(job_saw(&left), Some(Vec::new()));
    assert_eq!(job_saw(&right), Some(Vec::new()));
    Ok(())
}
