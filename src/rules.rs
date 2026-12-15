//! Validation helpers.

use laravel::db::{Expr, IntoExpr, col};
use laravel::model::Model;

use crate::context;
use crate::error::TeamsError;
use crate::key::TeamId;
use crate::models::Team;
use crate::scoping::ScopedToTeam;

/// "Unique within the team" (PHP `UniqueInTeam`): no other row of `M` in the team holds the
/// value in `column`. The team is the one named with [`in_team`](Self::in_team), else the
/// single current one.
///
/// ```ignore
/// let rule = UniqueInTeam::<Project>::new("slug").ignore(project.id);
/// if !rule.passes(&input.slug).await? {
///     // the message: rule.message("slug")
/// }
/// ```
#[derive(Debug, Clone)]
pub struct UniqueInTeam<M: ScopedToTeam> {
    column: &'static str,
    team: Option<TeamId>,
    ignore: Option<Expr>,
    model: std::marker::PhantomData<fn() -> M>,
}

impl<M: ScopedToTeam> UniqueInTeam<M> {
    /// Unique in `column`.
    #[must_use]
    pub const fn new(column: &'static str) -> Self {
        Self {
            column,
            team: None,
            ignore: None,
            model: std::marker::PhantomData,
        }
    }

    /// Within `team` instead of the current one.
    #[must_use]
    pub fn in_team(mut self, team: &Team) -> Self {
        self.team = Some(team.id.clone());
        self
    }

    /// Ignoring the row keyed `key` (the one being updated).
    #[must_use]
    pub fn ignore(mut self, key: impl IntoExpr) -> Self {
        self.ignore = Some(key.into_expr());
        self
    }

    /// Whether `value` is free in the team.
    ///
    /// # Errors
    ///
    /// [`TeamsError::ContextMissing`] / [`TeamsError::ContextAmbiguous`] without a team named
    /// or a single current one, and the query's.
    pub async fn passes(&self, value: impl IntoExpr) -> Result<bool, TeamsError> {
        let team = match &self.team {
            Some(team) => team.clone(),
            None => current_team()?,
        };
        let mut query = crate::scoping::scoped_for::<M>([team]).filter(col(self.column).eq(value));
        // Trashed rows free the value, as PHP's rule keeps the `SoftDeletingScope`.
        if let Some(deleted_at) = M::DELETED_AT {
            query = query.filter(col(deleted_at).is_null());
        }
        if let Some(ignore) = &self.ignore {
            query = query.filter(col(M::META.key.name()).ne(ignore.clone()));
        }
        Ok(!query.exists().await?)
    }

    /// The failure message (`teams::validation.unique_in_team`).
    #[must_use]
    pub fn message(&self, attribute: &str) -> String {
        package_toolkit_for_rust_laravel::translation::trans_with(
            "teams::validation.unique_in_team",
            &[("attribute", attribute)],
        )
    }
}

fn current_team() -> Result<TeamId, TeamsError> {
    let keys = context::keys().ok_or(TeamsError::ContextMissing)?;
    match keys.as_slice() {
        [only] if !context::is_multiple() => Ok(only.clone()),
        _ => Err(TeamsError::ContextAmbiguous),
    }
}

#[allow(dead_code)] // `Model` bounds the generic through `ScopedToTeam`.
fn _bound<M: Model>() {}
