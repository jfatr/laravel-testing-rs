//! What the relay of the evaluator reads of the messages of PostgreSQL: the rows that a query of the application gave.

use std::sync::{Mutex, PoisonError};

mod wire {
    use super::*;
    include!("../migration/unit/wire.rs");
}

use wire::{
    Wire, allowed, ask_before, column_read, given_to, keyed_by, listed, only_if_changed, rows_read,
    rows_shown, typed, watch,
};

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
fn a_statement_that_another_connection_described_has_its_types_and_columns() {
    const DUE: &str = "SELECT due_at, is_open, title FROM tasks WHERE project_id = CAST($1 AS uuid) AND due_at > $2";
    let bind = |name: &str| {
        let key = b"0198a4c0-0000-7000-8000-000000000001";
        let bytes = [
            &[0][..],
            name.as_bytes(),
            &[0, 0, 2, 0, 0, 0, 1, 0, 2],
            &(key.len() as u32).to_be_bytes(),
            key,
            &8_u32.to_be_bytes(),
            &823_083_630_500_000_i64.to_be_bytes(),
            &[0, 1, 0, 1],
        ];
        message(b'B', &bytes.concat())
    };
    let mut first = session(4006);
    first.sent(&message(b'P', format!("s1\0{DUE}\0\0\0").as_bytes()));
    first.sent(&message(b'D', b"Ss1\0"));
    first.received(&message(
        b't',
        &[
            &[0, 2][..],
            &2950_u32.to_be_bytes(),
            &1114_u32.to_be_bytes(),
        ]
        .concat(),
    ));
    first.received(&row_description(&[
        ("due_at", 1114),
        ("is_open", 16),
        ("title", 25),
    ]));
    // sqlx has what the server said of it, and doesn't ask again on another connection.
    let mut second = session(4007);
    watch(4007);
    second.sent(&message(b'P', format!("s9\0{DUE}\0\0\0").as_bytes()));
    second.sent(&bind("s9"));
    second.received(&message(b'2', b""));
    second.received(&row(&[
        Some(&823_083_630_500_000_i64.to_be_bytes()),
        Some(&[1]),
        None,
    ]));
    second.received(&message(b'C', b"SELECT 1\0"));
    assert_eq!(
        typed(4007, DUE, 1),
        Some(("s", Some("0198a4c0-0000-7000-8000-000000000001".to_owned())))
    );
    let moment = Some("2026-01-30 10:20:30.5".to_owned());
    assert_eq!(typed(4007, DUE, 2), Some(("s", moment.clone())));
    let shown = [
        ("due_at".to_owned(), "s", moment),
        ("is_open".to_owned(), "b", Some("true".to_owned())),
        ("title".to_owned(), "s", None),
    ];
    assert_eq!(rows_shown(4007, DUE), Some(vec![shown.to_vec()]));
}

#[test]
fn an_array_gives_each_of_its_values() {
    const SOME: &str = "SELECT id FROM tasks WHERE id = ANY($1) AND state = ANY($2)";
    let mut wire = session(4008);
    watch(4008);
    wire.sent(&message(b'P', format!("s1\0{SOME}\0\0\0").as_bytes()));
    wire.sent(&message(b'D', b"Ss1\0"));
    wire.received(&message(
        b't',
        &[
            &[0, 2][..],
            &1016_u32.to_be_bytes(),
            &1009_u32.to_be_bytes(),
        ]
        .concat(),
    ));
    wire.received(&row_description(&[("id", 20)]));
    let ids = [
        &1_u32.to_be_bytes()[..],
        &1_u32.to_be_bytes(),
        &20_u32.to_be_bytes(),
        &2_u32.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &8_u32.to_be_bytes(),
        &17_i64.to_be_bytes(),
        &u32::MAX.to_be_bytes(),
    ]
    .concat();
    let mut run = |states: &[u8]| {
        let values = [
            &b"\0s1\0"[..],
            &[0, 2, 0, 1, 0, 0, 0, 2],
            &(ids.len() as u32).to_be_bytes(),
            &ids,
            &(states.len() as u32).to_be_bytes(),
            states,
            &[0, 1, 0, 1],
        ]
        .concat();
        wire.sent(&message(b'B', &values));
        wire.received(&message(b'2', b""));
        wire.received(&message(b'C', b"SELECT 0\0"));
    };
    run(b"{open,closed}");
    assert_eq!(
        listed(4008, SOME, 1),
        Some(("i", vec![Some("17".to_owned()), None]))
    );
    assert_eq!(
        listed(4008, SOME, 2),
        Some((
            "s",
            vec![Some("open".to_owned()), Some("closed".to_owned())]
        ))
    );
    run(b"{}");
    assert_eq!(listed(4008, SOME, 2), Some(("s", Vec::new())));
    run(b"{\"a,b\"}");
    assert_eq!(listed(4008, SOME, 2), None);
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

/// A text goes as it is beside a number in the binary form, and a query may give one form for them all.
#[test]
fn each_value_of_a_query_is_read_in_the_form_that_it_went_in() {
    const CLAIM: &str = "UPDATE tasks SET agent = $1, is_urgent = $2 WHERE id = $3";
    let mut wire = session(4009);
    watch(4009);
    wire.sent(&message(b'P', format!("s3\0{CLAIM}\0\0\0").as_bytes()));
    wire.sent(&message(b'D', b"Ss3\0"));
    let types = [25_u32, 16, 20].map(u32::to_be_bytes).concat();
    wire.received(&message(b't', &[&[0, 3][..], &types].concat()));
    wire.received(&message(b'n', b""));
    let mut run = |formats: &[u8], values: [Option<&[u8]>; 3]| {
        let mut body = [&b"\0s3\0"[..], formats, &[0, 3]].concat();
        for value in values {
            body.extend(
                value
                    .map_or(u32::MAX, |value| value.len() as u32)
                    .to_be_bytes(),
            );
            body.extend(value.unwrap_or_default());
        }
        wire.sent(&message(b'B', &body));
        wire.received(&message(b'2', b""));
        wire.received(&message(b'C', b"UPDATE 1\0"));
        [1, 2, 3].map(|place| typed(4009, CLAIM, place))
    };
    let known = |value: &str, kind| Some((kind, Some(value.to_owned())));
    let expected = [known("codex", "s"), known("true", "b"), known("17", "i")];
    let id = 17_i64.to_be_bytes();
    assert_eq!(
        run(
            &[0, 3, 0, 0, 0, 0, 0, 1],
            [Some(b"codex"), Some(b"t"), Some(&id)]
        ),
        expected
    );
    assert_eq!(
        run(&[0, 1, 0, 1], [Some(b"codex"), Some(&[1]), Some(&id)]),
        expected
    );
    assert_eq!(
        run(&[0, 0], [Some(b"codex"), Some(b"t"), Some(b"17")]),
        expected
    );
    assert_eq!(
        run(&[0, 0], [None, Some(b"f"), None]),
        [Some(("s", None)), known("false", "b"), Some(("i", None))]
    );
}

#[test]
fn a_statement_fails_with_the_error_that_the_test_gives_and_only_in_its_session() {
    let commit = message(b'Q', b"COMMIT\0");
    let refuses = |sql: &str| (sql == "COMMIT").then(|| "it's down".to_owned());
    ask_before(31, Some(std::sync::Arc::new(refuses)));
    assert_eq!(session(31).process(), Some(31));

    let refused = allowed(Some(31), commit.clone());
    let sql = String::from_utf8_lossy(&refused[5..]).into_owned();
    assert!(
        sql.contains("RAISE EXCEPTION USING MESSAGE = 'it''s down'"),
        "{sql}"
    );
    assert_eq!(message(b'Q', &refused[5..]), refused);

    let begin = message(b'Q', b"BEGIN\0");
    assert_eq!(allowed(Some(31), begin.clone()), begin);
    let bound = message(b'P', b"\0COMMIT\0\0\0");
    assert_eq!(allowed(Some(31), bound.clone()), bound);
    assert_eq!(allowed(Some(32), commit.clone()), commit);
    ask_before(31, None);
    assert_eq!(allowed(Some(31), commit.clone()), commit);
}

#[test]
fn an_update_may_ask_whether_the_row_changes_but_no_other_condition() {
    let sets = "name = $1, color = $2, updated_at = $3";
    assert!(only_if_changed("(name != $5 or color != $6)", sets));
    assert!(only_if_changed("(name is distinct from $5)", sets));
    assert!(only_if_changed(
        "(name != cast($5 as uuid) or color <> $6)",
        sets
    ));
    assert!(only_if_changed("(name != $5 or name is null)", sets));
    let empties = "name = $1, team_id = case when $2 then null else team_id end";
    let asks = "(name != $5 or ($6 and team_id is not null))";
    assert!(only_if_changed(asks, empties));
    assert!(!only_if_changed(asks, sets));
    assert!(!only_if_changed(asks, "name = $1, team_id = $2"));
    assert!(!only_if_changed(
        "(name != $5 or ($6 and name is not null))",
        empties
    ));
    assert!(!only_if_changed(
        "(name != $5 or (status = $6 and team_id is not null))",
        empties
    ));
    // What Eloquent writes through a query, which fires no event.
    assert!(!only_if_changed("status = $5", sets));
    assert!(!only_if_changed("(status != $5)", sets));
    assert!(!only_if_changed("(name = $5)", sets));
    assert!(!only_if_changed("(name != $5) and (status = $6)", sets));
    for other in [
        "(name != $5 and status = $6)",
        "(name != $5 or status = $6)",
        "(name != $5 or status != $6)",
        "(name != $5 or color is null)",
        "(name is null)",
        "(name != $5 + status)",
    ] {
        assert!(!only_if_changed(other, sets), "{other}");
    }
}
