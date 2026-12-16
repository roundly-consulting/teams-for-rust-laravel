//! Internal helpers shared by the models and the actions.

pub(crate) mod access;

use laravel::db;

use crate::error::TeamsError;

/// Runs `work` in a transaction (a savepoint inside another one). The package error crosses
/// the framework's transaction and comes back out unchanged.
pub(crate) async fn transaction<T: Send>(work: impl AsyncFnOnce() -> Result<T, TeamsError>) -> Result<T, TeamsError> {
    // Boxed: 0.3's transaction future is large enough to trip `clippy::large_futures` at callers.
    Box::pin(db::transaction(async |_tx| {
        work().await.map_err(TeamsError::into_framework)
    }))
    .await
    .map_err(TeamsError::lift)
}

/// As [`transaction`], again after a deadlock or serialization failure, up to `attempts` times.
pub(crate) async fn transaction_with_attempts<T: Send>(
    attempts: u32,
    work: impl AsyncFnOnce() -> Result<T, TeamsError> + Clone,
) -> Result<T, TeamsError> {
    Box::pin(db::transaction_with_attempts(attempts, async move |_tx| {
        work().await.map_err(TeamsError::into_framework)
    }))
    .await
    .map_err(TeamsError::lift)
}
