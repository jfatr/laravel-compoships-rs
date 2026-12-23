//! laravel-rust 0.5 runs a query again when its connection drops, except inside a transaction. A
//! repeated read changes nothing, but a repeated insert adds a second row, and a repeated update that
//! moves a row to another primary key no longer finds it. So every write of a relation runs in one
//! transaction, and this loses the connection at each message of each write to check it. SQLite has no
//! connection to lose.
//!
//! The application doesn't use `refresh_database`: it runs each test in a transaction, where the
//! framework repeats nothing.

use std::fmt::Debug;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use laravel::Application;
use laravel::config::database::ConnectionConfig;
use laravel::db::{self, Values};
use laravel::model::model;
use laravel::str::Uuid;
use laravel_compoships::{BelongsTo, HasMany, belongs_to, has_many};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[model(connection = "proxied")]
#[derive(PartialEq)]
pub struct Dock {
    pub id: i64,
    pub site_id: Option<i64>,
    pub bay_id: Option<i64>,
}

#[model(connection = "proxied")]
#[derive(PartialEq)]
pub struct Crate {
    pub id: i64,
    pub site_id: Option<i64>,
    pub bay_id: Option<i64>,
}

/// A model whose key the application generates.
#[model(connection = "proxied")]
#[derive(PartialEq)]
pub struct Label {
    pub id: Uuid,
    pub site_id: Option<i64>,
    pub bay_id: Option<i64>,
}

const KEY: [&str; 2] = ["site_id", "bay_id"];

fn crates() -> HasMany<Dock, Crate> {
    has_many(Crate::query, KEY, KEY).constrain(|query| query.order_by(Crate::id))
}

fn labels() -> HasMany<Dock, Label> {
    has_many(Label::query, KEY, KEY)
}

fn dock() -> BelongsTo<Crate, Dock> {
    belongs_to(Dock::query, KEY, KEY)
}

pub fn app() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("DB_CONNECTION", "sqlite")
        .with_env("DATABASE_URL", "sqlite::memory:")
        .create()
}

/// A proxy in front of the database server that can lose a reply: the server runs what it was sent,
/// and the connection closes before the client hears about it.
#[derive(Clone, Default)]
struct Proxy(Arc<Mutex<Fault>>);

#[derive(Default)]
struct Fault {
    /// How many messages go through before the reply to one is lost.
    countdown: Option<usize>,
    /// The message whose reply was lost.
    lost: Option<Vec<u8>>,
}

impl Proxy {
    fn fault(&self) -> MutexGuard<'_, Fault> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lose the reply to the `message`th message from now, counting from 1.
    fn lose_reply_to(&self, message: usize) {
        *self.fault() = Fault {
            countdown: Some(message),
            lost: None,
        };
    }

    /// The message whose reply was lost, if that many were sent, and stop counting.
    fn lost(&self) -> Option<String> {
        let fault = std::mem::take(&mut *self.fault());
        fault
            .lost
            .map(|sent| String::from_utf8_lossy(&sent).into_owned())
    }

    /// Whether the reply to `sent` is the one to lose.
    fn loses(&self, sent: &[u8]) -> bool {
        let mut fault = self.fault();
        match &mut fault.countdown {
            None => false,
            Some(1) => {
                *fault = Fault {
                    countdown: None,
                    lost: Some(sent.to_vec()),
                };
                true
            }
            Some(countdown) => {
                *countdown -= 1;
                false
            }
        }
    }

    async fn serve(self, mut client: TcpStream, server: String) -> std::io::Result<()> {
        let mut server = TcpStream::connect(server).await?;
        let (mut from_client, mut from_server) = (vec![0; 65536], vec![0; 65536]);
        loop {
            tokio::select! {
                read = client.read(&mut from_client) => {
                    let sent = &from_client[..read?];
                    if sent.is_empty() {
                        return Ok(());
                    }
                    let loses = self.loses(sent);
                    server.write_all(sent).await?;
                    if loses {
                        // The server replies once it has run the message, a commit included.
                        tokio::time::timeout(Duration::from_secs(10), server.read(&mut from_server))
                            .await
                            .expect("the server replies to every message")?;
                        return Ok(());
                    }
                }
                read = server.read(&mut from_server) => {
                    let replied = &from_server[..read?];
                    if replied.is_empty() {
                        return Ok(());
                    }
                    client.write_all(replied).await?;
                }
            }
        }
    }
}

/// `url` pointed at `port` on this machine without TLS, which would hide the messages from the
/// proxy, and the server it named.
fn through(url: &str, port: u16) -> (String, String) {
    let (default_port, plain) = if url.starts_with("mysql") {
        (":3306", "ssl-mode=disabled")
    } else {
        (":5432", "sslmode=disable")
    };
    let start = url.find("://").expect("a URL") + 3;
    let end = url[start..].find('/').map_or(url.len(), |at| start + at);
    let host = url[start..end]
        .rfind('@')
        .map_or(start, |at| start + at + 1);
    let mut server = url[host..end].to_owned();
    if !server.contains(':') {
        server.push_str(default_port);
    }
    let path = url[end..].split('?').next().unwrap_or_default();
    (
        format!("{}127.0.0.1:{port}{path}?{plain}", &url[..host]),
        server,
    )
}

/// The `proxied` connection to the server at `url`, with empty tables.
async fn proxied(url: &str) -> laravel::Result<Proxy> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let (url, server) = through(url, listener.local_addr()?.port());
    let proxy = Proxy::default();
    let serving = proxy.clone();
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            tokio::spawn(serving.clone().serve(client, server.clone()));
        }
    });

    db::manager().add_connection("proxied", ConnectionConfig::new(url));
    let connection = db::connection("proxied")?;
    connection
        .transaction(async |tx| {
            for table in ["docks", "crates", "labels"] {
                tx.schema().drop_if_exists(table).await?;
            }
            for table in ["docks", "crates"] {
                tx.schema()
                    .create(table, |table| {
                        table.id();
                        table.big_integer("site_id").nullable();
                        table.big_integer("bay_id").nullable();
                    })
                    .await?;
            }
            tx.schema()
                .create("labels", |table| {
                    table.uuid("id").primary();
                    table.big_integer("site_id").nullable();
                    table.big_integer("bay_id").nullable();
                })
                .await
        })
        .await?;
    // The database's own keys start past the ids that the test chooses.
    let past = if connection.driver() == db::Driver::Postgres {
        "select setval(pg_get_serial_sequence('crates', 'id'), 1000)"
    } else {
        "alter table crates auto_increment = 1001"
    };
    connection.query(past).unprepared().await?;
    Ok(proxy)
}

async fn drop_tables() -> laravel::Result<()> {
    db::connection("proxied")?
        .query("drop table docks, crates, labels")
        .unprepared()
        .await?;
    Ok(())
}

/// Dock 1, `(1, 10)`, holds crate 1; crate 2, `(2, 20)`, is of no dock.
async fn stock() -> laravel::Result<()> {
    let connection = db::connection("proxied")?;
    for table in ["docks", "crates", "labels"] {
        connection.table(table).delete().await?;
    }
    let row = |id: i64, site: i64, bay: i64| {
        Values::new()
            .set("id", id)
            .set("site_id", site)
            .set("bay_id", bay)
    };
    connection.table("docks").insert([row(1, 1, 10)]).await?;
    connection
        .table("crates")
        .insert([row(1, 1, 10), row(2, 2, 20)])
        .await?;
    Ok(())
}

type Keys = Vec<(Option<i64>, Option<i64>)>;

/// The keys of every crate, with the ids that the test chose, and of every label. A created row's
/// own id is left out, since a sequence doesn't give back the one a rolled back insert took.
async fn stored() -> laravel::Result<(Vec<i64>, Keys, Keys)> {
    let crates = Crate::query().order_by(Crate::id).get().await?;
    let labels = Label::query().get().await?;
    Ok((
        crates
            .iter()
            .map(|row| row.id)
            .filter(|id| *id < 100)
            .collect(),
        crates.iter().map(|row| (row.site_id, row.bay_id)).collect(),
        labels.iter().map(|row| (row.site_id, row.bay_id)).collect(),
    ))
}

/// Run `write` once per message it sends, losing the reply to that message. The database must then
/// be as it was, with a lost connection as the error, or as one whole write leaves it.
async fn loses_each_message_of(
    name: &str,
    proxy: &Proxy,
    write: impl AsyncFn(Dock, Crate) -> laravel::Result<()>,
) -> laravel::Result<()> {
    let read = async || {
        let dock = Dock::find_or_fail(1).await?;
        Ok::<_, laravel::Error>((dock, Crate::find_or_fail(2).await?))
    };
    stock().await?;
    let before = stored().await?;
    let (dock, loose) = read().await?;
    write(dock, loose).await?;
    let after = stored().await?;
    assert_ne!(before, after, "`{name}` writes");

    let (mut commits, mut rollbacks) = (0, 0);
    for message in 1.. {
        stock().await?;
        let (dock, loose) = read().await?;
        proxy.lose_reply_to(message);
        let result = write(dock, loose).await;
        let Some(lost) = proxy.lost() else {
            result?;
            break;
        };
        let context = format!("`{name}` lost the reply to message {message}, {lost:?}: {result:?}");
        let stored = stored().await?;
        match result {
            // The transaction hadn't begun, so the framework began it again.
            Ok(()) => assert_eq!(stored, after, "{context}"),
            Err(error) => {
                assert!(db::is_lost_connection(&error), "{context}");
                if lost.contains("COMMIT") {
                    assert_eq!(stored, after, "{context}");
                    commits += 1;
                } else {
                    assert_eq!(stored, before, "{context}");
                    rollbacks += 1;
                }
            }
        }
    }
    assert_eq!(commits, 1, "`{name}` runs in one transaction");
    assert!(rollbacks > 1, "`{name}` lost {rollbacks} replies before");
    Ok(())
}

/// No write of a relation is applied twice, or reported as failed when it's stored, except when the
/// reply to its commit is what gets lost.
pub async fn writes(url: &str) -> laravel::Result<()> {
    let proxy = proxied(url).await?;
    loses_each_message_of("create", &proxy, async |dock, _| {
        crates().create(&dock, |values| values).await.map(drop)
    })
    .await?;
    loses_each_message_of("create with a generated key", &proxy, async |dock, _| {
        labels().create(&dock, |values| values).await.map(drop)
    })
    .await?;
    loses_each_message_of("save", &proxy, async |dock, mut loose| {
        keeps_model_on_error(&mut loose, async |loose| crates().save(&dock, loose).await).await
    })
    .await?;
    loses_each_message_of(
        "save to another primary key",
        &proxy,
        async |dock, mut loose| {
            let relation =
                has_many::<Dock, Crate>(Crate::query, ["id", "bay_id"], ["bay_id", "site_id"]);
            keeps_model_on_error(&mut loose, async |loose| relation.save(&dock, loose).await).await
        },
    )
    .await?;
    loses_each_message_of("associate", &proxy, async |owner, mut loose| {
        keeps_model_on_error(&mut loose, async |loose| {
            dock().associate(loose, &owner).await
        })
        .await
    })
    .await?;
    loses_each_message_of("dissociate", &proxy, async |_, mut loose| {
        keeps_model_on_error(&mut loose, async |loose| dock().dissociate(loose).await).await
    })
    .await?;
    drop_tables().await
}

/// Run `write` and check that a failed one leaves the model as it was.
async fn keeps_model_on_error<M: Clone + Debug + PartialEq>(
    model: &mut M,
    write: impl AsyncFn(&mut M) -> laravel::Result<()>,
) -> laravel::Result<()> {
    let read = model.clone();
    let result = write(model).await;
    assert_eq!(result.is_err(), *model == read, "{result:?}");
    result
}

/// A load whose connection drops at any message runs again and returns each row once, and in a
/// transaction it fails instead.
pub async fn reads(url: &str) -> laravel::Result<()> {
    let proxy = proxied(url).await?;
    stock().await?;
    let docks = Dock::query().get().await?;
    let loose = Crate::query().order_by(Crate::id).get().await?;
    let mut lost = 0;
    for message in 1.. {
        // A new connection has no prepared statements, so both of a statement's messages go by.
        db::connection("proxied")?.disconnect();
        Dock::query().exists().await?;
        proxy.lose_reply_to(message);
        let eager = crates().eager_load(&docks).await?;
        let lazy = crates().get(&docks[0]).await?;
        let owners = dock().eager_load(&loose).await?;
        let having = Dock::query().filter(crates().exists()?).get().await?;
        let ids = |rows: &[Crate]| rows.iter().map(|row| row.id).collect::<Vec<_>>();
        assert_eq!((ids(&eager[0]), ids(&lazy)), (vec![1], vec![1]));
        assert_eq!(owners, [Some(docks[0].clone()), None]);
        assert_eq!(having, docks);
        if proxy.lost().is_none() {
            break;
        }
        lost += 1;
    }
    assert!(lost >= 4, "four queries lost {lost} replies");

    let in_transaction = db::connection("proxied")?
        .transaction(async |_| {
            proxy.lose_reply_to(1);
            crates().eager_load(&docks).await
        })
        .await;
    assert!(proxy.lost().is_some());
    assert!(in_transaction.is_err(), "repeated in a transaction");
    drop_tables().await
}
