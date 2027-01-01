//! The statements that the loader of schema.sql names when one fails. verify-rust.sh loads a schema that fails.
#[allow(dead_code)]
mod load_schema {
    const SCHEMA: &str = "";
    include!("../migration/unit/load_schema.rs");

    pub fn split(sql: &str) -> Vec<(usize, &str)> {
        statements(sql)
    }

    pub fn first_line(statement: &str) -> String {
        start(statement)
    }

    pub fn told_of(cause: &str, statement: &str) -> String {
        said(cause, statement)
    }
}

use load_schema::{first_line, split, told_of};

#[test]
fn a_semicolon_ends_a_statement_only_outside_texts_names_comments_and_functions() {
    let sql = r#"-- Dumped; by pg_dump
SET a = 'one; two ''; three';
/* no; */ CREATE TABLE "odd;name" (
    ñ text DEFAULT E'it\'s; ' -- why; not
);

CREATE FUNCTION f() RETURNS text AS $body$ BEGIN; RETURN $1; END; $body$ LANGUAGE plpgsql;
SELECT $$;$$, a$b;;
INSERT INTO t VALUES ('\');
SELECT 'without an end"#;
    let found = split(sql);
    assert_eq!(
        found.iter().map(|(line, statement)| (*line, first_line(statement))).collect::<Vec<_>>(),
        [
            (2, "SET a = 'one; two ''; three';".to_owned()),
            (3, "CREATE TABLE \"odd;name\" ( …".to_owned()),
            (7, "CREATE FUNCTION f() RETURNS text AS $body$ BEGIN; RETURN $1; END; $body$ LANGUAGE plpgsql;".to_owned()),
            (8, "SELECT …".to_owned()),
            (9, "INSERT INTO t …".to_owned()),
            (10, "SELECT …".to_owned()),
        ]
    );
}

#[test]
fn a_long_statement_is_cut() {
    let short = first_line(&format!("COMMENT ON TABLE t IS '{}';", "ñ".repeat(5_000)));
    assert_eq!(short.chars().count(), 202);
    assert!(short.ends_with("ñ …"));
}

#[test]
fn what_is_said_of_a_statement_has_no_data_of_a_row() {
    for (statement, start) in [
        (
            "INSERT INTO accounts (id, email) VALUES (1, 'ann@example.org');",
            "INSERT INTO accounts (id, email) …",
        ),
        (
            "INSERT INTO accounts\nVALUES (1, 'ann@example.org');",
            "INSERT INTO accounts …",
        ),
        (
            "INSERT INTO accounts SELECT 41, 'ann@example.org';",
            "INSERT INTO accounts …",
        ),
        ("UPDATE accounts SET pin = 4131;", "UPDATE accounts …"),
        (
            "DO $$ BEGIN INSERT INTO accounts VALUES (4131); END $$;",
            "DO $$ BEGIN …",
        ),
        (
            "COPY accounts (id, email) FROM stdin;",
            "COPY accounts (id, email) FROM stdin;",
        ),
        ("4131\tann@example.org\n\\.\n", "…"),
        ("Ann\tann@example.org\n\\.\n", "…"),
        (
            "CREATE TABLE accounts (mail text DEFAULT 'none');",
            "CREATE TABLE accounts (mail text DEFAULT 'none');",
        ),
    ] {
        assert_eq!(first_line(statement), start);
    }
    let insert = "INSERT INTO accounts VALUES ('ann@example.org');";
    assert_eq!(
        told_of(
            "invalid input syntax for type integer: \"ann@example.org\"",
            insert
        ),
        "invalid input syntax for type integer"
    );
    assert_eq!(
        told_of("syntax error at or near \"ann\"", "ann\tb"),
        "syntax error"
    );
    assert_eq!(
        told_of(
            "duplicate key value violates unique constraint \"accounts_pkey\"\nDETAIL: Key (id)=(1)",
            insert
        ),
        "duplicate key value violates unique constraint \"accounts_pkey\""
    );
    assert_eq!(
        told_of("syntax error at or near \"tabel\"", "CREATE tabel t ();"),
        "syntax error at or near \"tabel\""
    );
}
