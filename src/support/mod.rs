//! The composite-key primitives that the relations share: key columns, key values, the conditions
//! built on them, and the correlated subqueries of `has`/`whereHas`.
//!
//! They live in one module so another port (has-many-deep, belongs-to-through, power-joins) can
//! reuse them, or a later crate can take them over. [`CompositeKey`], [`KeyTuple`] and [`KeyPart`]
//! are public; the rest is internal.

mod composite;
mod key;
pub(crate) mod model;

use std::collections::HashSet;

use laravel::db::{self, Builder, Condition, Expr, IntoExpr, col};
use laravel::model::Model;

pub use self::composite::{CompositeKey, IntoCompositeKey};
pub(crate) use self::composite::{never, same_arity};
pub(crate) use self::key::null_like;
pub use self::key::{KeyPart, KeyTuple};

/// Borrow the first occurrence of each key in input order, as the framework's
/// relationship loader does. Keep the original tuple for typed bindings.
pub(crate) fn distinct_keys(keys: &[Option<KeyTuple>]) -> Vec<&KeyTuple> {
    let mut seen = HashSet::new();
    keys.iter()
        .flatten()
        .filter(|key| seen.insert(*key))
        .collect()
}

/// The alias of the derived table that a self-relation's subquery reads, so the related query's
/// table doesn't hide the parent's.
const DERIVED: &str = "laravel_reserved_0";

/// The column alias of the `index`th key column in that derived table.
fn alias(index: usize) -> String {
    format!("laravel_compoships_{index}")
}

/// `query`, the related query, restricted to the rows whose `related` columns equal the `parent`
/// columns of the outer query's `parent_table`, as an untyped query to select from, and a column of
/// it that is never NULL, to count.
///
/// When the related model reads the parent's table too, as in a relation of a task to its sub-tasks,
/// the related query runs as a derived table, as compoships' `getRelationExistenceQueryForSelfRelation`
/// aliases it.
fn correlated<N: Model>(
    query: Builder<N>,
    related: &CompositeKey,
    parent_table: &str,
    parent: &CompositeKey,
) -> laravel::Result<(Builder, String)> {
    same_arity(related, parent)?;
    if N::META.table != parent_table {
        let condition = related.join_on(N::META.table, parent, parent_table)?;
        let key = format!("{}.{}", N::META.table, N::META.key.name());
        return Ok((query.filter(condition).select_column(col(&key)), key));
    }

    let columns = related.qualified(N::META.table);
    let selections: Vec<_> = columns
        .iter()
        .enumerate()
        .map(|(index, column)| col(column).alias(alias(index)))
        .collect();
    let keys = query.select_column(col(&columns[0])).select(selections);
    let condition = db::all(
        parent
            .qualified(parent_table)
            .into_iter()
            .enumerate()
            .map(|(index, column)| col(format!("{DERIVED}.{}", alias(index))).eq(col(column))),
    );
    // The first key column equals a parent's column, so it isn't NULL in a matching row.
    let counted = format!("{DERIVED}.{}", alias(0));
    Ok((db::table(db::sub(keys, DERIVED)).filter(condition), counted))
}

/// The condition that a row of `parent_table` has a related row in `query`, as a correlated
/// `exists` subquery: compoships' `has` and `whereHas`.
pub(crate) fn exists<N: Model>(
    query: Builder<N>,
    related: &CompositeKey,
    parent_table: &str,
    parent: &CompositeKey,
) -> laravel::Result<Condition> {
    Ok(db::exists(
        correlated(query, related, parent_table, parent)?.0,
    ))
}

/// The number of related rows in `query` of a row of `parent_table`, as a correlated subquery:
/// compoships' `has('relation', '>=', 2)` and `withCount`.
pub(crate) fn count<N: Model>(
    query: Builder<N>,
    related: &CompositeKey,
    parent_table: &str,
    parent: &CompositeKey,
) -> laravel::Result<Expr> {
    let (rows, counted) = correlated(query, related, parent_table, parent)?;
    // An ordering from `constrain` means nothing to a count, and PostgreSQL rejects it next to an
    // aggregate without `group by`.
    Ok(rows
        .unordered()
        .select([col(counted).count().alias("aggregate")])
        .into_expr())
}
