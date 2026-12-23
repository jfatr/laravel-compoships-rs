//! Writes of a model's key columns, by column name.
//!
//! laravel-rust's create and update builders set columns through typed setters only, and the
//! builder that takes a column by name is `#[doc(hidden)]`; `Model` has no generic `query()`
//! either. So writes go through the public `Values` API on a query of the model's table: an insert,
//! or an update of the model's row by key, and the row is read back as a model (`M: FromRow`).
//!
//! Each write and its read back run in one transaction, because laravel-rust runs a query again when
//! its connection drops, except inside a transaction: a repeated insert would add a second row, and a
//! repeated update that changes the row's key wouldn't find it.

use laravel::db::{self, Builder, Connection, Value, Values, col};
use laravel::model::{KeySource, Model, ModelKey};

use crate::support::composite::CompositeKey;
use crate::support::key::KeyTuple;

/// Model `M`'s connection.
fn connection<M: Model>() -> laravel::Result<Connection> {
    match M::META.connection {
        Some(connection) => db::connection(connection),
        None => db::default_connection(),
    }
}

/// `values` with each column of `key` set to `tuple`'s value.
pub(crate) fn with_key(mut values: Values, key: &CompositeKey, tuple: &KeyTuple) -> Values {
    for (column, value) in key.columns().iter().zip(tuple.values()) {
        values = values.set(column, value.clone());
    }
    values
}

/// Values with the model's timestamps set to now, as a create sets them.
pub(crate) fn timestamps<M: Model>() -> Values {
    let now = laravel::now().timestamp();
    [M::META.created_at, M::META.updated_at]
        .into_iter()
        .flatten()
        .fold(Values::new(), |values, stamp| values.set(stamp.name, now))
}

/// The query of `M`'s row whose key is `key`, read from the write connection.
fn row<M: Model>(connection: &Connection, key: impl db::IntoExpr) -> Builder {
    let column = format!("{}.{}", M::META.table, M::META.key.name());
    connection
        .table(M::META.table)
        .use_write_connection()
        .filter(col(column).eq(key))
}

/// Inserts `values` into model `M`'s table, with a key when the model generates one, and reads the
/// new row back.
pub(crate) async fn insert<M: Model>(values: Values) -> laravel::Result<M> {
    let name = M::META.key.name();
    let source = M::Key::source();
    if matches!(source, KeySource::Input) {
        return Err(laravel::Error::msg(format!(
            "`{}` takes its key from the create, so create it with its own `create` and then \
             `save` it through the relation",
            M::META.name
        )));
    }
    let connection = connection::<M>()?;
    connection
        .transaction(async |_| {
            let table = connection.table(M::META.table);
            let row = match source {
                KeySource::Generated(key) => {
                    table.insert(values.set(name, key.clone())).await?;
                    row::<M>(&connection, key)
                }
                KeySource::Database | KeySource::Input => {
                    let id = table.insert_get_id(values, name).await?;
                    row::<M>(&connection, id)
                }
            };
            row.first().await?.ok_or_else(|| {
                laravel::Error::msg(format!(
                    "can't read the new `{}` back by its key",
                    M::META.name
                ))
            })
        })
        .await
}

/// Writes `values`, one per column of `columns`, and `updated_at` to `model`'s row, by key, and
/// replaces `model` with the row read back once the write is committed.
///
/// When `columns` holds the model's primary key, the row is read back by its new key.
pub(crate) async fn update<M: Model>(
    model: &mut M,
    columns: &CompositeKey,
    values: &[Value<'static>],
) -> laravel::Result<()> {
    let written = match M::META.updated_at {
        Some(stamp) => Values::new().set(stamp.name, laravel::now().timestamp()),
        None => Values::new(),
    };
    write(model, columns, values, written).await
}

/// [`update`] that leaves `updated_at` as it is, for a row that its factory has just created: a
/// factory may set the column itself.
pub(crate) async fn fill<M: Model>(
    model: &mut M,
    columns: &CompositeKey,
    values: &[Value<'static>],
) -> laravel::Result<()> {
    write(model, columns, values, Values::new()).await
}

async fn write<M: Model>(
    model: &mut M,
    columns: &CompositeKey,
    values: &[Value<'static>],
    mut written: Values,
) -> laravel::Result<()> {
    let key = M::META.key.get(model).clone();
    let mut new_key = None;
    for (column, value) in columns.columns().iter().zip(values) {
        if column == M::META.key.name() {
            new_key = Some(value.clone());
        }
        written = written.set(column, value.clone());
    }
    let connection = connection::<M>()?;
    *model = connection
        .transaction(async |_| {
            let affected = row::<M>(&connection, key.clone()).update(written).await?;
            // No row matched: it's gone, and reading back by a new key could find another row. MySQL
            // also counts no row when the values didn't change, so that row still exists by its key.
            if affected == 0
                && row::<M>(&connection, key.clone())
                    .first::<M>()
                    .await?
                    .is_none()
            {
                return Err(laravel::Error::msg(format!(
                    "the `{}` row is gone",
                    M::META.name
                )));
            }
            let fresh = match new_key {
                Some(new_key) => row::<M>(&connection, new_key),
                None => row::<M>(&connection, key),
            };
            fresh.first().await?.ok_or_else(|| {
                laravel::Error::msg(format!("can't read the `{}` back by its key", M::META.name))
            })
        })
        .await?;
    Ok(())
}
