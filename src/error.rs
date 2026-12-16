//! The package's one error type, with the PHP twin's exception messages (`teams::errors.*`).

use package_toolkit_for_rust_laravel::translation::{choice, trans, trans_with};

/// Everything the teams API can fail with. Each variant is one of the PHP twin's exception
/// factories, with the same translated message.
#[derive(Debug, Clone, thiserror::Error, laravel::errors::Status)]
#[non_exhaustive]
pub enum TeamsError {
    /// `TeamsException::alreadyMember()`: a join request from an active member.
    #[error("{}", trans_with("teams::errors.already_member", &[("team", team)]))]
    #[status(409)]
    AlreadyMember {
        /// The team's key.
        team: String,
    },

    /// `TeamsException::joinPolicyForbidsRequests()`: the team is invite-only.
    #[error("{}", trans("teams::errors.join_policy_forbids_requests"))]
    #[status(403)]
    JoinPolicyForbidsRequests,

    /// `TeamsException::maxSeatsReached()`: the team is full.
    #[error("{}", choice("teams::errors.max_seats_reached", *count, &[]))]
    #[status(409)]
    MaxSeatsReached {
        /// The seat limit.
        count: i64,
    },

    /// `TeamsException::startDatesDisabled()`: a start date without `TEAMS_MEMBERS_START_DATES`.
    #[error("{}", trans("teams::errors.start_dates_disabled"))]
    #[status(422)]
    StartDatesDisabled,

    /// `TeamsException::invalidMembershipWindow()`: a membership that ends before it starts.
    #[error("{}", trans("teams::errors.membership_window"))]
    #[status(422)]
    MembershipWindow,

    /// `TeamsException::unsafeScopedKey()`: a scoped key climbing out of its team.
    #[error("{}", trans_with("teams::errors.unsafe_scoped_key", &[("suffix", suffix)]))]
    #[status(422)]
    UnsafeScopedKey {
        /// The suffix given.
        suffix: String,
    },

    /// `TeamsException::permissionsBridgeOff()`: member grants without the bridge.
    #[error("{}", trans("teams::errors.permissions_bridge_off"))]
    #[status(500)]
    PermissionsBridgeOff,

    /// `InviteExpiredException`.
    #[error("{}", trans_with("teams::errors.invite_expired", &[("code", code)]))]
    #[status(410)]
    InviteExpired {
        /// The invite's code.
        code: String,
    },

    /// `InviteEmailMismatchException`: an email-targeted invite accepted with another email. The
    /// message never names the invited address: whoever holds the code would learn it.
    #[error("{}", trans("teams::errors.invite_email_mismatch"))]
    #[status(403)]
    InviteEmailMismatch,

    /// `InviteExhaustedException`: no seat left.
    #[error("{}", trans_with("teams::errors.invite_exhausted", &[("code", code)]))]
    #[status(410)]
    InviteExhausted {
        /// The invite's code.
        code: String,
    },

    /// `InviteNotFoundException::forCode()`.
    #[error("{}", trans_with("teams::errors.invite_not_found", &[("code", code)]))]
    #[status(404)]
    InviteNotFound {
        /// The code asked for.
        code: String,
    },

    /// `InviteNotFoundException::teamMissing()`.
    #[error("{}", trans_with("teams::errors.invite_team_missing", &[("id", &id.to_string())]))]
    #[status(404)]
    InviteTeamMissing {
        /// The invite.
        id: i64,
    },

    /// `InviteNotFoundException::unavailable()`: revoked or deleted.
    #[error("{}", trans_with("teams::errors.invite_unavailable", &[("id", &id.to_string())]))]
    #[status(404)]
    InviteUnavailable {
        /// The invite.
        id: i64,
    },

    /// `InviteNotFoundException::inTeam()`: the invite belongs to another team.
    #[error("{}", trans_with("teams::errors.invite_not_in_team", &[("id", &id.to_string())]))]
    #[status(404)]
    InviteNotInTeam {
        /// The invite.
        id: i64,
    },

    /// `JoinRequestNotPendingException`: already resolved.
    #[error("{}", trans_with("teams::errors.join_request_not_pending", &[("id", &id.to_string())]))]
    #[status(409)]
    JoinRequestNotPending {
        /// The request.
        id: i64,
    },

    /// `JoinRequestNotFoundException::inTeam()`: the request belongs to another team.
    #[error("{}", trans_with("teams::errors.join_request_not_in_team", &[("id", &id.to_string())]))]
    #[status(404)]
    JoinRequestNotInTeam {
        /// The request.
        id: i64,
    },

    /// `MemberNotFoundException::inTeam()`.
    #[error("{}", trans_with("teams::errors.member_not_found", &[("team", team)]))]
    #[status(404)]
    MemberNotFound {
        /// The team's key.
        team: String,
    },

    /// `TeamContextException::missing()`: no team context.
    #[error("{}", trans("teams::errors.context_missing"))]
    #[status(403)]
    ContextMissing,

    /// `TeamContextException::ambiguous()`: several teams in context, none named.
    #[error("{}", trans("teams::errors.context_ambiguous"))]
    #[status(422)]
    ContextAmbiguous,

    /// `TeamContextException::outsideContext()`: a write for a team outside the context.
    #[error("{}", trans_with("teams::errors.context_outside", &[("team", team)]))]
    #[status(403)]
    ContextOutside {
        /// The team's key (`?` when it has none).
        team: String,
    },

    /// `TeamContextException::notAccessible()`: not an active member.
    #[error("{}", trans_with("teams::errors.context_not_accessible", &[("team", team)]))]
    #[status(403)]
    ContextNotAccessible {
        /// The team's key.
        team: String,
    },

    /// `TeamContextException::noUser()`: several teams without a user to check.
    #[error("{}", trans("teams::errors.context_no_user"))]
    #[status(403)]
    ContextNoUser,

    /// `TeamContextException::unsavedTeam()`.
    #[error("{}", trans("teams::errors.context_unsaved_team"))]
    #[status(422)]
    ContextUnsavedTeam,

    /// `TeamContextException::missingRouteParameter()`.
    #[error("{}", trans_with("teams::errors.context_route_parameter", &[("parameter", parameter)]))]
    #[status(500)]
    ContextRouteParameter {
        /// The parameter's name.
        parameter: String,
    },

    /// `TeamContextException::noUserToSwitch()`.
    #[error("{}", trans("teams::errors.context_switch_no_user"))]
    #[status(403)]
    ContextSwitchNoUser,

    /// `TeamContextException::revoked()`: a restored context's member may no longer act.
    #[error("{}", trans_with("teams::errors.context_revoked", &[("team", team)]))]
    #[status(403)]
    ContextRevoked {
        /// The team's key.
        team: String,
    },

    /// `TeamContextException::actorMissing()`: a restored context's member is gone.
    #[error("{}", trans("teams::errors.context_actor_missing"))]
    #[status(403)]
    ContextActorMissing,

    /// `TeamHierarchyException::nestingDisabled()`.
    #[error("{}", trans("teams::errors.nesting_disabled"))]
    #[status(422)]
    NestingDisabled,

    /// `TeamHierarchyException::cycle()`.
    #[error("{}", trans_with("teams::errors.nesting_cycle", &[("team", team)]))]
    #[status(422)]
    NestingCycle {
        /// The team's key.
        team: String,
    },

    /// `TeamHierarchyException::tooDeep()`.
    #[error("{}", choice("teams::errors.nesting_too_deep", *max_depth, &[]))]
    #[status(422)]
    NestingTooDeep {
        /// `TEAMS_NESTING_MAX_DEPTH`.
        max_depth: i64,
    },

    /// A host model whose key isn't one this build stores, in a canonical spelling: an integer by
    /// default, a UUID or ULID with the `uuid-keys` / `ulid-keys` feature (`TEAMS_KEY_TYPE`).
    #[error("Only {kind} model keys are supported, [{0}] given.", kind = crate::key::described_host_key())]
    #[status(422)]
    UnsupportedKey(String),

    /// A sibling package can't hold the team's key in this build: options, contacts and the
    /// permissions scopes store integer team keys (UUIDs / ULIDs with the `uuid-ids` /
    /// `ulid-ids` feature), addresses and connections always integers.
    #[error(
        "The {feature} of a team can't hold the key of team [{team}] in this build (see TEAMS_PRIMARY_KEY_TYPE and the `uuid-ids` / `ulid-ids` features)."
    )]
    #[status(500)]
    UnsupportedTeamKey {
        /// What was asked for (`settings`, `contacts`, …).
        feature: &'static str,
        /// The team's key.
        team: String,
    },

    /// A setting the package can't run with (the PHP `InvalidConfigurationException`).
    #[error("{0}")]
    #[status(500)]
    InvalidConfiguration(String),

    /// A framework or sibling-package error: the database, the container, options, approvals, …
    #[error("{0}")]
    #[status(500)]
    Framework(laravel::Error),
}

impl From<laravel::Error> for TeamsError {
    fn from(error: laravel::Error) -> Self {
        Self::lift(error)
    }
}

macro_rules! sibling_errors {
    ($($error:ty),* $(,)?) => {$(
        impl From<$error> for TeamsError {
            fn from(error: $error) -> Self {
                Self::Framework(laravel::Error::from(error))
            }
        }
    )*};
}

sibling_errors!(
    options_for_rust_laravel::OptionsError,
    approvals_for_rust_laravel::ApprovalsError,
    contacts_for_rust_laravel::ContactsError,
    addresses_for_rust_laravel::AddressesError,
    connections_for_rust_laravel::ConnectionsError,
);

#[cfg(feature = "permissions")]
sibling_errors!(permissions_for_rust_laravel::PermissionsError);

impl TeamsError {
    /// The package error inside a framework error (one that crossed a transaction, a hook or a
    /// listener), else the framework error itself.
    #[must_use]
    pub fn lift(error: laravel::Error) -> Self {
        error.downcast_ref::<Self>().cloned().unwrap_or(Self::Framework(error))
    }

    /// As a framework error, unwrapping a wrapped one, so a transaction or a hook carries it
    /// through and [`TeamsError::lift`] gets it back.
    pub fn into_framework(self) -> laravel::Error {
        match self {
            Self::Framework(inner) => inner,
            other => laravel::Error::from(other),
        }
    }

    /// Whether it is one of `TeamContextException`'s refusals (the context middleware answers
    /// those with the deny status).
    #[must_use]
    pub const fn is_context(&self) -> bool {
        matches!(
            self,
            Self::ContextMissing
                | Self::ContextAmbiguous
                | Self::ContextOutside { .. }
                | Self::ContextNotAccessible { .. }
                | Self::ContextNoUser
                | Self::ContextUnsavedTeam
                | Self::ContextRouteParameter { .. }
                | Self::ContextSwitchNoUser
                | Self::ContextRevoked { .. }
                | Self::ContextActorMissing
        )
    }

    /// Whether a unique index refused the write (a racing insert).
    pub(crate) fn is_unique_violation(&self) -> bool {
        matches!(self, Self::Framework(error) if laravel::db::is_unique_violation(error))
    }
}
