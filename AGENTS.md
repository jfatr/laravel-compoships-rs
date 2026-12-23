# Conventions for laravel-compoships

This crate is a package for [laravel-rust](https://docs.rs/laravel-rust), a port of
[`awobaz/compoships`](https://github.com/topclaudy/compoships). It follows the conventions of Spatie's
laravel-rust packages (`spatie-laravel-query-builder`, `spatie-laravel-permission`) and of the framework
itself. Review every change against these rules.

## Rust API

1. Follow the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/).
2. Every public type implements `Debug` (the `missing_debug_implementations` lint enforces it).
3. Every public item has documentation (`missing_docs`). A public function whose result fails documents
   its failures in an `# Errors` section (`clippy::missing_errors_doc`, part of `clippy::pedantic`).
4. Expected failures return `laravel::Error`, never panic: a relation whose keys have a different
   number of columns, or name a column the model doesn't have, fails when it runs. A panic is
   acceptable only for a broken invariant of this crate, with `unreachable!` and the reason.
5. No `unsafe` (`unsafe_code = "forbid"`).
6. Name the API after compoships' where Rust allows it: `has_many`, `has_one`, `belongs_to`,
   `associate`, `dissociate`, `save`, `save_many`, `create`, `foreign_key`, `owner_key`, ...

## laravel-rust

7. Depend on `laravel-rust` with a caret requirement (`version = "0.5"`), never an exact pin (`=0.5.x`):
   an exact pin cannot be combined with applications on a newer patch.
8. Use the framework's public facade (`laravel::…`), never `laravel-rust-database` directly and never a
   `#[doc(hidden)]` item (`__name`, `CreateBuilder`, `AnyRelation`). The relation registry (`with`,
   `has`, `load`) only knows the relations `#[model]` generates, so these relations load through
   their own methods (`get`, `eager_load`, `exists`).
9. Writes by column name go through `Values` on a query of the model's table (`src/support/model.rs`),
   because the builders that set a column by name are hidden. Every such write is documented as
   running no hooks and dispatching no event, and runs with its read back in one transaction on the
   model's connection: the framework repeats a query that loses its connection outside a transaction.

## Shared primitives

10. Composite-key primitives (key columns, key values, the conditions on them, the correlated
    subqueries of `has`) live in `src/support/` only, so they can move to a shared crate later.
    Sibling ports (`laravel-has-many-deep-rs`, `laravel-belongs-to-through-rs`, ...) solve the same
    problems: read their code before inventing another approach. `CompositeKey`, `KeyTuple` and
    `KeyPart` are public API that another crate may depend on; change them with care.

## Behaviour

11. Behaviour follows compoships unless the README's comparison table says otherwise. In particular,
    NULL parts: a lazy or eager load matches a NULL part with `is null`; an all-NULL key relates no
    row; `has`/`whereHas` compare with `=`, so a NULL part matches nothing.

## Tests and docs

12. A bug fix comes with a regression test. Integration tests run a real laravel-rust application on
    in-memory SQLite (`tests/common`); every scenario also runs on PostgreSQL and MySQL
    (`tests/postgres.rs`, `tests/mysql.rs`, ignored unless their URL is set). Those two also lose the
    connection during each write (`tests/common/lost_connection.rs`); a new write gets a case there.
13. A change to the public API updates the README example and the comparison table.
14. `Cargo.lock` stays committed, including for this library, so CI and advisory checks are
    reproducible.
15. Nothing is pushed or published without the maintainer's say-so; `cargo publish --dry-run` only
    checks that the package builds.
16. Commits, code, docs and the README are in English.
17. `scripts/check` must pass: formatting, clippy with `-D warnings`, tests, doctests, docs with
    `-D warnings`, and `cargo publish --dry-run`.
