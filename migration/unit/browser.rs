// One case of `cargo laravel-test browser`, in the crate that the command writes: the page is served by the
// application in PHP (`cfg(php_application)`) or by the one in Rust, and the data of the test is written by
// the evaluator of backend.rs in both, on the database that the page reads.
//
// In PHP each case has a database of its own, copied from a template before the case starts: what one
// commits, no other sees, and a case that dies leaves nothing to clean. In Rust the server is in this
// process and answers on the connection of the test, whose transaction goes back at the end.
pub mod browser_data {
    use super::*;
    use laravel_testing::TestApp;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex, PoisonError};

    pub type Case = fn(TestApp) -> Pin<Box<dyn Future<Output = Result<()>>>>;
    pub type SignIn = Arc<dyn Fn(&mut laravel::axum::http::Extensions) + Send + Sync>;

    /// Who `actingAs()` signed in, until the page signs out or signs somebody else in.
    pub type Signed = Arc<Mutex<Option<SignIn>>>;

    thread_local! {
        static ORIGIN: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
        static SIGNED: std::cell::RefCell<Signed> = std::cell::RefCell::new(Arc::default());
        /// Whether the steps of the case began. What fails before says nothing of the application.
        static BEGAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// What the application said of the case, for the message of its failure.
        static REPORTED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// The origin of the application under test, as its URLs start.
    pub fn origin() -> String {
        ORIGIN.with_borrow(Clone::clone)
    }

    fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `needs PHP` said by a step isn't a failure of the application: the comparison counts it apart.
    fn verdict(outcome: &std::thread::Result<Result<()>>) -> (&'static str, String) {
        let message = match outcome {
            Ok(Ok(())) => return ("passed", String::new()),
            Ok(Err(error)) if error.is::<Skipped>() => return ("skipped", error.to_string()),
            Ok(Err(error)) => error.to_string(),
            Err(panic) => panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned())).unwrap_or_else(|| "panicked".to_owned()),
        };
        (if message.contains("needs PHP") { "needs_php" } else { "failed" }, message)
    }

    /// Runs a case and writes its result. The command reads the results from the file, and one that isn't
    /// there didn't run.
    pub fn run(id: &'static str, name: &'static str, uses: &'static [&'static str], case: Case) {
        let start = std::time::Instant::now();
        BEGAN.set(false);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| served(name, uses, case))).unwrap_or_else(Err);
        let (mut status, mut message) = verdict(&outcome);
        if status == "failed" && !BEGAN.get() {
            status = "not_run";
        }
        let mut reported = REPORTED.take();
        reported.dedup();
        if status == "failed" && !reported.is_empty() {
            message.push_str(&format!("\nthe application reported: {}", reported.join("\nthe application reported: ")));
        }
        if let Some(path) = std::env::var_os("LARAVEL_TEST_RESULTS") {
            use std::io::Write;
            let line = serde_json::json!({"case": id, "status": status, "message": message, "seconds": start.elapsed().as_secs_f64()});
            let mut file = std::fs::OpenOptions::new().append(true).create(true).open(path).expect("the file of results opens");
            // One write for each line: the cases run at once.
            file.write_all(format!("{line}\n").as_bytes()).expect("the result is written");
        }
        match status {
            "passed" => {}
            "skipped" => println!("{name}: {message}"),
            _ => {
                eprintln!("{name}: {message}");
                std::panic::resume_unwind(Box::new(message));
            }
        }
    }

    /// Runs the test's future on the page of `url`, from inside the application's scope.
    fn drive(url: &str, case: Case) -> Result<()> {
        ORIGIN.with_borrow_mut(|origin| *origin = url.trim_end_matches('/').to_owned());
        let outcome = Mutex::new(None);
        rust_backend::wait(laravel_testing::run_at(url, async |app: TestApp| {
            BEGAN.set(true);
            let result = case(app).await;
            *locked(&outcome) = Some(result);
        }));
        outcome.into_inner().unwrap_or_else(PoisonError::into_inner).unwrap_or_else(|| Err("the case gave no result".into()))
    }

    // --- The application in Rust ------------------------------------------------------

    /// Signs the user of `actingAs()` in on each request of the page.
    #[cfg(not(php_application))]
    pub struct ActingAs(Signed);

    #[cfg(not(php_application))]
    impl laravel::http::Middleware for ActingAs {
        async fn handle(&self, mut request: laravel::http::Request, next: laravel::http::Next) -> laravel::Result<laravel::http::Response> {
            let signed = locked(&self.0).clone();
            if let Some(sign_in) = signed {
                sign_in(request.extensions_mut());
            }
            Ok(next.run(request).await)
        }
    }

    pub fn sign_in(user: SignIn) -> Result<()> {
        SIGNED.with_borrow(|signed| *locked(signed) = Some(user));
        Ok(())
    }

    #[cfg(not(php_application))]
    fn served(name: &'static str, uses: &'static [&'static str], case: Case) -> std::thread::Result<Result<()>> {
        let signed: Signed = Arc::default();
        SIGNED.with_borrow_mut(|current| *current = signed.clone());
        let application = |_: &[(String, Value)]| {
            let (signed, heard) = (signed.clone(), signed.clone());
            crate::application()
                .with_providers(|providers| {
                    if !providers.names().any(|name| name == std::any::type_name::<laravel_testing::laravel_browser::BrowserServiceProvider>()) {
                        providers.add(laravel_testing::laravel_browser::BrowserServiceProvider);
                    }
                })
                .with_middleware(move |middleware, _| {
                    middleware.prepend(ActingAs(signed));
                })
                .with_events(move |events, _| {
                    for model in rust_backend::data::MODELS {
                        if let Some(hear) = model.signed {
                            hear(events, heard.clone());
                        }
                    }
                })
                .create()
        };
        rust_backend::served(name, &application, uses, &|| {
            let app = rust_backend::app()?;
            rust_backend::data::restart_sequences()?;
            let server = rust_backend::wait(laravel_testing::laravel_browser::TestServer::start(&app));
            let outcome = drive(&server.url(), case);
            match outcome {
                Ok(()) => rust_backend::wait(server.shutdown()),
                // The first failure is the one to show.
                Err(_) => {
                    for report in server.take_reports() {
                        REPORTED.with_borrow_mut(|all| all.push(format!("{report:#}")));
                    }
                }
            }
            outcome
        })
    }

    #[cfg(not(php_application))]
    pub fn acting_as(user: &Value, model: &rust_backend::data::TypedModel) -> Result<()> {
        let sign_in = model.sign_in.ok_or("acting as a model that doesn't sign in")?;
        sign_in(&rust_backend::key(user)?)
    }

    #[cfg(not(php_application))]
    pub fn clock(at: Option<laravel::time::Timestamp>) -> Result<()> {
        let app = rust_backend::app()?;
        match at {
            Some(at) => app.travel_to(at),
            None => app.travel_back(),
        };
        Ok(())
    }

    // --- The application in PHP -------------------------------------------------------

    #[cfg(php_application)]
    pub use php::{acting_as, clock};
    #[cfg(php_application)]
    use php::served;

    #[cfg(php_application)]
    mod php {
        use super::*;
        use crate::settings;
        use laravel::db::AssertSqlSafe;
        use std::io::{BufRead, BufReader, Read, Write};
        use std::path::PathBuf;
        use std::process::{Child, Command, Stdio};

        /// A database and a server of the application in PHP on it, of one case at a time.
        struct Lane {
            database: String,
            directory: PathBuf,
            url: String,
            /// The server ends when its input closes, also when this process is killed.
            server: Child,
            log: Arc<Mutex<Vec<String>>>,
        }

        static LANES: Mutex<Vec<Lane>> = Mutex::new(Vec::new());
        static STARTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

        thread_local! {
            static STATE: std::cell::RefCell<(PathBuf, serde_json::Value)> = const { std::cell::RefCell::new((PathBuf::new(), serde_json::Value::Null)) };
        }

        pub fn served(name: &'static str, uses: &'static [&'static str], case: Case) -> std::thread::Result<Result<()>> {
            // The models of this binary are those of the application as it was when it was built.
            static FRESH: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
            if let Some(changed) = FRESH.get_or_init(|| crate::inputs::changed(std::path::Path::new(settings::ROOT), std::path::Path::new(settings::INPUTS))) {
                return Ok(Err(format!("the application in PHP changed after its models were written in Rust ({changed}): run `cargo laravel-test suite browser` again").into()));
            }
            let lane = match Lane::take() {
                Ok(lane) => lane,
                Err(error) => return Ok(Err(format!("the application in PHP has no server for the case: {error}").into())),
            };
            STATE.with_borrow_mut(|state| *state = (lane.directory.join("state.json"), serde_json::json!({})));
            let url = settings::database_url(&lane.database);
            let application = |_: &[(String, Value)]| {
                laravel::Application::configure()
                    .for_testing(env!("CARGO_MANIFEST_DIR"))
                    .with_envs([("DATABASE_URL", url.as_str()), ("APP_KEY", crate::php_env::APP_KEY.unwrap_or_default()), ("DB_MAX_CONNECTIONS", "2")])
                    .create()
            };
            let outcome = rust_backend::served(name, &application, uses, &|| {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drive(&lane.url, case)));
                // Before the lane goes to another case: a connection of SQLite that closes later writes what
                // it still had over the copy of that one.
                if let Ok(connection) = laravel::db::default_connection() {
                    rust_backend::wait(connection.close());
                }
                outcome.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            });
            let failed = !matches!(outcome, Ok(Ok(())));
            if failed {
                for line in lane.errors() {
                    REPORTED.with_borrow_mut(|all| all.push(line));
                }
            }
            match lane.release() {
                Ok(()) => outcome,
                Err(error) if !failed => Ok(Err(format!("the server of the case didn't end its requests: {error}").into())),
                Err(_) => outcome,
            }
        }

        /// Tells the server who is signed in and what time it is, for the requests from now on.
        fn tell(key: &str, value: serde_json::Value) -> Result<()> {
            STATE.with_borrow_mut(|(path, state)| {
                state[key] = value;
                // The server never reads half of a file.
                let new = path.with_extension("new");
                std::fs::write(&new, state.to_string())?;
                std::fs::rename(new, path)?;
                Ok(())
            })
        }

        pub fn acting_as(user: &Value, model: &rust_backend::data::TypedModel) -> Result<()> {
            let mut key = String::new();
            rust_backend::encode_json(&rust_backend::key(user)?, &mut key)?;
            tell("user", serde_json::json!([model.class, serde_json::from_str::<serde_json::Value>(&key)?]))
        }

        pub fn clock(at: Option<laravel::time::Timestamp>) -> Result<()> {
            let app = rust_backend::app()?;
            match at {
                Some(at) => app.travel_to(at),
                None => app.travel_back(),
            };
            tell("now", at.map_or(serde_json::Value::Null, |at| serde_json::json!(at.as_second())))
        }

        impl Lane {
            fn take() -> Result<Self> {
                let kept = locked(&LANES).pop();
                if let Some(mut lane) = kept {
                    if lane.server.try_wait()?.is_none() {
                        databases::reset(&lane.database)?;
                        lane.clear()?;
                        return Ok(lane);
                    }
                }
                Self::start(STARTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
            }

            fn start(number: usize) -> Result<Self> {
                let database = settings::lane(number);
                databases::create(&database)?;
                let directory = std::path::Path::new(settings::LANES).join(number.to_string());
                std::fs::create_dir_all(&directory)?;
                let mut server = Command::new("php")
                    .current_dir(settings::ROOT)
                    .arg(settings::SERVER)
                    .env_remove("PHP_CLI_SERVER_WORKERS")
                    .envs(settings::ENV.iter().copied())
                    .env("APP_ENV", "testing")
                    .env("DB_DATABASE", &database)
                    .env("DB_URL", "")
                    .env("DATABASE_URL", "")
                    .env("LARAVEL_TEST_LANE", &directory)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn()
                    .map_err(|error| format!("cannot start php: {error}"))?;
                let mut lines = BufReader::new(server.stderr.take().ok_or("a server without output")?).lines();
                let mut said = Vec::new();
                let url = loop {
                    let Some(line) = lines.next() else {
                        let _ = server.wait();
                        return Err(format!("PHP stopped before it served: {}", said.join("\n")).into());
                    };
                    let line = line?;
                    if let Some(port) = line.split_once("(http://127.0.0.1:").and_then(|(_, rest)| rest.split_once(')')) {
                        break format!("http://127.0.0.1:{}", port.0);
                    }
                    said.push(line);
                };
                let log = Arc::new(Mutex::new(Vec::new()));
                let kept = log.clone();
                std::thread::spawn(move || {
                    for line in lines.map_while(|line| line.ok()) {
                        let mut kept = locked(&kept);
                        // The access log says nothing of a failure.
                        if !(line.ends_with(" Accepted") || line.ends_with(" Closing")) {
                            kept.push(line);
                        }
                    }
                });
                let lane = Self { database, directory, url, server, log };
                lane.clear()?;
                Ok(lane)
            }

            /// The sessions, the cache, the state and the errors of the case before.
            fn clear(&self) -> Result<()> {
                for entry in std::fs::read_dir(&self.directory)? {
                    let path = entry?.path();
                    if path.is_dir() { std::fs::remove_dir_all(path)? } else { std::fs::remove_file(path)? }
                }
                locked(&self.log).clear();
                Ok(())
            }

            fn errors(&self) -> Vec<String> {
                let mut lines: Vec<String> = std::fs::read_to_string(self.directory.join("errors.log")).unwrap_or_default().lines().map(str::to_owned).collect();
                lines.extend(locked(&self.log).iter().filter(|line| line.contains("PHP ")).cloned());
                lines.truncate(20);
                lines
            }

            /// Waits for the requests that the page left, which could still write, and keeps the lane for
            /// another case. The server takes one request at a time, so this one is the last.
            fn release(self) -> Result<()> {
                let address = self.url.trim_start_matches("http://");
                let idle = || -> Result<()> {
                    let mut stream = std::net::TcpStream::connect(address)?;
                    stream.set_read_timeout(Some(std::time::Duration::from_secs(30)))?;
                    stream.write_all(format!("GET /__laravel_test_idle HTTP/1.0\r\nHost: {address}\r\n\r\n").as_bytes())?;
                    let mut answer = String::new();
                    stream.read_to_string(&mut answer)?;
                    if answer.contains("idle") { Ok(()) } else { Err(format!("it answered {answer:?}").into()) }
                };
                let result = idle();
                if result.is_ok() {
                    locked(&LANES).push(self);
                }
                result
            }
        }

        impl Drop for Lane {
            fn drop(&mut self) {
                drop(self.server.stdin.take());
                let _ = self.server.wait();
            }
        }

        /// The copies of the template, on the server of the suite.
        mod databases {
            use super::*;

            /// Runs statements outside of any case, on one connection of the server.
            fn on<T>(url: &str, work: impl AsyncFnOnce(laravel::db::Connection) -> laravel::Result<T>) -> Result<T> {
                let app = laravel::Application::configure().for_testing(env!("CARGO_MANIFEST_DIR")).with_envs([("DATABASE_URL", url), ("DB_MAX_CONNECTIONS", "1")]).create();
                rust_backend::block_on(app.scope(async || {
                    let connection = laravel::db::default_connection()?;
                    let done = work(connection.clone()).await;
                    connection.close().await;
                    done
                }))
                .map_err(|error| format!("{error:#}").into())
            }

            async fn all(connection: &laravel::db::Connection, statements: &[String]) -> laravel::Result<()> {
                for statement in statements {
                    connection.query(AssertSqlSafe(statement.clone())).unprepared().await?;
                }
                Ok(())
            }

            async fn texts(connection: &laravel::db::Connection, sql: String) -> laravel::Result<Vec<Vec<Option<String>>>> {
                let rows = connection.query(AssertSqlSafe(sql)).select().await?;
                rows.iter().map(|row| (0..row.len()).map(|index| row.try_get(index)).collect()).collect()
            }

            pub fn create(name: &str) -> Result<()> {
                match settings::DRIVER {
                    "sqlite" => {
                        for end in ["-wal", "-shm", "-journal"] {
                            let _ = std::fs::remove_file(format!("{name}{end}"));
                        }
                        std::fs::copy(settings::TEMPLATE, name).map_err(|error| format!("cannot copy {}: {error}", settings::TEMPLATE))?;
                        Ok(())
                    }
                    // The copy of a template has the rows, the sequences and the schema that it had, and
                    // takes some milliseconds: nothing of a case before can be left in it.
                    "pgsql" => on(&settings::database_url("postgres"), async |connection| {
                        all(&connection, &[format!("DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)"), format!("CREATE DATABASE \"{name}\" TEMPLATE \"{}\"", settings::TEMPLATE)]).await
                    }),
                    _ => on(&settings::database_url(settings::TEMPLATE), async |connection| {
                        let template = settings::TEMPLATE;
                        let mut statements = vec![format!("DROP DATABASE IF EXISTS `{name}`"), format!("CREATE DATABASE `{name}`"), format!("USE `{name}`"), "SET FOREIGN_KEY_CHECKS=0".to_owned()];
                        for table in tables(&connection, template).await? {
                            let created = texts(&connection, format!("SHOW CREATE TABLE `{template}`.`{table}`")).await?;
                            statements.push(created[0][1].clone().unwrap_or_default());
                            statements.push(format!("INSERT INTO `{name}`.`{table}` SELECT * FROM `{template}`.`{table}`"));
                        }
                        all(&connection, &statements).await
                    }),
                }
            }

            /// The database as the template again. Any doubt makes a new one.
            pub fn reset(name: &str) -> Result<()> {
                if !matches!(settings::DRIVER, "mysql" | "mariadb") {
                    return create(name);
                }
                let same = on(&settings::database_url(name), async |connection| restore(&connection, name).await);
                if matches!(same, Ok(true)) { Ok(()) } else { create(name) }
            }

            async fn tables(connection: &laravel::db::Connection, database: &str) -> laravel::Result<Vec<String>> {
                let found = texts(connection, format!("SELECT CAST(table_name AS CHAR) FROM information_schema.tables WHERE table_schema = '{database}' AND table_type = 'BASE TABLE' ORDER BY table_name")).await?;
                Ok(found.into_iter().filter_map(|mut row| row.remove(0)).collect())
            }

            /// MySQL copies no database: the tables that have rows are emptied, and those of the
            /// template's rows are filled again when they differ. False when the tables are others.
            async fn restore(connection: &laravel::db::Connection, name: &str) -> laravel::Result<bool> {
                let template = settings::TEMPLATE;
                let known = tables(connection, template).await?;
                if known != tables(connection, name).await? {
                    return Ok(false);
                }
                let definition = "SELECT CAST(count(*) AS CHAR), CAST(COALESCE(SUM(CRC32(CONCAT_WS('|', table_name, column_name, column_type, is_nullable, COALESCE(column_default, ''), extra))), 0) AS CHAR) FROM information_schema.columns WHERE table_schema = ";
                if texts(connection, format!("{definition}'{template}'")).await? != texts(connection, format!("{definition}'{name}'")).await? {
                    return Ok(false);
                }
                all(connection, &["SET FOREIGN_KEY_CHECKS=0".to_owned()]).await?;
                let filled = |database: &str| known.iter().map(|table| format!("SELECT '{table}' FROM DUAL WHERE EXISTS (SELECT 1 FROM `{database}`.`{table}`)")).collect::<Vec<_>>().join(" UNION ALL ");
                let seeded: Vec<String> = texts(connection, filled(template)).await?.into_iter().filter_map(|mut row| row.remove(0)).collect();
                let used: Vec<String> = texts(connection, filled(name)).await?.into_iter().filter_map(|mut row| row.remove(0)).collect();
                for table in &known {
                    let has_seeds = seeded.contains(table);
                    if !has_seeds && !used.contains(table) {
                        continue;
                    }
                    if has_seeds {
                        let sums = texts(connection, format!("CHECKSUM TABLE `{template}`.`{table}`, `{name}`.`{table}`")).await;
                        if let Ok(sums) = &sums {
                            if sums.len() == 2 && sums[0][1].is_some() && sums[0][1] == sums[1][1] {
                                continue;
                            }
                        }
                    }
                    all(connection, &[format!("DELETE FROM `{name}`.`{table}`"), format!("ALTER TABLE `{name}`.`{table}` AUTO_INCREMENT = 1"), format!("INSERT INTO `{name}`.`{table}` SELECT * FROM `{template}`.`{table}`")]).await?;
                }
                Ok(true)
            }
        }
    }
}
