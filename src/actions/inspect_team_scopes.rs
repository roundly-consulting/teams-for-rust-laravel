//! The doctor's scope check.

use laravel::db;

use crate::data::ScopedModelReport;
use crate::error::TeamsError;
use crate::scoping::scoped_models;

/// Every registered team-scoped model, with whether its table has the team column and an
/// index starting with it (PHP `InspectTeamScopesAction`, `laravel teams:doctor`).
#[derive(Debug, Clone, Copy, Default)]
pub struct InspectTeamScopes;

impl InspectTeamScopes {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// When the schema can't be read.
    pub async fn execute(&self) -> Result<Vec<ScopedModelReport>, TeamsError> {
        let connection = db::default_connection()?;
        let mut reports = Vec::new();
        for model in scoped_models().await {
            let has_table = connection.schema().has_table(model.table).await?;
            let has_column = has_table && connection.schema().has_column(model.table, model.column).await?;
            let has_index = has_column
                && connection
                    .schema()
                    .indexes(model.table)
                    .await?
                    .iter()
                    .any(|index| index.columns.first().map(String::as_str) == Some(model.column));
            reports.push(ScopedModelReport {
                model: model.name.to_owned(),
                table: model.table.to_owned(),
                column: model.column.to_owned(),
                uses_trait: true,
                has_table,
                has_column,
                has_index,
            });
        }
        Ok(reports)
    }
}
