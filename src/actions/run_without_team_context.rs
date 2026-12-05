//! Runs work without a team context.

use crate::context::{self, Restore};
use std::future::IntoFuture;

/// Runs `work` with the team context suspended, then puts it back, also when the work fails,
/// is cancelled or panics (PHP `RunWithoutTeamContextAction`). Jobs dispatched inside carry no
/// team context (the Rust form of PHP's `WithoutTeamContext` marker): nothing is restored or
/// rechecked when they start, so they must scope every query by the team they receive.
#[derive(Debug, Clone, Copy, Default)]
pub struct RunWithoutTeamContext;

impl RunWithoutTeamContext {
    /// Runs it.
    pub async fn execute<F: IntoFuture>(&self, work: F) -> F::Output {
        let guard = Restore(Some(context::snapshot()));
        context::clear();
        let output = work.await;
        drop(guard.now());
        output
    }
}
