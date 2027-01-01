// The rows that the application read, as the relay sees them pass: laravel-rust tells the SQL of a query and not its rows.
// Only a connection that a case watches keeps them, and of its last queries.

use std::collections::{HashMap, VecDeque};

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
    /// The values that it was bound with, each with its type and whether it went as text.
    given: Vec<(Option<Vec<u8>>, u32, bool)>,
}

/// The types of the parameters of a statement, and its columns.
type Described = (Vec<u32>, Columns);

/// What the server said of each statement that a connection asked about: the types of its parameters and its columns.
/// sqlx asks once, and the other connections of the process prepare the same statement without asking.
static DESCRIBED: Mutex<Option<HashMap<String, Described>>> = Mutex::new(None);

fn described<T>(sql: &str, read: impl FnOnce(&mut Described) -> T) -> T {
    let mut described = DESCRIBED.lock().unwrap_or_else(PoisonError::into_inner);
    read(described.get_or_insert_with(HashMap::new).entry(sql.to_owned()).or_default())
}

static WATCHED: Mutex<Vec<(u32, VecDeque<Read>)>> = Mutex::new(Vec::new());

/// Keeps what the connection of this process of the server reads from now on.
pub fn watch(process: u32) {
    let mut watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
    if !watched.iter().any(|(known, _)| *known == process) {
        watched.push((process, VecDeque::new()));
    }
}

/// What `read` finds in the last query with this SQL. None: the relay didn't see it.
fn last_read<T>(process: u32, sql: &str, read: impl FnOnce(&Read) -> Option<T>) -> Option<T> {
    let watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
    let (_, reads) = watched.iter().find(|(known, _)| *known == process)?;
    read(reads.iter().rev().find(|read| read.sql == sql)?)
}

/// This column of the rows that the last query with this SQL gave. None: the relay didn't see it, or it has no such column.
pub fn column_read(process: u32, sql: &str, column: &str) -> Option<Vec<String>> {
    last_read(process, sql, |read| {
        let at = read.columns.iter().position(|(name, _)| name == column)?;
        read.rows.iter().map(|row| shown(row.get(at)?.as_deref()?, read.columns[at].1, read.in_text)).collect()
    })
}

/// How many rows the last query with this SQL gave.
pub fn rows_read(process: u32, sql: &str) -> Option<usize> {
    last_read(process, sql, |read| Some(read.rows.len()))
}

/// The name of a column, its type as `kind_of` tells it, and its value.
type Shown = (String, &'static str, Option<String>);

/// The rows that the last query with this SQL gave, each with the columns that are of a type that is read here.
pub fn rows_shown(process: u32, sql: &str) -> Option<Vec<Vec<Shown>>> {
    last_read(process, sql, |read| {
        let rows = read.rows.iter().map(|row| {
            let columns = read.columns.iter().zip(row);
            let columns = columns.filter_map(|((name, kind), value)| match value {
                Some(value) => shown(value, *kind, read.in_text).map(|value| (name.clone(), kind_of(*kind), Some(value))),
                None => Some((name.clone(), kind_of(*kind), None)),
            });
            columns.collect()
        });
        Some(rows.collect())
    })
}

/// Whether the server has a type as a boolean, a whole number or a text.
fn kind_of(kind: u32) -> &'static str {
    match kind {
        BOOLEAN => "b",
        20 | 21 | 23 => "i",
        _ => "s",
    }
}

/// The value of `$place` in the last query with this SQL, when it is of a type that is read here, which may be null.
pub fn given_to(process: u32, sql: &str, place: usize) -> Option<Option<String>> {
    typed(process, sql, place).map(|(_, value)| value)
}

/// The same value, with whether the server takes it as a text, a whole number or a boolean.
pub fn typed(process: u32, sql: &str, place: usize) -> Option<(&'static str, Option<String>)> {
    last_read(process, sql, |read| {
        let (value, kind, in_text) = read.given.get(place.checked_sub(1)?)?;
        let is = kind_of(*kind);
        match value {
            // A boolean in text is one letter.
            Some(value) if *in_text && *kind == BOOLEAN => Some((is, Some((value == b"t" || value == b"true").to_string()))),
            Some(value) => shown(value, *kind, *in_text).map(|value| (is, Some(value))),
            None => Some((is, None)),
        }
    })
}

/// The elements of the value of `$place`, when the server takes it as an array of one dimension: Laravel binds each one of
/// an `in (?, ?)`.
pub fn listed(process: u32, sql: &str, place: usize) -> Option<(&'static str, Vec<Option<String>>)> {
    last_read(process, sql, |read| {
        let (value, kind, in_text) = read.given.get(place.checked_sub(1)?)?;
        let of = match kind {
            1005 => 21,
            1007 => 23,
            1016 => 20,
            1009 | 1015 => 25,
            2951 => UUID,
            _ => return None,
        };
        let value = value.as_deref()?;
        let elements = if *in_text { elements_of(std::str::from_utf8(value).ok()?) } else { elements(value, of) };
        elements.map(|elements| (kind_of(of), elements))
    })
}

/// `{1,2}`. None for one that has quotes or another array.
fn elements_of(value: &str) -> Option<Vec<Option<String>>> {
    let inner = value.strip_prefix('{')?.strip_suffix('}')?;
    if inner.contains(['"', '{', '\\']) {
        return None;
    }
    Some(inner.split(',').filter(|_| !inner.is_empty()).map(|one| (!one.eq_ignore_ascii_case("null")).then(|| one.to_owned())).collect())
}

/// The binary form: how many dimensions, whether it has nulls, the type of its elements, how many and from which index, and
/// the elements as a DataRow has its values.
fn elements(value: &[u8], of: u32) -> Option<Vec<Option<String>>> {
    if number(value, 0)? == 0 {
        return Some(Vec::new());
    }
    if number(value, 0)? != 1 {
        return None;
    }
    let found = fields(value.get(20..)?, number(value, 12)? as usize)?;
    found.into_iter().map(|element| element.map_or(Some(None), |element| shown(&element, of, false).map(Some))).collect()
}

/// A query without its quotes, in small letters and with one space where there are more.
pub fn plain_sql(sql: &str) -> String {
    sql.replace('"', "").split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase()
}

/// The place of the value that a query asks the key of this table to have, so that it reads no other row of it:
/// `WHERE id = $1`, with or without a cast and the name of the table, alone or with more conditions that all hold.
pub fn keyed_by(sql: &str, table: &str, key: &str) -> Option<usize> {
    let sql = outermost(&uncast(&plain_sql(sql)));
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
        // timestamp without a time zone: microseconds since 2000.
        (1114, 8) => moment(i64::from_be_bytes(bytes.try_into().ok()?)),
        // text, character varying and the unknown type of a literal.
        (25 | 1043 | 705, _) => String::from_utf8(bytes.to_vec()).ok(),
        _ => None,
    }
}

/// A moment as PostgreSQL shows it: `2026-01-31 10:20:30.5`.
fn moment(micros: i64) -> Option<String> {
    const DAY: i64 = 86_400_000_000;
    let (days, rest) = (micros.div_euclid(DAY), micros.rem_euclid(DAY));
    // The days of the civil calendar since 0000-03-01, in eras of 400 years: 2000-01-01 is 730425 days after it.
    let days = days.checked_add(730_425)?;
    let (era, of_era) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let (year, month) = if month < 10 { (year + era * 400, month + 3) } else { (year + era * 400 + 1, month - 9) };
    if !(1..=9999).contains(&year) {
        return None;
    }
    let seconds = rest / 1_000_000;
    let mut shown = format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60);
    if rest % 1_000_000 != 0 {
        shown.push_str(format!(".{:06}", rest % 1_000_000).trim_end_matches('0'));
    }
    Some(shown)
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

/// The values of a row, where None is null.
type Values = Vec<Option<Vec<u8>>>;

/// The name of a statement, with the values that it was bound with and whether each went as text.
type Bound = (Vec<u8>, Vec<(Option<Vec<u8>>, bool)>);

/// What a connection says to the server and hears from it.
#[derive(Default)]
pub struct Wire {
    process: Option<u32>,
    statements: Vec<Statement>,
    described: VecDeque<Vec<u8>>,
    /// The name of each statement that the application bound, with its values.
    bound: VecDeque<Bound>,
    simple: Option<String>,
    /// The query that is being read, of a connection that a case watches.
    reading: Option<Read>,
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

/// ParameterDescription, and the end of Parse: the type of each one.
fn parameters(body: &[u8]) -> Option<Vec<u32>> {
    (0..short(body, 0)?).map(|at| number(body, 2 + at * 4)).collect()
}

/// Bind: the names of the portal and of the statement, the formats of the values, and the values as a DataRow has them.
/// A format is 1 for binary, and one alone is of all the values.
fn bind(body: &[u8]) -> Option<Bound> {
    let (_, rest) = terminated(body)?;
    let (name, rest) = terminated(rest)?;
    let formats = (0..short(rest, 0)?).map(|at| short(rest, 2 + at * 2)).collect::<Option<Vec<_>>>()?;
    let given = values(rest.get(2 + formats.len() * 2..)?)?;
    let is_text = |at: usize| if let [one] = formats[..] { one == 0 } else { formats.get(at).is_none_or(|format| *format == 0) };
    Some((name.to_vec(), given.into_iter().enumerate().map(|(at, value)| (value, is_text(at))).collect()))
}

/// DataRow: of each column, its length, which is -1 for null, and its value.
fn values(body: &[u8]) -> Option<Values> {
    fields(body.get(2..)?, short(body, 0)?)
}

fn fields(mut rest: &[u8], count: usize) -> Option<Values> {
    let mut found = Vec::new();
    for _ in 0..count {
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

/// The process of the server that a greeting names, in its BackendKeyData.
pub fn process_of(greeting: &[u8]) -> Option<u32> {
    let mut rest = greeting;
    while let (Some(kind), Some(length)) = (rest.first(), number(rest, 1)) {
        if *kind == b'K' {
            return number(rest, 5);
        }
        rest = rest.get(length as usize + 1..).unwrap_or_default();
    }
    None
}

/// Who is asked before a simple statement, such as the one that ends a transaction: what it answers is the error that the
/// statement fails with.
type Asked = std::sync::Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

static ENDINGS: Mutex<Vec<(u32, Asked)>> = Mutex::new(Vec::new());

/// Asks before each simple statement of this process of the server. None: nobody is asked any more.
pub fn ask_before(process: u32, asked: Option<Asked>) {
    let mut endings = ENDINGS.lock().unwrap_or_else(PoisonError::into_inner);
    endings.retain(|(known, _)| *known != process);
    endings.extend(asked.map(|asked| (process, asked)));
}

/// The message of the application, or one that fails with the error that the test gives in its place.
pub fn allowed(process: Option<u32>, given: Vec<u8>) -> Vec<u8> {
    if given.first() != Some(&b'Q') {
        return given;
    }
    let asked = ENDINGS.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|(known, _)| Some(*known) == process).map(|(_, asked)| asked.clone());
    let sql = String::from_utf8_lossy(given.get(5..given.len() - 1).unwrap_or_default()).into_owned();
    let Some(why) = asked.and_then(|asked| asked(&sql)) else { return given };
    let refused = format!("DO $refused$ BEGIN RAISE EXCEPTION USING MESSAGE = '{}'; END $refused$\0", why.replace('\'', "''"));
    message(b'Q', refused.as_bytes())
}

/// Whether the condition of an update only says that the columns that it sets had other values: `(name != $5 or …)`.
pub fn only_if_changed(condition: &str, columns: &str) -> bool {
    let Some(options) = condition.strip_prefix('(').and_then(|options| options.strip_suffix(')')) else { return false };
    let is_number = |text: &str| text.strip_prefix('$').is_some_and(|number| !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()));
    let is_value = |text: &str| is_number(text) || text.strip_prefix("cast(").and_then(|cast| cast.strip_suffix(')')).and_then(|cast| cast.split_once(" as ")).is_some_and(|(value, kind)| is_number(value) && !kind.contains(['(', ')']));
    let other = |option: &str| {
        let (column, compares) = option.split_once(' ')?;
        let value = ["!= ", "<> ", "is distinct from "].iter().find_map(|word| compares.strip_prefix(word))?;
        is_value(value).then(|| column.to_owned())
    };
    let compared: Vec<String> = options.split(" or ").filter_map(other).collect();
    // A null is another value too, which `!=` does not say.
    // `($7 and team_id is not null)` of one set as `case when $3 then null else team_id end`.
    let is_emptied = |option: &str| {
        let column = option.strip_prefix('(').and_then(|option| option.strip_suffix(" is not null)")?.split_once(" and ")).filter(|(asked, _)| is_number(asked));
        column.is_some_and(|(_, column)| {
            let emptied = |set: &str| set.strip_prefix(&format!("{column} = case when ")).and_then(|set| set.strip_suffix(&format!(" then null else {column} end"))).is_some_and(is_number);
            columns.split(", ").any(emptied)
        })
    };
    let is_change = |option: &str| other(option).is_some() || is_emptied(option) || option.strip_suffix(" is null").is_some_and(|column| compared.iter().any(|known| known == column));
    !compared.is_empty() && options.split(" or ").all(is_change) && compared.iter().all(|column| columns.split(", ").any(|set| set.split_once(" = ").is_some_and(|(name, _)| name == column)))
}

impl Wire {
    /// Of the session that begins with this greeting.
    pub fn of(greeting: &[u8]) -> Self {
        let mut wire = Self::default();
        wire.process = process_of(greeting);
        wire
    }

    pub fn process(&self) -> Option<u32> {
        self.process
    }

    /// A message of the application: Parse, Describe, Bind or a simple Query.
    pub fn sent(&mut self, message: &[u8]) {
        let body = message.get(5..).unwrap_or_default();
        match message[0] {
            b'P' => {
                let Some((name, rest)) = terminated(body) else { return };
                let Some((sql, types)) = terminated(rest) else { return };
                let sql = String::from_utf8_lossy(sql).into_owned();
                self.statements.retain(|known| known.name != name);
                let (known, columns) = described(&sql, |known| known.clone());
                let takes = if known.is_empty() { parameters(types).unwrap_or_default() } else { known };
                self.statements.push(Statement { name: name.to_vec(), sql, columns, takes });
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
                    described(&statement.sql, |known| known.0.clone_from(&statement.takes));
                }
            }
            b'T' => match (self.described.pop_front(), &self.simple) {
                (Some(name), _) => {
                    if let Some(statement) = self.statements.iter_mut().find(|known| known.name == name) {
                        statement.columns = columns(body).unwrap_or_default();
                        described(&statement.sql, |known| known.1.clone_from(&statement.columns));
                    }
                }
                (None, Some(sql)) => {
                    self.reading = self.is_watched().then(|| Read { sql: sql.clone(), columns: columns(body).unwrap_or_default(), rows: Vec::new(), in_text: true, given: Vec::new() });
                }
                (None, None) => {}
            },
            b'n' => {
                self.described.pop_front();
            }
            b'2' => {
                self.reading = self.bound.pop_front().filter(|_| self.is_watched()).and_then(|(name, given)| {
                    let statement = self.statements.iter().find(|known| known.name == name)?;
                    let given = given.into_iter().zip(&statement.takes).map(|((value, in_text), kind)| (value, *kind, in_text)).collect();
                    Some(Read { sql: statement.sql.clone(), columns: statement.columns.clone(), rows: Vec::new(), in_text: false, given })
                });
            }
            b'D' => {
                if let Some(read) = &mut self.reading {
                    read.rows.extend(values(body));
                }
            }
            b'C' => {
                let Some(read) = self.reading.take() else { return };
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
