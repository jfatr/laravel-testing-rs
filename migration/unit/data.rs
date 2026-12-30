// The process that makes the rows of the factories of `suite test` (`[data]`), over the models that models.php
// writes from the application in PHP. One of them serves all the PHP processes of a run.
//
// A PHP process sends it, once, the socket of its own connection to PostgreSQL, and then one request for each
// step such as `Issue::factory()->create()`. While Rust works, PHP waits for the answer, so both take turns on
// one session: the rows are in the transaction of the case, PHP sees them, and its rollback takes them away.
use super::*;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// What the evaluator asks of the case around it. Here there is a request alone.
pub mod browser_data {
    use super::*;

    pub fn origin() -> String {
        String::new()
    }

    pub fn acting_as(_: &Value, _: &rust_backend::data::TypedModel) -> Result<()> {
        Err("needs PHP (actingAs())".into())
    }

    pub fn clock(_: Option<laravel::time::Timestamp>) -> Result<()> {
        Err("needs PHP (the clock of the test)".into())
    }
}

type Io<T> = std::io::Result<T>;

fn broken(what: &str) -> std::io::Error {
    std::io::Error::other(what.to_owned())
}

// --- The session of PHP ----------------------------------------------------------

/// A message of PostgreSQL: a type byte and a length that counts itself.
async fn message(stream: &mut (impl AsyncReadExt + Unpin)) -> Io<Vec<u8>> {
    let mut message = vec![0; 5];
    stream.read_exact(&mut message).await?;
    let length = u32::from_be_bytes([message[1], message[2], message[3], message[4]]) as usize;
    message.resize(length.checked_add(1).filter(|length| *length >= 5).ok_or_else(|| broken("a message without its length"))?, 0);
    stream.read_exact(&mut message[5..]).await?;
    Ok(message)
}

fn written(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut message = vec![kind];
    message.extend((body.len() as u32 + 4).to_be_bytes());
    message.extend(body);
    message
}

/// The session that PHP lent, and what Rust did on it.
struct Session {
    /// None after PHP leaves: PostgreSQL ends a session, and its locks, when nobody has its socket open.
    server: Option<TcpStream>,
    /// How many transactions of Rust are open: each one is a savepoint in that of PHP.
    depth: usize,
    /// The columns of each INSERT of this request, by table.
    inserted: Vec<(String, Vec<String>)>,
    /// The first thing that PostgreSQL refused in this request.
    refused: Option<String>,
}

impl Session {
    fn server(&mut self) -> Io<&mut TcpStream> {
        self.server.as_mut().ok_or_else(|| broken("PHP left"))
    }
}

/// Rust's turn on the session: PHP holds the lock while no request runs.
type Shared = Arc<tokio::sync::Mutex<Session>>;

/// Answers a connection of laravel-rust from the session of PHP, which is authenticated already.
async fn relay(mut client: TcpStream, session: Shared) -> Io<()> {
    let length = client.read_u32().await? as usize;
    if !(8..=10_000).contains(&length) {
        return Err(broken("a connection without its start"));
    }
    client.read_exact(&mut vec![0; length - 4]).await?;
    let mut greeting = written(b'R', &0u32.to_be_bytes());
    for (name, value) in [("server_version", "14.0"), ("client_encoding", "UTF8"), ("standard_conforming_strings", "on")] {
        greeting.extend(written(b'S', format!("{name}\0{value}\0").as_bytes()));
    }
    greeting.extend(written(b'K', &[0; 8]));
    greeting.extend(written(b'Z', b"I"));
    client.write_all(&greeting).await?;
    loop {
        // All the messages of a turn, up to the one that asks for the answers.
        let mut turn = Vec::new();
        let mut last = loop {
            let next = message(&mut client).await?;
            match next[0] {
                b'X' => return Ok(()),
                b'Q' | b'S' => break next,
                _ => turn.push(next),
            }
        };
        let mut session = session.lock().await;
        if last[0] == b'Q' {
            let sql = String::from_utf8_lossy(&last[5..last.len() - 1]).trim().to_owned();
            // The time zone of the session is PHP's.
            if sql.to_ascii_uppercase().starts_with("SET TIME ZONE") {
                let mut answer = written(b'C', b"SET\0");
                answer.extend(written(b'Z', b"T"));
                client.write_all(&answer).await?;
                continue;
            }
            let depth = session.depth;
            let own = match sql.to_ascii_uppercase().split([' ', ';']).next().unwrap_or_default() {
                "BEGIN" | "START" => {
                    session.depth += 1;
                    Some(format!("SAVEPOINT laravel_test_data_{}", depth + 1))
                }
                "COMMIT" if depth > 0 => {
                    session.depth -= 1;
                    Some(format!("RELEASE SAVEPOINT laravel_test_data_{depth}"))
                }
                "ROLLBACK" if depth > 0 && !sql.to_ascii_uppercase().starts_with("ROLLBACK TO") => {
                    session.depth -= 1;
                    Some(format!("ROLLBACK TO SAVEPOINT laravel_test_data_{depth}; RELEASE SAVEPOINT laravel_test_data_{depth}"))
                }
                // Never the transaction of PHP.
                "COMMIT" | "ROLLBACK" if depth == 0 => Some("SELECT 1/0 AS \"the transaction is of PHP\"".to_owned()),
                _ => None,
            };
            if let Some(own) = own {
                last = written(b'Q', format!("{own}\0").as_bytes());
            }
        }
        for message in &mut turn {
            if message[0] == b'P' {
                wall_clock(message);
                if let Some(insert) = inserted(&message[5..]) {
                    session.inserted.push(insert);
                }
            }
            session.server()?.write_all(message).await?;
        }
        session.server()?.write_all(&last).await?;
        loop {
            let answer = message(session.server()?).await?;
            if answer[0] == b'E' && session.refused.is_none() {
                session.refused = answer[5..].split(|byte| *byte == 0).find_map(|field| field.strip_prefix(b"M")).map(|text| String::from_utf8_lossy(text).into_owned());
            }
            client.write_all(&answer).await?;
            if answer[0] == b'Z' {
                break;
            }
        }
    }
}

/// Leaves to PostgreSQL the type of the instants of a Parse message, which is the one of their column. laravel-rust
/// means a session in UTC, and this one has the zone of PHP: an instant for a column without a zone, which holds
/// the date and time that Eloquent writes, would take that zone away.
fn wall_clock(parse: &mut [u8]) {
    const TIMESTAMPTZ: [u8; 4] = 1184u32.to_be_bytes();
    // The type and the length, two texts that end in zero, and the number of the types.
    let Some(sql) = parse.iter().skip(5).position(|byte| *byte == 0).map(|end| end + 6) else { return };
    let Some(types) = parse.iter().skip(sql).position(|byte| *byte == 0).map(|end| sql + end + 3) else { return };
    for kind in parse.get_mut(types..).unwrap_or_default().chunks_exact_mut(4) {
        if kind == TIMESTAMPTZ {
            kind.fill(0);
        }
    }
}

/// The table and the columns of `INSERT INTO "table" ("a", "b")` in a Parse message: the name of the
/// statement, and its SQL.
fn inserted(parse: &[u8]) -> Option<(String, Vec<String>)> {
    let sql = std::str::from_utf8(parse.split(|byte| *byte == 0).nth(1)?).ok()?;
    let (table, rest) = sql.strip_prefix("INSERT INTO ")?.split_once(" (")?;
    let (columns, _) = rest.split_once(')')?;
    Some((table.replace('"', ""), columns.split(',').map(|column| column.trim().trim_matches('"').to_owned()).collect()))
}

/// Runs statements of this process itself, in Rust's turn.
async fn run(session: &Shared, sql: &str) -> Result<()> {
    let mut session = session.lock().await;
    session.server()?.write_all(&written(b'Q', format!("{sql}\0").as_bytes())).await?;
    let mut failed = false;
    loop {
        let answer = message(session.server()?).await?;
        failed |= answer[0] == b'E';
        if answer[0] == b'Z' {
            break;
        }
    }
    if failed { Err(format!("PostgreSQL refused {sql}").into()) } else { Ok(()) }
}

// --- The events of the models ------------------------------------------------------

/// The PHP of the request that this thread answers.
struct Asking {
    php: UnixStream,
    session: Shared,
}

thread_local! {
    static ASKING: std::cell::RefCell<Option<Asking>> = const { std::cell::RefCell::new(None) };
}

/// Runs the events of a row in PHP, in its turn on the session: the columns that they changed.
fn events(event: &str, class: &str, columns: &[(String, Value)]) -> Result<Vec<(String, Value)>> {
    let columns = columns.iter().map(|(name, value)| Ok(serde_json::json!([name, json_of(value, &[])?]))).collect::<Result<Vec<_>>>()?;
    let answer = ASKING.with_borrow_mut(|asking| -> Result<serde_json::Value> {
        let asking = asking.as_mut().ok_or("no PHP asks for this row")?;
        let turn = rust_backend::wait(asking.session.lock());
        answer(&mut asking.php, &serde_json::json!({"event": event, "class": class, "columns": columns}))?;
        let answer = read(&mut asking.php)?.ok_or("PHP left")?;
        drop(turn);
        Ok(answer)
    })?;
    if let Some(error) = answer["error"].as_str() {
        return Err(format!("the events of {class} in PHP: {error}").into());
    }
    let Array(changed) = value_of(&answer["columns"])? else { return Err("PHP said no columns".into()) };
    changed.into_iter().map(|(name, value)| Ok((rust_backend::string(&name)?, value))).collect()
}

/// What the columns of a model store for a value that a test gives to one, when a cast or a mutator of the
/// application decides it.
pub fn stored(class: &str, column: &str, value: Value) -> Result<Vec<(String, Value)>> {
    events("set", class, &[(column.to_owned(), value)])
}

/// The hash that a factory of PHP keeps in a static property, which is the one of its whole process.
fn password(plain: &str, property: &str) -> Option<String> {
    thread_local! {
        static KNOWN: std::cell::RefCell<HashMap<String, String>> = std::cell::RefCell::new(HashMap::new());
    }
    if let Some(hash) = KNOWN.with_borrow(|known| known.get(property).cloned()) {
        return Some(hash);
    }
    let (_, hash) = events("password", property, &[("password".to_owned(), crate::text(plain))]).ok()?.pop()?;
    let hash = rust_backend::string(&hash).ok()?;
    KNOWN.with_borrow_mut(|known| known.insert(property.to_owned(), hash.clone()));
    Some(hash)
}

fn failed(error: Box<dyn std::error::Error>) -> laravel::Error {
    laravel::Error::msg(error.to_string())
}

fn backend() -> app::backend::Backend {
    use app::backend::{Backend, Changed, Given};
    use rust_backend::data;
    fn changed(event: &str, given: Given) -> Result<Changed> {
        let table = rust_backend::info(given.class)?.table;
        let columns = data::encoded(table, given.columns)?;
        let changed = events(event, given.class, &columns)?;
        if changed.is_empty() {
            return Ok(Changed::default());
        }
        Ok(Changed { names: changed.iter().map(|(name, _)| name.clone()).collect(), row: Some(data::decoded(table, &changed)?) })
    }
    fn after(given: Given) -> Result<()> {
        let info = rust_backend::info(given.class)?;
        let class = given.class;
        let key = data::encoded(info.table, given.columns)?.pop().ok_or("a row without its key")?.1;
        let row = data::read_key(info, &key)?.ok_or("the row that was made is not there")?;
        let session = ASKING.with_borrow(|asking| asking.as_ref().map(|asking| asking.session.clone())).ok_or("no PHP asks for this row")?;
        let inserted = rust_backend::wait(session.lock()).inserted.clone();
        events("after", class, &written_columns(info, &row, &inserted)).map(drop)
    }
    Backend {
        making: |given| Box::pin(std::future::ready(changed("making", given).map_err(failed))),
        before: |given| Box::pin(std::future::ready(changed("before", given).map_err(failed))),
        after: |given| Box::pin(std::future::ready(after(given).map_err(failed))),
        password,
    }
}

/// PHP's model has the key and the columns that it wrote, and not what the database gave to the others.
fn written_columns(info: &rust_backend::ModelInfo, row: &[(String, Value)], inserted: &[(String, Vec<String>)]) -> Vec<(String, Value)> {
    let wrote = inserted.iter().rev().find(|(name, _)| name == info.table).map(|(_, columns)| columns);
    row.iter().filter(|(name, _)| name == info.key || wrote.is_none_or(|wrote| wrote.contains(name))).cloned().collect()
}

// --- The requests ----------------------------------------------------------------

/// The sockets that PHP sends with its first byte: all those of its process. The one of its connection has
/// the local port that PostgreSQL sees.
fn received(php: &UnixStream, port: u16) -> Io<std::net::TcpStream> {
    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
    let mut space = [std::mem::MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(250))];
    let mut ancillary = RecvAncillaryBuffer::new(&mut space);
    let mut byte = [0; 1];
    recvmsg(php, &mut [std::io::IoSliceMut::new(&mut byte)], &mut ancillary, RecvFlags::empty())?;
    let sockets: Vec<OwnedFd> = ancillary.drain().filter_map(|one| if let RecvAncillaryMessage::ScmRights(sockets) = one { Some(sockets) } else { None }).flatten().collect();
    sockets
        .into_iter()
        .map(std::net::TcpStream::from)
        .find(|socket| socket.peer_addr().is_ok() && socket.local_addr().is_ok_and(|address| address.port() == port))
        .ok_or_else(|| broken("PHP sent no socket of its connection"))
}

fn read(php: &mut UnixStream) -> Io<Option<serde_json::Value>> {
    let mut length = [0; 4];
    match php.read_exact(&mut length) {
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        other => other?,
    }
    let mut body = vec![0; u32::from_be_bytes(length) as usize];
    php.read_exact(&mut body)?;
    Ok(Some(serde_json::from_slice(&body)?))
}

fn answer(php: &mut UnixStream, value: &serde_json::Value) -> Io<()> {
    let body = value.to_string().into_bytes();
    let mut message = (body.len() as u32).to_be_bytes().to_vec();
    message.extend(body);
    php.write_all(&message)
}

/// The objects that PHP keeps for the request, by their place: Rust only gives them back. Above the handles
/// of `objects`.
const HELD: u64 = 1 << 51;

/// A value of the test: `{"model": [class, columns]}` is a model, and `{"array": [[key, value]...]}` an array.
fn value_of(json: &serde_json::Value) -> Result<Value> {
    use serde_json::Value as Json;
    Ok(match json {
        Json::Null => Null,
        Json::Bool(value) => Bool(*value),
        Json::Number(number) => number.as_i64().map_or_else(|| Float(number.as_f64().unwrap_or_default()), Int),
        Json::String(text) => Text(text.clone().into_bytes()),
        Json::Object(entry) if entry.contains_key("held") => Object(HELD + entry["held"].as_u64().ok_or("an object without its place")?),
        Json::Object(entry) => {
            if let Some(Json::Array(parts)) = entry.get("model") {
                let class = parts.first().and_then(Json::as_str).ok_or("a model without its class")?.to_owned();
                let Some(Array(columns)) = parts.get(1).map(value_of).transpose()? else { return Err("a model without its columns".into()) };
                let attributes = columns.into_iter().map(|(name, value)| Ok((rust_backend::string(&name)?, value))).collect::<Result<Vec<_>>>()?;
                rust_backend::remember(rust_backend::Model { class, original: attributes.clone(), attributes, exists: true })
            } else {
                let items = entry.get("array").and_then(Json::as_array).ok_or("a value of no known kind")?;
                Array(items.iter().map(|item| Ok((value_of(&item[0])?, value_of(&item[1])?))).collect::<Result<_>>()?)
            }
        }
        Json::Array(_) => return Err("a list outside of an array".into()),
    })
}

fn json_of(value: &Value, inserted: &[(String, Vec<String>)]) -> Result<serde_json::Value> {
    if let Some(made) = rust_backend::model(value) {
        let info = rust_backend::info(&made.class)?;
        let columns = written_columns(info, &made.attributes, inserted).iter().map(|(name, value)| Ok(serde_json::json!([name, json_of(value, inserted)?]))).collect::<Result<Vec<_>>>()?;
        return Ok(serde_json::json!({"model": [made.class, columns]}));
    }
    if let Some(items) = rust_backend::data::objects::collection(value) {
        // PHP takes the class of the collection from its first model.
        return match &items {
            Array(rows) if rows.first().is_some_and(|(_, row)| rust_backend::model(row).is_some()) => json_of(&items, inserted),
            _ => Err("needs PHP (a collection without models)".into()),
        };
    }
    Ok(match value {
        Object(id) if *id >= HELD => serde_json::json!({"held": id - HELD}),
        Null => serde_json::json!(null),
        Bool(value) => serde_json::json!(value),
        Int(value) => serde_json::json!(value),
        Float(value) => serde_json::json!(value),
        Text(bytes) => serde_json::json!(std::str::from_utf8(bytes)?),
        Array(items) => serde_json::json!({"array": items.iter().map(|(key, value)| Ok(serde_json::json!([json_of(key, inserted)?, json_of(value, inserted)?]))).collect::<Result<Vec<_>>>()?}),
        other => return Err(format!("needs PHP (the answer {})", crate::shown(other)).into()),
    })
}

/// Closes this process's side of the connection of PHP, however its turn ends.
struct Leaving {
    session: Shared,
    relays: tokio::task::JoinHandle<()>,
}

impl Drop for Leaving {
    fn drop(&mut self) {
        self.relays.abort();
        rust_backend::block_on(self.session.lock()).server = None;
    }
}

/// One PHP process, until it ends.
fn serve(mut php: UnixStream) -> Result<()> {
    let hello = read(&mut php)?.ok_or("PHP left")?;
    let port = u16::try_from(hello["port"].as_u64().ok_or("PHP said no port")?)?;
    let server = received(&php, port)?;
    let key = hello["key"].as_str().unwrap_or_default().to_owned();
    // Those of the driver of PHP are the same: both processes have one open socket.
    server.set_nonblocking(true)?;
    let (session, url, relays) = rust_backend::block_on(async {
        let session: Shared = Arc::new(tokio::sync::Mutex::new(Session { server: Some(TcpStream::from_std(server)?), depth: 0, inserted: Vec::new(), refused: None }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        // A case ends with DISCARD ALL, which takes the prepared statements that the driver would remember.
        let url = format!("postgres://php@{}/php?sslmode=disable&statement_cache_capacity=0", listener.local_addr()?);
        let lent = session.clone();
        let relays = tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let _ = client.set_nodelay(true);
                tokio::spawn(relay(client, lent.clone()));
            }
        });
        Ok::<_, std::io::Error>((session, url, relays))
    })?;
    let _end = Leaving { session: session.clone(), relays };
    ASKING.set(Some(Asking { php: php.try_clone()?, session: session.clone() }));
    let app = rust_backend::block_on(async {
        laravel::Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_events(|events, _| {
                events.discover("laravel_test_models");
            })
            .with_envs([("DATABASE_URL", url.as_str()), ("APP_KEY", key.as_str()), ("DB_MAX_CONNECTIONS", "2")])
            .create()
    });
    answer(&mut php, &serde_json::json!({"ready": true}))?;
    loop {
        // PHP's turn: a message that laravel-rust sends late, such as the end of a statement, waits.
        let turn = rust_backend::block_on(session.clone().lock_owned());
        let request = read(&mut php)?;
        drop(turn);
        let Some(request) = request else { return Ok(()) };
        let reply = made(&app, &session, &request).unwrap_or_else(|why| serde_json::json!({"php": why.to_string()}));
        // What is still on its way goes before PHP uses the session.
        drop(rust_backend::block_on(session.lock()));
        answer(&mut php, &reply)?;
    }
}

fn made(app: &laravel::Application, session: &Shared, request: &serde_json::Value) -> Result<serde_json::Value> {
    rust_backend::block_on(async {
        let mut one = session.lock().await;
        one.inserted.clear();
        one.refused = None;
        drop(one);
        run(session, "SAVEPOINT laravel_test_data").await
    })?;
    match request["now"].as_str() {
        Some(now) => app.travel_to(now.parse::<laravel::time::Timestamp>()?),
        None => app.travel_back(),
    };
    let reply = std::sync::Mutex::new(None);
    let outcome = rust_backend::served("data", &|_| app.clone(), &[], &|| {
        let step = request["step"].as_u64().ok_or("no step")? as usize;
        let args = request["args"].as_array().ok_or("no arguments")?.iter().map(value_of).collect::<Result<Vec<_>>>()?;
        let value = rust_backend::step(step, args)?;
        let inserted = rust_backend::wait(session.lock()).inserted.clone();
        *reply.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(json_of(&value, &inserted)?);
        Ok(())
    });
    let refused = rust_backend::block_on(session.lock()).refused.clone();
    let why = match outcome {
        Ok(Ok(())) => None,
        Ok(Err(error)) => Some(refused.map_or_else(|| error.to_string(), |refused| format!("PostgreSQL: {refused}"))),
        Err(_) => Some("the models in Rust panicked".to_owned()),
    };
    let end = if why.is_some() { "ROLLBACK TO SAVEPOINT laravel_test_data; RELEASE SAVEPOINT laravel_test_data" } else { "RELEASE SAVEPOINT laravel_test_data" };
    rust_backend::block_on(async {
        session.lock().await.depth = 0;
        run(session, end).await
    })?;
    match (why, reply.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner)) {
        (None, Some(value)) => Ok(serde_json::json!({"value": value})),
        (why, _) => Err(why.unwrap_or_else(|| "no value".to_owned()).into()),
    }
}

pub fn main() -> Result<()> {
    let path = std::env::args().nth(1).ok_or("the path of the socket")?;
    let listener = UnixListener::bind(&path)?;
    let _ = app::backend::BACKEND.set(backend());
    // The command that started this one holds its input: this process ends with it.
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        std::process::exit(0);
    });
    // A panic of the models sends the step to PHP, which says what is wrong with it.
    if std::env::var_os("LARAVEL_TESTING_RS_DATA_DEBUG").is_none() {
        std::panic::set_hook(Box::new(|_| {}));
    }
    println!("ready");
    for php in listener.incoming() {
        let php = php?;
        std::thread::Builder::new().stack_size(16 << 20).spawn(move || {
            if let Err(error) = serve(php) {
                eprintln!("the data in Rust: {error}");
            }
        })?;
    }
    Ok(())
}
