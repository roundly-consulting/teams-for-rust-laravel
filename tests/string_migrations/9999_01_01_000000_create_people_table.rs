use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("people", |table| {
            #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
            table.id();
            #[cfg(feature = "uuid-keys")]
            {
                table.uuid("id");
                table.primary("id");
            }
            #[cfg(feature = "ulid-keys")]
            {
                table.ulid("id");
                table.primary("id");
            }
            table.string("name").default("person");
        })
        .await
}
