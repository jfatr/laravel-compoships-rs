//! Every scenario on in-memory SQLite, and the relations' definitions.

#![allow(missing_docs)]

mod common;

use common::*;
use laravel_compoships::{CompositeKey, IntoCompositeKey, belongs_to, has_many};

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
