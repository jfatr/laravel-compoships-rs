//! What `HasOne` and `HasMany` share, as compoships' `HasOneOrMany` trait.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::marker::PhantomData;
use std::sync::Arc;

use laravel::db::{Builder, Condition, Expr, IntoCondition, Values};
use laravel::model::{Many, Model};

use crate::support::{self, CompositeKey, KeyTuple, model, never, same_arity};

/// A clause that every query of the relation's related models takes.
pub(crate) type Constraint<N> = Arc<dyn Fn(Builder<N>) -> Builder<N> + Send + Sync>;

/// A relation whose related rows hold the parent's key: the related model's `foreign` columns
/// equal the parent's `local` columns.
pub(crate) struct HasOneOrMany<P: Model, N: Model> {
    pub(crate) related: fn() -> Builder<N>,
    pub(crate) foreign: CompositeKey,
    pub(crate) local: CompositeKey,
    pub(crate) constraints: Vec<Constraint<N>>,
    marker: PhantomData<fn(&P) -> N>,
}

/// The related models of the distinct parent keys, and each parent's key in the parents' order.
pub(crate) struct Loaded<N> {
    /// Each parent's key, `None` when every part is NULL, which relates no row.
    pub(crate) keys: Vec<Option<KeyTuple>>,
    /// The related models of each key, in the query's order.
    pub(crate) dictionary: HashMap<KeyTuple, Vec<N>>,
}

impl<P: Model, N: Model> HasOneOrMany<P, N> {
    pub(crate) fn new(
        related: fn() -> Builder<N>,
        foreign: CompositeKey,
        local: CompositeKey,
    ) -> Self {
        Self {
            related,
            foreign,
            local,
            constraints: Vec::new(),
            marker: PhantomData,
        }
    }

    /// Checks the definition: as many foreign as local columns, each on its model.
    pub(crate) fn check(&self) -> laravel::Result<()> {
        same_arity(&self.foreign, &self.local)?;
        self.foreign.check::<N>()?;
        self.local.check::<P>()
    }

    /// The related query with the constraints.
    pub(crate) fn related_query(&self) -> Builder<N> {
        self.constraints
            .iter()
            .fold((self.related)(), |query, clauses| clauses(query))
    }

    /// The parent's local key.
    pub(crate) fn parent_key(&self, parent: &P) -> laravel::Result<KeyTuple> {
        self.check()?;
        self.local.tuple_of(parent)
    }

    /// The query of `parent`'s related rows, as compoships' `addConstraints`: each foreign column
    /// equals the parent's value, or is NULL where the parent's is. A parent whose key is all NULL
    /// gets no row.
    pub(crate) fn query(&self, parent: &P) -> laravel::Result<Builder<N>> {
        let key = self.parent_key(parent)?;
        let query = self.related_query();
        Ok(if key.is_null() {
            query.filter(never())
        } else {
            query.filter(self.foreign.equals(N::META.table, &key))
        })
    }

    /// Loads the related rows of `parents`, as compoships' `addEagerConstraints` and
    /// `buildDictionary`, in queries of at most 1000 bound values.
    pub(crate) async fn load(
        &self,
        parents: &[P],
        clauses: impl FnOnce(Builder<N>) -> Builder<N>,
    ) -> laravel::Result<Loaded<N>> {
        self.check()?;
        let mut keys = Vec::with_capacity(parents.len());
        let mut distinct = Vec::new();
        let mut seen = HashSet::new();
        for parent in parents {
            let key = self.local.tuple_of(parent)?;
            if key.is_null() {
                keys.push(None);
                continue;
            }
            if seen.insert(key.clone()) {
                distinct.push(key.clone());
            }
            keys.push(Some(key));
        }

        let mut dictionary: HashMap<KeyTuple, Vec<N>> = HashMap::new();
        if distinct.is_empty() {
            return Ok(Loaded { keys, dictionary });
        }
        let query = clauses(self.related_query());
        for chunk in distinct.chunks(self.foreign.chunk()) {
            let condition = self.foreign.is_in_tuples(N::META.table, chunk);
            for related in query.clone().filter(condition).get().await? {
                let key = self.foreign.tuple_of(&related)?;
                dictionary.entry(key).or_default().push(related);
            }
        }
        Ok(Loaded { keys, dictionary })
    }

    pub(crate) fn exists(&self, query: Builder<N>) -> laravel::Result<Condition> {
        self.check()?;
        support::exists(query, &self.foreign, P::META.table, &self.local)
    }

    pub(crate) fn exists_where(&self, condition: impl IntoCondition) -> laravel::Result<Condition> {
        self.exists(self.related_query().filter(condition))
    }

    pub(crate) fn count(&self, query: Builder<N>) -> laravel::Result<Expr> {
        self.check()?;
        support::count(query, &self.foreign, P::META.table, &self.local)
    }

    /// Inserts a related row of `parent`, as compoships' `create`: `fill` sets its columns, and the
    /// foreign key replaces any value `fill` set for the same column.
    pub(crate) async fn create(
        &self,
        parent: &P,
        fill: impl FnOnce(Values) -> Values,
    ) -> laravel::Result<N> {
        let key = self.parent_key(parent)?;
        let values = model::with_key(fill(model::timestamps::<N>()), &self.foreign, &key);
        model::insert(values).await
    }

    /// Writes `parent`'s key into `related`'s foreign columns, as compoships' `save`.
    pub(crate) async fn save(&self, parent: &P, related: &mut N) -> laravel::Result<()> {
        let key = self.parent_key(parent)?;
        model::update(related, model::with_key(Values::new(), &self.foreign, &key)).await
    }

    /// The `after_creating` callback that creates `children` for each parent a factory creates.
    pub(crate) fn creating(
        &self,
        children: Many<N>,
    ) -> impl Fn(P) -> std::pin::Pin<Box<dyn Future<Output = laravel::Result<()>> + Send>>
    + Send
    + Sync
    + 'static {
        let relation = self.clone();
        move |parent: P| {
            let relation = relation.clone();
            let children = children.clone();
            Box::pin(async move {
                let key = relation.parent_key(&parent)?;
                for mut child in children.create().await? {
                    model::update(
                        &mut child,
                        model::with_key(Values::new(), &relation.foreign, &key),
                    )
                    .await?;
                }
                Ok(())
            })
        }
    }
}

impl<P: Model, N: Model> Clone for HasOneOrMany<P, N> {
    fn clone(&self) -> Self {
        Self {
            related: self.related,
            foreign: self.foreign.clone(),
            local: self.local.clone(),
            constraints: self.constraints.clone(),
            marker: PhantomData,
        }
    }
}
