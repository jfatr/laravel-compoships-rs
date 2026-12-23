//! Every scenario on a real PostgreSQL server. Ignored by default:
//!
//! ```sh
//! COMPOSHIPS_TEST_POSTGRES_URL=postgres://postgres:secret@127.0.0.1/compoships \
//!   cargo test --features database-postgres --test postgres -- --ignored --test-threads=1
//! ```
//!
//! Each test wipes the URL's database and seeds the fixture's rows.

#![cfg(feature = "database-postgres")]
#![allow(missing_docs)]

mod common;

use common::*;
use laravel::Application;

fn url() -> String {
    std::env::var("COMPOSHIPS_TEST_POSTGRES_URL")
        .expect("set COMPOSHIPS_TEST_POSTGRES_URL to run the PostgreSQL tests")
}

fn postgres() -> Application {
    app("postgres", &url())
}

scenario_tests!(
    #[ignore = "needs COMPOSHIPS_TEST_POSTGRES_URL"]
    app = postgres
);

#[laravel::test(app = common::lost_connection::app)]
#[ignore = "needs COMPOSHIPS_TEST_POSTGRES_URL"]
async fn writes_survive_a_lost_connection() -> laravel::Result<()> {
    common::lost_connection::writes(&url()).await
}

#[laravel::test(app = common::lost_connection::app)]
#[ignore = "needs COMPOSHIPS_TEST_POSTGRES_URL"]
async fn reads_survive_a_lost_connection() -> laravel::Result<()> {
    common::lost_connection::reads(&url()).await
}
