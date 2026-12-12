//! The `team_members` table (PHP `0004_create_team_members_table.php`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("team_members", |table| {
            table.id();
            crate::schema::team_column(table, "team_id")
                .references("teams")
                .cascade_on_delete();
            crate::schema::host_morphs(table, "member", false);
            table.string("role").nullable();
            table
                .foreign_id("accepted_invite_id")
                .nullable()
                .index()
                .references("team_invites")
                .null_on_delete();
            table.jsonb("meta").nullable();
            table.timestamp("expires_at").nullable().index();
            table.timestamps();
            table.soft_deletes();

            // One row per (team, member), soft-deleted rows included: a removed or expired
            // member is revived in place, never inserted a second time.
            table.unique(["team_id", "member_type", "member_id"]);
        })
        .await
}
