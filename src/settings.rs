//! A team's own settings, stored as options owned by the team (the PHP `TeamSettings` and the
//! four option classes, under the same keys).

use laravel::model::Model;
use options_for_rust_laravel::{OptionContext, Setting, option_enum};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::JoinPolicy;
use crate::error::TeamsError;
use crate::models::Team;

option_enum!(JoinPolicy);

/// Who may join without an invite (`request` by default).
#[derive(Debug, Clone, Copy, Default)]
pub struct JoinPolicySetting;

impl Setting for JoinPolicySetting {
    const KEY: &'static str = "JoinPolicy";
    type Value = JoinPolicy;

    fn default_value() -> Option<JoinPolicy> {
        Some(JoinPolicy::Request)
    }
}

/// The seat cap (unlimited by default).
#[derive(Debug, Clone, Copy, Default)]
pub struct MaxSeats;

impl Setting for MaxSeats {
    const KEY: &'static str = "MaxSeats";
    type Value = i64;
}

/// The role a join request without a role is approved with (`TEAMS_DEFAULT_ROLE` by default).
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultMemberRole;

impl Setting for DefaultMemberRole {
    const KEY: &'static str = "DefaultMemberRole";
    type Value = String;
}

/// Whether an open team still needs a sign-off for every join request.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequireApprovalToJoin;

impl Setting for RequireApprovalToJoin {
    const KEY: &'static str = "RequireApprovalToJoin";
    type Value = bool;

    fn default_value() -> Option<bool> {
        Some(false)
    }
}

/// A team as the owner of sibling-package rows (options, contacts, the permissions scopes), whose
/// owner columns hold integers, or UUIDs / ULIDs with the `uuid-ids` / `ulid-ids` feature
/// ([`sibling_team_key_type`](crate::sibling_team_key_type)): another team can't own them.
pub(crate) fn owner_ref(team: &Team, feature: &'static str) -> Result<ModelRef, TeamsError> {
    match crate::key::sibling_team_key(&team.id) {
        Some(id) => Ok(ModelRef::new(Team::META.morph, id)),
        None => Err(TeamsError::UnsupportedTeamKey {
            feature,
            team: team.id.to_string(),
        }),
    }
}

/// A team as the owner of addresses or connections rows, which stay integer-keyed in every build:
/// contacts keys its own address and connection rows by its integer ids, so neither crate can
/// take another key type while contacts is in the build.
pub(crate) fn integer_owner_ref(team: &Team, feature: &'static str) -> Result<ModelRef, TeamsError> {
    match team.id.as_int() {
        Some(id) => Ok(ModelRef::new(Team::META.morph, id)),
        None => Err(TeamsError::UnsupportedTeamKey {
            feature,
            team: team.id.to_string(),
        }),
    }
}

/// Whether `team` can own sibling-package rows in this build ([`owner_ref`]).
pub(crate) fn owns_sibling_rows(team: &Team) -> bool {
    crate::key::sibling_team_key(&team.id).is_some()
}

/// A team's settings: `teams().for_team(&team).settings()`.
#[derive(Debug, Clone)]
pub struct TeamSettings {
    owner: Result<ModelRef, TeamsError>,
}

impl TeamSettings {
    /// The settings of `team`.
    #[must_use]
    pub fn new(team: &Team) -> Self {
        Self {
            owner: owner_ref(team, "settings"),
        }
    }

    fn of<O: Setting>(&self) -> Result<OptionContext<O>, TeamsError> {
        Ok(OptionContext::new(Some(self.owner.clone()?)))
    }

    /// Who may join without an invite.
    ///
    /// # Errors
    ///
    /// When the team key isn't an integer, or the option store fails.
    pub async fn join_policy(&self) -> Result<JoinPolicy, TeamsError> {
        Ok(self.of::<JoinPolicySetting>()?.get().await?.unwrap_or_default())
    }

    /// Sets who may join without an invite.
    ///
    /// # Errors
    ///
    /// As [`join_policy`](Self::join_policy).
    pub async fn set_join_policy(&self, policy: JoinPolicy) -> Result<&Self, TeamsError> {
        self.of::<JoinPolicySetting>()?.set(policy).await?;
        Ok(self)
    }

    /// The seat cap; `None` for unlimited.
    ///
    /// # Errors
    ///
    /// As [`join_policy`](Self::join_policy).
    pub async fn max_seats(&self) -> Result<Option<i64>, TeamsError> {
        Ok(self.of::<MaxSeats>()?.get().await?)
    }

    /// Sets the seat cap; `None` reverts to unlimited (the stored row is forgotten).
    ///
    /// # Errors
    ///
    /// As [`join_policy`](Self::join_policy).
    pub async fn set_max_seats(&self, seats: Option<i64>) -> Result<&Self, TeamsError> {
        let option = self.of::<MaxSeats>()?;
        match seats {
            Some(seats) => option.set(seats).await?,
            None => option.forget().await?,
        }
        Ok(self)
    }

    /// The role a join request without a role is approved with; `None` falls back to
    /// `TEAMS_DEFAULT_ROLE`.
    ///
    /// # Errors
    ///
    /// As [`join_policy`](Self::join_policy).
    pub async fn default_member_role(&self) -> Result<Option<String>, TeamsError> {
        Ok(self.of::<DefaultMemberRole>()?.get().await?)
    }

    /// Sets the default member role; `None` forgets it.
    ///
    /// # Errors
    ///
    /// As [`join_policy`](Self::join_policy).
    pub async fn set_default_member_role(&self, role: Option<&str>) -> Result<&Self, TeamsError> {
        let option = self.of::<DefaultMemberRole>()?;
        match role {
            Some(role) => option.set(role.to_owned()).await?,
            None => option.forget().await?,
        }
        Ok(self)
    }

    /// Whether every join request needs a sign-off, even on an open team.
    ///
    /// # Errors
    ///
    /// As [`join_policy`](Self::join_policy).
    pub async fn require_approval_to_join(&self) -> Result<bool, TeamsError> {
        Ok(self.of::<RequireApprovalToJoin>()?.get().await?.unwrap_or(false))
    }

    /// Sets whether every join request needs a sign-off.
    ///
    /// # Errors
    ///
    /// As [`join_policy`](Self::join_policy).
    pub async fn set_require_approval_to_join(&self, required: bool) -> Result<&Self, TeamsError> {
        self.of::<RequireApprovalToJoin>()?.set(required).await?;
        Ok(self)
    }
}
