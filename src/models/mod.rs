//! The package's models, each with its factory right below it.

/// The soft-delete helpers of a model with a `deleted_at` column (the PHP `SoftDeletes` trait):
/// `only_trashed()`, `trash()`, `restore()` and `force_delete()`. Trashing and restoring are
/// updates, so they run the model's `updating` hook and fire `Updated<M>`; `force_delete()` (like
/// the generated `delete()`) runs `deleting` and removes the row for good.
macro_rules! soft_deletes {
    ($model:ident) => {
        impl $model {
            /// Trashed rows only (PHP `onlyTrashed()`).
            pub fn only_trashed() -> laravel::db::Builder<Self> {
                Self::query().filter(Self::deleted_at.is_not_null())
            }

            /// Soft-deletes it (PHP `delete()` on a soft-deleting model): the row stays, readers
            /// built on `not_trashed()` stop seeing it. Trashing a trashed row changes nothing.
            ///
            /// # Errors
            ///
            /// When the write fails or a hook refuses it.
            pub async fn trash(&mut self) -> Result<(), $crate::error::TeamsError> {
                if self.deleted_at.is_none() {
                    laravel::model::update!(self {
                        deleted_at: Some($crate::models::now())
                    })
                    .await?;
                }
                Ok(())
            }

            /// Brings a trashed row back (PHP `restore()`); a live row is left alone.
            ///
            /// # Errors
            ///
            /// When the write fails or a hook refuses it.
            pub async fn restore(&mut self) -> Result<(), $crate::error::TeamsError> {
                if self.deleted_at.is_some() {
                    laravel::model::update!(self { deleted_at: None }).await?;
                }
                Ok(())
            }

            /// Deletes the row for good (PHP `forceDelete()`), as the generated `delete()` does.
            ///
            /// # Errors
            ///
            /// When the delete fails or a hook refuses it.
            pub async fn force_delete(self) -> Result<(), $crate::error::TeamsError> {
                self.delete().await?;
                Ok(())
            }
        }
    };
}
pub(crate) use soft_deletes;

mod invite;
mod join_request;
mod member;
mod role_definition;
mod team;
mod team_role;

use laravel::time::tz::TimeZone;
use laravel::time::{Span, Timestamp, ZonedDateTime};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value};

pub(crate) use invite::normalise_email as invite_email;
pub use invite::{Invite, InviteFactory};
pub use join_request::{JoinRequest, JoinRequestFactory};
pub use member::{Member, MemberFactory};
pub use role_definition::{RoleDefinition, RoleDefinitionFactory};
pub use team::{Team, TeamFactory};
pub use team_role::{TeamRole, TeamRoleFactory};

use crate::error::TeamsError;
use crate::key::HostKey;

/// A host model's key as the morph columns store it ([`HostKey`], `TEAMS_KEY_TYPE`), in a
/// canonical spelling only: `5` and `"5"` name the row `5`; `"05"`, `"+5"`, `" 5"` or a key of
/// another type are refused, so one row never answers to many keys.
///
/// # Errors
///
/// [`TeamsError::UnsupportedKey`] for a key that isn't one this build stores.
pub fn host_key(model: &ModelRef) -> Result<HostKey, TeamsError> {
    crate::key::parse_host_key(&model.id)
        .ok_or_else(|| TeamsError::UnsupportedKey(format!("{}#{}", model.kind, model.id)))
}

/// A stored host reference.
pub(crate) fn host(kind: &str, id: HostKey) -> ModelRef {
    ModelRef::new(kind.to_owned(), crate::key::host_ref_key(&id))
}

/// `model` with its key in the stored spelling (an upper-case ULID becomes lower case), for the
/// sibling crates that accept only that spelling. A key this build can't store stays as it is.
#[cfg_attr(not(feature = "permissions"), allow(dead_code))]
pub(crate) fn canonical_host(model: &ModelRef) -> ModelRef {
    host_key(model).map_or_else(|_| model.clone(), |id| host(&model.kind, id))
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
