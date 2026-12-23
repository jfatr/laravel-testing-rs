//! The PHP helpers of the tests, for the application in Rust.
use super::*;

pub fn helpers() -> Vec<(&'static str, rust_backend::Helper)> {
    vec![
        ("Accounts::assertNotified", assert_notified),
        ("closeConnection", close_connection),
    ]
}

/// `App\Support\Accounts::assertNotified()`, with what laravel-rust's fake recorded.
fn assert_notified(args: Vec<Value>) -> Result<Value> {
    rust_backend::php(
        "Notification::assertSentTo($user, 'App\\Notifications\\AccountOpened')",
        args,
    )?;
    rust_backend::php("Notification::assertCount(1)", Vec::new())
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
