//! What the relay of the evaluator reads of the messages of PostgreSQL: the rows that a query of the application gave.

use std::sync::{Mutex, PoisonError};

mod wire {
    use super::*;
    include!("../migration/unit/wire.rs");
}

use wire::{Wire, column_read, given_to, keyed_by, rows_read, watch};

fn message(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut message = vec![kind];
    message.extend((body.len() as u32 + 4).to_be_bytes());
    message.extend(body);
    message
}

/// Each with its table, its place there, its type, its length, its modifier and its format.
fn row_description(columns: &[(&str, u32)]) -> Vec<u8> {
    let mut body = (columns.len() as u16).to_be_bytes().to_vec();
    for (name, kind) in columns {
        body.extend(name.as_bytes());
        body.extend([0, 0, 0, 9, 9, 0, 1]);
        body.extend(kind.to_be_bytes());
        body.extend([0, 16, 255, 255, 255, 255, 0, 1]);
    }
    message(b'T', &body)
}

fn row(values: &[Option<&[u8]>]) -> Vec<u8> {
    let mut body = (values.len() as u16).to_be_bytes().to_vec();
    for value in values {
        body.extend(
            value
                .map_or(u32::MAX, |value| value.len() as u32)
                .to_be_bytes(),
        );
        body.extend(value.unwrap_or_default());
    }
    message(b'D', &body)
}

fn session(process: u32) -> Wire {
    let mut greeting = message(b'R', &[0, 0, 0, 0]);
    greeting.extend(message(b'S', b"TimeZone\0UTC\0"));
    greeting.extend(message(
        b'K',
        &[&process.to_be_bytes()[..], &[1, 2, 3, 4]].concat(),
    ));
    greeting.extend(message(b'Z', b"I"));
    Wire::of(&greeting)
}

const SQL: &str = "SELECT id, title FROM issues WHERE id = ANY($1)";

fn prepare(wire: &mut Wire) {
    wire.sent(&message(b'P', format!("s1\0{SQL}\0\0\0").as_bytes()));
    wire.sent(&message(b'D', b"Ss1\0"));
    wire.received(&message(b'1', b""));
    wire.received(&message(b't', &[0, 0]));
    wire.received(&row_description(&[("id", 2950), ("title", 25)]));
    wire.received(&message(b'Z', b"T"));
}

fn run(wire: &mut Wire, rows: &[&[Option<&[u8]>]]) {
    wire.sent(&message(b'B', b"\0s1\0\0\0\0\0\0\0"));
    wire.received(&message(b'2', b""));
    for values in rows {
        wire.received(&row(values));
    }
    wire.received(&message(b'C', b"SELECT\0"));
    wire.received(&message(b'Z', b"T"));
}

#[test]
fn the_rows_of_a_prepared_query_are_known_by_their_key() {
    let mut wire = session(4001);
    // Prepared before anyone asks for its rows, as a statement that the application uses again.
    prepare(&mut wire);
    watch(4001);
    let (first, second) = ([0x11; 16], [0xab; 16]);
    run(
        &mut wire,
        &[
            &[Some(&second), Some(b"b")],
            &[Some(&first), None],
            &[Some(&second), Some(b"b")],
        ],
    );
    let (first, second) = (
        "11111111-1111-1111-1111-111111111111".to_owned(),
        "abababab-abab-abab-abab-abababababab".to_owned(),
    );
    assert_eq!(
        column_read(4001, SQL, "id"),
        Some(vec![second.clone(), first, second])
    );
    assert_eq!(column_read(4001, SQL, "ticket_id"), None);
    // A null is no key.
    assert_eq!(column_read(4001, SQL, "title"), None);
    // The last one counts, also when it gave no row.
    run(&mut wire, &[]);
    assert_eq!(column_read(4001, SQL, "id"), Some(Vec::new()));
}

#[test]
fn a_query_of_another_connection_or_that_nobody_watched_tells_nothing() {
    let mut wire = session(4002);
    prepare(&mut wire);
    run(&mut wire, &[&[Some(&[1; 16]), None]]);
    assert_eq!(column_read(4002, SQL, "id"), None);
    watch(4002);
    assert_eq!(column_read(4002, SQL, "id"), None);
    run(&mut wire, &[&[Some(&[1; 16]), None]]);
    assert!(column_read(4002, SQL, "id").is_some());
    assert_eq!(column_read(4003, SQL, "id"), None);
    // Its connection closed, and the server may give its process to another one.
    drop(wire);
    assert_eq!(column_read(4002, SQL, "id"), None);
}

#[test]
fn a_simple_query_gives_its_keys_as_text_and_a_failed_one_none() {
    let mut wire = session(4004);
    watch(4004);
    wire.sent(&message(b'Q', b"SELECT id FROM tasks\0"));
    wire.received(&row_description(&[("id", 20)]));
    wire.received(&row(&[Some(b"17")]));
    wire.received(&message(b'C', b"SELECT 1\0"));
    wire.received(&message(b'Z', b"I"));
    assert_eq!(
        column_read(4004, "SELECT id FROM tasks", "id"),
        Some(vec!["17".to_owned()])
    );
    prepare(&mut wire);
    wire.sent(&message(b'B', b"\0s1\0\0\0\0\0\0\0"));
    wire.received(&message(b'E', b"SERROR\0\0"));
    wire.received(&message(b'Z', b"E"));
    assert_eq!(column_read(4004, SQL, "id"), None);
}

#[test]
fn a_query_without_the_key_tells_what_it_asked_for_and_how_many_rows_it_gave() {
    const BOARD: &str = "SELECT project_id FROM tasks WHERE id = $1 AND title = $2 FOR UPDATE";
    let mut wire = session(4005);
    watch(4005);
    wire.sent(&message(b'P', format!("s2\0{BOARD}\0\0\0").as_bytes()));
    wire.sent(&message(b'D', b"Ss2\0"));
    wire.received(&message(
        b't',
        &[&[0, 2][..], &20_u32.to_be_bytes(), &25_u32.to_be_bytes()].concat(),
    ));
    wire.received(&row_description(&[("project_id", 2950)]));
    let values: Vec<u8> = [
        &b"\0s2\0"[..],
        &[0, 1, 0, 1, 0, 2],
        &8_u32.to_be_bytes(),
        &17_i64.to_be_bytes(),
        &3_u32.to_be_bytes(),
        b"new",
        &[0, 1, 0, 1],
    ]
    .concat();
    wire.sent(&message(b'B', &values));
    wire.received(&message(b'2', b""));
    wire.received(&row(&[Some(&[7; 16])]));
    wire.received(&message(b'C', b"SELECT 1\0"));
    assert_eq!(column_read(4005, BOARD, "id"), None);
    assert_eq!(rows_read(4005, BOARD), Some(1));
    let place = keyed_by(BOARD, "tasks", "id").unwrap();
    assert_eq!(given_to(4005, BOARD, place), Some(Some("17".to_owned())));
    assert_eq!(given_to(4005, BOARD, 2), Some(Some("new".to_owned())));
    assert_eq!(given_to(4005, BOARD, 3), None);
}

#[test]
fn only_a_condition_of_the_query_itself_says_its_key() {
    let of = |sql: &str| keyed_by(sql, "tasks", "id");
    assert_eq!(of("SELECT title FROM tasks WHERE id = $1"), Some(1));
    assert_eq!(
        of(
            "SELECT title FROM tasks\n WHERE tasks.deleted_at IS NULL AND tasks.id = CAST($3 AS bigint) LIMIT 1"
        ),
        Some(3)
    );
    assert_eq!(
        of(
            "SELECT task.title FROM tasks AS task JOIN projects ON projects.id = task.project_id WHERE task.id = $2"
        ),
        Some(2)
    );
    for other in [
        "SELECT title FROM tasks WHERE parent_id = $1",
        "SELECT title FROM tasks WHERE id = $1 OR parent_id = $1",
        "SELECT title FROM tasks WHERE id = $1 + 1",
        "SELECT title FROM tasks WHERE id = ANY($1)",
        "SELECT title FROM tasks WHERE EXISTS (SELECT 1 FROM links WHERE links.kind = $2 AND id = $1)",
        "SELECT title FROM tasks JOIN projects ON true WHERE id = $1",
        "SELECT title FROM tasks JOIN projects ON true WHERE projects.id = $1",
        "SELECT title FROM tasks",
        "SELECT id FROM projects WHERE id = $1",
    ] {
        assert_eq!(of(other), None, "{other}");
    }
}
