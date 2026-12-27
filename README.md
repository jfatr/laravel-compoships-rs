# laravel-compoships

`hasOne`, `hasMany` and `belongsTo` relations on composite (multi-column) keys for
[laravel-rust](https://docs.rs/laravel-rust) models, ported from
[`awobaz/compoships`](https://github.com/topclaudy/compoships).

Eloquent relates models by one column. When a schema you don't control relates them by two or more
(a task belongs to the user in charge of its category *inside its team*), a `where` on the
relation doesn't survive eager loading. Compoships takes an array of columns where Eloquent takes
one, and this crate does the same for laravel-rust.

```toml
[dependencies]
laravel = { package = "laravel-rust", version = "0.7", features = ["database-sqlite"] }
laravel-compoships-rs = { version = "0.5", default-features = false }
```

For Laravel Rust 0.5 applications, keep `laravel-compoships-rs` on the 0.4.x series.

Requires Rust 1.99 and laravel-rust 0.7. The dependency on laravel-rust is a caret requirement, so
it combines with any 0.7.x application. An application still on laravel-rust 0.4 stays on
`laravel-compoships-rs = "0.3"`, and one on laravel-rust 0.3 on `"0.2"`: a crate built for another
laravel-rust minor brings a second copy of the framework, whose models and errors don't fit the
application's. The crate's `database-sqlite` (default), `database-postgres` and `database-mysql`
features are for building it on its own: an application picks its driver on its own `laravel`
dependency and takes this crate with `default-features = false`, or Cargo's feature unification adds
SQLite to a PostgreSQL or MySQL application.

## Example

The first argument is the related model's query function, in place of compoships' `Task::class`:
laravel-rust's `Model` trait has no generic `query()`. A key is an array of columns or a single
column (`has_one(Space::query, "booking_id", "booking_id")`). The keys are checked when the relation
runs: keys of different lengths, or a column the model doesn't have, return an error. A key column
may be `i64` on one side and `Option<i64>` on the other.

```rust,no_run
use laravel::model::model;
use laravel_compoships::{BelongsTo, CompositeKey, HasMany, belongs_to, has_many};

#[model]
pub struct User {
    pub id: i64,
    pub team_id: i64,
    pub category_id: i64,
}

#[model]
pub struct Task {
    pub id: i64,
    // Nullable, so a task can be dissociated from its user.
    pub team_id: Option<i64>,
    pub category_id: Option<i64>,
    pub title: String,
    pub done: bool,
    pub urgent: bool,
}

impl User {
    /// `$this->hasMany(Task::class, ['team_id', 'category_id'], ['team_id', 'category_id'])`
    pub fn tasks() -> HasMany<User, Task> {
        has_many(Task::query, ["team_id", "category_id"], ["team_id", "category_id"])
    }

    /// `$this->tasks()->where('done', false)`, on every query of the relation
    pub fn open_tasks() -> HasMany<User, Task> {
        User::tasks().constrain(|query| query.filter(Task::done.eq(false)))
    }
}

impl Task {
    /// `$this->belongsTo(User::class, ['team_id', 'category_id'], ['team_id', 'category_id'])`
    pub fn user() -> BelongsTo<Task, User> {
        belongs_to(User::query, ["team_id", "category_id"], ["team_id", "category_id"])
    }
}

async fn usage(user: User, mut other_task: Task) -> laravel::Result<()> {
    // $user->tasks
    let tasks: Vec<Task> = User::tasks().get(&user).await?;

    // $user->tasks()->where('done', false)->get()
    let open = User::tasks().query(&user)?.filter(Task::done.eq(false)).get().await?;

    // User::with('tasks')->get(): one query for every user
    let users = User::query().get().await?;
    let per_user: Vec<Vec<Task>> = User::tasks().eager_load(&users).await?;
    let recent = User::tasks()
        .eager_load_with(&users, |query| query.order_by(Task::id.desc()))
        .await?;

    // Task::with('user')->get(), for the tasks of `$user->tasks` above
    let owners: Vec<Option<User>> = Task::user().eager_load(&tasks).await?;

    // User::has('tasks'), User::doesntHave('tasks'), User::whereHas('tasks', ...), User::has('tasks', '>=', 3)
    let busy = User::query().filter(User::tasks().exists()?).get().await?;
    let idle = User::query().filter(!User::tasks().exists()?).get().await?;
    let urgent = User::query().filter(User::tasks().exists_where(Task::urgent.eq(true))?).get().await?;
    let swamped = User::query().filter(User::tasks().count()?.ge(3)).get().await?;

    // $user->tasks()->create(['title' => ...]), ->save($task), ->saveMany($tasks)
    let mut task = User::tasks()
        .create(&user, |values| {
            values.set("title", "Write the README").set("done", false).set("urgent", false)
        })
        .await?;
    User::tasks().save(&user, &mut other_task).await?;

    // $task->user()->associate($user)->save(), $task->user()->dissociate()->save()
    Task::user().associate(&mut task, &user).await?;
    Task::user().dissociate(&mut task).await?;

    // A query's tuple whereIn: Task::whereIn(['team_id', 'category_id'], [[1, 2], [1, 3]])
    let key = CompositeKey::new(["team_id", "category_id"]);
    let some = Task::query().filter(key.is_in("tasks", [[1_i64, 2], [1, 3]])?).get().await?;
    Ok(())
}
```

The README's Rust blocks run as doctests (`cargo test --doc`), so the example stays in step with
the crate.

`constrain` adds clauses to every query of a relation (lazy loads, eager loads, `exists`,
`count`), as constraints chained onto the PHP relation method: `User::open_tasks` above.

### Factories

compoships' `ComposhipsFactory` trait lets a factory's `has` create children through a composite
relation. A relation's `creating` returns the callback for the factory's `after_creating` (not
compiled: `Allocation` and `TrackingTask` are the test suite's models):

```rust,ignore
let allocation = Allocation::factory()
    .after_creating(Allocation::tracking_tasks().creating(TrackingTask::factory().count(2)))
    .create()
    .await?;
```

The children are created by their own factory, then their foreign columns are set to the parent's
key, so their factory must give those columns a value when they are required.

### NULL parts

compoships supports nullable key columns, with the semantics this crate keeps:

- A lazy or eager load matches a NULL part with `is null`: an allocation keyed `(2, NULL)` gets the
  tracking tasks keyed `(2, NULL)`.
- A key whose parts are all NULL relates no row ("relationships with only null values are not
  currently possible"); its eager load runs no query for it, and a `belongs_to` from such a child
  matches nothing (`childHasNoForeignKey`).
- `exists`/`count` (`has`, `whereHas`) compare columns with `=`, so a NULL part matches nothing
  there, as in compoships.

## How it works

- **Lazy load**: the related query filters each foreign column by the parent's value
  (`tracking_tasks.booking_id = ? and tracking_tasks.vehicle_id is null`).
- **Eager load**: one query matches the parents' distinct keys,
  `(booking_id = ? and vehicle_id = ?) or (booking_id = ? and vehicle_id is null) or ...`, and the
  results are grouped by key in Rust. A key of one column matches with `booking_id in (?, ...)`, as
  Eloquent's `whereIn`. A query binds at most 1000 values, laravel-rust's chunk size for eager
  loads, so many parents run several queries. compoships switches to the same form when a tuple
  holds NULL; it uses the row-value form `(a, b) in ((?, ?), ...)` otherwise, which laravel-rust's
  public builder can't express.
- **Existence and counts**: a correlated subquery pairs the columns,
  `exists (select ... where tracking_tasks.booking_id = allocations.booking_id and ...)`. When the
  related model reads the parent's table (a task's sub-tasks), the related query runs as a derived
  table, as compoships' `getRelationExistenceQueryForSelfRelation` aliases it.
- **Writes** by column name go through `laravel::db::Values`: laravel-rust's builders that set a
  column by name are `#[doc(hidden)]`. `create` inserts into the model's table (with the timestamps
  and, for a UUID/ULID key, a new key) and reads the row back; `save`, `associate` and `dissociate`
  write only the foreign columns, by an update of the row by key (with `updated_at`), and read the
  row back, so a change to another field must be written with the model's own `update()` first.
  None of them runs the model's hooks or dispatches its events, nor does the write of a factory's
  children through `creating`, which leaves `updated_at` as their factory set it.
- **Lost connections**: laravel-rust runs a query again when its connection drops, but never inside a
  transaction. A repeated load changes nothing. A repeated write could insert a second row, so each
  `create`, `save`, `associate` and `dissociate` runs in one transaction, or in a savepoint of the
  open one: if the connection drops it fails with an error that `laravel::db::is_lost_connection`
  recognizes, and the database rolls it back. The exception is a connection lost during the commit:
  the write returns the same error, but may have been stored, so read the row before you repeat a
  `create`. `save_many` runs one transaction for each model.
- **Vector searches**: a text given to `similar_to` or `cosine_distance` (laravel-rust's `ai`
  feature) works in every query of a relation: on `query(..)?`, in `eager_load_with`, `constrain`,
  `exists_where` and `count_where`. laravel-rust embeds it when the query runs, on the databases whose
  vectors it supports.

## Composite keys for other crates

`CompositeKey` (the columns), `KeyTuple` (a model's values for them) and `KeyPart` (one value,
comparable across integer widths and signs) are public, with the conditions built on them
(`equals`, `is_in`, `is_in_tuples`, `join_on`, which return an error when a tuple doesn't have one
value per column), so another crate can take composite keys: in PHP,
staudenmeir/eloquent-has-many-deep integrates with compoships for composite keys.

## Compared with compoships (PHP)

| Feature | PHP | This crate |
| --- | --- | --- |
| `hasMany` / `hasOne` / `belongsTo` on arrays of columns | ✓ | ✓ `has_many`, `has_one`, `belongs_to` |
| Single-column keys | ✓ (Eloquent's) | ✓ |
| Qualified column names (`tasks.vehicle_id`) | ✓ | ✓ (the table part is dropped) |
| Raw expressions as key columns (`new Expression(...)`) | ✓ | — |
| Lazy load, NULL part matched with `is null` | ✓ | ✓ `get`, `query` |
| Relation with only NULL values | relates nothing | relates nothing |
| Eager loading (`with`, `load`) | ✓ | ✓ `eager_load`, `eager_load_with` (laravel-rust's `with`/`load` only know `#[model]` relations) |
| Eager load chunking | — (`whereIn` with every tuple; Oracle chunks of 1000) | ✓ at most 1000 bound values per query |
| Matching keys across types (`1` vs `"1"`) | by string concatenation (`implode('-')`), which can also collide (`"1-2"`) | integers of any width compare as integers, texts/UUIDs/ULIDs as text; `1` doesn't match `"1"`; no collisions. The query compares the columns' own types, so on PostgreSQL relate a `uuid` column to a `uuid` column, not to `text`. A ULID is its lowercase text, as laravel-rust stores it since 0.4: lowercase the uppercase ULIDs an earlier version stored, keys and the columns that reference them, as laravel-rust's upgrade guide says |
| `belongsTo` eager load with duplicate owner keys | last row wins | last row wins |
| `has`, `doesntHave`, `whereHas` | ✓ | ✓ `exists`, `!exists`, `exists_where` |
| `has('relation', '>=', n)` | ✓ | ✓ `count()?.ge(n)`, `count_where` |
| `has` on a self-relation | ✓ (table alias) | ✓ (derived table) |
| `withCount` | ✓ | — select it yourself: `count()` is an expression (model queries have no `add_select`) |
| Constraints on the relation method | ✓ | ✓ `constrain` |
| `create`, `save`, `saveMany` | ✓ | ✓ (writes by `Values`: no hooks, no events; `save` writes only the foreign columns, so write other changes with the model's own `update()` first) |
| `make` (unsaved instance) | ✓ | — (laravel-rust has no unsaved models) |
| `createMany`, `firstOrCreate`, `updateOrCreate` through the relation | ✓ (Eloquent's) | — |
| `upsert` through the relation | ✓ | — |
| `associate` / `dissociate` | sets attributes | writes only the foreign columns at once and reads the row back |
| `withDefault` | ✓ | — (`get` returns `Option`) |
| `ofMany` (`latestOfMany`, ...) on `hasOne` | ✓ | — (order with `constrain`: `has_one` returns the first row) |
| `chaperone` / inverse relation | ✓ (Eloquent's) | — |
| Tuple `whereIn` on a query | ✓ | ✓ `CompositeKey::is_in`, `is_in_tuples` (an empty list matches nothing; arity checked: a tuple without one value per column is an error) |
| `whereColumn` on arrays | ✓ | ✓ `CompositeKey::join_on` |
| Factories (`ComposhipsFactory`) | ✓ `has()` | ✓ `after_creating(relation.creating(..))` |
| Eager load of a column subset (`with('tasks:id,name')`) | keeps the key columns | — (laravel-rust models always read every column) |
| Backed enums as key values | ✓ | — (keys are integers, strings, UUIDs or ULIDs) |
| `belongsToMany` with composite keys (pivot, `attach`, `sync`, `toggle`, ...) | ✓ | — not ported |
| Composite primary keys on the write path (`$compositeKey`) | ✓ | — not ported |
| Queue serialization (`QueueableCompositeCollection`) | ✓ | — not ported |
| Custom pivot model (`Pivot`) | ✓ | — not ported |

## Development

`scripts/check` runs every check a change must pass: formatting, clippy with `-D warnings`, the unit
and integration tests (in-memory SQLite), doctests, docs and `cargo publish --dry-run`. The same
scenarios run on PostgreSQL and MySQL when their URL is set, with tests that lose the connection
during each read and write. PostgreSQL needs the pgvector extension, for the vector searches:

```sh
COMPOSHIPS_TEST_MYSQL_URL=mysql://root@127.0.0.1/compoships_test \
  cargo test --features database-mysql --test mysql -- --ignored --test-threads=1
COMPOSHIPS_TEST_POSTGRES_URL=postgres://postgres:secret@127.0.0.1/compoships_test \
  cargo test --features database-postgres --test postgres -- --ignored --test-threads=1
```

Each wipes the URL's database. See [`AGENTS.md`](AGENTS.md) for the conventions.

## License

MIT, as compoships. See [`LICENSE`](LICENSE).
