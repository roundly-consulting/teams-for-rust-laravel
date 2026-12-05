//! The package's models, each with its factory right below it.

mod invite;
mod join_request;
mod member;
mod role_definition;
mod team;
mod team_role;

use laravel::time::tz::TimeZone;
use laravel::time::{Span, Timestamp, ZonedDateTime};
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use serde_json::{Map, Value};

pub(crate) use invite::normalise_email as invite_email;
pub use invite::{Invite, InviteFactory};
pub use join_request::{JoinRequest, JoinRequestFactory};
pub use member::{Member, MemberFactory};
pub use role_definition::{RoleDefinition, RoleDefinitionFactory};
pub use team::{Team, TeamFactory};
pub use team_role::{TeamRole, TeamRoleFactory};

use crate::error::TeamsError;

/// A host model's key as the bigint morph columns store it: `5`, `"5"` and `"05"` all name the
/// row `5`; anything else (a uuid, `" 5"`, `"abc"`) is refused.
///
/// # Errors
///
/// [`TeamsError::UnsupportedKey`] for a key that isn't an integer.
pub fn host_key(model: &ModelRef) -> Result<i64, TeamsError> {
    match &model.id {
        RefKey::Int(id) => Some(*id),
        RefKey::String(id) => (!id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| id.parse().ok())
            .flatten(),
    }
    .ok_or_else(|| TeamsError::UnsupportedKey(format!("{}#{}", model.kind, model.id)))
}

/// A stored host reference.
pub(crate) fn host(kind: &str, id: i64) -> ModelRef {
    ModelRef::new(kind.to_owned(), id)
}

/// A `meta` value as PHP's `collection` cast writes it: `[]` when empty, an object otherwise.
pub(crate) fn meta(values: &Map<String, Value>) -> Value {
    if values.is_empty() {
        Value::Array(Vec::new())
    } else {
        Value::Object(values.clone())
    }
}

/// A stored `meta` value read back as a map (`null` and `[]` are empty).
pub(crate) fn meta_map(value: Option<&Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    }
}

/// The clock: the application's (a test may freeze or move it), else the system's.
fn zoned_now() -> ZonedDateTime {
    if laravel::context::Context::current().is_some() {
        laravel::now()
    } else {
        Timestamp::now().to_zoned_datetime(TimeZone::UTC)
    }
}

/// Now, on the whole second the database stores.
pub(crate) fn now() -> Timestamp {
    let now = zoned_now().timestamp();
    Timestamp::from_second(now.as_second()).unwrap_or(now)
}

/// Now plus `span`, calendar-aware (a month is a calendar month), on the whole second.
pub(crate) fn after(span: Span) -> Result<Timestamp, TeamsError> {
    let at = zoned_now().checked_add(span).map_err(laravel::Error::from)?.timestamp();
    Ok(Timestamp::from_second(at.as_second()).unwrap_or(at))
}

/// Now minus `span`, calendar-aware, on the whole second.
pub(crate) fn before(span: Span) -> Result<Timestamp, TeamsError> {
    after(span.negate())
}
