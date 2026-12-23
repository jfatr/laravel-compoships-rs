//! The scenarios of the PHP package's tests (`ComposhipsTest`, `HasManyTest`, `BelongsToTest`),
//! and the cases its README states, each an `async fn` that runs on the current application.

use laravel::ai;
use laravel::db::{self, Values, Vector};
use laravel::model::update;
use laravel::str::Ulid;
use laravel::time::Timestamp;
use laravel_compoships::{CompositeKey, has_many};

use super::*;

/// `Allocation::trackingTasks` matches both columns.
pub async fn lazy_loading_has_many() -> laravel::Result<()> {
    let tasks = Allocation::tracking_tasks()
        .get(&allocation(1).await?)
        .await?;
    assert_eq!(tasks.ids(), [1, 2]);

    let tasks = Allocation::tracking_tasks()
        .get(&allocation(2).await?)
        .await?;
    assert_eq!(tasks.ids(), [3]);

    let tasks = Allocation::tracking_tasks()
        .get(&allocation(6).await?)
        .await?;
    assert!(tasks.is_empty());
    Ok(())
}

/// A NULL part matches a NULL column, as compoships' `where($column, null)`: allocation 3 is
/// `(2, NULL)` and gets task 4, `(2, NULL)`, but not task 6, `(2, 10)`.
pub async fn lazy_loading_with_null_part() -> laravel::Result<()> {
    let tasks = Allocation::tracking_tasks()
        .get(&allocation(3).await?)
        .await?;
    assert_eq!(tasks.ids(), [4]);
    Ok(())
}

/// `testARelationshipWithOnlyNullValuesIsNotSupported`: an all-NULL key relates nothing, although
/// task 5 is `(NULL, NULL)` too.
pub async fn lazy_loading_with_only_nulls() -> laravel::Result<()> {
    let empty = allocation(4).await?;
    assert!(Allocation::tracking_tasks().get(&empty).await?.is_empty());
    assert!(Allocation::tracking_task().get(&empty).await?.is_none());
    assert_eq!(
        Allocation::tracking_tasks().query(&empty)?.count().await?,
        0
    );
    Ok(())
}

/// `test_Compoships_eagerLoading_using_prefixed_field`: a qualified column counts by its name.
pub async fn lazy_loading_with_prefixed_field() -> laravel::Result<()> {
    let relation = Allocation::tracking_tasks_with_prefixed_field();
    assert_eq!(
        relation.foreign_key().columns(),
        ["booking_id", "vehicle_id"]
    );
    assert_eq!(
        relation.qualified_foreign_key_name(),
        ["tracking_tasks.booking_id", "tracking_tasks.vehicle_id"]
    );
    assert_eq!(
        relation.qualified_parent_key_name(),
        ["allocations.booking_id", "allocations.vehicle_id"]
    );
    assert_eq!(relation.get(&allocation(1).await?).await?.ids(), [1, 2]);
    let loaded = relation.eager_load(&allocations().await?).await?;
    assert_eq!(loaded[0].ids(), [1, 2]);
    Ok(())
}

/// The relation's query takes more clauses, as the PHP relation method does.
pub async fn lazy_query_takes_clauses() -> laravel::Result<()> {
    let first = allocation(1).await?;
    let labels: Vec<_> = Allocation::tracking_tasks()
        .query(&first)?
        .filter(TrackingTask::label.eq("b"))
        .get()
        .await?;
    assert_eq!(labels.ids(), [2]);
    Ok(())
}

/// `test_Compoships_eagerLoading`: one query loads every allocation's tasks. Allocations 1 and 5
/// share a key and both get tasks 1 and 2.
pub async fn eager_loading_has_many() -> laravel::Result<()> {
    let parents = allocations().await?;
    let queries = record_queries();
    let loaded = Allocation::tracking_tasks().eager_load(&parents).await?;
    let recorded = take(&queries);
    assert_eq!(recorded.len(), 1, "{recorded:#?}");

    let ids: Vec<Vec<i64>> = loaded.iter().map(Ids::ids).collect();
    assert_eq!(
        ids,
        [vec![1, 2], vec![3], vec![4], vec![], vec![1, 2], vec![]]
    );

    // No parent with a key: no query.
    let none = Allocation::tracking_tasks()
        .eager_load(&parents[3..4])
        .await?;
    assert_eq!(none.len(), 1);
    assert!(none[0].is_empty());
    assert_eq!(take(&queries), Vec::<String>::new());
    Ok(())
}

/// `with(['relation' => fn ($query) => ...])`.
pub async fn eager_loading_with_clauses() -> laravel::Result<()> {
    let parents = allocations().await?;
    let loaded = Allocation::tracking_tasks()
        .eager_load_with(&parents, |query| query.filter(TrackingTask::label.ne("a")))
        .await?;
    let ids: Vec<Vec<i64>> = loaded.iter().map(Ids::ids).collect();
    assert_eq!(ids, [vec![2], vec![3], vec![4], vec![], vec![2], vec![]]);
    Ok(())
}

/// A query binds at most 1000 values: 600 two-column keys take two queries.
pub async fn eager_loading_in_chunks() -> laravel::Result<()> {
    let rows: Vec<Values> = (100..700_i64)
        .map(|id| {
            Values::new()
                .set("id", id)
                .set("booking_id", id)
                .set("vehicle_id", id * 10)
        })
        .collect();
    db::table("allocations").insert(rows).await?;
    db::table("tracking_tasks")
        .insert(vec![
            Values::new()
                .set("id", 100)
                .set("booking_id", 100)
                .set("vehicle_id", 1000),
            Values::new()
                .set("id", 101)
                .set("booking_id", 699)
                .set("vehicle_id", 6990),
        ])
        .await?;

    let parents = Allocation::query()
        .filter(Allocation::id.ge(100))
        .order_by(Allocation::id)
        .get()
        .await?;
    let queries = record_queries();
    let loaded = Allocation::tracking_tasks().eager_load(&parents).await?;
    assert_eq!(take(&queries).len(), 2);
    assert_eq!(loaded.len(), 600);
    assert_eq!(loaded[0].ids(), [100]);
    assert_eq!(loaded[599].ids(), [101]);
    assert_eq!(loaded.iter().filter(|tasks| !tasks.is_empty()).count(), 2);
    Ok(())
}

/// `hasOne` reads the first related row, lazily and eagerly.
pub async fn has_one() -> laravel::Result<()> {
    let first = Allocation::tracking_task()
        .get(&allocation(1).await?)
        .await?;
    assert_eq!(first.map(|task| task.id), Some(1));

    let loaded = Allocation::tracking_task()
        .eager_load(&allocations().await?)
        .await?;
    assert_eq!(
        ids_of(&loaded, |task| task.id),
        [Some(1), Some(3), Some(4), None, Some(1), None]
    );
    Ok(())
}

/// A relation on one column, as compoships keeps Eloquent's single-column relations.
pub async fn has_one_on_one_column() -> laravel::Result<()> {
    let relation = Allocation::space();
    assert!(!relation.foreign_key().is_composite());
    let space = relation.get(&allocation(3).await?).await?;
    assert_eq!(space.map(|space| space.id), Some(2));

    let loaded = relation.eager_load(&allocations().await?).await?;
    assert_eq!(
        ids_of(&loaded, |space| space.id),
        [Some(1), Some(1), Some(2), None, Some(1), None]
    );
    Ok(())
}

/// `belongsTo`: a NULL part matches a NULL column; of two rows with the child's key, the lazy load
/// reads the first and the eager load keeps the last, as compoships' dictionary.
pub async fn belongs_to_lazy_and_eager() -> laravel::Result<()> {
    let owner = TrackingTask::allocation().get(&task(1).await?).await?;
    assert_eq!(owner.map(|allocation| allocation.id), Some(1));

    let owner = TrackingTask::allocation().get(&task(4).await?).await?;
    assert_eq!(owner.map(|allocation| allocation.id), Some(3));

    let queries = record_queries();
    let loaded = TrackingTask::allocation()
        .eager_load(&tasks().await?)
        .await?;
    let recorded = take(&queries);
    // The tasks' query, then one query for the allocations.
    assert_eq!(recorded.len(), 2, "{recorded:#?}");
    assert_eq!(
        ids_of(&loaded, |allocation| allocation.id),
        [Some(5), Some(5), Some(2), Some(3), None, None, None]
    );
    Ok(())
}

/// `testBelongsToWithoutForeignKeysResolvesToNothing`: a child whose foreign columns are all NULL
/// belongs to nothing, as a query, an existence check and a count.
pub async fn belongs_to_without_foreign_key() -> laravel::Result<()> {
    let orphan = task(5).await?;
    let relation = TrackingTask::allocation();
    assert!(relation.get(&orphan).await?.is_none());
    assert!(relation.query(&orphan)?.first().await?.is_none());
    assert!(!relation.query(&orphan)?.exists().await?);
    assert_eq!(relation.query(&orphan)?.count().await?, 0);

    let loaded = relation.eager_load(std::slice::from_ref(&orphan)).await?;
    assert!(loaded[0].is_none());
    Ok(())
}

/// `Allocation::user` pairs the allocation's `user_id` with the user's `id`.
pub async fn belongs_to_on_another_key() -> laravel::Result<()> {
    let loaded = Allocation::user().eager_load(&allocations().await?).await?;
    assert_eq!(
        ids_of(&loaded, |user| user.id),
        [Some(1), Some(1), Some(2), None, Some(1), None]
    );
    let users = User::query().order_by(User::id).get().await?;
    let owned = User::allocations().eager_load(&users).await?;
    let ids: Vec<Vec<i64>> = owned.iter().map(Ids::ids).collect();
    assert_eq!(ids, [vec![1, 2, 5], vec![3], vec![]]);
    Ok(())
}

/// `testMixedTypeCompositeKey`: a string column and integer columns of different widths.
pub async fn mixed_type_key() -> laravel::Result<()> {
    let points = PickupPoint::query().order_by(PickupPoint::id).get().await?;
    let loaded = PickupPoint::pickup_times().eager_load(&points).await?;
    let ids: Vec<Vec<i64>> = loaded.iter().map(Ids::ids).collect();
    assert_eq!(ids, [vec![1, 2], vec![], vec![3]]);

    let times = PickupTime::query().order_by(PickupTime::id).get().await?;
    let owners = PickupTime::pickup_point().eager_load(&times).await?;
    assert_eq!(
        ids_of(&owners, |point| point.id),
        [Some(1), Some(1), Some(3), None]
    );

    let created = PickupPoint::pickup_times()
        .create(&points[1], |values| values.set("days", "mon tue"))
        .await?;
    assert_eq!(
        (created.contract_number.as_str(), created.pickup_index),
        ("AAA", 2)
    );
    assert_eq!(
        PickupPoint::pickup_times().get(&points[1]).await?.ids(),
        [created.id]
    );
    Ok(())
}

/// `testHas`, `testWhereHas`, `testWhereHasCallback` and `doesntHave`. The columns compare with
/// `=`, so allocation 3, `(2, NULL)`, has no task by `has`, as in compoships.
pub async fn existence() -> laravel::Result<()> {
    let relation = Allocation::tracking_tasks();
    let with = Allocation::query()
        .filter(relation.exists()?)
        .order_by(Allocation::id)
        .get()
        .await?;
    assert_eq!(with.ids(), [1, 2, 5]);

    let without = Allocation::query()
        .filter(!relation.exists()?)
        .order_by(Allocation::id)
        .get()
        .await?;
    assert_eq!(without.ids(), [3, 4, 6]);

    let with_c = Allocation::query()
        .filter(relation.exists_where(TrackingTask::label.eq("c"))?)
        .get()
        .await?;
    assert_eq!(with_c.ids(), [2]);
    Ok(())
}

/// `testHasForSelfRelation`: a task's sub-tasks are the tasks with its key, itself included.
pub async fn existence_for_self_relation() -> laravel::Result<()> {
    let with = TrackingTask::query()
        .filter(TrackingTask::sub_tasks().exists()?)
        .order_by(TrackingTask::id)
        .get()
        .await?;
    assert_eq!(with.ids(), [1, 2, 3, 6]);

    let crowded = TrackingTask::query()
        .filter(TrackingTask::sub_tasks().count()?.ge(2))
        .order_by(TrackingTask::id)
        .get()
        .await?;
    assert_eq!(crowded.ids(), [1, 2]);

    let loaded = TrackingTask::sub_tasks()
        .eager_load(&tasks().await?)
        .await?;
    assert_eq!(loaded[3].ids(), [4]);
    Ok(())
}

/// `testHasWithBelongsToRelation`.
pub async fn existence_of_belongs_to() -> laravel::Result<()> {
    let with = PickupTime::query()
        .filter(PickupTime::pickup_point().exists()?)
        .order_by(PickupTime::id)
        .get()
        .await?;
    assert_eq!(with.ids(), [1, 2, 3]);

    let without = PickupTime::query()
        .filter(!PickupTime::pickup_point().exists()?)
        .get()
        .await?;
    assert_eq!(without.ids(), [4]);

    let with = TrackingTask::query()
        .filter(TrackingTask::allocation().exists_where(Allocation::user_id.eq(1))?)
        .order_by(TrackingTask::id)
        .get()
        .await?;
    assert_eq!(with.ids(), [1, 2, 3]);
    Ok(())
}

/// `has('relation', '>=', 2)` as a count comparison.
pub async fn counts() -> laravel::Result<()> {
    let busy = Allocation::query()
        .filter(Allocation::tracking_tasks().count()?.ge(2))
        .order_by(Allocation::id)
        .get()
        .await?;
    assert_eq!(busy.ids(), [1, 5]);

    let busy_b = Allocation::query()
        .filter(
            Allocation::tracking_tasks()
                .count_where(TrackingTask::label.eq("b"))?
                .eq(1),
        )
        .order_by(Allocation::id)
        .get()
        .await?;
    assert_eq!(busy_b.ids(), [1, 5]);

    let shared = TrackingTask::query()
        .filter(TrackingTask::allocation().count()?.eq(2))
        .order_by(TrackingTask::id)
        .get()
        .await?;
    assert_eq!(shared.ids(), [1, 2]);
    Ok(())
}

/// `constrain` adds its clauses to lazy loads, eager loads, existence and counts.
pub async fn constraints_apply_everywhere() -> laravel::Result<()> {
    let relation =
        Allocation::tracking_tasks().constrain(|query| query.filter(TrackingTask::label.ne("a")));
    assert_eq!(relation.get(&allocation(1).await?).await?.ids(), [2]);

    let loaded = relation.eager_load(&allocations().await?).await?;
    assert_eq!(loaded[0].ids(), [2]);

    // The relation orders its rows; a count drops the ordering, which PostgreSQL rejects next to
    // an aggregate.
    let queries = record_queries();
    let with = Allocation::query()
        .filter(relation.count()?.ge(2))
        .get()
        .await?;
    assert!(with.is_empty());
    let recorded = take(&queries);
    assert!(!recorded[0].contains("order by"), "{recorded:#?}");

    let only_a =
        Allocation::tracking_tasks().constrain(|query| query.filter(TrackingTask::label.eq("a")));
    let with = Allocation::query()
        .filter(only_a.exists()?)
        .order_by(Allocation::id)
        .get()
        .await?;
    assert_eq!(with.ids(), [1, 5]);
    Ok(())
}

/// `testCreate`: the parent's key replaces a value the create sets for a foreign column, and the
/// timestamps are set.
pub async fn create_through_relation() -> laravel::Result<()> {
    let parent = allocation(2).await?;
    let created = Allocation::tracking_tasks()
        .create(&parent, |values| {
            values.set("label", "new").set("vehicle_id", 99)
        })
        .await?;
    assert_eq!(
        (
            created.booking_id,
            created.vehicle_id,
            created.label.as_deref()
        ),
        (Some(1), Some(11), Some("new"))
    );
    assert!(created.created_at.is_some() && created.updated_at.is_some());
    assert_eq!(
        Allocation::tracking_tasks().get(&parent).await?.ids(),
        [3, created.id]
    );
    Ok(())
}

/// `testSaveWithANullValue`: a NULL part is written as NULL and the new row relates back.
pub async fn create_with_null_part() -> laravel::Result<()> {
    let parent = allocation(3).await?;
    let created = Allocation::tracking_tasks()
        .create(&parent, |values| values)
        .await?;
    assert_eq!((created.booking_id, created.vehicle_id), (Some(2), None));
    assert_eq!(
        Allocation::tracking_tasks().get(&parent).await?.ids(),
        [4, created.id]
    );
    let owner = TrackingTask::allocation().get(&created).await?;
    assert_eq!(owner.map(|allocation| allocation.id), Some(3));
    Ok(())
}

/// A model whose key the application generates gets a new key.
pub async fn create_with_generated_key() -> laravel::Result<()> {
    let parent = allocation(1).await?;
    let note = Allocation::notes()
        .create(&parent, |values| values.set("body", "hello"))
        .await?;
    assert_eq!((note.booking_id, note.vehicle_id), (Some(1), Some(10)));
    let notes = Allocation::notes().get(&parent).await?;
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].id, note.id);
    Ok(())
}

/// `testSave` and `saveMany`.
pub async fn save_and_save_many() -> laravel::Result<()> {
    let parent = allocation(2).await?;
    let mut orphan = task(5).await?;
    Allocation::tracking_tasks()
        .save(&parent, &mut orphan)
        .await?;
    assert_eq!((orphan.booking_id, orphan.vehicle_id), (Some(1), Some(11)));
    assert!(orphan.updated_at.is_some());

    let target = allocation(6).await?;
    let mut moved = vec![task(6).await?, task(7).await?];
    Allocation::tracking_tasks()
        .save_many(&target, &mut moved)
        .await?;
    assert!(
        moved
            .iter()
            .all(|task| task.booking_id == Some(3) && task.vehicle_id == Some(30))
    );
    assert_eq!(
        Allocation::tracking_tasks().get(&target).await?.ids(),
        [6, 7]
    );
    assert_eq!(
        Allocation::tracking_tasks().get(&parent).await?.ids(),
        [3, 5]
    );
    Ok(())
}

/// `testAssociateOnbelongsTo` and `testDissociateOnbelongsTo`.
pub async fn associate_and_dissociate() -> laravel::Result<()> {
    let owner = allocation(3).await?;
    let mut child = task(7).await?;
    TrackingTask::allocation()
        .associate(&mut child, &owner)
        .await?;
    assert_eq!((child.booking_id, child.vehicle_id), (Some(2), None));
    let found = TrackingTask::allocation().get(&child).await?;
    assert_eq!(found.map(|allocation| allocation.id), Some(3));

    TrackingTask::allocation().dissociate(&mut child).await?;
    assert_eq!((child.booking_id, child.vehicle_id), (None, None));
    assert!(TrackingTask::allocation().get(&child).await?.is_none());
    assert!(task(7).await?.booking_id.is_none());
    Ok(())
}

/// `testHasOneOrManyFactoryRelationship`: a factory creates the children of each parent through
/// the composite relation.
pub async fn factory_children() -> laravel::Result<()> {
    let parent = Allocation::factory()
        .after_creating(Allocation::tracking_tasks().creating(TrackingTask::factory().count(2)))
        .create()
        .await?;
    let children = Allocation::tracking_tasks().get(&parent).await?;
    assert_eq!(children.len(), 2);
    assert!(
        children
            .iter()
            .all(|task| task.booking_id == Some(7) && task.vehicle_id == Some(70))
    );
    Ok(())
}

/// compoships' tuple `whereIn(['booking_id', 'vehicle_id'], [[1, 10], [2, null]])`.
pub async fn composite_is_in() -> laravel::Result<()> {
    let key = CompositeKey::new(["booking_id", "vehicle_id"]);
    let condition = key.is_in("allocations", [[Some(1_i64), Some(10)], [Some(2), None]])?;
    let found = Allocation::query()
        .filter(condition)
        .order_by(Allocation::id)
        .get()
        .await?;
    assert_eq!(found.ids(), [1, 3, 5]);

    let none = key.is_in("allocations", Vec::<[i64; 2]>::new())?;
    assert!(Allocation::query().filter(none).get().await?.is_empty());

    let joined = key.join_on("tracking_tasks", &key, "allocations")?;
    let shared = Allocation::query()
        .filter(db::exists(TrackingTask::query().filter(joined)))
        .order_by(Allocation::id)
        .get()
        .await?;
    assert_eq!(shared.ids(), [1, 2, 5]);
    Ok(())
}

/// A definition with keys of different lengths, or a missing column, fails when it runs.
pub async fn wrong_definitions() -> laravel::Result<()> {
    let parent = allocation(1).await?;
    let uneven = has_many::<Allocation, TrackingTask>(
        TrackingTask::query,
        ["booking_id"],
        ["booking_id", "vehicle_id"],
    );
    let error = uneven.get(&parent).await.unwrap_err();
    assert!(
        error.to_string().contains("different number of columns"),
        "{error}"
    );
    assert!(uneven.exists().is_err());

    let missing = has_many::<Allocation, TrackingTask>(
        TrackingTask::query,
        ["booking_id", "nope"],
        ["booking_id", "vehicle_id"],
    );
    let error = missing.eager_load(&[parent]).await.unwrap_err();
    assert!(
        error
            .to_string()
            .contains("`TrackingTask` has no column `nope`"),
        "{error}"
    );

    Ok(())
}

/// A key of one column over a thousand parents fits one chunk, and the query still runs on
/// SQLite, which refuses a chain of a thousand `or`.
pub async fn eager_loading_one_column_over_a_thousand_parents() -> laravel::Result<()> {
    let rows: Vec<Values> = (1000..2000_i64)
        .map(|id| Values::new().set("id", id).set("booking_id", id))
        .collect();
    db::table("allocations").insert(rows).await?;
    db::table("spaces")
        .insert(vec![Values::new().set("id", 1000).set("booking_id", 1999)])
        .await?;

    let parents = Allocation::query()
        .filter(Allocation::id.ge(1000))
        .order_by(Allocation::id)
        .get()
        .await?;
    let loaded = Allocation::space().eager_load(&parents).await?;
    assert_eq!(loaded.len(), 1000);
    assert_eq!(loaded[999].as_ref().map(|space| space.id), Some(1000));
    assert!(loaded[..999].iter().all(Option::is_none));
    Ok(())
}

/// A relation whose foreign key holds the related model's primary key: `save` writes the new key
/// and reads the row back by it.
pub async fn save_through_primary_key() -> laravel::Result<()> {
    db::table("allocations")
        .insert(vec![
            Values::new()
                .set("id", 50)
                .set("booking_id", 30)
                .set("vehicle_id", 31),
        ])
        .await?;
    let parent = allocation(50).await?;
    let relation = laravel_compoships::has_one::<Allocation, TrackingTask>(
        TrackingTask::query,
        ["id", "vehicle_id"],
        ["booking_id", "vehicle_id"],
    );
    let mut child = task(7).await?;
    relation.save(&parent, &mut child).await?;
    assert_eq!((child.id, child.vehicle_id), (30, Some(31)));
    assert!(TrackingTask::find(7).await?.is_none());
    Ok(())
}

/// `save` of a model whose row is gone fails, instead of reading back another row by the new key,
/// and leaves the model as it was.
pub async fn save_of_a_deleted_row() -> laravel::Result<()> {
    db::table("allocations")
        .insert(vec![
            Values::new()
                .set("id", 60)
                .set("booking_id", 6)
                .set("vehicle_id", 61),
        ])
        .await?;
    let parent = allocation(60).await?;
    let relation = laravel_compoships::has_one::<Allocation, TrackingTask>(
        TrackingTask::query,
        ["id", "vehicle_id"],
        ["booking_id", "vehicle_id"],
    );
    let mut child = task(7).await?;
    db::table("tracking_tasks")
        .filter(TrackingTask::id.eq(7))
        .delete()
        .await?;
    let error = relation.save(&parent, &mut child).await.unwrap_err();
    assert!(error.to_string().contains("gone"), "{error}");
    assert_eq!(child.id, 7);
    Ok(())
}

/// A ULID is part of the key on one side and a string column on the other. laravel-rust binds
/// and displays a `Ulid` in lowercase, so the column a create writes, the query's condition and the
/// grouping of an eager load all see the same text.
pub async fn ulid_key_part() -> laravel::Result<()> {
    let first: Ulid = "01ARZ3NDEKTSV4RRFFQ69G5FAV".parse()?;
    let second = laravel::str::ulid();
    db::table("documents")
        .insert(vec![
            Values::new().set("id", first).set("booking_id", 1),
            Values::new().set("id", second).set("booking_id", 1),
        ])
        .await?;
    let documents = Document::query().order_by(Document::id).get().await?;
    assert_eq!(documents.len(), 2);
    let document = documents
        .iter()
        .find(|document| document.id == first)
        .unwrap();

    let created = Document::revisions()
        .create(document, |values| values)
        .await?;
    assert_eq!(created.document_id, "01arz3ndektsv4rrffq69g5fav");
    assert_eq!(created.booking_id, 1);

    let lazy = Document::revisions().get(document).await?;
    assert_eq!(
        lazy.iter().map(|revision| revision.id).collect::<Vec<_>>(),
        [created.id]
    );
    let eager = Document::revisions().eager_load(&documents).await?;
    for (candidate, revisions) in documents.iter().zip(&eager) {
        let ids: Vec<i64> = revisions.iter().map(|revision| revision.id).collect();
        let expected = if candidate.id == first {
            vec![created.id]
        } else {
            vec![]
        };
        assert_eq!(ids, expected, "{}", candidate.id);
    }

    let owner = Revision::document().get(&created).await?;
    assert_eq!(owner.map(|document| document.id), Some(first));
    let owners = Revision::document().eager_load(&[created]).await?;
    assert_eq!(owners[0].as_ref().map(|document| document.id), Some(first));
    Ok(())
}

/// laravel-rust 0.5 runs a query again when its connection drops, except inside a transaction, so
/// each write runs in one: a repeated insert would add a second row.
pub async fn writes_run_in_a_transaction() -> laravel::Result<()> {
    let queries = record_queries();
    let check = |write: &str| {
        let recorded = take(&queries);
        // Where the test itself runs in a transaction, the write's own is a savepoint.
        let level = |sql: Option<&String>, names: [&str; 2]| {
            sql.is_some_and(|sql| names.iter().any(|name| sql.starts_with(name)))
        };
        assert!(
            recorded.len() > 2
                && level(recorded.first(), ["BEGIN", "SAVEPOINT"])
                && level(recorded.last(), ["COMMIT", "RELEASE"]),
            "{write}: {recorded:#?}"
        );
    };
    let parent = allocation(2).await?;
    let (mut child, mut moved) = (task(5).await?, [task(6).await?]);
    take(&queries);

    Allocation::tracking_tasks()
        .create(&parent, |values| values)
        .await?;
    check("create");
    Allocation::notes()
        .create(&parent, |values| values.set("body", "hello"))
        .await?;
    check("create with a generated key");
    Allocation::tracking_tasks()
        .save(&parent, &mut child)
        .await?;
    check("save");
    Allocation::tracking_tasks()
        .save_many(&parent, &mut moved)
        .await?;
    check("save_many");
    TrackingTask::allocation()
        .associate(&mut child, &parent)
        .await?;
    check("associate");
    TrackingTask::allocation().dissociate(&mut child).await?;
    check("dissociate");
    Ok(())
}

/// Every query of a load is a `select`, which laravel-rust can repeat without changing anything.
pub async fn loads_only_read() -> laravel::Result<()> {
    let (parents, children) = (allocations().await?, tasks().await?);
    let queries = record_queries();
    Allocation::tracking_tasks().get(&parents[0]).await?;
    Allocation::tracking_tasks().eager_load(&parents).await?;
    Allocation::tracking_task().get(&parents[0]).await?;
    Allocation::tracking_task().eager_load(&parents).await?;
    TrackingTask::allocation().get(&children[0]).await?;
    TrackingTask::allocation().eager_load(&children).await?;
    Allocation::query()
        .filter(
            Allocation::tracking_tasks().exists()? & Allocation::tracking_tasks().count()?.ge(1),
        )
        .get()
        .await?;
    let recorded = take(&queries);
    assert_eq!(recorded.len(), 7, "{recorded:#?}");
    assert!(
        recorded.iter().all(|sql| sql.starts_with("select ")),
        "{recorded:#?}"
    );
    Ok(())
}

/// An `updated_at` that the application sets is kept, by a create, an update of the relation's query
/// and a factory's children. `save` and `associate` set it to now, as Eloquent's `save` does.
pub async fn explicit_timestamps_are_kept() -> laravel::Result<()> {
    let past: Timestamp = "2020-01-02T03:04:05Z".parse()?;
    let parent = allocation(2).await?;
    let relation = Allocation::tracking_tasks();

    let created = relation
        .create(&parent, |values| {
            values.set("created_at", past).set("updated_at", past)
        })
        .await?;
    assert_eq!(
        (created.created_at, created.updated_at),
        (Some(past), Some(past))
    );

    relation
        .query(&parent)?
        .update_values(Values::new().set("label", "new").set("updated_at", past))
        .await?;
    for task in relation.get(&parent).await? {
        assert_eq!(
            (task.label.as_deref(), task.updated_at),
            (Some("new"), Some(past))
        );
    }

    let mut child = task(6).await?;
    update!(child {
        updated_at: Some(past)
    })
    .await?;
    assert_eq!(child.updated_at, Some(past));
    relation.save(&parent, &mut child).await?;
    assert!(child.updated_at > Some(past));
    update!(child {
        updated_at: Some(past)
    })
    .await?;
    TrackingTask::allocation()
        .associate(&mut child, &parent)
        .await?;
    assert!(child.updated_at > Some(past));

    let children = TrackingTask::factory()
        .state(move |_, _| {
            create!(TrackingTask {
                updated_at: Some(past)
            })
        })
        .count(2);
    let parent = Allocation::factory()
        .after_creating(relation.creating(children))
        .create()
        .await?;
    let children = relation.get(&parent).await?;
    assert_eq!(children.len(), 2);
    for child in children {
        assert_eq!(child.updated_at, Some(past));
        assert!(child.created_at.is_some());
    }
    Ok(())
}

const WINE: &str = "Napa Valley wineries";
const RUST: &str = "Rust web framework";
const DIMENSIONS: usize = 8;

/// The `photos` table, and the fake that embeds the texts of the searches.
async fn embedded_photos() -> laravel::Result<ai::EmbeddingsFake> {
    let connection = db::default_connection()?;
    for sql in [
        "create extension if not exists vector",
        "create table photos (id bigint primary key, booking_id bigint, vehicle_id bigint, \
         embedding vector(8) not null)",
    ] {
        connection.query(sql).unprepared().await?;
    }
    let photo = |id: i64, booking: i64, vehicle: Option<i64>, caption: &str| {
        let embedding = Vector::from(ai::fake_embedding_for(caption, DIMENSIONS).to_vec());
        Values::new()
            .set("id", id)
            .set("booking_id", booking)
            .set("vehicle_id", vehicle)
            .set("embedding", db::vector(embedding))
    };
    // Allocations 1 and 5 are (1, 10), 2 is (1, 11) and 3 is (2, NULL). No allocation is (9, 9).
    db::table("photos")
        .insert(vec![
            photo(1, 1, Some(10), WINE),
            photo(2, 1, Some(10), RUST),
            photo(3, 1, Some(11), RUST),
            photo(4, 2, None, WINE),
            photo(5, 9, Some(9), WINE),
        ])
        .await?;
    Ok(ai::fake_embeddings().reply_with(|request| {
        request
            .texts()
            .into_iter()
            .map(|text| ai::fake_embedding_for(text, DIMENSIONS))
            .collect::<Vec<_>>()
    }))
}

fn photo_ids(photos: &[Photo]) -> Vec<i64> {
    let mut ids: Vec<i64> = photos.iter().map(|photo| photo.id).collect();
    ids.sort_unstable();
    ids
}

/// laravel-rust 0.5 keeps a text given to `similar_to` or `cosine_distance` out of the SQL and its
/// bindings until the query runs. It must reach the database from every query of a relation, in its
/// place among the key's bindings. Only PostgreSQL has vectors here, with pgvector.
pub async fn searches_by_text() -> laravel::Result<()> {
    if db::default_connection()?.driver() != db::Driver::Postgres {
        return Ok(());
    }
    let fake = embedded_photos().await?;
    let about = |text: &str| Photo::embedding.cosine_distance(text).le(0.1);
    let parents = allocations().await?;

    // The photos of allocations 1 to 6, then the allocations and the photos that `has` finds: a NULL
    // part matches nothing there.
    for (text, expected, having, shared) in [
        (
            WINE,
            [vec![1], vec![], vec![4], vec![], vec![1], vec![]],
            vec![1, 5],
            vec![1, 2, 5],
        ),
        (
            RUST,
            [vec![2], vec![3], vec![], vec![], vec![2], vec![]],
            vec![1, 2, 5],
            vec![1, 2, 3],
        ),
    ] {
        let similar =
            move |query: db::Builder<Photo>| query.similar_to(Photo::embedding, text, 0.9);
        let constrained = Allocation::photos().constrain(similar);

        // Lazy, with the text after the parent's key among the bindings, and before it.
        for (parent, ids) in parents.iter().zip(&expected) {
            let found = similar(Allocation::photos().query(parent)?).get().await?;
            assert_eq!(&photo_ids(&found), ids, "query: {text}");
            assert_eq!(
                &photo_ids(&constrained.get(parent).await?),
                ids,
                "get: {text}"
            );
        }
        for loaded in [
            Allocation::photos()
                .eager_load_with(&parents, similar)
                .await?,
            constrained.eager_load(&parents).await?,
        ] {
            let ids: Vec<_> = loaded.iter().map(|photos| photo_ids(photos)).collect();
            assert_eq!(ids, expected, "eager_load: {text}");
        }

        // In a subquery of the parent's query, between other bindings.
        for condition in [
            constrained.exists()?,
            Allocation::photos().exists_where(about(text))?,
            constrained.count()?.ge(1),
            Allocation::photos().count_where(about(text))?.ge(1),
        ] {
            let found = Allocation::query()
                .filter(Allocation::id.gt(0))
                .filter(condition)
                .filter(Allocation::id.lt(100))
                .order_by(Allocation::id)
                .get()
                .await?;
            assert_eq!(found.ids(), having, "{text}");
        }
        // In the derived table of a self-relation.
        for condition in [
            Photo::same_key().exists_where(about(text))?,
            Photo::same_key().constrain(similar).count()?.ge(1),
        ] {
            let found = Photo::query()
                .filter(Photo::id.gt(0))
                .filter(condition)
                .filter(Photo::id.lt(100))
                .get()
                .await?;
            assert_eq!(photo_ids(&found), shared, "self-relation: {text}");
        }
    }

    // The key's own conditions, next to a text on the outer query.
    let owned = Photo::query()
        .filter(about(WINE))
        .filter(Photo::allocation().exists()?)
        .get()
        .await?;
    assert_eq!(photo_ids(&owned), [1]);

    // Two texts in one query, each in its place: it filters by both and orders by one.
    let nearest = Allocation::photos()
        .query(&parents[0])?
        .filter(about(WINE) | about(RUST))
        .order_by(Photo::embedding.cosine_distance(RUST))
        .get()
        .await?;
    let nearest: Vec<i64> = nearest.iter().map(|photo| photo.id).collect();
    assert_eq!(nearest, [2, 1]);

    // Building a relation or its conditions embeds nothing.
    let unused = "Never searched";
    let _ = Allocation::photos().exists_where(about(unused))?;
    let _ = Allocation::photos()
        .query(&parents[0])?
        .filter(about(unused));
    fake.assert_generated(|request| request.contains(WINE));
    fake.assert_not_generated(|request| request.contains(unused));
    Ok(())
}
