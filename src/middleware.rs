//! The `SetTeamContext` route middleware (PHP `teams.context`).

use laravel::auth::Authenticatable;
use laravel::http::{Middleware, Next, Request, Response};
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::config::TeamsConfig;
use crate::error::TeamsError;
use crate::key::{KeyType, TeamId};
use crate::models::Team;

/// Sets the current team from a route parameter (`TEAMS_CONTEXT_ROUTE_PARAMETER`, `team` by
/// default) for the authenticated user, who must be able to act in it: anything else (no such
/// team, a trashed one, a guest, a non-member) is answered with `TEAMS_CONTEXT_DENY_STATUS`
/// (404 by default, so a team's existence isn't revealed). The user is resolved through `U`.
///
/// ```ignore
/// Route::get("/teams/{team}/projects", projects).middleware(SetTeamContext::<User>::new());
/// Route::get("/c/{company}/projects", projects).middleware(SetTeamContext::<User>::parameter("company"));
/// ```
pub struct SetTeamContext<U> {
    parameter: Option<String>,
    user: std::marker::PhantomData<fn() -> U>,
}

impl<U> Clone for SetTeamContext<U> {
    fn clone(&self) -> Self {
        Self {
            parameter: self.parameter.clone(),
            user: std::marker::PhantomData,
        }
    }
}

impl<U> std::fmt::Debug for SetTeamContext<U> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SetTeamContext")
            .field("parameter", &self.parameter)
            .finish()
    }
}

impl<U> Default for SetTeamContext<U> {
    fn default() -> Self {
        Self::new()
    }
}

impl<U> SetTeamContext<U> {
    /// Reads the configured route parameter.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            parameter: None,
            user: std::marker::PhantomData,
        }
    }

    /// Reads `parameter` instead.
    #[must_use]
    pub fn parameter(parameter: impl Into<String>) -> Self {
        Self {
            parameter: Some(parameter.into()).filter(|name: &String| !name.is_empty()),
            user: std::marker::PhantomData,
        }
    }
}

/// The team a route value names: a canonical integer for bigint keys, a uuid or ulid otherwise.
/// A trashed team is not found.
pub(crate) async fn bind(value: &str) -> laravel::Result<Option<Team>> {
    let parsed: Option<TeamId> = match KeyType::configured() {
        KeyType::BigInt => value
            .parse::<i64>()
            .ok()
            .filter(|id| id.to_string() == value)
            .map(TeamId::Int),
        KeyType::Uuid | KeyType::Ulid => value.parse().ok().filter(|id| !matches!(id, TeamId::Int(_))),
    };
    let Some(id) = parsed else {
        return Ok(None);
    };
    Team::not_trashed().filter(Team::id.eq(id)).first().await
}

/// The deny answer.
fn deny() -> laravel::Error {
    laravel::abort(TeamsConfig::current().context_deny_status())
}

impl<U> Middleware for SetTeamContext<U>
where
    U: Model + Authenticatable,
    U::Key: Into<RefKey>,
{
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let parameter = self
            .parameter
            .clone()
            .unwrap_or_else(|| TeamsConfig::current().context_route_parameter());
        let Some(value) = request.route(&parameter).map(str::to_owned) else {
            return Err(TeamsError::ContextRouteParameter { parameter }.into_framework());
        };
        let team = bind(&value).await?;
        let user = request.user::<U>().await?;
        let (Some(team), Some(user)) = (team, user) else {
            return Err(deny());
        };
        let user = ModelRef::of(&user);
        match crate::helper::api().await?.switch_to(&team, Some(&user)).await {
            Ok(()) => {}
            Err(error) if error.is_context() => return Err(deny()),
            Err(error) => return Err(error.into_framework()),
        }
        #[cfg(feature = "permissions")]
        {
            crate::bridge::with_ambient_scopes(&user, next.run(request))
                .await
                .map_err(TeamsError::into_framework)
        }
        #[cfg(not(feature = "permissions"))]
        {
            Ok(next.run(request).await)
        }
    }
}
