// A relay in front of PostgreSQL that keeps a case's server sessions for the next case.
//
// Each case builds an application whose pool connects anew, and a PostgreSQL connection costs
// a server process: a few milliseconds, which a case otherwise spends in a fraction of that.
// The relay answers the application's connection from a session it keeps, replaying how the
// server greeted it. When the application closes its connection, the relay rolls back,
// `DISCARD ALL`s (temporary tables, settings, prepared statements, listeners, advisory
// locks) and keeps the session for the next connection with the same startup message (user,
// database, options). A session that doesn't come back clean is closed.
//
// It names nothing of the evaluator: `suite rust` compiles it in a crate of its own, optimized, and once.
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Runtime;

const SSL_REQUEST: u32 = 80_877_103;
const GSS_REQUEST: u32 = 80_877_104;
const CANCEL_REQUEST: u32 = 80_877_102;
const PROTOCOL_3: u32 = 196_608;
const MARKER: &str = "laravel-test-relay-reset";

/// Sessions by startup message: the server's stream, of no runtime until a case takes it, and the greeting to
/// replay.
type Idle = HashMap<Vec<u8>, Vec<(std::net::TcpStream, Vec<u8>)>>;
static IDLE: Mutex<Option<Idle>> = Mutex::new(None);
/// The relays started, by the runtime they run on and the server they front: their local ports.
static RELAYS: Mutex<Vec<(tokio::runtime::Id, String, u16)>> = Mutex::new(Vec::new());
/// The databases whose session the server closed while an application held it.
static LOST: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A session that a case left for this startup message.
fn kept(startup: &[u8]) -> Option<(Framed, Vec<u8>)> {
    let (server, greeting) = locked(&IDLE).get_or_insert_with(HashMap::new).get_mut(startup)?.pop()?;
    Some((Framed::new(TcpStream::from_std(server).ok()?), greeting))
}

/// Leaves a session that came back clean for the next case, on whichever runtime it runs.
fn keep(startup: Vec<u8>, server: Framed, greeting: Vec<u8>) -> std::io::Result<()> {
    let server = server.stream.into_std()?;
    locked(&IDLE).get_or_insert_with(HashMap::new).entry(startup).or_default().push((server, greeting));
    Ok(())
}

/// What a mutex holds, also when another case failed with it.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the server closed a session, of any case, since each was [`take_lost`].
pub fn any_lost() -> bool {
    !locked(&LOST).is_empty()
}

/// Whether the server closed a session of this database, which it then forgets.
pub fn take_lost(database: &str) -> bool {
    let mut lost = locked(&LOST);
    let before = lost.len();
    lost.retain(|name| name != database);
    lost.len() < before
}

/// Note the session of this startup message as lost: its `database`, or else its `user`.
fn note_lost(startup: &[u8]) {
    let fields: Vec<&[u8]> = startup.get(8..).unwrap_or_default().split(|byte| *byte == 0).collect();
    let field = |name: &[u8]| fields.as_chunks::<2>().0.iter().find(|pair| pair[0] == name).map(|pair| String::from_utf8_lossy(pair[1]).into_owned());
    if let Some(database) = field(b"database").or_else(|| field(b"user")) {
        locked(&LOST).push(database);
    }
}

/// An error that ends the session, such as an administrator's or a shutdown's.
fn is_fatal(message: &[u8]) -> bool {
    message[0] == b'E' && message[5..].split(|byte| *byte == 0).any(|field| matches!(field, b"VFATAL" | b"VPANIC"))
}

/// The URL with its host and port replaced by the relay's; the URL as it was when it isn't
/// `postgres://` or the relay can't start. The relay runs on this runtime.
pub fn url(runtime: &Runtime, url: &str) -> String {
    fronted(url, |target| start(runtime, target))
}

/// Whether the driver may reach this server without TLS. The relay reads what passes, so it can't stand before the others:
/// the driver gets the URL as it is, and says what is wrong with one that it refuses.
fn may_be_plain(url: &str) -> bool {
    let query = url.split_once('?').map_or("", |(_, query)| query);
    let query = query.split('#').next().unwrap_or(query);
    query.split('&').all(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = value.to_ascii_lowercase();
        match name.to_ascii_lowercase().as_str() {
            "sslmode" | "ssl-mode" => matches!(value.as_str(), "disable" | "disabled" | "allow" | "prefer" | "preferred"),
            "sslrootcert" => value != "system",
            name => !name.contains('%'),
        }
    })
}

/// The same, for the connections of one application, which share a session.
#[cfg(rust_data)]
pub fn shared_url(runtime: &Runtime, url: &str) -> String {
    fronted(url, |target| shared::start(runtime, target))
}

fn fronted(url: &str, start: impl Fn(&str) -> std::io::Result<u16>) -> String {
    let Some((scheme, rest)) = url.split_once("://").filter(|(scheme, _)| matches!(*scheme, "postgres" | "postgresql")) else { return url.to_owned() };
    let (authority, tail) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let (login, host) = match authority.rsplit_once('@') {
        Some((login, host)) => (Some(login), host),
        None => (None, authority),
    };
    // A socket path, several hosts, a bare IPv6 address or a server that must have TLS: left as they are.
    if host.is_empty() || host.contains(',') || host.starts_with('[') || host.starts_with('%') || !may_be_plain(url) {
        return url.to_owned();
    }
    let target = if host.contains(':') { host.to_owned() } else { format!("{host}:5432") };
    let Ok(port) = start(&target) else { return url.to_owned() };
    let login = login.map_or(String::new(), |login| format!("{login}@"));
    format!("{scheme}://{login}127.0.0.1:{port}{tail}")
}

fn start(runtime: &Runtime, target: &str) -> std::io::Result<u16> {
    let mut relays = locked(&RELAYS);
    let of = runtime.handle().id();
    if let Some((.., port)) = relays.iter().find(|(own, known, _)| *own == of && known == target) {
        return Ok(*port);
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let target = target.to_owned();
    relays.push((of, target.clone(), port));
    let _guard = runtime.enter();
    let listener = tokio::net::TcpListener::from_std(listener)?;
    runtime.spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let _ = client.set_nodelay(true);
            tokio::spawn(serve(client, target.clone()));
        }
    });
    Ok(port)
}

/// A stream read message by message: a type byte and a length that counts itself. Reading
/// is cancel-safe, so a relay can wait on both sides at once.
struct Framed {
    stream: TcpStream,
    buffer: Vec<u8>,
    /// Where the messages that nobody took begin.
    from: usize,
}

impl Framed {
    /// Each read asks for as much as this: an answer of many rows comes in a few of them.
    const READ: usize = 16 << 10;

    fn new(stream: TcpStream) -> Self {
        Self { stream, buffer: Vec::with_capacity(Self::READ), from: 0 }
    }

    /// The next message, when all of it is here already.
    fn ready(&mut self) -> Option<Vec<u8>> {
        let rest = &self.buffer[self.from..];
        let header = rest.get(1..5)?;
        let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize + 1;
        let message = rest.get(..length)?.to_vec();
        self.from += length;
        Some(message)
    }

    /// The next message; None when the stream ends.
    async fn next(&mut self) -> std::io::Result<Option<Vec<u8>>> {
        loop {
            if let Some(message) = self.ready() {
                return Ok(Some(message));
            }
            self.buffer.drain(..self.from);
            self.from = 0;
            self.buffer.reserve(Self::READ);
            if self.stream.read_buf(&mut self.buffer).await? == 0 {
                return Ok(None);
            }
        }
    }
}

fn message(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut message = vec![kind];
    message.extend((body.len() as u32 + 4).to_be_bytes());
    message.extend(body);
    message
}

fn query(sql: &str) -> Vec<u8> {
    message(b'Q', format!("{sql}\0").as_bytes())
}

/// The startup message, after any request for TLS or GSS, which the relay declines: None for a
/// client that had something else to say.
async fn started(client: &mut TcpStream, target: &str) -> std::io::Result<Option<Vec<u8>>> {
    loop {
        let length = client.read_u32().await? as usize;
        if !(8..=10_000).contains(&length) {
            return Ok(None);
        }
        let mut body = vec![0; length - 4];
        client.read_exact(&mut body).await?;
        let code = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
        match code {
            SSL_REQUEST | GSS_REQUEST => client.write_all(b"N").await?,
            CANCEL_REQUEST => {
                let mut server = TcpStream::connect(target).await?;
                server.write_all(&(length as u32).to_be_bytes()).await?;
                server.write_all(&body).await?;
                return Ok(None);
            }
            PROTOCOL_3 => {
                let mut startup = (length as u32).to_be_bytes().to_vec();
                startup.extend_from_slice(&body);
                return Ok(Some(startup));
            }
            _ => return Ok(None),
        }
    }
}

async fn serve(mut client: TcpStream, target: String) -> std::io::Result<()> {
    let Some(startup) = started(&mut client, &target).await? else { return Ok(()) };
    let mut client = Framed::new(client);
    let (mut server, greeting) = match kept(&startup) {
        Some((server, greeting)) => {
            client.stream.write_all(&greeting).await?;
            (server, greeting)
        }
        None => match greet(&mut client, &startup, &target).await? {
            Some(fresh) => fresh,
            None => return Ok(()),
        },
    };
    #[cfg(rust_data)]
    let mut wire = wire::Wire::of(&greeting);
    let mut checkout = checkout::Checkout::default();
    // Relay until the application closes its connection. The messages that came together leave together: a query
    // and its answer are several, and a write for each one wakes who reads it as many times.
    loop {
        tokio::select! {
            message = client.next() => {
                let (mut next, mut asked) = (message?, Vec::new());
                let (mut ends, mut answers) = (next.is_none(), Vec::new());
                while let Some(message) = next {
                    if message[0] == b'X' {
                        ends = true;
                        break;
                    }
                    #[cfg(rust_data)]
                    let message = wire::allowed(wire.process(), message);
                    let answer = checkout.asked(&message, &mut asked);
                    #[cfg(rust_data)]
                    if answer.is_none() {
                        wire.sent(&message);
                    }
                    if let Some(answer) = answer {
                        answers.extend(answer);
                    }
                    next = client.ready();
                }
                client.stream.write_all(&answers).await?;
                if let Err(error) = server.stream.write_all(&asked).await {
                    note_lost(&startup);
                    return Err(error);
                }
                if ends {
                    break;
                }
            }
            message = server.next() => {
                let mut answers = Vec::new();
                let ended = match message {
                    Ok(mut next) => loop {
                        let Some(message) = next else { break Some(Ok(())) };
                        let fatal = is_fatal(&message);
                        match checkout.answered(&message) {
                            checkout::Answer::Application => {
                                #[cfg(rust_data)]
                                if !fatal {
                                    wire.received(&message);
                                }
                                answers.extend(message);
                            }
                            checkout::Answer::Relay => {}
                            checkout::Answer::Failed => break Some(Ok(())),
                        }
                        if fatal {
                            break Some(Ok(()));
                        }
                        next = server.ready();
                        if next.is_none() {
                            break None;
                        }
                    },
                    Err(error) => Some(Err(error)),
                };
                // Noted before the application can see it, and so before its case ends.
                if ended.is_some() {
                    note_lost(&startup);
                }
                client.stream.write_all(&answers).await?;
                if let Some(ended) = ended {
                    return ended;
                }
            }
        }
    }
    drop(client);
    if reset(&mut server).await? {
        keep(startup, server, greeting)?;
    }
    Ok(())
}

/// Connect to the server for this startup message, passing the authentication through, and
/// keep the greeting that follows it: AuthenticationOk, the parameters, the key data and
/// ReadyForQuery.
async fn greet(client: &mut Framed, startup: &[u8], target: &str) -> std::io::Result<Option<(Framed, Vec<u8>)>> {
    let stream = TcpStream::connect(target).await?;
    let _ = stream.set_nodelay(true);
    let mut server = Framed::new(stream);
    server.stream.write_all(startup).await?;
    let mut greeting = Vec::new();
    loop {
        let Some(message) = server.next().await? else { return Ok(None) };
        client.stream.write_all(&message).await?;
        let code = (message[0] == b'R' && message.len() >= 9).then(|| u32::from_be_bytes([message[5], message[6], message[7], message[8]]));
        match (message[0], code) {
            (b'E', _) => return Ok(None),
            // Cleartext, MD5 and SASL ask the client for an answer.
            (b'R', Some(3 | 5 | 10 | 11)) => {
                let Some(answer) = client.next().await? else { return Ok(None) };
                server.stream.write_all(&answer).await?;
            }
            (b'R', Some(0)) => greeting = message,
            (b'Z', _) => {
                greeting.extend_from_slice(&message);
                return Ok(Some((server, greeting)));
            }
            _ if !greeting.is_empty() => greeting.extend_from_slice(&message),
            _ => {}
        }
    }
}

/// End what the application left (an unfinished extended query, a transaction) and clear the
/// session; true when it ended idle, with `DISCARD ALL` done.
async fn reset(server: &mut Framed) -> std::io::Result<bool> {
    let mut messages = vec![b'S', 0, 0, 0, 4];
    messages.extend(query("ROLLBACK"));
    messages.extend(query("DISCARD ALL"));
    messages.extend(query(&format!("SELECT '{MARKER}'")));
    server.stream.write_all(&messages).await?;
    let (mut discarded, mut marked) = (false, false);
    let read = async {
        while let Some(message) = server.next().await? {
            match message[0] {
                b'C' if message[5..].starts_with(b"DISCARD ALL") => discarded = true,
                b'D' if message.windows(MARKER.len()).any(|window| window == MARKER.as_bytes()) => marked = true,
                b'Z' if marked => return Ok::<_, std::io::Error>(discarded && message.get(5) == Some(&b'I')),
                _ => {}
            }
        }
        Ok(false)
    };
    match tokio::time::timeout(std::time::Duration::from_secs(5), read).await {
        Ok(result) => result,
        Err(_) => Ok(false),
    }
}

mod checkout {
    include!("checkout.rs");
}

#[cfg(rust_data)]
pub mod wire {
    use super::*;
    include!("wire.rs");
}

/// The connections of one application over one session of the server, as one connection of PHP has.
#[cfg(rust_data)]
pub mod shared {
    use super::*;
    include!("shared.rs");
}
