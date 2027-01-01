// The connections of an application over one session of PostgreSQL. In PHP, the tables of a tenant are read on the
// connection of the test; laravel-tenancy-rs opens one for each tenant, whose own transaction would not see the rows
// that the test wrote and never commits. Each connection keeps its search_path and its prepared statements, and the
// transaction of the first one, which is the test's, is that of all. Compiled inside relay.rs.
use super::checkout::{Answer, Checkout, Guests, Paths};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::Mutex as Turns;

/// A session and who uses it.
struct Line {
    /// None once the server closed it.
    server: Option<Framed>,
    greeting: Vec<u8>,
    startup: Vec<u8>,
    clients: usize,
    /// The connection whose search_path the session has.
    active: Option<u64>,
    /// The connection that began the transaction, or [`NOBODY`] once it closed.
    owner: Option<u64>,
    guests: Guests,
    /// Whether something failed in the transaction, which only takes a rollback.
    failed: bool,
    /// The savepoint around a query, which is of the session: the statements of all the connections keep their order.
    checkout: Checkout,
}

/// The owner of the transaction that keeps what the others write once its connection closed: the next case must not find
/// it. No connection has this number.
const NOBODY: u64 = 0;

/// The sessions of an application, by their database and user.
type Lines = Arc<Turns<HashMap<Vec<u8>, Arc<Turns<Line>>>>>;

/// The relay of the application of this thread, which ends when the next one begins or the thread does.
struct Listening(tokio::task::JoinHandle<()>);

impl Drop for Listening {
    fn drop(&mut self) {
        self.0.abort();
    }
}

thread_local! {
    static LISTENING: RefCell<Option<Listening>> = const { RefCell::new(None) };
}

pub fn start(runtime: &Runtime, target: &str) -> std::io::Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let _guard = runtime.enter();
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let (target, lines) = (target.to_owned(), Lines::default());
    let task = runtime.spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let _ = client.set_nodelay(true);
            tokio::spawn(serve(client, target.clone(), lines.clone()));
        }
    });
    LISTENING.set(Some(Listening(task)));
    Ok(port)
}

/// The fields of a startup message: `user`, `database`, `options`...
fn field(startup: &[u8], name: &str) -> Option<String> {
    let fields: Vec<&[u8]> = startup.get(8..)?.split(|byte| *byte == 0).collect();
    fields.chunks_exact(2).find(|pair| pair[0] == name.as_bytes()).map(|pair| String::from_utf8_lossy(pair[1]).into_owned())
}

/// The database that laravel-rust lends to the test is a numbered copy, `app_1`, and only its default connection goes
/// there: that of a tenant still names `app`. Of the databases in use, the copy of the one that this names.
fn lent<'a>(asked: &str, using: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let mut using = using.filter(|name| {
        let number = name.strip_prefix(asked).and_then(|rest| rest.strip_prefix('_'));
        number.is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
    });
    using.next()
}

/// The startup message for another database.
fn to_database(startup: &[u8], name: &str) -> Vec<u8> {
    let mut fields: Vec<&[u8]> = startup.get(8..).unwrap_or_default().split(|byte| *byte == 0).collect();
    for pair in fields.chunks_exact_mut(2) {
        if pair[0] == b"database" {
            pair[1] = name.as_bytes();
        }
    }
    let body = fields.join(&0);
    let mut message = (body.len() as u32 + 8).to_be_bytes().to_vec();
    message.extend(&startup[4..8]);
    message.extend(body);
    message
}

/// The statement that gives a connection the search_path that it began with.
fn first_path(startup: &[u8]) -> Vec<u8> {
    let given = field(startup, "options").and_then(|options| {
        // `-c search_path=a,b`, where a backslash keeps a space.
        let rest = options.split_once("search_path=")?.1.replace("\\ ", "\0");
        Some(rest.split(' ').next()?.replace('\0', " "))
    });
    let path = given.or_else(|| field(startup, "search_path"));
    query(&path.map_or_else(|| "SET search_path TO DEFAULT".to_owned(), |path| format!("SET search_path TO {path}")))
}

/// A message with the name of its prepared statement for this connection alone. The unnamed one stays.
fn renamed(id: u64, given: Vec<u8>) -> Vec<u8> {
    let body = &given[5..];
    // Where the name of the statement starts: after the portal of a Bind, and after the kind of a Describe or a Close.
    let at = match given[0] {
        b'P' => 0,
        b'B' => match body.iter().position(|byte| *byte == 0) {
            Some(end) => end + 1,
            None => return given,
        },
        b'D' | b'C' if body.first() == Some(&b'S') => 1,
        _ => return given,
    };
    if body.get(at).is_none_or(|first| *first == 0) {
        return given;
    }
    let body = [&body[..at], format!("c{id}_").as_bytes(), &body[at..]].concat();
    message(given[0], &body)
}

/// The SQL of a simple query or of a Parse.
fn sql_of(message: &[u8]) -> Option<String> {
    let body = &message[5..];
    let text = match message[0] {
        b'Q' => body.split(|byte| *byte == 0).next()?,
        b'P' => body.split(|byte| *byte == 0).nth(1)?,
        _ => return None,
    };
    Some(String::from_utf8_lossy(text).trim().to_owned())
}

/// Whether it ends or begins the transaction of a connection, and no savepoint of it.
fn bounds(sql: &str) -> Option<&'static str> {
    let upper = sql.trim_end_matches(';').trim().to_ascii_uppercase();
    let first = upper.split_whitespace().next()?;
    match first {
        "BEGIN" | "START" => Some("BEGIN"),
        "COMMIT" | "END" => Some("COMMIT"),
        "ROLLBACK" | "ABORT" if !upper.contains(" TO ") => Some("ROLLBACK"),
        _ => None,
    }
}

fn is_path(sql: &str) -> bool {
    let words: Vec<String> = sql.split_whitespace().take(3).map(str::to_ascii_lowercase).collect();
    let named = |at: usize| words.get(at).is_some_and(|word| word.starts_with("search_path"));
    words.first().is_some_and(|word| word == "set") && (named(1) || words.get(1).is_some_and(|word| word == "session") && named(2))
}

fn gone() -> std::io::Error {
    std::io::Error::other("the session of the server ended")
}

/// Leaves the session to the next application once its last connection closes.
async fn leave(lines: &Lines, key: &[u8], line: &Arc<Turns<Line>>, id: u64) -> std::io::Result<()> {
    let mut lines = lines.lock().await;
    let mut line = line.lock().await;
    line.clients -= 1;
    if line.clients > 0 {
        // The server rolls back the transaction of a connection that closes.
        let undone = if line.owner == Some(id) {
            line.owner = Some(NOBODY);
            line.guests = Guests::default();
            Some("ROLLBACK; BEGIN".to_owned())
        } else {
            let there = line.checkout.is_there();
            line.guests.roll_back(id, there)
        };
        if let Some(undone) = undone.filter(|_| line.server.is_some()) {
            run(&mut line, &undone).await?;
            line.active = None;
        }
        return Ok(());
    }
    lines.remove(key);
    drop(lines);
    if let Some(mut server) = line.server.take() {
        if reset(&mut server).await? {
            let (startup, greeting) = (line.startup.clone(), line.greeting.clone());
            keep(startup, server, greeting)?;
        }
    }
    Ok(())
}

async fn serve(mut stream: TcpStream, target: String, lines: Lines) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let Some(mut startup) = started(&mut stream, &target).await? else { return Ok(()) };
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (user, mut database) = (field(&startup, "user").unwrap_or_default(), field(&startup, "database").unwrap_or_default());
    {
        let lines = lines.lock().await;
        let using = lines.keys().filter_map(|key| std::str::from_utf8(key).ok()?.split_once('\0')).filter(|(of, _)| *of == user).map(|(_, name)| name);
        if let Some(copy) = lent(&database, using) {
            database = copy.to_owned();
            startup = to_database(&startup, &database);
        }
    }
    let key = format!("{user}\0{database}").into_bytes();
    let mut client = Framed::new(stream);
    let line = {
        let mut lines = lines.lock().await;
        let known = lines.get(&key).cloned();
        let known = match known {
            // One that the server closed is of no use to a new connection.
            Some(line) if line.lock().await.server.is_some() => Some(line),
            _ => None,
        };
        match known {
            Some(line) => {
                let mut using = line.lock().await;
                using.clients += 1;
                client.stream.write_all(&using.greeting).await?;
                drop(using);
                line
            }
            None => {
                let (server, greeting) = match kept(&startup) {
                    Some((server, greeting)) => {
                        client.stream.write_all(&greeting).await?;
                        (server, greeting)
                    }
                    None => match greet(&mut client, &startup, &target).await? {
                        Some(fresh) => fresh,
                        None => return Ok(()),
                    },
                };
                let line = Arc::new(Turns::new(Line { server: Some(server), greeting, startup: startup.clone(), clients: 1, active: None, owner: None, guests: Guests::default(), failed: false, checkout: Checkout::default() }));
                lines.insert(key.clone(), line.clone());
                line
            }
        }
    };
    let done = relay(&mut client, id, &line, Paths::new(first_path(&startup))).await;
    drop(client);
    leave(&lines, &key, &line, id).await?;
    done
}

async fn relay(client: &mut Framed, id: u64, line: &Arc<Turns<Line>>, mut path: Paths) -> std::io::Result<()> {
    // The turn that a connection keeps while its unnamed statement waits for its values.
    let mut kept = None;
    loop {
        // All the messages of a turn, up to the one that asks for the answers.
        let mut turn = Vec::new();
        loop {
            let Some(next) = client.next().await? else { return Ok(()) };
            let kind = next[0];
            if kind == b'X' {
                return Ok(());
            }
            turn.push(next);
            if matches!(kind, b'Q' | b'S') {
                break;
            }
        }
        let mut using = match kept.take() {
            Some(using) => using,
            None => line.clone().lock_owned().await,
        };
        let process = wire::process_of(&using.greeting);
        let turn: Vec<Vec<u8>> = turn.into_iter().map(|message| wire::allowed(process, message)).collect();
        let sql = turn.iter().find_map(|message| sql_of(message)).unwrap_or_default();
        let bound = bounds(&sql);
        let failed = using.failed;
        // The transaction is of the connection that began it: the others are inside it, each with a savepoint.
        if let (Some(bound), Some(owner), [only]) = (bound, using.owner, turn.as_slice()) {
            if owner != id && only[0] == b'Q' {
                let answer = inside(&mut using, id, bound).await?;
                path.ran(&sql, failed);
                client.stream.write_all(&answer).await?;
                continue;
            }
        }
        let outcome = asked(client, id, &mut using, turn, &mut path.now, &sql).await;
        let waits = match outcome {
            Ok(waits) => waits,
            Err(error) => {
                if using.server.take().is_some() {
                    note_lost(&using.startup);
                }
                return Err(error);
            }
        };
        path.ran(&sql, failed);
        match bound {
            Some("BEGIN") => using.owner = Some(id),
            Some(_) if using.owner == Some(id) => {
                using.owner = None;
                using.guests = Guests::default();
            }
            _ => {}
        }
        // What a rollback undoes may be the search_path too.
        if sql.get(..8).is_some_and(|word| word.eq_ignore_ascii_case("rollback")) {
            using.active = None;
        }
        if waits {
            kept = Some(using);
        }
    }
}

/// The answer to a connection that begins or ends its transaction inside that of another one.
async fn inside(line: &mut Line, id: u64, bound: &str) -> std::io::Result<Vec<u8>> {
    let there = line.checkout.is_there();
    // The server rolls back a transaction that failed, whatever its end asks.
    let (sql, tag) = match bound {
        "BEGIN" if line.failed => (None, bound),
        "BEGIN" => (line.guests.begin(id, there), bound),
        "COMMIT" if !line.failed => {
            line.guests.commit(id);
            (None, bound)
        }
        _ => (line.guests.roll_back(id, there), "ROLLBACK"),
    };
    if let Some(sql) = sql {
        run(line, &sql).await?;
    }
    if tag == "ROLLBACK" {
        line.active = None;
    }
    let state = if bound == "BEGIN" { b"T" } else { b"I" };
    Ok([message(b'C', format!("{tag}\0").as_bytes()), message(b'Z', state)].concat())
}

/// Runs statements of the relay itself. A session that refuses them is lost.
async fn run(line: &mut Line, sql: &str) -> std::io::Result<()> {
    let done = ran(line, sql).await;
    if done.is_err() && line.server.take().is_some() {
        note_lost(&line.startup);
    }
    done
}

async fn ran(line: &mut Line, sql: &str) -> std::io::Result<()> {
    let checkout = &mut line.checkout;
    let server = line.server.as_mut().ok_or_else(gone)?;
    let mut sent = Vec::new();
    checkout.asked(&query(sql), &mut sent);
    server.stream.write_all(&sent).await?;
    loop {
        let answer = server.next().await?.ok_or_else(gone)?;
        match checkout.answered(&answer) {
            Answer::Failed => return Err(gone()),
            Answer::Application if answer[0] == b'E' => return Err(gone()),
            Answer::Application if answer[0] == b'Z' => {
                line.failed = answer.get(5) == Some(&b'E');
                return Ok(());
            }
            _ => {}
        }
    }
}

/// Sends a turn and gives back its answers: whether the unnamed statement that it prepared waits for its values.
async fn asked(client: &mut Framed, id: u64, line: &mut Line, turn: Vec<Vec<u8>>, path: &mut Vec<u8>, sql: &str) -> std::io::Result<bool> {
    let active = line.active;
    let checkout = &mut line.checkout;
    let server = line.server.as_mut().ok_or_else(gone)?;
    if active != Some(id) {
        let mut sent = Vec::new();
        checkout.asked(path, &mut sent);
        server.stream.write_all(&sent).await?;
        // In a transaction that failed, the server refuses it, as what comes next.
        loop {
            let answer = server.next().await?.ok_or_else(gone)?;
            match checkout.answered(&answer) {
                Answer::Failed => return Err(gone()),
                Answer::Application if answer[0] == b'Z' => break,
                _ => {}
            }
        }
    }
    if is_path(sql) {
        *path = query(sql);
    }
    let unnamed = turn.iter().any(|message| message[0] == b'P' && message[5] == 0);
    let runs = turn.iter().any(|message| message[0] == b'E');
    let mut sent = Vec::new();
    for message in turn {
        if let Some(answer) = checkout.asked(&renamed(id, message), &mut sent) {
            client.stream.write_all(&answer).await?;
            line.active = Some(id);
            return Ok(false);
        }
    }
    server.stream.write_all(&sent).await?;
    loop {
        // The messages that came together leave together, up to the one after which something else is due.
        let (mut answers, mut last) = (Vec::new(), None);
        let mut next = Some(server.next().await?.ok_or_else(gone)?);
        while let Some(answer) = next {
            match checkout.answered(&answer) {
                Answer::Failed => return Err(gone()),
                Answer::Relay => {}
                Answer::Application => {
                    answers.extend_from_slice(&answer);
                    let is_due = matches!(answer[0], b'Z' | b'G') || is_fatal(&answer);
                    last = Some(answer).filter(|_| is_due);
                    if is_due {
                        break;
                    }
                }
            }
            next = server.ready();
        }
        client.stream.write_all(&answers).await?;
        let Some(last) = last else { continue };
        match last[0] {
            b'Z' => {
                line.failed = last.get(5) == Some(&b'E');
                break;
            }
            // COPY ... FROM STDIN: its rows come now.
            b'G' => loop {
                let next = client.next().await?.ok_or_else(gone)?;
                server.stream.write_all(&next).await?;
                if matches!(next[0], b'c' | b'f') {
                    break;
                }
            },
            _ => return Err(gone()),
        }
    }
    line.active = Some(id);
    Ok(unnamed && !runs)
}
