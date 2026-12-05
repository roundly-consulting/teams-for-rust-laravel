//! The package's events, with the PHP twin's names and payloads. Host models travel as
//! `{type, id}` references ([`ModelRef`]), never as class names. Listeners run at dispatch,
//! inside the writing transaction, as the PHP twin's plain `Dispatchable` events do.

use laravel::event::Event;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::key::TeamId;
use crate::models::{Invite, JoinRequest, Member, Team};

/// A member joined, or a removed or lapsed one was revived.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct TeamMemberAdded {
    /// The membership.
    pub member: Member,
    /// Whether a removed or lapsed row was revived (PHP reads `! $member->wasRecentlyCreated`).
    pub revived: bool,
}

/// A member was removed.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct TeamMemberDeleted {
    /// The removed membership.
    pub member: Member,
}

/// A member's role changed.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct TeamMemberRoleChanged {
    /// The membership.
    pub member: Member,
    /// The role before.
    pub previous_role: Option<String>,
}

/// An invite was created.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct InviteCreated {
    /// The invite.
    pub invite: Invite,
}

/// An invite got a new code and expiry.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct InviteResent {
    /// The invite.
    pub invite: Invite,
}

/// An invite was revoked.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct InviteRevoked {
    /// The invite.
    pub invite: Invite,
}

/// An invite seated someone.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct InviteAccepted {
    /// The invite.
    pub invite: Invite,
    /// The membership.
    pub member: Member,
}

/// Someone asked to join.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct JoinRequestCreated {
    /// The request.
    pub join_request: JoinRequest,
}

/// A join request was approved.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct JoinRequestApproved {
    /// The request.
    pub join_request: JoinRequest,
}

/// A join request was denied.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct JoinRequestDenied {
    /// The request.
    pub join_request: JoinRequest,
}

/// A pending join request lapsed and was denied.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct JoinRequestExpired {
    /// The request.
    pub request: JoinRequest,
}

/// A lapsed membership was pruned.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct MembershipExpired {
    /// The pruned membership.
    pub member: Member,
}

/// A membership lapses within the reported window.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct MembershipExpiringSoon {
    /// The membership.
    pub member: Member,
}

/// A team changed hands.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct TeamOwnershipTransferred {
    /// The team.
    pub team: Team,
    /// The owner before.
    pub previous_owner: Option<ModelRef>,
    /// The new owner.
    pub new_owner: ModelRef,
}

/// A team moved under another, or to the top.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct TeamMoved {
    /// The team.
    pub team: Team,
    /// The new parent.
    pub parent: Option<Team>,
    /// The parent before.
    pub previous_parent_key: Option<TeamId>,
}

/// The team context changed (or a job restored it).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct TeamContextSet {
    /// The teams in context, in context order (none when cleared).
    pub teams: Vec<Team>,
    /// Whether it is a multi-team set.
    pub multiple: bool,
    /// Whether a job restored it.
    pub restored: bool,
}
