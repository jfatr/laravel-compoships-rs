//! Every scenario on in-memory SQLite, and the relations' definitions.

#![allow(missing_docs)]

mod common;

use common::*;
use laravel::db::Value;
use laravel_compoships::{CompositeKey, IntoCompositeKey, KeyTuple, belongs_to, has_many};

scenario_tests!(app = sqlite);

#[test]
fn key_names() {
    let relation = Allocation::tracking_tasks();
    assert_eq!(
        relation.foreign_key().columns(),
        ["booking_id", "vehicle_id"]
    );
    assert_eq!(relation.local_key().columns(), ["booking_id", "vehicle_id"]);

    let relation = Allocation::user();
    assert_eq!(relation.foreign_key().columns(), ["user_id", "booking_id"]);
    assert_eq!(relation.owner_key().columns(), ["id", "booking_id"]);
    assert_eq!(
        relation.qualified_foreign_key(),
        ["allocations.user_id", "allocations.booking_id"]
    );
    assert_eq!(
        relation.qualified_owner_key_name(),
        ["users.id", "users.booking_id"]
    );
}

#[test]
fn keys_convert_from_columns() {
    let expected = CompositeKey::new(["team_id", "category_id"]);
    assert_eq!(["team_id", "category_id"].into_composite_key(), expected);
    assert_eq!(
        vec!["team_id".to_owned(), "category_id".to_owned()].into_composite_key(),
        expected
    );
    assert_eq!(
        (&["tasks.team_id", "tasks.category_id"][..]).into_composite_key(),
        expected
    );
    assert_eq!("id".into_composite_key().columns(), ["id"]);
}

#[test]
fn relations_debug_their_models_and_keys() {
    let relation =
        has_many::<Allocation, TrackingTask>(TrackingTask::query, ["booking_id"], ["booking_id"]);
    let debug = format!("{relation:?}");
    assert!(
        debug.contains("HasMany") && debug.contains("TrackingTask"),
        "{debug}"
    );

    let relation =
        belongs_to::<TrackingTask, Allocation>(Allocation::query, ["booking_id"], ["booking_id"]);
    assert!(format!("{relation:?}").contains("BelongsTo"));
}

/// `equals`, `is_in_tuples` and `is_in` refuse a tuple without one value per column, instead of
/// dropping the key columns it leaves out, which would match every row of the columns it holds.
#[test]
fn tuple_arity_is_checked() {
    let key = CompositeKey::new(["booking_id", "vehicle_id"]);
    let short =
        KeyTuple::new(vec![Value::BigInteger(Some(1))], &["booking_id".to_owned()]).unwrap();

    let error = key.equals("allocations", &short).unwrap_err();
    assert!(error.to_string().contains("got 1"), "{error}");
    let error = key
        .is_in_tuples("allocations", std::slice::from_ref(&short))
        .unwrap_err();
    assert!(error.to_string().contains("got 1"), "{error}");
    let error = key.is_in("allocations", [[1_i64]]).unwrap_err();
    assert!(error.to_string().contains("got 1"), "{error}");
}

/// The writes' futures are `Send`, as a request handler or a queued job needs. Only compiled.
#[allow(dead_code)]
fn writes_are_send(parent: &Allocation, child: &mut TrackingTask, note: &mut Note) {
    fn send(_: impl Send) {}
    send(Allocation::tracking_tasks().create(parent, |values| values));
    send(Allocation::notes().save(parent, note));
    send(Allocation::tracking_tasks().save_many(parent, std::slice::from_mut(child)));
    send(TrackingTask::allocation().associate(child, parent));
    send(TrackingTask::allocation().dissociate(child));
}
