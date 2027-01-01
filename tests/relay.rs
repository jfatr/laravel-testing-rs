//! The servers that the relay of the evaluator stands before, which needs no server to say.

#[allow(dead_code)]
mod relay {
    include!("../migration/unit/relay.rs");

    /// The URL that the driver gets, when the relay listens on port 1.
    pub fn given(url: &str) -> String {
        fronted(url, |_| Ok(1))
    }
}

const SERVER: &str = "postgres://ada:secret@db.example.org:6432/app";
const FRONTED: &str = "postgres://ada:secret@127.0.0.1:1/app";

#[test]
fn a_connection_that_may_be_plain_goes_through_the_relay() {
    for query in [
        "",
        "?sslmode=disable",
        "?sslmode=disabled",
        "?sslmode=allow",
        "?sslmode=prefer",
        "?ssl-mode=PREFERRED",
        "?application_name=suite&sslmode=Prefer",
        "?sslrootcert=/ca.pem",
    ] {
        assert_eq!(
            relay::given(&format!("{SERVER}{query}")),
            format!("{FRONTED}{query}")
        );
    }
}

#[test]
fn a_connection_that_must_have_tls_goes_to_its_server() {
    for query in [
        "?sslmode=require",
        "?sslmode=required",
        "?sslmode=REQUIRE",
        "?sslmode=verify-ca",
        "?sslmode=verify_ca",
        "?ssl-mode=verify-identity",
        "?sslmode=verify-full",
        "?sslmode=%72equire",
        "?ssl%6Dode=require",
        "?sslmode=prefer&sslmode=require",
        "?sslmode=unknown",
        "?sslrootcert=system",
    ] {
        let url = format!("{SERVER}{query}");
        assert_eq!(relay::given(&url), url);
    }
}
