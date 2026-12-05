//! The `team_roles` table (PHP `0002_create_team_roles_table.php`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("team_roles", |table| {
            table.id();
            table.string("key").unique();
            table.string("name");
            table.jsonb("permissions").nullable();
            table.string("description").default("");
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
