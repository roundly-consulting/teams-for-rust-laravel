//! The host models registered with the provider (`TeamsServiceProvider::member::<User>()`): how
//! to tell whether a stored `{type, id}` still exists, for the queued-job recheck.

use std::collections::BTreeMap;
use std::fmt;
use std::pin::Pin;
use std::sync::{Arc, PoisonError, RwLock};

use laravel::db::col;
use package_toolkit_for_rust_laravel::database;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TeamsError;
use crate::key::HostKey;
use crate::models::host_key;
use crate::traits::HasTeams;

type Boxed<T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send>>;
type ExistsFn = fn(HostKey) -> Boxed<bool>;

/// Every registered member model, by morph name (a container service).
#[derive(Default)]
pub struct HostModels {
    exists: RwLock<BTreeMap<String, ExistsFn>>,
}

impl fmt::Debug for HostModels {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<String> = self
            .exists
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect();
        formatter.debug_struct("HostModels").field("members", &names).finish()
    }
}

impl HostModels {
    /// Registers the member model `M`.
    pub fn member<M: HasTeams>(&self) {
        self.exists
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(M::META.morph.to_owned(), exists::<M>);
    }

    /// Whether a member model is registered under the morph name `kind`.
    pub fn is_registered(&self, kind: &str) -> bool {
        self.exists
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(kind)
    }

    /// Whether `member` still exists. A model of an unregistered type can't be found: a context
    /// carrying one fails its recheck closed.
    ///
    /// # Errors
    ///
    /// When the lookup fails.
    pub async fn exists(&self, member: &ModelRef) -> Result<bool, TeamsError> {
        let lookup = self
            .exists
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&member.kind)
            .copied();
        let (Some(lookup), Ok(id)) = (lookup, host_key(member)) else {
            return Ok(false);
        };
        Ok(lookup(id).await?)
    }
}

fn exists<M: HasTeams>(id: HostKey) -> Boxed<bool> {
    Box::pin(async move {
        let query = database::query::<M>();
        let query = match M::DELETED_AT {
            Some(column) => query.filter(col(column).is_null()),
            None => query,
        };
        Ok(query.find(id).await?.is_some())
    })
}

/// The registered member models (none outside an application).
pub(crate) async fn host_models() -> Arc<HostModels> {
    if laravel::context::Context::current().is_none() {
        return Arc::new(HostModels::default());
    }
    laravel::resolve::<HostModels>()
        .await
        .map_or_else(|_| Arc::new(HostModels::default()), Arc::from)
}
