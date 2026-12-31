// The rows that the application read, as the relay sees them pass: laravel-rust tells the SQL of a query and not its rows.
// Only a connection that a case watches keeps them, and of its last queries.

use std::collections::VecDeque;

const BOOLEAN: u32 = 16;
const UUID: u32 = 2950;
const KEPT: usize = 8;

/// The columns of a result, each with its name and its type.
type Columns = Vec<(String, u32)>;

struct Read {
    sql: String,
    columns: Columns,
    rows: Vec<Values>,
    in_text: bool,
    /// The values that it was bound with, each with its type. Empty when they went as text.
    given: Vec<(Option<Vec<u8>>, u32)>,
}

static WATCHED: Mutex<Vec<(u32, VecDeque<Read>)>> = Mutex::new(Vec::new());

/// Keeps what the connection of this process of the server reads from now on.
pub fn watch(process: u32) {
    let mut watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
    if !watched.iter().any(|(known, _)| *known == process) {
        watched.push((process, VecDeque::new()));
    }
}

/// This column of the rows that the last query with this SQL gave. None: the relay didn't see it, or it has no such column.
pub fn column_read(process: u32, sql: &str, column: &str) -> Option<Vec<String>> {
    let watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
    let (_, reads) = watched.iter().find(|(known, _)| *known == process)?;
    let read = reads.iter().rev().find(|read| read.sql == sql)?;
    let at = read.columns.iter().position(|(name, _)| name == column)?;
    read.rows.iter().map(|row| shown(row.get(at)?.as_deref()?, read.columns[at].1, read.in_text)).collect()
}

/// How many rows the last query with this SQL gave.
pub fn rows_read(process: u32, sql: &str) -> Option<usize> {
    let watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
    let (_, reads) = watched.iter().find(|(known, _)| *known == process)?;
    reads.iter().rev().find(|read| read.sql == sql).map(|read| read.rows.len())
}

/// The value of `$place` in the last query with this SQL, when it is of a type that is read here, which may be null.
pub fn given_to(process: u32, sql: &str, place: usize) -> Option<Option<String>> {
    let watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
    let (_, reads) = watched.iter().find(|(known, _)| *known == process)?;
    let read = reads.iter().rev().find(|read| read.sql == sql)?;
    let (value, kind) = read.given.get(place.checked_sub(1)?)?;
    match value {
        Some(value) => shown(value, *kind, false).map(Some),
        None => Some(None),
    }
}

/// The place of the value that a query asks the key of this table to have, so that it reads no other row of it:
/// `WHERE id = $1`, with or without a cast and the name of the table, alone or with more conditions that all hold.
pub fn keyed_by(sql: &str, table: &str, key: &str) -> Option<usize> {
    let sql = sql.replace('"', "").split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    let sql = outermost(&uncast(&sql));
    let (_, rest) = sql.split_once(&format!(" from {table} "))?;
    let (sources, conditions) = if let Some(alone) = rest.strip_prefix("where ") { ("", alone) } else { rest.split_once(" where ")? };
    if [" or ", " union "].iter().any(|word| conditions.contains(word)) {
        return None;
    }
    let mut words = sources.split(' ');
    let alias = match words.next()? {
        "as" => words.next()?,
        "" | "join" | "inner" | "left" | "cross" => table,
        alias => alias,
    };
    let is_alone = !sources.contains("join") && !sources.contains(',');
    conditions.split(" and ").find_map(|condition| {
        let condition = match condition.strip_prefix(&format!("{alias}.")) {
            Some(named) => named,
            None if is_alone => condition,
            None => return None,
        };
        let value = condition.strip_prefix(key)?.trim_start().strip_prefix('=')?.trim_start().strip_prefix('$')?;
        let end = value.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(value.len());
        // Not `$1 + 1`.
        let ends = value[end..].is_empty() || [" for ", " limit ", " order by "].iter().any(|next| value[end..].starts_with(next));
        value[..end].parse().ok().filter(|_| ends)
    })
}

/// `$1` for `cast($1 as uuid)`.
fn uncast(sql: &str) -> String {
    let mut parts = sql.split("cast($");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let digits = part.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(part.len());
        let kind = part[digits..].strip_prefix(" as ").and_then(|rest| rest.split_once(')')).filter(|(kind, _)| kind.chars().all(char::is_alphanumeric));
        match kind {
            Some((_, rest)) => out.push_str(&format!("${}{rest}", &part[..digits])),
            None => out.push_str(&format!("cast(${part}")),
        }
    }
    out
}

/// The query without what its parentheses have, such as another query.
fn outermost(sql: &str) -> String {
    let mut depth = 0;
    sql.chars()
        .filter(|letter| {
            depth += i32::from(*letter == '(') - i32::from(*letter == ')');
            depth == 0 || depth == 1 && *letter == '('
        })
        .collect()
}

/// A key, or a value of a query, as text from the binary form that sqlx asks for.
fn shown(bytes: &[u8], kind: u32, in_text: bool) -> Option<String> {
    if in_text {
        return String::from_utf8(bytes.to_vec()).ok();
    }
    match (kind, bytes.len()) {
        (UUID, 16) => {
            let digits: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            Some([&digits[..8], &digits[8..12], &digits[12..16], &digits[16..20], &digits[20..]].join("-"))
        }
        // bigint, smallint and integer.
        (20, 8) => Some(i64::from_be_bytes(bytes.try_into().ok()?).to_string()),
        (BOOLEAN, 1) => Some((bytes[0] != 0).to_string()),
        (21, 2) => Some(i16::from_be_bytes(bytes.try_into().ok()?).to_string()),
        (23, 4) => Some(i32::from_be_bytes(bytes.try_into().ok()?).to_string()),
        // text, character varying and the unknown type of a literal.
        (25 | 1043 | 705, _) => String::from_utf8(bytes.to_vec()).ok(),
        _ => None,
    }
}

/// A prepared statement.
#[derive(Default)]
struct Statement {
    name: Vec<u8>,
    sql: String,
    columns: Columns,
    /// The types of its parameters.
    takes: Vec<u32>,
}

/// The values of a row or of a statement, where None is null.
type Values = Vec<Option<Vec<u8>>>;

/// What a connection says to the server and hears from it.
#[derive(Default)]
pub struct Wire {
    process: Option<u32>,
    statements: Vec<Statement>,
    described: VecDeque<Vec<u8>>,
    /// The name of each statement that the application bound, with its values.
    bound: VecDeque<(Vec<u8>, Values)>,
    simple: Option<String>,
    reading: Option<Read>,
    keeps: bool,
}

/// The text up to its zero byte, and what follows it.
fn terminated(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = bytes.iter().position(|byte| *byte == 0)?;
    Some((&bytes[..end], &bytes[end + 1..]))
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn short(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?)))
}

/// RowDescription: of each column, its name, then its table and its place there, its type and three more numbers.
fn columns(body: &[u8]) -> Option<Columns> {
    let mut rest = body.get(2..)?;
    let mut found = Vec::new();
    for _ in 0..short(body, 0)? {
        let (name, after) = terminated(rest)?;
        found.push((String::from_utf8_lossy(name).into_owned(), number(after, 6)?));
        rest = after.get(18..)?;
    }
    Some(found)
}

/// ParameterDescription: the type of each one.
fn parameters(body: &[u8]) -> Option<Vec<u32>> {
    (0..short(body, 0)?).map(|at| number(body, 2 + at * 4)).collect()
}

/// Bind: the names of the portal and of the statement, the formats of the values, and the values as a DataRow has them.
/// Only those in the binary form are kept.
fn bind(body: &[u8]) -> Option<(Vec<u8>, Values)> {
    let (_, rest) = terminated(body)?;
    let (name, rest) = terminated(rest)?;
    let formats = short(rest, 0).unwrap_or(0);
    let is_binary = formats > 0 && (0..formats).all(|at| short(rest, 2 + at * 2) == Some(1));
    let given = rest.get(2 + formats * 2..).filter(|_| is_binary).and_then(values).unwrap_or_default();
    Some((name.to_vec(), given))
}

/// DataRow: of each column, its length, which is -1 for null, and its value.
fn values(body: &[u8]) -> Option<Values> {
    let mut rest = body.get(2..)?;
    let mut found = Vec::new();
    for _ in 0..short(body, 0)? {
        let length = number(rest, 0)?;
        rest = rest.get(4..)?;
        if length == u32::MAX {
            found.push(None);
            continue;
        }
        let (value, after) = rest.split_at_checked(length as usize)?;
        found.push(Some(value.to_vec()));
        rest = after;
    }
    Some(found)
}

impl Wire {
    /// Of the session that begins with this greeting, whose BackendKeyData names the process.
    pub fn of(greeting: &[u8]) -> Self {
        let mut wire = Self::default();
        let mut rest = greeting;
        while let (Some(kind), Some(length)) = (rest.first(), number(rest, 1)) {
            if *kind == b'K' {
                wire.process = number(rest, 5);
                break;
            }
            rest = rest.get(length as usize + 1..).unwrap_or_default();
        }
        wire
    }

    /// A message of the application: Parse, Describe, Bind or a simple Query.
    pub fn sent(&mut self, message: &[u8]) {
        let body = message.get(5..).unwrap_or_default();
        match message[0] {
            b'P' => {
                let Some((name, rest)) = terminated(body) else { return };
                let Some((sql, _)) = terminated(rest) else { return };
                self.statements.retain(|known| known.name != name);
                self.statements.push(Statement { name: name.to_vec(), sql: String::from_utf8_lossy(sql).into_owned(), ..Statement::default() });
            }
            b'D' if body.first() == Some(&b'S') => self.described.extend(terminated(&body[1..]).map(|(name, _)| name.to_vec())),
            b'B' => self.bound.extend(bind(body)),
            b'Q' => self.simple = terminated(body).map(|(sql, _)| String::from_utf8_lossy(sql).into_owned()),
            _ => {}
        }
    }

    /// A message of the server, before the application has it.
    pub fn received(&mut self, message: &[u8]) {
        let body = message.get(5..).unwrap_or_default();
        match message[0] {
            b't' => {
                if let Some(statement) = self.described.front().and_then(|name| self.statements.iter_mut().find(|known| known.name == *name)) {
                    statement.takes = parameters(body).unwrap_or_default();
                }
            }
            b'T' => match (self.described.pop_front(), &self.simple) {
                (Some(name), _) => {
                    if let Some(statement) = self.statements.iter_mut().find(|known| known.name == name) {
                        statement.columns = columns(body).unwrap_or_default();
                    }
                }
                (None, Some(sql)) => {
                    self.reading = Some(Read { sql: sql.clone(), columns: columns(body).unwrap_or_default(), rows: Vec::new(), in_text: true, given: Vec::new() });
                    self.keeps = self.is_watched();
                }
                (None, None) => {}
            },
            b'n' => {
                self.described.pop_front();
            }
            b'2' => {
                self.reading = self.bound.pop_front().and_then(|(name, given)| {
                    let statement = self.statements.iter().find(|known| known.name == name)?;
                    let given = given.into_iter().zip(statement.takes.iter().copied()).collect();
                    Some(Read { sql: statement.sql.clone(), columns: statement.columns.clone(), rows: Vec::new(), in_text: false, given })
                });
                self.keeps = self.is_watched();
            }
            b'D' if self.keeps => {
                if let (Some(read), Some(row)) = (&mut self.reading, values(body)) {
                    read.rows.push(row);
                }
            }
            b'C' => {
                let Some(read) = self.reading.take().filter(|_| self.keeps) else { return };
                let mut watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some((_, reads)) = watched.iter_mut().find(|(known, _)| Some(*known) == self.process) {
                    reads.push_back(read);
                    if reads.len() > KEPT {
                        reads.pop_front();
                    }
                }
            }
            // An error skips what was asked after it.
            b'Z' => {
                self.described.clear();
                self.bound.clear();
                (self.simple, self.reading) = (None, None);
            }
            _ => {}
        }
    }

    fn is_watched(&self) -> bool {
        WATCHED.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|(known, _)| Some(*known) == self.process)
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        WATCHED.lock().unwrap_or_else(PoisonError::into_inner).retain(|(known, _)| Some(*known) != self.process);
    }
}
