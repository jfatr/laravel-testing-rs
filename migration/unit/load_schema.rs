// The tables of the PHP application's test database: the migration of the crates that `suite rust` and
// `suite browser` write, which add SCHEMA, the text of schema.sql.

use laravel::db::{AssertSqlSafe, DatabaseError, Transaction};
use std::sync::{Mutex, PoisonError};

/// Why the tables couldn't be made, in this run. The cases that come after don't try again.
static CAUSES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if let Some(cause) = CAUSES.lock().unwrap_or_else(PoisonError::into_inner).first() {
        return Err(failure(told(cause)));
    }
    let mut attempt = tx.begin().await?;
    let Err(error) = run(&mut attempt, SCHEMA).await else {
        return attempt.commit().await;
    };
    let undone = attempt.rollback().await.is_ok();
    let cause = message(&error);
    let place = if cause == "out of shared memory" {
        // One statement at a time would take as many locks again.
        ". The PostgreSQL server has no room for more locks: raise its max_locks_per_transaction and restart it, or run with fewer --workers".to_owned()
    } else if !undone {
        String::new()
    } else {
        match find(tx, &cause).await {
            Ok(place) => place,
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
async fn find(tx: &mut Transaction<'_>, cause: &str) -> Result<String, ()> {
    for (line, statement) in statements(SCHEMA) {
        if let Err(error) = run(tx, statement).await {
            // Another error is of a statement that was cut where it doesn't end.
            return Ok(if message(&error) == cause { format!(", at line {line}: {}", start(statement)) } else { String::new() });
        }
    }
    Err(())
}

/// The first line of a statement, or what fits of it.
fn start(statement: &str) -> String {
    let first = statement.lines().next().unwrap_or_default();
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
