//! The PHP package's test fixture (`tests/Migration.php`, `tests/Models`), shared by the SQLite,
//! PostgreSQL and MySQL tests.

#![allow(dead_code, missing_docs)]

use std::sync::{Arc, Mutex};

use laravel::Application;
use laravel::db::{self, Values, Vector};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::str::{Ulid, Uuid};
use laravel::time::Timestamp;
use laravel_compoships::{BelongsTo, HasMany, HasOne, belongs_to, has_many, has_one};

#[model]
pub struct User {
    pub id: i64,
    pub booking_id: Option<i64>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

#[model]
pub struct Allocation {
    pub id: i64,
    pub user_id: Option<i64>,
    pub booking_id: Option<i64>,
    pub vehicle_id: Option<i64>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

#[model]
pub struct TrackingTask {
    pub id: i64,
    pub booking_id: Option<i64>,
    pub vehicle_id: Option<i64>,
    pub label: Option<String>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

#[model]
pub struct Space {
    pub id: i64,
    pub booking_id: i64,
}

/// `pickup_index` is an `i32` here and an `i64` in `PickupTime`, and `contract_number` a string:
/// the PHP fixture's mixed-type composite key.
#[model]
pub struct PickupPoint {
    pub id: i64,
    pub contract_number: String,
    pub pickup_index: i32,
}

#[model]
pub struct PickupTime {
    pub id: i64,
    pub contract_number: String,
    pub pickup_index: i64,
    pub days: String,
}

/// A model whose key the application generates, which `create` through a relation must set.
#[model]
pub struct Note {
    pub id: Uuid,
    pub booking_id: Option<i64>,
    pub vehicle_id: Option<i64>,
    pub body: String,
}

/// A model keyed by a ULID, part of the composite key of [`Revision`].
#[model]
pub struct Document {
    pub id: Ulid,
    pub booking_id: i64,
}

/// `document_id` is a string column that holds a [`Document`]'s ULID, in lowercase since
/// laravel-rust 0.4.
#[model]
pub struct Revision {
    pub id: i64,
    pub document_id: String,
    pub booking_id: i64,
}

/// A photo of a vehicle's booking, with the embedding of its caption. Only PostgreSQL has its table,
/// which [`scenarios::searches_by_text`] creates with pgvector.
#[model]
pub struct Photo {
    pub id: i64,
    pub booking_id: Option<i64>,
    pub vehicle_id: Option<i64>,
    pub embedding: Vector,
}

impl Photo {
    /// The photos of the same key, a relation of a table to itself.
    pub fn same_key() -> HasMany<Photo, Photo> {
        has_many(
            Photo::query,
            ["booking_id", "vehicle_id"],
            ["booking_id", "vehicle_id"],
        )
    }

    pub fn allocation() -> BelongsTo<Photo, Allocation> {
        belongs_to(
            Allocation::query,
            ["booking_id", "vehicle_id"],
            ["booking_id", "vehicle_id"],
        )
    }
}

impl Document {
    pub fn revisions() -> HasMany<Document, Revision> {
        has_many(
            Revision::query,
            ["document_id", "booking_id"],
            ["id", "booking_id"],
        )
        .constrain(|query| query.order_by(Revision::id))
    }
}

impl Revision {
    pub fn document() -> BelongsTo<Revision, Document> {
        belongs_to(
            Document::query,
            ["document_id", "booking_id"],
            ["id", "booking_id"],
        )
    }
}

impl User {
    pub fn allocations() -> HasMany<User, Allocation> {
        has_many(
            Allocation::query,
            ["user_id", "booking_id"],
            ["id", "booking_id"],
        )
    }
}

impl Allocation {
    /// `Allocation::trackingTasks`.
    pub fn tracking_tasks() -> HasMany<Allocation, TrackingTask> {
        has_many(
            TrackingTask::query,
            ["booking_id", "vehicle_id"],
            ["booking_id", "vehicle_id"],
        )
        .constrain(|query| query.order_by(TrackingTask::id))
    }

    /// `Allocation::trackingTasksWithPrefixedField`.
    pub fn tracking_tasks_with_prefixed_field() -> HasMany<Allocation, TrackingTask> {
        has_many(
            TrackingTask::query,
            ["booking_id", "tracking_tasks.vehicle_id"],
            ["booking_id", "vehicle_id"],
        )
        .constrain(|query| query.order_by(TrackingTask::id))
    }

    /// The first of `tracking_tasks`, as `Allocation::smallerTrackingTask` without `ofMany`.
    pub fn tracking_task() -> HasOne<Allocation, TrackingTask> {
        has_one(
            TrackingTask::query,
            ["booking_id", "vehicle_id"],
            ["booking_id", "vehicle_id"],
        )
        .constrain(|query| query.order_by(TrackingTask::id))
    }

    /// `Allocation::user`.
    pub fn user() -> BelongsTo<Allocation, User> {
        belongs_to(User::query, ["user_id", "booking_id"], ["id", "booking_id"])
    }

    /// `Allocation::space`, a relation on one column.
    pub fn space() -> HasOne<Allocation, Space> {
        has_one(Space::query, "booking_id", "booking_id")
    }

    pub fn photos() -> HasMany<Allocation, Photo> {
        has_many(
            Photo::query,
            ["booking_id", "vehicle_id"],
            ["booking_id", "vehicle_id"],
        )
    }

    pub fn notes() -> HasMany<Allocation, Note> {
        has_many(
            Note::query,
            ["booking_id", "vehicle_id"],
            ["booking_id", "vehicle_id"],
        )
    }
}

impl TrackingTask {
    /// `TrackingTask::allocation`. Allocations 1 and 5 share a key; ordered by id, the lazy load
    /// reads allocation 1 and the eager load keeps the last row, allocation 5, as compoships does.
    pub fn allocation() -> BelongsTo<TrackingTask, Allocation> {
        belongs_to(
            Allocation::query,
            ["booking_id", "vehicle_id"],
            ["booking_id", "vehicle_id"],
        )
        .constrain(|query| query.order_by(Allocation::id))
    }

    /// `TrackingTask::subTasks`, a relation of a table to itself.
    pub fn sub_tasks() -> HasMany<TrackingTask, TrackingTask> {
        has_many(
            TrackingTask::query,
            ["booking_id", "vehicle_id"],
            ["booking_id", "vehicle_id"],
        )
        .constrain(|query| query.order_by(TrackingTask::id))
    }
}

impl PickupPoint {
    pub fn pickup_times() -> HasMany<PickupPoint, PickupTime> {
        has_many(
            PickupTime::query,
            ["contract_number", "pickup_index"],
            ["contract_number", "pickup_index"],
        )
        .constrain(|query| query.order_by(PickupTime::id))
    }
}

impl PickupTime {
    pub fn pickup_point() -> BelongsTo<PickupTime, PickupPoint> {
        belongs_to(
            PickupPoint::query,
            ["contract_number", "pickup_index"],
            ["contract_number", "pickup_index"],
        )
    }
}

#[factory(Allocation)]
pub struct AllocationFactory;

impl AllocationFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Allocation> {
        create!(Allocation {
            booking_id: Some(7),
            vehicle_id: Some(70),
        })
    }
}

#[factory(TrackingTask)]
pub struct TrackingTaskFactory;

impl TrackingTaskFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<TrackingTask> {
        create!(TrackingTask {
            label: Some(fake.word()),
        })
    }
}

db::migrations!(pub fn migrations = "tests/migrations");

/// An application on in-memory SQLite, seeded with the fixture's rows.
pub fn sqlite() -> Application {
    app("sqlite", "sqlite::memory:")
}

/// An application on the database at `url`, wiped and seeded with the fixture's rows.
pub fn app(connection: &str, url: &str) -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("DB_CONNECTION", connection)
        .with_env("DATABASE_URL", url)
        .with_migrations(migrations())
        .refresh_database()
        .seed(seed)
        .create()
}

async fn insert(table: &str, rows: Vec<Values>) -> laravel::Result<()> {
    db::table(table).insert(rows).await?;
    Ok(())
}

fn keys(id: i64, booking: Option<i64>, vehicle: Option<i64>) -> Values {
    Values::new()
        .set("id", id)
        .set("booking_id", booking)
        .set("vehicle_id", vehicle)
}

/// The fixture's rows. Allocations and tracking tasks cover a full key, a key with a NULL part, an
/// all-NULL key, two allocations with one key, and keys that relate nothing.
pub async fn seed() -> laravel::Result<()> {
    insert(
        "users",
        vec![
            Values::new().set("id", 1).set("booking_id", 1),
            Values::new().set("id", 2).set("booking_id", 2),
            Values::new().set("id", 3).set("booking_id", None::<i64>),
        ],
    )
    .await?;
    let allocation =
        |id, user: Option<i64>, booking, vehicle| keys(id, booking, vehicle).set("user_id", user);
    insert(
        "allocations",
        vec![
            allocation(1, Some(1), Some(1), Some(10)),
            allocation(2, Some(1), Some(1), Some(11)),
            allocation(3, Some(2), Some(2), None),
            allocation(4, None, None, None),
            allocation(5, Some(1), Some(1), Some(10)),
            allocation(6, Some(9), Some(3), Some(30)),
        ],
    )
    .await?;
    let task = |id, booking, vehicle, label: &str| keys(id, booking, vehicle).set("label", label);
    insert(
        "tracking_tasks",
        vec![
            task(1, Some(1), Some(10), "a"),
            task(2, Some(1), Some(10), "b"),
            task(3, Some(1), Some(11), "c"),
            task(4, Some(2), None, "d"),
            task(5, None, None, "e"),
            task(6, Some(2), Some(10), "f"),
            task(7, None, Some(10), "g"),
        ],
    )
    .await?;
    insert(
        "spaces",
        vec![
            Values::new().set("id", 1).set("booking_id", 1),
            Values::new().set("id", 2).set("booking_id", 2),
        ],
    )
    .await?;
    let point = |id: i64, contract: &str, index: i32| {
        Values::new()
            .set("id", id)
            .set("contract_number", contract)
            .set("pickup_index", index)
    };
    insert(
        "pickup_points",
        vec![point(1, "AAA", 1), point(2, "AAA", 2), point(3, "BBB", 1)],
    )
    .await?;
    let time = |id: i64, contract: &str, index: i64, days: &str| {
        Values::new()
            .set("id", id)
            .set("contract_number", contract)
            .set("pickup_index", index)
            .set("days", days)
    };
    insert(
        "pickup_times",
        vec![
            time(1, "AAA", 1, "mon"),
            time(2, "AAA", 1, "tue"),
            time(3, "BBB", 1, "wed"),
            time(4, "CCC", 1, "thu"),
        ],
    )
    .await?;
    restart_sequences().await
}

/// Moves PostgreSQL's key sequences past the seeded keys, which the rows set themselves, so a
/// create gets a new key. `refresh_database` empties the tables but keeps the sequences.
async fn restart_sequences() -> laravel::Result<()> {
    const TABLES: [&str; 6] = [
        "select setval(pg_get_serial_sequence('users', 'id'), (select max(id) from users))",
        "select setval(pg_get_serial_sequence('allocations', 'id'), (select max(id) from allocations))",
        "select setval(pg_get_serial_sequence('tracking_tasks', 'id'), (select max(id) from tracking_tasks))",
        "select setval(pg_get_serial_sequence('spaces', 'id'), (select max(id) from spaces))",
        "select setval(pg_get_serial_sequence('pickup_points', 'id'), (select max(id) from pickup_points))",
        "select setval(pg_get_serial_sequence('pickup_times', 'id'), (select max(id) from pickup_times))",
    ];
    let mut transaction = db::begin().await?;
    if transaction.driver() == db::Driver::Postgres {
        for sql in TABLES {
            transaction.query(sql).statement().await?;
        }
    }
    transaction.commit().await
}

/// Record the SQL of every query from now on.
pub fn record_queries() -> Arc<Mutex<Vec<String>>> {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&queries);
    db::listen(move |query| recorded.lock().unwrap().push(query.sql.clone()));
    queries
}

/// The SQL recorded since the last call, emptying the record.
pub fn take(queries: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    std::mem::take(&mut *queries.lock().unwrap())
}

pub async fn allocation(id: i64) -> laravel::Result<Allocation> {
    Allocation::find_or_fail(id).await
}

pub async fn task(id: i64) -> laravel::Result<TrackingTask> {
    TrackingTask::find_or_fail(id).await
}

pub async fn allocations() -> laravel::Result<Vec<Allocation>> {
    Allocation::query().order_by(Allocation::id).get().await
}

pub async fn tasks() -> laravel::Result<Vec<TrackingTask>> {
    TrackingTask::query().order_by(TrackingTask::id).get().await
}

pub trait Ids {
    fn ids(&self) -> Vec<i64>;
}

impl Ids for [TrackingTask] {
    fn ids(&self) -> Vec<i64> {
        self.iter().map(|task| task.id).collect()
    }
}

impl Ids for [Allocation] {
    fn ids(&self) -> Vec<i64> {
        self.iter().map(|allocation| allocation.id).collect()
    }
}

impl Ids for [PickupTime] {
    fn ids(&self) -> Vec<i64> {
        self.iter().map(|time| time.id).collect()
    }
}

impl Ids for Vec<TrackingTask> {
    fn ids(&self) -> Vec<i64> {
        self.as_slice().ids()
    }
}

impl Ids for Vec<Allocation> {
    fn ids(&self) -> Vec<i64> {
        self.as_slice().ids()
    }
}

impl Ids for Vec<PickupTime> {
    fn ids(&self) -> Vec<i64> {
        self.as_slice().ids()
    }
}

pub fn ids_of<M>(models: &[Option<M>], id: impl Fn(&M) -> i64) -> Vec<Option<i64>> {
    models.iter().map(|model| model.as_ref().map(&id)).collect()
}

#[cfg(any(feature = "database-postgres", feature = "database-mysql"))]
pub mod lost_connection;
pub mod scenarios;

/// One test per scenario of [`scenarios`], on the application that `app` returns.
#[macro_export]
macro_rules! scenario_tests {
    ($(#[$attribute:meta])* app = $app:path) => {
        $crate::scenario_tests!(
            [$(#[$attribute])*] app = $app;
            lazy_loading_has_many,
            lazy_loading_with_null_part,
            lazy_loading_with_only_nulls,
            lazy_loading_with_prefixed_field,
            lazy_query_takes_clauses,
            eager_loading_has_many,
            eager_loading_with_clauses,
            eager_loading_in_chunks,
            has_one,
            has_one_on_one_column,
            belongs_to_lazy_and_eager,
            belongs_to_without_foreign_key,
            belongs_to_on_another_key,
            mixed_type_key,
            existence,
            existence_for_self_relation,
            existence_of_belongs_to,
            counts,
            constraints_apply_everywhere,
            create_through_relation,
            create_with_null_part,
            create_with_generated_key,
            save_and_save_many,
            associate_and_dissociate,
            factory_children,
            composite_is_in,
            wrong_definitions,
            eager_loading_one_column_over_a_thousand_parents,
            save_through_primary_key,
            save_of_a_deleted_row,
            ulid_key_part,
            writes_run_in_a_transaction,
            loads_only_read,
            explicit_timestamps_are_kept,
            searches_by_text,
        );
    };
    ($attributes:tt app = $app:path; $($name:ident),+ $(,)?) => {
        $($crate::scenario_tests!(@one $attributes $app, $name);)+
    };
    (@one [$($attribute:tt)*] $app:path, $name:ident) => {
        #[laravel::test(app = $app)]
        $($attribute)*
        async fn $name() -> laravel::Result<()> {
            common::scenarios::$name().await
        }
    };
}
