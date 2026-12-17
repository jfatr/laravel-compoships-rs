use laravel::db::Transaction;

/// The PHP package's test schema (`tests/Migration.php`), reduced to the tables its relation tests
/// use. Every table has an `id` key, which laravel-rust models need: `pickup_points` and
/// `pickup_times` have none in the PHP fixture. `notes` has a UUID key, which the application
/// generates. `documents` has a ULID key, which `revisions` references from a string column.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("users", |table| {
            table.id();
            table.big_integer("booking_id").nullable();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("allocations", |table| {
            table.id();
            table.big_integer("user_id").nullable();
            table.big_integer("booking_id").nullable();
            table.big_integer("vehicle_id").nullable();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("tracking_tasks", |table| {
            table.id();
            table.big_integer("booking_id").nullable();
            table.big_integer("vehicle_id").nullable();
            table.string("label").nullable();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("spaces", |table| {
            table.id();
            table.big_integer("booking_id");
        })
        .await?;
    tx.schema()
        .create("pickup_points", |table| {
            table.id();
            table.string("contract_number");
            table.integer("pickup_index");
        })
        .await?;
    tx.schema()
        .create("pickup_times", |table| {
            table.id();
            table.string("contract_number");
            table.big_integer("pickup_index");
            table.string("days");
        })
        .await?;
    tx.schema()
        .create("notes", |table| {
            table.uuid("id").primary();
            table.big_integer("booking_id").nullable();
            table.big_integer("vehicle_id").nullable();
            table.string("body");
        })
        .await?;
    tx.schema()
        .create("documents", |table| {
            table.ulid("id").primary();
            table.big_integer("booking_id");
        })
        .await?;
    tx.schema()
        .create("revisions", |table| {
            table.id();
            table.string("document_id");
            table.big_integer("booking_id");
        })
        .await
}
