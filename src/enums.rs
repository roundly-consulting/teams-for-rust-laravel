//! The package's closed sets, with the PHP twin's values.

use enums_for_rust_laravel::Helpers;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// Who may ask to join a team (the `JoinPolicy` option).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
pub enum JoinPolicy {
    /// Anyone; a request for the default role is approved at once.
    Open,
    /// Anyone may ask; an owner or admin decides (the default).
    #[default]
    Request,
    /// Nobody: invites only.
    InviteOnly,
}

impl JoinPolicy {
    /// The stored value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Request => "request",
            Self::InviteOnly => "invite_only",
        }
    }
}

/// Where a join request stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
pub enum JoinRequestStatus {
    /// Waiting for a decision.
    #[default]
    Pending,
    /// Approved: the requester is a member.
    Approved,
    /// Denied (or lapsed).
    Denied,
}

impl JoinRequestStatus {
    /// The stored value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Denied => "denied",
        }
    }
}

/// The operations the [`TeamsFake`](crate::TeamsFake) records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Helpers)]
#[serde(rename_all = "kebab-case")]
pub enum TeamOperation {
    /// A team was created.
    CreateTeam,
    /// A member was added.
    AddMember,
    /// A member was removed.
    RemoveMember,
    /// A member's role changed.
    ChangeRole,
    /// An invite was created.
    CreateInvite,
    /// An invite was resent.
    ResendInvite,
    /// An invite was revoked.
    RevokeInvite,
    /// An invite was accepted.
    AcceptInvite,
    /// Someone asked to join.
    RequestToJoin,
    /// A join request was approved.
    ApproveJoinRequest,
    /// A join request was denied.
    DenyJoinRequest,
    /// A per-team role was defined.
    DefineRole,
    /// Ownership was transferred.
    TransferOwnership,
    /// Old invites were pruned.
    PruneInvites,
    /// Lapsed memberships were pruned.
    PruneMembers,
    /// Lapsed join requests were declined.
    ExpireJoinRequests,
    /// Expiring memberships were announced.
    NotifyExpiringMembers,
    /// A team was moved in the tree.
    MoveTeam,
    /// A member was granted roles or permissions through the permissions bridge.
    GrantMemberAuthorization,
    /// A member's bridge grants were revoked.
    RevokeMemberAuthorization,
}

impl TeamOperation {
    /// The PHP twin's value (`create-team`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CreateTeam => "create-team",
            Self::AddMember => "add-member",
            Self::RemoveMember => "remove-member",
            Self::ChangeRole => "change-role",
            Self::CreateInvite => "create-invite",
            Self::ResendInvite => "resend-invite",
            Self::RevokeInvite => "revoke-invite",
            Self::AcceptInvite => "accept-invite",
            Self::RequestToJoin => "request-to-join",
            Self::ApproveJoinRequest => "approve-join-request",
            Self::DenyJoinRequest => "deny-join-request",
            Self::DefineRole => "define-role",
            Self::TransferOwnership => "transfer-ownership",
            Self::PruneInvites => "prune-invites",
            Self::PruneMembers => "prune-members",
            Self::ExpireJoinRequests => "expire-join-requests",
            Self::NotifyExpiringMembers => "notify-expiring-members",
            Self::MoveTeam => "move-team",
            Self::GrantMemberAuthorization => "grant-member-authorization",
            Self::RevokeMemberAuthorization => "revoke-member-authorization",
        }
    }
}
