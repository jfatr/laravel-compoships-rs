//! `hasOne`, `hasMany` and `belongsTo` relations on composite (multi-column) keys for
//! [laravel-rust](https://docs.rs/laravel-rust) models, ported from
//! [`awobaz/compoships`](https://github.com/topclaudy/compoships).
//!
//! A user is responsible for the tasks of one category inside their team, so a task belongs to the
//! user whose `team_id` *and* `category_id` it holds:
//!
//! ```no_run
//! use laravel::model::model;
//! use laravel_compoships::{BelongsTo, HasMany, belongs_to, has_many};
//!
//! #[model]
//! pub struct User {
//!     pub id: i64,
//!     pub team_id: i64,
//!     pub category_id: i64,
//! }
//!
//! #[model]
//! pub struct Task {
//!     pub id: i64,
//!     pub team_id: i64,
//!     pub category_id: i64,
//!     pub title: String,
//! }
//!
//! impl User {
//!     pub fn tasks() -> HasMany<User, Task> {
//!         has_many(Task::query, ["team_id", "category_id"], ["team_id", "category_id"])
//!     }
//! }
//!
//! impl Task {
//!     pub fn user() -> BelongsTo<Task, User> {
//!         belongs_to(User::query, ["team_id", "category_id"], ["team_id", "category_id"])
//!     }
//! }
//!
//! # async fn example() -> laravel::Result<()> {
//! let user = User::query().first_or_fail().await?;
//! let tasks: Vec<Task> = User::tasks().get(&user).await?;
//!
//! let users = User::query().get().await?;
//! let tasks: Vec<Vec<Task>> = User::tasks().eager_load(&users).await?;
//!
//! let busy = User::query().filter(User::tasks().exists()?).get().await?;
//! let task = User::tasks()
//!     .create(&user, |values| values.set("title", "Write the README"))
//!     .await?;
//! let owner: Option<User> = Task::user().get(&task).await?;
//! # Ok(()) }
//! ```
//!
//! laravel-rust 0.5 keeps its relation registry (`with`, `with_where`, `with_required`, `has`,
//! `load`, `load_where`) to the relations that `#[model]` generates, so these relations load through
//! their own methods: `get`, `eager_load`, `eager_load_with` and `exists`.
//!
//! [`CompositeKey`], [`KeyTuple`] and [`KeyPart`] are public so another crate can take composite
//! keys, as has-many-deep takes compoships' arrays of columns.

mod belongs_to;
mod has;
mod has_one_or_many;
mod support;

pub use crate::belongs_to::{BelongsTo, belongs_to};
pub use crate::has::{Creating, HasMany, HasOne, has_many, has_one};
pub use crate::support::{CompositeKey, IntoCompositeKey, KeyPart, KeyTuple};

/// The README's examples, compiled as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
