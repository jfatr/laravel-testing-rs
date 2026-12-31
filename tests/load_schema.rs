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
}

use load_schema::{first_line, split};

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
            (8, "SELECT $$;$$, a$b;".to_owned()),
            (9, "INSERT INTO t VALUES ('\\');".to_owned()),
            (10, "SELECT 'without an end".to_owned()),
        ]
    );
}

#[test]
fn a_long_statement_is_cut() {
    let short = first_line(&format!("INSERT INTO t VALUES ('{}');", "ñ".repeat(5_000)));
    assert_eq!(short.chars().count(), 202);
    assert!(short.ends_with("ñ …"));
}
