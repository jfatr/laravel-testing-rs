//! The savepoint around each query of a test, which the relay of the evaluator answers and sends with the next query.

mod checkout {
    include!("../migration/unit/checkout.rs");
}

use checkout::{Answer, Checkout, Guests, Paths};

const RELEASE: &str = "RELEASE SAVEPOINT laravel_checkout";
const SAVEPOINT: &str = "SAVEPOINT laravel_checkout";

fn message(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut message = vec![kind];
    message.extend((body.len() as u32 + 4).to_be_bytes());
    message.extend(body);
    message
}

fn query(sql: &str) -> Vec<u8> {
    message(b'Q', format!("{sql}\0").as_bytes())
}

fn tag(name: &str) -> Vec<u8> {
    message(b'C', format!("{name}\0").as_bytes())
}

fn ready(state: u8) -> Vec<u8> {
    message(b'Z', &[state])
}

/// What the server gets for a message, which the relay must not answer.
fn passes(checkout: &mut Checkout, asked: &[u8]) -> Vec<u8> {
    let mut sent = Vec::new();
    assert_eq!(checkout.asked(asked, &mut sent), None);
    sent
}

/// The answer of the relay to a message, of which the server must get nothing.
fn answers(checkout: &mut Checkout, asked: &[u8]) -> Vec<u8> {
    let mut sent = Vec::new();
    let answer = checkout.asked(asked, &mut sent).expect("an answer");
    assert!(sent.is_empty());
    answer
}

/// Runs a statement that the server gets as it is.
fn runs(checkout: &mut Checkout, sql: &str, name: &str, state: u8) {
    assert_eq!(passes(checkout, &query(sql)), query(sql));
    assert_eq!(checkout.answered(&tag(name)), Answer::Application);
    assert_eq!(checkout.answered(&ready(state)), Answer::Application);
}

/// A transaction with its first savepoint, which the server made.
fn open() -> Checkout {
    let mut checkout = Checkout::default();
    runs(&mut checkout, "BEGIN", "BEGIN", b'T');
    runs(&mut checkout, SAVEPOINT, "SAVEPOINT", b'T');
    checkout
}

#[test]
fn the_savepoint_goes_with_the_next_query() {
    let mut checkout = open();
    runs(&mut checkout, "select 1", "SELECT 1", b'T');
    assert_eq!(
        answers(&mut checkout, &query(RELEASE)),
        [tag("RELEASE"), ready(b'T')].concat()
    );
    assert_eq!(
        answers(&mut checkout, &query(SAVEPOINT)),
        [tag("SAVEPOINT"), ready(b'T')].concat()
    );
    let both = query(&format!("{RELEASE}; {SAVEPOINT}"));
    assert_eq!(
        passes(&mut checkout, &query("select 2")),
        [both, query("select 2")].concat()
    );
    for held in [tag("RELEASE"), tag("SAVEPOINT"), ready(b'T')] {
        assert_eq!(checkout.answered(&held), Answer::Relay);
    }
    assert_eq!(checkout.answered(&tag("SELECT 1")), Answer::Application);
    assert_eq!(checkout.answered(&ready(b'T')), Answer::Application);
    answers(&mut checkout, &query(RELEASE));
}

#[test]
fn a_release_alone_goes_before_what_comes_next() {
    let mut checkout = open();
    answers(&mut checkout, &query(RELEASE));
    assert_eq!(
        passes(&mut checkout, &query("COMMIT")),
        [query(RELEASE), query("COMMIT")].concat()
    );
    assert_eq!(checkout.answered(&tag("RELEASE")), Answer::Relay);
    assert_eq!(checkout.answered(&ready(b'T')), Answer::Relay);
    assert_eq!(checkout.answered(&tag("COMMIT")), Answer::Application);
    assert_eq!(checkout.answered(&ready(b'I')), Answer::Application);
    // The server says that there is no such savepoint.
    assert_eq!(passes(&mut checkout, &query(RELEASE)), query(RELEASE));
}

#[test]
fn the_server_answers_when_the_savepoint_may_not_be_there() {
    let mut outside = Checkout::default();
    assert_eq!(passes(&mut outside, &query(SAVEPOINT)), query(SAVEPOINT));

    let mut failed = open();
    assert_eq!(
        passes(&mut failed, &query("select 1/0")),
        query("select 1/0")
    );
    assert_eq!(
        failed.answered(&message(b'E', b"SERROR\0\0")),
        Answer::Application
    );
    assert_eq!(failed.answered(&ready(b'E')), Answer::Application);
    assert_eq!(passes(&mut failed, &query(RELEASE)), query(RELEASE));

    for (sql, name) in [
        ("ROLLBACK TO SAVEPOINT other", "ROLLBACK"),
        ("RELEASE SAVEPOINT other", "RELEASE"),
    ] {
        let mut taken = open();
        runs(&mut taken, sql, name, b'T');
        assert_eq!(passes(&mut taken, &query(RELEASE)), query(RELEASE));
    }
}

#[test]
fn nothing_is_answered_before_its_turn() {
    let mut checkout = open();
    passes(&mut checkout, &query("select 1"));
    assert_eq!(passes(&mut checkout, &query(RELEASE)), query(RELEASE));

    let mut unfinished = open();
    passes(&mut unfinished, &message(b'P', b"\0select 1\0\0\0"));
    assert_eq!(passes(&mut unfinished, &query(RELEASE)), query(RELEASE));
}

#[test]
fn a_savepoint_that_the_server_refuses_loses_the_session() {
    let mut checkout = open();
    answers(&mut checkout, &query(RELEASE));
    answers(&mut checkout, &query(SAVEPOINT));
    passes(&mut checkout, &query("select 1"));
    assert_eq!(
        checkout.answered(&message(b'E', b"SERROR\0\0")),
        Answer::Failed
    );
}

#[test]
fn a_connection_inside_the_transaction_of_another_has_a_savepoint_under_that_of_the_framework() {
    let mut checkout = open();
    let mut guests = Guests::default();
    let begins = guests.begin(7, checkout.is_there()).unwrap();
    assert_eq!(
        begins,
        format!("{RELEASE}; SAVEPOINT connection_7; {SAVEPOINT}")
    );
    assert_eq!(passes(&mut checkout, &query(&begins)), query(&begins));
    for of in [
        tag("RELEASE"),
        tag("SAVEPOINT"),
        tag("SAVEPOINT"),
        ready(b'T'),
    ] {
        assert_eq!(checkout.answered(&of), Answer::Application);
    }
    // That of the framework is there again.
    assert!(checkout.is_there());
    assert_eq!(guests.begin(7, true), None);
    guests.begin(8, true).unwrap();
    // What came later goes with it.
    let undoes = guests.roll_back(7, false).unwrap();
    assert_eq!(
        undoes,
        format!("ROLLBACK TO SAVEPOINT connection_7; RELEASE SAVEPOINT connection_7; {SAVEPOINT}")
    );
    assert_eq!(guests.roll_back(8, true), None);

    assert_eq!(
        guests.begin(9, false),
        Some("SAVEPOINT connection_9".to_owned())
    );
    guests.commit(9);
    assert_eq!(guests.roll_back(9, true), None);
}

/// The path of a connection after these queries, each with whether the transaction had failed: `SET x` sets it to x.
fn path(queries: &[(&str, bool)]) -> String {
    let mut path = Paths::new(b"first".to_vec());
    for (sql, failed) in queries {
        if let Some(set) = sql.strip_prefix("SET ") {
            path.now = set.as_bytes().to_vec();
        }
        path.ran(sql, *failed);
    }
    String::from_utf8(path.now).unwrap()
}

#[test]
fn the_path_goes_back_with_what_it_was_set_in() {
    let well =
        |queries: &[&str]| path(&queries.iter().map(|sql| (*sql, false)).collect::<Vec<_>>());
    assert_eq!(well(&["BEGIN", "SET a", "ROLLBACK"]), "first");
    assert_eq!(well(&["BEGIN", "SET a", "COMMIT"]), "a");
    assert_eq!(well(&["BEGIN", "SET a", "COMMIT", "ROLLBACK"]), "a");
    // To a savepoint, which stays for the next time.
    let back = [
        "BEGIN",
        "SET a",
        "SAVEPOINT s",
        "SET b",
        "ROLLBACK TO SAVEPOINT s",
    ];
    assert_eq!(well(&back), "a");
    assert_eq!(
        well(&[&back[..], &["SET c", "rollback to s"]].concat()),
        "a"
    );
    assert_eq!(well(&[&back[..], &["ROLLBACK"]].concat()), "first");
    // The last one of its name, until it is released.
    let nested = ["BEGIN", "SAVEPOINT s", "SET a", "SAVEPOINT s", "SET b"];
    assert_eq!(well(&[&nested[..], &["ROLLBACK TO s"]].concat()), "a");
    assert_eq!(
        well(&[&nested[..], &["RELEASE s", "ROLLBACK TO s"]].concat()),
        "first"
    );
    // Several in one query, as the relay sends them.
    assert_eq!(
        well(&[
            "BEGIN; SAVEPOINT s",
            "SET a",
            "ROLLBACK TO SAVEPOINT s; RELEASE SAVEPOINT s; SAVEPOINT t"
        ]),
        "first"
    );
    // The body of a function is no transaction.
    assert_eq!(
        well(&["BEGIN", "SET a", "DO $$ BEGIN; ROLLBACK; END $$"]),
        "a"
    );
}

#[test]
fn the_path_of_a_transaction_that_failed_goes_back() {
    assert_eq!(
        path(&[("BEGIN", false), ("SET a", false), ("COMMIT", true)]),
        "first"
    );
    // It goes well again after a savepoint.
    let mended = [
        ("BEGIN", false),
        ("SET a", false),
        ("SAVEPOINT s", false),
        ("SET b", false),
        ("ROLLBACK TO s", true),
        ("COMMIT", false),
    ];
    assert_eq!(path(&mended), "a");
}
