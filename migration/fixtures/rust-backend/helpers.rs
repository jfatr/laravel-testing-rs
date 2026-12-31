//! The PHP helpers of the tests, for the application in Rust.
use super::*;

pub fn helpers() -> Vec<(&'static str, rust_backend::Helper)> {
    vec![
        ("closeConnection", close_connection),
        ("config", |args| {
            let key = rust_backend::string(&args[0])?;
            match key.as_str() {
                "session.cookie" => cookie(Vec::new()),
                _ => Err(format!("needs PHP (config('{key}'))").into()),
            }
        }),
        ("config.session.cookie", cookie),
    ]
}

/// The name of the session's cookie in the application of now.
fn cookie(_: Vec<Value>) -> Result<Value> {
    Ok(text(&rust_backend::here(|| {
        laravel::config().session.cookie.clone()
    })))
}

/// Ends the case's session while a query runs, as an administrator or a restart does.
/// laravel-rust 0.5 repeats the query on a new connection, so the case doesn't see an error.
fn close_connection(_: Vec<Value>) -> Result<Value> {
    let pid = rust_backend::query_json("SELECT to_json(pg_backend_pid())::text", Vec::new())?;
    let [Int(pid)] = pid[..] else {
        return Err("expected a process id".into());
    };
    let mut psql = std::process::Command::new("psql")
        .args(["-d", "postgres", "-qAtc"])
        .arg(format!(
            "SELECT pg_sleep(0.3); SELECT pg_terminate_backend({pid})"
        ))
        .spawn()?;
    let answered = rust_backend::query_json("SELECT 'true' FROM pg_sleep(1)", Vec::new())?;
    if !psql.wait()?.success() || answered != [Bool(true)] {
        return Err("the query was not repeated".into());
    }
    Ok(Null)
}
