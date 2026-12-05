//! Moves a team under another, or to the top.

use laravel::model::update;

use crate::error::TeamsError;
use crate::events::TeamMoved;
use crate::models::Team;
use crate::support::transaction_with_attempts;

/// Re-parents a team (PHP `MoveTeamAction`); the hierarchy guard refuses a cycle, a tree
/// deeper than `TEAMS_NESTING_MAX_DEPTH`, or nesting while it is off. Both rows are locked
/// first, and the guard locks every team above the new parent, so two concurrent moves can't
/// build a cycle together; a deadlock between two such moves is retried (3 attempts), and the
/// retry sees the cycle.
#[derive(Debug, Clone, Copy, Default)]
pub struct MoveTeam;

impl MoveTeam {
    /// Runs it; `None` moves the team to the top.
    ///
    /// # Errors
    ///
    /// [`TeamsError::NestingDisabled`], [`TeamsError::NestingCycle`],
    /// [`TeamsError::NestingTooDeep`], and the write's.
    pub async fn execute(&self, team: &Team, parent: Option<&Team>) -> Result<Team, TeamsError> {
        transaction_with_attempts(3, async || {
            let mut keys = vec![team.id.clone()];
            keys.extend(parent.map(|parent| parent.id.clone()));
            let locked = Team::query()
                .filter(Team::id.is_in(keys))
                .lock_for_update()
                .get()
                .await?;
            // The locked row, not the caller's copy: a stale copy would report the wrong
            // previous parent and could skip the write as "unchanged".
            let mut team = locked
                .into_iter()
                .find(|row| row.id.to_string() == team.id.to_string())
                .unwrap_or_else(|| team.clone());
            let previous = team.parent_id.clone();
            update!(team {
                parent_id: parent.map(|parent| parent.id.clone())
            })
            .await?;
            TeamMoved {
                team: team.clone(),
                parent: parent.cloned(),
                previous_parent_key: previous,
            }
            .dispatch()
            .await?;
            Ok(team)
        })
        .await
    }
}
