use laravel::db::AnyTransaction;

/// The PHP package's test schema (`tests/Migration.php`), reduced to the tables its relation tests
/// use. Every table has an `id` key, which laravel-rust models need: `pickup_points` and
/// `pickup_times` have none in the PHP fixture. `notes` has a UUID key, which the application
/// generates.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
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
        .await
}
