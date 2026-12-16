//! `team_members.starts_at`, for future-dated memberships (PHP
//! `0008_add_starts_at_to_team_members_table.php`).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("team_members", |table| {
            table.timestamp("starts_at").nullable();
        })
        .await
}
