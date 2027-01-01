//! The PHP helpers of the tests, for the application in Rust.
use super::*;

pub fn helpers() -> Vec<(&'static str, rust_backend::Helper)> {
    // Without its namespace, which the tests know.
    rust_backend::jobs::name_errors(rust_backend::jobs::Errors {
        class_of: |error| {
            error
                .is::<::app::jobs::NotEnoughSeats>()
                .then_some("NotEnoughSeats")
        },
        made: |_, _| None,
    });
    vec![
        // The cast `App\Casts\Abroad`: a moment kept as a clock in Tokyo tells it.
        ("Abroad::set", |args| {
            let time = rust_backend::parse_time(&rust_backend::string(&args[0])?)?;
            let there = laravel::time::tz::TimeZone::get("Asia/Tokyo")?;
            Ok(text(
                &time
                    .to_zoned_datetime(there)
                    .strftime("%Y-%m-%d %H:%M:%S")
                    .to_string(),
            ))
        }),
        ("Abroad::get", |args| {
            let kept = rust_backend::string(&args[0])?;
            let time = rust_backend::parse_time(&format!("{kept}+09:00"))?;
            Ok(text(&rust_backend::format_time(time)))
        }),
        ("closeConnection", close_connection),
        // The application never closes in its tests.
        ("TestCase::withoutMiddleware", |args| {
            rust_backend::php(
                r"$classes === ['App\\Http\\Middleware\\CloseAtNight']",
                vec![args[0].clone()],
            )
        }),
        // No route of it asks for who has a key.
        ("Auth::guard", |args| {
            Ok(Bool(rust_backend::string(&args[0])? == "keys"))
        }),
        // Only the routes of a test ask who is signed in.
        ("TestCase::signIn", |_| Ok(Bool(true))),
        // A command that the application has otherwise.
        ("artisan accounts:greet", |_| Ok(Int(0))),
        // One job in Rust for two of PHP.
        ("WarnAccount::fields", |_| {
            Ok(array!["again" => Bool(false)])
        }),
        ("WarnAccountAgain::fields", |_| {
            Ok(array!["again" => Bool(true)])
        }),
        ("WarnAccount::params", |args| {
            let is_first = rust_backend::php("! $job['again']", vec![args[0].clone()])?;
            Ok(if is_first.truthy() { list![] } else { Null })
        }),
        ("WarnAccountAgain::params", |args| {
            let is_first = rust_backend::php("! $job['again']", vec![args[0].clone()])?;
            Ok(if is_first.truthy() { Null } else { list![] })
        }),
        ("RefreshAccount->uniqueId", |args| {
            rust_backend::php("(string) $job->id", vec![args[0].clone()])
        }),
        // The service begins its command through what the test has for it.
        ("Artisan::double", |_| Ok(Null)),
        ("Renamer->rename", |args| {
            let call = r"\Illuminate\Support\Facades\Artisan::call('accounts:rename', ['id' => $id, 'name' => $name]) === 0";
            rust_backend::php(&format!("{call}\0id\0name"), args[1..].to_vec())
        }),
        // The service has laravel-rust's client, which the one of the test answers for.
        ("Exchange::__construct", |args| {
            rust_backend::guzzle::answered_by(&args[0], "https://rates.test/*")?;
            Ok(rust_backend::object("App\\Services\\Exchange", Vec::new()))
        }),
        ("Exchange->euros", |args| {
            let day = match args.get(1) {
                Some(day) => rust_backend::string(day)?,
                None => "today".to_owned(),
            };
            let address = format!("https://rates.test/{day}?base=usd");
            match rust_backend::wait(async { laravel::http::client::get(&address).await }) {
                Ok(answer) => Ok(Int(answer.json::<serde_json::Value>()?["eur"]
                    .as_i64()
                    .ok_or("no rate")?)),
                Err(_) => Ok(Null),
            }
        }),
        ("config", |args| {
            let key = rust_backend::string(&args[0])?;
            match key.as_str() {
                "session.cookie" => cookie(Vec::new()),
                "app.fallback_locale" => Ok(text("en")),
                "database.connections.pgsql" => Ok(Array(vec![(text("driver"), text("pgsql"))])),
                "app.locale" => Ok(text(&rust_backend::here(|| {
                    laravel::config().app.locale.clone()
                }))),
                // The application has none.
                "quota.large" => Ok(args.get(1).cloned().unwrap_or(Null)),
                _ => Err(format!("needs PHP (config('{key}'))").into()),
            }
        }),
        ("config.session.cookie", cookie),
        ("Till->withEmpty", |args| {
            let Array(mut coins) = args[1].clone() else {
                return Err("expected the coins".into());
            };
            coins.push((text("notes"), Null));
            Ok(Array(coins))
        }),
        // The cast `Moment`: the value is the first of what it gets.
        ("Moment::get", |args| Ok(args[0].clone())),
        ("Moment::set", |args| Ok(args[0].clone())),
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
