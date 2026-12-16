//! `teams.parent_id`, for nested teams (PHP `0007_add_parent_id_to_teams_table.php`).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("teams", |table| {
            crate::schema::team_column(table, "parent_id")
                .nullable()
                .index()
                .references("teams");
        })
        .await
}
