//! The actions' inputs and the doctor's reports (the PHP DTOs).

use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value};

use approvals_for_rust_laravel::ApprovalRule;

use crate::key::{KeyType, TeamId};
use crate::roles::Permission;

#[cfg(feature = "permissions")]
pub use crate::bridge::{GrantMemberAuthorization, MemberGrant, MemberRevoke, RevokeMemberAuthorization};

/// A new team.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CreateTeam {
    /// The name.
    pub name: String,
    /// Whether it is listed publicly.
    pub is_public: bool,
    /// The owner, seated with `TEAMS_ROLES_OWNER`.
    pub owner: Option<ModelRef>,
    /// Free-form data.
    pub meta: Map<String, Value>,
}

impl CreateTeam {
    /// A private team without an owner.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// Owned by `owner`.
    #[must_use]
    pub fn owner(mut self, owner: impl Into<ModelRef>) -> Self {
        self.owner = Some(owner.into());
        self
    }

    /// Listed publicly.
    #[must_use]
    pub const fn public(mut self) -> Self {
        self.is_public = true;
        self
    }

    /// With `meta`.
    #[must_use]
    pub fn meta(mut self, meta: Map<String, Value>) -> Self {
        self.meta = meta;
        self
    }
}

/// A member to add (or revive, or update).
#[derive(Debug, Clone, PartialEq)]
pub struct AddMember {
    /// The member.
    pub member: ModelRef,
    /// The role key.
    pub role: String,
    /// Free-form data.
    pub meta: Map<String, Value>,
    /// When the membership lapses.
    pub expires_at: Option<Timestamp>,
    /// The invite the member joined through.
    pub accepted_invite_id: Option<i64>,
    /// When the membership starts (`TEAMS_MEMBERS_START_DATES`).
    pub starts_at: Option<Timestamp>,
}

impl AddMember {
    /// `member` with `role`.
    pub fn new(member: impl Into<ModelRef>, role: impl Into<String>) -> Self {
        Self {
            member: member.into(),
            role: role.into(),
            meta: Map::new(),
            expires_at: None,
            accepted_invite_id: None,
            starts_at: None,
        }
    }

    /// With `meta`.
    #[must_use]
    pub fn meta(mut self, meta: Map<String, Value>) -> Self {
        self.meta = meta;
        self
    }

    /// Lapsing at `at`.
    #[must_use]
    pub const fn expires_at(mut self, at: Timestamp) -> Self {
        self.expires_at = Some(at);
        self
    }

    /// Starting at `at` (needs `TEAMS_MEMBERS_START_DATES`).
    #[must_use]
    pub const fn starts_at(mut self, at: Timestamp) -> Self {
        self.starts_at = Some(at);
        self
    }

    /// Joined through invite `id`.
    #[must_use]
    pub const fn accepted_invite(mut self, id: i64) -> Self {
        self.accepted_invite_id = Some(id);
        self
    }
}

/// A new invite.
#[derive(Debug, Clone, PartialEq)]
pub struct CreateInvite {
    /// The role it seats people in.
    pub role: String,
    /// When it lapses; `TEAMS_INVITES_EXPIRES_AFTER` from now by default.
    pub expires_at: Option<Timestamp>,
    /// The only address that may accept it.
    pub email: Option<String>,
    /// The inviter.
    pub invited_by: Option<ModelRef>,
    /// Free-form data.
    pub meta: Map<String, Value>,
    /// Seats in all (`None` for unlimited); one by default.
    pub max_uses: Option<i64>,
}

impl CreateInvite {
    /// A single-use invite for `role`.
    pub fn new(role: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            expires_at: None,
            email: None,
            invited_by: None,
            meta: Map::new(),
            max_uses: Some(1),
        }
    }

    /// Lapsing at `at`.
    #[must_use]
    pub const fn expires_at(mut self, at: Timestamp) -> Self {
        self.expires_at = Some(at);
        self
    }

    /// Only `email` may accept it.
    #[must_use]
    pub fn email(mut self, email: impl Into<String>) -> Self {
        self.email = Some(email.into());
        self
    }

    /// Sent by `inviter`.
    #[must_use]
    pub fn invited_by(mut self, inviter: impl Into<ModelRef>) -> Self {
        self.invited_by = Some(inviter.into());
        self
    }

    /// With `meta`.
    #[must_use]
    pub fn meta(mut self, meta: Map<String, Value>) -> Self {
        self.meta = meta;
        self
    }

    /// `seats` in all; `None` for unlimited.
    #[must_use]
    pub const fn max_uses(mut self, seats: Option<i64>) -> Self {
        self.max_uses = seats;
        self
    }
}

/// A per-team role definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefineTeamRole {
    /// The role key.
    pub key: String,
    /// The display name.
    pub name: String,
    /// The permissions.
    pub permissions: Vec<Permission>,
    /// The description.
    pub description: String,
}

impl DefineTeamRole {
    /// `key` named `name`, without permissions.
    pub fn new(key: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            permissions: Vec::new(),
            description: String::new(),
        }
    }

    /// Granting `permissions`.
    #[must_use]
    pub fn permissions<P: Into<Permission>>(mut self, permissions: impl IntoIterator<Item = P>) -> Self {
        self.permissions = permissions.into_iter().map(Into::into).collect();
        self
    }

    /// Described as `description`.
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }
}

/// A request to join a team.
#[derive(Debug, Clone, PartialEq)]
pub struct RequestToJoin {
    /// Who asks.
    pub requester: ModelRef,
    /// The role asked for.
    pub requested_role: Option<String>,
    /// A message to the team.
    pub message: Option<String>,
    /// Free-form data.
    pub meta: Map<String, Value>,
    /// When a pending request lapses (`teams:join-requests:expire` denies it then).
    pub expires_at: Option<Timestamp>,
    /// Who must sign off (with `TEAMS_APPROVALS`): an approvals round opens for them.
    pub approvers: Vec<ModelRef>,
    /// The round's rule; `TEAMS_APPROVALS_RULE` by default.
    pub approval_rule: Option<ApprovalRule>,
    /// The round's quorum; `TEAMS_APPROVALS_QUORUM` by default.
    pub approval_quorum: Option<i64>,
}

impl RequestToJoin {
    /// A request from `requester`.
    pub fn new(requester: impl Into<ModelRef>) -> Self {
        Self {
            requester: requester.into(),
            requested_role: None,
            message: None,
            meta: Map::new(),
            expires_at: None,
            approvers: Vec::new(),
            approval_rule: None,
            approval_quorum: None,
        }
    }

    /// Asking for `role`.
    #[must_use]
    pub fn role(mut self, role: impl Into<String>) -> Self {
        self.requested_role = Some(role.into());
        self
    }

    /// With `message`.
    #[must_use]
    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// With `meta`.
    #[must_use]
    pub fn meta(mut self, meta: Map<String, Value>) -> Self {
        self.meta = meta;
        self
    }

    /// Lapsing at `at`.
    #[must_use]
    pub const fn expires_at(mut self, at: Timestamp) -> Self {
        self.expires_at = Some(at);
        self
    }

    /// Signed off by `approvers`.
    #[must_use]
    pub fn approvers(mut self, approvers: impl IntoIterator<Item = ModelRef>) -> Self {
        self.approvers = approvers.into_iter().collect();
        self
    }

    /// Under `rule`.
    #[must_use]
    pub const fn approval_rule(mut self, rule: ApprovalRule) -> Self {
        self.approval_rule = Some(rule);
        self
    }

    /// With `quorum`.
    #[must_use]
    pub const fn approval_quorum(mut self, quorum: Option<i64>) -> Self {
        self.approval_quorum = quorum;
        self
    }
}

/// One registered team-scoped model, as the doctor found it.
// The PHP `ScopedModelReport` flags, one per check.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopedModelReport {
    /// The model's name.
    pub model: String,
    /// Its table.
    pub table: String,
    /// Its team column.
    pub column: String,
    /// Whether it is scoped (always, for a registered model).
    pub uses_trait: bool,
    /// Whether its table exists.
    pub has_table: bool,
    /// Whether the table has the team column.
    pub has_column: bool,
    /// Whether an index starts with the team column.
    pub has_index: bool,
}

impl ScopedModelReport {
    /// Whether it is safe to query.
    #[must_use]
    pub const fn is_healthy(&self) -> bool {
        self.uses_trait && self.has_table && self.has_column && self.has_index
    }

    /// What is wrong, in the PHP twin's words.
    #[must_use]
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if !self.uses_trait {
            problems.push("does not use the ScopedToTeam trait".to_owned());
        }
        if !self.has_table {
            problems.push(format!("table [{}] does not exist", self.table));
        }
        if self.has_table && !self.has_column {
            problems.push(format!("column [{}] is missing", self.column));
        }
        if self.has_column && !self.has_index {
            problems.push(format!("no index starts with [{}]", self.column));
        }
        problems
    }
}

/// One column holding a team key, as the doctor found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamKeyColumn {
    /// The table.
    pub table: String,
    /// The column.
    pub column: String,
    /// Its database type; `None` when not migrated.
    pub r#type: Option<String>,
    /// Whether it can hold the configured team key.
    pub matches: bool,
}

impl TeamKeyColumn {
    /// `table.column`.
    #[must_use]
    pub fn name(&self) -> String {
        format!("{}.{}", self.table, self.column)
    }

    /// Whether it exists.
    #[must_use]
    pub const fn is_migrated(&self) -> bool {
        self.r#type.is_some()
    }
}

/// Whether every column holding a team key fits `TEAMS_PRIMARY_KEY_TYPE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamKeyReport {
    /// `TEAMS_PRIMARY_KEY_TYPE`.
    pub setting: KeyType,
    /// The team model's name.
    pub model: String,
    /// The team model's key type ([`TeamId`] follows the setting).
    pub model_key_type: KeyType,
    /// Every column checked.
    pub columns: Vec<TeamKeyColumn>,
}

impl TeamKeyReport {
    /// Whether nothing is wrong.
    #[must_use]
    pub fn is_healthy(&self) -> bool {
        self.problems().is_empty()
    }

    /// What is wrong, in the PHP twin's words.
    #[must_use]
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.setting != self.model_key_type {
            problems.push(format!(
                "the team model [{}] keys by [{}], but the primary_key_type setting is [{}]",
                self.model, self.model_key_type, self.setting
            ));
        }
        for column in &self.columns {
            if column.is_migrated() && !column.matches {
                problems.push(format!(
                    "column [{}] is [{}] but the team key is [{}]",
                    column.name(),
                    column.r#type.as_deref().unwrap_or_default(),
                    self.model_key_type
                ));
            }
        }
        problems
    }
}

/// A team key or a team, for [`scoped_for`](crate::scoped_for) and friends.
impl From<&crate::models::Team> for TeamId {
    fn from(team: &crate::models::Team) -> Self {
        team.id.clone()
    }
}
