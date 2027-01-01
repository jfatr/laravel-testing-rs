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

    pub const PAGE: bool = true;

    pub fn origin() -> String {
        String::new()
    }

    pub fn acting_as(_: &Value, _: &rust_backend::data::TypedModel) -> Result<()> {
        Err("needs PHP (actingAs())".into())
    }

    pub fn clock(_: Option<laravel::time::Timestamp>) -> Result<()> {
        Err("needs PHP (the clock of the test)".into())
    }

    pub fn configured(_: &[(Value, Value)]) -> Result<()> {
        Err("needs PHP (config([...]) of the application in PHP)".into())
    }

    pub fn hears() -> Result<()> {
        Err("needs PHP (a listener of the application in PHP)".into())
    }

    /// The log of the application is not read here.
    pub fn logs() -> Result<()> {
        Err("needs PHP (the log of the application)".into())
    }

    pub fn logged() -> Result<Vec<(String, Value, Value)>> {
        Ok(Vec::new())
    }

    pub fn forget_logs() {}

    pub fn quiet_reports() {}

    pub fn handled() -> Result<Vec<(String, String, i64)>> {
        Ok(Vec::new())
    }

    pub fn unlike(_: String) {}

    pub fn locale() -> Option<String> {
        None
    }

    pub fn routed() -> Result<()> {
        Err("needs PHP (a route of the test, outside of a browser test)".into())
    }

    /// The connection is that of the PHP process: another one wouldn't see the rows of the case.
    pub fn database() -> Result<String> {
        Err("needs PHP (the schemas of a tenant, outside of a browser test)".into())
    }

    /// A request of the test goes to the application in PHP, which is not here.
    pub struct Asked;

    impl Asked {
        pub fn request(&self, _: laravel::http::Method, _: String) -> Self {
            Self
        }

        pub fn header(self, _: &str, _: impl Into<String>) -> Self {
            self
        }

        pub fn body(self, _: impl Into<Vec<u8>>) -> Self {
            self
        }

        pub fn form(self, _: Vec<(String, String)>) -> Self {
            self
        }

        pub fn send(self) -> Result<(i64, Vec<(Value, Value)>, Vec<u8>)> {
            Err("needs PHP (a request of the test)".into())
        }
    }

    pub fn answers() -> Result<()> {
        Err("needs PHP (Http::fake() of the application in PHP)".into())
    }

    pub fn fake(facade: &str, _: serde_json::Value) -> Result<()> {
        Err(format!("needs PHP ({facade}::fake() of the application in PHP)").into())
    }

    pub fn caught(facade: &str) -> Result<Vec<serde_json::Value>> {
        Err(format!("needs PHP (what {facade}::fake() caught)").into())
    }

    pub fn disk(name: &str) -> Result<()> {
        Err(format!("needs PHP (Storage::fake({name:?}))").into())
    }

    pub fn disk_root(_: Option<&str>) -> Result<std::path::PathBuf> {
        Err("needs PHP (a disk of the application in PHP)".into())
    }

    pub fn disk_urls(_: Option<&str>, _: &str) -> Result<()> {
        Err("needs PHP (a disk of the application in PHP)".into())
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
    /// Each INSERT of this request.
    inserted: Vec<Inserted>,
    /// How many of them PHP knows of.
    told: usize,
    /// The first thing that PostgreSQL refused in this request: its state and what it says.
    refused: Option<(String, String)>,
}

/// A row that Rust wrote: its table, the columns that the INSERT had, and what PostgreSQL gave back of it.
#[derive(Clone)]
struct Inserted {
    table: String,
    columns: Vec<String>,
    row: Vec<(String, Vec<u8>)>,
}

impl Inserted {
    /// Whether it is the row of this key, in the text or the binary format of PostgreSQL.
    fn is(&self, name: &str, key: &Value) -> bool {
        let Some((_, bytes)) = self.row.iter().find(|(column, _)| column == name) else { return false };
        match key {
            Int(key) => {
                *bytes == key.to_be_bytes() || *bytes == key.to_string().into_bytes() || i32::try_from(*key).is_ok_and(|key| *bytes == key.to_be_bytes()) || i16::try_from(*key).is_ok_and(|key| *bytes == key.to_be_bytes())
            }
            Text(key) => bytes == key || bytes.len() == 16 && key.iter().filter(|byte| **byte != b'-').copied().eq(bytes.iter().flat_map(|byte| format!("{byte:02x}").into_bytes())),
            _ => false,
        }
    }
}

impl Session {
    /// The table and the columns of each INSERT that PHP has not heard of.
    fn news(&mut self) -> serde_json::Value {
        let news = self.inserted.iter().skip(self.told).map(|one| serde_json::json!([one.table, one.columns])).collect();
        self.told = self.inserted.len();
        news
    }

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
        let before = session.inserted.len();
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
        let mut names = Vec::new();
        loop {
            let answer = message(session.server()?).await?;
            if answer[0] == b'E' && session.refused.is_none() {
                let field = |kind: &[u8]| answer[5..].split(|byte| *byte == 0).find_map(|field| field.strip_prefix(kind)).map(|text| String::from_utf8_lossy(text).into_owned());
                session.refused = Some((field(b"C").unwrap_or_default(), field(b"M").unwrap_or_default()));
            }
            if answer[0] == b'T' {
                names = row_names(&answer[5..]).unwrap_or_default();
            }
            if answer[0] == b'D' && session.inserted.len() > before {
                let row = names.iter().cloned().zip(row_values(&answer[5..]).unwrap_or_default()).filter_map(|(name, value)| Some((name, value?))).collect();
                if let Some(one) = session.inserted.last_mut() {
                    one.row = row;
                }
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

/// The table and the columns of `insert into "table" ("a", "b")` in a Parse message: the name of the
/// statement, and its SQL.
fn inserted(parse: &[u8]) -> Option<Inserted> {
    let sql = std::str::from_utf8(parse.split(|byte| *byte == 0).nth(1)?).ok()?;
    let into = "insert into ";
    let (table, rest) = sql.get(into.len()..).filter(|_| sql[..into.len()].eq_ignore_ascii_case(into))?.split_once(" (")?;
    let (columns, _) = rest.split_once(')')?;
    Some(Inserted { table: table.replace('"', ""), columns: columns.split(',').map(|column| column.trim().trim_matches('"').to_owned()).collect(), row: Vec::new() })
}

/// The names of a RowDescription: each one ends in zero, and 18 bytes about its type go after it.
fn row_names(mut body: &[u8]) -> Option<Vec<String>> {
    let count = u16::from_be_bytes([*body.first()?, *body.get(1)?]);
    body = &body[2..];
    (0..count)
        .map(|_| {
            let end = body.iter().position(|byte| *byte == 0)?;
            let name = String::from_utf8_lossy(&body[..end]).into_owned();
            body = body.get(end + 19..)?;
            Some(name)
        })
        .collect()
}

/// The values of a DataRow, each one with its length before it. None is NULL.
fn row_values(mut body: &[u8]) -> Option<Vec<Option<Vec<u8>>>> {
    let count = u16::from_be_bytes([*body.first()?, *body.get(1)?]);
    body = &body[2..];
    (0..count)
        .map(|_| {
            let (length, rest) = body.split_first_chunk::<4>()?;
            let Ok(length) = usize::try_from(i32::from_be_bytes(*length)) else {
                body = rest;
                return Some(None);
            };
            let value = rest.get(..length)?.to_vec();
            body = &rest[length..];
            Some(Some(value))
        })
        .collect()
}

/// Runs statements of this process itself, in Rust's turn.
async fn run(session: &Shared, sql: &str) -> Result<()> {
    ask(session, sql).await.map(drop)
}

/// The same, with the first value that they give.
async fn ask(session: &Shared, sql: &str) -> Result<Option<String>> {
    let mut session = session.lock().await;
    session.server()?.write_all(&written(b'Q', format!("{sql}\0").as_bytes())).await?;
    let mut failed = false;
    let mut first = None;
    loop {
        let answer = message(session.server()?).await?;
        failed |= answer[0] == b'E';
        if answer[0] == b'D' && first.is_none() {
            first = row_values(&answer[5..]).map(|row| row.into_iter().next().flatten());
        }
        if answer[0] == b'Z' {
            break;
        }
    }
    if failed {
        return Err(format!("PostgreSQL refused {sql}").into());
    }
    Ok(first.flatten().map(String::from_utf8).transpose()?)
}

/// What puts every sequence back where it is now, or None without any: a savepoint doesn't give back the numbers that the
/// rows of a trial took. Those that this user can't read or change stay out.
async fn sequences(session: &Shared) -> Result<Option<String>> {
    const STATES: &str = "SELECT string_agg(format('SELECT %L AS id, last_value, is_called FROM %s', c.oid, c.oid::regclass), ' UNION ALL ') FROM pg_class c \
        WHERE CASE WHEN c.relkind = 'S' AND NOT pg_is_other_temp_schema(c.relnamespace) AND has_schema_privilege(c.relnamespace, 'USAGE') \
        THEN has_sequence_privilege(c.oid, 'SELECT') AND has_sequence_privilege(c.oid, 'UPDATE') ELSE false END";
    let Some(states) = ask(session, STATES).await? else { return Ok(None) };
    ask(session, &format!("SELECT string_agg(format('SELECT setval(%L::regclass, %s, %L)', id, last_value, is_called), ' UNION ALL ') FROM ({states}) AS known")).await
}

// --- The events of the models ------------------------------------------------------

/// The PHP of the request that this thread answers.
struct Asking {
    php: UnixStream,
    session: Shared,
}

thread_local! {
    static ASKING: std::cell::RefCell<Option<Asking>> = const { std::cell::RefCell::new(None) };
    /// Whether this is the trial of a step, and whether it asked for an event already.
    static TRIAL: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// The steps that Rust made whole once, by their code.
static KNOWN: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::LazyLock::new(Default::default);

fn known() -> std::sync::MutexGuard<'static, std::collections::HashSet<String>> {
    KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Runs the events of a row in PHP, in its turn on the session: the columns that they changed.
fn events(event: &str, class: &str, columns: &[(String, Value)]) -> Result<Vec<(String, Value)>> {
    let columns = columns.iter().map(|(name, value)| Ok(serde_json::json!([name, json_of(value, &[])?]))).collect::<Result<Vec<_>>>()?;
    let mut message = serde_json::json!({"event": event, "class": class, "columns": columns});
    if TRIAL.get().is_some() && ["making", "before", "after"].contains(&event) {
        TRIAL.set(Some(true));
        message["rehearse"] = true.into();
    }
    let answer = ASKING.with_borrow_mut(|asking| -> Result<serde_json::Value> {
        let asking = asking.as_mut().ok_or("no PHP asks for this row")?;
        let mut turn = rust_backend::wait(asking.session.lock());
        if TRIAL.get().is_none() {
            message["inserted"] = turn.news();
        }
        answer(&mut asking.php, &message)?;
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
fn written_columns(info: &rust_backend::ModelInfo, row: &[(String, Value)], inserted: &[Inserted]) -> Vec<(String, Value)> {
    let own = || inserted.iter().rev().filter(|one| one.table == info.table);
    let key = row.iter().find(|(name, _)| name == info.key).map(|(_, key)| key);
    let wrote = own().find(|one| key.is_some_and(|key| one.is(info.key, key))).or_else(|| own().next()).map(|one| &one.columns);
    row.iter().filter(|(name, _)| name == info.key || wrote.is_none_or(|wrote| wrote.contains(name))).cloned().collect()
}

// --- The requests ----------------------------------------------------------------

/// The sockets that PHP sends with its first byte: all those of its process. The one of its connection has
/// the local port that PostgreSQL sees. With a proxy or a container between them it sees another one: then it is the
/// only one to the port of the configuration.
fn received(php: &UnixStream, port: u16, to: u16) -> Io<std::net::TcpStream> {
    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
    let mut space = [std::mem::MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(250))];
    let mut ancillary = RecvAncillaryBuffer::new(&mut space);
    let mut byte = [0; 1];
    recvmsg(php, &mut [std::io::IoSliceMut::new(&mut byte)], &mut ancillary, RecvFlags::empty())?;
    let sockets: Vec<OwnedFd> = ancillary.drain().filter_map(|one| if let RecvAncillaryMessage::ScmRights(sockets) = one { Some(sockets) } else { None }).flatten().collect();
    // PHP gives each socket more than once when several of its streams share it.
    let mut open: Vec<_> = sockets.into_iter().map(std::net::TcpStream::from).filter_map(|socket| Some(((socket.peer_addr().ok()?, socket.local_addr().ok()?), socket))).collect();
    open.sort_by_key(|(ends, _)| *ends);
    open.dedup_by_key(|(ends, _)| *ends);
    if let Some(at) = open.iter().position(|((_, own), _)| own.port() == port) {
        return Ok(open.swap_remove(at).1);
    }
    open.retain(|((peer, _), _)| peer.port() == to);
    match open.pop() {
        Some((_, socket)) if open.is_empty() => Ok(socket),
        _ => Err(broken("PHP has no socket, or more than one, that can be the one of its connection to PostgreSQL")),
    }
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

fn json_of(value: &Value, inserted: &[Inserted]) -> Result<serde_json::Value> {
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
    let server = match received(&php, port, hello["to"].as_u64().and_then(|port| u16::try_from(port).ok()).unwrap_or_default()) {
        Ok(server) => server,
        Err(why) => return Ok(answer(&mut php, &serde_json::json!({"php": why.to_string()}))?),
    };
    let key = hello["key"].as_str().unwrap_or_default().to_owned();
    // Those of the driver of PHP are the same: both processes have one open socket.
    server.set_nonblocking(true)?;
    let (session, url, relays) = rust_backend::block_on(async {
        let session: Shared = Arc::new(tokio::sync::Mutex::new(Session { server: Some(TcpStream::from_std(server)?), depth: 0, inserted: Vec::new(), told: 0, refused: None }));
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
    answer(&mut php, &serde_json::json!({"ready": true, "silent": crate::app_facts::SILENT}))?;
    loop {
        // PHP's turn: a message that laravel-rust sends late, such as the end of a statement, waits.
        let turn = rust_backend::block_on(session.clone().lock_owned());
        let request = read(&mut php)?;
        drop(turn);
        let Some(request) = request else { return Ok(()) };
        let reply = made(&app, &session, &request)?;
        // What is still on its way goes before PHP uses the session.
        drop(rust_backend::block_on(session.lock()));
        answer(&mut php, &reply)?;
    }
}

/// The answer to a request: its value, or why PHP has to make the step.
fn made(app: &laravel::Application, session: &Shared, request: &serde_json::Value) -> Result<serde_json::Value> {
    let code = if request["step"] == 20 { request["args"][0].as_str() } else { None };
    if let Some(code) = code.filter(|code| !known().contains(*code)) {
        // PHP would run again the events of a step that Rust leaves in the middle. The first time, a step that has
        // events goes twice: to see that Rust knows all of it, without them, and then for good.
        TRIAL.set(Some(false));
        let reply = attempt(app, session, request);
        let asked = TRIAL.take() == Some(true);
        let reply = reply?;
        // A row can lack here what only its events give.
        let leaves = reply["php"].as_str().is_some_and(|why| rust_backend::is_refusal(why) && !(asked && why.contains("can't create a")));
        if reply.get("php").is_none() || asked && !leaves {
            known().insert(code.to_owned());
        }
        if !asked || leaves {
            return Ok(reply);
        }
    }
    attempt(app, session, request)
}

const UNDO: &str = "ROLLBACK TO SAVEPOINT laravel_test_data; RELEASE SAVEPOINT laravel_test_data";

/// Runs a step, and leaves its rows unless it fails or was a trial of one with events.
fn attempt(app: &laravel::Application, session: &Shared, request: &serde_json::Value) -> Result<serde_json::Value> {
    let begun = rust_backend::block_on(async {
        let mut one = session.lock().await;
        one.inserted.clear();
        one.told = 0;
        one.refused = None;
        drop(one);
        run(session, "SAVEPOINT laravel_test_data").await
    });
    // As in a transaction that a query of the case broke already.
    if let Err(why) = begun {
        return Ok(serde_json::json!({"php": why.to_string()}));
    }
    let before = if TRIAL.get().is_some() { rust_backend::block_on(sequences(session)) } else { Ok(None) };
    let before = match before {
        Ok(before) => before,
        Err(why) => {
            rust_backend::block_on(run(session, UNDO))?;
            return Ok(serde_json::json!({"php": why.to_string()}));
        }
    };
    let reply = std::sync::Mutex::new(None);
    let outcome = rust_backend::served("data", &|_| app.clone(), &[], &|| {
        match request["now"].as_str() {
            Some(now) => app.travel_to(now.parse::<laravel::time::Timestamp>()?),
            None => app.travel_back(),
        };
        let step = request["step"].as_u64().ok_or("no step")? as usize;
        let args = request["args"].as_array().ok_or("no arguments")?.iter().map(value_of).collect::<Result<Vec<_>>>()?;
        let value = rust_backend::step(step, args)?;
        let inserted = rust_backend::wait(session.lock()).inserted.clone();
        *reply.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(json_of(&value, &inserted)?);
        Ok(())
    });
    let refused = rust_backend::block_on(session.lock()).refused.take();
    let reply = match (outcome, reply.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner)) {
        (Ok(Ok(())), Some(value)) => serde_json::json!({"value": value, "inserted": rust_backend::block_on(session.lock()).news()}),
        (Ok(Ok(())), None) => serde_json::json!({"php": "no value"}),
        (Ok(Err(error)), _) => match refused {
            Some((state, why)) => serde_json::json!({"php": format!("PostgreSQL: {why}"), "state": state}),
            None => serde_json::json!({"php": error.to_string()}),
        },
        (Err(_), _) => serde_json::json!({"php": "the models in Rust panicked"}),
    };
    let undo = reply.get("php").is_some() || TRIAL.get() == Some(true);
    let end = if undo { UNDO } else { "RELEASE SAVEPOINT laravel_test_data" };
    rust_backend::block_on(async {
        session.lock().await.depth = 0;
        if let Some(before) = before.filter(|_| undo) {
            run(session, "ROLLBACK TO SAVEPOINT laravel_test_data").await?;
            // One that the case took away fails, and the end undoes the error.
            let _ = run(session, &before).await;
        }
        run(session, end).await
    })?;
    Ok(reply)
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
