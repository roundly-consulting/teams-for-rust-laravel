//! The `teams` table (PHP `0001_create_teams_table.php`).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("teams", |table| {
            crate::schema::primary_key(table);
            table.string("name");
            table.boolean("is_public").default("0");
            crate::schema::host_morphs(table, "owner", true);
            table.jsonb("meta").nullable();
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
