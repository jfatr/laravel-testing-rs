// The savepoint that laravel-rust has around each query of a test. Before a query it releases that of the one before and
// makes another, and waits for the answer of each: three trips to the server for a query. Neither can fail while the
// transaction is well and the savepoint is there, so the relay answers both, and the server gets them with the query, in
// the order that they had. Were one to fail there after all, the session counts as lost, and its case fails.

const RELEASE: &str = "RELEASE SAVEPOINT laravel_checkout";
const SAVEPOINT: &str = "SAVEPOINT laravel_checkout";
const BOTH: &str = "RELEASE SAVEPOINT laravel_checkout; SAVEPOINT laravel_checkout";

/// What the relay answered and the server has yet to get.
#[derive(Clone, Copy, Default, PartialEq)]
enum Held {
    #[default]
    Nothing,
    Release,
    Both,
}

/// Whose answer a message of the server is.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Application,
    /// Of what the relay answered already.
    Relay,
    /// The server refused what the relay said was done.
    Failed,
}

/// The savepoint of a session.
#[derive(Default)]
pub struct Checkout {
    /// How many of the messages that the server got have yet to end their answer.
    waiting: usize,
    /// Whether it got some without the Sync that ends them.
    unfinished: bool,
    /// Whether the savepoint is there, in a transaction that goes well.
    open: bool,
    /// Whether the statement that runs is the one that makes it.
    makes: bool,
    held: Held,
    /// Whether the answers that come are those of what was held.
    skips: bool,
}

/// The connections that began a transaction inside that of another one, in their order, and whether the savepoint of the
/// framework was there. Theirs is a savepoint, under that one: laravel-rust releases its own before each query, and with
/// it all those that came later.
#[derive(Default)]
pub struct Guests(Vec<(u64, bool)>);

impl Guests {
    /// What the server gets for the BEGIN of a connection.
    pub fn begin(&mut self, id: u64, there: bool) -> Option<String> {
        if self.0.iter().any(|(known, _)| *known == id) {
            return None;
        }
        self.0.push((id, there));
        Some(if there { format!("{RELEASE}; SAVEPOINT connection_{id}; {SAVEPOINT}") } else { format!("SAVEPOINT connection_{id}") })
    }

    /// What it wrote stays with the transaction, and its savepoint does no harm there.
    pub fn commit(&mut self, id: u64) {
        self.0.retain(|(known, _)| *known != id);
    }

    /// What the server gets for the ROLLBACK of a connection, which undoes also what came after its BEGIN.
    pub fn roll_back(&mut self, id: u64, there: bool) -> Option<String> {
        let at = self.0.iter().position(|(known, _)| *known == id)?;
        let was_there = self.0.drain(at..).any(|(_, there)| there);
        let undo = format!("ROLLBACK TO SAVEPOINT connection_{id}; RELEASE SAVEPOINT connection_{id}");
        Some(if there || was_there { format!("{undo}; {SAVEPOINT}") } else { undo })
    }
}

/// The search_path of a connection, which goes back with the transaction or the savepoint that it was set in.
pub struct Paths {
    /// The statement that sets it.
    pub now: Vec<u8>,
    /// What it was at the BEGIN, whose name is empty, and at each savepoint.
    saved: Vec<(String, Vec<u8>)>,
}

impl Paths {
    pub fn new(now: Vec<u8>) -> Self {
        Self { now, saved: Vec::new() }
    }

    /// After the server ran a query of the connection, in a transaction that had failed before it or not.
    pub fn ran(&mut self, sql: &str, mut failed: bool) {
        let is_bound = |word: &str| ["BEGIN", "START", "SAVEPOINT", "RELEASE", "ROLLBACK", "ABORT", "COMMIT", "END"].iter().any(|known| word.eq_ignore_ascii_case(known));
        // The body of a function may have these words too.
        if !sql.split([' ', '\n', '\t', ';']).next().is_some_and(is_bound) {
            return;
        }
        for statement in sql.split(';') {
            let words: Vec<&str> = statement.split_whitespace().collect();
            let (Some(first), Some(name)) = (words.first(), words.last()) else { continue };
            let place = self.saved.iter().rposition(|(known, _)| known == name);
            match first.to_ascii_uppercase().as_str() {
                "BEGIN" | "START" if self.saved.is_empty() => self.saved.push((String::new(), self.now.clone())),
                "SAVEPOINT" if !failed && !self.saved.is_empty() => self.saved.push(((*name).to_owned(), self.now.clone())),
                "RELEASE" => self.saved.truncate(place.unwrap_or(self.saved.len())),
                "ROLLBACK" if words.iter().any(|word| word.eq_ignore_ascii_case("to")) => {
                    if let Some(at) = place {
                        self.now = self.saved[at].1.clone();
                        self.saved.truncate(at + 1);
                        failed = false;
                    }
                }
                end @ ("ROLLBACK" | "ABORT" | "COMMIT" | "END") => {
                    let began = self.saved.drain(..).next();
                    if let Some((_, path)) = began.filter(|_| failed || matches!(end, "ROLLBACK" | "ABORT")) {
                        self.now = path;
                    }
                    failed = false;
                }
                _ => {}
            }
        }
    }
}

fn simple(sql: &str) -> Vec<u8> {
    let mut message = vec![b'Q'];
    message.extend((sql.len() as u32 + 5).to_be_bytes());
    message.extend(sql.as_bytes());
    message.push(0);
    message
}

/// The answer of the server to a statement that did well inside a transaction.
fn done(tag: &str) -> Vec<u8> {
    let mut message = vec![b'C'];
    message.extend((tag.len() as u32 + 5).to_be_bytes());
    message.extend(tag.as_bytes());
    message.extend([0, b'Z', 0, 0, 0, 5, b'T']);
    message
}

impl Checkout {
    /// Whether the savepoint is there once the server gets what was held.
    pub fn is_there(&self) -> bool {
        self.open && self.held != Held::Release
    }

    /// A message of the application: its answer when the relay has it, or else what the server gets goes to `sent`.
    pub fn asked(&mut self, message: &[u8], sent: &mut Vec<u8>) -> Option<Vec<u8>> {
        let sql = if message[0] == b'Q' { message.get(5..message.len() - 1) } else { None };
        let is_idle = self.waiting == 0 && !self.unfinished;
        if is_idle && self.open && self.held == Held::Nothing && sql == Some(RELEASE.as_bytes()) {
            self.held = Held::Release;
            return Some(done("RELEASE"));
        }
        let makes = is_idle && sql == Some(SAVEPOINT.as_bytes());
        if makes && self.held == Held::Release {
            self.held = Held::Both;
            return Some(done("SAVEPOINT"));
        }
        let held = std::mem::take(&mut self.held);
        if held != Held::Nothing {
            sent.extend(simple(if held == Held::Both { BOTH } else { RELEASE }));
            self.open = held == Held::Both;
            self.skips = true;
            self.waiting += 1;
        }
        sent.extend_from_slice(message);
        match message[0] {
            // Each of these ends with a ReadyForQuery.
            b'Q' | b'S' | b'F' => {
                self.waiting += 1;
                self.unfinished = false;
            }
            b'P' | b'B' | b'D' | b'E' | b'C' | b'H' => self.unfinished = true,
            _ => {}
        }
        // One of the relay may make it after others.
        self.makes = makes || is_idle && sql.is_some_and(|sql| sql.ends_with(b"; SAVEPOINT laravel_checkout"));
        None
    }

    /// A message of the server.
    pub fn answered(&mut self, message: &[u8]) -> Answer {
        let state = message.get(5);
        if message[0] == b'Z' {
            self.waiting = self.waiting.saturating_sub(1);
        }
        if self.skips {
            return match message[0] {
                b'C' => Answer::Relay,
                b'Z' if state == Some(&b'T') => {
                    self.skips = false;
                    Answer::Relay
                }
                b'Z' | b'E' => Answer::Failed,
                // A notice or a setting.
                _ => Answer::Application,
            };
        }
        match message[0] {
            // Any of them may have taken the savepoint away.
            b'C' if [&b"RELEASE"[..], b"ROLLBACK", b"COMMIT", b"BEGIN", b"START", b"PREPARE"].iter().any(|tag| message[5..].starts_with(tag)) => self.open = false,
            b'Z' => {
                self.open = state == Some(&b'T') && (self.open || self.makes);
                self.makes = false;
            }
            _ => {}
        }
        Answer::Application
    }
}
