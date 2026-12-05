//! The `team_join_requests` table (PHP `0005_create_team_join_requests_table.php`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("team_join_requests", |table| {
            table.id();
            crate::schema::team_column(table, "team_id")
                .references("teams")
                .cascade_on_delete();
            table.morphs("requester");
            table.string("requested_role").nullable();
            table.string("status").default("pending").index();
            table.text("message").nullable();
            table.jsonb("meta").nullable();
            table.nullable_morphs("responded_by");
            table.timestamp("responded_at").nullable();
            table.timestamp("expires_at").nullable().index();
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
