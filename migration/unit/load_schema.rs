// The tables of the PHP application's test database: the migration of the crates that `suite rust` and
// `suite browser` write, which add SCHEMA, the text of schema.sql.

use laravel::db::{AssertSqlSafe, DatabaseError, Driver, Transaction};
use std::sync::{Mutex, PoisonError};

/// Why the tables couldn't be made, in this run. The cases that come after don't try again.
static CAUSES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if let Some(cause) = CAUSES.lock().unwrap_or_else(PoisonError::into_inner).first() {
        return Err(failure(told(cause)));
    }
    let (error, undone) = if matches!(tx.driver(), Driver::MySql | Driver::MariaDb) {
        // Each CREATE TABLE commits there, and takes away the savepoint that an attempt would go back to.
        let Err(error) = run(tx, SCHEMA).await else { return Ok(()) };
        (error, false)
    } else {
        let mut attempt = tx.begin().await?;
        let Err(error) = run(&mut attempt, SCHEMA).await else {
            return attempt.commit().await;
        };
        (error, attempt.rollback().await.is_ok())
    };
    let cause = message(&error);
    let (cause, place) = if cause == "out of shared memory" {
        // One statement at a time would take as many locks again.
        (cause, ". The PostgreSQL server has no room for more locks: raise its max_locks_per_transaction and restart it, or run with fewer --workers".to_owned())
    } else if !undone {
        (said(&cause, ""), String::new())
    } else {
        match find(tx, &cause).await {
            Ok(Some((line, statement))) => (said(&cause, statement), format!(", at line {line}: {}", start(statement))),
            Ok(None) => (said(&cause, ""), String::new()),
            Err(()) => return Ok(()),
        }
    };
    let mut causes = CAUSES.lock().unwrap_or_else(PoisonError::into_inner);
    if causes.contains(&cause) {
        return Err(failure(told(&cause)));
    }
    let text = format!("schema.sql doesn't load: {cause}{place}");
    causes.push(cause);
    Err(failure(text))
}

fn failure(text: String) -> laravel::Error {
    std::io::Error::other(text).into()
}

fn told(cause: &str) -> String {
    format!("schema.sql doesn't load: {cause} (another case of this run says more)")
}

async fn run(tx: &mut Transaction<'_>, sql: &'static str) -> laravel::Result<()> {
    tx.query(AssertSqlSafe(sql)).unprepared().await?;
    Ok(())
}

/// What the database says, without the query: here it is the whole schema.
fn message(error: &laravel::Error) -> String {
    match error.downcast_ref::<DatabaseError>() {
        Some(error) => error.to_string(),
        None => error.to_string().split(" (Connection: ").next().unwrap_or_default().to_owned(),
    }
}

/// The statement that fails so, which PostgreSQL doesn't name: runs them again one by one. An error when
/// they all run this time.
async fn find(tx: &mut Transaction<'_>, cause: &str) -> Result<Option<(usize, &'static str)>, ()> {
    for (line, statement) in statements(SCHEMA) {
        if let Err(error) = run(tx, statement).await {
            // Another error is of a statement that was cut where it doesn't end.
            return Ok((message(&error) == cause).then_some((line, statement)));
        }
    }
    Err(())
}

/// Whether a statement is of the tables. Any other may have the data of a row, which no log should.
fn is_of_the_tables(statement: &str) -> bool {
    let word = statement.split_whitespace().next().unwrap_or_default().to_ascii_uppercase();
    matches!(word.as_str(), "CREATE" | "ALTER" | "DROP" | "COMMENT" | "SET" | "GRANT" | "REVOKE")
}

/// What the database says of a statement, without the value that it refuses: `invalid input syntax for type integer: "x"`.
fn said(cause: &str, statement: &str) -> String {
    let first = cause.lines().next().unwrap_or_default();
    if is_of_the_tables(statement) {
        return first.to_owned();
    }
    let end = [": \"", " at or near \""].iter().filter_map(|value| first.find(value)).min();
    end.map_or(first, |end| &first[..end]).to_owned()
}

/// The first line of a statement, or what fits of it: of one with data, what comes before them.
fn start(statement: &str) -> String {
    let mut first = statement.lines().next().unwrap_or_default();
    if !is_of_the_tables(statement) {
        let upper = first.to_ascii_uppercase();
        let word = upper.split(|letter: char| !letter.is_ascii_alphabetic()).next().unwrap_or_default().len();
        if !matches!(&upper[..word], "INSERT" | "COPY" | "UPDATE" | "DELETE" | "SELECT" | "DO") {
            // The rows of a COPY.
            return "…".to_owned();
        }
        let ends = ["VALUES", " SELECT ", " SET ", " WHERE ", " INSERT ", "'", "$"];
        // The body of a DO is code, up to what it writes.
        let ends = if word == 2 { &ends[..ends.len() - 1] } else { &ends[..] };
        let end = ends.iter().filter_map(|end| upper[word..].find(end)).min();
        first = end.map_or(first, |end| first[..word + end].trim_end());
    }
    let short: String = first.chars().take(200).collect();
    if short.len() < statement.trim_end().len() { short + " …" } else { short }
}

/// The statements of a dump, each with its line. A semicolon in a text, a name, a comment or the body of a
/// function ends none.
fn statements(sql: &str) -> Vec<(usize, &str)> {
    let bytes = sql.as_bytes();
    let (mut found, mut from, mut at) = (Vec::new(), None, 0);
    let after = |at: usize, end: &str| sql[at..].find(end).map_or(sql.len(), |length| at + length + end.len());
    while at < bytes.len() {
        let next = match bytes[at] {
            b'-' if sql[at..].starts_with("--") => {
                at = after(at, "\n");
                continue;
            }
            b'/' if sql[at..].starts_with("/*") => {
                at = after(at, "*/");
                continue;
            }
            byte if byte.is_ascii_whitespace() => {
                at += 1;
                continue;
            }
            b';' => {
                if let Some(from) = from.take() {
                    found.push((from, &sql[from..=at]));
                }
                at += 1;
                continue;
            }
            b'\'' => {
                let escapes = at > 0 && matches!(bytes[at - 1], b'E' | b'e') && (at < 2 || !is_of_a_name(bytes[at - 2]));
                let mut end = at + 1;
                while end < bytes.len() && bytes[end] != b'\'' {
                    end += if escapes && bytes[end] == b'\\' { 2 } else { 1 };
                }
                end + 1
            }
            b'"' => after(at + 1, "\""),
            b'$' if at == 0 || !is_of_a_name(bytes[at - 1]) => {
                let length = bytes[at + 1..].iter().take_while(|byte| is_of_a_name(**byte)).count();
                if bytes.get(at + 1 + length) == Some(&b'$') {
                    let tag = &sql[at..at + length + 2];
                    after(at + tag.len(), tag)
                } else {
                    at + 1
                }
            }
            _ => at + 1,
        };
        from.get_or_insert(at);
        at = next;
    }
    if let Some(from) = from {
        found.push((from, &sql[from..]));
    }
    let (mut line, mut read) = (1, 0);
    found
        .into_iter()
        .map(|(from, statement)| {
            line += bytes[read..from].iter().filter(|byte| **byte == b'\n').count();
            read = from;
            (line, statement)
        })
        .collect()
}

fn is_of_a_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}
