//! Nested teams (`TEAMS_NESTING`): the parent-change guard and the ancestor / descendant walks
//! (the PHP `TeamHierarchy`).

use std::collections::HashSet;

use crate::config::TeamsConfig;
use crate::error::TeamsError;
use crate::key::TeamId;
use crate::models::Team;

/// Refuses a parent change that nesting is off for, that closes a cycle, or that puts any team
/// of the moved subtree deeper than `TEAMS_NESTING_MAX_DEPTH`. `own` is the team's key (`None`
/// for a team being created), `parent` its new parent. Detaching is always allowed. The new
/// parent's chain is read with row locks, held until the caller's transaction ends.
pub(crate) async fn guard(own: Option<&TeamId>, parent: Option<&TeamId>) -> Result<(), TeamsError> {
    let Some(parent) = parent else {
        return Ok(());
    };
    let config = TeamsConfig::current();
    if !config.nesting_enabled() {
        return Err(TeamsError::NestingDisabled);
    }
    let max_depth = config.nesting_max_depth();
    let own = own.map(ToString::to_string);

    // The new parent's depth, walking up through trashed teams too: a soft-deleted ancestor
    // still links the chain, and restoring it must not reveal a cycle.
    let mut parent_depth: i64 = 0;
    let mut cursor = Some(parent.clone());
    let mut seen = HashSet::new();
    while let Some(key) = cursor {
        let text = key.to_string();
        if own.as_deref() == Some(text.as_str()) {
            return Err(TeamsError::NestingCycle { team: text });
        }
        if !seen.insert(text) || parent_depth > max_depth {
            return Err(TeamsError::NestingTooDeep { max_depth });
        }
        // A locking read: every team on the new parent's chain stays put until this write
        // commits, so two moves that would close a ring together can't both pass (the second
        // waits, or deadlocks and retries, and then sees the cycle).
        cursor = Team::query()
            .filter(Team::id.eq(key))
            .lock_for_update()
            .first()
            .await?
            .and_then(|team| team.parent_id);
        if cursor.is_some() {
            parent_depth += 1;
        }
    }

    let depth = parent_depth + 1;
    let height = match own {
        Some(own) => height_below(&own, max_depth - depth).await?,
        None => 0,
    };
    if depth + height > max_depth {
        return Err(TeamsError::NestingTooDeep { max_depth });
    }
    Ok(())
}

/// How many levels of (trashed or live) teams hang below `key`, counting at most `budget + 1`:
/// enough to know the subtree no longer fits.
async fn height_below(key: &str, budget: i64) -> Result<i64, TeamsError> {
    let mut height = 0;
    let mut frontier: Vec<TeamId> = vec![key.parse().map_err(|_| TeamsError::UnsupportedKey(key.to_owned()))?];
    let mut seen: HashSet<String> = HashSet::from([key.to_owned()]);
    while !frontier.is_empty() && height <= budget {
        let children = Team::query().filter(Team::parent_id.is_in(frontier)).get().await?;
        frontier = children
            .into_iter()
            .filter(|child| seen.insert(child.id.to_string()))
            .map(|child| child.id)
            .collect();
        if !frontier.is_empty() {
            height += 1;
        }
    }
    Ok(height)
}

/// The teams above `team`, nearest first, stopping at a trashed one: a trashed team grants
/// nothing and roots nothing. None with nesting off.
pub(crate) async fn ancestors(team: &Team) -> Result<Vec<Team>, TeamsError> {
    let config = TeamsConfig::current();
    let mut found = Vec::new();
    if !config.nesting_enabled() {
        return Ok(found);
    }
    let limit = usize::try_from(config.nesting_max_depth()).unwrap_or(usize::MAX);
    let mut seen = HashSet::from([team.id.to_string()]);
    let mut cursor = team.parent_id.clone();
    // `cursor` is moved by `while let`, so it is reassigned, not `clone_from`-ed.
    #[allow(clippy::assigning_clones)]
    while let Some(key) = cursor {
        if found.len() >= limit || !seen.insert(key.to_string()) {
            break;
        }
        let Some(parent) = Team::not_trashed().filter(Team::id.eq(key)).first().await? else {
            break;
        };
        cursor = parent.parent_id.clone();
        found.push(parent);
    }
    Ok(found)
}

/// Every team below `team`, level by level (one query per level). None with nesting off.
pub(crate) async fn descendants(team: &Team) -> Result<Vec<Team>, TeamsError> {
    let config = TeamsConfig::current();
    let mut found = Vec::new();
    if !config.nesting_enabled() {
        return Ok(found);
    }
    let limit = config.nesting_max_depth();
    let mut seen = HashSet::from([team.id.to_string()]);
    let mut frontier = vec![team.id.clone()];
    let mut levels = 0;
    while !frontier.is_empty() && levels < limit {
        let children = Team::not_trashed()
            .filter(Team::parent_id.is_in(frontier))
            .order_by(Team::id)
            .get()
            .await?;
        frontier = Vec::new();
        for child in children {
            if seen.insert(child.id.to_string()) {
                frontier.push(child.id.clone());
                found.push(child);
            }
        }
        levels += 1;
    }
    Ok(found)
}

/// `team` and every live team above it: the teams whose memberships govern it.
pub(crate) async fn governing(team: &Team) -> Result<Vec<Team>, TeamsError> {
    let mut teams = vec![team.clone()];
    teams.extend(ancestors(team).await?);
    Ok(teams)
}
