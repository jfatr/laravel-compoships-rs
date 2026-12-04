//! Writes of a model's key columns, by column name.
//!
//! laravel-rust's create and update builders set columns through typed setters only, and the
//! builder that takes a column by name is `#[doc(hidden)]`; `Model` has no generic `query()`
//! either. So writes go through the public `Values` API on a query of the model's table: an insert,
//! or an update of the model's row by key, and the row is read back as a model (`M: FromRow`).

use laravel::db::{self, Builder, Value, Values, col};
use laravel::model::{KeySource, Model, ModelKey};

use crate::support::composite::CompositeKey;
use crate::support::key::KeyTuple;

/// A query of model `M`'s table on the model's connection, without the model.
pub(crate) fn table<M: Model>() -> laravel::Result<Builder> {
    Ok(match M::META.connection {
        Some(connection) => db::connection(connection)?.table(M::META.table),
        None => db::table(M::META.table),
    })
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
fn row<M: Model>(key: impl db::IntoExpr) -> laravel::Result<Builder> {
    let column = format!("{}.{}", M::META.table, M::META.key.name());
    Ok(table::<M>()?
        .use_write_connection()
        .filter(col(column).eq(key)))
}

/// Inserts `values` into model `M`'s table, with a key when the model generates one, and reads the
/// new row back.
pub(crate) async fn insert<M: Model>(values: Values) -> laravel::Result<M> {
    let key = M::META.key.name();
    let table = table::<M>()?;
    let created: Option<M> = match M::Key::source() {
        KeySource::Database => {
            let id = table.insert_get_id(values, key).await?;
            row::<M>(id)?.first().await?
        }
        KeySource::Generated(generated) => {
            table.insert(values.set(key, generated.clone())).await?;
            row::<M>(generated)?.first().await?
        }
        KeySource::Input => {
            return Err(laravel::Error::msg(format!(
                "`{}` takes its key from the create, so create it with its own `create` and then \
                 `save` it through the relation",
                M::META.name
            )));
        }
    };
    created.ok_or_else(|| {
        laravel::Error::msg(format!(
            "can't read the new `{}` back by its key",
            M::META.name
        ))
    })
}

/// Writes `values`, one per column of `columns`, and `updated_at` to `model`'s row, by key, and
/// replaces `model` with the row read back.
///
/// When `columns` holds the model's primary key, the row is read back by its new key.
pub(crate) async fn update<M: Model>(
    model: &mut M,
    columns: &CompositeKey,
    values: &[Value<'static>],
) -> laravel::Result<()> {
    let key = M::META.key.get(model).clone();
    let mut written = Values::new();
    let mut new_key = None;
    for (column, value) in columns.columns().iter().zip(values) {
        if column == M::META.key.name() {
            new_key = Some(value.clone());
        }
        written = written.set(column, value.clone());
    }
    if let Some(stamp) = M::META.updated_at {
        written = written.set(stamp.name, laravel::now().timestamp());
    }
    let affected = row::<M>(key.clone())?.update(written).await?;
    // No row matched: it's gone, and reading back by a new key could find another row. MySQL also
    // counts no row when the values didn't change, so that row still exists by its key.
    if affected == 0 && row::<M>(key.clone())?.first::<M>().await?.is_none() {
        return Err(laravel::Error::msg(format!(
            "the `{}` row is gone",
            M::META.name
        )));
    }
    let fresh: Option<M> = match new_key {
        Some(new_key) => row::<M>(new_key)?.first().await?,
        None => row::<M>(key)?.first().await?,
    };
    *model = fresh.ok_or_else(|| {
        laravel::Error::msg(format!("can't read the `{}` back by its key", M::META.name))
    })?;
    Ok(())
}
