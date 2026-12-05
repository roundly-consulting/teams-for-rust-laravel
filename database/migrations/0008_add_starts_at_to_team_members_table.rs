//! `team_members.starts_at`, for future-dated memberships (PHP
//! `0008_add_starts_at_to_team_members_table.php`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("team_members", |table| {
            table.timestamp("starts_at").nullable();
        })
        .await
}
