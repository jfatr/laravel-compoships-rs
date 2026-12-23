//! `HasMany` and `HasOne` on composite keys.

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use laravel::db::{Builder, Condition, Expr, IntoCondition, Values};
use laravel::model::{Many, Model};

use crate::has_one_or_many::HasOneOrMany;
use crate::support::{CompositeKey, IntoCompositeKey};

/// The callback that [`HasMany::creating`] and [`HasOne::creating`] return, for a factory's
/// `after_creating`.
pub type Creating<P> =
    Box<dyn Fn(P) -> Pin<Box<dyn Future<Output = laravel::Result<()>> + Send>> + Send + Sync>;

/// The methods that `HasMany` and `HasOne` share, documented once.
macro_rules! shared {
    ($relation:ident) => {
        impl<P: Model, N: Model> $relation<P, N> {
            /// Adds clauses to every query of the related models: lazy loads, eager loads, existence
            /// conditions and counts, as constraints chained onto compoships' relation method.
            #[must_use]
            pub fn constrain(
                mut self,
                clauses: impl Fn(Builder<N>) -> Builder<N> + Send + Sync + 'static,
            ) -> Self {
                self.0.constraints.push(std::sync::Arc::new(clauses));
                self
            }

            /// The related model's columns that hold the parent's key, as compoships'
            /// `getForeignKeyName`.
            #[must_use]
            pub fn foreign_key(&self) -> &CompositeKey {
                &self.0.foreign
            }

            /// The parent's columns that the foreign key refers to, as compoships' `getLocalKeyName`.
            #[must_use]
            pub fn local_key(&self) -> &CompositeKey {
                &self.0.local
            }

            /// The foreign key's columns qualified with the related table, as compoships'
            /// `getQualifiedForeignKeyName`.
            #[must_use]
            pub fn qualified_foreign_key_name(&self) -> Vec<String> {
                self.0.foreign.qualified(N::META.table)
            }

            /// The local key's columns qualified with the parent's table, as compoships'
            /// `getQualifiedParentKeyName`.
            #[must_use]
            pub fn qualified_parent_key_name(&self) -> Vec<String> {
                self.0.local.qualified(P::META.table)
            }

            /// Returns the query of `parent`'s related models, to add clauses to before running it, as
            /// calling compoships' relation method.
            ///
            /// Each foreign column equals the parent's value. Where the parent's value is NULL, the
            /// foreign column must be NULL too, as Eloquent's `where($column, null)`. A parent whose
            /// local columns are all NULL gets a query that matches no row, as compoships
            /// supports no relation on only NULL values.
            ///
            /// # Errors
            ///
            /// Returns an error when the keys don't have as many columns each, a model lacks a key
            /// column, or a key column's type can't be part of a key.
            pub fn query(&self, parent: &P) -> laravel::Result<Builder<N>> {
                self.0.query(parent)
            }

            /// Returns the condition that a parent has a related model, as a correlated `exists`
            /// subquery: compoships' `has('relation')`.
            ///
            /// Negate it with `!` for `doesntHave`. The columns compare with `=`, so a NULL column
            /// matches nothing, as in compoships. When the related model reads the parent's table,
            /// as in a relation of a task to its sub-tasks, the related query runs as a derived table.
            ///
            /// # Errors
            ///
            /// Returns an error when the definition is wrong, as [`query`](Self::query).
            pub fn exists(&self) -> laravel::Result<Condition> {
                self.0.exists(self.0.related_query())
            }

            /// Returns the condition that a parent has a related model that meets `condition`, as
            /// compoships' `whereHas('relation', fn ($query) => ...)`.
            ///
            /// # Errors
            ///
            /// Returns an error when [`exists`](Self::exists) does.
            pub fn exists_where(
                &self,
                condition: impl IntoCondition,
            ) -> laravel::Result<Condition> {
                self.0.exists_where(condition)
            }

            /// Returns the number of a parent's related models, as a correlated subquery. Compare it,
            /// such as `relation.count()?.ge(2)` for compoships' `has('relation', '>=', 2)`, or order
            /// by it.
            ///
            /// # Errors
            ///
            /// Returns an error when [`exists`](Self::exists) does.
            pub fn count(&self) -> laravel::Result<Expr> {
                self.0.count(self.0.related_query())
            }

            /// [`count`](Self::count) of the related models that meet `condition`.
            ///
            /// # Errors
            ///
            /// Returns an error when [`exists`](Self::exists) does.
            pub fn count_where(&self, condition: impl IntoCondition) -> laravel::Result<Expr> {
                self.0.count(self.0.related_query().filter(condition))
            }

            /// Inserts a related model of `parent` and returns it, as compoships'
            /// `$parent->relation()->create([...])`.
            ///
            /// `fill` sets the new row's columns by name, such as
            /// `|values| values.set("title", "Write the README")`. It starts from the model's
            /// timestamps, set to now. The parent's key replaces any value `fill` sets for the
            /// foreign columns, as in compoships.
            ///
            /// laravel-rust sets columns by name only through `Values`, so the row is inserted into
            /// the model's table and read back: the model's hooks don't run and no `Created` event is
            /// dispatched. A model whose key is a `String`, which a create must set, can't be created
            /// this way: create it with its own `create`, then [`save`](Self::save) it.
            ///
            /// The insert and the read run in one transaction, or in a savepoint of the open one, so
            /// laravel-rust doesn't repeat them when the connection drops: the create returns the
            /// error, and [`is_lost_connection`](laravel::db::is_lost_connection) recognizes it.
            /// When the connection drops during the commit, the row may have been stored.
            ///
            /// # Errors
            ///
            /// Returns an error when the definition is wrong, the insert fails, or the row can't be
            /// read back.
            pub async fn create(
                &self,
                parent: &P,
                fill: impl FnOnce(Values) -> Values,
            ) -> laravel::Result<N> {
                self.0.create(parent, fill).await
            }

            /// Writes `parent`'s key into `related`'s foreign columns and reads `related` back, as
            /// compoships' `save`.
            ///
            /// laravel-rust sets columns by name only through `Values`, so the foreign columns are
            /// written by an update of the model's table, by key: it sets `updated_at`, runs no hooks
            /// and dispatches no event. Only the foreign columns are written, and `related` is then
            /// replaced by the row read back: laravel-rust models have no unsaved attributes, so
            /// write any other change with the model's own `update()` first.
            ///
            /// It runs in one transaction, as [`create`](Self::create). When it fails, `related` stays
            /// as it was.
            ///
            /// # Errors
            ///
            /// Returns an error when the definition is wrong, the update fails, or the row is gone.
            pub async fn save(&self, parent: &P, related: &mut N) -> laravel::Result<()> {
                self.0.save(parent, related).await
            }

            /// [`save`](Self::save) for each of `related`, as compoships' `saveMany`.
            ///
            /// # Errors
            ///
            /// Returns an error when one save fails; the earlier ones stay written.
            pub async fn save_many(&self, parent: &P, related: &mut [N]) -> laravel::Result<()> {
                for related in related {
                    self.0.save(parent, related).await?;
                }
                Ok(())
            }

            /// Returns the callback that creates `children` for each parent a factory creates, for
            /// the factory's `after_creating`, as compoships' `ComposhipsFactory` lets a factory's
            /// `has` go through a composite relation:
            ///
            /// ```ignore
            /// Allocation::factory()
            ///     .after_creating(Allocation::tracking_tasks().creating(TrackingTask::factory().count(2)))
            ///     .create()
            ///     .await?;
            /// ```
            ///
            /// The children are created by their own factory, then their foreign columns are set to
            /// the parent's key, as [`save`](Self::save) writes them but with `updated_at` left as the
            /// factory set it: no hooks run and no `Updated` event is dispatched for that write.
            /// Their factory must give those columns a value when they are required.
            pub fn creating(&self, children: Many<N>) -> Creating<P> {
                Box::new(self.0.creating(children))
            }
        }

        impl<P: Model, N: Model> Clone for $relation<P, N> {
            fn clone(&self) -> Self {
                Self(self.0.clone())
            }
        }

        impl<P: Model, N: Model> fmt::Debug for $relation<P, N> {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter
                    .debug_struct(stringify!($relation))
                    .field("parent", &P::META.name)
                    .field("related", &N::META.name)
                    .field("foreign_key", &self.0.foreign)
                    .field("local_key", &self.0.local)
                    .field("constraints", &self.0.constraints.len())
                    .finish()
            }
        }
    };
}

/// A relation from a model `P` to the many models `N` whose `foreign_key` columns hold `P`'s
/// `local_key` columns, as compoships' `hasMany(N::class, [...], [...])`.
#[must_use]
pub struct HasMany<P: Model, N: Model>(HasOneOrMany<P, N>);

/// Returns the relation from `P` to its many `N` models, as compoships'
/// `$this->hasMany(N::class, ['team_id', 'category_id'], ['team_id', 'category_id'])`.
///
/// `related` is `N`'s query function, such as `Task::query`, in place of compoships' `N::class`:
/// laravel-rust's `Model` trait has no generic `query()`. `foreign_key` names `N`'s columns and
/// `local_key` names `P`'s, in matching order: an array of columns, or one column. The keys are
/// checked when the relation runs.
pub fn has_many<P: Model, N: Model>(
    related: fn() -> Builder<N>,
    foreign_key: impl IntoCompositeKey,
    local_key: impl IntoCompositeKey,
) -> HasMany<P, N> {
    HasMany(HasOneOrMany::new(
        related,
        foreign_key.into_composite_key(),
        local_key.into_composite_key(),
    ))
}

shared!(HasMany);

impl<P: Model, N: Model> HasMany<P, N> {
    /// Returns `parent`'s related models, as reading compoships' relation property.
    ///
    /// # Errors
    ///
    /// Returns an error when [`query`](Self::query) does or the query fails.
    pub async fn get(&self, parent: &P) -> laravel::Result<Vec<N>> {
        self.0.query(parent)?.get().await
    }

    /// Returns each of `parents`' related models, in the order of `parents`, as compoships' eager
    /// loading (`with`, `load`).
    ///
    /// The query matches the parents' distinct keys with `(a = ? and b = ?) or (...)`, `is null`
    /// for a NULL part (`column in (...)` for a key of one column), so a parent whose key holds a NULL gets the related models that hold NULL
    /// in the same column. A parent whose key is all NULL gets none. Related models that several
    /// parents share are cloned for each. A query binds at most 1000 values, so many parents run
    /// several queries.
    ///
    /// # Errors
    ///
    /// Returns an error when the definition is wrong or a query fails.
    pub async fn eager_load(&self, parents: &[P]) -> laravel::Result<Vec<Vec<N>>> {
        self.eager_load_with(parents, |query| query).await
    }

    /// [`eager_load`](Self::eager_load) with `clauses` added to the related query, as compoships'
    /// `with(['relation' => fn ($query) => ...])`.
    ///
    /// # Errors
    ///
    /// Returns an error when the definition is wrong or a query fails.
    pub async fn eager_load_with(
        &self,
        parents: &[P],
        clauses: impl FnOnce(Builder<N>) -> Builder<N>,
    ) -> laravel::Result<Vec<Vec<N>>> {
        let loaded = self.0.load(parents, clauses).await?;
        Ok(loaded
            .keys
            .iter()
            .map(|key| {
                key.as_ref()
                    .and_then(|key| loaded.dictionary.get(key))
                    .cloned()
                    .unwrap_or_default()
            })
            .collect())
    }
}

/// A relation from a model `P` to the one model `N` whose `foreign_key` columns hold `P`'s
/// `local_key` columns, as compoships' `hasOne(N::class, [...], [...])`.
#[must_use]
pub struct HasOne<P: Model, N: Model>(HasOneOrMany<P, N>);

/// Returns the relation from `P` to its one `N` model, as compoships'
/// `$this->hasOne(N::class, ['team_id', 'category_id'], ['team_id', 'category_id'])`.
///
/// `related` is `N`'s query function, such as `Task::query`, in place of compoships' `N::class`:
/// laravel-rust's `Model` trait has no generic `query()`. `foreign_key` names `N`'s columns and
/// `local_key` names `P`'s, in matching order: an array of columns, or one column. The keys are
/// checked when the relation runs.
pub fn has_one<P: Model, N: Model>(
    related: fn() -> Builder<N>,
    foreign_key: impl IntoCompositeKey,
    local_key: impl IntoCompositeKey,
) -> HasOne<P, N> {
    HasOne(HasOneOrMany::new(
        related,
        foreign_key.into_composite_key(),
        local_key.into_composite_key(),
    ))
}

shared!(HasOne);

impl<P: Model, N: Model> HasOne<P, N> {
    /// Returns `parent`'s related model, or `None` when it has none, as reading compoships'
    /// relation property.
    ///
    /// # Errors
    ///
    /// Returns an error when [`query`](Self::query) does or the query fails.
    pub async fn get(&self, parent: &P) -> laravel::Result<Option<N>> {
        self.0.query(parent)?.first().await
    }

    /// Returns each of `parents`' related model, in the order of `parents`, as compoships' eager
    /// loading. Of several related models, a parent gets the first in the query's order, as
    /// Eloquent's `matchOne`.
    ///
    /// NULL parts match as in [`HasMany::eager_load`].
    ///
    /// # Errors
    ///
    /// Returns an error when the definition is wrong or a query fails.
    pub async fn eager_load(&self, parents: &[P]) -> laravel::Result<Vec<Option<N>>> {
        self.eager_load_with(parents, |query| query).await
    }

    /// [`eager_load`](Self::eager_load) with `clauses` added to the related query.
    ///
    /// # Errors
    ///
    /// Returns an error when the definition is wrong or a query fails.
    pub async fn eager_load_with(
        &self,
        parents: &[P],
        clauses: impl FnOnce(Builder<N>) -> Builder<N>,
    ) -> laravel::Result<Vec<Option<N>>> {
        let loaded = self.0.load(parents, clauses).await?;
        Ok(loaded
            .keys
            .iter()
            .map(|key| {
                key.as_ref()
                    .and_then(|key| loaded.dictionary.get(key))
                    .and_then(|related| related.first())
                    .cloned()
            })
            .collect())
    }
}
