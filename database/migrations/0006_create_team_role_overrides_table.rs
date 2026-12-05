//! The `team_role_overrides` table (PHP `0006_create_team_role_overrides_table.php`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("team_role_overrides", |table| {
            table.id();
            crate::schema::team_column(table, "team_id")
                .references("teams")
                .cascade_on_delete();
            table.string("key");
            table.string("name");
            table.jsonb("permissions").nullable();
            table.string("description").default("");
            table.timestamps();
            table.soft_deletes();

            table.unique(["team_id", "key"]);
        })
        .await
}
