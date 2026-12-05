//! Team key columns, typed as `TEAMS_PRIMARY_KEY_TYPE` says (the PHP `TeamsSchema`).

use laravel::db::schema::{Blueprint, ColumnDefinition, ForeignKeyDefinition};

use crate::key::KeyType;

/// The `teams.id` column. A uuid or ulid key gets an explicit primary key.
pub(crate) fn primary_key(table: &mut Blueprint) {
    match KeyType::configured() {
        KeyType::BigInt => {
            table.id();
        }
        KeyType::Uuid => {
            table.uuid("id");
            table.primary("id");
        }
        KeyType::Ulid => {
            table.ulid("id");
            table.primary("id");
        }
    }
}

/// A column pointing at a team, typed like `teams.id`. The caller adds the constraint.
///
/// Use it in a host migration for a team-scoped table, then index it:
///
/// ```ignore
/// tx.schema().create("projects", |table| {
///     table.id();
///     teams_for_rust_laravel::team_column(table, "team_id").index();
///     table.string("name");
/// }).await?;
/// ```
pub fn team_column<'a>(table: &'a mut Blueprint, name: &str) -> &'a mut ColumnDefinition {
    match KeyType::configured() {
        KeyType::BigInt => table.foreign_id(name),
        KeyType::Uuid => table.foreign_uuid(name),
        KeyType::Ulid => table.foreign_ulid(name),
    }
}

/// A team-scoped table's team column (the PHP `$table->teamScope()` Blueprint macro): typed like
/// `teams.id`, indexed, and constrained to `teams.id`. Chain `.cascade_on_delete()` (or
/// another action) on the result.
///
/// ```ignore
/// tx.schema().create("projects", |table| {
///     table.id();
///     teams_for_rust_laravel::team_scope(table, "team_id", false).cascade_on_delete();
///     table.string("name");
/// }).await?;
/// ```
pub fn team_scope<'a>(table: &'a mut Blueprint, name: &str, nullable: bool) -> &'a mut ForeignKeyDefinition {
    let column = team_column(table, name);
    if nullable {
        column.nullable();
    }
    column.index().references("teams")
}
