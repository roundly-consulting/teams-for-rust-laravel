//! The `team_join_requests` table (PHP `0005_create_team_join_requests_table.php`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("team_join_requests", |table| {
            table.id();
            crate::schema::team_column(table, "team_id")
                .references("teams")
                .cascade_on_delete();
            crate::schema::host_morphs(table, "requester", false);
            table.string("requested_role").nullable();
            table.string("status").default("pending").index();
            table.text("message").nullable();
            table.jsonb("meta").nullable();
            crate::schema::host_morphs(table, "responded_by", true);
            table.timestamp("responded_at").nullable();
            table.timestamp("expires_at").nullable().index();
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
