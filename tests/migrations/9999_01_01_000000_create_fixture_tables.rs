use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("users", |table| {
            table.id();
            table.string("name").default("user");
            table.string("email").nullable();
            table.string("password").nullable();
            table.string("remember_token").length(100).nullable();
            teams_for_rust_laravel::team_column(table, "current_team_id").nullable();
            table.soft_deletes();
        })
        .await?;
    tx.schema()
        .create("projects", |table| {
            table.id();
            teams_for_rust_laravel::team_scope(table, "team_id", false).cascade_on_delete();
            table.string("name").default("project");
            table.string("slug").nullable();
            table.timestamp("deleted_at").nullable();
        })
        .await?;
    tx.schema()
        .create("unindexed_notes", |table| {
            table.id();
            teams_for_rust_laravel::team_column(table, "team_id").nullable();
            table.string("body").default("note");
        })
        .await
}
