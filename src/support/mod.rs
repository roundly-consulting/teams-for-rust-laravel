//! Internal helpers shared by the models and the actions.

pub(crate) mod access;

use laravel::db;

use crate::error::TeamsError;

/// Runs `work` in a transaction (a savepoint inside another one). The package error crosses
/// the framework's transaction and comes back out unchanged.
pub(crate) async fn transaction<T: Send>(work: impl AsyncFnOnce() -> Result<T, TeamsError>) -> Result<T, TeamsError> {
    db::transaction(async |_tx| work().await.map_err(TeamsError::into_framework))
        .await
        .map_err(TeamsError::lift)
}
