//! The columns of a composite key, and the conditions built on them.

use laravel::db::{self, Condition, Value, col};
use laravel::model::{Field, Model};

use crate::support::key::KeyTuple;

/// The most values that one query binds for a list of key tuples, as laravel-rust's own eager loads
/// bind at most 1000 keys. More tuples run several queries.
pub(crate) const CHUNK: usize = 1000;

/// The columns of a key, one or more, in order: compoships' array of columns (`['team_id',
/// 'category_id']`) where Eloquent takes one column.
///
/// A column may be qualified (`tasks.team_id`): as in compoships, only the part after the last dot
/// counts, and the relation qualifies it with its own table.
///
/// Another crate can take a `CompositeKey` wherever it takes a key, as has-many-deep takes
/// compoships' arrays for composite keys.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CompositeKey {
    columns: Vec<String>,
}

impl CompositeKey {
    /// The key of `columns`, in order.
    pub fn new<C: AsRef<str>>(columns: impl IntoIterator<Item = C>) -> Self {
        let columns = columns
            .into_iter()
            .map(|column| {
                let column = column.as_ref();
                column.rsplit('.').next().unwrap_or(column).to_owned()
            })
            .collect();
        Self { columns }
    }

    /// The key's column names, unqualified.
    #[must_use]
    pub fn columns(&self) -> &[String] {
        &self.columns
    }

    /// How many columns the key has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.columns.len()
    }

    /// Whether the key has no column, which no relation accepts.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }

    /// Whether the key has more than one column.
    #[must_use]
    pub fn is_composite(&self) -> bool {
        self.columns.len() > 1
    }

    /// The columns qualified with `table`, such as `tasks.team_id`.
    #[must_use]
    pub fn qualified(&self, table: &str) -> Vec<String> {
        self.columns
            .iter()
            .map(|column| format!("{table}.{column}"))
            .collect()
    }

    /// Checks that model `M` has every column of the key.
    ///
    /// # Errors
    ///
    /// Returns an error naming the first column `M` doesn't have, or when the key has no column.
    pub fn check<M: Model>(&self) -> laravel::Result<()> {
        if self.is_empty() {
            return Err(laravel::Error::msg(format!(
                "a key of `{}` needs at least one column",
                M::META.name
            )));
        }
        for column in &self.columns {
            field::<M>(column)?;
        }
        Ok(())
    }

    /// The values of the key's columns in `model`.
    ///
    /// # Errors
    ///
    /// Returns an error when `M` has no column of the key, or a column's type can't be part of a
    /// key ([`KeyPart::from_value`](crate::KeyPart::from_value)).
    pub fn tuple_of<M: Model>(&self, model: &M) -> laravel::Result<KeyTuple> {
        let values = self
            .columns
            .iter()
            .map(|column| Ok((field::<M>(column)?.value)(model).into_owned()))
            .collect::<laravel::Result<_>>()?;
        KeyTuple::new(values, &self.columns)
    }

    /// The condition that the key's columns of `table` hold `tuple`: `column = ?` for each value,
    /// and `column is null` for a NULL, as Eloquent's `where($column, null)`.
    ///
    /// # Errors
    ///
    /// Returns an error when `tuple` doesn't have one value per column of the key.
    pub fn equals(&self, table: &str, tuple: &KeyTuple) -> laravel::Result<Condition> {
        self.check_tuple(tuple)?;
        Ok(db::all(
            self.qualified(table)
                .into_iter()
                .zip(tuple.parts().iter().zip(tuple.values()))
                .map(|(column, (part, value))| match part {
                    Some(_) => col(column).eq(value.clone()),
                    None => col(column).is_null(),
                }),
        ))
    }

    /// The condition that the key's columns of `table` hold one of `tuples`, as compoships'
    /// `whereIn(['team_id', 'category_id'], [[1, 2], [1, 3]])`.
    ///
    /// Each tuple gives one value per column, in order. An empty list matches no row. A key of one
    /// column gives `column in (?, ...)`, as Eloquent's `whereIn`, with `or column is null` when a
    /// tuple is NULL. A key of several columns gives a disjunction of conjunctions,
    /// `(a = ? and b = ?) or (...)`, which every database runs and which compares a NULL value with
    /// `is null`, as compoships does when a tuple holds NULL.
    ///
    /// # Errors
    ///
    /// Returns an error when a tuple doesn't have one value per column, as compoships'
    /// `InvalidUsageException`, or holds a value that can't be part of a key.
    pub fn is_in<T, V>(&self, table: &str, tuples: T) -> laravel::Result<Condition>
    where
        T: IntoIterator<Item: IntoIterator<Item = V>>,
        V: Into<Value<'static>>,
    {
        let tuples = tuples
            .into_iter()
            .map(|tuple| KeyTuple::new(tuple.into_iter().map(Into::into).collect(), &self.columns))
            .collect::<laravel::Result<Vec<_>>>()?;
        self.is_in_tuples(table, &tuples)
    }

    /// [`is_in`](Self::is_in) for tuples already read, such as a model's
    /// [`tuple_of`](Self::tuple_of). An empty list matches no row.
    ///
    /// # Errors
    ///
    /// Returns an error when a tuple doesn't have one value per column of the key.
    pub fn is_in_tuples(&self, table: &str, tuples: &[KeyTuple]) -> laravel::Result<Condition> {
        self.tuple_condition(table, tuples.iter())
    }

    /// Keep a slot for each input model, including those without a usable key.
    pub(crate) fn eager_keys<M: Model>(
        &self,
        models: &[M],
    ) -> laravel::Result<Vec<Option<KeyTuple>>> {
        models
            .iter()
            .map(|model| {
                let key = self.tuple_of(model)?;
                Ok((!key.is_null()).then_some(key))
            })
            .collect()
    }

    /// Accept both contiguous tuples and distinct references into the input keys.
    pub(crate) fn tuple_condition<'a>(
        &self,
        table: &str,
        tuples: impl ExactSizeIterator<Item = &'a KeyTuple> + Clone,
    ) -> laravel::Result<Condition> {
        for tuple in tuples.clone() {
            self.check_tuple(tuple)?;
        }
        if tuples.len() == 0 {
            return Ok(never());
        }
        if let [column] = self.qualified(table).as_slice() {
            // One column: `in (...)` rather than a chain of `or`, which SQLite parses into a tree as
            // deep as the chain and refuses past 1000 terms.
            let values: Vec<Value<'static>> = tuples
                .clone()
                .filter(|tuple| !tuple.is_null())
                .map(|tuple| tuple.values()[0].clone())
                .collect();
            let null = tuples.clone().any(KeyTuple::is_null);
            return Ok(match (values.is_empty(), null) {
                (true, _) => col(column).is_null(),
                (false, false) => col(column).is_in(values),
                (false, true) => db::any([col(column).is_in(values), col(column).is_null()]),
            });
        }
        tuples
            .map(|tuple| self.equals(table, tuple))
            .collect::<laravel::Result<Vec<_>>>()
            .map(db::any)
    }

    /// Checks that `tuple` has one value per column of the key.
    fn check_tuple(&self, tuple: &KeyTuple) -> laravel::Result<()> {
        if tuple.parts().len() == self.len() {
            return Ok(());
        }
        Err(laravel::Error::msg(format!(
            "the key ({}) takes tuples of {} values, got {}",
            self.columns.join(", "),
            self.len(),
            tuple.parts().len(),
        )))
    }

    /// The condition that the key's columns of `table` equal `other`'s columns of `other_table`,
    /// pair by pair, as compoships' `whereColumn` with two arrays. A NULL on either side matches
    /// nothing, as SQL's `=`.
    ///
    /// # Errors
    ///
    /// Returns an error when the keys have a different number of columns.
    pub fn join_on(
        &self,
        table: &str,
        other: &Self,
        other_table: &str,
    ) -> laravel::Result<Condition> {
        same_arity(self, other)?;
        Ok(db::all(
            self.qualified(table)
                .into_iter()
                .zip(other.qualified(other_table))
                .map(|(left, right)| col(left).eq(col(right))),
        ))
    }

    /// The tuples per query that keep a query under [`CHUNK`] bound values.
    pub(crate) fn chunk(&self) -> usize {
        (CHUNK / self.len().max(1)).max(1)
    }
}

/// Converts a column, or a list of columns, into a [`CompositeKey`]: compoships takes a string for
/// one column and an array for several.
pub trait IntoCompositeKey {
    /// The key.
    fn into_composite_key(self) -> CompositeKey;
}

impl IntoCompositeKey for CompositeKey {
    fn into_composite_key(self) -> CompositeKey {
        self
    }
}

impl IntoCompositeKey for &CompositeKey {
    fn into_composite_key(self) -> CompositeKey {
        self.clone()
    }
}

impl IntoCompositeKey for &str {
    fn into_composite_key(self) -> CompositeKey {
        CompositeKey::new([self])
    }
}

impl IntoCompositeKey for String {
    fn into_composite_key(self) -> CompositeKey {
        CompositeKey::new([self])
    }
}

impl<C: AsRef<str>, const LENGTH: usize> IntoCompositeKey for [C; LENGTH] {
    fn into_composite_key(self) -> CompositeKey {
        CompositeKey::new(self)
    }
}

impl<C: AsRef<str>> IntoCompositeKey for Vec<C> {
    fn into_composite_key(self) -> CompositeKey {
        CompositeKey::new(self)
    }
}

impl<C: AsRef<str>> IntoCompositeKey for &[C] {
    fn into_composite_key(self) -> CompositeKey {
        CompositeKey::new(self)
    }
}

/// The field of model `M` for `column`.
pub(crate) fn field<M: Model>(column: &str) -> laravel::Result<&'static Field<M>> {
    M::META
        .columns
        .iter()
        .find(|field| field.name == column)
        .ok_or_else(|| laravel::Error::msg(format!("`{}` has no column `{column}`", M::META.name)))
}

/// Checks that `left` and `right` pair their columns one to one.
pub(crate) fn same_arity(left: &CompositeKey, right: &CompositeKey) -> laravel::Result<()> {
    if left.len() == right.len() {
        return Ok(());
    }
    Err(laravel::Error::msg(format!(
        "the keys ({}) and ({}) have a different number of columns",
        left.columns.join(", "),
        right.columns.join(", "),
    )))
}

/// A condition that no row meets.
pub(crate) fn never() -> Condition {
    db::expr(1).eq(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qualified_columns_lose_their_table() {
        let key = ["tasks.team_id", "category_id"].into_composite_key();
        assert_eq!(key.columns(), ["team_id", "category_id"]);
        assert_eq!(key.qualified("t"), ["t.team_id", "t.category_id"]);
        assert!(key.is_composite());
        assert!(!"id".into_composite_key().is_composite());
    }

    #[test]
    fn arity_is_checked() {
        let key = CompositeKey::new(["a", "b"]);
        assert!(key.join_on("x", &CompositeKey::new(["a"]), "y").is_err());
        let error = key.is_in("x", [vec![1_i64]]).unwrap_err();
        assert!(error.to_string().contains("2 values"), "{error}");
    }

    #[test]
    fn chunks_keep_under_the_limit() {
        assert_eq!(CompositeKey::new(["a", "b", "c"]).chunk(), 333);
        assert_eq!(CompositeKey::new(["a"]).chunk(), 1000);
    }
}
