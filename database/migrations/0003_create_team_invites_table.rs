//! The `team_invites` table (PHP `0003_create_team_invites_table.php`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("team_invites", |table| {
            table.id();
            crate::schema::team_column(table, "team_id")
                .references("teams")
                .cascade_on_delete();
            table.string("code").unique();
            table.string("role");
            table.string("email").nullable().index();
            crate::schema::host_morphs(table, "invited_by", true);
            table.jsonb("meta").nullable();
            table.integer("uses").unsigned().default("0");
            table.integer("max_uses").unsigned().nullable();
            table.timestamp("expires_at");
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
