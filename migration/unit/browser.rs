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
    pub use rust_backend::front::{Signed, SignIn};
    use rust_backend::front::Requests;

    /// The steps are of a page, whose requests the browser makes.
    pub const PAGE: bool = true;

    thread_local! {
        static ORIGIN: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
        static SIGNED: std::cell::RefCell<Signed> = std::cell::RefCell::new(Arc::default());
        /// Whether the steps of the case began. What fails before says nothing of the application.
        static BEGAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Whether the test opened its page.
        static OPENED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// What the application said of the case, for the message of its failure.
        /// Whether the application lacks a value that config([...]) set, and whether a request found it so.
        static STALE: Arc<(std::sync::atomic::AtomicBool, std::sync::atomic::AtomicBool)> = Arc::default();
        static UNLIKE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
        /// The requests that the application answered: method, path with its query, status.
        static HANDLED: Requests = Arc::default();
        /// The language of the last request.
        static LOCALE: Arc<Mutex<Option<String>>> = Arc::default();
        static REPORTED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// What an expectation found, for the message of its failure.
    pub fn unlike(said: String) {
        UNLIKE.set(said);
    }

    /// The origin of the application under test, as its URLs start.
    pub fn origin() -> String {
        ORIGIN.with_borrow(Clone::clone)
    }

    /// Where the browser goes for a URL that the project computes: a path of the application, or a whole URL of
    /// a host that the project declares, which the application answers unless it has a port. Any other one
    /// stops the test. As `Project::address()` of project.php.
    pub fn address(url: Value, hosts: &[&str]) -> Result<Value> {
        opening()?;
        let given = browser_string(url)?;
        let lower = given.to_ascii_lowercase();
        if !lower.starts_with("http://") && !lower.starts_with("https://") {
            return rust_backend::data::application_path(&given);
        }
        let refused = || format!("Expected a URL of the application, or a host of \"hosts\" in the project names: {given}");
        let parts = |url: &str| -> Option<(String, u16)> {
            let rest = url.strip_prefix("http://")?;
            let authority = rest.split(['/', '?', '#']).next()?;
            if authority.is_empty() || authority.contains(['@', '\\']) {
                return None;
            }
            Some(match authority.rsplit_once(':') {
                Some((host, port)) => (host.to_owned(), port.parse().ok()?),
                None => (authority.to_owned(), 80),
            })
        };
        let (host, port) = parts(&lower).ok_or_else(refused)?;
        let server = parts(&origin().to_ascii_lowercase()).ok_or("the application has no origin")?;
        let mut own = host == server.0;
        for pattern in hosts {
            let pattern = pattern.to_ascii_lowercase();
            let (name, open) = pattern.split_once(':').map_or((pattern.as_str(), None), |(name, port)| (name, Some(port)));
            if !matches_host(&host, name) {
                continue;
            }
            match open {
                None => own = true,
                Some(open) if open == "*" || open.parse() == Ok(port) => return Ok(text(&given)),
                Some(_) => {}
            }
        }
        if own && port == server.1 {
            return Ok(text(&given));
        }
        Err(refused().into())
    }

    /// `*` is one label of the host: `*.shop.localhost` has ana.shop.localhost and not a.b.shop.localhost.
    fn matches_host(host: &str, pattern: &str) -> bool {
        let (hosts, patterns): (Vec<_>, Vec<_>) = (host.split('.').collect(), pattern.split('.').collect());
        hosts.len() == patterns.len()
            && hosts.iter().zip(patterns).all(|(label, pattern)| match pattern.split_once('*') {
                None => *label == pattern,
                Some((start, end)) => {
                    label.len() > start.len() + end.len() && label.starts_with(start) && label.ends_with(end)
                        && label[start.len()..label.len() - end.len()].bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                }
            })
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
        let status = match rust_backend::refusal_of(&message) {
            Some(rust_backend::Refusal::Php) => "needs_php",
            Some(rust_backend::Refusal::Class) => "lacks_class",
            None => "failed",
        };
        (status, message)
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
        if status == "failed" && message.contains(" at PHP line ") {
            message.push_str(&format!(" ({})", UNLIKE.take()));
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
            let result = rust_backend::asks::answering(case(app)).await;
            *locked(&outcome) = Some(result);
        }));
        outcome.into_inner().unwrap_or_else(PoisonError::into_inner).unwrap_or_else(|| Err("the case gave no result".into()))
    }

    // --- The application in Rust ------------------------------------------------------

    /// The page stays signed in from a request to the next.
    pub fn signed_out() {}

    pub fn sign_in(user: SignIn) -> Result<()> {
        SIGNED.with_borrow(|signed| *locked(signed) = Some(user));
        Ok(())
    }

    #[cfg(not(php_application))]
    fn served(name: &'static str, uses: &'static [&'static str], case: Case) -> std::thread::Result<Result<()>> {
        let signed: Signed = Arc::default();
        SIGNED.with_borrow_mut(|current| *current = signed.clone());
        let application = |overrides: &[(String, Value)]| {
            let (signed, heard) = (signed.clone(), signed.clone());
            let overrides = overrides.to_vec();
            let (stale, handled, locale) = (STALE.with(Clone::clone), HANDLED.with(Clone::clone), LOCALE.with(Clone::clone));
            *locked(&locale) = None;
            stale.0.store(false, std::sync::atomic::Ordering::SeqCst);
            stale.1.store(false, std::sync::atomic::Ordering::SeqCst);
            locked(&handled).clear();
            let routes = rust_backend::routes::all();
            rust_backend::routes::locked(&routes).clear();
            OPENED.set(false);
            *locked(&signed) = None;
            crate::application()
                .with_config(move |config, _| rust_backend::configure(config, &overrides, crate::CONFIGURE))
                .with_providers(|providers| {
                    if !providers.names().any(|name| name == std::any::type_name::<laravel_testing::laravel_browser::BrowserServiceProvider>()) {
                        providers.add(laravel_testing::laravel_browser::BrowserServiceProvider);
                    }
                })
                .with_middleware(move |middleware, _| {
                    middleware.prepend(rust_backend::front::Front { signed, stale, handled, locale, routes, open: Default::default() });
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
            let mut outcome = drive(&server.url(), case);
            // A page that opened before anything here knew.
            if STALE.with(|stale| stale.1.load(std::sync::atomic::Ordering::SeqCst)) {
                outcome = rust_backend::reconfigured().and(outcome);
            }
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

    /// `config([...])`: the application in Rust reads its configuration once, so the case starts again in one that
    /// has these values. A page that is open would have had the others.
    #[cfg(not(php_application))]
    pub fn configured(values: &[(Value, Value)]) -> Result<()> {
        if !OPENED.get() {
            // The last value before the first page is the one that counts.
            STALE.with(|stale| stale.0.store(!rust_backend::as_configured(), std::sync::atomic::Ordering::SeqCst));
            return Ok(());
        }
        if rust_backend::as_configured() || rust_backend::only_adds(values)? {
            return rust_backend::reconfigured();
        }
        Err("needs PHP (config([...]) after the test opened its page: the application in Rust reads its configuration once)".into())
    }

    /// The test opens a page: the application has the configuration that the case set until here, or the case starts
    /// again in one that does.
    #[cfg(not(php_application))]
    fn opening() -> Result<()> {
        if !OPENED.replace(true) {
            rust_backend::reconfigured()?;
        }
        Ok(())
    }

    /// The requests answered since the last time.
    #[cfg(not(php_application))]
    pub fn handled() -> Result<Vec<(String, String, i64)>> {
        Ok(HANDLED.with(|handled| std::mem::take(&mut *locked(handled))))
    }

    /// The language that the last request left, as `app()->getLocale()` says in PHP.
    #[cfg(not(php_application))]
    pub fn locale() -> Option<String> {
        LOCALE.with(|locale| locked(locale).clone())
    }

    #[cfg(not(php_application))]
    pub fn routed() -> Result<()> {
        Ok(())
    }

    /// The log of the application is not read here.
    pub fn logs() -> Result<()> {
        Err("needs PHP (the log of the application)".into())
    }

    pub fn logged() -> Result<Vec<(String, Value, Value)>> {
        Ok(Vec::new())
    }

    pub fn forget_logs() {}

    pub fn quiet_reports() {}

    #[cfg(not(php_application))]
    pub fn hears() -> Result<()> {
        Ok(())
    }

    /// Pennant's store in the process is not shared with the application of a page.
    #[cfg(all(rust_data, not(php_application)))]
    pub fn hears_jobs() -> Result<Option<usize>> {
        Ok(None)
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
    pub use php::{acting_as, answers, caught, clock, configured, database, disk, disk_root, disk_urls, fake, handled, hears, locale, routed, Asked};
    #[cfg(php_application)]
    fn opening() -> Result<()> {
        Ok(())
    }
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
            static HEARD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
            /// The database of the case.
            static DATABASE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
            /// Where the server is, and from which record on each fake has its own.
            static SERVER: std::cell::RefCell<(String, std::collections::HashMap<String, usize>)> = std::cell::RefCell::default();
            static ANSWERS: std::cell::RefCell<Option<Answers>> = const { std::cell::RefCell::new(None) };
            static STATE: std::cell::RefCell<(PathBuf, serde_json::Value)> = const { std::cell::RefCell::new((PathBuf::new(), serde_json::Value::Null)) };
        }

        pub fn served(name: &'static str, uses: &'static [&'static str], case: Case) -> std::thread::Result<Result<()>> {
            // The models of this binary are those of the application as it was when it was built.
            static FRESH: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
            if let Some(changed) = FRESH.get_or_init(|| crate::inputs::changed(std::path::Path::new(settings::ROOT), &crate::inputs::More { paths: settings::PATHS, databases: settings::DATABASES }, std::path::Path::new(settings::INPUTS))) {
                return Ok(Err(format!("the application in PHP changed after its models were written in Rust ({changed}): run `cargo laravel-test suite browser` again").into()));
            }
            let lane = match Lane::take() {
                Ok(lane) => lane,
                Err(error) => return Ok(Err(format!("the application in PHP has no server for the case: {error}").into())),
            };
            STATE.with_borrow_mut(|state| *state = (lane.directory.join("state.json"), serde_json::json!({})));
            SERVER.with_borrow_mut(|server| *server = (lane.url.trim_start_matches("http://").to_owned(), std::collections::HashMap::new()));
            rust_backend::routes::locked(&rust_backend::routes::all()).clear();
            let url = settings::database_url(&lane.database);
            DATABASE.set(url.clone());
            let application = |_: &[(String, Value)]| {
                crate::application()
                    .with_config(|config, _| {
                        rust_backend::configure(config, &[], crate::CONFIGURE);
                        #[cfg(php_application)]
                        for connection in config.database.connections.values_mut() {
                            *connection = rust_backend::as_php(connection.clone());
                        }
                    })
                    .with_envs([("DATABASE_URL", url.as_str()), ("DB_MAX_CONNECTIONS", "2")])
                    .create()
            };
            let outcome = rust_backend::served(name, &application, uses, &|| {
                // Those that the models name.
                #[cfg(php_application)]
                for (name, schemas) in crate::app_facts::CONNECTIONS {
                    rust_backend::connect(name, &url, schemas);
                }
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drive(&lane.url, case)));
                ANSWERS.take();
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

        pub fn database() -> Result<String> {
            Ok(DATABASE.with_borrow(Clone::clone))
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
            let key = rust_backend::json_text(&rust_backend::key(user)?)?;
            // The page signs out of this actingAs(), and not of the next one.
            let turn = STATE.with_borrow(|(_, state)| state["user"][2].as_u64()).unwrap_or(0) + 1;
            tell("user", serde_json::json!([model.class, serde_json::from_str::<serde_json::Value>(&key)?, turn]))
        }

        /// `config([...])`: each request of the page starts with these values.
        pub fn configured(values: &[(Value, Value)]) -> Result<()> {
            let mut set = STATE.with_borrow(|(_, state)| state["config"].as_object().cloned()).unwrap_or_default();
            for (key, value) in values {
                let json = rust_backend::json_text(value)?;
                set.insert(rust_backend::string(key)?, serde_json::from_str(&json)?);
            }
            tell("config", serde_json::Value::Object(set))
        }

        /// The server writes down the requests that it answers from now on.
        pub fn hears() -> Result<()> {
            HEARD.set(0);
            tell("hears", serde_json::Value::Bool(true))
        }

        /// The server takes one request at a time: this one is after all that the page has made.
        fn idle(address: &str) -> Result<()> {
            let mut stream = std::net::TcpStream::connect(address)?;
            stream.set_read_timeout(Some(std::time::Duration::from_secs(30)))?;
            stream.write_all(format!("GET /__laravel_test_idle HTTP/1.0\r\nHost: {address}\r\n\r\n").as_bytes())?;
            let mut answer = String::new();
            stream.read_to_string(&mut answer)?;
            if answer.contains("idle") { Ok(()) } else { Err(format!("it answered {answer:?}").into()) }
        }

        /// `$this->postJson(...)`: a request of the test itself, which the server of the case answers.
        pub struct Asked;

        impl Asked {
            pub fn request(&self, method: laravel::http::Method, uri: String) -> Request {
                Request { method, uri, headers: Vec::new(), body: Vec::new() }
            }
        }

        pub struct Request {
            method: laravel::http::Method,
            uri: String,
            headers: Vec<(String, String)>,
            body: Vec<u8>,
        }

        impl Request {
            pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
                self.headers.retain(|(other, _)| !other.eq_ignore_ascii_case(name));
                self.headers.push((name.to_owned(), value.into()));
                self
            }

            pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
                self.body = body.into();
                self
            }

            pub fn form(self, pairs: Vec<(String, String)>) -> Self {
                let body: Vec<String> = pairs.iter().map(|(name, value)| format!("{}={}", rust_backend::url_encode(name, true), rust_backend::url_encode(value, true))).collect();
                self.header("content-type", "application/x-www-form-urlencoded").body(body.join("&"))
            }

            pub fn send(self) -> Result<(i64, Vec<(Value, Value)>, Vec<u8>)> {
                let address = SERVER.with_borrow(|(address, _)| address.clone());
                // An address of the application, whichever origin the test wrote it with.
                let mut uri = self.uri.as_str();
                if let Some((_, rest)) = uri.split_once("://") {
                    uri = rest.find(['/', '?']).map_or("/", |at| &rest[at..]);
                }
                let uri = uri.split('#').next().unwrap_or_default().trim_start_matches('/');
                let mut head = format!("{} /{uri} HTTP/1.0\r\nHost: {address}\r\nX-Laravel-Test: 1\r\nContent-Length: {}\r\n", self.method, self.body.len());
                for (name, value) in &self.headers {
                    if name.contains(['\r', '\n', ':']) || value.contains(['\r', '\n']) {
                        return Err(format!("the header {name:?} has a line break").into());
                    }
                    if !name.eq_ignore_ascii_case("host") && !name.eq_ignore_ascii_case("content-length") {
                        head.push_str(&format!("{name}: {value}\r\n"));
                    }
                }
                head.push_str("\r\n");
                // Http::fake() answers from this process meanwhile.
                let answer = rust_backend::asks::aside(|| {
                    let ask = || -> std::io::Result<Vec<u8>> {
                        let mut stream = std::net::TcpStream::connect(&address)?;
                        stream.set_read_timeout(Some(std::time::Duration::from_secs(60)))?;
                        stream.write_all(head.as_bytes())?;
                        stream.write_all(&self.body)?;
                        let mut answer = Vec::new();
                        stream.read_to_end(&mut answer)?;
                        Ok(answer)
                    };
                    ask().map_err(|error| format!("the server of the case didn't answer: {error}"))
                })?;
                let end = answer.windows(4).position(|four| four == b"\r\n\r\n").ok_or("the server of the case answered no headers")?;
                let head = String::from_utf8_lossy(&answer[..end]).into_owned();
                let mut lines = head.split("\r\n");
                let status = lines.next().and_then(|line| line.split(' ').nth(1)).and_then(|status| status.parse().ok()).ok_or("the server of the case answered no status")?;
                let headers = lines
                    .filter_map(|line| line.split_once(':'))
                    .map(|(name, value)| (text(&name.trim().to_ascii_lowercase()), text(value.trim())))
                    .collect();
                Ok((status, headers, answer[end + 4..].to_vec()))
            }
        }

        fn settled() -> Result<()> {
            let address = SERVER.with_borrow(|(address, _)| address.clone());
            rust_backend::asks::aside(|| idle(&address).map_err(|error| error.to_string())).map_err(Into::into)
        }

        pub fn locale() -> Option<String> {
            settled().ok()?;
            std::fs::read_to_string(STATE.with_borrow(|(path, _)| path.with_file_name("locale"))).ok()
        }

        fn records() -> Result<Vec<serde_json::Value>> {
            settled()?;
            let path = STATE.with_borrow(|(path, _)| path.with_file_name("caught.log"));
            std::fs::read_to_string(path).unwrap_or_default().lines().map(|line| Ok(serde_json::from_str(line)?)).collect()
        }

        /// `Mail::fake()`: each request from now on has the fake, and writes down what it caught.
        pub fn fake(facade: &str, how: serde_json::Value) -> Result<()> {
            let from = records()?.len();
            SERVER.with_borrow_mut(|(_, since)| since.insert(facade.to_owned(), from));
            let mut fakes = STATE.with_borrow(|(_, state)| state["fakes"].as_object().cloned()).unwrap_or_default();
            fakes.insert(facade.to_owned(), how);
            tell("fakes", serde_json::Value::Object(fakes))
        }

        pub fn caught(facade: &str) -> Result<Vec<serde_json::Value>> {
            let since = SERVER.with_borrow(|(_, since)| since.get(facade).copied()).ok_or_else(|| format!("{facade}:: asserts without {facade}::fake()"))?;
            Ok(records()?.into_iter().skip(since).filter(|one| one["facade"] == facade).collect())
        }

        /// `Storage::fake('s3')`: a folder of the lane.
        pub fn disk(name: &str) -> Result<()> {
            if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte)) || name.starts_with('.') {
                return Err(format!("needs PHP (Storage::fake({name:?}))").into());
            }
            let root = STATE.with_borrow(|(path, _)| path.with_file_name("disks")).join(name);
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root)?;
            let mut disks = STATE.with_borrow(|(_, state)| state["disks"].as_object().cloned()).unwrap_or_default();
            disks.insert(name.to_owned(), serde_json::json!({"root": root}));
            tell("disks", serde_json::Value::Object(disks))
        }

        fn disk_name(name: Option<&str>) -> String {
            let own = || settings::ENV.iter().find(|(key, _)| *key == "FILESYSTEM_DISK").map_or("local", |(_, value)| *value);
            name.unwrap_or_else(own).to_owned()
        }

        pub fn disk_root(name: Option<&str>) -> Result<PathBuf> {
            let name = disk_name(name);
            settled()?;
            STATE
                .with_borrow(|(_, state)| state["disks"][&name]["root"].as_str().map(PathBuf::from))
                .ok_or_else(|| format!("needs PHP (the disk {name} without Storage::fake())").into())
        }

        pub fn disk_urls(name: Option<&str>, address: &str) -> Result<()> {
            let mut disks = STATE.with_borrow(|(_, state)| state["disks"].clone());
            disks[&disk_name(name)]["urls"] = address.into();
            tell("disks", disks)
        }

        /// Where the application in PHP sends the requests of its HTTP client while Http::fake() is on: each one goes
        /// again through the client of this process, whose fake answers and records it.
        struct Answers {
            address: std::net::SocketAddr,
            stop: Arc<std::sync::atomic::AtomicBool>,
            thread: Option<std::thread::JoinHandle<()>>,
        }

        impl Drop for Answers {
            fn drop(&mut self) {
                self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
                let _ = std::net::TcpStream::connect(self.address);
                if let Some(thread) = self.thread.take() {
                    let _ = rust_backend::asks::aside(|| thread.join());
                }
            }
        }

        /// `Http::fake()`: the application in PHP asks here what others would answer it.
        pub fn answers() -> Result<()> {
            if STATE.with_borrow(|(_, state)| state["http"].is_number()) {
                return Ok(());
            }
            let port = listening()?;
            tell("http", serde_json::json!(port))
        }

        /// `Route::get(...)` of the test: the application in PHP has it, and asks here what it answers.
        pub fn routed() -> Result<()> {
            let port = listening()?;
            let routes = rust_backend::routes::all();
            let routes: Vec<_> = rust_backend::routes::locked(&routes)
                .iter()
                .map(|route| {
                    let wheres: serde_json::Map<String, serde_json::Value> = route.wheres.iter().map(|(name, pattern)| (name.clone(), pattern.as_str().into())).collect();
                    serde_json::json!([route.method, route.uri, wheres])
                })
                .collect();
            tell("routes", serde_json::json!({"port": port, "routes": routes}))
        }

        fn routed_answer(asked: &serde_json::Value, routes: &rust_backend::routes::Routes) -> Result<serde_json::Value> {
            let index = asked["route"].as_u64().ok_or("a route")? as usize;
            let route = rust_backend::routes::locked(routes).get(index).cloned().ok_or("a route of another case")?;
            let part = |name: &str| asked[name].as_str().unwrap_or_default().to_owned();
            let parameters = asked["parameters"].as_object().into_iter().flatten().map(|(name, value)| (name.clone(), value.as_str().unwrap_or_default().to_owned())).collect();
            let (status, headers, body) = route.answer(rust_backend::routes::Asked { method: part("method"), target: part("target"), host: part("host"), parameters })?;
            Ok(serde_json::json!({"status": status, "headers": headers, "body": rust_backend::base64_encode(&body)}))
        }

        fn listening() -> Result<u16> {
            if let Some(port) = ANSWERS.with_borrow(|answers| answers.as_ref().map(|answers| answers.address.port())) {
                return Ok(port);
            }
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
            let address = listener.local_addr()?;
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let stopped = stop.clone();
            let app = rust_backend::app()?;
            let runtime = tokio::runtime::Handle::current();
            let routes = rust_backend::routes::all();
            let thread = std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if stopped.load(std::sync::atomic::Ordering::SeqCst) {
                        return;
                    }
                    let Ok(mut stream) = stream else { continue };
                    let mut line = String::new();
                    if stream.try_clone().is_ok_and(|stream| BufReader::new(stream).read_line(&mut line).is_ok()) {
                        let answer = match serde_json::from_str::<serde_json::Value>(&line) {
                            Ok(asked) if asked["route"].is_number() => routed_answer(&asked, &routes),
                            _ => runtime.block_on(app.scope(async || answered(&line).await)),
                        };
                        let answer = answer.unwrap_or_else(|error| serde_json::json!({"error": error.to_string()}));
                        let _ = stream.write_all(answer.to_string().as_bytes());
                    }
                }
            });
            ANSWERS.set(Some(Answers { address, stop, thread: Some(thread) }));
            Ok(address.port())
        }

        async fn answered(line: &str) -> Result<serde_json::Value> {
            let asked: serde_json::Value = serde_json::from_str(line)?;
            let method = asked["method"].as_str().unwrap_or("GET").parse::<laravel::axum::http::Method>()?;
            let mut request = laravel::http::client::request(method, asked["url"].as_str().unwrap_or_default());
            let mut kind = "application/octet-stream";
            for header in asked["headers"].as_array().into_iter().flatten() {
                let (Some(name), Some(value)) = (header[0].as_str(), header[1].as_str()) else { continue };
                if name.eq_ignore_ascii_case("content-type") {
                    kind = value;
                } else if !name.eq_ignore_ascii_case("host") && !name.eq_ignore_ascii_case("content-length") {
                    request = request.header(name, value);
                }
            }
            let body = rust_backend::base64_decode(asked["body"].as_str().unwrap_or_default().as_bytes(), false).unwrap_or_default();
            if !body.is_empty() {
                request = request.body(body, kind);
            }
            Ok(match request.send().await {
                Ok(response) => {
                    let headers: Vec<(&str, &str)> = response.headers().iter().filter_map(|(name, value)| Some((name.as_str(), value.to_str().ok()?))).collect();
                    serde_json::json!({"status": response.status().as_u16(), "headers": headers, "body": rust_backend::base64_encode(response.bytes())})
                }
                Err(error @ laravel::http::client::Error::Connection(_)) => serde_json::json!({"failed": error.to_string()}),
                Err(error) => serde_json::json!({"error": error.to_string()}),
            })
        }

        pub fn handled() -> Result<Vec<(String, String, i64)>> {
            settled()?;
            let path = STATE.with_borrow(|(path, _)| path.with_file_name("handled.log"));
            let lines = std::fs::read_to_string(path).unwrap_or_default();
            // A line that is not whole yet is for the next time.
            let whole = lines.rfind('\n').map_or(0, |end| end + 1);
            let new = lines.get(HEARD.replace(whole)..whole).unwrap_or_default();
            new.lines().map(|line| Ok(serde_json::from_str(line)?)).collect()
        }

        pub fn clock(at: Option<laravel::time::Timestamp>) -> Result<()> {
            let app = rust_backend::app()?;
            match at {
                Some(at) => app.travel_to(at),
                None => app.travel_back(),
            };
            // A text: Carbon reads each digit of it, and a float of JSON has not enough.
            let text = |at: laravel::time::Timestamp| {
                let micros = at.as_microsecond();
                format!("{}{}.{:06}", if micros < 0 { "-" } else { "" }, micros.unsigned_abs() / 1_000_000, micros.unsigned_abs() % 1_000_000)
            };
            tell("now", at.map_or(serde_json::Value::Null, |at| serde_json::json!(text(at))))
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
                let result = idle(self.url.trim_start_matches("http://"));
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
                let app = crate::application().with_envs([("DATABASE_URL", url), ("DB_MAX_CONNECTIONS", "1")]).create();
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

            /// The shape of each copy of this process when it was made. MySQL writes what it copied in other words than
            /// those of the template.
            static MADE: Mutex<std::collections::BTreeMap<String, Shape>> = Mutex::new(std::collections::BTreeMap::new());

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
                            statements.push(fill(&connection, name, &table).await?);
                        }
                        // After the rows, which a trigger would change.
                        let (objects, triggers) = objects()?;
                        statements.extend([objects, triggers].into_iter().filter(|sql| !sql.is_empty()));
                        all(&connection, &statements).await?;
                        let shape = shape(&connection, name).await?;
                        locked(&MADE).insert(name.to_owned(), shape);
                        Ok(())
                    }),
                }
            }

            /// The database as the template again. Any doubt makes a new one.
            pub fn reset(name: &str) -> Result<()> {
                if settings::DRIVER == "pgsql" {
                    let same = on(&settings::database_url(name), async |connection| texts(&connection, "SELECT laravel_test.back()::text".to_owned()).await);
                    return if matches!(same, Ok(rows) if rows == [[Some("true".to_owned())]]) { Ok(()) } else { create(name) };
                }
                if settings::DRIVER == "sqlite" {
                    return create(name);
                }
                let same = on(&settings::database_url(name), async |connection| restore(&connection, name).await);
                if matches!(same, Ok(true)) { Ok(()) } else { create(name) }
            }

            /// The routines and the views of the application, and its triggers, as browser-schema.php writes them.
            fn objects() -> laravel::Result<(String, String)> {
                let schema = std::fs::read_to_string(settings::SCHEMA)?;
                let (rest, triggers) = schema.rsplit_once("\n-- laravel_test triggers\n").unwrap_or((&schema, ""));
                let (_, objects) = rest.rsplit_once("\n-- laravel_test objects\n").unwrap_or_default();
                Ok((objects.to_owned(), triggers.to_owned()))
            }

            /// The tables, the routines, the views and the triggers of a database, and the number that the next row of
            /// each table would get.
            #[derive(Clone)]
            struct Shape {
                all: Vec<String>,
                next: std::collections::BTreeMap<String, String>,
            }

            async fn shape(connection: &laravel::db::Connection, database: &str) -> laravel::Result<Shape> {
                let of = |columns: &str, place: &str| format!("SELECT CAST(CONCAT_WS('|', {columns}) AS CHAR) AS shape FROM information_schema.{place} = '{database}'");
                let others = [
                    of("'trigger', trigger_name, event_manipulation, event_object_table, action_order, action_timing, action_statement, sql_mode, definer", "triggers WHERE trigger_schema"),
                    of("'view', table_name, view_definition, check_option, security_type, definer", "views WHERE table_schema"),
                    of("routine_type, routine_name, routine_definition, dtd_identifier, is_deterministic, sql_data_access, security_type, sql_mode, definer", "routines WHERE routine_schema"),
                    of("'parameter', routine_type, specific_name, ordinal_position, parameter_mode, parameter_name, dtd_identifier", "parameters WHERE specific_schema"),
                ];
                let others = texts(connection, format!("{} ORDER BY shape", others.join(" UNION ALL "))).await?;
                let mut all: Vec<String> = others.into_iter().filter_map(|mut row| row.remove(0)).collect();
                let mut next = std::collections::BTreeMap::new();
                for table in tables(connection, database).await? {
                    let created = texts(connection, format!("SHOW CREATE TABLE `{database}`.`{table}`")).await?;
                    let (created, id) = without_next_id(created[0][1].as_deref().unwrap_or_default());
                    all.push(created);
                    next.insert(table, id);
                }
                Ok(Shape { all, next })
            }

            async fn tables(connection: &laravel::db::Connection, database: &str) -> laravel::Result<Vec<String>> {
                let found = texts(connection, format!("SELECT CAST(table_name AS CHAR) FROM information_schema.tables WHERE table_schema = '{database}' AND table_type = 'BASE TABLE' ORDER BY table_name")).await?;
                Ok(found.into_iter().filter_map(|mut row| row.remove(0)).collect())
            }

            /// What copies the template's rows. MySQL refuses a value for a generated column.
            async fn fill(connection: &laravel::db::Connection, name: &str, table: &str) -> laravel::Result<String> {
                let template = settings::TEMPLATE;
                let columns = texts(connection, format!("SELECT CAST(column_name AS CHAR) FROM information_schema.columns WHERE table_schema = '{template}' AND table_name = '{table}' AND COALESCE(generation_expression, '') = '' ORDER BY ordinal_position")).await?;
                let columns = columns.into_iter().filter_map(|mut row| row.remove(0)).map(|column| format!("`{}`", column.replace('`', "``"))).collect::<Vec<_>>().join(", ");
                Ok(format!("INSERT INTO `{name}`.`{table}` ({columns}) SELECT {columns} FROM `{template}`.`{table}`"))
            }

            fn without_next_id(created: &str) -> (String, String) {
                let (columns, options) = created.split_at(created.find("\n)").unwrap_or(created.len()));
                let Some((before, after)) = options.split_once(" AUTO_INCREMENT=") else { return (created.to_owned(), "1".to_owned()) };
                let rest = after.trim_start_matches(|digit: char| digit.is_ascii_digit());
                (format!("{columns}{before}{rest}"), after[..after.len() - rest.len()].to_owned())
            }

            /// MySQL copies no database: the tables that have rows are emptied, and those of the
            /// template's rows are filled again when they differ. False when the case left another shape.
            async fn restore(connection: &laravel::db::Connection, name: &str) -> laravel::Result<bool> {
                let now = shape(connection, name).await?;
                let Some(made) = locked(&MADE).get(name).cloned().filter(|made| made.all == now.all) else { return Ok(false) };
                let template = settings::TEMPLATE;
                let known = tables(connection, template).await?;
                let mut statements = vec!["SET FOREIGN_KEY_CHECKS=0".to_owned()];
                let (_, triggers) = objects()?;
                if !triggers.is_empty() {
                    // They are not for these rows.
                    let names = texts(connection, format!("SELECT CAST(trigger_name AS CHAR) FROM information_schema.triggers WHERE trigger_schema = '{name}'")).await?;
                    statements.extend(names.into_iter().filter_map(|mut row| row.remove(0)).map(|trigger| format!("DROP TRIGGER `{}`", trigger.replace('`', "``"))));
                }
                let before = statements.len();
                let filled = |database: &str| known.iter().map(|table| format!("SELECT '{table}' FROM DUAL WHERE EXISTS (SELECT 1 FROM `{database}`.`{table}`)")).collect::<Vec<_>>().join(" UNION ALL ");
                let seeded: Vec<String> = texts(connection, filled(template)).await?.into_iter().filter_map(|mut row| row.remove(0)).collect();
                let used: Vec<String> = texts(connection, filled(name)).await?.into_iter().filter_map(|mut row| row.remove(0)).collect();
                for table in &known {
                    let has_seeds = seeded.contains(table);
                    // A row that is gone took a number.
                    let same_next = made.next.get(table) == now.next.get(table);
                    if !has_seeds && !used.contains(table) && same_next {
                        continue;
                    }
                    if has_seeds && same_next {
                        let sums = texts(connection, format!("CHECKSUM TABLE `{template}`.`{table}`, `{name}`.`{table}`")).await;
                        if let Ok(sums) = &sums {
                            if sums.len() == 2 && sums[0][1].is_some() && sums[0][1] == sums[1][1] {
                                continue;
                            }
                        }
                    }
                    statements.extend([format!("DELETE FROM `{name}`.`{table}`"), format!("ALTER TABLE `{name}`.`{table}` AUTO_INCREMENT = {}", made.next.get(table).map_or("1", String::as_str)), fill(connection, name, table).await?]);
                }
                if statements.len() > before {
                    if !triggers.is_empty() {
                        statements.push(triggers);
                    }
                    all(connection, &statements).await?;
                }
                Ok(true)
            }
        }
    }
}
