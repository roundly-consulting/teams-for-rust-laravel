//! Test helpers for a host's own tests (the PHP `Testing\Concerns\InteractsWithTeams`).

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::set_current_team::announce;
use crate::context;
use crate::error::TeamsError;
use crate::models::Team;
use crate::traits::HasTeams;

/// Makes `team` current with `user` as the context's member, as
/// [`SetTeamContext`](crate::SetTeamContext) does for a request (PHP `actingInTeam`): scoped
/// models read and write as `team`, and jobs dispatched now carry `user` for the membership
/// re-check. Membership is not checked: add the user to the team first if the code under test
/// checks it. HTTP auth stays per request in Laravel Rust: send the request with
/// `.acting_as(&user)`.
///
/// ```ignore
/// teams_for_rust_laravel::testing::acting_in_team(&ada, &acme).await?;
/// let project = create!(Project { name: "rocket", .. }).await?; // stamped with acme
/// ```
///
/// # Errors
///
/// None today; the signature leaves room for a failing announcement.
pub async fn acting_in_team<U: HasTeams>(user: &U, team: &Team) -> Result<(), TeamsError> {
    let member = ModelRef::new(U::META.morph, *U::META.key.get(user));
    context::set(std::slice::from_ref(&team.id), false, Some(&member));
    announce(vec![team.clone()], false).await;
    Ok(())
}
