//! The values of a composite key: one [`KeyPart`] per column, gathered in a [`KeyTuple`].
//!
//! A key column's Rust type is only known as a [`Value`], and the parent's and the related model's
//! columns may have different types (an `i32` and an `i64`, a `u64` and an `i64`), so each value is
//! read into a [`KeyPart`] that compares integers of any width and sign, texts, UUIDs and ULIDs.
//! That comparison groups the rows a query returned; the query itself compares the columns with
//! their own database types.

use std::hash::{Hash, Hasher};

use laravel::db::Value;

/// One column's value of a composite key, comparable across integer widths and signs.
///
/// Texts, UUIDs and ULIDs compare by their text when rows are grouped by key in Rust. The database
/// still compares the columns' own types: on PostgreSQL a `uuid` column doesn't match a `text`
/// column (`operator does not exist: uuid = text`), so relate a UUID column to a UUID column.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeyPart {
    /// An integer of any width and sign.
    Integer(i128),
    /// A text, or the text of a UUID or a ULID. A ULID's text is lowercase, as laravel-rust binds
    /// and stores it, so it matches a string column that holds the same ULID.
    Text(String),
}

impl KeyPart {
    /// The key part that `value` holds, or `None` for SQL NULL.
    ///
    /// # Errors
    ///
    /// Returns an error for a type that can't be part of a key, such as a float, a date or JSON.
    /// `column` names the column in the message.
    pub fn from_value(value: &Value<'_>, column: &str) -> laravel::Result<Option<Self>> {
        Ok(match value {
            Value::SmallInteger(value) => value.map(|value| Self::Integer(value.into())),
            Value::Integer(value) => value.map(|value| Self::Integer(value.into())),
            Value::BigInteger(value) => value.map(|value| Self::Integer(value.into())),
            Value::UnsignedInteger(value) => value.map(|value| Self::Integer(value.into())),
            Value::Text(value) => value.as_ref().map(|value| Self::Text(value.to_string())),
            Value::Uuid(value) => value.map(|value| Self::Text(value.to_string())),
            Value::Ulid(value) => value.map(|value| Self::Text(value.to_string())),
            _ => {
                return Err(laravel::Error::msg(format!(
                    "the key column `{column}` must be an integer, a string, a UUID or a ULID"
                )));
            }
        })
    }
}

/// The values of a composite key, one per column, in the key's column order.
///
/// Two tuples are equal when their [parts](Self::parts) are: a NULL part equals a NULL part, as
/// compoships' eager loading matches them. The [values](Self::values) keep each column's original
/// type, so a query binds a UUID as a UUID on PostgreSQL.
#[derive(Clone, Debug)]
pub struct KeyTuple {
    parts: Vec<Option<KeyPart>>,
    values: Vec<Value<'static>>,
}

impl KeyTuple {
    /// The tuple of `values`, which name the columns of `columns` in order.
    ///
    /// # Errors
    ///
    /// Returns an error when there isn't one value per column, or a value can't be part of a key
    /// ([`KeyPart::from_value`]).
    pub fn new(values: Vec<Value<'static>>, columns: &[String]) -> laravel::Result<Self> {
        if values.len() != columns.len() {
            return Err(laravel::Error::msg(format!(
                "a key of {} columns ({}) takes {} values, got {}",
                columns.len(),
                columns.join(", "),
                columns.len(),
                values.len(),
            )));
        }
        let parts = values
            .iter()
            .zip(columns)
            .map(|(value, column)| KeyPart::from_value(value, column))
            .collect::<laravel::Result<_>>()?;
        Ok(Self { parts, values })
    }

    /// Each column's part, `None` for NULL.
    #[must_use]
    pub fn parts(&self) -> &[Option<KeyPart>] {
        &self.parts
    }

    /// Each column's value, with its original type.
    #[must_use]
    pub fn values(&self) -> &[Value<'static>] {
        &self.values
    }

    /// Whether every part is NULL. compoships relates no row to such a key: "relationships with
    /// only null values are not currently possible".
    #[must_use]
    pub fn is_null(&self) -> bool {
        self.parts.iter().all(Option::is_none)
    }

    /// Whether at least one part is NULL.
    #[must_use]
    pub fn has_null(&self) -> bool {
        self.parts.iter().any(Option::is_none)
    }
}

impl PartialEq for KeyTuple {
    fn eq(&self, other: &Self) -> bool {
        self.parts == other.parts
    }
}

impl Eq for KeyTuple {}

impl Hash for KeyTuple {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.parts.hash(state);
    }
}

/// SQL NULL of the same type as `value`, so PostgreSQL accepts it for the value's column.
pub(crate) fn null_like(value: &Value<'_>) -> Value<'static> {
    match value {
        Value::Boolean(_) => Value::Boolean(None),
        Value::SmallInteger(_) => Value::SmallInteger(None),
        Value::Integer(_) => Value::Integer(None),
        Value::UnsignedInteger(_) => Value::UnsignedInteger(None),
        Value::Text(_) => Value::Text(None),
        Value::Uuid(_) => Value::Uuid(None),
        Value::Ulid(_) => Value::Ulid(None),
        _ => Value::BigInteger(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columns() -> Vec<String> {
        vec!["a".into(), "b".into()]
    }

    #[test]
    fn integers_compare_across_widths() {
        let narrow =
            KeyTuple::new(vec![Value::Integer(Some(1)), Value::Text(None)], &columns()).unwrap();
        let wide = KeyTuple::new(
            vec![Value::BigInteger(Some(1)), Value::Text(None)],
            &columns(),
        )
        .unwrap();
        assert_eq!(narrow, wide);
        assert!(narrow.has_null());
        assert!(!narrow.is_null());
    }

    #[test]
    fn a_tuple_takes_one_value_per_column() {
        for values in [
            vec![Value::Integer(Some(1))],
            vec![
                Value::Integer(Some(1)),
                Value::Integer(Some(2)),
                Value::Integer(Some(3)),
            ],
        ] {
            let count = values.len();
            let error = KeyTuple::new(values, &columns()).unwrap_err();
            assert!(
                error.to_string().contains(&format!("got {count}")),
                "{error}"
            );
        }
    }

    #[test]
    fn floats_are_not_keys() {
        let error = KeyTuple::new(
            vec![Value::Double(Some(1.0)), Value::Integer(Some(1))],
            &columns(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("`a`"), "{error}");
    }

    #[test]
    fn distinct_keys_borrow_the_first_binding_and_skip_missing_slots() {
        let tuple = |value| KeyTuple::new(vec![value, Value::Text(None)], &columns()).unwrap();
        let keys = [
            Some(tuple(Value::Integer(Some(2)))),
            None,
            Some(tuple(Value::BigInteger(Some(1)))),
            Some(tuple(Value::BigInteger(Some(2)))),
        ];
        let distinct = crate::support::distinct_keys(&keys);
        assert_eq!(distinct.len(), 2);
        assert!(std::ptr::eq(distinct[0], keys[0].as_ref().unwrap()));
        assert!(std::ptr::eq(distinct[1], keys[2].as_ref().unwrap()));
    }

    #[test]
    fn all_null() {
        let tuple =
            KeyTuple::new(vec![Value::Integer(None), Value::Text(None)], &columns()).unwrap();
        assert!(tuple.is_null());
    }
}
