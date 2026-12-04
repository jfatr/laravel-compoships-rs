//! `BelongsTo` on composite keys.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;

use laravel::db::{Builder, Condition, Expr, IntoCondition};
use laravel::model::Model;

use crate::has_one_or_many::Constraint;
use crate::support::{
    self, CompositeKey, IntoCompositeKey, KeyTuple, model, never, null_like, same_arity,
};

/// A relation from a model `C` to the model `N` it belongs to: `C`'s `foreign_key` columns hold
/// `N`'s `owner_key` columns, as compoships' `belongsTo(N::class, [...], [...])`.
#[must_use]
pub struct BelongsTo<C: Model, N: Model> {
    related: fn() -> Builder<N>,
    foreign: CompositeKey,
    owner: CompositeKey,
    constraints: Vec<Constraint<N>>,
    marker: PhantomData<fn(&C) -> N>,
}

/// Returns the relation from `C` to the `N` it belongs to, as compoships'
/// `$this->belongsTo(N::class, ['team_id', 'category_id'], ['team_id', 'category_id'])`.
///
/// `related` is `N`'s query function, such as `User::query`, in place of compoships' `N::class`:
/// laravel-rust's `Model` trait has no generic `query()`.
///
/// `foreign_key` names `C`'s columns and `owner_key` names `N`'s, in matching order: an array of
/// columns, or one column. The keys are checked when the relation runs.
pub fn belongs_to<C: Model, N: Model>(
    related: fn() -> Builder<N>,
    foreign_key: impl IntoCompositeKey,
    owner_key: impl IntoCompositeKey,
) -> BelongsTo<C, N> {
    BelongsTo {
        related,
        foreign: foreign_key.into_composite_key(),
        owner: owner_key.into_composite_key(),
        constraints: Vec::new(),
        marker: PhantomData,
    }
}

impl<C: Model, N: Model> BelongsTo<C, N> {
    /// Adds clauses to every query of the related model: lazy loads, eager loads, existence
    /// conditions and counts, as constraints chained onto compoships' relation method.
    pub fn constrain(
        mut self,
        clauses: impl Fn(Builder<N>) -> Builder<N> + Send + Sync + 'static,
    ) -> Self {
        self.constraints.push(Arc::new(clauses));
        self
    }

    /// The child's columns that refer to the related model, as compoships' `getForeignKeyName`.
    #[must_use]
    pub fn foreign_key(&self) -> &CompositeKey {
        &self.foreign
    }

    /// The related model's columns that the foreign key refers to, as compoships'
    /// `getOwnerKeyName`.
    #[must_use]
    pub fn owner_key(&self) -> &CompositeKey {
        &self.owner
    }

    /// The foreign key's columns qualified with the child's table, as compoships'
    /// `getQualifiedForeignKey`.
    #[must_use]
    pub fn qualified_foreign_key(&self) -> Vec<String> {
        self.foreign.qualified(C::META.table)
    }

    /// The owner key's columns qualified with the related table, as compoships'
    /// `getQualifiedOwnerKeyName`.
    #[must_use]
    pub fn qualified_owner_key_name(&self) -> Vec<String> {
        self.owner.qualified(N::META.table)
    }

    fn check(&self) -> laravel::Result<()> {
        same_arity(&self.foreign, &self.owner)?;
        self.foreign.check::<C>()?;
        self.owner.check::<N>()
    }

    fn related_query(&self) -> Builder<N> {
        self.constraints
            .iter()
            .fold((self.related)(), |query, clauses| clauses(query))
    }

    /// Returns the query of the model `child` belongs to, to add clauses to before running it, as
    /// calling compoships' relation method.
    ///
    /// Each owner column equals the child's value, or is NULL where the child's is. A child whose
    /// foreign columns are all NULL gets a query that matches no row, as compoships'
    /// `childHasNoForeignKey`.
    ///
    /// # Errors
    ///
    /// Returns an error when the keys don't have as many columns each, a model lacks a key column,
    /// or a key column's type can't be part of a key.
    pub fn query(&self, child: &C) -> laravel::Result<Builder<N>> {
        self.check()?;
        let key = self.foreign.tuple_of(child)?;
        let query = self.related_query();
        Ok(if key.is_null() {
            query.filter(never())
        } else {
            query.filter(self.owner.equals(N::META.table, &key)?)
        })
    }

    /// Returns the model `child` belongs to, or `None`, as reading compoships' relation property.
    ///
    /// # Errors
    ///
    /// Returns an error when [`query`](Self::query) does or the query fails.
    pub async fn get(&self, child: &C) -> laravel::Result<Option<N>> {
        self.query(child)?.first().await
    }

    /// Returns the model each of `children` belongs to, in the order of `children`, as compoships'
    /// eager loading (`with`, `load`).
    ///
    /// The query matches the children's distinct keys with `(a = ? and b = ?) or (...)`, `is null`
    /// for a NULL part (`column in (...)` for a key of one column). A child whose foreign columns are all NULL gets `None`. When several
    /// related rows hold a child's key, the last one in the query's order wins, as compoships'
    /// dictionary. A query binds at most 1000 values, so many children run several queries.
    ///
    /// # Errors
    ///
    /// Returns an error when the definition is wrong or a query fails.
    pub async fn eager_load(&self, children: &[C]) -> laravel::Result<Vec<Option<N>>> {
        self.eager_load_with(children, |query| query).await
    }

    /// [`eager_load`](Self::eager_load) with `clauses` added to the related query, as compoships'
    /// `with(['relation' => fn ($query) => ...])`.
    ///
    /// # Errors
    ///
    /// Returns an error when the definition is wrong or a query fails.
    pub async fn eager_load_with(
        &self,
        children: &[C],
        clauses: impl FnOnce(Builder<N>) -> Builder<N>,
    ) -> laravel::Result<Vec<Option<N>>> {
        self.check()?;
        let mut keys = Vec::with_capacity(children.len());
        let mut distinct = Vec::new();
        let mut seen = HashSet::new();
        for child in children {
            let key = self.foreign.tuple_of(child)?;
            if key.is_null() {
                keys.push(None);
                continue;
            }
            if seen.insert(key.clone()) {
                distinct.push(key.clone());
            }
            keys.push(Some(key));
        }

        let mut dictionary: HashMap<KeyTuple, N> = HashMap::new();
        if !distinct.is_empty() {
            let query = clauses(self.related_query());
            for chunk in distinct.chunks(self.owner.chunk()) {
                let condition = self.owner.is_in_tuples(N::META.table, chunk)?;
                for related in query.clone().filter(condition).get().await? {
                    dictionary.insert(self.owner.tuple_of(&related)?, related);
                }
            }
        }
        Ok(keys
            .into_iter()
            .map(|key| dictionary.get(&key?).cloned())
            .collect())
    }

    /// Returns the condition that a child belongs to a related model, as a correlated `exists`
    /// subquery: compoships' `has('relation')`.
    ///
    /// Negate it with `!` for `doesntHave`. The columns compare with `=`, so a NULL column matches
    /// nothing, as in compoships. When the related model reads the child's table, the related query
    /// runs as a derived table.
    ///
    /// # Errors
    ///
    /// Returns an error when the definition is wrong, as [`query`](Self::query).
    pub fn exists(&self) -> laravel::Result<Condition> {
        self.check()?;
        support::exists(
            self.related_query(),
            &self.owner,
            C::META.table,
            &self.foreign,
        )
    }

    /// Returns the condition that a child belongs to a related model that meets `condition`, as
    /// compoships' `whereHas('relation', fn ($query) => ...)`.
    ///
    /// # Errors
    ///
    /// Returns an error when [`exists`](Self::exists) does.
    pub fn exists_where(&self, condition: impl IntoCondition) -> laravel::Result<Condition> {
        self.check()?;
        let query = self.related_query().filter(condition);
        support::exists(query, &self.owner, C::META.table, &self.foreign)
    }

    /// Returns the number of related rows a child refers to, as a correlated subquery.
    ///
    /// # Errors
    ///
    /// Returns an error when [`exists`](Self::exists) does.
    pub fn count(&self) -> laravel::Result<Expr> {
        self.check()?;
        support::count(
            self.related_query(),
            &self.owner,
            C::META.table,
            &self.foreign,
        )
    }

    /// Writes `owner`'s key into `child`'s foreign columns and reads `child` back, as compoships'
    /// `associate` followed by `save`.
    ///
    /// compoships' `associate` only sets the attributes, to save later. laravel-rust sets columns
    /// by name only through `Values`, so this writes them at once, by an update of the model's
    /// table by key: it sets `updated_at`, runs no hooks and dispatches no event. Only the foreign
    /// columns are written, and `child` is then replaced by the row read back: write any other
    /// change with the model's own `update()` first.
    ///
    /// # Errors
    ///
    /// Returns an error when the definition is wrong, the update fails, or the row is gone.
    pub async fn associate(&self, child: &mut C, owner: &N) -> laravel::Result<()> {
        self.check()?;
        let key = self.owner.tuple_of(owner)?;
        model::update(child, &self.foreign, key.values()).await
    }

    /// Sets `child`'s foreign columns to NULL and reads `child` back, as compoships' `dissociate`
    /// followed by `save`. Like [`associate`](Self::associate), it writes at once, only the foreign
    /// columns, with no hooks and no event.
    ///
    /// # Errors
    ///
    /// Returns an error when the definition is wrong, a column isn't nullable, the update fails,
    /// or the row is gone.
    pub async fn dissociate(&self, child: &mut C) -> laravel::Result<()> {
        self.check()?;
        let key = self.foreign.tuple_of(child)?;
        let nulls: Vec<_> = key.values().iter().map(null_like).collect();
        model::update(child, &self.foreign, &nulls).await
    }
}

impl<C: Model, N: Model> Clone for BelongsTo<C, N> {
    fn clone(&self) -> Self {
        Self {
            related: self.related,
            foreign: self.foreign.clone(),
            owner: self.owner.clone(),
            constraints: self.constraints.clone(),
            marker: PhantomData,
        }
    }
}

impl<C: Model, N: Model> fmt::Debug for BelongsTo<C, N> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BelongsTo")
            .field("child", &C::META.name)
            .field("related", &N::META.name)
            .field("foreign_key", &self.foreign)
            .field("owner_key", &self.owner)
            .field("constraints", &self.constraints.len())
            .finish()
    }
}
