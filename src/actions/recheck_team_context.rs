//! Checks a restored context's member again.

use crate::error::TeamsError;

/// Checks the member a context was set for again, against the database as it is now (PHP
/// `RecheckTeamContextAction`): the member must still exist and may still act in every team
/// in context. An unchecked context, or none, passes.
#[derive(Debug, Clone, Copy, Default)]
pub struct RecheckTeamContext;

impl RecheckTeamContext {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// [`TeamsError::ContextActorMissing`] when the member is gone (or its model type isn't
    /// registered), [`TeamsError::ContextRevoked`] for the first team it may no longer act in.
    pub async fn execute(&self) -> Result<(), TeamsError> {
        crate::recheck::now().await
    }
}
