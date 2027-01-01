// The steps of a translated test, answered by the application in Rust (laravel-rust) instead of
// PHP. `cargo laravel-test suite rust` compiles it with `--cfg rust_backend`, after runtime.rs and
// testing.rs, into a crate that depends on the application. The test files stay the same: a
// request, a factory, a database assertion or a simple step of PHP runs here; any other step
// fails with "needs PHP" and the PHP it would run.
//
// Factories come from factories.rs, generated from the application's PHP factories and models.
// The project can write its PHP test helpers in Rust (`[rust] helpers`): a call to `makeInvoice(...)`
// in a step runs the Rust helper registered as "makeInvoice".
#[allow(dead_code)]
pub mod rust_backend {
    use super::*;
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};
    use std::future::Future;

    /// The application's own models, casts and databases, for the data of a browser test.
    #[cfg(rust_data)]
    pub mod data {
        use super::*;
        include!("models.rs");
    }

    /// PHP's own functions and constants, which need no application.
    pub mod language {
        use super::*;
        include!("language.rs");
    }

    /// The spreadsheets that the application writes, read as OpenSpout reads them.
    pub mod spreadsheets {
        use super::*;
        include!("spreadsheets.rs");
    }

    /// The documents of Word that a test makes with PHPWord.
    pub mod word {
        use super::*;
        include!("word.rs");
    }

    /// The pictures that a test draws with Imagick.
    pub mod images {
        use super::*;
        include!("images.rs");
    }

    /// The spreadsheets that a test makes or reads with PhpSpreadsheet and FastExcel.
    pub mod workbooks {
        include!("workbooks.rs");
    }

    /// Whether a value follows a JSON schema, as Opis says it.
    pub mod validators {
        include!("validators.rs");
    }

    /// The PDF files that a test makes with FPDF, and the pages that FPDI counts.
    pub mod pdfs {
        include!("pdfs.rs");
    }

    /// The XML that the application writes, read as DOMDocument reads it.
    pub mod xml {
        use super::*;
        include!("xml.rs");
    }

    /// The functions of the tests with `yield`.
    pub mod generators {
        use super::*;
        include!("generators.rs");
    }

    /// PHP's functions of OpenSSL.
    pub mod openssl {
        use super::*;
        include!("openssl.rs");
    }

    /// The data objects of spatie/laravel-data.
    pub mod laravel_data {
        use super::*;
        include!("laravel_data.rs");
    }

    /// The texts of a column in each language.
    pub mod translations {
        use super::*;
        include!("translations.rs");
    }

    /// The doubles of Mockery.
    pub mod doubles {
        use super::*;
        include!("doubles.rs");
    }

    /// The doubles of the disks.
    #[cfg(all(rust_data, not(php_application)))]
    pub mod doubled_disks {
        use super::*;
        include!("doubled_disks.rs");
    }

    /// The connections of the database besides the default one.
    #[cfg(all(rust_data, not(php_application)))]
    pub mod connections {
        use super::*;
        include!("connections.rs");
    }

    /// The variables that a test gives to the applications made after it.
    #[cfg(rust_data)]
    pub mod environment {
        use super::*;
        include!("environment.rs");
    }

    /// The bindings of the queries that a test listens to.
    #[cfg(rust_data)]
    pub mod bindings {
        use super::*;
        include!("bindings.rs");
    }

    /// The links that a fake disk signs.
    #[cfg(all(rust_data, not(php_application)))]
    pub mod disks {
        use super::*;
        include!("disks.rs");
    }

    /// The console, the files, the queries and the MCP server of the application, as the steps ask for them.
    #[cfg(rust_data)]
    pub mod steps {
        use super::*;
        include!("steps.rs");
    }

    /// The jobs of the application.
    #[cfg(rust_data)]
    pub mod jobs {
        use super::*;
        use super::steps::{failed, list_of, property};
        include!("jobs.rs");
    }

    /// What the facades compute from the answers of the application.
    pub mod answers {
        use super::*;
        include!("answers.rs");
    }

    /// `Process::fake()`.
    #[cfg(all(rust_data, not(php_application)))]
    pub mod processes {
        use super::*;
        include!("processes.rs");
    }

    /// The facades and the methods of Laravel's test case that the steps use besides those.
    #[cfg(rust_data)]
    pub mod facades {
        use super::*;
        include!("facades.rs");
    }

    /// Objects of Laravel and of the project that a step makes itself: a request, a service with helpers.
    #[cfg(rust_data)]
    pub mod forms {
        use super::*;
        include!("forms.rs");
    }

    /// The tenants of the application.
    #[cfg(rust_data)]
    pub mod tenancy {
        use super::*;
        include!("tenancy.rs");
    }

    /// The packages that tests ask for data: roles, features, errors.
    #[cfg(rust_data)]
    pub mod packages {
        use super::*;
        include!("packages.rs");
    }

    /// The files of the models.
    #[cfg(rust_data)]
    pub mod media {
        use super::*;
        include!("media.rs");
    }

    /// The seeders of the application.
    pub mod seeders {
        use super::*;
        include!("seeders.rs");
    }

    /// What the application writes to its log.
    #[cfg(rust_data)]
    pub mod logs {
        use super::*;
        include!("logs.rs");
    }

    /// The emails that the mailer of the tests keeps.
    #[cfg(rust_data)]
    pub mod mailer {
        use super::*;
        include!("mailer.rs");
    }

    /// The files, the folders and the tables that a test makes for itself.
    #[cfg(rust_data)]
    pub mod fixtures {
        use super::*;
        use super::steps::{list_of, property};
        include!("fixtures.rs");
    }

    /// What a test keeps in the cache of the application.
    #[cfg(all(rust_data, not(php_application)))]
    pub mod caches {
        include!("caches.rs");
    }

    /// The client of Guzzle that a test gives to a service.
    #[cfg(all(rust_data, not(php_application)))]
    pub mod guzzle {
        include!("guzzle.rs");
    }

    /// The objects of the framework that work without the application.
    #[cfg(rust_data)]
    pub mod support {
        include!("support.rs");
    }

    /// The events of the models, and what listens to them.
    pub mod events {
        use super::*;
        include!("events.rs");
    }

    // --- Cases ----------------------------------------------------------------

    thread_local! {
        /// The test of libtest that runs on this thread.
        static TEST: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") };
    }

    /// `run()` of the test of libtest called `test`.
    pub fn run_case(test: &'static str, name: &'static str, application: fn(&[(String, Value)]) -> laravel::Application, uses: &'static [&'static str], case: fn() -> Result<()>) {
        TEST.set(test);
        run(name, application, uses, case);
    }

    /// Run one case inside the application, as `#[laravel::test]` runs a test. `uses`: the PHP
    /// classes its file imports.
    pub fn run(name: &'static str, application: fn(&[(String, Value)]) -> laravel::Application, uses: &'static [&'static str], case: fn() -> Result<()>) {
        #[cfg(rust_data)]
        settings::MAKES.set(Some(application));
        match outcome(name, &application, uses, &case) {
            Ok(Ok(())) => count_case("pass\n"),
            Ok(Err(error)) if error.is::<Skipped>() => {
                println!("{name}: {error}");
                let reason = error.to_string().replace(['\n', '\r', '\t'], " ");
                count_case(&format!("skip\t{}\t{}\n", TEST.get(), reason.trim_start_matches("skipped: ")));
            }
            // The framework's panic hook may keep quiet on this thread, so the failure is said here.
            Ok(Err(error)) => {
                let said = format!("{}{error}", skipped_php(&error.to_string()));
                eprintln!("{name}: {said}{}", last_request());
                count_failure(&said);
                std::panic::resume_unwind(Box::new(error.to_string()))
            }
            Err(panic) => {
                let message = panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|text| text.to_string()));
                let message = message.as_deref().unwrap_or("panicked");
                let said = format!("{}{message}", skipped_php(message));
                eprintln!("{name}: {said}{}", last_request());
                count_failure(&said);
                std::panic::resume_unwind(panic)
            }
        }
    }

    /// Tells the command what kind of failure it is, in a line of the file that it names: it counts apart those that need
    /// PHP and those that lack a class.
    fn count_failure(said: &str) {
        let kind = match refusal_of(said) {
            Some(Refusal::Php) => "php\n",
            Some(Refusal::Class) => "class\n",
            None => "own\n",
        };
        count_case(kind);
    }

    /// Adds a line to the file where the command reads what the cases did: libtest knows no more than whether they failed.
    fn count_case(line: &str) {
        let Some(path) = std::env::var_os("LARAVEL_TESTING_RS_RUST_FAILURES") else { return };
        // The cases of a run write at once: each line in one call.
        let written = std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut file| std::io::Write::write_all(&mut file, line.as_bytes()));
        if let Err(error) = written {
            eprintln!("Cannot count this case: {error}");
        }
    }

    /// A case of a browser test: its outcome, with what a failure owes to PHP that didn't run.
    #[cfg(rust_data)]
    pub fn served(name: &'static str, application: &dyn Fn(&[(String, Value)]) -> laravel::Application, uses: &'static [&'static str], case: &dyn Fn() -> Result<()>) -> Outcome {
        match outcome(name, application, uses, case) {
            Ok(Err(error)) if !error.is::<Skipped>() => Ok(Err(format!("{}{error}", skipped_php(&error.to_string())).into())),
            Err(panic) => {
                let message = panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|text| text.to_string()));
                let message = message.as_deref().unwrap_or("panicked");
                match skipped_php(message) {
                    owes if owes.is_empty() => Err(panic),
                    owes => Ok(Err(format!("{owes}{message}").into())),
                }
            }
            other => other,
        }
    }

    /// Waits outside of any case, on the runtime that is of none.
    #[cfg(rust_data)]
    pub fn block_on<F: Future>(future: F) -> F::Output {
        RUNTIME.block_on(future)
    }

    /// The outcome of a case, in the application that its configuration asks for.
    fn outcome(name: &'static str, application: &dyn Fn(&[(String, Value)]) -> laravel::Application, uses: &'static [&'static str], case: &dyn Fn() -> Result<()>) -> Outcome {
        let lane = Lane::free();
        let runtime = lane.0;
        // config([...]) runs the case again in an application created with those values: the
        // application in Rust reads its configuration once. The case's rows roll back between runs.
        let mut overrides: Vec<(String, Value)> = Vec::new();
        let mut changes = 0;
        ORIGINALS.with_borrow_mut(Vec::clear);
        #[cfg(rust_data)]
        {
            steps::no_listener_ahead();
            events::none_late();
            settings::always(false);
        }
        loop {
            #[cfg(rust_data)]
            data::same_keys(changes > 0);
            #[cfg(rust_data)]
            events::learns_again();
            // A rollback leaves what the database counts, so an id in the configuration is another in each run. With the
            // counts from their start it is the same one: no other case has this copy of the database meanwhile.
            let counts_again = changes > 0;
            WANTED.take();
            let outcome = match (attempt(runtime, name, application, uses, case, &overrides, counts_again), WANTED.take()) {
                (Ok(Err(error)), Some(wanted)) if !error.is::<Restart>() && !error.is::<Skipped>() => Ok(Err(Box::new(Restart(wanted)) as Box<dyn std::error::Error>)),
                (Err(_), Some(wanted)) => Ok(Err(Box::new(Restart(wanted)) as Box<dyn std::error::Error>)),
                (outcome, _) => outcome,
            };
            match outcome {
                Ok(Err(error)) if error.is::<Restart>() => {
                    let Ok(restart) = error.downcast::<Restart>() else { unreachable!() };
                    // A key that gets another value on each run (config(['key' => Str::random()]))
                    // never matches the application created for it. One whose value starts from that of
                    // the configuration, as a list with one more item, does after a run or two.
                    let changing = restart.0.iter().find(|(key, value)| overrides.iter().any(|(had, before)| had == key && before != value));
                    changes += usize::from(changing.is_some());
                    // Or it gets several in the case, one after the other: once more, from one application to another.
                    #[cfg(rust_data)]
                    if changes > 3 && !settings::is_always() {
                        settings::always(true);
                        (overrides, changes) = (Vec::new(), 0);
                        continue;
                    }
                    if let Some((key, _)) = changing.filter(|_| changes > 3) {
                        break Ok(Err(format!("needs PHP (config('{key}') gets a new value on each run of the case)").into()));
                    }
                    overrides = restart.0;
                    #[cfg(rust_data)]
                    overrides.retain(|(key, _)| !settings::needs_another(key));
                }
                #[cfg(rust_data)]
                _ if events::has_learnt() => changes += 1,
                #[cfg(rust_data)]
                Ok(Err(_)) | Err(_) if steps::runs_ahead() || events::runs_ahead() => changes += 1,
                other => break other,
            }
        }
    }

    /// The runtime of a case while it runs, and of the next one after it: building one for each case costs more than the
    /// case. The connections of its application and the database relay in front of them run on it too, one after the
    /// other. It has one worker: with more, each message of a query woke another thread, in another core. What blocks one
    /// does it in `block_in_place`, which puts another in its place.
    struct Lane(&'static tokio::runtime::Runtime);

    impl Lane {
        fn free() -> Self {
            let kept = locked(&LANES).pop();
            let runtime = kept.unwrap_or_else(|| Box::leak(Box::new(started_runtime(1))));
            LANE.set(Some(runtime));
            Self(runtime)
        }
    }

    impl Drop for Lane {
        fn drop(&mut self) {
            LANE.set(None);
            locked(&LANES).push(self.0);
        }
    }

    /// The runtimes that no case has: as many as ran at a time.
    static LANES: std::sync::Mutex<Vec<&'static tokio::runtime::Runtime>> = std::sync::Mutex::new(Vec::new());

    thread_local! {
        static LANE: std::cell::Cell<Option<&'static tokio::runtime::Runtime>> = const { std::cell::Cell::new(None) };
    }

    /// The runtime of the case of this thread, or that of what runs outside of any.
    fn runtime() -> &'static tokio::runtime::Runtime {
        LANE.get().unwrap_or_else(|| &RUNTIME)
    }

    fn started_runtime(workers: usize) -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread().worker_threads(workers).enable_all().build().expect("the test runtime couldn't be created")
    }

    /// The runtime of what runs outside of any case, with a worker per core.
    static RUNTIME: std::sync::LazyLock<tokio::runtime::Runtime> = std::sync::LazyLock::new(|| started_runtime(std::thread::available_parallelism().map_or(1, usize::from)));

    /// The application's environment, with `DATABASE_URL` sent through the relay when it names
    /// a PostgreSQL server.
    pub fn relayed(envs: &[(&'static str, &'static str)]) -> Vec<(&'static str, String)> {
        envs.iter()
            .map(|(name, value)| {
                let value = match *name {
                    // PHP reads the tables of a tenant on the connection of the test, whose transaction has the rows of the
                    // case; laravel-tenancy-rs has a connection for each tenant, which sees them on the same session.
                    #[cfg(rust_data)]
                    "DATABASE_URL" if std::env::var_os("LARAVEL_TEST_NO_RELAY").is_none() && crate::app_facts::TENANCY.iter().any(|tenancy| tenancy.schemas) => relay::shared_url(runtime(), value),
                    "DATABASE_URL" if std::env::var_os("LARAVEL_TEST_NO_RELAY").is_none() => relay::url(runtime(), value),
                    _ => (*value).to_owned(),
                };
                (*name, value)
            })
            .collect()
    }

    #[cfg(not(relay_crate))]
    mod relay {
        include!("relay.rs");
    }
    #[cfg(relay_crate)]
    use laravel_test_relay as relay;

    pub type Outcome = std::thread::Result<Result<()>>;

    const NO_ROUTE: &str = "the application in Rust has no route for";
    const NO_COMMAND: &str = "the application in Rust has no command";

    /// The PHP the evaluator passed over before a failure, said first: the case needs it.
    pub fn skipped_php(failure: &str) -> String {
        let skipped = STATE.with_borrow(|state| state.skipped.clone());
        // No PHP that runs before gives the application in Rust the route or the command that it lacks.
        if is_refusal(failure) || [NO_ROUTE, NO_COMMAND].iter().any(|said| failure.contains(said)) {
            return String::new();
        }
        if skipped.is_empty() {
            if let Some(lacks) = doubles::lacking().filter(|lacks| !failure.contains(lacks.as_str())) {
                return format!("{lacks}; then it failed: ");
            }
            #[cfg(rust_data)]
            return steps::heard_queries();
            #[cfg(not(rust_data))]
            return String::new();
        }
        format!("needs PHP ({}); then it failed: ", skipped.join("; "))
    }

    fn last_request() -> String {
        #[allow(unused_mut)]
        let mut asked = STATE.with_borrow(|state| state.last_request.clone());
        // A page that says "Server Error" says nothing of why: the application reported it.
        #[cfg(rust_data)]
        if let Some(why) = facades::reported_after(0).pop().filter(|_| asked.ends_with("-> 500")) {
            asked.push_str(&format!(": {why}"));
        }
        if asked.is_empty() { String::new() } else { format!(" [last request: {asked}]") }
    }

    fn attempt(
        runtime: &tokio::runtime::Runtime,
        name: &'static str,
        application: &dyn Fn(&[(String, Value)]) -> laravel::Application,
        uses: &'static [&'static str],
        case: &dyn Fn() -> Result<()>,
        overrides: &[(String, Value)],
        counts_again: bool,
    ) -> Outcome {
        CONFIG_ERROR.with_borrow_mut(Option::take);
        let applied = overrides.to_vec();
        // What `configure` passes over is of this attempt, whose state begins after it.
        STATE.with_borrow_mut(|state| state.skipped.clear());
        runtime.block_on(async {
            let app = application(overrides);
            if let Some(error) = CONFIG_ERROR.with_borrow_mut(Option::take) {
                return Ok(Err(error.into()));
            }
            let scoped = app.clone();
            app.scope(async move || {
                APP.with_borrow_mut(|current| *current = Some(scoped));
                // The case's steps are synchronous: each one waits for its future here.
                tokio::task::block_in_place(|| {
                    CASE.set(name);
                    ASSERTED.set(0);
                    CONNECTION_FAILURES.take();
                    #[cfg(rust_data)]
                    asks::open();
                    #[cfg(all(rust_data, not(php_application)))]
                    doubled_disks::open();
                    RESPONSES.with_borrow_mut(HashMap::clear);
                    #[cfg(rust_data)]
                    let embeds = !applied.is_empty() && facades::embeds();
                    #[cfg(rust_data)]
                    bindings::begin();
                    #[cfg(all(rust_data, not(php_application)))]
                    let disks: Vec<String> = applied.iter().filter_map(|(key, _)| key.strip_prefix(EARLY_DISK).map(str::to_owned)).collect();
                    #[cfg(rust_data)]
                    settings::begin();
                    STATE.with_borrow_mut(|state| *state = State { uses, config: applied, skipped: std::mem::take(&mut state.skipped), ..State::default() });
                    // The helper `TestCase::setUp` does what the PHP test case's setUp does
                    // (`$this->user`...), before each case.
                    // A case before, whatever its end was, may have left that its connection was lost.
                    let _ = lost_connection();
                    let set_up = || -> Result<()> {
                        #[cfg(rust_data)]
                        if embeds {
                            facades::answer_embeddings()?;
                        }
                        #[cfg(rust_data)]
                        {
                            #[cfg(not(php_application))]
                            if counts_again {
                                data::restart_sequences()?;
                            }
                            #[cfg(not(php_application))]
                            for disk in &disks {
                                laravel::storage::fake(disk).map_err(|error| error.to_string())?;
                            }
                            facades::watch_transactions();
                            #[cfg(php_application)]
                            data::watch_writes();
                            data::give_properties()?;
                            // What a project does before the transaction of the case, such as to choose its tenant.
                            if let Some(begin) = data::case_helper("beginDatabaseTransaction") {
                                begin(Vec::new())?;
                            }
                            match data::case_helper("setUp") {
                                Some(set_up) => {
                                    set_up(Vec::new())?;
                                }
                                None => data::set_up()?,
                            }
                            data::set_up_traits()?;
                            data::folder_hooks()?;
                        }
                        #[cfg(not(rust_data))]
                        if let Some(set_up) = helper("TestCase::setUp") {
                            set_up(Vec::new())?;
                        }
                        case()?;
                        leave()?;
                        #[cfg(rust_data)]
                        steps::counted_queries()?;
                        #[cfg(rust_data)]
                        logs::tell()?;
                        doubles::verify()
                    };
                    // A raised error (`.or_raise()`) unwinds; it becomes the case's error again.
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(set_up)).or_else(|payload| raised(payload).map(Err));
                    if !matches!(outcome, Ok(Ok(()))) {
                        doubles::waits();
                    }
                    // A closure of Http::fake() that could not answer: the case's failure.
                    let case = std::thread::current().id();
                    let handler_error = {
                        let mut errors = locked(&HANDLER_ERRORS);
                        let mine = errors.iter().position(|(thread, _)| *thread == case).map(|index| errors[index].1.clone());
                        errors.retain(|(thread, _)| *thread != case);
                        mine
                    };
                    let outcome = match handler_error {
                        Some(error) => Ok(Err(error.into())),
                        None => outcome,
                    };
                    // The fakes go before the application's scope ends.
                    forget_http();
                    SLEEPS.with_borrow_mut(Option::take);
                    #[cfg(all(rust_data, not(php_application)))]
                    processes::end();
                    #[cfg(rust_data)]
                    {
                        facades::forget_events();
                        doubles::queue::none_listens();
                    }
                    language::forget_hashes();
                    language::forget_streams();
                    #[cfg(rust_data)]
                    crate::browser_data::forget_logs();
                    let outcome = match FAKES.with_borrow_mut(|fakes| std::mem::take(fakes)).let_run() {
                        // A job that PHP runs went to the fake instead.
                        Some(reason) if !outcome_needs_php(&outcome) => Ok(Err(reason.into())),
                        _ => outcome,
                    };
                    let outcome = match outcome {
                        Ok(Ok(())) if lost_connection() => Ok(Err("the PostgreSQL server closed the case's connection: the application went on with another one, without the rows of the case".into())),
                        _ => outcome,
                    };
                    APP.with_borrow_mut(|current| *current = None);
                    outcome
                })
            })
            .await
        })
    }

    /// The functions of `$this->beforeApplicationDestroyed()`, in their order: all of them run, and the first that fails
    /// fails the case. The transaction of the case went before, with its rows.
    fn leave() -> Result<()> {
        let callbacks = STATE.with_borrow_mut(|state| std::mem::take(&mut state.leaving));
        if callbacks.is_empty() {
            return Ok(());
        }
        STATE.with_borrow_mut(|state| state.left = true);
        let mut first = Ok(());
        for (callback, _) in &callbacks {
            let done = invoke(callback, Vec::new()).map(|_| ());
            first = first.and(done);
        }
        STATE.with_borrow_mut(|state| state.left = false);
        first
    }

    /// Whether the server closed the case's connection. Its rows are in a transaction that went with
    /// it, and laravel-rust opens another connection, and since 0.5 repeats the query that was
    /// running: an assertion that finds no rows passes. Each case has a database of its own.
    fn lost_connection() -> bool {
        relay::any_lost()
            && match query_json("SELECT to_json(current_database())::text", Vec::new()).as_deref() {
                Ok([Text(database)]) => relay::take_lost(&String::from_utf8_lossy(database)),
                _ => true,
            }
    }

    /// Http::fake(): the client fake of the case's application, made on the first call.
    fn http_fake(change: impl Fn(laravel::http::client::HttpFake) -> laravel::http::client::HttpFake + 'static) -> Result<()> {
        // The requests of the application in PHP come here to be answered.
        #[cfg(all(rust_data, php_application))]
        crate::browser_data::answers()?;
        HTTP.with_borrow_mut(|current| {
            let fake = current.take().unwrap_or_else(|| here(laravel::http::client::fake));
            *current = Some(change(fake));
        });
        #[cfg(rust_data)]
        settings::HTTP_RULES.with_borrow_mut(|rules| rules.push(Box::new(change)));
        Ok(())
    }

    /// The client as it starts: with no answer given and no request recorded.
    fn forget_http() {
        HTTP.with_borrow_mut(Option::take);
        #[cfg(rust_data)]
        settings::forget_http();
    }

    /// The requests the application sent while Http::fake() was on, each as an `HttpRequest`.
    fn http_sent() -> Result<Vec<Value>> {
        Ok(http_recorded()?.into_iter().map(|(request, _)| request).collect())
    }

    /// A request with its response, which one that failed hasn't. None when nobody tells which of several failed.
    type Exchange = (laravel::http::client::Request, Option<Option<laravel::http::client::Response>>);

    /// What a fake had: laravel-rust lists the requests in one place and those with a response in another, in one order.
    fn exchanges(fake: &laravel::http::client::HttpFake) -> Vec<Exchange> {
        let (sent, recorded) = (fake.sent(), fake.recorded());
        if recorded.len() == sent.len() {
            return recorded.into_iter().map(|(request, response)| (request, Some(Some(response)))).collect();
        }
        // Of some that are equal, either all got a response or none did: else nobody tells which.
        let same = |one: &laravel::http::client::Request, other: &laravel::http::client::Request| {
            one.method() == other.method() && one.url() == other.url() && one.headers() == other.headers() && one.body() == other.body()
        };
        let response = |at: usize| {
            let request = &sent[at];
            let mut answered = recorded.iter().filter(|(other, _)| same(request, other)).map(|(_, response)| response.clone());
            match answered.clone().count() {
                0 => Some(None),
                all if all == sent.iter().filter(|other| same(request, other)).count() => Some(answered.nth(sent[..at].iter().filter(|other| same(request, other)).count())),
                _ => None,
            }
        };
        (0..sent.len()).map(|at| (sent[at].clone(), response(at))).collect()
    }

    /// The same as the values of a step.
    fn http_recorded() -> Result<Vec<(Value, Option<Value>)>> {
        HTTP.with_borrow(|current| {
            let fake = current.as_ref().ok_or("Http::assert…() without Http::fake()")?;
            let all = exchanges(fake);
            #[cfg(rust_data)]
            let all: Vec<Exchange> = settings::HTTP_BEFORE.with_borrow(|before| before.iter().cloned().chain(all).collect());
            // PHP sends no request for the embeddings that Embeddings::fake() gives.
            #[cfg(rust_data)]
            let all = all.into_iter().filter(|(request, _)| !facades::is_embedding(request.url()) && !facades::is_of_guzzle(request.url()) && !facades::is_broadcast(request.url()));
            let value = |response: Option<laravel::http::client::Response>| response.as_ref().map_or(Null, http_response_value);
            Ok(all.into_iter().map(|(request, response)| (http_request_value(&request), response.map(value))).collect())
        })
    }

    fn http_response_value(response: &laravel::http::client::Response) -> Value {
        let mut headers: Vec<(Value, Value)> = Vec::new();
        for (name, value) in response.headers() {
            let (name, value) = (text(name.as_str()), value.to_str().unwrap_or_default());
            match headers.iter_mut().find(|(known, _)| *known == name) {
                Some((_, Text(line))) => line.extend(format!(", {value}").bytes()),
                _ => headers.push((name, text(value))),
            }
        }
        let status = Int(i64::from(response.status().as_u16()));
        object("Illuminate\\Http\\Client\\Response", vec![("status".into(), status), ("body".into(), Text(response.bytes().to_vec())), ("headers".into(), Array(headers))])
    }

    fn untold_response() -> Box<dyn std::error::Error> {
        "needs PHP (which request of the HTTP client got no response)".into()
    }

    /// A request of the application's HTTP client, as the steps read it: `$request->url()`...
    fn http_request_value(request: &laravel::http::client::Request) -> Value {
        #[cfg(all(rust_data, not(php_application)))]
        let body = disks::signed(request.body().to_vec()).unwrap_or_else(|_| request.body().to_vec());
        #[cfg(not(all(rust_data, not(php_application))))]
        let body = request.body().to_vec();
        let mut headers = Vec::new();
        for (name, value) in request.headers() {
            headers.push((text(name.as_str()), text(value.to_str().unwrap_or_default())));
        }
        array![
            "__http_request" => list![
                request.method().as_str(),
                request.url(),
                Text(body),
                Array(headers)
            ]
        ]
    }

    /// Whether a function of the test takes one argument and no more. None for a function of something else.
    pub(crate) fn takes_one(function: &Value) -> Option<bool> {
        let Callback(id) = function else { return None };
        let index = id.checked_sub(CLOSURES)?;
        STATE.with_borrow(|state| state.closures.get(index).map(|closure| closure.params.len() <= 1 && !closure.params.iter().any(|param| param.variadic)))
    }

    /// `Http::assertSent(fn)`, `Http::assertNotSent(fn)` and `Http::recorded(fn)`.
    fn http_matching(name: &str, function: &Value) -> Result<Value> {
        let mut recorded = Vec::new();
        let index = if let Callback(id) = function { id.checked_sub(CLOSURES) } else { None };
        let reads_response = index.and_then(|index| STATE.with_borrow(|state| state.closures.get(index).map(|closure| closure.params.len() > 1 || closure.params.iter().any(|param| param.variadic))));
        for (index, (request, response)) in http_recorded()?.into_iter().enumerate() {
            let args = match &response {
                Some(response) => vec![request.clone(), response.clone()],
                None if reads_response == Some(true) => return Err(untold_response()),
                None => vec![request.clone()],
            };
            if invoke(function, args)?.truthy() {
                // A [request, response] pair, as recorded() has them.
                let response = if name == "recorded" { response.ok_or_else(untold_response)? } else { Null };
                recorded.push((Int(index as i64), list![request, response]));
            }
        }
        match (name, recorded.len()) {
            ("recorded", _) => Ok(Array(recorded)),
            ("assertSent", 0) => Err(Box::new(Failed("Http::assertSent(): no request matched".into()))),
            ("assertNotSent", matched) if matched > 0 => Err(Box::new(Failed(format!("Http::assertNotSent(): {matched} requests matched")))),
            _ => Ok(Null),
        }
    }

    /// The sleeps of the application, which laravel-rust fakes since 0.7: `suite rust` puts unit/no-sleep.rs in its place for one before.
    mod sleep {
        pub use laravel::task::SleepFake;

        pub fn fake(travels: bool) -> super::Result<SleepFake> {
            let fake = super::here(laravel::task::fake_sleep);
            Ok(if travels { fake.and_travel() } else { fake })
        }
    }

    /// What the application slept since Sleep::fake(), each as the CarbonInterval that a test reads.
    fn slept() -> Result<Vec<Value>> {
        let slept = SLEEPS.with_borrow(|current| current.as_ref().map(sleep::SleepFake::slept)).ok_or("Sleep::assert…() without Sleep::fake()")?;
        Ok(slept
            .into_iter()
            .map(|duration| {
                let seconds = std::time::Duration::from(duration).as_secs_f64();
                let total = |name: &str, unit: f64| (format!("total{name}"), Float(seconds / unit));
                object("Carbon\\CarbonInterval", vec![total("Microseconds", 1e-6), total("Milliseconds", 1e-3), total("Seconds", 1.0), total("Minutes", 60.0), total("Hours", 3600.0)])
            })
            .collect())
    }

    fn slept_times(wanted: i64, found: usize) -> Result<Value> {
        if wanted != found as i64 {
            return Err(Box::new(Failed(format!("Sleep: expected {wanted} sleeps, the application had {found}"))));
        }
        Ok(Null)
    }

    /// The first class of a thrown exception: the one the test named.
    fn thrown_class(thrown: &ServiceException) -> Option<String> {
        array_items(thrown.classes.clone()).first().and_then(|(_, class)| string(class).ok())
    }

    /// What a mutex holds, also when another case failed with it.
    fn locked<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// What the closures of Http::fake() could not answer, by the thread of their case: the
    /// application's client got a 500, and the case fails with this.
    static HANDLER_ERRORS: std::sync::Mutex<Vec<(std::thread::ThreadId, String)>> = std::sync::Mutex::new(Vec::new());

    /// Fails the case of a thread for what its PHP could not answer the application.
    #[cfg(rust_data)]
    pub(crate) fn failed_answer(case: std::thread::ThreadId, why: &str) {
        locked(&HANDLER_ERRORS).push((case, why.to_owned()));
    }

    /// Keeps what a listener or a double of the test threw into the application, which has an error with its message only.
    pub(crate) fn remember_thrown(thrown: &ServiceException) {
        STATE.with_borrow_mut(|state| state.thrown.push((thrown.classes.clone(), thrown.message.clone(), thrown.exception.clone())));
    }

    /// Why a function of the test failed, for the thread of the application that asked: what it threw is its message after
    /// a zero byte, which no reason starts with.
    #[cfg(rust_data)]
    fn told_of(error: Box<dyn std::error::Error>) -> String {
        match error.downcast_ref::<ServiceException>() {
            Some(thrown) => {
                remember_thrown(thrown);
                format!("\0{}", string(&thrown.message).unwrap_or_default())
            }
            None => error.to_string(),
        }
    }

    /// The error that the application gets for it: what the function threw. Any other reason fails the case too.
    #[cfg(rust_data)]
    fn refusal(home: &asks::Home, why: String) -> laravel::Error {
        match why.strip_prefix('\0') {
            Some(message) => laravel::Error::msg(message.to_owned()),
            None => {
                home.fail(&why);
                laravel::Error::msg(why)
            }
        }
    }

    /// The classes of the exception that the test threw into the application with this message.
    #[cfg(rust_data)]
    pub fn classes_thrown(message: &str) -> Option<Value> {
        STATE.with_borrow(|state| state.thrown.iter().rev().find(|(_, own, _)| *own == text(message)).map(|(classes, ..)| classes.clone()))
    }

    /// What the test threw into the application, when that is the error that comes out of it.
    #[cfg(rust_data)]
    pub fn thrown_by_the_test(error: &str) -> Option<Box<dyn std::error::Error>> {
        STATE.with_borrow(|state| {
            let (classes, message, exception) = state.thrown.iter().rev().find(|(_, message, _)| matches!(message, Text(message) if !message.is_empty() && error.contains(&*String::from_utf8_lossy(message))))?;
            Some(Box::new(ServiceException { binding: None, code: None, classes: classes.clone(), message: message.clone(), exception: exception.clone() }) as Box<dyn std::error::Error>)
        })
    }

    /// A connection that fails when a request comes, with what the test says of it.
    fn failing(reason: Option<Vec<u8>>, failures: ConnectionFailures) -> laravel::http::client::FakeHandler {
        laravel::http::client::FakeHandler::from(move |_: &laravel::http::client::Request| -> laravel::http::client::FakeHandler {
            locked(&failures).push(reason.clone());
            laravel::http::client::failed_connection()
        })
    }

    /// A value of Http::fake([...]) as laravel-rust's fake handler: Http::response(), a status, a
    /// body or an array that answers as JSON.
    fn http_handler(handler: &Value) -> Result<laravel::http::client::FakeHandler> {
        use laravel::http::client::response;
        let fake = match handler {
            Array(items) if items.first().is_some_and(|(key, _)| *key == text("__http_response")) => {
                let parts = array_items(items[0].1.clone());
                let (body, status, headers) = (&parts[0].1, &parts[1].1, &parts[2].1);
                let mut fake = response().status(int_of(status)? as u16);
                fake = match body {
                    Text(bytes) => fake.body(bytes.clone()),
                    Null => fake,
                    other => fake.header("content-type", "application/json").body(json_text(other)?),
                };
                for (name, value) in array_items(headers.clone()) {
                    let value = string(&value)?;
                    if !value.bytes().all(|byte| matches!(byte, b' '..=b'~' | b'\t')) {
                        return Err(format!("needs PHP (Http::response() with a header {} that laravel-rust doesn't take)", string(&name)?).into());
                    }
                    fake = fake.header(&string(&name)?, &value);
                }
                fake.into()
            }
            Int(status) => (*status as u16).into(),
            // A closure answers each request; it runs on the case's thread, where its PHP is.
            Callback(id) => {
                let id = *id;
                let case = std::thread::current().id();
                #[cfg(rust_data)]
                let asked = asks::sender();
                laravel::http::client::FakeHandler::from(move |request: &laravel::http::client::Request| -> laravel::http::client::FakeHandler {
                    let fail = |why: String| {
                        locked(&HANDLER_ERRORS).push((case, why));
                        laravel::http::client::FakeHandler::from(500)
                    };
                    #[cfg(rust_data)]
                    if std::thread::current().id() != case {
                        return asks::ask(&asked, id, request).unwrap_or_else(fail);
                    }
                    #[cfg(not(rust_data))]
                    if std::thread::current().id() != case {
                        return fail("needs PHP (Http::fake() with a closure: the application sent the request off the case's thread)".into());
                    }
                    closure_answer(id, request).unwrap_or_else(fail)
                })
            }
            Text(bytes) => response().body(bytes.clone()).into(),
            // Http::failedConnection().
            #[cfg(rust_data)]
            Object(_) if facades::failed_reason(handler).is_some() => failing(facades::failed_reason(handler).flatten(), connection_failures()),
            #[cfg(rust_data)]
            Object(_) if steps::next_answer(handler).is_some() => {
                let next = steps::next_answer(handler).ok_or("a sequence")?;
                laravel::http::client::FakeHandler::from(move |_: &laravel::http::client::Request| next())
            }
            Array(_) => response().header("content-type", "application/json").body(json_text(handler)?).into(),
            other => return Err(format!("needs PHP (Http::fake() with {})", shown(other)).into()),
        };
        Ok(fake)
    }

    /// What a closure of Http::fake() answers a request, or why it can't.
    fn closure_answer(id: usize, request: &laravel::http::client::Request) -> std::result::Result<laravel::http::client::FakeHandler, String> {
        // A closure of the test in Rust throws by unwinding, which would end the case and not the request.
        let answer = std::panic::AssertUnwindSafe(|| invoke(&Callback(id), vec![http_request_value(request)]).and_then(|answer| http_handler(&answer)));
        let answer = std::panic::catch_unwind(answer).unwrap_or_else(|payload| match raised(payload) {
            Ok(error) => Err(error),
            Err(panic) => std::panic::resume_unwind(panic),
        });
        match answer {
            Ok(handler) => Ok(handler),
            Err(error) => match error.downcast_ref::<ServiceException>() {
                Some(thrown) if thrown_class(thrown).is_some_and(|class| short(&class) == "ConnectionException") => {
                    let reason = if let Text(message) = &thrown.message { Some(message.clone()) } else { None };
                    locked(&connection_failures()).push(reason);
                    Ok(laravel::http::client::failed_connection())
                }
                _ => Err(error.to_string()),
            },
        }
    }

    /// The closures of Http::fake() read what the test has, which is of the case's thread, and the page's requests are
    /// answered on others: they ask, and the case answers while it waits for the page.
    #[cfg(rust_data)]
    pub mod asks {
        use super::*;
        use laravel::http::client::{FakeHandler, Request};
        use laravel_core::db::callbacks::{self, Frame};
        use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

        type Answer = std::result::Result<FakeHandler, String>;
        type Work = Box<dyn FnOnce() + Send>;
        pub type Case = UnboundedSender<Work>;
        type Channel = (Case, UnboundedReceiver<Work>);

        thread_local! {
            static CHANNEL: RefCell<Option<Channel>> = const { RefCell::new(None) };
            /// The transaction that the application has open while it waits for what the case does.
            static LENT: RefCell<Option<std::sync::Arc<Frame>>> = const { RefCell::new(None) };
        }

        pub fn sender() -> Option<Case> {
            CHANNEL.with_borrow(|channel| channel.as_ref().map(|(sender, _)| sender.clone()))
        }

        pub fn ask(case: &Option<Case>, closure: usize, request: &Request) -> Answer {
            let request = request.clone();
            on_case(case, "Http::fake() with a closure", move || closure_answer(closure, &request))
        }

        /// What `work` gives on the thread of the case, which does it when it next waits.
        pub fn on_case<T: Send + 'static>(
            case: &Option<Case>,
            what: &str,
            work: impl FnOnce() -> std::result::Result<T, String> + Send + 'static,
        ) -> std::result::Result<T, String> {
            let (answer, answered) = std::sync::mpsc::channel();
            let open = callbacks::current();
            let work: Work = Box::new(move || {
                let before = LENT.replace(open);
                let done = work();
                LENT.set(before);
                let _ = answer.send(done);
            });
            if !case.as_ref().is_some_and(|case| case.send(work).is_ok()) {
                return Err(format!("needs PHP ({what}: the application asked after the case)"));
            }
            tokio::task::block_in_place(|| answered.recv_timeout(std::time::Duration::from_secs(20)))
                .unwrap_or_else(|_| Err(format!("needs PHP ({what}: the case was busy when the application asked)")))
        }

        /// The thread of a case, for what the application calls from whatever thread it runs on.
        #[derive(Clone)]
        pub struct Home {
            thread: std::thread::ThreadId,
            case: Option<Case>,
        }

        impl Home {
            pub fn here() -> Self {
                Self { thread: std::thread::current().id(), case: sender() }
            }

            /// What `work` gives on that thread, which may be this one.
            pub fn run<T: Send + 'static>(
                &self,
                what: &str,
                work: impl FnOnce() -> std::result::Result<T, String> + Send + 'static,
            ) -> std::result::Result<T, String> {
                if std::thread::current().id() == self.thread { work() } else { on_case(&self.case, what, work) }
            }

            /// Fails the case for what its PHP could not answer.
            pub fn fail(&self, why: &str) {
                failed_answer(self.thread, why);
            }
        }

        /// Answers those that wait, and says when there may be others.
        fn answer(context: &mut std::task::Context) {
            loop {
                let next = CHANNEL.with_borrow_mut(|channel| channel.as_mut().map(|(_, asks)| asks.poll_recv(context)));
                let Some(std::task::Poll::Ready(Some(work))) = next else { return };
                data::objects::aside(work);
            }
        }

        /// The queries of what the application asked for are part of its transaction, as in PHP, which has one
        /// connection: they would wait for it forever.
        pub async fn joined<F: Future>(work: F) -> F::Output {
            match LENT.with_borrow(Clone::clone) {
                Some(open) => callbacks::scope(open, work).await,
                None => work.await,
            }
        }

        /// A case that is no future: what the application asks is answered while a step waits.
        pub fn open() {
            CHANNEL.set(Some(unbounded_channel()));
        }

        pub async fn meanwhile<T>(work: impl Future<Output = T>) -> T {
            let mut work = std::pin::pin!(work);
            std::future::poll_fn(|context| {
                answer(context);
                work.as_mut().poll(context)
            })
            .await
        }

        /// Runs the case, and answers what the application asks whenever it waits.
        pub async fn answering<T>(case: impl Future<Output = T>) -> T {
            CHANNEL.set(Some(unbounded_channel()));
            let mut case = std::pin::pin!(case);
            let result = std::future::poll_fn(|context| {
                answer(context);
                case.as_mut().poll(context)
            })
            .await;
            CHANNEL.set(None);
            result
        }

        /// Waits for what another thread does, which may ask.
        pub fn aside<T: Send>(work: impl FnOnce() -> T + Send) -> T {
            std::thread::scope(|scope| {
                let work = scope.spawn(work);
                while !work.is_finished() {
                    answer(&mut std::task::Context::from_waker(std::task::Waker::noop()));
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                work.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
        }
    }

    /// For the helpers of a project, as `Converter::instance`.
    #[cfg(rust_data)]
    pub use doubles::Double;

    /// What stands before the application of a case: who `actingAs()` signed in, the routes of the test, and what it
    /// answered.
    #[cfg(rust_data)]
    pub mod front {
        #[cfg(not(php_application))]
        use super::locked;
        use std::sync::atomic::AtomicBool;
        use std::sync::{Arc, Mutex};
        use laravel_core::db::callbacks::{self, Frame};

        pub type SignIn = Arc<dyn Fn(&mut laravel::axum::http::Extensions) + Send + Sync>;
        /// Who `actingAs()` signed in, until the page signs out or signs somebody else in.
        pub type Signed = Arc<Mutex<Option<SignIn>>>;
        /// Method, path with its query, status.
        pub type Requests = Arc<Mutex<Vec<(String, String, i64)>>>;
        /// The transaction that the test has open while it sends a request.
        pub type Open = Arc<Mutex<Option<Arc<Frame>>>>;

        thread_local! {
            static OPEN: Open = Open::default();
        }

        pub fn open() -> Open {
            OPEN.with(Clone::clone)
        }

        /// Sends a request of the test, which has a place for the transaction that is open then.
        #[cfg(not(php_application))]
        pub async fn inside<F: std::future::Future>(request: F) -> F::Output {
            let open = open();
            *locked(&open) = callbacks::current();
            let response = request.await;
            *locked(&open) = None;
            response
        }

        pub struct Front {
            pub signed: Signed,
            /// Whether the application lacks a value that config([...]) set, and whether a request found it so.
            pub stale: Arc<(AtomicBool, AtomicBool)>,
            pub handled: Requests,
            /// The language of the last request.
            pub locale: Arc<Mutex<Option<String>>>,
            pub routes: super::routes::Routes,
            pub open: Open,
        }

        #[cfg(not(php_application))]
        impl laravel::http::Middleware for Front {
            async fn handle(&self, request: laravel::http::Request, next: laravel::http::Next) -> laravel::Result<laravel::http::Response> {
                // What the application does is in the transaction of the test, as in PHP: it would wait for it forever.
                let open = locked(&self.open).clone();
                match open {
                    Some(open) => callbacks::scope(open, self.answer(request, next)).await,
                    None => self.answer(request, next).await,
                }
            }
        }

        #[cfg(not(php_application))]
        impl Front {
            async fn answer(&self, mut request: laravel::http::Request, next: laravel::http::Next) -> laravel::Result<laravel::http::Response> {
                use std::sync::atomic::Ordering;
                // The case starts again: whatever this one answers is of another configuration.
                if self.stale.0.load(Ordering::SeqCst) {
                    self.stale.1.store(true, Ordering::SeqCst);
                    return Err(laravel::Error::msg("the test set a configuration that this application was not created with"));
                }
                let (method, target) = (request.method().to_string(), request.uri().path_and_query().map_or_else(|| "/".to_owned(), ToString::to_string));
                let path = request.uri().path().to_owned();
                let route = super::routes::locked(&self.routes).iter().rev().find_map(|route| Some((route.clone(), route.parameters(&method, &path)?)));
                if let Some((route, parameters)) = route {
                    let host = request.headers().get("host").and_then(|host| host.to_str().ok()).unwrap_or_default().to_owned();
                    let (status, headers, body) =
                        route.answer(super::routes::Asked { method: method.clone(), target: target.clone(), host, parameters }).map_err(laravel::Error::msg)?;
                    let mut answer = laravel::axum::http::Response::builder().status(status);
                    for (name, value) in headers {
                        answer = answer.header(name, value);
                    }
                    locked(&self.handled).push((method, target, i64::from(status)));
                    return Ok(laravel::http::Response::new(answer.body(laravel::axum::body::Body::from(body))?));
                }
                let signed = locked(&self.signed).clone();
                if let Some(sign_in) = signed {
                    sign_in(request.extensions_mut());
                }
                let response = next.run(request).await;
                // The language of APP_LOCALE is nobody's choice: the application may keep the one that it answers in elsewhere.
                *locked(&self.locale) = Some(laravel::lang::locale()).filter(|language| *language != laravel::config().app.locale);
                locked(&self.handled).push((method, target, i64::from(response.status().as_u16())));
                Ok(response)
            }
        }
    }

    /// Whether a route of laravel-rust takes a path: `/posts/{id}`, `/post-{id}`, `/files/{*path}`, `/{page?}`. A
    /// fallback takes those that no route does.
    pub fn takes(pattern: &str, path: &str) -> bool {
        let mut given = path.trim_matches('/').split('/').filter(|segment| !segment.is_empty());
        for segment in pattern.trim_matches('/').split('/').filter(|segment| !segment.is_empty()) {
            let literal = segment.replace("{{", "\u{1}").replace("}}", "\u{2}");
            let (text, name) = literal.split_once('{').map_or((literal.as_str(), None), |(text, name)| (text, Some(name)));
            let (name, end) = name.map_or((None, ""), |name| name.split_once('}').map_or((Some(name), ""), |(name, end)| (Some(name), end)));
            let [text, end] = [text, end].map(|part| part.replace('\u{1}', "{").replace('\u{2}', "}"));
            match (name, given.next()) {
                (Some("fallback"), _) => return false,
                (Some(name), None) => return name.ends_with('?'),
                (Some(name), Some(value)) if name.starts_with('*') => return value.starts_with(&text),
                (Some(_), Some(value)) if value.len() > text.len() + end.len() && value.starts_with(&text) && value.ends_with(&end) => {}
                (None, Some(value)) if value == text => {}
                _ => return false,
            }
        }
        given.next().is_none()
    }

    /// `Route::get('/host', fn (Request $request) => ...)` of a test: the application under test has the route, and the
    /// closure answers on the case's thread.
    #[cfg(rust_data)]
    pub mod routes {
        use super::*;
        use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

        #[derive(Clone)]
        pub struct Route {
            pub method: String,
            pub uri: String,
            pub wheres: Vec<(String, String)>,
            closure: usize,
            case: Option<asks::Case>,
            /// What its address is, with the names of its parameters: read once, by the first request that it is asked about.
            address: Arc<std::sync::OnceLock<Option<(regex::Regex, Vec<String>)>>>,
        }

        pub type Routes = Arc<Mutex<Vec<Route>>>;
        /// Status, headers and body.
        pub type Answer = (u16, Vec<(String, String)>, Vec<u8>);

        /// A request to one of them, with the parameters of its address.
        pub struct Asked {
            pub method: String,
            pub target: String,
            pub host: String,
            pub parameters: Vec<(String, String)>,
        }

        pub const ROUTE: &str = "Illuminate\\Routing\\Route";
        pub const FACTORY: &str = "Illuminate\\Routing\\ResponseFactory";
        pub const ANSWER: &str = "Symfony\\Component\\HttpFoundation\\Response";

        thread_local! {
            static ROUTES: Routes = Arc::default();
        }

        pub fn all() -> Routes {
            ROUTES.with(Clone::clone)
        }

        pub fn locked(routes: &Routes) -> MutexGuard<'_, Vec<Route>> {
            routes.lock().unwrap_or_else(PoisonError::into_inner)
        }

        pub fn add(method: &str, uri: &Value, closure: usize) -> Result<Value> {
            let uri = string(uri)?.trim_matches('/').to_owned();
            if uri.contains("?}") {
                return Err("needs PHP (a route of the test with an optional parameter)".into());
            }
            let routes = all();
            let index = {
                let mut routes = locked(&routes);
                routes.push(Route { method: method.to_uppercase(), uri, wheres: Vec::new(), closure, case: asks::sender(), address: Arc::default() });
                routes.len() - 1
            };
            crate::browser_data::routed()?;
            Ok(object(ROUTE, vec![("index".into(), Int(index as i64))]))
        }

        pub fn method(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
            let Some((_, Int(index))) = properties.first() else { return Err("a route of the test".into()) };
            let wheres: Vec<(String, String)> = match (name, args) {
                ("where", [Array(all)]) => all.iter().map(|(name, pattern)| Ok((string(name)?, string(pattern)?))).collect::<Result<_>>()?,
                ("where", [name, pattern]) => vec![(string(name)?, string(pattern)?)],
                // Nothing here asks for a route by its name, and none has middleware to leave out.
                ("name", [_]) | ("withoutMiddleware", _) => Vec::new(),
                _ => return Err(format!("needs PHP (->{name}() of a route of the test)").into()),
            };
            if let Some(route) = locked(&all()).get_mut(*index as usize) {
                route.wheres.extend(wheres);
                route.address = Arc::default();
            }
            crate::browser_data::routed()?;
            Ok(target.clone())
        }

        /// The path of an address, with or without its host.
        pub fn path_of(uri: &str) -> String {
            let uri = uri.split(['?', '#']).next().unwrap_or_default();
            let path = uri.split_once("://").map_or(uri, |(_, rest)| rest.split_once('/').map_or("", |(_, path)| path));
            format!("/{}", url_decode(path).trim_matches('/'))
        }

        /// Whether the application in PHP has a route for a request and the one in Rust, with these, has none. The
        /// hosts are left out: a route of another host is still one that both have.
        #[cfg(not(php_application))]
        pub fn lacks<'a>(method: &str, uri: &str, mut own: impl Iterator<Item = (&'a [String], &'a str)>) -> bool {
            let path = path_of(uri);
            PATHS.iter().any(|(methods, pattern, _)| methods.contains(&method) && pattern.as_ref().is_some_and(|pattern| pattern.is_match(&path)))
                && !own.any(|(methods, pattern)| methods.iter().any(|known| known == method || known == "ANY") && takes(pattern, &path))
        }

        /// The routes of the application in PHP, in their order: methods, path and form requests. A path may be of a
        /// pattern that Rust doesn't have.
        #[cfg(not(php_application))]
        static PATHS: std::sync::LazyLock<Vec<(Vec<&str>, Option<regex::Regex>, &[&str])>> = std::sync::LazyLock::new(|| {
            crate::app_facts::PATHS.iter().map(|(methods, path, forms)| (methods.split('|').collect(), regex::Regex::new(path).ok(), *forms)).collect()
        });

        /// The form requests of the route that Laravel takes for a request, which is the first one; None when it can't be told.
        #[cfg(not(php_application))]
        pub fn forms(method: &str, uri: &str) -> Option<&'static [&'static str]> {
            let path = path_of(uri);
            let found = PATHS.iter().find(|(methods, pattern, _)| methods.contains(&method) && pattern.as_ref().is_none_or(|pattern| pattern.is_match(&path)));
            match found {
                None => Some(&[]),
                Some((_, pattern, forms)) => (pattern.is_some() && !forms.contains(&"//")).then_some(*forms),
            }
        }

        impl Route {
            /// The parameters of the address when it is of this route.
            pub fn parameters(&self, method: &str, path: &str) -> Option<Vec<(String, String)>> {
                if self.method != method && !(self.method == "GET" && method == "HEAD") {
                    return None;
                }
                let (address, names) = self.address.get_or_init(|| self.compiled()).as_ref()?;
                let path = url_decode(path);
                let found = address.captures(path.trim_matches('/'))?;
                let given = names.iter().enumerate().map(|(index, name)| (name.clone(), found.get(index + 1).map_or_else(String::new, |part| part.as_str().to_owned())));
                Some(given.collect())
            }

            fn compiled(&self) -> Option<(regex::Regex, Vec<String>)> {
                let mut pattern = "^".to_owned();
                let mut names = Vec::new();
                let mut rest = self.uri.as_str();
                while let Some((before, after)) = rest.split_once('{') {
                    let (name, after) = after.split_once('}')?;
                    let wanted = self.wheres.iter().find(|(of, _)| of == name).map_or("[^/]+", |(_, wanted)| wanted);
                    pattern.push_str(&format!("{}({wanted})", regex::escape(before)));
                    names.push(name.to_owned());
                    rest = after;
                }
                pattern.push_str(&format!("{}$", regex::escape(rest)));
                Some((regex::Regex::new(&pattern).ok()?, names))
            }

            /// Off the thread of the case: what its closure answers.
            pub fn answer(&self, asked: Asked) -> std::result::Result<Answer, String> {
                let closure = self.closure;
                asks::on_case(&self.case, "a route of the test", move || {
                    answer(closure, asked).map_err(|error| {
                        let error = error.to_string();
                        failed_answer(std::thread::current().id(), &error);
                        error
                    })
                })
            }
        }

        fn answer(closure: usize, asked: Asked) -> Result<Answer> {
            let (path, query) = asked.target.split_once('?').unwrap_or((&asked.target, ""));
            let path = url_decode(path).trim_matches('/').to_owned();
            let request = object(HANDLED, vec![
                ("method".into(), text(&asked.method)),
                ("path".into(), text(if path.is_empty() { "/" } else { &path })),
                ("query".into(), parse_query(query)),
                ("host".into(), text(&asked.host)),
            ]);
            let params = closure
                .checked_sub(CLOSURES)
                .and_then(|index| STATE.with_borrow(|state| state.closures.get(index).map(|closure| closure.params.iter().map(|param| (param.name.clone(), param.kind.clone())).collect::<Vec<_>>())))
                .ok_or("a closure of another case")?;
            let mut left = asked.parameters;
            let mut args = Vec::new();
            for (name, kind) in params {
                if short(&kind) == "Request" {
                    args.push(request.clone());
                } else if let Some(at) = left.iter().position(|(given, _)| *given == name).or((!left.is_empty()).then_some(0)) {
                    args.push(text(&left.remove(at).1));
                } else {
                    return Err(format!("needs PHP (${name} of a route of the test)").into());
                }
            }
            whole(invoke(&Callback(closure), args)?)
        }

        fn whole(answer: Value) -> Result<Answer> {
            if let Some((class, properties)) = plain_object(&answer) {
                if class != ANSWER {
                    return Err(format!("needs PHP (a route of the test that answers a {class})").into());
                }
                let part = |name: &str| steps::property(&properties, name).clone();
                let (_, mut headers, body) = whole(part("body"))?;
                for (name, value) in array_items(part("headers")) {
                    let name = string(&name)?;
                    headers.retain(|(other, _)| !other.eq_ignore_ascii_case(&name));
                    headers.push((name, string(&value)?));
                }
                let Int(status) = part("status") else { return Err("a status".into()) };
                return Ok((status as u16, headers, body));
            }
            Ok(match answer {
                Array(_) => {
                    let json = json_text(&answer)?;
                    (200, vec![("Content-Type".into(), "application/json".into())], json.into_bytes())
                }
                Null => (200, vec![("Content-Type".into(), "text/html; charset=UTF-8".into())], Vec::new()),
                other => (200, vec![("Content-Type".into(), "text/html; charset=UTF-8".into())], bytes_of(&other)?),
            })
        }

        /// `TestResponse::fromBaseResponse($response)`: what a request that got this answer gives to the test.
        pub fn tested(answer: Value) -> Result<Value> {
            let (status, headers, body) = whole(answer)?;
            let headers = headers.into_iter().map(|(name, value)| (text(&name.to_ascii_lowercase()), text(&value))).collect();
            remembered(i64::from(status), headers, body)
        }

        /// `response($body, $status, $headers)`, and the methods of `response()`.
        pub fn response(name: &str, args: &[Value]) -> Result<Value> {
            let made = |body: Value, status: Option<&Value>, headers: Option<&Value>| {
                object(ANSWER, vec![("status".into(), status.cloned().unwrap_or(Int(200))), ("headers".into(), headers.cloned().unwrap_or(list![])), ("body".into(), body)])
            };
            Ok(match (name, args) {
                ("make", [body, rest @ ..]) if rest.len() <= 2 => made(body.clone(), rest.first(), rest.get(1)),
                ("json", [body, rest @ ..]) if rest.len() <= 2 => {
                    let json = json_text(body)?;
                    let mut headers = vec![(text("Content-Type"), text("application/json"))];
                    headers.extend(rest.get(1).cloned().map(array_items).unwrap_or_default());
                    made(text(&json), rest.first(), Some(&Array(headers)))
                }
                ("noContent", []) => made(Null, Some(&Int(204)), None),
                ("file", [path, rest @ ..]) if rest.len() <= 1 => {
                    let path = string(path)?;
                    let mut headers = vec![(text("Content-Type"), text(mime_type(&path).ok_or_else(|| format!("needs PHP (the type of {path:?}, whose name doesn't tell it)"))?))];
                    headers.extend(rest.first().cloned().map(array_items).unwrap_or_default());
                    made(Text(std::fs::read(&path).map_err(|error| format!("{path}: {error}"))?), None, Some(&Array(headers)))
                }
                _ => return Err(format!("needs PHP (response()->{name}())").into()),
            })
        }
    }

    /// The type that a disk says of a file. PHP looks in its content for what libmagic knows, and at its name only when
    /// it finds nothing: any text may begin as something that libmagic knows, so only these contents have an answer here.
    #[cfg(rust_data)]
    fn stored_type(path: &str, content: &[u8]) -> Result<&'static str> {
        /// What libmagic was asked about, whole, and takes for a text like any other.
        const TEXTS: [&[u8]; 24] = [
            b"hello", b"Hello", b"hello world", b"Hello World", b"Hello, world!", b"content", b"Content", b"contents", b"Contents", b"test", b"Test", b"test content",
            b"file content", b"file contents", b"text", b"data", b"foo", b"bar", b"baz", b"fake", b"fake content", b"dummy", b"original", b"image",
        ];
        if !steps::is_filling(content) && !TEXTS.contains(&content) {
            let is_list = matches!(content.trim_ascii_start(), [b'[' | b'{', ..]);
            return Ok(match content {
                _ if is_list && parse_json(content).is_some() => "application/json",
                [b'%', b'P', b'D', b'F', b'-', version, ..] if version.is_ascii_digit() => "application/pdf",
                [0xff, 0xd8, 0xff, _, ..] => "image/jpeg",
                [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => "image/gif",
                // One with acTL moves, which is another type.
                [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', _, _, _, _, b'I', b'H', b'D', b'R', rest @ ..] if !rest.windows(4).any(|part| part == b"acTL") => "image/png",
                _ => return Err(format!("needs PHP (the type that PHP reads in the content of {path})").into()),
            });
        }
        match path.rsplit('.').next().unwrap_or_default().to_ascii_lowercase().as_str() {
            "js" => Ok("application/javascript"),
            "xml" => Ok("application/xml"),
            _ => mime_type(path).ok_or_else(|| format!("needs PHP (the type of {path:?}, whose name doesn't tell it)").into()),
        }
    }

    /// The type of a file by its name, when it is one of these.
    #[cfg(rust_data)]
    fn mime_type(path: &str) -> Option<&'static str> {
        Some(match path.rsplit('.').next().unwrap_or_default().to_ascii_lowercase().as_str() {
            "pdf" => "application/pdf",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            "txt" | "log" => "text/plain",
            "md" => "text/markdown",
            "csv" => "text/csv",
            "html" | "htm" => "text/html",
            "css" => "text/css",
            "js" | "mjs" => "text/javascript",
            "json" => "application/json",
            "xml" => "text/xml",
            "zip" => "application/zip",
            "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            _ => return None,
        })
    }

    const FORM: &str = "application/x-www-form-urlencoded";

    /// `$request['key']` in the Rust of a callback. None for what isn't a request of the HTTP client.
    pub fn http_request_entry(request: &Value, key: &Value) -> Option<Result<Value>> {
        let Array(items) = request else { return None };
        let [(kind, Array(parts))] = items.as_slice() else { return None };
        if *kind != text("__http_request") {
            return None;
        }
        let parts: Vec<Value> = parts.iter().map(|(_, part)| part.clone()).collect();
        Some(http_request_data(&parts).and_then(|data| data.get(key)))
    }

    /// Whether the values of a request went as text, in its address or in a form, where a number has no type.
    fn is_untyped_request(request: &Value) -> bool {
        let Array(items) = request else { return false };
        let [(kind, Array(parts))] = items.as_slice() else { return false };
        let Some((_, headers)) = parts.get(3).filter(|_| *kind == text("__http_request")) else { return false };
        !array_items(headers.clone()).iter().any(|(name, kind)| {
            string(name).is_ok_and(|name| name.eq_ignore_ascii_case("content-type")) && string(kind).is_ok_and(|kind| kind.contains("json"))
        })
    }

    /// What the application sent, as `$request->data()` and `$request['key']` read it: the fields of a form, those of a
    /// JSON body and, of a GET request, its query.
    fn http_request_data(request: &[Value]) -> Result<Value> {
        let [method, url, body, headers] = request else { return Err("a request".into()) };
        let kind = array_items(headers.clone()).into_iter().find(|(key, _)| string(key).is_ok_and(|key| key.eq_ignore_ascii_case("content-type")));
        let kind = kind.map(|(_, kind)| string(&kind)).transpose()?.unwrap_or_default();
        let bytes = body.clone().concat_bytes()?;
        Ok(if kind == FORM {
            parse_query(&String::from_utf8_lossy(&bytes))
        } else if kind.contains("json") {
            parse_json(&bytes).unwrap_or(list![])
        } else if kind.contains("multipart") {
            return Err("needs PHP (the parts of a multipart request)".into());
        } else if bytes.is_empty() && *method == text("GET") {
            let url = string(url)?;
            url.split_once('?').map_or_else(|| list![], |(_, query)| parse_query(query.split('#').next().unwrap_or_default()))
        } else {
            list![]
        })
    }

    /// The methods of a request that Http::assertSent(fn ($request) => ...) reads.
    fn http_request_method(request: &[Value], name: &str, args: &[Value]) -> Result<Value> {
        let [method, url, body, headers] = request else { return Err("a request".into()) };
        let header = |wanted: &str| {
            array_items(headers.clone()).into_iter().find(|(key, _)| string(key).is_ok_and(|key| key.eq_ignore_ascii_case(wanted))).map(|(_, value)| value)
        };
        Ok(match (name, args) {
            ("url", []) => url.clone(),
            ("getUri", []) => object(URI, vec![("address".into(), url.clone())]),
            ("method" | "getMethod", []) => method.clone(),
            ("body" | "getBody", []) => body.clone(),
            ("getHeaderLine", [wanted]) => header(&string(wanted)?).unwrap_or_else(|| text("")),
            ("data", []) => http_request_data(request)?,
            ("json", []) => parse_json(&body.clone().concat_bytes()?).unwrap_or(Null),
            ("isForm", []) => Bool(header("content-type").and_then(|kind| string(&kind).ok()).is_some_and(|kind| kind == FORM)),
            ("isJson", []) => Bool(header("content-type").and_then(|kind| string(&kind).ok()).is_some_and(|kind| kind.contains("json"))),
            ("isMultipart", []) => Bool(header("content-type").and_then(|kind| string(&kind).ok()).is_some_and(|kind| kind.contains("multipart"))),
            ("header" | "getHeader", [wanted]) => match header(&string(wanted)?) {
                Some(value) => list![value],
                None => list![],
            },
            ("hasHeader", [wanted]) => Bool(header(&string(wanted)?).is_some()),
            ("hasHeader", [wanted, value]) => Bool(header(&string(wanted)?).is_some_and(|found| found == *value)),
            _ => return Err(format!("->{name}() of a request").into()),
        })
    }

    /// A disk of the test alone, `Storage::fake('media')`, which PHP makes and laravel-rust only fakes when its
    /// configuration has it: the application is created with one of that name.
    const FAKE_DISK: &str = "laravel-test.fake-disk.";

    /// A disk that the test fakes once the application has used one, when laravel-rust fakes no more: the case runs again
    /// with it faked from its start, and the step only empties it.
    #[cfg(all(rust_data, not(php_application)))]
    const EARLY_DISK: &str = "laravel-test.disk-from-the-start.";

    /// Sets a PHP configuration key in the Rust configuration: the `configure` function of the
    /// project's [rust] helpers.
    pub type Configure = fn(&mut laravel::config::Config, &str, &Value) -> Result<()>;

    /// The `with_config` callback of a case's application: the values its config([...]) set.
    pub fn configure(config: &mut laravel::config::Config, overrides: &[(String, Value)], configure: Option<Configure>) {
        for (key, value) in overrides {
            #[cfg(rust_data)]
            if key == facades::RECORDS_EVENTS || environment::is_setting(key) || doubles::queue::configure(config, key) {
                continue;
            }
            #[cfg(all(rust_data, not(php_application)))]
            if key == connections::SHARED || key.starts_with(EARLY_DISK) || doubled_disks::is_setting(key) || disks::configure(config, key, value) {
                continue;
            }
            if let Some(disk) = key.strip_prefix(FAKE_DISK) {
                config.filesystems.add_disk(disk, laravel::config::filesystems::LocalDisk::new(format!("storage/framework/testing/disks/{disk}")));
                continue;
            }
            let result = match configure {
                Some(configure) => configure(config, key, value),
                None => Err(format!("needs PHP (config('{key}') needs a `configure` function in the [rust] helpers)").into()),
            };
            #[cfg(rust_data)]
            let result = result.or_else(|error| if settings::of_any_project(config, key, value)? { Ok(()) } else { Err(error) });
            if let Err(error) = result {
                CONFIG_ERROR.with_borrow_mut(|first| {
                    first.get_or_insert_with(|| error.to_string());
                });
                break;
            }
        }
        #[cfg(all(rust_data, not(php_application)))]
        if let Err(error) = doubled_disks::configure(config, overrides) {
            CONFIG_ERROR.with_borrow_mut(|first| {
                first.get_or_insert(error.to_string());
            });
        }
        #[cfg(rust_data)]
        facades::record_events(config, overrides);
        #[cfg(rust_data)]
        if let Some(reason) = facades::unfinished_broadcaster(config) {
            CONFIG_ERROR.with_borrow_mut(|first| {
                first.get_or_insert(reason);
            });
        }
    }

    /// The settings that a case changes after a request. The application in Rust reads its configuration once, when it is
    /// created, so the case goes on in another application, which has the new ones and the services of the first: the
    /// connection with the rows of the case, the cache, the disks and the clock.
    #[cfg(rust_data)]
    pub mod settings {
        use super::*;
        use std::cell::Cell;

        thread_local! {
            /// What makes an application of the suite, when it can make another one.
            pub(super) static MAKES: Cell<Option<fn(&[(String, Value)]) -> laravel::Application>> = const { Cell::new(None) };
            static GOES_ON: Cell<bool> = const { Cell::new(false) };
            /// Whether the case is in an application that isn't the one it began in.
            static MOVED: Cell<bool> = const { Cell::new(false) };
            static INSIDE: Cell<bool> = const { Cell::new(false) };
            /// Whether the case goes to another application for every change, and never starts again for one.
            static ALWAYS: Cell<bool> = const { Cell::new(false) };
            /// What made the fake of the client, in order, and the requests that the applications before this one sent.
            pub(super) static HTTP_RULES: RefCell<Vec<HttpRule>> = const { RefCell::new(Vec::new()) };
            pub(super) static HTTP_BEFORE: RefCell<Vec<Exchange>> = const { RefCell::new(Vec::new()) };
        }

        type HttpRule = Box<dyn Fn(laravel::http::client::HttpFake) -> laravel::http::client::HttpFake>;

        pub(super) fn forget_http() {
            HTTP_RULES.with_borrow_mut(Vec::clear);
            HTTP_BEFORE.with_borrow_mut(Vec::clear);
        }

        /// `database.connections.pgsql.host`: where a connection that is open already would go. The case keeps the one that
        /// it has, as PHP does, so only what the application reads of its configuration changes.
        pub(super) fn is_of_open_connection(key: &str) -> bool {
            key.strip_prefix("database.connections.").and_then(|rest| rest.split_once('.')).is_some_and(|(_, field)| matches!(field, "host" | "port" | "url"))
        }

        /// What laravel-rust has a place for, in a project whose helpers have none. False: neither has it.
        pub(super) fn of_any_project(config: &mut laravel::config::Config, key: &str, value: &Value) -> Result<bool> {
            use laravel::config::{database::Source, queue::ConnectionConfig};
            if let Some(name) = key.strip_prefix("queue.connections.").filter(|name| !name.contains('.')) {
                // `after_commit` has no other place: laravel-rust always waits for the transaction.
                let is_sync = value.plain_entry(&text("driver")).is_some_and(|driver| *driver == text("sync"));
                if is_sync {
                    config.queue.add_connection(name, ConnectionConfig::Sync);
                }
                return Ok(is_sync);
            }
            if key == "queue.default" {
                let name = string(value)?;
                let has = config.queue.connections.contains_key(&name);
                if has {
                    config.queue.default = name;
                }
                return Ok(has);
            }
            let Some((name, field)) = key.strip_prefix("database.connections.").and_then(|rest| rest.split_once('.')) else { return Ok(false) };
            let Some(connection) = config.database.connections.get_mut(name) else { return Ok(false) };
            let given = string(value)?;
            // The applications of the tests get their connection from `DATABASE_URL`.
            let Source::Url(url) = &mut connection.source else { return Ok(false) };
            let moved = if field == "url" { Some(postgres(&given)) } else { moved(url, field, &given) };
            let is_known = moved.is_some();
            if let Some(moved) = moved {
                *url = moved;
            }
            Ok(is_known)
        }

        /// An address as laravel-rust reads it: Laravel also knows PostgreSQL by the name of its own driver.
        fn postgres(url: &str) -> String {
            url.strip_prefix("pgsql://").map_or_else(|| url.to_owned(), |rest| format!("postgres://{rest}"))
        }

        /// `postgres://user:secret@localhost:5432/app` at another host or port.
        fn moved(url: &str, field: &str, given: &str) -> Option<String> {
            let (scheme, rest) = url.split_once("://")?;
            let (place, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
            let (user, place) = place.rsplit_once('@').map_or((None, place), |(user, place)| (Some(user), place));
            let (host, port) = place.rsplit_once(':').filter(|(_, port)| port.chars().all(|digit| digit.is_ascii_digit())).map_or((place, None), |(host, port)| (host, Some(port)));
            let (host, port) = match field {
                "host" => (given, port),
                "port" => (host, Some(given)),
                _ => return None,
            };
            let user = user.map(|user| format!("{user}@")).unwrap_or_default();
            let port = port.map(|port| format!(":{port}")).unwrap_or_default();
            Some(format!("{scheme}://{user}{host}{port}{path}"))
        }

        /// laravel-rust refreshes the database only in the environment `testing`: an application of another one goes on with
        /// what the first left.
        pub(super) fn needs_another(key: &str) -> bool {
            key == "app.env" || is_of_open_connection(key)
        }

        /// Whether the case only lacks settings that no application starts with: those of its open connections, and another
        /// environment than `testing`.
        pub(super) fn only_moves(config: &[(String, Value)], wanted: &[(String, Value)]) -> bool {
            let mut lacks = wanted.iter().filter(|entry| !config.contains(entry)).peekable();
            lacks.peek().is_some() && lacks.all(|(key, _)| needs_another(key))
        }

        /// Whether the application made now goes on with a case, whose database is as the case left it.
        pub fn goes_on() -> bool {
            GOES_ON.get()
        }

        pub(super) fn always(on: bool) {
            ALWAYS.set(on);
        }

        pub(super) fn is_always() -> bool {
            ALWAYS.get()
        }

        /// Whether a change takes the case to another application, as it does once it is in one that isn't the first.
        pub(super) fn goes_on_from_here() -> bool {
            ALWAYS.get() || MOVED.get()
        }

        pub(super) fn begin() {
            MOVED.set(false);
            INSIDE.set(false);
            forget_http();
        }

        /// The fakes of the test in the application that the case is in now. What they recorded before stays.
        fn follow() {
            if let Some(had) = HTTP.with_borrow_mut(Option::take) {
                HTTP_BEFORE.with_borrow_mut(|before| before.extend(exchanges(&had)));
                let fake = HTTP_RULES.with_borrow(|rules| rules.iter().fold(here(laravel::http::client::fake), |fake, rule| rule(fake)));
                HTTP.set(Some(fake));
            }
            facades::follow_events();
            Fakes::follow();
            doubles::queue::follow();
            #[cfg(not(php_application))]
            processes::follow();
        }

        /// What the first application holds for the test and the second would not have.
        pub(super) fn held() -> Option<&'static str> {
            let fakes = FAKES.with_borrow(|fakes| !fakes.can_follow());
            [
                (SLEEPS.with_borrow(Option::is_some), "Sleep::fake()"),
                (fakes, "a fake of the mail, the notifications or the queue"),
                (doubles::count() > 0, "a double"),
            ]
            .into_iter()
            .find_map(|(holds, what)| holds.then_some(what))
        }

        /// Goes on with these settings.
        pub(super) fn change(settings: Vec<(String, Value)>) -> Result<()> {
            let changed: Vec<String> = STATE.with_borrow(|state| {
                let new = settings.iter().filter(|entry| !state.config.contains(entry));
                // A variable that goes back to what it was.
                let gone = state.config.iter().filter(|(key, _)| environment::is_setting(key) && !settings.iter().any(|(other, _)| other == key));
                new.chain(gone).map(|(key, _)| key.clone()).collect()
            });
            let Some(key) = changed.first() else { return Ok(()) };
            let refused = |why: &str| -> Box<dyn std::error::Error> { format!("needs PHP (config('{key}') changes after a request{why})").into() };
            let Some(makes) = MAKES.get() else { return Err(refused("")) };
            if changed.iter().any(|key| ["database.", "cache.", "filesystems.", "session."].iter().any(|kept| key.starts_with(kept)) && !is_of_open_connection(key)) {
                return Err(refused(", in what the case keeps"));
            }
            if let Some(what) = held() {
                return Err(refused(&format!(", with {what}")));
            }
            let first = app()?;
            GOES_ON.set(true);
            CONFIG_ERROR.with_borrow_mut(Option::take);
            let second = std::panic::catch_unwind(|| makes(&settings));
            GOES_ON.set(false);
            if let Some(error) = CONFIG_ERROR.with_borrow_mut(Option::take) {
                return Err(error.into());
            }
            let second = second.map_err(|_| refused(", and no application starts with it"))?;
            // The services that its start makes are replaced after it.
            super::wait(second.boot()).map_err(|error| refused(&format!(", and its application doesn't start: {error:#}")))?;
            hand_over(&first, &second);
            let now = laravel::now();
            std::thread::sleep(std::time::Duration::from_micros(50));
            if laravel::now() == now {
                second.travel_to(now.timestamp());
            }
            APP.with_borrow_mut(|current| *current = Some(second));
            MOVED.set(true);
            STATE.with_borrow_mut(|state| state.config = settings);
            follow();
            Ok(())
        }

        fn hand_over(first: &laravel::Application, second: &laravel::Application) {
            macro_rules! hand {
                ($($service:ty),*) => {
                    $(second.swap_as::<$service>(super::wait(first.resolve::<$service>()).into());)*
                };
            }
            hand!(laravel::db::DatabaseManager, laravel::cache::CacheManager, laravel::storage::StorageManager);
        }

        /// Does the work in the application just made, though the step that asks began in the one before.
        pub(super) fn within_the_new<T>(work: impl FnOnce() -> T) -> T {
            let inside = INSIDE.replace(false);
            let done = within(work);
            INSIDE.set(inside);
            done
        }

        /// Does the work in the application that the case is in now.
        pub(super) fn within<T>(work: impl FnOnce() -> T) -> T {
            let Some(app) = app().ok().filter(|_| MOVED.get() && !INSIDE.get()) else { return work() };
            struct Out;
            impl Drop for Out {
                fn drop(&mut self) {
                    INSIDE.set(false);
                }
            }
            INSIDE.set(true);
            let _out = Out;
            tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(app.scope(async || tokio::task::block_in_place(work))))
        }
    }

    /// Does something of laravel-rust itself, such as a fake, in the application that the case is in now.
    pub fn here<T>(work: impl FnOnce() -> T) -> T {
        #[cfg(rust_data)]
        return settings::within(work);
        #[cfg(not(rust_data))]
        work()
    }

    thread_local! {
        /// What the last [`Restart`] of the attempt asked for. In a listener that runs while the application answers, the
        /// application gets the error, and the case fails for what it made of it.
        static WANTED: RefCell<Option<Vec<(String, Value)>>> = const { RefCell::new(None) };
    }

    /// Run the case again with these configuration values.
    #[derive(Debug)]
    struct Restart(Vec<(String, Value)>);

    impl std::fmt::Display for Restart {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("the case changes the configuration")
        }
    }

    impl std::error::Error for Restart {}

    /// An assertion of the test that the application in Rust failed: a failure, not PHP to run.
    #[derive(Debug)]
    pub struct Failed(pub String);

    impl std::fmt::Display for Failed {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.0)
        }
    }

    impl std::error::Error for Failed {}

    /// Wait for a future of the application, inside its case.
    pub fn wait<F: Future>(future: F) -> F::Output {
        // What runs while the test has a transaction open on another connection is in it.
        #[cfg(all(rust_data, not(php_application)))]
        if let Some(transaction) = open(|open| open.as_mut().and_then(|(_, transaction)| transaction.take())) {
            let mut done = None;
            connections::inside(transaction, Box::pin(async { done = Some(future.await) }));
            return done.expect("the work in a transaction ended");
        }
        wait_alone(future)
    }

    fn wait_alone<F: Future>(future: F) -> F::Output {
        // A step of a browser test runs while the test itself is polled.
        #[cfg(rust_data)]
        return settings::within(|| tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(asks::meanwhile(asks::joined(future)))));
        #[cfg(not(rust_data))]
        tokio::runtime::Handle::current().block_on(future)
    }

    pub fn app() -> Result<laravel::Application> {
        APP.with_borrow(Clone::clone).ok_or_else(|| "no Rust application is running".into())
    }

    /// What PHP says of `$text[$n]` past its end.
    const NO_CHARACTER: &str = "Uninitialized string offset";
    const NO_KEY: &str = "Undefined array key";

    /// What `??` and isset() take for null.
    fn is_unset(error: &dyn std::error::Error) -> bool {
        let error = error.to_string();
        error.starts_with(NO_CHARACTER) || error.starts_with(NO_KEY) || error.ends_with(" of stdClass is not set") || error.ends_with(" of SimpleXMLElement is not set")
    }

    thread_local! {
        static APP: RefCell<Option<laravel::Application>> = const { RefCell::new(None) };
        static STATE: RefCell<State> = RefCell::new(State::default());
        static CONFIG_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
        /// What the helper of a method wrote in its arguments, which its call gives to their variables.
        static WRITTEN: RefCell<Vec<(usize, Value)>> = const { RefCell::new(Vec::new()) };
        /// The arguments of the call that runs now which are dates, and texts here.
        static DATES: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
        /// Those of the same call that are texts for sure.
        static TEXTS: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
        /// The HTTP client fake of Http::fake(), until the case ends.
        static HTTP: RefCell<Option<laravel::http::client::HttpFake>> = const { RefCell::new(None) };
        /// What the application in Rust sleeps after Sleep::fake(), until the case ends.
        static SLEEPS: RefCell<Option<sleep::SleepFake>> = const { RefCell::new(None) };
        /// The fakes of Mail::fake(), Notification::fake() and Queue::fake() or Bus::fake(), until
        /// the case ends.
        static FAKES: RefCell<Fakes> = RefCell::new(Fakes::default());
    }

    /// Where the dates of a value are: the keys down to each, none for the value itself, and its number.
    pub type Places = Vec<(Vec<Value>, usize)>;

    /// A date of Carbon, which is an object: all that hold it see what a method changes in it. Here the value of a
    /// date is its text, and this is what the text can't say.
    #[derive(Clone)]
    pub struct Dated {
        text: Vec<u8>,
        /// Whether it stops at the last moment of its second, where a method changed it.
        end: Option<bool>,
        /// Whether addDay() changes it, as Carbon, or makes another, as CarbonImmutable. None: nothing says.
        changes: Option<bool>,
        /// Whether something that has no number for it may hold it too: an object, a collection.
        shared: bool,
        /// A method was called that changes it only if it is a Carbon, which nothing says.
        lost: bool,
        /// The object that the steps of the test have for it.
        #[allow(dead_code)]
        handle: Option<u64>,
    }

    /// What PHP's test case would hold: its models, `$this->...` and who it acts as.
    #[derive(Default)]
    pub struct State {
        /// The folder of the files that the test makes.
        pub files: Option<Folder>,
        /// The PHP classes the case's file imports, which its steps name by their last segment.
        pub uses: &'static [&'static str],
        pub models: Vec<Model>,
        pub this: Vec<(String, Value)>,
        pub actor: Option<(Value, Value)>,
        pub token: Option<(Value, String)>,
        /// Those that no request carries any more, whose rows are still there.
        pub old_tokens: Vec<String>,
        pub responses: u64,
        pub unique: HashMap<String, HashSet<String>>,
        pub seed: u64,
        /// The numbers of `mt_srand()`, once the test asked for them.
        pub twister: Option<Twister>,
        /// What the listeners and the doubles of the test threw into the application: its classes, message and exception.
        pub thrown: Vec<(Value, Value, Value)>,
        /// The dates of other timezones, whose text has the offset alone: that text, and the name of its timezone.
        pub zones: Vec<(String, String)>,
        /// Those of them that are the last moment of a day, which has microseconds.
        pub day_ends: Vec<String>,
        /// The config([...]) values the application was created with.
        pub config: Vec<(String, Value)>,
        /// The values config([...]) set so far in this run of the case.
        pub config_set: Vec<(String, Value)>,
        /// Whether a request reached the application, which reads its configuration then.
        pub requested: bool,
        /// Whether a helper of the project did, before any request: `reconfigured`.
        pub read: bool,
        /// Whether the body of the case ended: its afterEach() is what runs.
        pub ended: bool,
        /// The functions of `$this->beforeApplicationDestroyed()`, each with what keeps the application of the case for
        /// it, which the body lets go of; and whether they run now.
        leaving: Vec<(Value, Application)>,
        pub left: bool,
        /// The transaction that the test began on a connection besides the default one. What runs in it holds it.
        #[cfg(all(rust_data, not(php_application)))]
        open: Option<(String, Option<laravel::db::Transaction<'static>>)>,
        /// The key that afterEach() gave another value: the application doesn't have it, so nothing asks it more.
        pub config_late: Option<String>,
        /// The texts that the method of a factory got, and whether each one is a date: its state may ask it later.
        pub handed: Vec<(String, Value, Option<bool>)>,
        /// The last request and its status, said with a failure: `GET /api/users -> 404`.
        pub last_request: String,
        /// $this->withoutExceptionHandling()
        pub unhandled: bool,
        /// The arrow functions the case made values, by the id of their `Callback`.
        pub closures: Vec<Closure>,
        /// The texts of the dates that a method changed where no variable of the step tells of it: in a closure, or in
        /// an array or an object. With true, `$this` has it, for the rest of the case.
        pub moved: Vec<(Value, bool)>,
        /// The dates of the case that a variable, a property or an item has, by the number that their places keep.
        pub dates: Vec<Dated>,
        /// The dates of the arguments of the closure that is called next, each by its place in the argument.
        pub passed: Option<Vec<Places>>,
        /// The variables that a closure takes by reference.
        pub cells: Vec<Value>,
        /// The queries of the case, each one object for all who have it.
        pub open_objects: Vec<Value>,
        /// What the test keeps in Laravel's `Context`, and apart what it hides there.
        pub context: [Vec<(String, Value)>; 2],
        /// Whether the application ran, which has a context of its own.
        pub ran: bool,
        /// The `static` variables that ran: the place of each, and its variable.
        pub statics: Vec<(usize, Value)>,
        /// Whether the function that runs gets the items of a collection of collections.
        pub of_collections: bool,
        /// What the last function returned, and the same with the microseconds of its dates.
        pub returned: Option<(Value, Value)>,
        /// The plain objects of the tests' classes, by their id: class and properties.
        pub objects: Vec<(String, Vec<(String, Value)>)>,
        /// The PHP of the application the evaluator passed over (listeners, global scopes): a
        /// case that fails afterwards needs PHP for it.
        pub skipped: Vec<String>,
        /// The resource type each JSON:API request expected (`jsonApi('posts')`), by response id.
        pub json_api_types: Vec<(u64, String)>,
        /// The headers of $this->withHeaders([...]), sent with each request after.
        pub headers: Vec<(Value, Value)>,
        /// What Event::listen() gave for the requests of the page.
        pub listeners: Vec<Value>,
        /// The queries that helpers gave as a relation: each with its model and the name of the relation.
        pub relations: Vec<(Value, Value, String)>,
        /// The output that ob_start() keeps.
        pub buffers: Vec<Vec<u8>>,
        /// What the last command printed.
        pub output: String,
        /// Whether a helper of the project ran it, which gives only its exit code.
        pub hides_output: bool,
        /// `app()->setLocale()` of the test, or what the project says that the last request left.
        pub locale: Option<String>,
        /// `$this->withServerVariables(['REMOTE_ADDR' => ...])`.
        pub address: Option<String>,
        /// DB::listen() and DB::enableQueryLog(): what they get, and what waits for them.
        pub query_listeners: Vec<Value>,
        #[cfg(rust_data)]
        pub logs: logs::Logs,
        #[cfg(rust_data)]
        pub environment: environment::Bags,
        /// Whether the test told a date in a timezone whose clocks change: a date has its offset, and not that name.
        pub clocks_change: bool,
        /// The disks that the test faked.
        #[cfg(rust_data)]
        faked_disks: Vec<String>,
        /// The classes of the functions of `app()->afterResolving()`, and the request that the application answers now.
        #[cfg(all(rust_data, not(php_application)))]
        pub after_resolving: Vec<String>,
        #[cfg(all(rust_data, not(php_application)))]
        pub serving: events::Serving,
        pub query_log: Option<Vec<Value>>,
        /// `$this->expectsDatabaseQueryCount()`: how many, and those that there were.
        pub query_counts: Vec<(i64, i64)>,
        /// `$this->withoutMockingConsoleOutput()`: a command runs where it is written, and gives its exit code.
        pub runs_commands: bool,
        pub listening: bool,
        /// Between DB::enableQueryLog() and DB::disableQueryLog().
        pub logs_queries: bool,
        /// How many queries of the application the test heard, by any of those ways.
        pub told_queries: usize,
        /// Whether the test took the middleware ThrottleRequests away.
        pub unthrottled: bool,
        /// Whether the test took the limit away from a limiter by its name.
        pub unlimited: bool,
        #[cfg(rust_data)]
        pub queries: Option<steps::Heard>,
        #[cfg(rust_data)]
        pub listened: steps::Listened,
        #[cfg(rust_data)]
        pub own_queries: steps::OwnQueries,
        #[cfg(rust_data)]
        pub held: facades::Held,
        #[cfg(rust_data)]
        pub tenancy: tenancy::Current,
        /// What `URL::forceRootUrl()` gave.
        #[cfg(rust_data)]
        pub root: Option<String>,
        /// Who listens to the emails that the application sends.
        #[cfg(rust_data)]
        pub mails: mailer::Listening,
        /// Whether Http::fake() answers some addresses already.
        pub http_patterns: bool,
        /// The classes that the test bound to something of its own.
        doubles: Vec<String>,
        /// What the test put in the container, by its class.
        bound: Vec<(String, Value)>,
        /// `Feature::define()` of the test, and whether a request may have asked for a feature.
        #[cfg(rust_data)]
        features: Vec<packages::Defined>,
        #[cfg(rust_data)]
        asked_features: bool,
        /// What `Storage::buildTemporaryUrlsUsing()` gave to each disk, and the one for uploads: the disk, what its links
        /// are for and the function.
        #[cfg(all(rust_data, not(php_application)))]
        signers: Vec<(String, &'static str, Value)>,
        /// Whether the case checks that a double gets no call.
        asks_doubles: bool,
        expected: doubles::Expected,
        /// What the models keep of their events, and the listeners of the test.
        pub events: events::Memory,
        /// The rows of a pivot that came with a model: the model, the name of the pivot and what it has.
        pub pivots: Vec<(Value, String, Value)>,
        /// What once() answered: the closure with the variables that it sees, and its value.
        pub once: Vec<(String, Value)>,
        /// What Mail::raw() sent without a fake.
        pub sent_mails: Vec<Value>,
    }

    /// A folder that goes when the case ends.
    #[derive(Debug)]
    pub struct Folder(std::path::PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A row that a factory, a helper or `Model::create` made, as PHP's model holds it.
    #[derive(Clone, Debug)]
    pub struct Model {
        pub class: String,
        pub attributes: Vec<(String, Value)>,
        /// Whether its row is in the database: false for `new Model([...])` until `save()`.
        pub exists: bool,
        /// Its row as last read or written (empty while not saved): what Eloquent keeps as the
        /// original. The attributes that differ from it are dirty, and `save()` writes only those.
        pub original: Vec<(String, Value)>,
    }

    // Models are PHP objects to the test: an id in their own range, apart from the responses'.
    const MODELS: u64 = 1 << 40;

    pub fn model(value: &Value) -> Option<Model> {
        of_model(value, Model::clone)
    }

    /// What `read` takes of a model, without a copy of all its columns.
    fn of_model<T>(value: &Value, read: impl FnOnce(&Model) -> T) -> Option<T> {
        let Object(id) = value else { return None };
        let index = id.checked_sub(MODELS)? as usize;
        STATE.with_borrow(|state| state.models.get(index).map(read))
    }

    fn is_model(value: &Value) -> bool {
        of_model(value, |_| ()).is_some()
    }

    // Plain PHP objects of the tests' own classes (a fixture's properties): their own range of ids.
    const OBJECTS: u64 = 1 << 41;

    #[cfg(rust_data)]
    fn search_path(schemas: &[&str]) -> laravel::db::AssertSqlSafe<String> {
        let path: Vec<String> = schemas.iter().map(|schema| format!("\"{}\"", schema.replace('"', "\"\""))).collect();
        laravel::db::AssertSqlSafe(format!("set search_path to {}", path.join(", ")))
    }

    /// A connection to `url` whose tables are in these schemas of PostgreSQL.
    #[cfg(all(rust_data, php_application))]
    pub fn connect(name: &str, url: &str, schemas: &[&str]) {
        let config = laravel::config::database::ConnectionConfig::new(url).time_precision(0);
        #[cfg(php_application)]
        let config = as_php(config);
        laravel::db::manager().add_connection(name, if schemas.is_empty() { config } else { config.initialize(search_path(schemas)) });
    }

    /// A connection whose session is that of the application in PHP.
    #[cfg(php_application)]
    pub fn as_php(config: laravel::config::database::ConnectionConfig) -> laravel::config::database::ConnectionConfig {
        crate::app_facts::SESSION.iter().fold(config, |config, sql| config.initialize(*sql))
    }

    /// For the helpers of a project whose tenants have a schema each: from now on, the models that name no connection
    /// are in these.
    #[cfg(rust_data)]
    pub fn schemas(names: &[&str]) -> Result<()> {
        #[cfg(php_application)]
        connect(&laravel::db::manager().default_connection_name(), &crate::browser_data::database()?, names);
        // The application in Rust and its test have one connection.
        #[cfg(not(php_application))]
        {
            let failed = |error: laravel::Error| format!("the schemas {names:?}: {error:#}");
            let connection = laravel::db::default_connection().map_err(failed)?;
            wait(connection.query(search_path(names)).unprepared()).map_err(failed)?;
        }
        Ok(())
    }

    /// The value that a step gave to `$this->$name`.
    fn of_this(name: &str) -> Option<Value> {
        STATE.with_borrow(|state| state.this.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone()))
    }

    /// `$this->$name` of the test, for a helper.
    pub fn this(name: &str) -> Result<Value> {
        of_this(name).ok_or_else(|| format!("$this->{name} has no value yet").into())
    }

    /// A PHP object of a class of the tests, with these properties: `$fx->admin`, `$fx->leader()`.
    pub fn object(class: &str, properties: Vec<(String, Value)>) -> Value {
        STATE.with_borrow_mut(|state| {
            state.objects.push((class.to_owned(), properties));
            Object(OBJECTS + state.objects.len() as u64 - 1)
        })
    }

    pub fn plain_object(value: &Value) -> Option<(String, Vec<(String, Value)>)> {
        let Object(id) = value else { return None };
        let index = id.checked_sub(OBJECTS)? as usize;
        STATE.with_borrow(|state| state.objects.get(index).cloned())
    }

    /// What an ArrayObject holds.
    pub fn array_object(value: &Value) -> Option<Value> {
        let (class, properties) = plain_object(value)?;
        (class == "ArrayObject").then(|| properties.into_iter().next().map(|(_, storage)| storage))?
    }

    pub fn set_property(value: &Value, name: &str, new: Value) -> bool {
        let Object(id) = value else { return false };
        let Some(index) = id.checked_sub(OBJECTS) else { return false };
        STATE.with_borrow_mut(|state| match state.objects.get_mut(index as usize) {
            Some((_, properties)) => {
                events::put(properties, name, new);
                true
            }
            None => false,
        })
    }

    pub fn remember(mut model: Model) -> Value {
        events::place(&mut model);
        let is_made = !model.exists;
        let value = STATE.with_borrow_mut(|state| {
            state.models.push(model);
            Object(MODELS + state.models.len() as u64 - 1)
        });
        if is_made {
            events::made(&value);
        }
        value
    }

    fn replace(value: &Value, mut model: Model) {
        events::placed(value, &mut model);
        if let Object(id) = value {
            if let Some(index) = id.checked_sub(MODELS) {
                STATE.with_borrow_mut(|state| state.models[index as usize] = model);
            }
        }
    }

    /// Whether it only reads variables, so that reading it twice changes nothing.
    fn reads(expression: &Expr) -> bool {
        match expression {
            Expr::Variable(_) | Expr::Literal(_) => true,
            Expr::Property(object, ..) => reads(object),
            Expr::Index(object, index) => reads(object) && reads(index),
            _ => false,
        }
    }

    /// data_get of values that may be models: a segment of a model reads it as `$model->name`
    /// does; anything else as testing.rs's get_path (`*`, `{first}`, `{last}`, arrays).
    fn model_path(value: &Value, segments: &[&str]) -> Result<Value> {
        let Some((segment, rest)) = segments.split_first() else { return Ok(value.clone()) };
        if *segment == "*" {
            let Array(items) = value else { return Ok(Null) };
            let found: Vec<Value> = items.iter().map(|(_, item)| model_path(item, rest)).collect::<Result<_>>()?;
            let flat: Vec<Value> = if rest.contains(&"*") {
                found.into_iter().filter_map(|item| if let Array(items) = item { Some(items) } else { None }).flatten().map(|(_, item)| item).collect()
            } else {
                found
            };
            return Ok(answers::list_of(flat));
        }
        if is_model(value) && !segment.starts_with('{') {
            return model_path(&model_property(value, segment)?, rest);
        }
        // A property of a job or of another object that the test pushed.
        if let Some((_, properties)) = plain_object(value) {
            return properties.iter().find(|(name, _)| name == segment).map_or(Ok(Null), |(_, value)| model_path(value, rest));
        }
        let found = match (*segment, value) {
            ("{first}", Array(items)) => items.first().map(|(_, item)| item),
            ("{last}", Array(items)) => items.last().map(|(_, item)| item),
            _ => value.plain_entry(&key_of(segment)),
        };
        found.map_or(Ok(Null), |item| model_path(item, rest))
    }

    /// A column of a model as it is stored, or a property of an object.
    pub fn attribute(value: &Value, name: &str) -> Result<Value> {
        let column = of_model(value, |model| model.attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone()));
        if let Some(column) = column {
            if column.is_none() {
                events::has_read(value, name)?;
            }
            return Ok(column.unwrap_or(Null));
        }
        if *value == Null {
            return Err(read_of_null(name));
        }
        let (class, properties) = plain_object(value).ok_or_else(|| format!("->{name} of {} needs PHP", shown(value)))?;
        #[cfg(rust_data)]
        if class == support::FLUENT {
            return Ok(properties.into_iter().find(|(key, _)| key == name).map_or(Null, |(_, value)| value));
        }
        #[cfg(not(rust_data))]
        let _ = class;
        properties.into_iter().find(|(key, _)| key == name).map(|(_, value)| value).ok_or_else(|| format!("->{name} of {} is not set", shown(value)).into())
    }

    /// `$model->name`: a column, or the model of a belongsTo relation. Anything else (an accessor,
    /// another relation) is PHP of the model's.
    fn model_property(value: &Value, name: &str) -> Result<Value> {
        #[cfg(rust_data)]
        return data::model_property(value, name);
        if *value == Null {
            return Err(read_of_null(name));
        }
        let found = model(value).ok_or_else(|| format!("->{name} of {} needs PHP", shown(value)))?;
        let info = info(&found.class)?;
        if let Some((_, value)) = found.attributes.iter().find(|(key, _)| key == name) {
            return cast_get(info, name, value.clone(), &found.attributes);
        }
        if let Some(&(_, related, foreign, owner)) = info.parents.iter().find(|entry| entry.0 == name) {
            let foreign = attribute(value, foreign)?;
            if foreign == Null {
                return Ok(Null);
            }
            let query = query_new(text(related), self::info(related)?.table);
            let query = query_method(&query, "where", &[text(owner), foreign])?;
            return query_method(&query, "first", &[]);
        }
        if let Some(value) = events::property(value, name)? {
            return Ok(value);
        }
        if found.exists {
            return Err(format!("needs PHP (->{name} of {}: an accessor or a relation of the model's)", short(&found.class)).into());
        }
        Ok(Null)
    }

    /// The model's primary key.
    pub fn key(value: &Value) -> Result<Value> {
        let model = model(value).ok_or("expected a model")?;
        attribute(value, key_name(info(&model.class)?)?)
    }

    /// The model's primary key column. A model without one (`$primaryKey = null`) is found,
    /// saved, refreshed or deleted by PHP.
    fn key_name(info: &ModelInfo) -> Result<&'static str> {
        match info.key {
            "" => Err(format!("needs PHP ({} has no primary key)", info.class).into()),
            key => Ok(key),
        }
    }

    // --- Steps of testing.rs --------------------------------------------------

    /// An expression that a step writes in letters, with a mark for each of its values.
    fn expression_step(args: Vec<Value>) -> Result<Value> {
        let [Text(code), Array(args)] = <[Value; 2]>::try_from(args).map_err(|_| "invalid expression step")? else {
            return Err("invalid expression step".into());
        };
        // The evaluator reads an expression as the PHP that it is.
        let mut php = String::new();
        // One value given twice is one variable, as in Bus::dispatched($job)->count() + Bus::dispatchedSync($job)->count().
        let mut values: Vec<Value> = Vec::new();
        let mut args = args.into_iter().map(|(_, value)| value);
        for letter in String::from_utf8(code)?.chars() {
            match letter {
                THIS => php.push_str("$this"),
                VALUE => {
                    let value = args.next().ok_or("invalid expression step")?;
                    let index = values.iter().position(|known| *known == value).unwrap_or(values.len());
                    if index == values.len() {
                        values.push(value);
                    }
                    php.push_str(&format!("$value{index}"));
                }
                letter => php.push(letter),
            }
        }
        // A function with statements takes those of the step from outside.
        if php.contains(USED) {
            let all: Vec<String> = (0..values.len()).map(|index| format!("$value{index}")).collect();
            php = php.replace(USED, &all.join(", "));
        }
        for index in 0..values.len() {
            php.push_str(&format!("\0value{index}"));
        }
        evaluated(&php, values)
    }

    pub fn step(step: usize, args: Vec<Value>) -> Result<Value> {
        #[cfg(rust_data)]
        return settings::within(|| done_step(step, args));
        #[cfg(not(rust_data))]
        done_step(step, args)
    }

    fn done_step(step: usize, args: Vec<Value>) -> Result<Value> {
        #[cfg(rust_data)]
        data::objects::unchanged(&args)?;
        #[cfg(rust_data)]
        if step == 21 {
            if let Some(holds) = data::objects::expectation(&args)? {
                return Ok(Bool(holds));
            }
        }
        #[cfg(rust_data)]
        data::objects::given(&args);
        // The code of an expression with its values, whose dates stay the objects of the test.
        #[cfg(rust_data)]
        if step == 20 {
            return expression_step(args);
        }
        #[cfg(rust_data)]
        let json = step == 0 && args.get(2).is_some_and(|kind| string(kind).is_ok_and(|kind| kind.starts_with("json")));
        #[cfg(rust_data)]
        let args: Vec<Value> = args.iter().map(|arg| if json { data::objects::in_json(arg) } else { Ok(data::objects::opened(arg)) }).collect::<Result<_>>()?;
        match step {
            0 => request(args),
            2 => {
                let [table, Array(columns), connection] = <[Value; 3]>::try_from(args).map_err(|_| "invalid database step")? else {
                    return Err("expected the columns of the rows".into());
                };
                default_connection(&connection)?;
                Ok(Bool(count_rows(&table_of(&table)?, &columns)? > 0))
            }
            3 => {
                let [table, connection] = <[Value; 2]>::try_from(args).map_err(|_| "invalid database step")?;
                default_connection(&connection)?;
                Ok(Int(count_rows(&table_of(&table)?, &[])?))
            }
            4 => {
                let [model, connection] = <[Value; 2]>::try_from(args).map_err(|_| "invalid database step")?;
                default_connection(&connection)?;
                let found = self::model(&model).ok_or("expected a model")?;
                let info = info(&found.class)?;
                Ok(Bool(count_rows(info.table, &[(text(key_name(info)?), key(&model)?)])? > 0))
            }
            6 => {
                let [resource, parts, method, uri, user, guard] = <[Value; 6]>::try_from(args).map_err(|_| "invalid JSON:API step")?;
                if user != Null {
                    acting_as(user, list!["*"], &guard)?;
                }
                let mut builder = array!["__jsonapi" => list![list![], list![], Null, Null, resource]];
                for (_, part) in array_items(parts) {
                    let part: Vec<Value> = array_items(part).into_iter().map(|(_, value)| value).collect();
                    let [name, values] = part.as_slice() else { return Err("invalid JSON:API step".into()) };
                    let values: Vec<Value> = array_items(values.clone()).into_iter().map(|(_, value)| value).collect();
                    builder = json_api_method(&builder, &string(name)?, &values).map_err(|error| format!("needs PHP ({error})"))?;
                }
                json_api_method(&builder, &string(&method)?.to_ascii_lowercase(), &[uri])
            }
            7 => {
                let [response, method, values] = <[Value; 3]>::try_from(args).map_err(|_| "invalid JSON:API step")?;
                self::method(&response, &Expr::Literal(Null), &string(&method)?, array_items(values).into_iter().map(|(_, value)| value).collect())
            }
            20 => expression_step(args),
            21 => {
                let [mut subject, mut matcher, mut want] = <[Value; 3]>::try_from(args).map_err(|_| "invalid expectation step")?;
                // `toHaveKey('a.b', $value)`: the entry, and then whether it equals the value.
                if let (Array(_), true, Array(pair)) = (&subject, matcher == text("toHaveKeyWith"), &want) {
                    let [(_, key), (_, value)] = pair.as_slice() else { return Err("a key and its value".into()) };
                    let Some(found) = subject.at_key(string(key)?.as_bytes()).cloned() else { return Ok(Bool(false)) };
                    (subject, matcher, want) = (found, text("toEqual"), value.clone());
                }
                // PHPUnit takes two texts as texts to tell whether they are equal: "10.0" is not "10".
                let equal = if matches!((&subject, &want), (Text(_), Text(_))) { "===" } else { "==" };
                let code = match string(&matcher)?.as_str() {
                    "toContain" => "containsValue($subject,$want)".to_owned(),
                    "toHaveCount" => "count($subject) === $want".to_owned(),
                    "toBeEmpty" => "count($subject) === 0".to_owned(),
                    "toBeIterable" => "is_iterable($subject)".to_owned(),
                    "toMatch" => "regexMatches($subject,$want)".to_owned(),
                    "toBeInstanceOf" => "instanceMatches($subject,$want)".to_owned(),
                    "toHaveKeyWith" => "keyEquals($subject,$want[0],$want[1])".to_owned(),
                    "toEqual" => "(new \\PHPUnit\\Framework\\Constraint\\IsEqual($want))->evaluate($subject,'',true)".to_owned(),
                    "toEqualCanonicalizing" => "(new \\PHPUnit\\Framework\\Constraint\\IsEqualCanonicalizing($want))->evaluate($subject,'',true)".to_owned(),
                    "toEqualWithDelta" => "(new \\PHPUnit\\Framework\\Constraint\\IsEqualWithDelta($want[0],$want[1]))->evaluate($subject,'',true)".to_owned(),
                    "toBeGreaterThan" => "$subject > $want".to_owned(),
                    "toBeLessThan" => "$subject < $want".to_owned(),
                    "toBeGreaterThanOrEqual" => format!("$subject > $want || $subject {equal} $want"),
                    "toBeLessThanOrEqual" => format!("$subject < $want || $subject {equal} $want"),
                    format => format!("formatPredicate('{format}',$subject)"),
                };
                let given = if code.contains("$want") { vec![subject, want] } else { vec![subject] };
                self::php(&format!("{code}\0subject{}", if given.len() == 2 { "\0want" } else { "" }), given)
            }
            _ => Err(format!("step {step} needs PHP").into()),
        }
    }

    /// The evaluator reads the default connection only: an assertion on another one needs PHP.
    fn default_connection(connection: &Value) -> Result<()> {
        match connection {
            Null => Ok(()),
            other => Err(format!("needs PHP (a database assertion on the connection {}: the evaluator queries the default one)", shown(other)).into()),
        }
    }

    /// Whether the only argument is a closure, as the test wrote it or in the wrapper that the adapter gave it.
    fn lambda(args: &[Expr]) -> bool {
        match args {
            [Expr::Lambda(..)] => true,
            [Expr::Call(wrapper, inner)] => matches!(short(wrapper), "bindContext" | "asClosure") && matches!(inner.as_slice(), [Expr::Lambda(..)]),
            _ => false,
        }
    }

    fn table_of(table: &Value) -> Result<String> {
        let name = string(table)?;
        // A model class names its table.
        Ok(match info(&name) {
            Ok(info) => info.table.to_owned(),
            Err(_) => name,
        })
    }

    /// Where the URLs start once the test says it.
    #[cfg(rust_data)]
    pub fn forced_root() -> Option<String> {
        STATE.with_borrow(|state| state.root.clone())
    }

    /// For the helpers of a project too: `URL::forceRootUrl()`.
    #[cfg(rust_data)]
    pub fn force_root(root: Option<&str>) {
        STATE.with_borrow_mut(|state| state.root = root.map(|root| root.trim_end_matches('/').to_owned()));
    }

    /// The header that a variable of the server is in a request, or None for the address of who asks.
    fn header_of_server(variable: &str) -> Result<Option<String>> {
        match variable.strip_prefix("HTTP_").or_else(|| matches!(variable, "CONTENT_TYPE" | "CONTENT_LENGTH").then_some(variable)) {
            Some(header) => Ok(Some(header.replace('_', "-").to_ascii_lowercase())),
            None if variable == "REMOTE_ADDR" && !cfg!(php_application) => Ok(None),
            None => Err(format!("needs PHP (the variable {variable} of the server, in a request)").into()),
        }
    }

    fn request(args: Vec<Value>) -> Result<Value> {
        #[cfg(not(all(rust_data, php_application)))]
        use laravel::testing::MakesHttpRequests;
        let [method, uri, kind, body, headers, user, guard] = <[Value; 7]>::try_from(args).map_err(|_| "invalid request step")?;
        events::unheard()?;
        #[cfg(rust_data)]
        let _turn = steps::Turn::of_application();
        let shown_request = format!("{} {}", string(&method)?, string(&uri)?);
        STATE.with_borrow_mut(|state| state.last_request = shown_request);
        // A restart unwinds to `run`, past the step's own handling of its errors.
        if let Err(restart) = configured() {
            raise(restart);
        }
        if user != Null {
            acting_as(user, list!["*"], &guard)?;
        }
        #[cfg(rust_data)]
        packages::ask_bound()?;
        // The server of the case signs in who acts, and has the application in PHP.
        #[cfg(all(rust_data, php_application))]
        let app = crate::browser_data::Asked;
        #[cfg(not(all(rust_data, php_application)))]
        let app = app()?;
        let method = laravel::http::Method::from_bytes(string(&method)?.as_bytes())?;
        let kind = string(&kind)?;
        // `json:1024`: with the flags of json_encode() that the test gives.
        let (kind, flags) = kind.split_once(':').map_or((kind.as_str(), 0), |(kind, flags)| (kind, flags.parse::<i64>().unwrap_or(0)));
        let json = kind == "json" || kind == "jsonapi";
        let raw = kind == "raw";
        // $this->jsonApi(): JSON:API's media type.
        let media = if kind == "jsonapi" { "application/vnd.api+json" } else { "application/json" };
        let has_body = matches!(&body, Array(items) if !items.is_empty()) || !matches!(body, Array(_));
        let reads = method == laravel::http::Method::GET || method == laravel::http::Method::HEAD;
        let mut uri = string(&uri)?;
        // $this->call('GET', $uri, $parameters): the parameters go in the query string.
        if reads && !json && !raw && has_body {
            let Array(items) = &body else { return Err("the parameters of a GET request are an array".into()) };
            let pairs = items.iter().map(|(key, value)| Ok((string(key)?, string(value)?))).collect::<Result<Vec<_>>>()?;
            append_query(&mut uri, &pairs);
        }
        // A test in PHP goes on asking the address that the application had when it began: config(['app.url' => ...])
        // changes only what the application says of itself, and laravel-rust takes the host from it.
        #[cfg(all(rust_data, not(php_application)))]
        if uri != "" && !uri.contains("://") && STATE.with_borrow(|state| state.config_set.iter().chain(&state.config).any(|(key, _)| key == "app.url")) {
            uri = format!("{}/{}", crate::app_facts::URL.trim_end_matches('/'), uri.trim_start_matches('/'));
        }
        // The address that URL::forceRootUrl() gave: a tenant is known by its host.
        #[cfg(all(rust_data, not(php_application)))]
        if let (false, Some(root)) = (uri.contains("://"), forced_root()) {
            uri = format!("{root}/{}", uri.trim_start_matches('/')).trim_end_matches('/').to_owned();
        }
        let uri = written_uri(&uri);
        let mut request = app.request(method.clone(), uri.clone());
        // Those that Symfony gives to each request of a test.
        #[cfg(rust_data)]
        for (name, value) in [
            ("user-agent", "Symfony"),
            ("accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
            ("accept-language", "en-us,en;q=0.5"),
            ("accept-charset", "ISO-8859-1,utf-8;q=0.7,*;q=0.7"),
        ] {
            request = request.header(name, value);
        }
        if json {
            request = request.header("accept", media);
        }
        if raw {
            if let Text(content) = &body {
                request = request.body(content.clone());
            }
        } else if (!reads && (json || has_body)) || (json && has_body) {
            // As PHP writes it: a signature that the test makes of json_encode() is of these bytes.
            let mut encoded = String::new();
            // postJson() with a file: PHP hands the application the files beside its JSON, which over HTTP only a form does.
            #[cfg(rust_data)]
            let has_files = json && steps::has_file(&body);
            #[cfg(not(rust_data))]
            let has_files = false;
            if json && !has_files {
                php_json(&body, flags, &mut encoded)?;
                request = request.header("content-type", media).body(encoded);
            } else {
                #[cfg(not(rust_data))]
                {
                    request = request.form(serde_form(&body)?);
                }
                #[cfg(rust_data)]
                {
                    if has_files && steps::typed(&body) {
                        return Err("needs PHP (a JSON request with a file and with values that a form has no type for)".into());
                    }
                    let (mut fields, mut files) = (Vec::new(), Vec::new());
                    steps::form(None, &body, &mut fields, &mut files)?;
                    if !fields.is_empty() || files.is_empty() {
                        request = request.form(fields);
                    }
                    for (field, name, content, mime) in files {
                        #[cfg(php_application)]
                        return Err(format!("needs PHP (the file {name} of {field}, for the application in PHP)").into());
                        #[cfg(not(php_application))]
                        {
                            let _ = mime;
                            request = request.attach(&field, laravel::http::client::Attachment::from_data(content, name));
                        }
                    }
                }
            }
        }
        // $this->withHeaders([...]) before: its headers, under those of the request.
        let mut headers = headers;
        let mut defaults = STATE.with_borrow(|state| state.headers.clone());
        // What the application reads of the user before the guard of the route, which a token doesn't tell: the project
        // says it, from the user and the address. actingAs() signs in the default guard, and Sanctum's makes its own the default one.
        #[cfg(not(php_application))]
        if let (Some(helper), Some(user)) = (helper("Session::headers"), STATE.with_borrow(|state| state.actor.as_ref().map(|(user, _)| user.clone()))) {
            for (name, value) in array_items(helper(vec![user, text(&uri)])?) {
                let lower = string(&name)?.to_ascii_lowercase();
                if !defaults.iter().any(|(given, _)| string(given).is_ok_and(|given| given.to_ascii_lowercase() == lower)) {
                    defaults.push((name, value));
                }
            }
        }
        // The session of $this->withSession([...]), as an application that keeps its own sends it to the browser.
        #[cfg(all(rust_data, not(php_application)))]
        if let Some(helper) = helper("Session::cookies") {
            let values = facades::unopened_session();
            if !values.is_empty() {
                defaults.extend(array_items(helper(vec![Array(values)])?));
            }
        }
        // Laravel checks the token of a write in any environment but `testing`, and laravel-rust in all of them, whose
        // requests of a test come from the application's own pages.
        #[cfg(all(rust_data, not(php_application)))]
        if STATE.with_borrow(|state| state.config_set.iter().rev().find(|(key, _)| key == "app.env").is_some_and(|(_, name)| *name != text("testing"))) {
            let is_named = |(name, _): &(Value, Value)| string(name).is_ok_and(|name| name.eq_ignore_ascii_case("sec-fetch-site"));
            if !defaults.iter().any(is_named) && !matches!(&headers, Array(given) if given.iter().any(is_named)) {
                defaults.push((text("sec-fetch-site"), text("cross-site")));
            }
        }
        if !defaults.is_empty() {
            let mut items = match headers {
                Array(items) => items,
                _ => Vec::new(),
            };
            for (name, value) in defaults {
                let lower = string(&name)?.to_ascii_lowercase();
                if !items.iter().any(|(given, _)| string(given).is_ok_and(|given| given.to_ascii_lowercase() == lower)) {
                    items.push((name, value));
                }
            }
            headers = Array(items);
        }
        #[cfg(all(rust_data, not(php_application)))]
        let own_token = matches!(&headers, Array(headers) if headers.iter().any(|(name, _)| string(name).is_ok_and(|name| name.eq_ignore_ascii_case("authorization"))));
        if let Array(headers) = &headers {
            for (name, value) in headers {
                // Of a list, Symfony answers the first value to who asks for the header, and the request of laravel-rust has one.
                let value = match value {
                    Array(values) => values.first().map_or(&Null, |(_, first)| first),
                    value => value,
                };
                request = request.header(&string(name)?, string(value)?);
            }
        }
        // How the application picks the language of a request is its own: the project may say it, for an application
        // that doesn't leave it as the locale.
        #[cfg(not(php_application))]
        let language = helper("App::getLocale").map(|helper| helper(vec![headers.clone()])).transpose()?;
        #[cfg(all(rust_data, php_application))]
        let (status, headers, body) = request.send()?;
        #[cfg(all(rust_data, not(php_application)))]
        let served;
        #[cfg(not(all(rust_data, php_application)))]
        let (status, headers, body) = {
            // PHP's actingAs() asks nothing of the user, not even whether their account may sign in. The guard of the
            // application in Rust does of a token: the project puts such a user in the request, where the guard leaves
            // the others.
            #[cfg(rust_data)]
            crate::browser_data::signed_out();
            #[cfg(rust_data)]
            let has_user = match (helper("TestCase::signIn"), STATE.with_borrow(|state| state.actor.clone())) {
                (Some(sign_in), Some((user, abilities))) if !own_token => sign_in(vec![user, abilities])?.truthy(),
                _ => false,
            };
            #[cfg(not(rust_data))]
            let has_user = false;
            if let Some(token) = if has_user { None } else { bearer()? } {
                request = request.header("authorization", format!("Bearer {token}"));
            }
            if let Some(address) = STATE.with_borrow(|state| state.address.clone()) {
                request = request.with_ip(address.parse::<std::net::IpAddr>()?);
            }
            #[cfg(rust_data)]
            if let Some(cookies) = facades::cookie_header(json) {
                request = request.header("cookie", cookies);
            }
            #[cfg(rust_data)]
            let reported = facades::reported_count();
            #[cfg(rust_data)]
            let serving = events::Served::begin(method.as_str(), &uri)?;
            let request = std::future::IntoFuture::into_future(request);
            #[cfg(all(rust_data, not(php_application)))]
            let request = front::inside(request);
            let response = wait(request);
            #[cfg(rust_data)]
            {
                served = serving.end();
            }
            #[cfg(rust_data)]
            crate::browser_data::signed_out();
            events::heard()?;
            // Without exception handling PHP throws it, and here it was reported.
            #[cfg(rust_data)]
            if STATE.with_borrow(|state| state.unhandled) && response.status().is_server_error() {
                if let Some(thrown) = facades::reported_after(reported).iter().find_map(|message| thrown_by_the_test(message)) {
                    return Err(thrown);
                }
            }
            let headers: Vec<(Value, Value)> = response.headers().iter().map(|(name, value)| (text(name.as_str()), Text(value.as_bytes().to_vec()))).collect();
            #[cfg(rust_data)]
            facades::answered(&headers, response.session("_auth.web"), response.session("_token").is_some(), own_token)?;
            (i64::from(response.status().as_u16()), headers, response.bytes().to_vec())
        };
        // Without exception handling, PHP throws what the application here answers with: a test that expects an exception
        // can't tell which one it was. Any other test reads the answer, and an error isn't the one it asks for.
        let hidden = STATE.with_borrow(|state| state.unhandled) && status >= 400;
        UNSHOWN.set(hidden.then(|| format!("needs PHP (which exception is behind the answer {status}, without exception handling)")));
        STATE.with_borrow_mut(|state| state.last_request = format!("{} -> {status}", state.last_request));
        if status == 429 && STATE.with_borrow(|state| state.unthrottled) {
            return Err("needs PHP ($this->withoutMiddleware(ThrottleRequests::class): the application in Rust refused the request for its limits)".into());
        }
        // By its headers it's a limiter that refused, and not the application for a reason of its own.
        let limited = |headers: &[(Value, Value)]| headers.iter().any(|(name, _)| ["retry-after", "x-ratelimit-limit"].iter().any(|known| *name == text(known)));
        if status == 429 && STATE.with_borrow(|state| state.unlimited) && limited(&headers) {
            return Err("needs PHP (RateLimiter::for() with Limit::none(): the application in Rust keeps its own limit, and refused the request for it)".into());
        }
        #[cfg(not(php_application))]
        if let Some(language) = language.map(|language| string(&language)).transpose()? {
            STATE.with_borrow_mut(|state| state.locale = Some(language));
        }
        // A 404 that the test expects says nothing when the application in Rust gives it for lack of the route.
        #[cfg(all(rust_data, not(php_application)))]
        if matches!(status, 404 | 405) && routes::lacks(method.as_str(), &uri, app.routes().iter().map(|route| (route.methods.as_slice(), route.uri.as_str()))) {
            return Err(Box::new(Failed(format!("{NO_ROUTE} {method} {} (it answered {status}), which the application in PHP has", routes::path_of(&uri)))));
        }
        #[cfg(all(rust_data, not(php_application)))]
        served?;
        remembered(status, headers, body)
    }

    /// A response that the steps read.
    fn remembered(status: i64, headers: Vec<(Value, Value)>, body: Vec<u8>) -> Result<Value> {
        let id = STATE.with_borrow_mut(|state| {
            state.responses += 1;
            state.responses
        });
        #[cfg(all(rust_data, not(php_application)))]
        let body = disks::signed(body)?;
        Response::remember(id, list![Int(status), Array(headers), Text(body)])?;
        Ok(Object(id))
    }

    /// A header of $this->withHeader(s)/withToken: the last one of a name wins.
    fn default_header(name: Value, value: Value) {
        let lower = string(&name).map(|name| name.to_ascii_lowercase()).unwrap_or_default();
        STATE.with_borrow_mut(|state| {
            state.headers.retain(|(other, _)| string(other).map(|other| other.to_ascii_lowercase()).unwrap_or_default() != lower);
            state.headers.push((name, value));
        });
    }

    /// A parameter of the query as `http_build_query()` writes it: nested keys in brackets, true as 1, no null.
    fn query_pairs(name: &str, value: &Value, pairs: &mut Vec<(String, String)>) -> Result<()> {
        match value {
            Null => {}
            Bool(value) => pairs.push((name.to_owned(), i32::from(*value).to_string())),
            Array(items) => {
                for (key, item) in items {
                    query_pairs(&format!("{name}[{}]", string(key)?), item, pairs)?;
                }
            }
            value => pairs.push((name.to_owned(), string(value)?)),
        }
        Ok(())
    }

    /// PHP takes an address with spaces or accents as it is written: what an address of the application in Rust can't have is
    /// written as a browser does.
    pub fn written_uri(uri: &str) -> String {
        let is_kept = |byte: u8| byte.is_ascii_graphic() && !b"\"<>\\^`{|}".contains(&byte);
        uri.bytes().map(|byte| if is_kept(byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
    }

    /// The pairs as the query string of `uri`, after any it has.
    fn append_query(uri: &mut String, pairs: &[(String, String)]) {
        for (index, (key, value)) in pairs.iter().enumerate() {
            let separator = if index == 0 && !uri.contains('?') { '?' } else { '&' };
            uri.push_str(&format!("{separator}{}={}", url_encode(key, true), url_encode(value, true)));
        }
    }

    // A form body as the pairs that `form` sends.
    fn serde_form(body: &Value) -> Result<Vec<(String, String)>> {
        let Array(items) = body else { return Err("a form body is an array".into()) };
        items.iter().map(|(key, value)| Ok((string(key)?, string(value)?))).collect()
    }

    // --- Authentication -------------------------------------------------------

    /// `Sanctum::actingAs($user, $abilities)` and `actingAs($user)`: the requests after it carry a
    /// Sanctum token of the user, as the application in Rust reads them from the database. So do
    /// those of `actingAs($user, 'web')`: `auth:sanctum` takes the user of a session as one whose
    /// token has every ability. What the application only does for a session differs.
    pub fn acting_as(user: Value, abilities: Value, guard: &Value) -> Result<()> {
        if !matches!(guard, Null) && !matches!(string(guard).ok().as_deref(), Some("sanctum" | "web")) {
            return Err(format!("needs PHP (actingAs(..., {}): the application in Rust authenticates the requests with Sanctum tokens)", shown(guard)).into());
        }
        STATE.with_borrow_mut(|state| {
            // The same user with other abilities gets a new token.
            if state.actor.as_ref().is_some_and(|(actor, had)| actor == &user && had == &abilities) {
                return;
            }
            state.actor = Some((user, abilities));
            leave_token(state);
        });
        Ok(())
    }

    /// The requests go on without the token, or with another one. Its row goes with forget_token(): another step may be
    /// in a transaction or in the database of a tenant.
    pub fn leave_token(state: &mut State) {
        state.old_tokens.extend(state.token.take().map(|(_, bearer)| bearer));
    }

    /// PHP's actingAs() stores no token. Those that the requests carried go before a step reads the table of the
    /// tokens or writes another in it, and the next request gets a new one.
    pub fn forget_token(sql: &str) -> Result<()> {
        if STATE.with_borrow(|state| state.token.is_none() && state.old_tokens.is_empty()) {
            return Ok(());
        }
        let table = quote(info(crate::factories::TOKEN_MODEL)?.table)?;
        if !sql.contains(&table) {
            return Ok(());
        }
        let tokens = STATE.with_borrow_mut(|state| {
            leave_token(state);
            std::mem::take(&mut state.old_tokens)
        });
        // By what the application knows of them: in the database of another tenant the same id may be another token.
        let kept: Vec<String> = tokens.iter().filter_map(|token| Some(sha256_hex(token.split_once('|')?.1.as_bytes()))).collect();
        let marks = (1..=kept.len()).map(|at| format!("${at}")).collect::<Vec<_>>().join(", ");
        query_json(&format!("WITH gone AS (DELETE FROM {table} WHERE token IN ({marks}) RETURNING id) SELECT to_json(id)::text FROM gone"), kept)?;
        Ok(())
    }

    /// How a polymorphic column names a model.
    fn owner_name(class: &str) -> Result<String> {
        #[cfg(rust_data)]
        return Ok(data::morph_name(class)?.to_owned());
        #[cfg(not(rust_data))]
        Ok(class.to_owned())
    }

    fn bearer() -> Result<Option<String>> {
        let Some((user, abilities)) = STATE.with_borrow(|state| state.actor.clone()) else { return Ok(None) };
        if let Some((_, token)) = STATE.with_borrow(|state| state.token.clone()) {
            return Ok(Some(token));
        }
        let model = model(&user).ok_or("acting as a value that is not a model")?;
        let plain = random_text(40);
        let row = array![
            "tokenable_type" => owner_name(&model.class)?,
            "tokenable_id" => key(&user)?,
            "name" => "test",
            "token" => Text(sha256_hex(plain.as_bytes()).into_bytes()),
            "abilities" => abilities
        ];
        // Its row alone: the model of the application in Rust reads every column of the token, and not every table of
        // them has all, such as that of the central application beside those of its tenants.
        let known = info(crate::factories::TOKEN_MODEL)?;
        let token = if known.key_type == "int" {
            let mut row = by_name(array_items(row))?;
            row.extend([known.created_at, known.updated_at].into_iter().flatten().map(|column| (column.to_owned(), text(&now()))));
            insert(known.table, &row)?.into_iter().find(|(column, _)| column == known.key).map(|(_, id)| id).ok_or("a token without its key")?
        } else {
            key(&create(crate::factories::TOKEN_MODEL, &[], array_items(row))?)?
        };
        let id = string(&token)?;
        let bearer = format!("{id}|{plain}");
        STATE.with_borrow_mut(|state| state.token = Some((token, bearer.clone())));
        Ok(Some(bearer))
    }

    // --- Models and factories -------------------------------------------------

    /// What the application's PHP says of a model: factories.rs lists them.
    pub struct ModelInfo {
        pub class: &'static str,
        pub table: &'static str,
        pub key: &'static str,
        /// The column of `getRouteKey()`, unless the model writes that method.
        pub route_key: Option<&'static str>,
        /// "int" (incrementing), "uuid" (version 7), "ordered uuid", "uuid4", "ulid" or "string".
        pub key_type: &'static str,
        /// The columns that `replicate()` leaves out, and whether the model makes the value of each one by itself.
        pub replicated_without: &'static [(&'static str, bool)],
        pub created_at: Option<&'static str>,
        pub updated_at: Option<&'static str>,
        /// The column of its soft deletes, when it has them.
        pub deleted_at: Option<&'static str>,
        /// `$attributes`, as JSON.
        pub defaults: &'static [(&'static str, &'static str)],
        /// The belongsToMany relations: name, pivot table, foreign pivot key, related pivot key,
        /// parent key, related key, created_at and updated_at columns, and whether the pivot
        /// keeps timestamps.
        pub relations: &'static [(&'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str, bool)],
        /// The hasMany and hasOne relations: name, related model, foreign key, local key.
        pub children: &'static [(&'static str, &'static str, &'static str, &'static str)],
        /// The belongsTo relations: name, related model, foreign key, owner key.
        pub parents: &'static [(&'static str, &'static str, &'static str, &'static str)],
        /// The classes that it extends and the interfaces that it implements.
        pub ancestors: &'static [&'static str],
        /// The model's events with a listener of the application (an observer, a closure of the
        /// model): event, where. The helper `Model::event` runs in its place.
        pub events: &'static [(&'static str, &'static str)],
        /// The global scopes of the application and SoftDeletes, which the evaluator's queries
        /// don't apply.
        pub scopes: &'static [&'static str],
        /// The columns whose cast is PHP (`encrypted`, a cast class of the application), which the
        /// evaluator doesn't apply.
        pub php_casts: &'static [(&'static str, &'static str)],
        pub factory: Option<fn(&mut Faker) -> Result<Vec<(&'static str, Attr)>>>,
        pub states: &'static [(&'static str, fn(&mut Faker) -> Result<Vec<(&'static str, Attr)>>)],
    }

    /// A column of a factory's definition.
    pub enum Attr {
        Value(Value),
        /// `Customer::factory()`: the key of a new parent, unless the column is given.
        Parent(&'static str),
        /// PHP that has no Rust form yet: an error unless the column is given.
        Php(&'static str),
    }

    fn shorter(php: &str) -> String {
        if php.chars().count() > 140 { format!("{}...", php.chars().take(137).collect::<String>()) } else { php.to_owned() }
    }

    /// What says that PHP of a factory could not be read. A case that has to start again with
    /// another configuration says it as it is, or it would fail instead of starting.
    fn unread(error: Box<dyn std::error::Error>, what: &str, php: &str) -> Box<dyn std::error::Error> {
        if error.is::<Restart>() { error } else { format!("{what} with PHP that has no Rust form: {} ({error})", shorter(php)).into() }
    }

    pub fn info(class: &str) -> Result<&'static ModelInfo> {
        let class = class.trim_start_matches('\\');
        let models = crate::factories::MODELS;
        if let Some(info) = models.iter().find(|info| info.class == class) {
            return Ok(info);
        }
        // A step names the class as its file imports it.
        if let Some(info) = models.iter().find(|info| imports(info.class, class)) {
            return Ok(info);
        }
        let mut short = models.iter().filter(|info| !class.contains('\\') && super::rust_backend::short(info.class) == class);
        match (short.next(), short.next()) {
            (Some(info), None) => Ok(info),
            _ => Err(format!("no model {class} in factories.rs").into()),
        }
    }

    /// Whether the file of the case imports this class, which a step of it calls by its short name.
    fn imports(class: &str, name: &str) -> bool {
        !name.contains('\\') && short(class) == name && STATE.with_borrow(|state| state.uses.contains(&class))
    }

    /// A state of a factory: one of its methods with its arguments, or columns.
    #[derive(Clone)]
    pub enum Layer {
        /// The columns as the row takes them, and as the test gave them: a state reads those.
        Columns(Vec<(String, Value)>, Vec<(String, Value)>),
        /// Those of `->raw()`, which no cast changes.
        Raw(Vec<(String, Value)>),
        State(String, Vec<Value>),
        /// `->state(fn (array $attributes, $parent) => [...])`: what goes before the attributes, as a sequence does,
        /// and the model that a factory with `has()` makes the row of.
        Function(Value, Vec<Value>, Value),
    }

    /// A value that a factory works out once it knows the whole row: a function, or a parent that has no row yet.
    pub fn is_waiting(value: &Value) -> bool {
        matches!(value, Callback(_)) || value.plain_entry(&text("__factory")).is_some()
    }

    /// The parent that the definition of a factory asks for: a new one, unless `->recycle()` gave one.
    fn new_parent(class: &str) -> Result<Value> {
        #[cfg(rust_data)]
        return data::recycled_or_new(class);
        #[cfg(not(rust_data))]
        create(class, &[], Vec::new())
    }

    /// `Model::factory()->state()->create($attributes)` or, without a factory, `Model::create(...)`.
    pub fn create(class: &str, states: &[&str], attributes: Vec<(Value, Value)>) -> Result<Value> {
        // One that a helper makes while a factory makes its own knows nothing of that one's `->recycle()`.
        #[cfg(rust_data)]
        return data::recycling(Vec::new(), || insert_model(class, Some(states), attributes));
        #[cfg(not(rust_data))]
        insert_model(class, Some(states), attributes)
    }

    /// `Model::create([...])`: the given columns and the model's own defaults, without its factory.
    pub fn create_plain(class: &str, attributes: Vec<(Value, Value)>) -> Result<Value> {
        insert_model(class, None, attributes)
    }

    /// The name of a column, kept for the process: once each, however many rows have it.
    pub fn kept(name: String) -> &'static str {
        static NAMES: std::sync::Mutex<std::collections::BTreeSet<&'static str>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
        let mut names = NAMES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(known) = names.get(name.as_str()) {
            return known;
        }
        let name: &'static str = Box::leak(name.into_boxed_str());
        names.insert(name);
        name
    }

    /// The columns of a definition that the evaluator runs as it is written: `fn` columns wait for the others.
    pub fn written_definition(faker: &Faker, source: &'static str) -> Result<Vec<(&'static str, Attr)>> {
        let columns = super::rust_backend::php(source, Vec::new()).and_then(|function| invoke(&function, vec![faker.factory.clone()]))?;
        array_items(columns).into_iter().map(|(column, value)| Ok((kept(string(&column)?), Attr::Value(value)))).collect()
    }

    fn insert_model(class: &str, factory_states: Option<&[&str]>, attributes: Vec<(Value, Value)>) -> Result<Value> {
        #[cfg(rust_data)]
        return data::insert_model(class, factory_states.is_some(), factory_states.unwrap_or_default().iter().map(|state| data::Layer::State((*state).to_owned(), Vec::new())).collect(), attributes);
        #[cfg(not(rust_data))]
        make_row(class, factory_states.map(|states| states.iter().map(|state| Layer::State((*state).to_owned(), Vec::new())).collect()), attributes)
    }

    /// The row of a model made here, with its hooks from the helpers: `layers` are what the test gave to its
    /// factory, None without one.
    fn make_row(class: &str, layers: Option<Vec<Layer>>, attributes: Vec<(Value, Value)>) -> Result<Value> {
        let (row, stored) = new_row(class, layers, attributes)?;
        insert_row(info(class)?, row, &stored, true, None)
    }

    /// `Company::factory()` in a definition, with what its own `configure()` adds.
    fn new_factory(class: &str) -> Result<Value> {
        #[cfg(rust_data)]
        if data::is_configured(class)? {
            return data::static_call(class, "factory", &[])?.ok_or_else(|| format!("{class}::factory()").into());
        }
        Ok(array!["__factory" => list![class, list![], list![], Null]])
    }

    /// What a factory writes for a value of its attributes: a model or another factory gives its key.
    fn expanded(value: Value) -> Result<Value> {
        if is_model(&value) {
            return key(&value);
        }
        if value.plain_entry(&text("__factory")).is_none() {
            return Ok(value);
        }
        #[cfg(rust_data)]
        return key(&data::recycled_or_made(&value)?);
        #[cfg(not(rust_data))]
        key(&method(&value, &Expr::Literal(Null), "create", Vec::new())?)
    }

    /// The columns of that row, and those of them that are as the database has them already.
    #[allow(clippy::type_complexity)]
    fn new_row(class: &str, layers: Option<Vec<Layer>>, attributes: Vec<(Value, Value)>) -> Result<(Vec<(String, Value)>, Vec<(String, Value)>)> {
        let info = info(class)?;
        let mut row: Vec<(String, Value)> = Vec::new();
        for (column, json) in info.defaults {
            events::put(&mut row, column, default_of(column, json)?);
        }
        let given = by_name(attributes)?;
        let layers_given = layers.is_some();
        let mut definition = Vec::new();
        #[cfg(rust_data)]
        let factory = if layers.is_some() { data::factory_object(info)? } else { Null };
        #[cfg(not(rust_data))]
        let factory = Null;
        let mut faker = Faker { factory };
        match (&layers, info.factory) {
            (None, _) => {}
            (Some(_), Some(factory)) => definition.extend(factory(&mut faker)?.into_iter().map(|(column, attr)| (column.to_owned(), attr))),
            (Some(layers), None) if layers.is_empty() => {}
            _ => return Err(format!("{class} has no factory").into()),
        }
        let read = |php: &str, locals: &[(String, Value)]| {
            let code = std::iter::once(php).chain(locals.iter().map(|(name, _)| name.as_str())).collect::<Vec<_>>().join("\0");
            super::rust_backend::php(&code, locals.iter().map(|(_, value)| value.clone()).collect())
        };
        // A state's column replaces the definition's before any of them is evaluated: an
        // overridden closure or parent factory never runs.
        // The columns of a layer are as the database has them already.
        let mut written: Vec<(String, Value)> = Vec::new();
        // The same columns before a cast, which is what PHP gives to a function that reads them.
        let mut raw: Vec<(String, Value)> = Vec::new();
        for layer in layers.into_iter().flatten() {
            let (mut stored, mut before) = (Vec::new(), Vec::new());
            let changes: Vec<(String, Attr)> = match layer {
                Layer::State(state, arguments) if crate::factories::STATE_FUNCTIONS.iter().any(|(owner, name, _)| *owner == info.class && *name == state) => {
                    let (_, _, source) = crate::factories::STATE_FUNCTIONS.iter().find(|(owner, name, _)| *owner == info.class && *name == state).ok_or("a state")?;
                    let columns = super::rust_backend::php(source, Vec::new())
                        .and_then(|function| {
                            // One that a test gave as a date and as a text may be either.
                            let only = |is: bool| {
                                let given = |of: &Value, as_said: bool| STATE.with_borrow(|test| test.handed.iter().any(|(name, value, date)| *name == state && value == of && (*date == Some(is)) == as_said));
                                arguments.iter().filter(|value| given(value, true) && !given(value, false)).cloned().collect()
                            };
                            with_dates(only(true), only(false), || invoke(&function, arguments))
                        })
                        .map_err(|error| if is_refusal(&error.to_string()) { error } else { format!("needs PHP (the state {state} of the factory of {class}: {error})").into() })?;
                    array_items(columns).into_iter().map(|(column, value)| Ok((string(&column)?, Attr::Value(value)))).collect::<Result<_>>()?
                }
                Layer::State(state, arguments) => {
                    let (_, made) = info.states.iter().find(|(name, _)| *name == state).ok_or_else(|| format!("no state {state} in the factory of {class}"))?;
                    if !arguments.is_empty() {
                        return Err(format!("needs PHP (the state {state} of the factory of {class}, with arguments)").into());
                    }
                    made(&mut faker)?.into_iter().map(|(column, attr)| (column.to_owned(), attr)).collect()
                }
                Layer::Function(function, mut arguments, parent) => {
                    // It may read any column before it: PHP has their values by now, and a parent is still its factory.
                    let mut known = Vec::new();
                    let mut variables: Vec<(String, Value)> = Vec::new();
                    if faker.factory != Null {
                        variables.push(("this".to_owned(), faker.factory.clone()));
                    }
                    for (column, attr) in &mut definition {
                        let value = match attr {
                            Attr::Value(value) => value.clone(),
                            Attr::Parent(parent) => new_factory(parent)?,
                            Attr::Php(php) => {
                                let value = read(php, &variables)
                                    .map_err(|error| if is_refusal(&error.to_string()) { error } else { format!("needs PHP (the factory of {class}, whose state reads {column}: {error})").into() })?;
                                *attr = Attr::Value(value.clone());
                                value
                            }
                        };
                        // The variables of the definition, which its columns read.
                        match column.strip_prefix('$') {
                            Some(name) => variables.push((name.to_owned(), value)),
                            None => {
                                let given = raw.iter().find(|(name, _)| name == column).map(|(_, given)| given.clone());
                                known.push((text(column), given.unwrap_or(value)));
                            }
                        }
                    }
                    arguments.extend([Array(known), parent]);
                    let columns = invoke(&function, arguments)?;
                    array_items(columns).into_iter().map(|(column, value)| Ok((string(&column)?, Attr::Value(value)))).collect::<Result<_>>()?
                }
                Layer::Columns(columns, given) => {
                    let changes = columns.iter().map(|(column, value)| (column.clone(), Attr::Value(value.clone()))).collect();
                    stored = columns.into_iter().filter(|(_, value)| !is_waiting(value)).collect();
                    before = given;
                    changes
                }
                Layer::Raw(columns) => columns.into_iter().map(|(column, value)| (column, Attr::Value(value))).collect(),
            };
            for kept in [&mut written, &mut raw] {
                kept.retain(|(name, _)| !changes.iter().any(|(column, _)| column == name));
            }
            written.extend(stored);
            raw.extend(before);
            for (column, attr) in changes {
                match definition.iter_mut().find(|(name, _)| *name == column) {
                    Some(entry) => entry.1 = attr,
                    None => definition.push((column, attr)),
                }
            }
        }
        // A function gets the other attributes, with what those before it gave: a column that the test gives keeps the
        // place that it has in the definition.
        let order: Vec<String> = definition.iter().map(|(column, _)| column.clone()).collect();
        let mut waiting: Vec<(String, Attr)> = Vec::new();
        let mut replaced: Vec<String> = Vec::new();
        // The variables of the definition, which the PHP of its columns reads.
        let mut locals: Vec<(String, Value)> = Vec::new();
        if faker.factory != Null {
            locals.push(("this".to_owned(), faker.factory.clone()));
        }
        for (column, attr) in definition {
            if let Some(name) = column.strip_prefix('$') {
                let value = match attr {
                    Attr::Value(value) => value,
                    Attr::Parent(parent) => new_factory(parent)?,
                    Attr::Php(php) => read(php, &locals)
                        .map_err(|error| unread(error, &format!("the factory of {class} sets ${name}"), php))?,
                };
                locals.push((name.to_owned(), value));
                continue;
            }
            if given.iter().any(|(name, _)| *name == column) {
                written.retain(|(name, _)| *name != column);
                continue;
            }
            let value = match attr {
                Attr::Value(Callback(_)) => {
                    waiting.push((column, attr));
                    continue;
                }
                Attr::Value(value) => expanded(value)?,
                Attr::Parent(parent) => key(&new_parent(parent)?)?,
                Attr::Php(php) if php.trim_start().starts_with("fn") || php.trim_start().starts_with("function") => {
                    waiting.push((column, attr));
                    continue;
                }
                // Other PHP of the definition: `now()->addHour()`, evaluated as a step's.
                Attr::Php(php) => read(php, &locals)
                    .and_then(expanded)
                    .map_err(|error| unread(error, &format!("the factory of {class} sets {column}"), php))?,
            };
            events::put(&mut row, &column, value);
            replaced.push(column);
        }
        for (column, value) in given {
            if layers_given && matches!(value, Callback(_)) {
                waiting.push((column, Attr::Value(value)));
                continue;
            }
            events::put(&mut row, &column, expanded(value)?);
            replaced.push(column);
        }
        // What a function gets for a column is what the test gave to it, and the key of a model or of a factory.
        let known = |row: &[(String, Value)]| {
            let given = |column: &str| raw.iter().find(|(name, given)| name == column && !is_waiting(given) && !is_model(given)).map(|(_, given)| given.clone());
            events::columns(&row.iter().map(|(column, value)| (column.clone(), given(column).filter(|_| written.contains(&(column.clone(), value.clone()))).unwrap_or_else(|| value.clone()))).collect::<Vec<_>>())
        };
        waiting.sort_by_key(|(column, _)| order.iter().position(|known| known == column).unwrap_or(usize::MAX));
        for (column, attr) in waiting {
            let attributes = known(&row);
            let value = match attr {
                Attr::Php(php) => read(php, &locals)
                    .and_then(|function| invoke(&function, vec![attributes]))
                    .and_then(expanded)
                    .map_err(|error| unread(error, &format!("the factory of {class} sets {column}"), php))?,
                Attr::Value(function) => expanded(invoke(&function, vec![attributes])?)?,
                Attr::Parent(parent) => key(&new_parent(parent)?)?,
            };
            events::put(&mut row, &column, value);
            replaced.push(column);
        }
        // A default no definition, attribute or closure replaced is stored already (getAttributes());
        // a value set over it is raw input, cast even when it equals the default.
        let defaults: Vec<(String, Value)> = info
            .defaults
            .iter()
            .filter(|(column, _)| !replaced.iter().any(|name| name == column))
            .map(|(column, json)| Ok(((*column).to_owned(), default_of(column, json)?)))
            .chain(written.into_iter().map(Ok))
            .collect::<Result<_>>()?;
        Ok((row, defaults))
    }

    /// The tail of every insert of a model (a factory's, `Model::create`, `save()` of a new one):
    /// its key and timestamps when missing, the saving and creating hooks (`events`), the cast of
    /// each column not `stored` already, the row in, and the model saved: `target` in place, else
    /// a new one.
    fn insert_row(info: &ModelInfo, mut row: Vec<(String, Value)>, stored: &[(String, Value)], events: bool, target: Option<&Value>) -> Result<Value> {
        let set = |row: &mut Vec<(String, Value)>, column: &str, value: Value| {
            if !row.iter().any(|(name, _)| name == column) {
                row.push((column.to_owned(), value));
            }
        };
        let stamp = |row: &mut Vec<(String, Value)>| -> Result<()> {
            #[cfg(rust_data)]
            let now = text(&data::stored_time(info, laravel::now().timestamp())?);
            #[cfg(not(rust_data))]
            let now = text(&now());
            for column in [info.created_at, info.updated_at].into_iter().flatten().filter(|_| events::stamps(target)) {
                set(row, column, now.clone());
            }
            Ok(())
        };
        let mut stored = stored.to_vec();
        let mut value = target.cloned();
        // The hooks of a helper get no model, as a new one has no row yet, and the key even before `creating`. Eloquent
        // only dates the row after them.
        if ["saving", "creating"].iter().any(|event| helper(&format!("{}::{event}", short(info.class))).is_some()) {
            identify(info, &mut row);
        }
        for event in if events { &["saving", "creating"][..] } else { &[] } {
            if *event == "creating" {
                identify(info, &mut row);
            }
            if !events::before(info, event, &mut row, &mut stored, &mut value)? {
                return match value {
                    Some(value) => Ok(value),
                    None => unsaved(info, row),
                };
            }
        }
        identify(info, &mut row);
        stamp(&mut row)?;
        events::cast(info, &mut row, &mut stored)?;
        let attributes = insert(info.table, &row)?;
        let value = value.unwrap_or_else(|| remember(Model { class: info.class.to_owned(), original: Vec::new(), attributes: Vec::new(), exists: false }));
        events::written(&value, &row, attributes)?;
        if events {
            events::after(info, "created", &value)?;
            events::after(info, "saved", &value)?;
        }
        events::synced(&value);
        Ok(value)
    }

    /// The key of a new row that the model makes itself, which its `creating` listeners read.
    fn identify(info: &ModelInfo, row: &mut Vec<(String, Value)>) {
        if info.key.is_empty() || row.iter().any(|(name, _)| name == info.key) {
            return;
        }
        if let Some(key) = unique_id(info) {
            row.push((info.key.to_owned(), text(&key)));
        }
    }

    /// What newUniqueId() of the model gives, for one whose key the database doesn't make.
    pub fn unique_id(info: &ModelInfo) -> Option<String> {
        match info.key_type {
            "uuid" => Some(uuid7()),
            "ordered uuid" => Some(ordered_uuid()),
            "uuid4" => Some(uuid4()),
            "ulid" => Some(laravel::str::ulid().to_string()),
            _ => None,
        }
    }

    /// The entries of an array by the text of their keys.
    fn by_name(entries: Vec<(Value, Value)>) -> Result<Vec<(String, Value)>> {
        entries.into_iter().map(|(name, value)| Ok((string(&name)?, value))).collect()
    }

    /// Insert a row, PostgreSQL turning each JSON value into its column's type, and read it back.
    pub fn insert(name: &str, row: &[(String, Value)]) -> Result<Vec<(String, Value)>> {
        #[cfg(rust_data)]
        // The model of PHP keeps the DB::raw() as its attribute until it is read again.
        for (_, value) in row {
            if language::sql_of(value)?.is_some() {
                return Err("needs PHP (a model written with a DB::raw())".into());
            }
        }
        let columns: Vec<String> = row.iter().map(|(column, _)| quote(column)).collect::<Result<_>>()?;
        let table = quote(name)?;
        let list = columns.join(", ");
        let json = json_text(&Array(row.iter().map(|(column, value)| (text(column), written(name, column, value))).collect()))?;
        let sql = format!(
            "INSERT INTO {table} AS t ({list}) SELECT {list} FROM json_populate_record(NULL::{table}, $1::json) RETURNING row_to_json(t)::text"
        );
        let mut rows = query_json(&sql, vec![json])?;
        as_columns(name, &mut rows)?;
        let Some(Array(attributes)) = rows.into_iter().next() else { return Err(format!("the insert into {table} returned nothing").into()) };
        by_name(attributes)
    }

    // --- Casts of PHP: encrypted, and the application's cast classes ------------------------

    /// Laravel's encrypter with the key and cipher of the PHP tests (phpunit.xml, .env.testing), so
    /// what Rust writes PHP decrypts and the other way round.
    fn encrypter() -> Result<laravel::crypt::Encrypter> {
        let key = crate::php_env::APP_KEY.ok_or("needs PHP (the PHP tests set no APP_KEY to encrypt with)")?;
        encrypter_of(key.as_bytes(), crate::php_env::APP_CIPHER.unwrap_or("AES-256-CBC")).map_err(|error| format!("the APP_KEY of the PHP tests: {error}").into())
    }

    /// `new Encrypter($key, $cipher)`, with the names that PHP gives to the ciphers.
    fn encrypter_of(key: &[u8], cipher: &str) -> Result<laravel::crypt::Encrypter> {
        use laravel::crypt::Cipher;
        let cipher = match cipher.to_ascii_lowercase().as_str() {
            "aes-128-cbc" => Cipher::Aes128Cbc,
            "aes-128-gcm" => Cipher::Aes128Gcm,
            "aes-256-gcm" => Cipher::Aes256Gcm,
            _ => Cipher::Aes256Cbc,
        };
        laravel::crypt::Encrypter::new(key, cipher).map_err(|error| error.to_string().into())
    }

    /// `Crypt::encryptString()` of the PHP tests.
    pub fn encrypt_string(value: &str) -> Result<String> {
        encrypter()?.encrypt_string(value).map_err(|error| error.to_string().into())
    }

    /// `Crypt::decryptString()` of the PHP tests.
    pub fn decrypt_string(payload: &str) -> Result<String> {
        encrypter()?.decrypt_string(payload).map_err(|error| format!("DecryptException: {error}").into())
    }

    /// What the helper of a cast gets: the value, the column, what the row stores so far and the parameters of the cast.
    fn cast_args(cast: &str, column: &str, value: Value, row: &[(String, Value)]) -> Vec<Value> {
        let row = Array(row.iter().map(|(column, value)| (text(column), value.clone())).collect());
        let parameters = cast.split_once(':').map_or("", |(_, parameters)| parameters);
        let parameters = parameters.split(',').filter(|parameter| !parameter.is_empty()).map(text);
        [value, text(column), row].into_iter().chain(parameters).collect()
    }

    /// The enum of `AsEnumCollection::of(Status::class)` and of `AsEnumArrayObject::of(Status::class)`.
    #[cfg(rust_data)]
    pub fn enums_of(cast: &str) -> Option<&str> {
        let (class, of) = cast.split_once(':')?;
        let class = class.strip_prefix("Illuminate\\Database\\Eloquent\\Casts\\")?;
        (matches!(class, "AsEnumCollection" | "AsEnumArrayObject") && !of.contains(',')).then_some(of)
    }

    /// What the get() or the set() of a cast of the application says, whose PHP reads no more than the value and the row.
    /// None for another one, and for one that the project has a helper for.
    fn cast_in_php(info: &ModelInfo, cast: &str, method: &str, column: &str, value: &Value, row: &[(String, Value)]) -> Result<Option<Value>> {
        let named = format!("{}::{method}", short(cast));
        let Some((_, kind, code)) = crate::factories::CAST_METHODS.iter().find(|(name, ..)| name.strip_suffix(method).and_then(|name| name.strip_suffix("::")) == Some(cast)) else { return Ok(None) };
        if helper(&named).is_some() {
            return Ok(None);
        }
        let refused = |why: &str| format!("needs PHP ({}->{column} has the cast {}, {why}: a helper `{named}` gets the value, the column and the row)", short(info.class), short(cast));
        // A column of JSON comes as its value, and PHP gets a text, whose spaces are the database's.
        let mut args = cast_args(cast, column, value.clone(), row);
        if method == "get" && matches!(value, Array(_)) {
            let name = code.split_once('$').map_or("", |(_, rest)| rest.split(|letter: char| !letter.is_alphanumeric() && letter != '_').next().unwrap_or_default());
            let reads = code.matches(&format!("${name}")).count().saturating_sub(1);
            let only = [format!("json_decode(${name}"), format!("${name} === null"), format!("is_null(${name})")].iter().map(|read| code.matches(read.as_str()).count()).sum::<usize>();
            if reads != only {
                return Err(refused("whose get() reads the text of a column of JSON").into());
            }
            args[0] = text(&json_text(value)?);
        }
        if method == "get" && code.split_once(") ").is_some_and(|(_, body)| body.contains("$attributes")) && row.iter().any(|(_, value)| matches!(value, Array(_))) {
            return Err(refused("whose get() reads the row, which has a column of JSON").into());
        }
        let given = php(code, Vec::new()).and_then(|function| invoke(&function, args));
        let given = given.map_err(|error| if speaks_for_itself(&*error) { error } else { refused(&format!("whose {method}() fails here, {error}")).into() })?;
        let fits = match &given {
            Null => kind.starts_with('?'),
            Bool(_) => kind.ends_with("bool"),
            Int(_) => kind.ends_with("int"),
            Float(_) => kind.ends_with("float"),
            Text(_) => kind.ends_with("string"),
            // An array that set() gives has the values of several columns.
            Array(_) => kind.ends_with("array") && method == "get",
            _ => false,
        };
        if method == "set" && given == text("null") {
            return Err(refused("whose set() gives the null of JSON").into());
        }
        if fits { Ok(Some(given)) } else { Err(refused(&format!("whose {method}() gives {} and says {kind}", shown(&given))).into()) }
    }

    /// The value a column with a cast of PHP stores: `encrypted` and `encrypted:array` (JSON) are
    /// Laravel's; a cast class is the helper `Class::set`, given what `cast_args` says.
    fn cast_set(info: &ModelInfo, column: &str, value: Value, row: &[(String, Value)]) -> Result<Value> {
        #[cfg(rust_data)]
        if !info.php_casts.iter().any(|(name, cast)| *name == column && !cast.starts_with("encrypted")) {
            return data::cast_set(info, column, value, row);
        }
        let Some(&(_, cast)) = info.php_casts.iter().find(|(name, _)| *name == column) else { return Ok(value) };
        if let Some(stored) = cast_in_php(info, cast, "set", column, &value, row)? {
            return Ok(stored);
        }
        if value == Null {
            return Ok(Null);
        }
        let cast = cast.strip_prefix("inbound:").unwrap_or(cast);
        match cast.split_once(':').map_or(cast, |(kind, _)| kind) {
            "encrypted" if cast == "encrypted" => Ok(text(&encrypt_string(&string(&value)?)?)),
            "encrypted" => {
                let json = json_text(&value)?;
                Ok(text(&encrypt_string(&json)?))
            }
            // Laravel's own: the JSON of an array, or of an object that has one.
            "Illuminate\\Database\\Eloquent\\Casts\\AsArrayObject" | "Illuminate\\Database\\Eloquent\\Casts\\AsCollection" if !cast.contains(':') => {
                Ok(text(&json_text(&array_object(&value).unwrap_or(value))?))
            }
            #[cfg(rust_data)]
            _ if enums_of(cast).is_some() => Ok(text(&json_text(&data::cases_in(enums_of(cast).unwrap_or_default(), value)?)?)),
            class => match helper(&format!("{}::set", short(class))) {
                Some(set) => set(cast_args(cast, column, value, row)),
                None => laravel_data::stored(cast, &value)?.ok_or_else(|| format!("needs PHP ({}->{column} has the cast {}, which has no Rust helper `{}::set`, which gets the value, the column and the row)", short(info.class), short(class), short(class)).into()),
            },
        }
    }

    /// What `$model->column` reads for a column with a cast of PHP.
    fn cast_get(info: &ModelInfo, column: &str, value: Value, row: &[(String, Value)]) -> Result<Value> {
        #[cfg(rust_data)]
        if !info.php_casts.iter().any(|(name, cast)| *name == column && !cast.starts_with("encrypted")) {
            return data::cast_get(info, column, value, row);
        }
        let Some(&(_, cast)) = info.php_casts.iter().find(|(name, _)| *name == column) else { return Ok(value) };
        // A cast that only sets (CastsInboundAttributes): PHP reads the stored value.
        if cast.starts_with("inbound:") {
            return Ok(value);
        }
        if value == Null && !reads_null(cast) {
            return Ok(laravel_data::read(cast, &value)?.unwrap_or(Null));
        }
        match cast.split_once(':').map_or(cast, |(kind, _)| kind) {
            "encrypted" if cast == "encrypted" => Ok(text(&decrypt_string(&string(&value)?)?)),
            "encrypted" => parse_json(decrypt_string(&string(&value)?)?.as_bytes()).ok_or_else(|| format!("{column} holds no JSON").into()),
            // Both are arrays here, so that a write to one of their keys is a write to the model.
            "Illuminate\\Database\\Eloquent\\Casts\\AsArrayObject" | "Illuminate\\Database\\Eloquent\\Casts\\AsCollection" if !cast.contains(':') => {
                let read = if let Text(json) = &value { parse_json(json) } else { Some(value) };
                Ok(read.filter(|read| matches!(read, Array(_))).unwrap_or(Null))
            }
            // The same with cases in it: PHP throws for a value that no case has.
            #[cfg(rust_data)]
            _ if enums_of(cast).is_some() => match if let Text(json) = &value { parse_json(json) } else { Some(value) } {
                Some(read @ Array(_)) => data::cases_in(enums_of(cast).unwrap_or_default(), read),
                _ => Ok(Null),
            },
            class => match helper(&format!("{}::get", short(class))) {
                Some(get) => get(cast_args(cast, column, value, row)),
                None if cast_in_php(info, cast, "get", column, &value, row)?.is_some() => Ok(cast_in_php(info, cast, "get", column, &value, row)?.unwrap_or(Null)),
                None => laravel_data::read(cast, &value)?.ok_or_else(|| format!("needs PHP ({}->{column} has the cast {}, which has no Rust helper `{}::get`, which gets the value, the column and the row)", short(info.class), short(class), short(class)).into()),
            },
        }
    }

    /// Whether this cast of the application may give something for a column without a value.
    fn reads_null(cast: &str) -> bool {
        crate::factories::CASTS_OF_NULL.contains(&cast.split_once(':').map_or(cast, |(class, _)| class))
    }

    /// What a model has in a column before anything is given to it. Not every value of PHP has a JSON.
    fn default_of(column: &str, json: &str) -> Result<Value> {
        parse_json(json.as_bytes()).ok_or_else(|| format!("needs PHP (the default of the column {column})").into())
    }

    /// A model not saved yet (`new Model([...])`, `->relation()->make([...])`): the model's
    /// defaults, under the given attributes cast as a setter casts them, as PHP's model has them.
    fn unsaved(info: &ModelInfo, attributes: Vec<(String, Value)>) -> Result<Value> {
        let mut all: Vec<(String, Value)> = info.defaults.iter().map(|(column, json)| Ok(((*column).to_owned(), default_of(column, json)?))).collect::<Result<_>>()?;
        for (column, value) in attributes {
            #[cfg(rust_data)]
            if let Some(columns) = data::mutated(info, None, &column, &value, &all)? {
                columns.into_iter().for_each(|(column, value)| events::put(&mut all, &column, value));
                continue;
            }
            let value = cast_set(info, &column, value, &all)?;
            events::put(&mut all, &column, value);
        }
        Ok(remember(Model { class: info.class.to_owned(), attributes: all, exists: false, original: Vec::new() }))
    }

    /// fill / forceFill / `$model->x = `: each attribute set as stored, its cast applied once,
    /// here; `save()` writes the ones that differ from the row.
    pub fn fill(value: &Value, changes: &[(Value, Value)]) -> Result<()> {
        let mut found = model(value).ok_or("expected a model")?;
        let info = info(&found.class)?;
        for (column, change) in changes {
            let name = string(column)?;
            #[cfg(rust_data)]
            if let Some(columns) = data::mutated(info, Some(value), &name, change, &found.attributes)? {
                columns.into_iter().for_each(|(column, value)| events::put(&mut found.attributes, &column, value));
                continue;
            }
            #[cfg(rust_data)]
            data::gets(&name, change);
            #[cfg(rust_data)]
            let translated = packages::translated(info, &name, found.attributes.iter().find(|(other, _)| *other == name).map(|(_, value)| value), change)?;
            #[cfg(not(rust_data))]
            let translated = None;
            let stored = match translated {
                Some(stored) => stored,
                None => cast_set(info, &name, change.clone(), &found.attributes)?,
            };
            events::put(&mut found.attributes, &name, stored);
        }
        replace(value, found);
        Ok(())
    }

    /// The attributes that differ from the row: Eloquent's getDirty().
    fn dirty(found: &Model) -> Result<Vec<(String, Value)>> {
        let info = info(&found.class)?;
        Ok(found
            .attributes
            .iter()
            .filter(|(column, value)| found.original.iter().find(|(name, _)| name == column).is_none_or(|(_, before)| !equivalent(info, column, before, value, &found.attributes)))
            .cloned()
            .collect())
    }

    /// Eloquent's originalIsEquivalent: the same value, or, for a column without a PHP cast, two
    /// numbers with the same PHP string (`1` and `'1'`, `1.5` and `'1.5'`, not `1.0E-5` and `'0.00001'`).
    fn equivalent(info: &ModelInfo, column: &str, before: &Value, value: &Value, row: &[(String, Value)]) -> bool {
        #[cfg(rust_data)]
        return data::equivalent(info, column, before, value, row);
        before == value
            || (!info.php_casts.iter().any(|(name, _)| *name == column)
                && before.numeric()
                && value.numeric()
                && string(before).ok().is_some_and(|before| string(value).ok().as_deref() == Some(before.as_str())))
    }

    /// The key of the model's row: the one it was read with, even when a new key is filled.
    fn row_key(value: &Value) -> Result<Value> {
        let found = model(value).ok_or("expected a model")?;
        let key = key_name(info(&found.class)?)?;
        match found.original.iter().find(|(name, _)| name == key) {
            Some((_, saved)) if found.exists => Ok(saved.clone()),
            _ => self::key(value),
        }
    }

    /// `$model->save()` (`events`) or `->saveQuietly()`, as Eloquent's: a new model's row goes
    /// in; a saved one's dirty attributes are written, and nothing when none is. A failed write
    /// leaves the model as it was, its changes still dirty.
    /// False when a listener stops it.
    pub fn save(value: &Value, events: bool) -> Result<bool> {
        #[cfg(rust_data)]
        return data::save(value, events);
        #[cfg(not(rust_data))]
        write_row(value, events)
    }

    /// The write of `save()` made here, with its hooks from the helpers.
    fn write_row(value: &Value, events: bool) -> Result<bool> {
        let found = model(value).ok_or("expected a model")?;
        let info = info(&found.class)?;
        if !found.exists {
            insert_row(info, found.attributes.clone(), &found.attributes, events, Some(value))?;
            return Ok(model(value).is_some_and(|found| found.exists));
        }
        let mut stored = dirty(&found)?;
        let mut row = stored.clone();
        let mut target = Some(value.clone());
        if events && !events::before(info, "saving", &mut row, &mut stored, &mut target)? {
            return Ok(false);
        }
        if row.is_empty() {
            if events {
                events::after(info, "saved", value)?;
                events::synced(value);
            }
            return Ok(true);
        }
        if events && !events::before(info, "updating", &mut row, &mut stored, &mut target)? {
            return Ok(false);
        }
        events::cast(info, &mut row, &mut stored)?;
        if let Some(updated) = info.updated_at.filter(|_| events::stamps(Some(value))) {
            if !row.iter().any(|(name, _)| name == updated) {
                let stamp = cast_set(info, updated, text(&now()), &row)?;
                row.push((updated.to_owned(), stamp));
            }
        }
        if row.is_empty() {
            return Ok(true);
        }
        let table = quote(info.table)?;
        let assignments: Vec<String> = row.iter().map(|(column, _)| Ok(format!("{0} = r.{0}", quote(column)?))).collect::<Result<_>>()?;
        let json = json_text(&Array(row.iter().map(|(column, value)| (text(column), written(info.table, column, value))).collect()))?;
        let key_json = json_text(&row_key(value)?)?;
        let sql = format!(
            "UPDATE {table} AS t SET {} FROM json_populate_record(NULL::{table}, $1::json) AS r WHERE t.{key}::text = ($2::json #>> '{{}}') RETURNING row_to_json(t)::text",
            assignments.join(", "),
            key = quote(key_name(info)?)?
        );
        let mut rows = query_json(&sql, vec![json, key_json])?;
        as_columns(info.table, &mut rows)?;
        if let Some(Array(attributes)) = rows.into_iter().next() {
            events::written(value, &row, by_name(attributes)?)?;
        }
        #[cfg(all(rust_data, not(php_application)))]
        steps::tell_update(info.table, (key_name(info)?, &row_key(value)?), &row, None)?;
        if events {
            events::after(info, "updated", value)?;
            events::after(info, "saved", value)?;
        }
        events::synced(value);
        Ok(true)
    }

    /// `$model->delete()`, or `->forceDelete()`, made here, with its hooks from the helpers.
    fn delete_row(target: &Value, force: bool) -> Result<Value> {
        let found = model(target).ok_or("expected a model")?;
        let info = info(&found.class)?;
        if force && !events::after(info, "forceDeleting", target)? {
            return Ok(Bool(false));
        }
        let forcing = force.then(|| events::Forcing::of(target));
        if !events::after(info, "deleting", target)? {
            return Ok(Bool(false));
        }
        let soft = info.deleted_at.filter(|_| !force);
        let table = quote(info.table)?;
        let column = quote(key_name(info)?)?;
        let gone = if let Some(deleted) = soft {
            let deleted = quote(deleted)?;
            let stamp = info.updated_at.map(|updated| quote(updated).map(|updated| format!(", {updated} = CAST($2 AS timestamp)"))).transpose()?.unwrap_or_default();
            let sql = format!("WITH gone AS (UPDATE {table} SET {deleted} = CAST($2 AS timestamp){stamp} WHERE {column}::text = $1 RETURNING 1) SELECT to_json(count(*))::text FROM gone");
            query_json(&sql, vec![string(&row_key(target)?)?, now()])?
        } else {
            let sql = format!("WITH gone AS (DELETE FROM {table} WHERE {column}::text = $1 RETURNING 1) SELECT to_json(count(*))::text FROM gone");
            query_json(&sql, vec![string(&row_key(target)?)?])?
        };
        if gone.first() == Some(&Int(0)) {
            return Ok(Bool(false));
        }
        if soft.is_some() {
            refresh(target)?;
            events::after(info, "trashed", target)?;
        } else {
            replace(target, Model { exists: false, ..model(target).ok_or("expected a model")? });
        }
        events::after(info, "deleted", target)?;
        drop(forcing);
        if force {
            events::after(info, "forceDeleted", target)?;
        }
        Ok(Bool(true))
    }

    /// `$model->update([...])`: fill and save, with its events.
    pub fn update(value: &Value, changes: &[(Value, Value)]) -> Result<bool> {
        fill(value, changes)?;
        save(value, true)
    }

    /// `$model->refresh()`: its attributes as the database has them now.
    pub fn refresh(value: &Value) -> Result<Value> {
        #[cfg(rust_data)]
        return data::refresh(value);
        let mut found = model(value).ok_or("expected a model")?;
        let info = info(&found.class)?;
        let key_json = json_text(&row_key(value)?)?;
        let sql = format!("SELECT row_to_json(t)::text FROM {} AS t WHERE t.{}::text = ($1::json #>> '{{}}')", quote(info.table)?, quote(key_name(info)?)?);
        let mut rows = query_json(&sql, vec![key_json])?;
        as_columns(info.table, &mut rows)?;
        let Some(Array(attributes)) = rows.into_iter().next() else { return Ok(Null) };
        found.attributes = by_name(attributes)?;
        found.original = found.attributes.clone();
        replace(value, found);
        Ok(value.clone())
    }

    /// Whether the model declares `$model->name()` as a relation.
    fn has_relation(target: &Value, name: &str) -> Result<bool> {
        let Some(found) = model(target) else { return Ok(false) };
        let info = info(&found.class)?;
        Ok(info.children.iter().any(|entry| entry.0 == name) || info.parents.iter().any(|entry| entry.0 == name) || is_many_to_many(info, name))
    }

    /// Whether a model has its rows of a relation in a pivot.
    fn is_many_to_many(info: &ModelInfo, relation: &str) -> bool {
        #[cfg(rust_data)]
        return data::joined(info, relation).is_some();
        #[cfg(not(rust_data))]
        info.relations.iter().any(|entry| entry.0 == relation)
    }

    /// Whether `relation_method` has what `$model->relation()->name()` writes.
    #[cfg(rust_data)]
    fn writes_relation(target: &Value, relation: &str, name: &str) -> Result<bool> {
        let Some(found) = model(target) else { return Ok(false) };
        let info = info(&found.class)?;
        Ok(match name {
            "create" | "make" => info.children.iter().any(|entry| entry.0 == relation),
            "associate" => info.parents.iter().any(|entry| entry.0 == relation) || data::is_morph_to(info, relation),
            "attach" | "detach" | "sync" | "syncWithoutDetaching" | "updateExistingPivot" => is_many_to_many(info, relation),
            _ => false,
        })
    }

    /// The model and the name of `$model->relation()`, a value: `["__relation" => [model, name]]`.
    fn relation_parts(target: &Value) -> Option<(Value, String)> {
        let Some(Array(parts)) = target.plain_entry(&text("__relation")) else { return None };
        let [(_, parent), (_, relation)] = parts.as_slice() else { return None };
        Some((parent.clone(), string(relation).ok()?))
    }

    /// What the helper `Model->relation` answers for `$model->relation()`; any other value as it is.
    fn related(target: Value) -> Result<Value> {
        let Some((parent, relation)) = relation_parts(&target) else { return Ok(target) };
        let class = model(&parent).ok_or("expected a model")?.class;
        match helper(&format!("{}->{relation}", short(&class))) {
            Some(helper) => helper(vec![parent]),
            #[cfg(rust_data)]
            None => data::relation_query(&parent, &relation)?.ok_or_else(|| format!("->{relation}() of {class}").into()),
            #[cfg(not(rust_data))]
            None => Err(format!("->{relation}() of {class}").into()),
        }
    }

    /// The writes of `$model->relation()`; what reads it goes to the helper `Model->relation`.
    fn relation_method(target: &Value, source: &Expr, name: &str, args: Vec<Value>) -> Result<Value> {
        let (parent, relation) = relation_parts(target).ok_or("expected a relation")?;
        let info = info(&model(&parent).ok_or("expected a model")?.class)?;
        if let ("create" | "make", Some(&(_, class, foreign, local))) = (name, info.children.iter().find(|child| child.0 == relation)) {
            let mut attributes = match args.as_slice() {
                [] => Vec::new(),
                [Array(attributes)] => attributes.clone(),
                _ => return Err(format!("->{relation}()->{name}() with these arguments").into()),
            };
            attributes.push((text(foreign), attribute(&parent, local)?));
            // make(): a model not saved yet; create(): the model's defaults, not its factory.
            if name == "make" {
                let attributes = by_name(attributes)?;
                return unsaved(self::info(class)?, attributes);
            }
            return create_plain(class, attributes);
        }
        #[cfg(rust_data)]
        if let ("getRelated" | "getForeignKeyName" | "getOwnerKeyName" | "getLocalKeyName" | "getRelationName", []) = (name, args.as_slice()) {
            if let Some(said) = data::relation_says(info, &relation, name)? {
                return Ok(said);
            }
        }
        // ->associate($parent): the foreign key of a belongsTo.
        if let ("associate", Some(&(_, _, foreign, owner))) = (name, info.parents.iter().find(|entry| entry.0 == relation)) {
            let owner_key = match args.first() {
                None | Some(Null) => Null,
                // Its key alone.
                Some(key @ (Int(_) | Text(_))) => key.clone(),
                Some(owner_model) => attribute(owner_model, owner)?,
            };
            method(&parent, source, "forceFill", vec![array![foreign => owner_key]])?;
            associated(&parent, &relation, args.first());
            return Ok(parent);
        }
        #[cfg(rust_data)]
        if let ("associate", [owner]) = (name, args.as_slice()) {
            if let Some(columns) = data::associated(info, &relation, owner)? {
                method(&parent, source, "forceFill", vec![Array(columns)])?;
                associated(&parent, &relation, Some(owner));
                return Ok(parent);
            }
        }
        if matches!(name, "attach" | "detach" | "sync" | "syncWithoutDetaching" | "updateExistingPivot") && is_many_to_many(info, &relation) {
            return pivot(&parent, &relation, name, &args);
        }
        method(&related(target.clone())?, source, name, args)
    }

    /// The relation is the owner that associate() got, saved or not: Laravel's setRelation(). A key alone leaves it to be read.
    fn associated(parent: &Value, relation: &str, owner: Option<&Value>) {
        match owner {
            Some(owner) if *owner != Null && !is_model(owner) => events::forget(parent, relation),
            owner => events::relate(parent, relation, owner.cloned().unwrap_or(Null), false),
        }
    }

    /// $model->relation()->attach/detach/sync/syncWithoutDetaching(...) on a belongsToMany pivot.
    pub fn pivot(parent: &Value, relation: &str, operation: &str, args: &[Value]) -> Result<Value> {
        #[cfg(rust_data)]
        return data::pivot(parent, relation, operation, args);
        let found = model(parent).ok_or("expected a model")?;
        let info = info(&found.class)?;
        let Some(&(_, table, foreign, related, parent_key, related_key, created, updated, timestamps)) =
            info.relations.iter().find(|entry| entry.0 == relation)
        else {
            return Err(format!("->{relation}() of {} is not a belongsToMany relation", found.class).into());
        };
        let owner = attribute(parent, parent_key)?;
        // The ids, each with its pivot attributes: 5, $model, [5, 6], [5 => ['role' => 'x']].
        let mut ids: Vec<(Value, Vec<(Value, Value)>)> = Vec::new();
        let extra = match args.get(1) {
            Some(Array(extra)) => extra.clone(),
            _ => Vec::new(),
        };
        let related_id = |value: &Value| -> Result<Value> { if is_model(value) { attribute(value, related_key) } else { Ok(value.clone()) } };
        match args.first() {
            None | Some(Null) => {}
            Some(Array(items)) => {
                for (key, item) in items {
                    match item {
                        Array(attributes) if !is_model(item) => ids.push((key.clone(), attributes.clone())),
                        _ => ids.push((related_id(item)?, extra.clone())),
                    }
                }
            }
            Some(value) => ids.push((related_id(value)?, extra.clone())),
        }
        let pivot = quote(table)?;
        let (foreign_column, related_column) = (quote(foreign)?, quote(related)?);
        let delete = |only: Option<&[Value]>| -> Result<()> {
            let ids = answers::list_of(only.unwrap_or_default().iter().map(json_value));
            let json = json_text(&array![foreign => json_value(&owner), "ids" => ids])?;
            let filter = match only {
                Some(_) => format!(" AND t.{related_column}::text IN (SELECT jsonb_array_elements_text(($1::jsonb)->'ids'))"),
                None => String::new(),
            };
            query_json(&format!("WITH gone AS (DELETE FROM {pivot} AS t USING json_populate_record(NULL::{pivot}, $1::json) AS w WHERE t.{foreign_column} = w.{foreign_column}{filter} RETURNING 1) SELECT to_json(count(*))::text FROM gone"), vec![json])?;
            Ok(())
        };
        let attach = |ids: &[(Value, Vec<(Value, Value)>)]| -> Result<()> {
            for (id, attributes) in ids {
                let mut row = vec![(foreign.to_owned(), owner.clone()), (related.to_owned(), id.clone())];
                for (column, value) in attributes {
                    row.push((string(column)?, value.clone()));
                }
                if timestamps {
                    for column in [created, updated] {
                        if !column.is_empty() && !row.iter().any(|(name, _)| name == column) {
                            row.push((column.to_owned(), text(&now())));
                        }
                    }
                }
                insert(table, &row)?;
            }
            Ok(())
        };
        let existing = || -> Result<Vec<Value>> {
            let json = json_text(&array![foreign => json_value(&owner)])?;
            query_json(&format!("SELECT to_json(t.{related_column})::text FROM {pivot} AS t, json_populate_record(NULL::{pivot}, $1::json) AS w WHERE t.{foreign_column} = w.{foreign_column}"), vec![json])
        };
        match operation {
            "attach" => attach(&ids)?,
            "detach" => {
                let only: Vec<Value> = ids.iter().map(|(id, _)| id.clone()).collect();
                delete(if args.is_empty() || args[0] == Null { None } else { Some(&only) })?;
            }
            "sync" | "syncWithoutDetaching" => {
                let had: Vec<String> = existing()?.iter().map(string).collect::<Result<_>>()?;
                let wanted: Vec<String> = ids.iter().map(|(id, _)| string(id)).collect::<Result<_>>()?;
                // sync($ids, false) detaches nothing, as syncWithoutDetaching.
                let detaching = operation == "sync" && args.get(1) != Some(&Bool(false));
                // The pivot attributes of an id already attached are updated.
                for (id, attributes) in ids.iter().filter(|(id, attributes)| !attributes.is_empty() && had.contains(&string(id).unwrap_or_default())) {
                    let mut row = by_name(attributes.clone())?;
                    if timestamps && !updated.is_empty() && !row.iter().any(|(name, _)| name == updated) {
                        row.push((updated.to_owned(), text(&now())));
                    }
                    let assignments: Vec<String> = row.iter().map(|(column, _)| Ok(format!("{0} = r.{0}", quote(column)?))).collect::<Result<_>>()?;
                    let mut values: Vec<(Value, Value)> = row.iter().map(|(column, value)| (text(column), written(table, column, value))).collect();
                    values.push((text(foreign), json_value(&owner)));
                    values.push((text(related), json_value(id)));
                    let json = json_text(&Array(values))?;
                    query_json(&format!("WITH changed AS (UPDATE {pivot} AS t SET {} FROM json_populate_record(NULL::{pivot}, $1::json) AS r WHERE t.{foreign_column} = r.{foreign_column} AND t.{related_column} = r.{related_column} RETURNING 1) SELECT to_json(count(*))::text FROM changed", assignments.join(", ")), vec![json])?;
                }
                if detaching {
                    let gone: Vec<Value> = had.iter().filter(|id| !wanted.contains(id)).map(|id| text(id)).collect();
                    if !gone.is_empty() {
                        delete(Some(&gone))?;
                    }
                }
                let new: Vec<_> = ids.into_iter().filter(|(id, _)| !had.contains(&string(id).unwrap_or_default())).collect();
                attach(&new)?;
            }
            _ => return Err(format!("->{relation}()->{operation}()").into()),
        }
        Ok(Null)
    }

    /// The rows of `table` with these column values, as `assertDatabaseHas` counts them.
    pub fn count_rows(table: &str, columns: &[(Value, Value)]) -> Result<i64> {
        #[cfg(rust_data)]
        return data::count_rows(table, columns);
        let table = quote(table)?;
        // assertDatabaseCount / assertDatabaseEmpty: every row, with nothing to match.
        if columns.is_empty() {
            return match query_json(&format!("SELECT to_json(count(*))::text FROM {table}"), Vec::new())?.into_iter().next() {
                Some(Int(count)) => Ok(count),
                other => Err(format!("expected a count, got {other:?}").into()),
            };
        }
        let mut conditions = Vec::new();
        for (column, value) in columns {
            let column = quote(&string(column)?)?;
            conditions.push(if *value == Null { format!("t.{column} IS NULL") } else { format!("t.{column} IS NOT DISTINCT FROM w.{column}") });
        }
        let json = json_text(&Array(columns.iter().map(|(column, value)| (column.clone(), json_value(value))).collect()))?;
        let filter = if conditions.is_empty() { String::new() } else { format!(" WHERE {}", conditions.join(" AND ")) };
        let sql = format!("SELECT to_json(count(*))::text FROM {table} AS t, json_populate_record(NULL::{table}, $1::json) AS w{filter}");
        match query_json(&sql, vec![json])?.into_iter().next() {
            Some(Int(count)) => Ok(count),
            other => Err(format!("expected a count, got {other:?}").into()),
        }
    }

    /// Run SQL whose rows are JSON text, binding each argument as text.
    pub fn query_json(sql: &str, binds: Vec<String>) -> Result<Vec<Value>> {
        forget_token(sql)?;
        #[cfg(all(rust_data, not(php_application)))]
        let connection = connections::current()?;
        #[cfg(not(all(rust_data, not(php_application))))]
        let connection = laravel::db::default_connection().map_err(|error| error.to_string())?;
        let mut query = connection.query(laravel::db::AssertSqlSafe(sql.to_owned()));
        for bind in binds {
            query = query.bind(bind);
        }
        let rows = wait(query.select()).map_err(|error| -> Box<dyn std::error::Error> {
            #[cfg(rust_data)]
            return data::database_error(error);
            #[cfg(not(rust_data))]
            error.to_string().into()
        })?;
        let mut values = Vec::with_capacity(rows.len());
        for row in rows {
            let json: Option<String> = row.try_get(0).map_err(|error| error.to_string())?;
            values.push(json.and_then(|json| parse_json(json.as_bytes())).unwrap_or(Null));
        }
        Ok(values)
    }

    std::thread_local! {
        static TIMESTAMPS: RefCell<HashMap<String, Vec<String>>> = RefCell::new(HashMap::new());
    }

    /// How a table is remembered: by its name, and by its connection when it isn't the default one.
    pub(crate) fn known_table(table: &str) -> String {
        #[cfg(all(rust_data, not(php_application)))]
        return connections::known(table);
        #[cfg(not(all(rust_data, not(php_application))))]
        table.to_owned()
    }

    /// The columns of a table whose type is a timestamp, read once.
    fn timestamp_columns(table: &str) -> Result<Vec<String>> {
        let named = known_table(table);
        #[cfg(rust_data)]
        let is_changed = data::is_changed(&named);
        #[cfg(not(rust_data))]
        let is_changed = false;
        if let Some(found) = TIMESTAMPS.with_borrow(|known| known.get(&named).cloned()).filter(|_| !is_changed) {
            return Ok(found);
        }
        let sql = "SELECT coalesce(json_agg(a.attname::text), '[]'::json)::text FROM pg_attribute a \
            WHERE a.attrelid = to_regclass($1) AND a.attnum > 0 AND NOT a.attisdropped AND format_type(a.atttypid, a.atttypmod) LIKE 'timestamp%'";
        let names = match query_json(sql, vec![quote(table)?])?.into_iter().next() {
            Some(Array(items)) => items.into_iter().map(|(_, name)| string(&name)).collect::<Result<Vec<_>>>()?,
            _ => Vec::new(),
        };
        if !is_changed {
            TIMESTAMPS.with_borrow_mut(|known| known.insert(named, names.clone()));
        }
        Ok(names)
    }

    /// The timestamps of rows of `table` as Laravel reads them; other columns as they are.
    fn as_columns(table: &str, rows: &mut [Value]) -> Result<()> {
        let timestamps = timestamp_columns(table)?;
        if timestamps.is_empty() {
            return Ok(());
        }
        for row in rows {
            if let Array(columns) = row {
                for (name, value) in columns.iter_mut() {
                    if string(name).is_ok_and(|name| timestamps.contains(&name)) {
                        timestamp_as_column(value);
                    }
                }
            }
        }
        Ok(())
    }

    /// row_to_json writes a `timestamp` as `2026-10-01T10:00:00`; PostgreSQL and Laravel read it
    /// as `2026-10-01 10:00:00`.
    fn timestamp_as_column(value: &mut Value) {
        let Text(bytes) = value else { return };
        let shape = b"0000-00-00T00:00:00";
        let fits = bytes.len() >= shape.len()
            && bytes.iter().zip(shape).all(|(byte, expected)| if *expected == b'0' { byte.is_ascii_digit() } else { byte == expected })
            && (bytes.len() == shape.len() || (bytes[shape.len()] == b'.' && bytes[shape.len() + 1..].iter().all(u8::is_ascii_digit)));
        if fits {
            bytes[10] = b' ';
        }
    }

    // --- Queries: Model::query()->where(...)->count(), DB::table('t')->value('c') ----------

    const QUERY_METHODS: &[&str] = &[
        "where", "whereKey", "whereNull", "whereNotNull", "whereIn", "whereNotIn", "orderBy", "orderByDesc", "latest", "oldest",
        "count", "exists", "doesntExist", "max", "min", "sum", "avg", "first", "firstOrFail", "sole", "get", "all", "pluck", "value",
        "find", "findOrFail", "limit", "take", "toBase", "update", "delete", "create", "firstOrCreate",
    ];

    /// A query, as a value: `["__query" => [class, table, conditions, orders, limit]]`. A class of
    /// Null reads plain rows (`DB::table`); a class reads its models.
    fn query_new(class: Value, table: &str) -> Value {
        if let Ok(info) = string(&class).and_then(|class| info(&class)) {
            if !info.scopes.is_empty() {
                skip(format!("{} has the global scopes {} of PHP, which the evaluator's queries don't apply", short(info.class), info.scopes.iter().map(|scope| short(scope)).collect::<Vec<_>>().join(", ")));
            }
        }
        array!["__query" => list![class, table, list![], list![], Null]]
    }

    fn is_query(value: &Value) -> bool {
        matches!(value, Array(items) if matches!(items.as_slice(), [(Text(name), _)] if name == b"__query"))
    }

    /// Where the state has a query that is an object, `["__query" => place]`, and whether it is asked for its rows
    /// without their models, as toBase() gives them of the same query: `["__query" => [place]]`.
    fn query_place(query: &Value) -> Option<(usize, bool)> {
        match query.plain_entry(&text("__query"))? {
            Int(at) => Some((*at as usize, false)),
            Array(base) => match base.as_slice() {
                [(_, Int(at))] => Some((*at as usize, true)),
                _ => None,
            },
            _ => None,
        }
    }

    /// What PHP has as an object that changes: a query, and the builder of `$this->jsonApi()`.
    fn is_changing(value: &Value) -> bool {
        matches!(value, Array(items) if matches!(items.as_slice(), [(Text(name), _)] if name == b"__query" || name == b"__jsonapi"))
    }

    /// Whether it is its own parts, and not the place that the case keeps them in.
    fn is_loose(value: &Value) -> bool {
        is_changing(value) && matches!(value, Array(items) if matches!(&items[0].1, Array(parts) if parts.len() > 1))
    }

    /// PHP has it as an object: whoever has it sees what another does with it. The evaluator keeps it in the state, and
    /// gives its place to the variables, the functions and the properties.
    fn as_object(value: Value) -> Value {
        if !is_loose(&value) {
            return value;
        }
        let Array(items) = &value else { return value };
        let kind = items[0].0.clone();
        STATE.with_borrow_mut(|state| {
            state.open_objects.push(value);
            Array(vec![(kind, Int(state.open_objects.len() as i64 - 1))])
        })
    }

    /// What a query asks for now, which no later change of it touches.
    fn copied_query(query: &Value) -> Result<Value> {
        let (class, table, conditions, orders, limit) = query_parts(query)?;
        Ok(query_with(class, &table, conditions, orders, limit))
    }

    fn write_query(at: usize, query: Value) {
        STATE.with_borrow_mut(|state| if let Some(slot) = state.open_objects.get_mut(at) { *slot = query });
    }

    /// `->name()` of a query that somebody has: what it asks for from then on is for all of them.
    fn method_of_query(query: &Value, name: &str, args: &[Value]) -> Result<Value> {
        let query = as_object(query.clone());
        let (at, is_base) = query_place(&query).ok_or("expected a query")?;
        #[cfg(rust_data)]
        let made = data::query_method(&query, name, args);
        #[cfg(not(rust_data))]
        let made = query_method(&query, name, args);
        let Some(changed) = made.as_ref().ok().filter(|made| is_query(made)) else {
            leave_in_query(&query, at, name, args)?;
            return made;
        };
        if query_place(changed).is_some() {
            return made;
        }
        let changed = changed.clone();
        if name == "clone" {
            return Ok(as_object(changed));
        }
        // Without scopes toBase() gives the query that the model's has inside; with them, that of a copy.
        if name == "toBase" {
            #[cfg(rust_data)]
            let is_copy = data::has_scopes(&query)?;
            #[cfg(not(rust_data))]
            let is_copy = false;
            return Ok(if is_copy { as_object(changed) } else { array!["__query" => list![Int(at as i64)]] });
        }
        if is_base {
            let (_, table, conditions, orders, limit) = query_parts(&changed)?;
            let (class, ..) = query_parts(&array!["__query" => Int(at as i64)])?;
            write_query(at, query_with(class, &table, conditions, orders, limit));
        } else {
            write_query(at, changed);
        }
        Ok(query)
    }

    /// What Laravel leaves in a query that it reads: `first()` is `limit(1)->get()`, and `find($id)` asks for the key too.
    fn leave_in_query(query: &Value, at: usize, name: &str, args: &[Value]) -> Result<()> {
        let limit = |most: i64| {
            STATE.with_borrow_mut(|state| {
                if let Some(Array(parts)) = state.open_objects.get_mut(at).and_then(|query| if let Array(items) = query { items.first_mut() } else { None }).map(|(_, parts)| parts) {
                    if let Some((_, limit)) = parts.last_mut() {
                        *limit = Int(most);
                    }
                }
            });
        };
        match (name, args) {
            ("first" | "firstOrFail" | "firstOr" | "value" | "valueOrFail", _) => limit(1),
            ("sole" | "soleValue", _) => limit(2),
            ("firstWhere", _) => {
                method_of_query(query, "where", args)?;
                limit(1);
            }
            ("firstOrNew", [attributes, ..]) => {
                method_of_query(query, "where", std::slice::from_ref(attributes))?;
                limit(1);
            }
            ("find" | "findOrFail" | "findMany", [Array(keys), ..]) if keys.is_empty() => {}
            ("find" | "findOrFail" | "findMany", [key, ..]) => {
                method_of_query(query, "whereKey", std::slice::from_ref(key))?;
                if !matches!(key, Array(_)) {
                    limit(1);
                }
            }
            // The order, the place and the size of the last part.
            ("chunk" | "each" | "lazy" | "updateOrInsert", _) => {
                write_query(at, text(&format!("needs PHP (a query after ->{name}(), which leaves its own limit in it)")));
            }
            _ => {}
        }
        Ok(())
    }

    fn query_parts(query: &Value) -> Result<(Value, String, Vec<Value>, Vec<Value>, Value)> {
        if let Some((at, is_base)) = query_place(query) {
            let own = STATE.with_borrow(|state| state.open_objects.get(at).cloned()).ok_or("a query of another case")?;
            if let Text(why) = &own {
                return Err(String::from_utf8_lossy(why).into_owned().into());
            }
            let (class, table, conditions, orders, limit) = query_parts(&own)?;
            return Ok((if is_base { Null } else { class }, table, conditions, orders, limit));
        }
        let Some(Array(parts)) = query.plain_entry(&text("__query")) else { return Err("expected a query".into()) };
        let parts: Vec<Value> = parts.iter().map(|(_, part)| part.clone()).collect();
        let [class, table, conditions, orders, limit] = parts.as_slice() else { return Err("expected a query".into()) };
        let values = |value: &Value| array_items(value.clone()).into_iter().map(|(_, item)| item).collect::<Vec<_>>();
        Ok((class.clone(), string(table)?, values(conditions), values(orders), limit.clone()))
    }

    fn query_with(class: Value, table: &str, conditions: Vec<Value>, orders: Vec<Value>, limit: Value) -> Value {
        array!["__query" => list![class, table, answers::list_of(conditions), answers::list_of(orders), limit]]
    }

    /// The value a condition compares, as PostgreSQL's text of it: a model is its key.
    fn query_bind(value: &Value) -> Result<String> {
        let value = if is_model(value) { key(value)? } else { value.clone() };
        json_text(&json_value(&value))
    }

    fn query_method(query: &Value, name: &str, args: &[Value]) -> Result<Value> {
        let (class, table, mut conditions, mut orders, mut limit) = query_parts(query)?;
        let key_column = match &class {
            Null => "id".to_owned(),
            class => info(&string(class)?)?.key.to_owned(),
        };
        let condition = |column: &Value, op: &str, value: Value| list![column.clone(), op, value];
        match (name, args) {
            ("where", [Array(pairs)]) if !pairs.is_empty() => {
                for (column, value) in pairs {
                    conditions.push(condition(column, "=", value.clone()));
                }
            }
            ("where", [column, value]) => conditions.push(condition(column, "=", value.clone())),
            ("where", [column, op, value]) => conditions.push(condition(column, &string(op)?, value.clone())),
            ("whereKey", [value]) => conditions.push(condition(&text(&key_column), if matches!(value, Array(_)) { "in" } else { "=" }, value.clone())),
            ("whereNull", [column]) => conditions.push(condition(column, "=", Null)),
            ("whereNotNull", [column]) => conditions.push(condition(column, "!=", Null)),
            // The rows of another query, which has only the column that it selects.
            ("whereIn" | "whereNotIn", [column, query]) if query.plain_entry(&text("__query")).is_some() => {
                let (.., rows, _, _) = query_parts(query)?;
                let is_selected = |condition: &&Value| matches!(condition, Array(parts) if matches!(parts.as_slice(), [_, (_, kind), _] if *kind == text("reads the column")));
                if rows.iter().filter(is_selected).count() != 1 {
                    return Err(format!("needs PHP ({name}() of a query that doesn't select one column)").into());
                }
                // It runs within this one, when this one does.
                #[cfg(all(rust_data, not(php_application)))]
                let query = &connections::named(query)?;
                conditions.push(condition(column, if name == "whereIn" { "in" } else { "not in" }, query.clone()));
            }
            ("whereIn" | "whereNotIn", [_, values]) if !matches!(values, Array(_)) => return Err(format!("needs PHP ({name}() of {})", shown(values)).into()),
            ("whereIn", [column, values]) => conditions.push(condition(column, "in", values.clone())),
            ("whereNotIn", [column, values]) => conditions.push(condition(column, "not in", values.clone())),
            ("orderBy", [column]) => orders.push(list![column.clone(), "asc"]),
            ("orderBy", [column, direction]) => orders.push(list![column.clone(), string(direction)?.to_ascii_lowercase()]),
            ("orderByDesc", [column]) => orders.push(list![column.clone(), "desc"]),
            ("latest" | "oldest", _) => {
                let column = args.first().cloned().unwrap_or_else(|| text("created_at"));
                orders.push(list![column, if name == "latest" { "desc" } else { "asc" }]);
            }
            ("limit" | "take", [count]) => limit = Int(int_of(count)?),
            // The rows without their models: an update sets only the columns it names.
            ("toBase", []) => return Ok(query_with(Null, &table, conditions, orders, limit)),
            // Model::query()->create([...]): its equal conditions are attributes too.
            ("create", [Array(attributes)]) if class != Null => {
                let mut row = Vec::new();
                for condition in &conditions {
                    let parts: Vec<Value> = array_items(condition.clone()).into_iter().map(|(_, part)| part).collect();
                    if let [column, op, value] = parts.as_slice() {
                        if *op == text("=") {
                            row.push((column.clone(), value.clone()));
                        }
                    }
                }
                row.extend(attributes.iter().cloned());
                return create_plain(&string(&class)?, row);
            }
            ("update", [Array(changes)]) => {
                let mut changes = changes.clone();
                if let Null = class {
                } else {
                    let info = info(&string(&class)?)?;
                    if let Some(updated) = info.updated_at.filter(|updated| !changes.iter().any(|(column, _)| *column == text(updated))) {
                        changes.push((text(updated), cast_set(info, updated, text(&now()), &[])?));
                    }
                }
                let columns: Vec<String> = changes.iter().map(|(column, _)| quote(&string(column)?)).collect::<Result<_>>()?;
                let json = json_text(&Array(changes.iter().map(|(column, value)| (column.clone(), json_value(value))).collect()))?;
                let list = columns.join(", ");
                let quoted = quote(&table)?;
                let head = format!(
                    "WITH changed AS (UPDATE {quoted} AS u SET ({list}) = (SELECT {list} FROM json_populate_record(NULL::{quoted}, $1::json)) WHERE u.ctid IN (SELECT t.ctid FROM {quoted} AS t"
                );
                let (sql, mut binds) = query_sql(&head, &conditions, &orders, &limit)?;
                // query_sql numbers its binds from $1: the changes take $1, its binds move by one.
                let sql = format!("{head}{}", renumber(&sql[head.len()..], 1));
                binds.insert(0, json);
                return Ok(query_json(&format!("{sql}) RETURNING 1) SELECT to_json(count(*))::text FROM changed"), binds)?.into_iter().next().unwrap_or(Int(0)));
            }
            // DB::table($t)->insert($row or $rows), ->insertGetId($row): the columns given, the
            // table's defaults for the rest.
            ("insert" | "insertGetId", [Array(given)]) if conditions.is_empty() && !given.is_empty() => {
                let rows: Vec<Vec<(Value, Value)>> = if given.iter().all(|(_, row)| matches!(row, Array(_))) {
                    given.iter().map(|(_, row)| array_items(row.clone())).collect()
                } else {
                    vec![given.clone()]
                };
                let quoted = quote(&table)?;
                let mut last = Null;
                for row in rows {
                    let columns: Vec<String> = row.iter().map(|(column, _)| quote(&string(column)?)).collect::<Result<_>>()?;
                    let list = columns.join(", ");
                    let json = json_text(&Array(row.iter().map(|(column, value)| (column.clone(), json_value(value))).collect()))?;
                    let returning = if name == "insertGetId" { format!("to_json({})", quote(&key_column)?) } else { "to_json(1)".to_owned() };
                    let sql = format!("INSERT INTO {quoted} ({list}) SELECT {list} FROM json_populate_record(NULL::{quoted}, $1::json) RETURNING {returning}::text");
                    last = query_json(&sql, vec![json])?.into_iter().next().unwrap_or(Null);
                }
                return Ok(if name == "insertGetId" { last } else { Bool(true) });
            }
            ("delete", []) => {
                let quoted = quote(&table)?;
                let head = format!("WITH gone AS (DELETE FROM {quoted} AS d WHERE d.ctid IN (SELECT t.ctid FROM {quoted} AS t");
                let (sql, binds) = query_sql(&head, &conditions, &orders, &limit)?;
                return Ok(query_json(&format!("{sql}) RETURNING 1) SELECT to_json(count(*))::text FROM gone"), binds)?.into_iter().next().unwrap_or(Int(0)));
            }
            ("find" | "findOrFail", [id]) => {
                conditions.push(condition(&text(&key_column), "=", id.clone()));
                let found = query_rows(&class, &table, &conditions, &orders, &Int(1))?.into_iter().next().unwrap_or(Null);
                if found == Null && name == "findOrFail" {
                    return Err(format!("no {} with the key {}", shown(&class), shown(id)).into());
                }
                return Ok(found);
            }
            ("count" | "exists" | "doesntExist" | "max" | "min" | "sum" | "avg" | "value" | "pluck", _) => {
                let named = args.first().map(string).transpose()?;
                let column = match &named {
                    Some(column) => quote(column)?,
                    None => "*".to_owned(),
                };
                let select = match name {
                    // count('email'): the rows whose email is not NULL.
                    "count" if named.is_some() => format!("to_json(count(t.{column}))"),
                    "count" => "to_json(count(*))".to_owned(),
                    "exists" => "to_json(count(*) > 0)".to_owned(),
                    "doesntExist" => "to_json(count(*) = 0)".to_owned(),
                    "max" | "min" | "sum" | "avg" => format!("to_json({name}(t.{column}))"),
                    // value('name'): the first row's, in the query's order.
                    "value" => format!("to_json(t.{column})"),
                    _ => format!("coalesce(json_agg(t.{column}), '[]'::json)"),
                };
                let limit = if name == "value" { Int(1) } else { limit.clone() };
                let (sql, binds) = query_sql(&format!("SELECT {select}::text FROM (SELECT * FROM {} AS t", quote(&table)?), &conditions, &orders, &limit)?;
                let mut value = query_json(&format!("{sql}) AS t"), binds)?.into_iter().next().unwrap_or(Null);
                if matches!(name, "value" | "max" | "min" | "pluck") && named.as_ref().is_some_and(|column| timestamp_columns(&table).is_ok_and(|found| found.contains(column))) {
                    match &mut value {
                        Array(items) => items.iter_mut().for_each(|(_, item)| timestamp_as_column(item)),
                        item => timestamp_as_column(item),
                    }
                }
                return Ok(match (name, value) {
                    ("sum", Null) => Int(0),
                    ("pluck", Array(items)) => Array(items),
                    (_, value) => value,
                });
            }
            // ->firstOrCreate($attributes, $values): the first row with those attributes, or a new
            // model of both (the model's defaults, not its factory's).
            ("firstOrCreate", [Array(attributes), rest @ ..]) if class != Null && rest.len() <= 1 => {
                for (column, value) in attributes {
                    conditions.push(condition(column, "=", value.clone()));
                }
                if let Some(found) = query_rows(&class, &table, &conditions, &orders, &Int(1))?.into_iter().next() {
                    return Ok(found);
                }
                let mut row = attributes.clone();
                row.extend(array_items(rest.first().cloned().unwrap_or(Null)));
                return insert_model(&string(&class)?, None, row);
            }
            ("first" | "firstOrFail" | "sole", []) => {
                // sole(): a second row is Laravel's MultipleRecordsFoundException.
                let rows = query_rows(&class, &table, &conditions, &orders, &Int(if name == "sole" { 2 } else { 1 }))?;
                if rows.len() > 1 {
                    return Err(Box::new(Failed(format!("MultipleRecordsFoundException: 2 or more rows of {table} match sole()"))));
                }
                let found = rows.into_iter().next().unwrap_or(Null);
                if found == Null && name != "first" {
                    // Laravel's ModelNotFoundException: a failure of the case, not PHP to run.
                    return Err(Box::new(Failed(format!("No query results for model [{}] (no row of {table} matches)", string(&class).unwrap_or_default()))));
                }
                return Ok(found);
            }
            ("get" | "all", []) => {
                let rows = query_rows(&class, &table, &conditions, &orders, &limit)?;
                return Ok(answers::list_of(rows));
            }
            _ => return Err(format!("->{name}() of a query").into()),
        }
        Ok(query_with(class, &table, conditions, orders, limit))
    }

    /// `->name()` of a `$this->jsonApi()` that somebody has: what it changes is for all of them.
    fn method_of_json_api(builder: &Value, name: &str, args: &[Value]) -> Result<Value> {
        let builder = as_object(builder.clone());
        let Some(Int(at)) = builder.plain_entry(&text("__jsonapi")) else { return Err("expected a JSON:API request".into()) };
        let at = *at as usize;
        let own = STATE.with_borrow(|state| state.open_objects.get(at).cloned()).ok_or("a JSON:API request of another case")?;
        let made = json_api_method(&own, name, args)?;
        if !is_loose(&made) {
            return Ok(made);
        }
        write_query(at, made);
        Ok(builder)
    }

    /// The key that a model has in an address, for a value of `filter()` or `page()`.
    fn with_keys(value: &Value) -> Result<Value> {
        Ok(match value {
            Array(items) => Array(items.iter().map(|(name, value)| Ok((name.clone(), with_keys(value)?))).collect::<Result<_>>()?),
            value => match model(value) {
                Some(found) => attribute(value, info(&found.class)?.route_key.ok_or_else(|| format!("needs PHP (getRouteKey() of {})", short(&found.class)))?)?,
                None => value.clone(),
            },
        })
    }

    /// $this->jsonApi(): `["__jsonapi" => [query, headers, payload, json, type]]`, as laravel-json-api's
    /// test builder: `filter`, `page`, `sort`, `includePaths`, `withData`, `withHeader`, then the method. The query has
    /// each parameter by its name, so another filter() takes the place of the first.
    fn json_api_method(builder: &Value, name: &str, args: &[Value]) -> Result<Value> {
        let Some(Array(parts)) = builder.plain_entry(&text("__jsonapi")) else { return Err("expected a JSON:API request".into()) };
        let parts: Vec<Value> = parts.iter().map(|(_, part)| part.clone()).collect();
        let [query, headers, payload, json, kind] = parts.as_slice() else { return Err("expected a JSON:API request".into()) };
        let (mut query, mut headers, mut payload, mut json, mut kind) = (query.clone(), headers.clone(), payload.clone(), json.clone(), kind.clone());
        let joined = |args: &[Value]| -> Result<Value> {
            let mut names = Vec::new();
            for arg in args {
                match arg {
                    Array(items) => names.extend(items.iter().map(|(_, item)| string(item)).collect::<Result<Vec<_>>>()?),
                    other => names.push(string(other)?),
                }
            }
            Ok(text(&names.join(",")))
        };
        match (name, args) {
            ("expects", [resource]) => kind = resource.clone(),
            ("filter" | "page", [values @ Array(_)]) => query.put(text(name), with_keys(values)?)?,
            ("sort", _) => query.put(text("sort"), joined(args)?)?,
            ("includePaths", _) => query.put(text("include"), joined(args)?)?,
            ("query", [Array(values)]) => {
                for (key, value) in values {
                    let of_keys = *key == text("filter") || *key == text("page");
                    query.put(key.clone(), if of_keys { with_keys(value)? } else { value.clone() })?;
                }
            }
            // Both write the one body: the last says it.
            ("withData", [value]) => json = array!["data" => value.clone()],
            ("withJson", [value]) => json = if *value == Null { list![] } else { value.clone() },
            ("withPayload", [value]) => payload = value.clone(),
            ("withHeader", [header, value]) => headers.put(header.clone(), value.clone())?,
            ("withHeaders", [Array(values)]) => {
                for (header, value) in values {
                    headers.put(header.clone(), value.clone())?;
                }
            }
            ("sparseFields", [resource, fields]) => {
                let mut given = query.plain_entry(&text("fields")).cloned().unwrap_or_else(|| list![]);
                given.put(resource.clone(), joined(std::slice::from_ref(fields))?)?;
                query.put(text("fields"), given)?;
            }
            ("call", [method, uri, rest @ ..]) if rest.len() <= 1 && matches!(string(method)?.to_ascii_lowercase().as_str(), "get" | "post" | "patch" | "put" | "delete") => {
                return json_api_method(builder, &string(method)?.to_ascii_lowercase(), &args[1..]);
            }
            ("get" | "post" | "patch" | "put" | "delete", [uri, rest @ ..]) if rest.len() <= 1 => {
                let mut uri = string(uri)?;
                // The headers of the call itself, over those of before.
                for (header, value) in rest.first().cloned().map(array_items).unwrap_or_default() {
                    headers.put(header, value)?;
                }
                let mut pairs = Vec::new();
                for (key, value) in array_items(query) {
                    query_pairs(&string(&key)?, &value, &mut pairs)?;
                }
                append_query(&mut uri, &pairs);
                let body = match (&payload, &json) {
                    (Null, Null) => list![],
                    (Null, json) => json.clone(),
                    (payload, _) => payload.clone(),
                };
                let response = request(vec![text(&name.to_ascii_uppercase()), text(&uri), text("jsonapi"), body, headers, Null, Null])?;
                if let (Object(id), Text(_)) = (&response, &kind) {
                    let kind = string(&kind)?;
                    STATE.with_borrow_mut(|state| state.json_api_types.push((*id, kind)));
                }
                return Ok(response);
            }
            _ => return Err(format!("->{name}() of a JSON:API request").into()),
        }
        Ok(array!["__jsonapi" => list![query, headers, payload, json, kind]])
    }

    /// Model::factory(): `["__factory" => [class, states, attribute arrays, count]]`.
    fn factory_method(factory: &Value, name: &str, args: &[Value]) -> Result<Value> {
        #[cfg(rust_data)]
        return data::factory_method(factory, name, args);
        let Some(Array(parts)) = factory.plain_entry(&text("__factory")) else { return Err("expected a factory".into()) };
        let parts: Vec<Value> = parts.iter().map(|(_, part)| part.clone()).collect();
        let [class, states, layers, count] = parts.as_slice() else { return Err("expected a factory".into()) };
        let class = string(class)?;
        let info = info(&class)?;
        let (mut states, mut layers, mut count) = (states.clone(), layers.clone(), count.clone());
        match (name, args) {
            ("count", [number]) => count = Int(int_of(number)?),
            ("state", [Array(attributes)]) => layers.push_item(Array(attributes.clone()))?,
            ("state", [Text(state)]) => states.push_item(Text(state.clone()))?,
            // ->for($parent): its key in the belongsTo relation to the parent's class.
            ("for", [parent, rest @ ..]) => {
                let found = model(parent).ok_or("->for() of something other than a model")?;
                let relation = match rest.first() {
                    Some(relation) => Some(string(relation)?),
                    None => None,
                };
                let &(_, _, foreign, owner) = info
                    .parents
                    .iter()
                    .find(|entry| relation.as_deref().map_or(entry.1 == found.class, |relation| entry.0 == relation))
                    .ok_or_else(|| format!("{class} has no belongsTo relation to {}", found.class))?;
                layers.push_item(array![foreign => attribute(parent, owner)?])?;
            }
            (state, []) if info.states.iter().any(|(name, _)| *name == state) => states.push_item(text(state))?,
            ("create" | "createOne" | "make" | "makeOne", _) => {
                let mut attributes = Vec::new();
                for (_, layer) in array_items(layers).into_iter().chain(args.first().map(|given| (Null, given.clone()))) {
                    attributes.extend(array_items(layer));
                }
                let names: Vec<String> = array_items(states).into_iter().map(|(_, state)| string(&state)).collect::<Result<_>>()?;
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                let one = || -> Result<Value> {
                    let made = create(&class, &names, attributes.clone())?;
                    Ok(made)
                };
                if name.starts_with("make") {
                    return Err(format!("{}::factory()->make(): a model not saved, from the factory", short(&class)).into());
                }
                return Ok(match (&count, name) {
                    (Int(count), "create") => Array((0..*count).map(|index| Ok((Int(index), one()?))).collect::<Result<_>>()?),
                    _ => one()?,
                });
            }
            _ => return Err(format!("{}::factory()->{name}()", short(&class)).into()),
        }
        Ok(array!["__factory" => list![class.as_str(), states, layers, count]])
    }

    /// `$1` becomes `$2`...: the binds of a query after `by` others.
    fn renumber(sql: &str, by: usize) -> String {
        let mut out = String::new();
        let mut chars = sql.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '$' && chars.peek().is_some_and(char::is_ascii_digit) {
                let mut number = String::new();
                while let Some(digit) = chars.peek().filter(|c| c.is_ascii_digit()) {
                    number.push(*digit);
                    chars.next();
                }
                out.push_str(&format!("${}", number.parse::<usize>().unwrap_or(0) + by));
            } else {
                out.push(c);
            }
        }
        out
    }

    fn query_sql(head: &str, conditions: &[Value], orders: &[Value], limit: &Value) -> Result<(String, Vec<String>)> {
        let mut sql = head.to_owned();
        let mut binds = Vec::new();
        for (index, condition) in conditions.iter().enumerate() {
            let parts: Vec<Value> = array_items(condition.clone()).into_iter().map(|(_, part)| part).collect();
            let [column, op, value] = parts.as_slice() else { return Err("a condition".into()) };
            let column = format!("t.{}", quote(&string(column)?)?);
            let op = string(op)?;
            sql.push_str(if index == 0 { " WHERE " } else { " AND " });
            match (op.as_str(), value) {
                ("=", Null) => sql.push_str(&format!("{column} IS NULL")),
                ("!=" | "<>", Null) => sql.push_str(&format!("{column} IS NOT NULL")),
                ("in" | "not in", values) => {
                    let mut list = Vec::new();
                    for (_, item) in array_items(values.clone()) {
                        binds.push(query_bind(&item)?);
                        list.push(format!("(${}::json #>> '{{}}')", binds.len()));
                    }
                    let not = if op == "in" { "" } else { "NOT " };
                    if list.is_empty() {
                        sql.push_str(if op == "in" { "false" } else { "true" });
                    } else {
                        sql.push_str(&format!("{column}::text {not}IN ({})", list.join(", ")));
                    }
                }
                ("=" | "!=" | "<>", value) => {
                    binds.push(query_bind(value)?);
                    // SQL's <>, as Laravel's query: a NULL column matches neither = nor !=.
                    let op = if op == "=" { "=" } else { "<>" };
                    sql.push_str(&format!("{column}::text {op} (${}::json #>> '{{}}')", binds.len()));
                }
                (other, _) => return Err(format!("->where() with {other}").into()),
            }
        }
        for (index, order) in orders.iter().enumerate() {
            let parts: Vec<Value> = array_items(order.clone()).into_iter().map(|(_, part)| part).collect();
            let [column, direction] = parts.as_slice() else { return Err("an order".into()) };
            let direction = if string(direction)? == "desc" { "DESC" } else { "ASC" };
            sql.push_str(if index == 0 { " ORDER BY " } else { ", " });
            sql.push_str(&format!("t.{} {direction}", quote(&string(column)?)?));
        }
        if let Int(limit) = limit {
            sql.push_str(&format!(" LIMIT {limit}"));
        }
        Ok((sql, binds))
    }

    /// The rows of a query: models of its class, or plain arrays of `DB::table`.
    fn query_rows(class: &Value, table: &str, conditions: &[Value], orders: &[Value], limit: &Value) -> Result<Vec<Value>> {
        let (sql, binds) = query_sql(&format!("SELECT row_to_json(t)::text FROM {} AS t", quote(table)?), conditions, orders, limit)?;
        let mut rows = query_json(&sql, binds)?;
        as_columns(table, &mut rows)?;
        let mut out = Vec::new();
        for row in rows {
            let Array(attributes) = row else { continue };
            out.push(match class {
                Null => Array(attributes),
                class => {
                    let attributes = by_name(attributes)?;
                    remember(Model { class: string(class)?, original: attributes.clone(), attributes, exists: true })
                }
            });
        }
        Ok(out)
    }

    fn quote(name: &str) -> Result<String> {
        if name.is_empty() || !name.bytes().all(|b| b == b'_' || b == b'.' || b.is_ascii_alphanumeric()) {
            return Err(format!("unexpected column or table name {name:?}").into());
        }
        Ok(name.split('.').map(|part| format!("\"{part}\"")).collect::<Vec<_>>().join("."))
    }

    // A value for a JSON column is JSON itself; dates and other text go as they are.
    fn json_value(value: &Value) -> Value {
        match model(value) {
            Some(_) => key(value).unwrap_or(Null),
            None => value.clone(),
        }
    }

    /// The same in a row that PostgreSQL reads from JSON: what a cast wrote for a JSON column is a text of JSON, and
    /// the column has what it says.
    fn written(table: &str, column: &str, value: &Value) -> Value {
        #[cfg(rust_data)]
        match value {
            Text(json) if data::is_json(table, column) => return parse_json(json).unwrap_or_else(|| value.clone()),
            // Laravel binds a boolean as 1 or 0.
            Bool(value) if !data::is_bool(table, column) => return Int(i64::from(*value)),
            _ => {}
        }
        json_value(value)
    }

    // --- Values ----------------------------------------------------------------

    pub fn string(value: &Value) -> Result<String> {
        match value {
            // Another letter in the place of a byte would be a wrong answer.
            Text(bytes) => Ok(std::str::from_utf8(bytes).map_err(|_| "needs PHP (a text that isn't UTF-8)")?.to_owned()),
            Int(number) => Ok(number.to_string()),
            Float(number) => Ok(php_float(*number)),
            Bool(true) => Ok("1".into()),
            Bool(false) | Null => Ok(String::new()),
            #[cfg(rust_data)]
            object @ Object(_) if data::objects::date(object).is_some() => Ok(data::objects::date(object).unwrap_or_default()),
            object @ Object(_) if matches!(plain_object(object), Some((class, _)) if class == URI) => string(&plain_object(object).map_or(Null, |(_, parts)| parts[0].1.clone())),
            object @ Object(_) if language::stringable(object).is_some() => string(&language::stringable(object).unwrap_or(Null)),
            other => Err(format!("expected text, got {}", shown(other)).into()),
        }
    }

    pub fn int_of(value: &Value) -> Result<i64> {
        match value {
            Int(number) => Ok(*number),
            other => Err(format!("expected an integer, got {}", shown(other)).into()),
        }
    }

    /// PHP's ucfirst(): an ASCII letter only.
    pub fn ucfirst(value: &Value) -> Result<Value> {
        let mut value = bytes_of(value)?;
        if let Some(first) = value.first_mut() {
            first.make_ascii_uppercase();
        }
        Ok(Text(value))
    }

    /// The number at the start of a PHP string.
    struct Number {
        int: i64,
        float: f64,
        /// An integer that fits: `int` holds it.
        exact: bool,
        /// An integer that doesn't fit, which PHP reads as a float.
        overflows: bool,
        /// How many bytes it takes, with the whitespace before it.
        end: usize,
    }

    impl Number {
        /// As `(int)` and `(float)` read "12abc": the number before the first other byte.
        fn prefix(bytes: &[u8]) -> Option<Self> {
            let digits = |from: usize| {
                bytes[from.min(bytes.len())..].iter().take_while(|b| b.is_ascii_digit()).count()
            };
            let start = bytes.iter().take_while(|b| matches!(b, b' ' | b'\t'..=b'\r')).count();
            let mut end = start + usize::from(matches!(bytes.get(start), Some(b'+' | b'-')));
            let whole = digits(end);
            end += whole;
            let mut integer = true;
            if bytes.get(end) == Some(&b'.') && whole + digits(end + 1) > 0 {
                end += 1 + digits(end + 1);
                integer = false;
            } else if whole == 0 {
                return None;
            }
            if matches!(bytes.get(end), Some(b'e' | b'E')) {
                let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
                let exponent = digits(end + 1 + sign);
                if exponent > 0 {
                    end += 1 + sign + exponent;
                    integer = false;
                }
            }
            let number = std::str::from_utf8(&bytes[start..end]).ok()?;
            let float: f64 = number.parse().ok()?;
            // PHP reads the smallest integer as a float too.
            let int = number.parse::<i64>().ok().filter(|int| integer && *int != i64::MIN);
            Some(Number {
                // A string's float saturates, unlike a float that PHP casts, and INF is 0.
                int: int.unwrap_or(if float.is_finite() { float as i64 } else { 0 }),
                float,
                exact: int.is_some(),
                overflows: integer && int.is_none(),
                end,
            })
        }

        /// A numeric string: nothing but the number, and whitespace around it.
        fn read(bytes: &[u8]) -> Option<Self> {
            Self::prefix(bytes)
                .filter(|n| bytes[n.end..].iter().all(|b| matches!(b, b' ' | b'\t'..=b'\r')))
        }
    }

    /// PHP's `<=>` of two texts: as numbers when both are, or else by their bytes.
    fn text_order(a: &[u8], b: &[u8]) -> Option<std::cmp::Ordering> {
        if loosely_equal(&Text(a.to_vec()), &Text(b.to_vec()))? {
            return Some(std::cmp::Ordering::Equal);
        }
        Some(match (Number::read(a), Number::read(b)) {
            (Some(x), Some(y)) if x.exact && y.exact => x.int.cmp(&y.int),
            (Some(x), Some(y)) if x.float != y.float => x.float.partial_cmp(&y.float)?,
            // The same float and not equal: PHP looks at the digits.
            (Some(_), Some(_)) => return None,
            _ => a.cmp(b),
        })
    }

    /// PHP's `==`, for every value; Value::loose_equals answers fewer, where the suite has PHP to
    /// ask. None when PHP has to compare: an operand has a handle, or too many digits.
    fn loosely_equal(a: &Value, b: &Value) -> Option<bool> {
        // PHP compares all that two objects have, and there are several ways to ask for the same.
        if is_changing(a) && is_changing(b) && a != b {
            return None;
        }
        Some(match (a, b) {
            // PHP looks at whether they are the same element.
            (Object(_), Object(_)) if xml::is_simple(a) || xml::is_simple(b) => return None,
            (Object(_), Object(_)) => {
                // Two objects made by the test: of one class and with the same properties.
                let (Some((class, own)), Some((other, others))) = (plain_object(a), plain_object(b)) else { return None };
                let properties = |all: Vec<(String, Value)>| Array(all.into_iter().map(|(name, value)| (text(&name), value)).collect());
                a == b || class == other && loosely_equal(&properties(own), &properties(others))?
            }
            (object @ Object(_), other @ Text(_)) | (other @ Text(_), object @ Object(_)) => return loosely_equal(&language::stringable(object)?, other),
            (Callback(_) | Object(_) | Stream(_), _) | (_, Callback(_) | Object(_) | Stream(_)) => {
                return None;
            }
            (Text(text), Null) | (Null, Text(text)) => text.is_empty(),
            (Bool(_) | Null, _) | (_, Bool(_) | Null) => a.truthy() == b.truthy(),
            (Int(a), Int(b)) => a == b,
            (Float(a), Float(b)) => a == b,
            (Int(a), Float(b)) | (Float(b), Int(a)) => *a as f64 == *b,
            (Text(a), Text(b)) => match (Number::read(a), Number::read(b)) {
                (Some(x), Some(y)) if x.exact && y.exact => x.int == y.int && x.float == y.float,
                // Two integers too large for PHP compare as text when their floats are equal.
                (Some(x), Some(y)) if x.overflows && y.overflows && x.float == y.float => a == b,
                (Some(x), Some(y)) if (x.overflows && y.exact) || (x.exact && y.overflows) => false,
                (Some(x), Some(y)) if x.float == y.float && x.float.is_infinite() => a == b,
                // PHP tells "92233720368547758080" from "92233720368547758082.", by their digits.
                (Some(x), Some(y)) if x.overflows != y.overflows && x.float == y.float => return None,
                (Some(x), Some(y)) => x.float == y.float,
                _ => a == b,
            },
            (Int(n), Text(text)) | (Text(text), Int(n)) => match Number::read(text) {
                Some(number) if number.exact => number.int == *n,
                Some(number) => number.float == *n as f64,
                None => false,
            },
            (Float(n), Text(text)) | (Text(text), Float(n)) => match Number::read(text) {
                Some(number) => number.float == *n,
                None => n.is_infinite() && php_float(*n).as_bytes() == text,
            },
            (Array(items), Array(others)) => {
                if items.len() != others.len() {
                    return Some(false);
                }
                for (key, item) in items {
                    match b.plain_entry(key) {
                        Some(found) if loosely_equal(item, found)? => {}
                        _ => return Some(false),
                    }
                }
                true
            }
            (Array(_), _) | (_, Array(_)) => false,
        })
    }

    /// A float cast to an integer: PHP wraps it around 64 bits, and INF and NAN are 0.
    fn float_to_int(number: f64) -> i64 {
        if !number.is_finite() {
            return 0;
        }
        let range = 18_446_744_073_709_551_616.0;
        (number.trunc() % range) as i128 as i64
    }

    /// The key PHP gives an array for a value: "7" is 7, null is "".
    fn array_key(value: &Value) -> Result<Value> {
        #[cfg(rust_data)]
        bindings::unread("a key", &[value])?;
        Ok(match value {
            Int(_) => value.clone(),
            Text(bytes) => std::str::from_utf8(bytes).map(key_of).unwrap_or_else(|_| value.clone()),
            Null => text(""),
            Bool(flag) => Int(i64::from(*flag)),
            // PHP warns of a part that is lost.
            Float(number) if number.fract() == 0.0 && number.abs() < 9.0e18 => Int(*number as i64),
            other => return Err(format!("the array key {}", shown(other)).into()),
        })
    }

    /// The entry of an array at a key. A key that Rust wrote as text stays as it is.
    fn entry<'a>(array: &'a Value, key: &Value) -> Result<Option<&'a Value>> {
        Ok(match array.plain_entry(key) {
            None => array.plain_entry(&array_key(key)?),
            found => found,
        })
    }

    /// `$array[$key] = $value`.
    fn put_key(array: &mut Value, key: Value, value: Value) -> Result<()> {
        let key = if array.plain_entry(&key).is_some() { key } else { array_key(&key)? };
        array.put(key, value)
    }

    /// The condition of when(), which may be a function of what it is asked of.
    pub fn asked(condition: &Value, of: &Value) -> Result<Value> {
        if matches!(condition, Callback(_)) { invoke(condition, vec![of.clone()]) } else { Ok(condition.clone()) }
    }

    /// An array of these entries, as PHP writes each: a later one takes the place of the same key.
    fn keyed(entries: Vec<(Value, Value)>) -> Result<Value> {
        let mut made = Array(Vec::new());
        for (key, value) in entries {
            let key = match &key {
                Object(_) => key_of(&string(&key)?),
                key => array_key(key)?,
            };
            made.put(key, value)?;
        }
        Ok(made)
    }

    /// `$array[] = $value`: at the key after the highest number, also when the array is not a list.
    fn append(array: &mut Value, value: Value) -> Result<()> {
        let next = append_key(array)?;
        array.put(next, value)
    }

    fn append_key(array: &Value) -> Result<Value> {
        let Array(items) = array else { return Err(format!("[] of {}", shown(array)).into()) };
        let mut last = None;
        for (key, _) in items {
            if let Int(key) = array_key(key)? {
                last = last.max(Some(key));
            }
        }
        let next = last.map_or(Some(0), |last| last.checked_add(1)).ok_or("an array without a next key")?;
        Ok(Int(next))
    }

    const JSON_UNESCAPED_SLASHES: i64 = 64;
    const JSON_UNESCAPED_UNICODE: i64 = 256;
    const JSON_PRESERVE_ZERO_FRACTION: i64 = 1024;
    const JSON_THROW_ON_ERROR: i64 = 4_194_304;

    /// PHP's json_encode(), with the flags above. encode_json writes the JSON that the database and
    /// the application read, where the escapes don't matter; here a test can compare or sign the text.
    fn php_json(value: &Value, flags: i64, out: &mut String) -> Result<()> {
        use std::fmt::Write as _;
        match value {
            Float(number) if number.is_finite() => out.push_str(&json_float(*number, flags & JSON_PRESERVE_ZERO_FRACTION != 0)),
            Float(_) => return Err("json_encode() of INF or NAN".into()),
            Text(bytes) => {
                out.push('"');
                for c in std::str::from_utf8(bytes).map_err(|_| "json_encode() of bytes that aren't UTF-8")?.chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '/' if flags & JSON_UNESCAPED_SLASHES == 0 => out.push_str("\\/"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        '\u{8}' => out.push_str("\\b"),
                        '\u{c}' => out.push_str("\\f"),
                        // JSON_UNESCAPED_UNICODE leaves the line separators escaped.
                        c if c < ' ' || (!c.is_ascii() && (flags & JSON_UNESCAPED_UNICODE == 0 || matches!(c, '\u{2028}' | '\u{2029}'))) => {
                            for unit in c.encode_utf16(&mut [0; 2]) {
                                write!(out, "\\u{unit:04x}")?;
                            }
                        }
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            Array(items) => {
                let list = value.is_list() && flags & language::JSON_FORCE_OBJECT == 0;
                out.push(if list { '[' } else { '{' });
                for (i, (key, item)) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if !list {
                        php_json(&Text(bytes_of(key)?), flags, out)?;
                        out.push(':');
                    }
                    php_json(item, flags, out)?;
                }
                out.push(if list { ']' } else { '}' });
            }
            object @ Object(_) if plain_object(object).is_some_and(|(class, _)| class == "stdClass") => {
                let properties = plain_object(object).map(|(_, properties)| properties).unwrap_or_default();
                let items = Array(properties.into_iter().map(|(name, value)| (text(&name), value)).collect());
                // No property, or names that are numbers: an object all the same.
                if items.is_list() {
                    out.push('{');
                    for (index, (key, item)) in array_items(items).iter().enumerate() {
                        if index > 0 {
                            out.push(',');
                        }
                        php_json(&Text(bytes_of(key)?), flags, out)?;
                        out.push(':');
                        php_json(item, flags, out)?;
                    }
                    out.push('}');
                } else {
                    php_json(&items, flags, out)?;
                }
            }
            // Its text is no public property.
            object @ Object(_) if language::is_html(object) => out.push_str("{}"),
            object @ Object(_) if xml::is_simple(object) => return Err("needs PHP (json_encode() of a SimpleXMLElement)".into()),
            object @ Object(_) if language::stringable(object).is_some() => php_json(&language::stringable(object).unwrap_or(Null), flags, out)?,
            other => encode_json(other, out)?,
        }
        Ok(())
    }

    /// A float as json_encode() writes it: the shortest digits that read back as the same number.
    fn json_float(number: f64, zero_fraction: bool) -> String {
        let (mantissa, exponent) = format!("{number:e}").split_once('e').map(|(m, e)| (m.to_owned(), e.parse::<i32>().unwrap_or(0))).unwrap_or_default();
        if (-4..17).contains(&exponent) {
            let plain = number.to_string();
            return if zero_fraction && !plain.contains('.') { plain + ".0" } else { plain };
        }
        let point = if mantissa.contains('.') { "" } else { ".0" };
        format!("{mantissa}{point}e{}{}", if exponent < 0 { '-' } else { '+' }, exponent.abs())
    }

    /// The largest or smallest of some numbers, the first of the equal ones.
    fn extreme<'a>(largest: bool, mut values: impl Iterator<Item = &'a Value>) -> Result<Value> {
        let numeric = |value: &Value| if let Int(_) = value { Ok(()) } else { value.number().map(|_| ()) };
        let mut best = values.next().ok_or("no values")?;
        numeric(best)?;
        for value in values {
            numeric(value)?;
            let order = language::spaceship(value, best)?;
            if if largest { order > 0 } else { order < 0 } {
                best = value;
            }
        }
        Ok(best.clone())
    }

    fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        if needle.is_empty() { Some(0) } else { haystack.windows(needle.len()).position(|part| part == needle) }
    }

    /// The parts of a string around each separator, which isn't empty.
    fn split_bytes<'a>(mut value: &'a [u8], separator: &[u8]) -> Vec<&'a [u8]> {
        let mut parts = Vec::new();
        while let Some(at) = find_bytes(value, separator) {
            parts.push(&value[..at]);
            value = &value[at + separator.len()..];
        }
        parts.push(value);
        parts
    }

    /// str_replace() of one search; an empty one replaces nothing.
    fn replace_bytes(subject: Vec<u8>, search: &[u8], replacement: &[u8]) -> Vec<u8> {
        if search.is_empty() { subject } else { split_bytes(&subject, search).join(replacement) }
    }

    pub fn array_items(value: Value) -> Vec<(Value, Value)> {
        match value {
            Array(items) => items,
            _ => Vec::new(),
        }
    }

    /// What `...$value` gives.
    fn spread_items(value: Value) -> Result<Vec<(Value, Value)>> {
        if let Some(items) = generators::items(&value)? {
            return Ok(items);
        }
        if xml::is_simple(&value) { Err("needs PHP (...$xml of a SimpleXMLElement)".into()) } else { Ok(array_items(value)) }
    }

    /// The JSON of a value as a text of its own.
    pub fn json_text(value: &Value) -> Result<String> {
        let mut json = String::new();
        encode_json(value, &mut json)?;
        Ok(json)
    }

    pub fn encode_json(value: &Value, out: &mut String) -> Result<()> {
        use std::fmt::Write as _;
        match value {
            Null => out.push_str("null"),
            Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Int(n) => write!(out, "{n}")?,
            // json_encode(1.0) is `1.0`: PHP keeps the point of a whole float.
            Float(f) if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e15 => write!(out, "{f:.1}")?,
            Float(f) if f.is_finite() => write!(out, "{f}")?,
            Float(_) => out.push_str("null"),
            Text(bytes) => {
                out.push('"');
                for c in String::from_utf8_lossy(bytes).chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32)?,
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            Array(items) if value.is_list() => {
                out.push('[');
                for (i, (_, item)) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    encode_json(item, out)?;
                }
                out.push(']');
            }
            Array(items) => {
                out.push('{');
                for (i, (key, item)) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    encode_json(&text(&string(key)?), out)?;
                    out.push(':');
                    encode_json(item, out)?;
                }
                out.push('}');
            }
            object @ Object(_) if is_model(object) => encode_json(&key(object)?, out)?,
            // A data object in an array: json_encode() asks it what it gives.
            data if plain_object(data).is_some_and(|(class, _)| laravel_data::class_of(&class).is_some()) => encode_json(&laravel_data::to_array(data)?, out)?,
            other => return Err(format!("{} has no JSON form here", shown(other)).into()),
        }
        Ok(())
    }

    /// The application's time as PHP's `now()` writes it to a column, in UTC.
    pub fn now() -> String {
        format_time(laravel::now().timestamp())
    }

    /// The timezone of the dates that the steps keep as text: UTC, or that of the application in PHP.
    fn zone() -> laravel::time::tz::TimeZone {
        #[cfg(rust_data)]
        return data::zone();
        #[cfg(not(rust_data))]
        laravel::time::tz::TimeZone::UTC
    }

    fn clock(time: laravel::time::Timestamp) -> laravel::time::ZonedDateTime {
        time.to_zoned_datetime(zone())
    }

    pub fn format_time(time: laravel::time::Timestamp) -> String {
        clock(time).strftime("%Y-%m-%d %H:%M:%S").to_string()
    }

    /// A format of PHP's date() as strftime writes it. A letter it has no answer for needs PHP.
    pub fn strftime_of(format: &str) -> Result<String> {
        let mut out = String::new();
        let mut letters = format.chars();
        while let Some(letter) = letters.next() {
            out.push_str(match letter {
                'Y' => "%Y",
                'y' => "%y",
                'm' => "%m",
                'n' => "%-m",
                'M' => "%b",
                'F' => "%B",
                'd' => "%d",
                'j' => "%-d",
                'D' => "%a",
                'l' => "%A",
                'H' => "%H",
                'G' => "%-H",
                'h' => "%I",
                'g' => "%-I",
                'A' => "%p",
                'i' => "%M",
                's' => "%S",
                'u' => "%6f",
                'v' => "%3f",
                'U' => "%s",
                'T' => "%Z",
                'P' => "%:z",
                'O' => "%z",
                'c' => "%Y-%m-%dT%H:%M:%S%:z",
                'a' => "%P",
                'N' => "%u",
                'w' => "%w",
                'o' => "%G",
                'W' => "%V",
                'e' => "%Q",
                '%' => "%%",
                '\\' => {
                    match letters.next() {
                        Some('%') => out.push_str("%%"),
                        Some(letter) => out.push(letter),
                        None => return Err("a date format that ends in \\".into()),
                    }
                    continue;
                }
                letter if letter.is_ascii_alphabetic() => return Err(format!("the letter {letter} of a date format").into()),
                other => {
                    out.push(other);
                    continue;
                }
            });
        }
        Ok(out)
    }

    /// The times that PHP reads from now: 'tomorrow', '-1 week', '2 days ago', '+1 month 3 days'.
    fn relative_time(value: &str) -> Option<laravel::time::Timestamp> {
        time_from(laravel::now().timestamp(), value)
    }

    /// `+2 hours`, `tomorrow` or `3 days ago`, from a time.
    fn time_from(mut time: laravel::time::Timestamp, value: &str) -> Option<laravel::time::Timestamp> {
        use laravel::time::ToSpan;
        let value = value.trim().to_ascii_lowercase();
        let words: Vec<&str> = value.split_whitespace().collect();
        let which = |word: &str| match word {
            "next" => Some(1),
            "last" | "previous" => Some(-1),
            "this" => Some(0),
            _ => None,
        };
        match words.as_slice() {
            ["midnight"] => return time_from(time, "today"),
            ["noon"] => return Some(clock(time_from(time, "today")?).checked_add(12.hours()).ok()?.timestamp()),
            // "next friday" is never today, and starts the day.
            [to, day] if which(to).is_some_and(|to| to != 0) => {
                if let Some(wanted) = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"].iter().position(|short| day.starts_with(short) && day.ends_with("day") || day == short) {
                    let today = i64::from(clock(time).weekday().to_monday_zero_offset());
                    let ahead = (wanted as i64 - today).rem_euclid(7);
                    let days = if which(to) == Some(1) { if ahead == 0 { 7 } else { ahead } } else { ahead - 7 };
                    return Some(clock(time).checked_add(days.days()).ok()?.start_of_day().ok()?.timestamp());
                }
                return time_from(time, &format!("{} {day}", which(to)?));
            }
            [end @ ("first" | "last"), "day", "of", month @ .., "month"] if month.len() == 1 => {
                let first = clock(time).with().day(1).build().ok()?.checked_add(which(month[0])?.months()).ok()?;
                let day = if *end == "first" { 1 } else { first.days_in_month() };
                return Some(first.with().day(day).build().ok()?.timestamp());
            }
            _ => {}
        }
        if value.is_empty() {
            return None;
        }
        let (value, back) = value.strip_suffix(" ago").map_or((value.as_str(), 1), |value| (value, -1));
        let mut rest = value;
        // PHP adds up every part, and makes one date of them at the end.
        let (mut months, mut days, mut seconds) = (0_i64, 0_i64, 0_i64);
        for (word, ahead) in [("now", None), ("today", Some(0)), ("tomorrow", Some(1)), ("yesterday", Some(-1))] {
            if let Some(after) = value.strip_prefix(word) {
                if let Some(ahead) = ahead {
                    time = clock(time).start_of_day().ok()?.timestamp();
                    days = back * ahead;
                }
                rest = after;
            }
        }
        rest = rest.trim_start();
        while !rest.is_empty() {
            let digits = rest.trim_start_matches(['+', '-']);
            // Each minus turns the sign around.
            let sign = if rest[..rest.len() - digits.len()].matches('-').count() % 2 == 1 { -back } else { back };
            let end = digits.find(|letter: char| !letter.is_ascii_digit())?;
            let amount = sign * digits[..end].parse::<i64>().ok()?;
            let unit = digits[end..].trim_start();
            let end = unit.find(|letter: char| !letter.is_ascii_alphabetic()).unwrap_or(unit.len());
            let word = if end > 3 { unit[..end].trim_end_matches('s') } else { &unit[..end] };
            let (sum, times) = match word {
                "month" => (&mut months, 1),
                "year" => (&mut months, 12),
                "sec" | "second" => (&mut seconds, 1),
                "min" | "minute" => (&mut seconds, 60),
                "hour" => (&mut seconds, 3600),
                "day" => (&mut days, 1),
                "week" => (&mut days, 7),
                _ => return None,
            };
            *sum = sum.checked_add(amount.checked_mul(times)?)?;
            rest = unit[end..].trim_start();
        }
        if months != 0 {
            time = on_the_calendar(time, laravel::time::Span::new().try_months(months).ok()?).ok()?;
        }
        if days != 0 {
            time = clock(time).checked_add(laravel::time::Span::new().try_days(days).ok()?).ok()?.timestamp();
        }
        if seconds != 0 {
            time = clock(time).checked_add(laravel::time::Span::new().try_seconds(seconds).ok()?).ok()?.timestamp();
        }
        Some(time)
    }

    /// The date and hour that a text says, when it is a whole one and says no timezone.
    fn local_time(value: &str) -> Option<laravel::time::civil::DateTime> {
        let value = value.trim();
        let hour = value.get(10..).unwrap_or_default();
        if hour.contains(['Z', '+', '-']) || !value.get(..10)?.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-') {
            return None;
        }
        if hour.is_empty() { format!("{value}T00:00:00") } else { value.replacen(' ', "T", 1) }.parse().ok()
    }

    /// The offset that a date says after its hour: `+02:00`, `-0500` or `Z`.
    pub fn offset_of(value: &str) -> Option<laravel::time::tz::Offset> {
        let hour = value.trim().get(11..)?;
        let (sign, digits) = match hour.find(['+', '-']) {
            None => return hour.ends_with(['Z', 'z']).then_some(laravel::time::tz::Offset::UTC),
            Some(at) => (if hour[at..].starts_with('-') { -1 } else { 1 }, hour[at + 1..].replace(':', "")),
        };
        if digits.len() != 4 || !digits.bytes().all(|digit| digit.is_ascii_digit()) {
            return None;
        }
        laravel::time::tz::Offset::from_seconds(sign * (digits[..2].parse::<i32>().ok()? * 3600 + digits[2..].parse::<i32>().ok()? * 60)).ok()
    }

    /// A date that `Carbon::parse($text, 'Europe/Madrid')` gave: `2026-10-28 23:30:00+01:00`, and with its microseconds
    /// the end of that day.
    pub fn told_with_offset(time: &[u8]) -> bool {
        let Some((moment, rest)) = time.split_at_checked(19) else { return false };
        let offset = if let [b'.', _, _, _, _, _, _, offset @ ..] = rest { offset } else { rest };
        matches!(moment, [.., b' ', _, _, b':', _, _, b':', _, _]) && matches!(offset, [b'+' | b'-', _, _, b':', _, _])
    }

    pub fn parse_time(value: &str) -> Result<laravel::time::Timestamp> {
        // One that starts with its year says nothing of now.
        if !value.trim_start().get(..5).is_some_and(|year| year.ends_with('-') && year[..4].bytes().all(|byte| byte.is_ascii_digit())) {
            if let Some(time) = relative_time(value) {
                return Ok(time);
            }
        }
        // `2026-09-16T10:00:00 Europe/Madrid`: the zone that the text names, not the application's.
        #[cfg(rust_data)]
        if let Some((local, zone)) = value.trim().rsplit_once(' ').filter(|(_, zone)| zone.contains('/')) {
            if let (Ok(local), Ok(zone)) = (local.trim().replacen(' ', "T", 1).parse::<laravel::time::civil::DateTime>(), laravel::time::tz::TimeZone::get(zone)) {
                return Ok(zone.to_ambiguous_timestamp(local).compatible()?);
            }
        }
        let value = value.trim().replacen(' ', "T", 1);
        if let Ok(time) = value.parse::<laravel::time::Timestamp>() {
            return Ok(time);
        }
        let value = if value.len() == 10 { format!("{value}T00:00:00") } else { value };
        #[cfg(rust_data)]
        if let Ok(local) = value.parse::<laravel::time::civil::DateTime>() {
            let time = zone().to_ambiguous_timestamp(local);
            // The text doesn't say which of the two it is.
            if matches!(time.offset(), laravel::time::tz::AmbiguousOffset::Fold { .. }) {
                return Err(format!("needs PHP ({value}, an hour that the change of the clocks repeats)").into());
            }
            return Ok(time.compatible()?);
        }
        Ok(format!("{value}Z").parse::<laravel::time::Timestamp>().map_err(|_| format!("{value:?} is not a date"))?)
    }

    /// `Carbon::create(2026, 2, 31)`: the parts of a date in its timezone, where those that are too many roll over to the
    /// next month, day or hour, and one that is null is that of now.
    fn created_date(parts: &[Value]) -> Result<String> {
        let part = |at: usize, name: &str, unsaid: i64, of_now: std::ops::Range<usize>| -> Result<i64> {
            match parts.get(at) {
                None => Ok(unsaid),
                Some(Null) => Ok(now()[of_now].parse()?),
                Some(Int(part)) => Ok(*part),
                Some(Text(part)) => Ok(std::str::from_utf8(part)?.parse().map_err(|_| format!("needs PHP (Carbon::create() with {} as its {name})", String::from_utf8_lossy(part)))?),
                Some(_) => Err(format!("needs PHP (Carbon::create() with a {name} that is no whole number)").into()),
            }
        };
        let year = part(0, "year", 0, 0..4)?;
        let small = |at: usize, name: &str, unsaid: i64, of_now: std::ops::Range<usize>| -> Result<i64> {
            match part(at, name, unsaid, of_now)? {
                part @ 0..=99 => Ok(part),
                part => Err(format!("needs PHP (Carbon::create() refuses {part} as a {name})").into()),
            }
        };
        let (month, day) = (small(1, "month", 1, 5..7)?, small(2, "day", 1, 8..10)?);
        let (hour, minute, second) = (small(3, "hour", 0, 11..13)?, small(4, "minute", 0, 14..16)?, small(5, "second", 0, 17..19)?);
        match parts.get(6..).unwrap_or_default() {
            [] | [Null] => {}
            [Text(name)] if zone().iana_name().is_some_and(|zone| zone.as_bytes() == name.as_slice()) => {}
            _ => return Err("needs PHP (Carbon::create() in another timezone)".into()),
        }
        let months = year * 12 + month - 1;
        let (year, month) = (months.div_euclid(12), months.rem_euclid(12) + 1);
        // The text of the other years has no place for them.
        if !(1..=9990).contains(&year) {
            return Err("needs PHP (Carbon::create() with a year of other than four digits)".into());
        }
        let first = laravel::time::civil::Date::new(i16::try_from(year)?, i8::try_from(month)?, 1)?.at(0, 0, 0, 0);
        let seconds = (day - 1) * 86_400 + hour * 3600 + minute * 60 + second;
        let local = laravel::time::Timestamp::from_second(laravel::time::tz::TimeZone::UTC.to_ambiguous_timestamp(first).compatible()?.as_second() + seconds)?.to_zoned_datetime(laravel::time::tz::TimeZone::UTC);
        // An hour that the change of the clocks skips is the one after it.
        let written = local.strftime("%04Y-%m-%d %H:%M:%S").to_string();
        let made = format_time(parse_time(&written)?);
        // The clocks of old were not told by whole minutes.
        if year < 1000 && made != written {
            return Err("needs PHP (Carbon::create() with a year of other than four digits)".into());
        }
        Ok(made)
    }

    /// PHP's crc32(): the IEEE CRC-32 of the bytes.
    pub fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }

    /// Str::uuid7(): greater than the last one also within a millisecond, as PHP's, so that the rows of a test sort by id
    /// in the order it made them. PHP adds a random step to the last id then.
    pub fn uuid7() -> String {
        static LAST: std::sync::Mutex<u128> = std::sync::Mutex::new(0);
        let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let new = laravel::str::uuid7().as_u128();
        // The first random bit after the variant starts as zero, which leaves room for the steps of a millisecond.
        *last = if new >> 80 > *last >> 80 { new & !(1 << 61) } else { *last + 1 + (new & 0xff_ffff) };
        laravel::str::Uuid::from_u128(*last).to_string()
    }

    /// Str::orderedUuid(): a version 4 whose first 48 bits are the time, in the ticks of 10 microseconds of Laravel's.
    /// Each one takes a later tick than the last: PHP needs longer than that for a row, and Rust doesn't.
    pub fn ordered_uuid() -> String {
        static LAST: std::sync::Mutex<u128> = std::sync::Mutex::new(0);
        let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        *last = (since.as_micros() / 10).max(*last + 1);
        let ticks = format!("{:012x}", *last);
        format!("{}-{}{}", &ticks[..8], &ticks[8..], &uuid4()[13..])
    }

    /// Str::uuid() and Faker's uuid: version 4, as Laravel's.
    pub fn uuid4() -> String {
        laravel::str::uuid().to_string()
    }

    pub fn random_text(length: usize) -> String {
        const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        (0..length).map(|_| CHARS[(next_random() % CHARS.len() as u64) as usize] as char).collect()
    }

    /// A number between two, as PHP draws it: the next one of its list after `mt_srand()`, and any one without it.
    fn drawn(from: i64, to: i64) -> i64 {
        let wide = to.wrapping_sub(from) as u64;
        let seeded = STATE.with_borrow_mut(|state| state.twister.as_mut().map(|twister| twister.below(wide)));
        from.wrapping_add(seeded.unwrap_or_else(|| if wide == u64::MAX { next_random() } else { next_random() % (wide + 1) }) as i64)
    }

    /// The Mersenne Twister of PHP, which gives the same numbers for the same seed.
    pub struct Twister {
        state: Vec<u32>,
        next: usize,
    }

    impl Twister {
        const SIZE: usize = 624;

        pub fn new(seed: u32) -> Self {
            let mut state = vec![seed];
            for at in 1..Self::SIZE as u32 {
                let before = state[at as usize - 1];
                state.push(1_812_433_253_u32.wrapping_mul(before ^ (before >> 30)).wrapping_add(at));
            }
            Self { state, next: Self::SIZE }
        }

        pub fn draw(&mut self) -> u32 {
            if self.next == Self::SIZE {
                for at in 0..Self::SIZE {
                    let (one, after) = (self.state[at], self.state[(at + 1) % Self::SIZE]);
                    let mixed = (one & 0x8000_0000) | (after & 0x7fff_ffff);
                    let odd = if after & 1 == 1 { 0x9908_b0df } else { 0 };
                    self.state[at] = self.state[(at + 397) % Self::SIZE] ^ (mixed >> 1) ^ odd;
                }
                self.next = 0;
            }
            let mut number = self.state[self.next];
            self.next += 1;
            number ^= number >> 11;
            number ^= (number << 7) & 0x9d2c_5680;
            number ^= (number << 15) & 0xefc6_0000;
            number ^ (number >> 18)
        }

        /// From zero to this one. Those of the last part, which isn't whole, are drawn again.
        fn below(&mut self, most: u64) -> u64 {
            let wide = most > u64::from(u32::MAX);
            let mut next = || if wide { u64::from(self.draw()) | (u64::from(self.draw()) << 32) } else { u64::from(self.draw()) };
            let all = if wide { u64::MAX } else { u64::from(u32::MAX) };
            let mut number = next();
            if most == all {
                return number;
            }
            let count = most + 1;
            if !count.is_power_of_two() {
                while number > all - (all % count) - 1 {
                    number = next();
                }
            }
            number % count
        }
    }

    fn next_random() -> u64 {
        STATE.with_borrow_mut(|state| {
            if state.seed == 0 {
                state.seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
            }
            // xorshift64*
            let mut x = state.seed;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            state.seed = x;
            x.wrapping_mul(0x2545_f491_4f6c_dd1d)
        })
    }

    fn bytes_of(value: &Value) -> Result<Vec<u8>> {
        Ok(match value {
            Text(bytes) => bytes.clone(),
            other => string(other)?.into_bytes(),
        })
    }

    fn unhex(hex: &str) -> Vec<u8> {
        (0..hex.len()).step_by(2).filter_map(|at| u8::from_str_radix(&hex[at..at + 2], 16).ok()).collect()
    }

    /// HMAC-SHA256, as PHP's `hash_hmac('sha256', $data, $key)` writes it.
    pub fn hmac_sha256_hex(key: &[u8], data: &[u8]) -> String {
        let mut block = if key.len() > 64 { unhex(&sha256_hex(key)) } else { key.to_vec() };
        block.resize(64, 0);
        let inner: Vec<u8> = block.iter().map(|byte| byte ^ 0x36).chain(data.iter().copied()).collect();
        let outer: Vec<u8> = block.iter().map(|byte| byte ^ 0x5c).chain(unhex(&sha256_hex(&inner))).collect();
        sha256_hex(&outer)
    }

    pub fn sha256_hex(data: &[u8]) -> String {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
            0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
            0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
            0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
            0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
            0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
            0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
        ];
        let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
        let mut message = data.to_vec();
        message.push(0x80);
        while message.len() % 64 != 56 {
            message.push(0);
        }
        message.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
        for chunk in message.chunks(64) {
            let mut w = [0u32; 64];
            for i in 0..16 {
                w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
            }
            let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
            for i in 0..64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ (!e & g);
                let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let t2 = s0.wrapping_add(maj);
                hh = g;
                g = f;
                f = e;
                e = d.wrapping_add(t1);
                d = c;
                c = b;
                b = a;
                a = t1.wrapping_add(t2);
            }
            for (slot, value) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
                *slot = slot.wrapping_add(value);
            }
        }
        h.iter().map(|word| format!("{word:08x}")).collect()
    }

    // --- Faker -----------------------------------------------------------------

    /// The formatters of PHP's Faker that the generated factories call, with plausible values.
    pub struct Faker {
        /// `$this` in what a factory writes.
        pub factory: Value,
    }

    // fake() gives as many values as Faker has: with fewer, two rows of a test have the same name now and then, and a
    // search by it finds one too many. The parts of a name have one length, so that none is within another.
    const FIRST: [&[&str]; 3] = [
        &["Al", "An", "Be", "Bi", "Ca", "Co", "Da", "De", "El", "Em", "Fa", "Fe", "Ga", "Gi", "He", "In", "Ja", "Jo", "Ka", "La", "Le", "Lu", "Ma", "Mi", "Na", "No", "Pa", "Re", "Sa", "Te"],
        &["bi", "da", "la", "li", "ma", "mi", "na", "ni", "ri", "vi"],
        &["an", "da", "el", "la", "na", "no", "ra", "ro", "ta", "to"],
    ];
    const LAST: [&[&str]; 2] = [
        &["Alc", "Bal", "Bar", "Bel", "Cam", "Car", "Cas", "Cor", "Dal", "Fal", "Fer", "Gal", "Gar", "Lam", "Lor", "Mar", "Mon", "Nav", "Pal", "Per", "Ros", "Sal", "Tor", "Val"],
        &["ales", "ando", "ares", "aria", "bera", "cano", "dano", "dero", "cedo", "ella", "enas", "eros", "ines", "iras", "mora", "ollo", "onte", "osta", "tera", "uela"],
    ];
    const WORDS: &[&str] = &["consequatur", "perferendis", "voluptatem", "accusantium", "doloremque", "aperiam", "eaque", "inventore", "veritatis", "quasi", "architecto", "beatae", "vitae", "dicta", "explicabo", "aspernatur", "fugit", "consequuntur", "magni", "dolores", "ratione", "sequi", "nesciunt", "neque", "ipsum", "consectetur", "adipisci", "velit", "numquam", "tempora", "incidunt", "labore", "magnam", "aliquam", "quaerat", "minima", "veniam", "nostrum", "exercitationem", "ullam", "corporis", "suscipit", "laboriosam", "aliquid", "commodi", "autem", "reprehenderit", "nihil", "molestiae", "iusto", "dignissimos", "ducimus", "blanditiis", "praesentium", "laudantium", "totam", "deleniti", "atque", "corrupti", "molestias", "excepturi", "occaecati", "cupiditate", "provident", "perspiciatis", "omnis", "natus", "error", "similique", "culpa", "officia", "deserunt", "mollitia", "laborum", "harum", "quidem", "rerum", "facilis", "expedita", "distinctio", "libero", "tempore", "soluta", "nobis", "eligendi", "optio", "cumque", "impedit", "porro", "quisquam", "minus", "maxime", "placeat", "facere", "possimus", "assumenda", "repellendus", "temporibus", "quibusdam", "fugiat", "nulla", "pariatur", "accusamus", "debitis", "necessitatibus", "saepe", "eveniet", "repudiandae", "recusandae", "itaque", "earum", "tenetur", "sapiente", "delectus", "reiciendis", "maiores", "doloribus", "asperiores", "repellat"];
    const PLACES: &[&str] = &["Aldea", "Alto", "Bahía", "Campo", "Costa", "Llano", "Monte", "Puerto", "Punta", "Torre", "Valle", "Villa"];
    const COUNTRIES: &[&str] = &["Afghanistan", "Albania", "Algeria", "Andorra", "Angola", "Argentina", "Armenia", "Aruba", "Australia", "Austria", "Azerbaijan", "Bahamas", "Bahrain", "Bangladesh", "Barbados", "Belarus", "Belgium", "Belize", "Benin", "Bermuda", "Bhutan", "Bolivia", "Botswana", "Brazil", "Bulgaria", "Burundi", "Cambodia", "Cameroon", "Canada", "Chad", "Chile", "China", "Colombia", "Comoros", "Congo", "Croatia", "Cuba", "Cyprus", "Denmark", "Djibouti", "Ecuador", "Egypt", "Eritrea", "Estonia", "Ethiopia", "Fiji", "Finland", "France", "Gabon", "Gambia", "Georgia", "Germany", "Ghana", "Gibraltar", "Greece", "Greenland", "Grenada", "Guadeloupe", "Guam", "Guatemala", "Guernsey", "Guyana", "Haiti", "Honduras", "Hungary", "Iceland", "India", "Indonesia", "Iran", "Iraq", "Ireland", "Israel", "Italy", "Jamaica", "Japan", "Jordan", "Kazakhstan", "Kenya", "Kiribati", "Korea", "Kuwait", "Latvia", "Lebanon", "Lesotho", "Liberia", "Liechtenstein", "Lithuania", "Luxembourg", "Macao", "Macedonia", "Madagascar", "Malawi", "Malaysia", "Maldives", "Malta", "Martinique", "Mauritania", "Mauritius", "Mexico", "Micronesia", "Moldova", "Monaco", "Mongolia", "Montenegro", "Morocco", "Mozambique", "Myanmar", "Namibia", "Nauru", "Nepal", "Netherlands", "Nicaragua", "Nigeria", "Norway", "Pakistan", "Palau", "Panama", "Paraguay", "Peru", "Philippines", "Poland", "Portugal", "Qatar", "Romania", "Rwanda", "Samoa", "Senegal", "Serbia", "Seychelles", "Singapore", "Slovenia", "Somalia", "Spain", "Sudan", "Suriname", "Sweden", "Switzerland", "Taiwan", "Tajikistan", "Tanzania", "Thailand", "Togo", "Tonga", "Tunisia", "Turkey", "Turkmenistan", "Tuvalu", "Uganda", "Ukraine", "Uruguay", "Uzbekistan", "Vanuatu", "Venezuela", "Vietnam", "Yemen", "Zambia", "Zimbabwe"];

    impl Faker {
        fn pick(&self, items: &[&str]) -> String {
            items[(next_random() % items.len() as u64) as usize].to_owned()
        }

        fn first_name(&self) -> String {
            FIRST.iter().map(|part| self.pick(part)).collect()
        }

        fn last_name(&self) -> String {
            LAST.iter().map(|part| self.pick(part)).collect()
        }

        fn number(&self, min: i64, max: i64) -> i64 {
            if max <= min {
                return min;
            }
            min + (next_random() % (max - min + 1) as u64) as i64
        }

        fn words(&self, count: usize) -> String {
            (0..count).map(|_| self.pick(WORDS)).collect::<Vec<_>>().join(" ")
        }

        fn sentence(&self) -> String {
            let mut sentence = self.words(self.number(4, 8) as usize);
            if let Some(first) = sentence.get(..1) {
                sentence = first.to_uppercase() + &sentence[1..];
            }
            sentence + "."
        }

        /// A text of the characters, classes, groups and repetitions that Faker's regexify() knows.
        fn regexify(&self, pattern: &str) -> Result<String> {
            let pattern = pattern.strip_prefix('/').and_then(|rest| rest.strip_suffix('/')).unwrap_or(pattern);
            let pattern = pattern.strip_prefix('^').unwrap_or(pattern);
            let letters: Vec<char> = pattern.strip_suffix('$').unwrap_or(pattern).chars().collect();
            let mut at = 0;
            let made = self.alternatives(&letters, &mut at)?;
            if at < letters.len() { Err(format!("needs PHP (fake()->regexify('{pattern}'))").into()) } else { Ok(made) }
        }

        fn alternatives(&self, letters: &[char], at: &mut usize) -> Result<String> {
            let mut options = vec![self.sequence(letters, at)?];
            while letters.get(*at) == Some(&'|') {
                *at += 1;
                options.push(self.sequence(letters, at)?);
            }
            Ok(options.swap_remove((next_random() % options.len() as u64) as usize))
        }

        fn sequence(&self, letters: &[char], at: &mut usize) -> Result<String> {
            let mut made = String::new();
            while let Some(letter) = letters.get(*at).copied().filter(|letter| !matches!(letter, '|' | ')')) {
                let start = *at;
                let one = |at: &mut usize| -> Result<String> {
                    *at = start + 1;
                    let escaped = |letter: char| -> Option<Vec<char>> {
                        match letter {
                            'd' => Some(('0'..='9').collect()),
                            'w' => Some(('a'..='z').collect()),
                            letter if letter.is_ascii_alphanumeric() => None,
                            letter => Some(vec![letter]),
                        }
                    };
                    let strange = || format!("needs PHP (fake()->regexify('{}'))", letters.iter().collect::<String>());
                    let choices: Vec<char> = match letter {
                        '(' => {
                            if letters.get(*at) == Some(&'?') {
                                return Err(strange().into());
                            }
                            let inner = self.alternatives(letters, at)?;
                            if letters.get(*at) != Some(&')') {
                                return Err(strange().into());
                            }
                            *at += 1;
                            return Ok(inner);
                        }
                        '[' => {
                            let mut choices = Vec::new();
                            if letters.get(*at) == Some(&'^') {
                                return Err(strange().into());
                            }
                            loop {
                                let letter = *letters.get(*at).ok_or_else(strange)?;
                                *at += 1;
                                match letter {
                                    ']' => break,
                                    '\\' => {
                                        choices.extend(letters.get(*at).copied().and_then(escaped).ok_or_else(strange)?);
                                        *at += 1;
                                    }
                                    first if letters.get(*at) == Some(&'-') && letters.get(*at + 1).is_some_and(|last| *last != ']') => {
                                        choices.extend(first..=letters[*at + 1]);
                                        *at += 2;
                                    }
                                    letter => choices.push(letter),
                                }
                            }
                            choices
                        }
                        '\\' => {
                            let choices = letters.get(*at).copied().and_then(escaped).ok_or_else(strange)?;
                            *at += 1;
                            choices
                        }
                        '.' => ('a'..='z').collect(),
                        '*' | '+' | '?' | '{' => return Err(strange().into()),
                        letter => vec![letter],
                    };
                    if choices.is_empty() {
                        return Err(strange().into());
                    }
                    Ok(choices[(next_random() % choices.len() as u64) as usize].to_string())
                };
                let first = one(at)?;
                let after = *at;
                let (least, most, end) = match letters.get(after) {
                    Some('?') => (0, 1, after + 1),
                    Some('*') => (0, 3, after + 1),
                    Some('+') => (1, 3, after + 1),
                    Some('{') => {
                        let close = letters[after..].iter().position(|letter| *letter == '}').ok_or("a repetition without its end")? + after;
                        let written: String = letters[after + 1..close].iter().collect();
                        let (least, most) = written.split_once(',').unwrap_or((&written, &written));
                        let least: i64 = least.trim().parse().unwrap_or(0);
                        (least, most.trim().parse().unwrap_or(least + 3), close + 1)
                    }
                    _ => (1, 1, after),
                };
                for turn in 0..self.number(least, most) {
                    made.push_str(&if turn == 0 { first.clone() } else { one(at)? });
                }
                *at = end;
            }
            Ok(made)
        }

        /// PHP's Faker draws from `mt_rand()`: after `mt_srand()` its values are always the same ones, which ours aren't.
        fn unseeded() -> Result<()> {
            if STATE.with_borrow(|state| state.twister.is_some()) { Err("needs PHP (fake() after mt_srand())".into()) } else { Ok(()) }
        }

        /// `fake()->$formatter(...$args)`, or `fake()->unique()->$formatter(...)` when `unique`.
        pub fn value(&mut self, formatter: &str, args: &[Value], unique: bool) -> Result<Value> {
            Self::unseeded()?;
            for attempt in 0..10_000 {
                let mut value = self.format(formatter, args)?;
                if !unique {
                    return Ok(value);
                }
                let given = STATE.with_borrow(|state| state.unique.get(formatter).map_or(0, HashSet::len));
                // Our values end before Faker's: one more of its own.
                if attempt >= 100 && given < Self::sure(formatter, args) {
                    value = text(&format!("{}{}", next_random() % 1_000_000, string(&value)?));
                }
                // Faker keeps them by the formatter alone, and 1 is not '1'.
                if STATE.with_borrow_mut(|state| state.unique.entry(formatter.to_owned()).or_default().insert(format!("{value:?}"))) {
                    return Ok(value);
                }
            }
            if Self::exact(formatter, args) {
                return Err(exception_of("OverflowException", "Maximum retries of 10000 reached without finding a unique value"));
            }
            Err(format!("needs PHP (fake()->unique()->{formatter}() has no more values here, and Faker may have)").into())
        }

        /// Whether our values are Faker's one by one, so that its own end where ours do.
        fn exact(formatter: &str, args: &[Value]) -> bool {
            match formatter {
                "randomDigit" | "randomDigitNotNull" | "randomElement" | "randomKey" | "boolean" | "bothify" | "numerify" | "lexify" => true,
                "randomElements" => matches!(args, [_] | [_, Int(_), ..]),
                "numberBetween" => matches!(args, [Int(_), Int(_)]),
                "randomNumber" => matches!(args, [Int(1..=9), ..]),
                "randomFloat" => matches!(args, [Int(_), _, _]),
                _ => false,
            }
        }

        /// Up to how many different values we go on making when ours end. An estimate of what Faker has, by its
        /// English lists: a locale may have fewer.
        fn sure(formatter: &str, args: &[Value]) -> usize {
            match (formatter, args) {
                ("sentence" | "slug", [] | [Int(4..)]) | ("text", [] | [Int(25..)]) | ("realText", []) | ("paragraph", _) => usize::MAX,
                // Faker's list has 182 words.
                ("word" | "jobTitle", _) | ("sentence" | "slug", [Int(1..), ..]) => 180,
                ("name" | "userName" | "company" | "catchPhrase" | "bs" | "streetName" | "streetAddress" | "address" | "city", _) => 1000,
                _ => 0,
            }
        }

        fn format(&mut self, formatter: &str, args: &[Value]) -> Result<Value> {
            let int = |i: usize, default: i64| match args.get(i) {
                Some(Int(n)) => *n,
                _ => default,
            };
            let user = || format!("{}.{}{}", self.first_name(), self.last_name(), next_random() % 1000).to_lowercase();
            Ok(text(&match formatter {
                "name" => format!("{} {}", self.first_name(), self.last_name()),
                "firstName" | "firstNameMale" | "firstNameFemale" => self.first_name(),
                "lastName" => self.last_name(),
                "userName" => user(),
                "safeEmail" | "email" | "freeEmail" | "companyEmail" => format!("{}@example.{}", user(), if formatter == "companyEmail" { "com" } else { "org" }),
                "phoneNumber" | "e164PhoneNumber" | "phone" => format!("+346{:08}", next_random() % 100_000_000),
                "company" => match next_random() % 3 {
                    0 => format!("{} {}", self.last_name(), self.pick(&["and Sons", "Group", "Inc", "LLC", "Ltd", "PLC"])),
                    1 => format!("{}-{}", self.last_name(), self.last_name()),
                    _ => format!("{}, {} and {}", self.last_name(), self.last_name(), self.last_name()),
                },
                "catchPhrase" | "bs" | "jobTitle" => self.words(3),
                "word" => self.pick(WORDS),
                // Lists, unless the second argument asks for one text.
                "words" | "sentences" | "paragraphs" => {
                    let count = int(0, 3).max(0) as usize;
                    let items: Vec<String> = (0..count).map(|_| if formatter == "words" { self.pick(WORDS) } else { self.sentence() }).collect();
                    if !args.get(1).is_some_and(Value::truthy) {
                        return Ok(answers::list_of(items.iter().map(|item| text(item))));
                    }
                    items.join(if formatter == "paragraphs" { "\n\n" } else { " " })
                }
                "sentence" if !args.is_empty() => {
                    let words = self.words(int(0, 6).max(1) as usize);
                    format!("{}{}.", words[..1].to_uppercase(), &words[1..])
                }
                "sentence" => self.sentence(),
                "paragraph" => (0..3).map(|_| self.sentence()).collect::<Vec<_>>().join(" "),
                // As many whole words as the length has room for.
                "text" | "realText" => {
                    let most = int(0, 200).max(5) as usize;
                    let mut written = self.pick(WORDS);
                    loop {
                        let word = self.pick(WORDS);
                        if written.len() + word.len() + 2 > most {
                            break;
                        }
                        written = format!("{written} {word}");
                    }
                    written.truncate(most - 1);
                    format!("{}{}.", written[..1].to_uppercase(), &written[1..])
                }
                "slug" => self.words(int(0, 3).max(1) as usize).replace(' ', "-"),
                "regexify" => self.regexify(&args.first().map_or_else(|| Ok(String::new()), string)?)?,
                "latitude" | "longitude" => return Ok(Float(self.number(-80_000_000, 80_000_000) as f64 / 1e6)),
                "buildingNumber" => self.number(1, 200).to_string(),
                "companySuffix" => self.pick(&["S.L.", "S.A.", "Group"]),
                "domainWord" => self.pick(WORDS),
                "month" => format!("{:02}", self.number(1, 12)),
                "unixTime" => return Ok(Int(self.number(0, laravel::now().timestamp().as_second()))),
                "iso8601" => clock(laravel::now().timestamp()).strftime("%Y-%m-%dT%H:%M:%S+0000").to_string(),
                "randomElements" => {
                    let Some(Array(items)) = args.first() else { return Err("randomElements needs an array".into()) };
                    let (mut left, count, repeats) = (items.clone(), int(1, 1).max(0) as usize, args.get(2).is_some_and(Value::truthy));
                    if !repeats && count > left.len() {
                        return Err(Box::new(Failed(format!("Cannot get {count} elements, only {} in array", left.len()))));
                    }
                    let mut chosen = Vec::new();
                    while chosen.len() < count && !left.is_empty() {
                        let at = (next_random() % left.len() as u64) as usize;
                        let value = if repeats { left[at].1.clone() } else { left.swap_remove(at).1 };
                        chosen.push((Int(chosen.len() as i64), value));
                    }
                    return Ok(Array(chosen));
                }
                "randomKey" => match args.first() {
                    Some(Array(items)) if !items.is_empty() => return Ok(items[(next_random() % items.len() as u64) as usize].0.clone()),
                    _ => return Ok(Null),
                },
                "secondaryAddress" => format!("Piso {}", self.number(1, 9)),
                "streetName" => format!("Calle {} {}", self.first_name(), self.last_name()),
                "monthName" => self.pick(&["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]),
                "dayOfMonth" => format!("{:02}", self.number(1, 28)),
                "year" => self.number(1970, 2025).to_string(),
                "fileExtension" => self.pick(&["pdf", "png", "txt", "csv", "zip"]),
                "mimeType" => self.pick(&["application/pdf", "image/png", "text/plain", "text/csv", "application/zip"]),
                "swiftBicNumber" => format!("{}ESMM", self.pick(&["BSCH", "CAIX", "BBVA", "SABA"])),
                "bankAccountNumber" => format!("{:012}", next_random() % 1_000_000_000_000),
                "title" => self.pick(&["Mr.", "Mrs.", "Ms.", "Dr."]),
                "address" | "streetAddress" => format!("Calle {} {} {}", self.first_name(), self.last_name(), self.number(1, 200)),
                "city" => format!("{} {} de {}", self.pick(PLACES), self.first_name(), self.last_name()),
                "state" | "region" => self.last_name(),
                "country" => self.pick(COUNTRIES),
                "countryCode" => self.pick(&["ES", "PT", "FR", "IT", "DE", "MX"]),
                "postcode" | "postalCode" => format!("{:05}", next_random() % 100_000),
                "url" => format!("https://{}.example.com/{}", self.pick(WORDS), self.pick(WORDS)),
                "domainName" => format!("{}.example.com", self.pick(WORDS)),
                "uuid" => uuid4(),
                "ipv4" | "localIpv4" => format!("10.{}.{}.{}", next_random() % 255, next_random() % 255, next_random() % 255),
                "md5" => sha256_hex(&next_random().to_le_bytes())[..32].to_owned(),
                "sha1" => sha256_hex(&next_random().to_le_bytes())[..40].to_owned(),
                "sha256" => sha256_hex(&next_random().to_le_bytes()),
                "hexColor" | "hexcolor" | "safeHexColor" => format!("#{:06x}", next_random() % 0x100_0000),
                "colorName" | "safeColorName" => self.pick(&["red", "green", "blue", "yellow", "purple", "orange"]),
                "randomLetter" => self.pick(&["a", "b", "c", "d", "e", "f"]),
                "locale" | "languageCode" => self.pick(&["es", "en"]),
                "timezone" => "Europe/Madrid".to_owned(),
                "currencyCode" => "EUR".to_owned(),
                "iban" if args.first().is_none_or(|code| *code == Null || *code == text("ES")) => {
                    let account = format!("{:010}{:010}", next_random() % 10_000_000_000, next_random() % 10_000_000_000);
                    // Its two digits make the whole number, with ES as 1428, leave 1 when divided by 97.
                    let rest = format!("{account}142800").bytes().fold(0u32, |rest, digit| (rest * 10 + u32::from(digit - b'0')) % 97);
                    format!("ES{:02}{account}", 98 - rest)
                }
                "random" => random_text(int(0, 16) as usize),
                "password" => random_text(self.number(int(0, 6), int(1, 20).max(int(0, 6))) as usize),
                "dateTimeBetween" if !args.is_empty() => {
                    let at = |value: Option<&Value>| -> Result<laravel::time::Timestamp> {
                        match value {
                            None => Ok(laravel::now().timestamp()),
                            Some(value) => parse_time(&string(&super::rust_backend::php("\\Illuminate\\Support\\Carbon::parse($value)", vec![value.clone()])?)?),
                        }
                    };
                    let (from, to) = (at(args.first())?.as_second(), at(args.get(1))?.as_second());
                    format_time(laravel::time::Timestamp::from_second(from + (next_random() % (to - from).max(1) as u64) as i64)?)
                }
                "dateTime" | "dateTimeThisYear" | "dateTimeThisMonth" | "dateTimeBetween" | "past" => {
                    format_time(laravel::now().timestamp().checked_sub(laravel::time::SignedDuration::from_secs((next_random() % (30 * 86_400)) as i64))?)
                }
                "date" | "time" => {
                    let format = match args {
                        [] => text(if formatter == "date" { "Y-m-d" } else { "H:i:s" }),
                        [format] => format.clone(),
                        _ => return Err(format!("needs PHP (fake()->{formatter}() up to a date)").into()),
                    };
                    let format = strftime_of(&string(&format)?).map_err(|error| format!("needs PHP ({error})"))?;
                    clock(laravel::now().timestamp()).strftime(&format).to_string()
                }
                "randomNumber" | "randomDigit" | "randomDigitNotNull" | "numberBetween" | "randomFloat" | "boolean" | "randomElement" => {
                    return Ok(match formatter {
                        "randomNumber" => {
                            let most = 10i64.pow(int(0, 5).clamp(1, 9) as u32);
                            Int(self.number(if args.get(1).is_some_and(Value::truthy) { most / 10 } else { 0 }, most - 1))
                        }
                        "randomDigit" => Int(self.number(0, 9)),
                        "randomDigitNotNull" => Int(self.number(1, 9)),
                        "numberBetween" => {
                            let (one, other) = (int(0, 0), int(1, 2_147_483_647));
                            Int(self.number(one.min(other), one.max(other)))
                        }
                        // Between its limits, with no more decimals than asked for.
                        "randomFloat" => {
                            let limit = |at: usize, default: f64| match args.get(at) {
                                Some(Int(number)) => *number as f64,
                                Some(Float(number)) => *number,
                                _ => default,
                            };
                            let least = limit(1, 0.0);
                            let most = limit(2, least.max(0.0) + 1000.0);
                            let (least, most) = (least.min(most), least.max(most));
                            let scale = 10f64.powi(int(0, 2).clamp(0, 9) as i32);
                            let number = least + (most - least) * (next_random() % 1_000_000_001) as f64 / 1e9;
                            Float(((number * scale).round() / scale).clamp(least, most))
                        }
                        "boolean" => Bool(self.number(1, 100) <= int(0, 50)),
                        _ => match args.first() {
                            Some(Array(items)) if !items.is_empty() => items[(next_random() % items.len() as u64) as usize].1.clone(),
                            _ => return Err("randomElement needs an array".into()),
                        },
                    });
                }
                // '#%??' → a digit for each #, one that is not 0 for each %, a letter for each ?, as Faker's.
                "bothify" | "numerify" | "lexify" => {
                    let pattern = match args.first() {
                        Some(pattern) => string(pattern)?,
                        None => match formatter {
                            "numerify" => "###",
                            "lexify" => "????",
                            _ => "## ??",
                        }
                        .to_owned(),
                    };
                    let letters = b"abcdefghijklmnopqrstuvwxyz";
                    pattern
                        .chars()
                        .map(|c| match c {
                            '#' if formatter != "lexify" => char::from(b'0' + (next_random() % 10) as u8),
                            '%' if formatter != "lexify" => char::from(b'1' + (next_random() % 9) as u8),
                            '?' if formatter != "numerify" => char::from(letters[(next_random() % 26) as usize]),
                            '*' if formatter == "bothify" => char::from(if next_random() % 2 == 0 { b'0' + (next_random() % 10) as u8 } else { letters[(next_random() % 26) as usize] }),
                            other => other,
                        })
                        .collect()
                }
                // fake()->format('city'): the formatter by its name.
                "format" if !args.is_empty() => {
                    let given: Vec<Value> = args.get(1).map(|given| array_items(given.clone()).into_iter().map(|(_, value)| value).collect()).unwrap_or_default();
                    return self.format(&string(&args[0])?, &given);
                }
                other => return Err(format!("fake()->{other}() has no Rust form in the factories").into()),
            }))
        }
    }

    // --- PHP steps -------------------------------------------------------------

    /// A helper of the project's tests, written in Rust.
    pub type Helper = fn(Vec<Value>) -> Result<Value>;

    #[cfg(rust_data)]
    const HANDLED: &str = "Illuminate\\Http\\Request";

    /// `[$object, 'method']`.
    #[cfg(rust_data)]
    fn is_method(callable: &Value) -> bool {
        matches!(callable, Array(parts) if matches!(parts.as_slice(), [(_, Object(_)), (_, Text(_))]))
    }

    /// Event::listen(RequestHandled::class, $listener): the requests that the page made since the last step, in
    /// order. The listener runs before the step that could read what it wrote.
    #[cfg(rust_data)]
    pub fn hear() -> Result<()> {
        steps::queries()?;
        logs::tell()?;
        mailer::told()?;
        let listeners = STATE.with_borrow(|state| state.listeners.clone());
        if listeners.is_empty() {
            return Ok(());
        }
        for (method, target, status) in crate::browser_data::handled()? {
            let (path, query) = target.split_once('?').unwrap_or((&target, ""));
            let path = url_decode(path).trim_matches('/').to_owned();
            let request = object(HANDLED, vec![("method".into(), text(&method)), ("path".into(), text(if path.is_empty() { "/" } else { &path })), ("query".into(), parse_query(query))]);
            let response = object("Illuminate\\Http\\Response", vec![("status".into(), Int(status))]);
            for listener in &listeners {
                let event = object("Illuminate\\Foundation\\Http\\Events\\RequestHandled", vec![("request".into(), request.clone()), ("response".into(), response.clone())]);
                language::call(listener, vec![event]).map_err(|error| told("the listener of RequestHandled", error))?;
            }
        }
        Ok(())
    }

    /// The exception of this class of the application, for a helper that knows which one PHP throws. Its class may be
    /// written without its namespace.
    #[allow(dead_code)]
    pub fn exception_of(class: &str, message: &str) -> Box<dyn std::error::Error> {
        let names = || crate::factories::EXCEPTIONS.iter().map(|(name, ..)| *name);
        let mut called = names().filter(|name| short(name) == class);
        let known = match (names().find(|name| *name == class), called.next(), called.next()) {
            (Some(exact), ..) => Some(exact),
            (None, Some(_), Some(_)) => return format!("needs PHP (two exceptions of the application are called {class}: the helper gives the whole name)").into(),
            (None, only, _) => only,
        };
        let exception = object(known.unwrap_or(class), vec![("message".into(), text(message)), ("code".into(), Int(0)), ("previous".into(), Null)]);
        language::thrown(&exception).unwrap_or_else(|error| error)
    }

    /// `$nothing->name`: PHP only warns, and Laravel throws what PHP warns of.
    pub fn read_of_null(name: &str) -> Box<dyn std::error::Error> {
        exception_of("ErrorException", &format!("Attempt to read property \"{name}\" on null"))
    }

    /// A step of PHP: what this evaluator reads runs here, the rest needs PHP.
    ///
    /// A helper has the values as the evaluator keeps them, wherever it runs: a case of an enum is its value,
    /// and a date its text.
    pub fn php(code: &str, args: Vec<Value>) -> Result<Value> {
        let moved = STATE.with_borrow_mut(|state| std::mem::take(&mut state.moved));
        #[cfg(rust_data)]
        let value = data::objects::aside(|| expression(code, args).map(|(_, value, _)| value));
        #[cfg(not(rust_data))]
        let value = expression(code, args).map(|(_, value, _)| value);
        STATE.with_borrow_mut(|state| state.moved = moved);
        value
    }

    /// The same for a step of the test, which gets the dates and the cases as the objects that PHP has.
    pub fn evaluated(code: &str, args: Vec<Value>) -> Result<Value> {
        #[cfg(rust_data)]
        hear()?;
        #[cfg(rust_data)]
        data::objects::begin();
        #[cfg(rust_data)]
        data::objects::named(code, &args);
        #[cfg(rust_data)]
        let collections = data::objects::collections();
        STATE.with_borrow_mut(|state| state.moved.retain(|(_, of_case)| *of_case));
        let found = expression(code, args);
        #[cfg(rust_data)]
        if let Ok((_, _, scope)) = &found {
            scope.give_back(&collections);
        }
        // The next step may read only its sign.
        if let Some(only) = language::only_sign(&found) {
            return Ok(language::unsized_value(only));
        }
        let (expression, value, mut scope) = found?;
        #[cfg(rust_data)]
        bindings::ended()?;
        #[cfg(rust_data)]
        let value = {
            let value = bindings::taken(value)?;
            // What PHP has for a value that the evaluator gives: the same date that a place of the step has, or a new one.
            let same = match &value {
                Text(_) => scope.date_of(&expression),
                _ => None,
            };
            let changes = scope.changes(&expression);
            let places = if let Array(_) = &value { scope.dates_in(&expression, &value) } else { Vec::new() };
            let value = scope.whole(&expression, value);
            let sealed = data::objects::sealed(&expression, value).map_err(|error| format!("{error}: {}", code.split('\0').next().unwrap_or_default()))?;
            let places = match (&sealed, same) {
                (Array(_), _) => places,
                (_, Some(id)) => vec![(Vec::new(), id)],
                _ => {
                    data::objects::noted(&sealed, changes);
                    Vec::new()
                }
            };
            Scope::hand(sealed, places)
        };
        #[cfg(not(rust_data))]
        let value = scope.whole(&expression, value);
        #[cfg(not(rust_data))]
        let _ = (expression, &mut scope);
        Ok(value)
    }

    /// Whether an error is the test's own, or says already why it needs PHP: what calls the PHP adds nothing to it.
    fn speaks_for_itself(error: &(dyn std::error::Error + 'static)) -> bool {
        error.is::<Restart>() || error.is::<ServiceException>() || error.is::<Failed>() || is_refusal(&error.to_string())
    }

    fn told(code: &str, error: Box<dyn std::error::Error>) -> Box<dyn std::error::Error> {
        if speaks_for_itself(&*error) { error } else { needs_php(code, &error.to_string()).into() }
    }

    fn expression(code: &str, args: Vec<Value>) -> Result<(Expr, Value, Scope)> {
        // php!(app, "code", a, b = 1) passes "code\0a\0b": the names of its arguments.
        let mut parts = code.split('\0');
        let code = parts.next().unwrap_or_default();
        let given: Vec<&str> = parts.collect();
        let mut parser = Parser { tokens: tokens(code).map_err(|error| needs_php(code, &error.to_string()))?, at: 0, depth: 0, returns: String::new() };
        let expression = parser.statement().map_err(|error| needs_php(code, &error))?;
        if parser.at != parser.tokens.len() {
            return Err(needs_php(code, "a statement this evaluator doesn't read").into());
        }
        // The values of the case's Rust variables, in the order the step names them.
        let mut names = Vec::new();
        if given.len() == args.len() && !given.is_empty() {
            names = given.iter().map(|name| name.to_string()).collect();
        } else {
            collect_variables(&expression, &mut names);
            names.retain(|name| !name.starts_with('&'));
        }
        #[cfg(rust_data)]
        let (args, dates): (Vec<Value>, Vec<Places>) = args.iter().map(|arg| (data::objects::opened(arg), Scope::taken(arg))).unzip();
        let all = answers::list_of(args.iter().cloned());
        let mut locals: Vec<(String, Value)> = names.into_iter().zip(args).collect();
        #[cfg(rust_data)]
        {
            let noted: Vec<(String, Value)> = locals.iter().zip(&dates).filter(|(_, places)| !places.is_empty()).map(|((name, _), places)| (format!("{name}{DATED}"), Scope::note(places))).collect();
            locals.extend(noted);
            let made: Vec<(String, Value)> = locals.iter().filter_map(|(name, value)| Some((format!("{name}{MADE}"), Int(data::objects::made(value)? as i64)))).collect();
            locals.extend(made);
        }
        // The adapter runs a step's PHP with `$args`, the values the step gives.
        if !locals.iter().any(|(name, _)| name == "args") {
            locals.push(("args".to_owned(), all));
        }
        let mut scope = Scope { locals };
        let value = scope.signed(&expression).map_err(|error| told(code, error))?;
        Ok((expression, value, scope))
    }

    /// What stops a case that the evaluator can't go on with.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Refusal {
        /// Only PHP does it.
        Php,
        /// It is of a class of the application that nobody has given to the application in Rust. A helper of the project
        /// gives it, and the same translation runs.
        Class,
    }

    const LACKS_A_CLASS: &str = "the application in Rust lacks the class ";
    const LACKS_A_METHOD: &str = "the application in Rust lacks the method ";
    /// What was asked of it follows, up to the parenthesis that closes it.
    pub const REGISTER: &str = "register it in the project's helpers (";

    /// Which of them a message says. One that needs PHP too, needs PHP.
    pub fn refusal_of(message: &str) -> Option<Refusal> {
        if message.contains("needs PHP") {
            Some(Refusal::Php)
        } else {
            [LACKS_A_CLASS, LACKS_A_METHOD].iter().any(|said| message.contains(said)).then_some(Refusal::Class)
        }
    }

    pub fn is_refusal(message: &str) -> bool {
        refusal_of(message).is_some()
    }

    /// The message for what a step asks of a class of the application that no helper answers. None for a class of a
    /// package or of PHP, which no helper stands for, and for a model, whose method may be one of Laravel's.
    pub fn lacks(class: &str, asked: &str) -> Option<String> {
        let class = class.trim_start_matches('\\');
        // A name that the application gives to one of its services: Laravel's own have no dash.
        let is_service = !class.contains('\\') && class.contains('-');
        if !is_service && !crate::factories::APPLICATION.iter().any(|space| class.starts_with(space)) || info(class).is_ok() {
            return None;
        }
        Some(format!("{LACKS_A_CLASS}{class}: {REGISTER}{asked})"))
    }

    /// The same for the place of a double of a facade: `Artisan::double`.
    pub fn lacks_place(facade: &str, asked: &str) -> String {
        format!("{LACKS_A_METHOD}{facade}::double: {REGISTER}{facade}::{asked})")
    }

    /// The same for one of its methods: the class may be there without it.
    pub fn lacks_method(class: &str, asked: &str) -> Option<String> {
        let whole = lacks(class, asked)?;
        let class = class.trim_start_matches('\\');
        let is_of_it = |name: &str| name.strip_prefix(short(class)).is_some_and(|rest| rest.starts_with("->") || rest.starts_with("::"));
        let is_there = crate::factories::ENUMS.iter().any(|(known, ..)| *known == class) || helpers().iter().any(|(name, _)| is_of_it(name));
        Some(if is_there { format!("{LACKS_A_METHOD}{asked}: {REGISTER}{class})") } else { whole })
    }

    fn needs_php(code: &str, why: &str) -> String {
        let code: String = code.chars().take(300).collect();
        format!("needs PHP ({why}): {code}")
    }

    #[derive(Clone, Debug, PartialEq)]
    enum Token {
        Variable(String),
        Name(String),
        /// The bytes of a text: "\xff" is one that no letter has.
        Text(Vec<u8>),
        Int(i64),
        Float(f64),
        Symbol(&'static str),
    }

    fn tokens(code: &str) -> Result<Vec<Token>> {
        const SYMBOLS: &[&str] = &[
            "?->", "...", "??=", "<=>", "**", "<<", ">>", "*=", "/=", "%=", "|=", "&=", "=>", "->", "::", "??", "===", "!==", "==", "!=", "<=", ">=", "&&", "||", "++", "--", "+=", "-=", ".=", "(", ")", "[", "]", "{",
            "}", ";", ",", ".", "=", "+", "-", "*", "/", "!", "<", ">", "?", ":", "%", "|", "&", "^", "~", "@",
        ];
        let chars: Vec<char> = code.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c == '/' && chars.get(i + 1) == Some(&'*') {
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            // An attribute, `#[Pure]`, says nothing to the evaluator.
            if c == '#' && chars.get(i + 1) == Some(&'[') {
                let mut depth = 0;
                while i < chars.len() {
                    depth += i32::from(chars[i] == '[') - i32::from(chars[i] == ']');
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                }
                continue;
            }
            if c == '#' || (c == '/' && chars.get(i + 1) == Some(&'/')) {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            if chars[i..].starts_with(&['<', '<', '<']) {
                let (text, end) = language::heredoc(&chars, i)?;
                out.extend(text);
                i = end;
                continue;
            }
            if c == '$' || c.is_alphabetic() || c == '_' || c == '\\' {
                let start = i;
                i += 1;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || (chars[i] == '\\' && c != '$')) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                out.push(if let Some(name) = word.strip_prefix('$') { Token::Variable(name.to_owned()) } else { Token::Name(word.trim_start_matches('\\').to_owned()) });
                continue;
            }
            if c == '0' && matches!(chars.get(i + 1), Some('x' | 'X' | 'b' | 'B')) {
                let radix = if matches!(chars[i + 1], 'x' | 'X') { 16 } else { 2 };
                let digits: String = chars[i + 2..].iter().take_while(|c| c.is_digit(radix) || **c == '_').collect();
                i += 2 + digits.len();
                out.push(Token::Int(i64::from_str_radix(&digits.replace('_', ""), radix)?));
                continue;
            }
            if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit) && !matches!(out.last(), Some(Token::Symbol(")" | "]") | Token::Variable(_) | Token::Text(_) | Token::Name(_)))) {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '_' || (chars[i] == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit))) {
                    i += 1;
                }
                // 1e5, 2.5e-3: a float.
                if matches!(chars.get(i), Some('e' | 'E')) {
                    let sign = usize::from(matches!(chars.get(i + 1), Some('+' | '-')));
                    if chars.get(i + 1 + sign).is_some_and(char::is_ascii_digit) {
                        i += 1 + sign;
                        while chars.get(i).is_some_and(char::is_ascii_digit) {
                            i += 1;
                        }
                    }
                }
                let number: String = chars[start..i].iter().filter(|c| **c != '_').collect();
                out.push(if number.contains(['.', 'e', 'E']) {
                    Token::Float(number.parse()?)
                } else if number.len() > 1 && number.starts_with('0') {
                    Token::Int(i64::from_str_radix(&number, 8)?)
                } else {
                    // An integer that doesn't fit is a float.
                    number.parse().map(Token::Int).or_else(|_| number.parse().map(Token::Float))?
                });
                continue;
            }
            if c == '\'' || c == '"' {
                let mut value: Vec<u8> = Vec::new();
                let put = |value: &mut Vec<u8>, letter: char| value.extend(letter.encode_utf8(&mut [0; 4]).bytes());
                let mut parts: Vec<(Vec<u8>, Option<String>)> = Vec::new();
                i += 1;
                while i < chars.len() && chars[i] != c {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        let next = chars[i + 1];
                        match (c, next) {
                            ('\'', '\'' | '\\') => put(&mut value, next),
                            ('"', 'n') => put(&mut value, '\n'),
                            ('"', 't') => put(&mut value, '\t'),
                            ('"', '"' | '\\' | '$') => put(&mut value, next),
                            ('"', 'r') => put(&mut value, '\r'),
                            ('"', 'v') => put(&mut value, '\x0b'),
                            ('"', 'e') => put(&mut value, '\x1b'),
                            ('"', 'f') => put(&mut value, '\x0c'),
                            // "\0", "\x41", "\u{e9}": a character by its number.
                            ('"', '0'..='7' | 'x' | 'u') => {
                                if let Some((found, end)) = language::escape(&chars, i + 1)? {
                                    value.extend(found);
                                    i = end;
                                    continue;
                                }
                                put(&mut value, '\\');
                                put(&mut value, next);
                            }
                            _ => {
                                put(&mut value, '\\');
                                put(&mut value, next);
                            }
                        }
                        i += 2;
                        continue;
                    }
                    // "PR {$n}", "$name->id": the string is the concatenation of its parts.
                    let braced = chars[i] == '{' && chars.get(i + 1) == Some(&'$');
                    if c == '"' && (braced || (chars[i] == '$' && chars.get(i + 1).is_some_and(|next| next.is_alphabetic() || *next == '_'))) {
                        let code: String = if braced {
                            let mut depth = 0;
                            let start = i + 1;
                            loop {
                                match chars.get(i) {
                                    Some('{') => depth += 1,
                                    Some('}') => {
                                        depth -= 1;
                                        if depth == 0 {
                                            break;
                                        }
                                    }
                                    None => return Err("an unclosed {$ in a string".into()),
                                    _ => {}
                                }
                                i += 1;
                            }
                            i += 1;
                            chars[start..i - 1].iter().collect()
                        } else {
                            let start = i;
                            i += 1;
                            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                                i += 1;
                            }
                            // "$task->id" and "$row[0]": one property or one key, as PHP reads them.
                            if chars.get(i) == Some(&'-') && chars.get(i + 1) == Some(&'>') && chars.get(i + 2).is_some_and(|next| next.is_alphabetic() || *next == '_') {
                                i += 2;
                                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                                    i += 1;
                                }
                            } else if chars.get(i) == Some(&'[') {
                                if let Some(end) = chars[i..].iter().position(|c| *c == ']') {
                                    let key: String = chars[i + 1..i + end].iter().collect();
                                    let quoted = if key.chars().all(|c| c.is_ascii_digit() || c == '-') || key.starts_with('$') { key } else { format!("'{key}'") };
                                    let code: String = chars[start..i].iter().collect();
                                    i += end + 1;
                                    parts.push((std::mem::take(&mut value), Some(format!("{code}[{quoted}]"))));
                                    continue;
                                }
                            }
                            chars[start..i].iter().collect()
                        };
                        parts.push((std::mem::take(&mut value), Some(code)));
                        continue;
                    }
                    put(&mut value, chars[i]);
                    i += 1;
                }
                i += 1;
                if parts.is_empty() {
                    out.push(Token::Text(value));
                } else {
                    parts.push((value, None));
                    out.push(Token::Symbol("("));
                    out.push(Token::Text(Vec::new()));
                    for (literal, code) in parts {
                        out.push(Token::Symbol("."));
                        out.push(Token::Text(literal));
                        if let Some(code) = code {
                            out.push(Token::Symbol("."));
                            out.push(Token::Symbol("("));
                            out.extend(tokens(&code)?);
                            out.push(Token::Symbol(")"));
                        }
                    }
                    out.push(Token::Symbol(")"));
                }
                continue;
            }
            let rest: String = chars[i..chars.len().min(i + 3)].iter().collect();
            let symbol = SYMBOLS.iter().find(|symbol| rest.starts_with(**symbol)).ok_or_else(|| format!("unexpected {c:?}"))?;
            out.push(Token::Symbol(symbol));
            i += symbol.chars().count();
        }
        Ok(out)
    }

    #[derive(Clone, Debug)]
    enum Expr {
        Literal(Value),
        Variable(String),
        Array(Vec<(Option<Expr>, Expr, bool)>),
        Property(Box<Expr>, String, bool),
        Method(Box<Expr>, String, Vec<Expr>, bool),
        Static(String, String, Vec<Expr>),
        Constant(String, String),
        Call(String, Vec<Expr>),
        Assign(Box<Expr>, Box<Expr>),
        Binary(&'static str, Box<Expr>, Box<Expr>),
        Not(Box<Expr>),
        Negate(Box<Expr>),
        /// An arrow function: its parameters and its body.
        Lambda(Vec<Param>, Box<Expr>),
        /// A call of an expression: `(fn($v) => $v)($actual)`.
        Invoke(Box<Expr>, Vec<Expr>),
        /// An element of an array: `$pair[0]`.
        Index(Box<Expr>, Box<Expr>),
        /// `name: value`, an argument by its parameter's name.
        Named(String, Box<Expr>),
        /// `new Class(...)`.
        New(String, Vec<Expr>),
        /// `new $class(...)` and `new ($expression)(...)`.
        NewDynamic(Box<Expr>, Vec<Expr>),
        /// `$object->{$name}`, nullsafe or not.
        DynamicProperty(Box<Expr>, Box<Expr>, bool),
        /// `match ($x) { 1, 2 => 'a', default => 'b' }`: each arm's conditions, none for `default`.
        Match(Box<Expr>, Vec<(Option<Vec<Expr>>, Expr)>),
        /// `$a ? $b : $c`, and `$a ?: $c` without the middle.
        Ternary(Box<Expr>, Option<Box<Expr>>, Box<Expr>),
        /// `$list[]`, the target of an assignment that appends.
        Append(Box<Expr>),
        /// `$n++` and `$n--`: the value before, and the variable changed by one.
        Increment(Box<Expr>, i64),
        /// The element that `[, $second] = $pair` leaves.
        Skipped,
        /// The statements of `function () { ... }`: the value of its `return`, or null.
        Block(Vec<Stmt>),
        /// The body of a function with `use (&$count)`: the next call starts from what this one leaves in those.
        Keeping(Vec<String>, Box<Expr>),
        /// `$value instanceof $class`.
        InstanceOf(Box<Expr>, Box<Expr>),
        /// `new class (...) { ... }`: the class by its place in language::CLASSES, and its arguments.
        Anonymous(usize, Vec<Expr>),
    }

    thread_local! {
        /// Where the last chain that a `?->` of null cut off ends, by the address of its expression: what follows in
        /// the same chain, `->c()->d` of `$a?->b()->c()->d`, isn't asked of null, as PHP leaves it.
        static CUT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    fn cut(expression: &Expr) -> Value {
        CUT.set(std::ptr::from_ref(expression) as usize);
        Null
    }

    fn is_cut(expression: &Expr) -> bool {
        CUT.get() == std::ptr::from_ref(expression) as usize
    }

    #[derive(Clone, Debug)]
    enum Stmt {
        Expr(Expr),
        Return(Option<Expr>),
        /// foreach ($items as $key => $value): the key's name, the value's target, the body.
        Foreach(Expr, Option<String>, Expr, Vec<Stmt>),
        /// for ($i = 0; $i < 3; $i++), while (...) and do {...} while (...): whether the first step asks no condition,
        /// what runs first, the conditions, what follows each step, the body.
        For(bool, Vec<Expr>, Vec<Expr>, Vec<Expr>, Vec<Stmt>),
        If(Vec<(Expr, Vec<Stmt>)>, Vec<Stmt>),
        /// break and continue, with how many loops they leave.
        Break(u32),
        Continue(u32),
        /// switch ($x) { case 1: ...; default: ... }: each case's value, none for `default`, and its statements.
        Switch(Expr, Vec<(Option<Expr>, Vec<Stmt>)>),
        /// try { ... } catch (A | B $error) { ... } finally { ... }.
        Try(Vec<Stmt>, Vec<(Vec<String>, Option<String>, Vec<Stmt>)>, Vec<Stmt>),
        Echo(Vec<Expr>),
        /// static $calls = 0;, with the number of its place in the PHP that was read: of a closure, with OF_CLOSURE. And
        /// global $calls;, with GLOBAL.
        Static(usize, String, Expr),
    }

    /// In the place of a `static`: each closure has its own, and not one for all its calls as a function has.
    const OF_CLOSURE: usize = 1 << 62;
    /// In the place of a `static`: the variable of this name that is outside of all the functions.
    pub const GLOBAL: usize = 1 << 63;

    /// The name that a closure keeps its `static` of this place by.
    fn static_of(place: usize) -> String {
        format!("static {place}")
    }

    /// The places of the `static` that the statements of a closure have, without those of the closures in it.
    fn statics_of(body: &Expr, places: &mut Vec<usize>) {
        match body {
            Expr::Keeping(_, body) => statics_of(body, places),
            Expr::Block(statements) => statics_in(statements, places),
            _ => {}
        }
    }

    fn statics_in(statements: &[Stmt], places: &mut Vec<usize>) {
        for statement in statements {
            match statement {
                Stmt::Static(place, ..) if *place != GLOBAL && place & OF_CLOSURE != 0 => places.push(*place),
                Stmt::Foreach(.., body) | Stmt::For(.., body) => statics_in(body, places),
                Stmt::If(branches, otherwise) => {
                    branches.iter().for_each(|(_, body)| statics_in(body, places));
                    statics_in(otherwise, places);
                }
                Stmt::Switch(_, cases) => cases.iter().for_each(|(_, body)| statics_in(body, places)),
                Stmt::Try(body, catches, last) => {
                    statics_in(body, places);
                    catches.iter().for_each(|(.., body)| statics_in(body, places));
                    statics_in(last, places);
                }
                _ => {}
            }
        }
    }

    /// How some statements end: at the last one, or where one leaves them.
    enum Flow {
        Next,
        Return(Value),
        Break(u32),
        Continue(u32),
    }

    impl Flow {
        /// The same with one loop less to leave, as the loop whose body it ended sees it: `break 2` leaves this loop
        /// and one more, and 0 is this one.
        fn outside(self) -> Self {
            match self {
                Self::Break(depth) => Self::Break(depth.saturating_sub(1)),
                Self::Continue(depth) => Self::Continue(depth.saturating_sub(1)),
                other => other,
            }
        }
    }

    /// A parameter of an arrow function: `array $overrides = []`, `int ...$path`.
    #[derive(Clone, Debug)]
    struct Param {
        name: String,
        /// The class or type written before it, the last one of several.
        kind: String,
        /// The whole type, in lower case and as a union: `?int` is `null|int`.
        written: String,
        default: Option<Expr>,
        variadic: bool,
        by_reference: bool,
    }

    thread_local! {
        /// The PHP functions of the test files by name, parsed when a step first calls them; None
        /// when the evaluator cannot read one.
        static PHP_FUNCTION_CACHE: RefCell<Option<std::collections::HashMap<String, Option<Closure>>>> = const { RefCell::new(None) };
    }

    /// A PHP function of the test files (`issue_caa90609`), as a closure the evaluator runs.
    fn php_function(name: &str) -> Result<Option<Closure>> {
        let name = name.trim_start_matches('\\');
        let name = name.strip_prefix("PestRustUnit\\").unwrap_or(name);
        PHP_FUNCTION_CACHE.with_borrow_mut(|cache| {
            let cache = cache.get_or_insert_with(|| {
                crate::PHP_FUNCTIONS
                    .iter()
                    .filter_map(|source| {
                        let rest = source.strip_prefix("function ")?;
                        let end = rest.find('(')?;
                        Some((rest[..end].trim().to_owned(), None::<Closure>))
                    })
                    .collect()
            });
            let found = if cache.contains_key(name) { Some(name) } else { shared_function(name)? };
            let Some(name) = found else { return Ok(None) };
            let Some(entry) = cache.get_mut(name) else { return Ok(None) };
            if entry.is_none() {
                let source = crate::PHP_FUNCTIONS.iter().find(|source| source.strip_prefix("function ").is_some_and(|rest| rest.starts_with(name) && rest[name.len()..].trim_start().starts_with('('))).ok_or("a PHP function")?;
                let after_name = &source["function ".len() + name.len()..];
                let mut parser = Parser { tokens: tokens(after_name).map_err(|error| format!("needs PHP ({name}(): {error})"))?, at: 0, depth: 1, returns: String::new() };
                let Expr::Lambda(params, body) = parser.function().map_err(|error| format!("needs PHP ({name}(): {error})"))? else { return Err("a PHP function".into()) };
                *entry = Some(Closure { params, body: *body, captured: Vec::new(), returns: parser.returns });
            }
            Ok(entry.clone())
        })
    }

    /// The name that a function of the shared files of the tests has here, `make_user_10a0ea20`, for a class of the tests
    /// that calls it as PHP does. The same one is there twice when what it calls has other names in another file.
    fn shared_function(name: &str) -> Result<Option<&'static str>> {
        let named = |source: &'static str| {
            let rest = source.strip_prefix("function ")?;
            let (own, code) = rest.split_at(rest.find('(')?);
            let mark = own.trim().strip_prefix(name)?.strip_prefix('_')?;
            (mark.len() == 8 && mark.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| (own.trim(), without_marks(code)))
        };
        let mut known = crate::PHP_FUNCTIONS.iter().filter_map(|source| named(source));
        let Some((own, code)) = known.next() else { return Ok(None) };
        if known.any(|(_, other)| other != code) {
            return Err(format!("needs PHP ({name}(): the tests have several with this name)").into());
        }
        Ok(Some(own))
    }

    /// The code without the `_10a0ea20` that the translation gives to the names of the functions.
    fn without_marks(code: &str) -> String {
        let is_mark = |part: &str| part.len() >= 8 && part.bytes().take(8).all(|byte| byte.is_ascii_hexdigit()) && !part[8..].starts_with(|next: char| next.is_ascii_alphanumeric() || next == '_');
        let mut parts = code.split('_');
        let mut plain = parts.next().unwrap_or_default().to_owned();
        for part in parts {
            if part.is_char_boundary(8.min(part.len())) && is_mark(part) {
                plain.push_str(&part[8..]);
            } else {
                plain.push('_');
                plain.push_str(part);
            }
        }
        plain
    }

    /// A function of Laravel or Carbon that the evaluator has in the words of PHP.
    fn call_in_php(class: &str, name: &str, args: Vec<Value>) -> Result<Option<Value>> {
        thread_local!(static READ: RefCell<HashMap<&'static str, Closure>> = RefCell::default());
        let Some(source) = language::in_php(class, name) else { return Ok(None) };
        if class == "Date" && matches!(name, "dayName" | "shortDayName" | "monthName" | "shortMonthName" | "diffForHumans" | "translatedFormat") && current_locale() != "en" {
            return Err(format!("->{name} in another language than English").into());
        }
        // Any other number takes out what a date has past the second.
        if class == "Date" && name.ends_with("Weekdays") && args.last() == Some(&Int(0)) {
            return Err(format!("->{name}(0)").into());
        }
        let closure = READ.with_borrow_mut(|read| -> Result<Closure> {
            if let Some(closure) = read.get(source) {
                return Ok(closure.clone());
            }
            let Expr::Lambda(params, body) = (Parser { tokens: tokens(source)?, at: 0, depth: 0, returns: String::new() }).statement()? else { return Err("a function in PHP".into()) };
            let closure = Closure { params, body: *body, captured: Vec::new(), returns: String::new() };
            read.insert(source, closure.clone());
            Ok(closure)
        })?;
        // It has no more parameters than these, and Laravel's has.
        if args.len() > closure.params.len() && !closure.params.last().is_some_and(|param| param.variadic) {
            return Ok(None);
        }
        run_function(name, closure, args).map(Some)
    }

    fn run_function(name: &str, closure: Closure, args: Vec<Value>) -> Result<Value> {
        IS_OWN.set(true);
        invoke(&keep_closure(closure), args).map_err(|error| -> Box<dyn std::error::Error> { if speaks_for_itself(&*error) { error } else { format!("needs PHP ({}(): {error})", short(name)).into() } })
    }

    /// An arrow function made a value: its code and the variables it closed over.
    #[derive(Clone)]
    pub struct Closure {
        params: Vec<Param>,
        body: Expr,
        captured: Vec<(String, Value)>,
        /// The class that a method declares to give, which its value alone doesn't tell.
        returns: String,
    }

    struct Parser {
        tokens: Vec<Token>,
        at: usize,
        /// 1 before the body of a function that the tests declare, 2 in it, and 0 in a closure or a step.
        depth: usize,
        /// The type that the function read last declares, when it is one class.
        returns: String,
    }

    impl Parser {
        fn peek(&self) -> Option<&Token> {
            self.tokens.get(self.at)
        }

        fn eat(&mut self, symbol: &str) -> bool {
            if matches!(self.peek(), Some(Token::Symbol(s)) if *s == symbol) {
                self.at += 1;
                return true;
            }
            false
        }

        fn expect(&mut self, symbol: &str) -> std::result::Result<(), String> {
            if self.eat(symbol) { Ok(()) } else { Err(format!("expected {symbol}")) }
        }

        fn statement(&mut self) -> std::result::Result<Expr, String> {
            self.assignment()
        }

        /// A whole statement, or a part of a for: an assignment, or `++$i`, `--$i` and `$a = ++$i`, the
        /// variable changed by one. Only here: within an expression, PHP can read the variable before or
        /// after the change.
        fn whole(&mut self) -> std::result::Result<Expr, String> {
            let start = self.at;
            let mut to = None;
            if let (Some(Token::Variable(name)), Some(Token::Symbol("="))) = (self.peek().cloned(), self.tokens.get(self.at + 1)) {
                self.at += 2;
                to = Some(name);
            }
            let op = match self.peek() {
                Some(Token::Symbol("++")) => "+",
                Some(Token::Symbol("--")) => "-",
                _ => {
                    self.at = start;
                    return self.assignment();
                }
            };
            if matches!(self.tokens.get(self.at + 2), Some(Token::Symbol("->"))) {
                self.at = start;
                return self.assignment();
            }
            self.at += 1;
            let Some(Token::Variable(name)) = self.peek().cloned() else { return Err("++ or -- of an expression".into()) };
            self.at += 1;
            if !matches!(self.peek(), None | Some(Token::Symbol(";" | ")" | "," | "}"))) {
                return Err("++ or -- within an expression".into());
            }
            let assign = |name: String, value| Expr::Assign(Box::new(Expr::Variable(name)), Box::new(value));
            let changed = Expr::Binary(op, Box::new(Expr::Variable(name.clone())), Box::new(Expr::Literal(Int(1))));
            let changed = assign(name, changed);
            Ok(match to {
                Some(to) => assign(to, changed),
                None => changed,
            })
        }

        /// An expression, or an assignment to a variable, a property or an element: `=`, `+=`,
        /// `-=`, `.=`, `??=`.
        fn assignment(&mut self) -> std::result::Result<Expr, String> {
            let target = self.ternary()?;
            let op = match self.peek() {
                Some(Token::Symbol(op @ ("=" | "+=" | "-=" | ".=" | "??=" | "*=" | "/=" | "%=" | "|=" | "&="))) => *op,
                _ => return Ok(target),
            };
            self.at += 1;
            let value = self.assignment()?;
            // `(int) $ids['es'] ??= 1`, `!$found = find()` and `$id && $found = find($id)`: PHP gives what is around the
            // variable what the assignment gives.
            let mut target = target;
            let mut around: Vec<Box<dyn FnOnce(Expr) -> Expr>> = Vec::new();
            loop {
                target = match target {
                    Expr::Not(inner) => {
                        around.push(Box::new(|given| Expr::Not(Box::new(given))));
                        *inner
                    }
                    Expr::Call(cast, mut inner) if cast.starts_with('(') && inner.len() == 1 => {
                        around.push(Box::new(|given| Expr::Call(cast, vec![given])));
                        inner.remove(0)
                    }
                    Expr::Binary(symbol @ ("&&" | "||" | "??"), left, right) => {
                        around.push(Box::new(move |given| Expr::Binary(symbol, left, Box::new(given))));
                        *right
                    }
                    target => break self.assigned(target, op, value, around),
                };
            }
        }

        /// A place that is read and then written, with each call in it made once: what it gives waits in a variable that no
        /// PHP can name. `before` gets those, in PHP's order.
        fn once(target: Expr, before: &mut Vec<Stmt>) -> Expr {
            match target {
                Expr::Index(base, index) => {
                    let base = Self::base(*base, before);
                    Expr::Index(Box::new(base), Box::new(Self::held(*index, before)))
                }
                Expr::Property(object, name, nullsafe) => Expr::Property(Box::new(Self::base(*object, before)), name, nullsafe),
                Expr::DynamicProperty(object, member, nullsafe) => {
                    let object = Self::base(*object, before);
                    Expr::DynamicProperty(Box::new(object), Box::new(Self::held(*member, before)), nullsafe)
                }
                Expr::Append(array) => Expr::Append(Box::new(Self::base(*array, before))),
                other => other,
            }
        }

        /// What a place is of: another place, whose copy nobody could write to, or the value of a call.
        fn base(base: Expr, before: &mut Vec<Stmt>) -> Expr {
            if matches!(base, Expr::Index(..) | Expr::Property(..) | Expr::DynamicProperty(..) | Expr::Append(_)) { Self::once(base, before) } else { Self::held(base, before) }
        }

        fn held(expression: Expr, before: &mut Vec<Stmt>) -> Expr {
            static HELD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            if reads(&expression) {
                return expression;
            }
            let held = Expr::Variable(format!("\0once {}", HELD.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
            before.push(Stmt::Expr(Expr::Assign(Box::new(held.clone()), Box::new(expression))));
            held
        }

        fn after(mut before: Vec<Stmt>, expression: Expr) -> Expr {
            if before.is_empty() {
                return expression;
            }
            before.push(Stmt::Return(Some(expression)));
            Expr::Block(before)
        }

        /// `$total++`, by one more or one less.
        fn counted(target: Expr, by: i64) -> Expr {
            let mut before = Vec::new();
            let target = Self::once(target, &mut before);
            Self::after(before, Expr::Increment(Box::new(target), by))
        }

        fn assigned(&self, target: Expr, op: &str, value: Expr, around: Vec<Box<dyn FnOnce(Expr) -> Expr>>) -> std::result::Result<Expr, String> {
            let mut before = Vec::new();
            let target = if op == "=" { target } else { Self::once(target, &mut before) };
            let value = match op {
                "=" => value,
                "+=" => Expr::Binary("+", Box::new(target.clone()), Box::new(value)),
                "-=" => Expr::Binary("-", Box::new(target.clone()), Box::new(value)),
                ".=" => Expr::Binary(".", Box::new(target.clone()), Box::new(value)),
                "*=" => Expr::Binary("*", Box::new(target.clone()), Box::new(value)),
                "/=" => Expr::Binary("/", Box::new(target.clone()), Box::new(value)),
                "%=" => Expr::Binary("%", Box::new(target.clone()), Box::new(value)),
                "|=" => Expr::Binary("|", Box::new(target.clone()), Box::new(value)),
                "&=" => Expr::Binary("&", Box::new(target.clone()), Box::new(value)),
                _ => Expr::Binary("??", Box::new(target.clone()), Box::new(value)),
            };
            Ok(around.into_iter().rev().fold(Self::after(before, Expr::Assign(Box::new(target), Box::new(value))), |inner, around| around(inner)))
        }

        /// `$total = &$args[1]->value`, how the adapter gives a closure a variable of the test: from here on the
        /// variable is that property.
        fn aliased(&mut self) -> std::result::Result<Option<Expr>, String> {
            let (Some(Token::Variable(name)), Some(Token::Symbol("=")), Some(Token::Symbol("&"))) = (self.tokens.get(self.at).cloned(), self.tokens.get(self.at + 1), self.tokens.get(self.at + 2)) else { return Ok(None) };
            self.at += 3;
            let Expr::Property(object, property, false) = self.unary()? else { return Err("a reference to something other than a property".into()) };
            if !self.eat(";") {
                return Err("expected ;".into());
            }
            let holder = format!("{name} of the test");
            let mut rest = Vec::with_capacity(self.tokens.len());
            for token in self.tokens.drain(self.at..) {
                match token {
                    Token::Variable(own) if own == name => rest.extend([Token::Variable(holder.clone()), Token::Symbol("->"), Token::Name(property.clone())]),
                    token => rest.push(token),
                }
            }
            self.tokens.extend(rest);
            Ok(Some(Expr::Assign(Box::new(Expr::Variable(holder)), object)))
        }

        /// `foreach ($rows as $key => &$row) { ... }`, after the `&`: within the body the variable is that element of
        /// the array, so the body reads and writes `$rows[$key]` in its place. What PHP could do with it that this
        /// can't follow is an error: the variable kept after the loop, and a body that changes the array itself.
        fn foreach_of_references(&mut self, items: Expr, place: std::ops::Range<usize>, key: Option<String>) -> std::result::Result<Stmt, String> {
            let Some(Token::Variable(name)) = self.peek().cloned() else { return Err("a reference that is not a variable".into()) };
            self.at += 1;
            self.expect(")")?;
            let place = self.tokens[place].to_vec();
            let Some(Token::Variable(root)) = place.first().cloned() else { return Err("a foreach by reference of what is not a variable".into()) };
            // A place that is the same in each round: what has a variable in it could be another one.
            let is_fixed = |token: &Token| match token {
                Token::Variable(inner) => inner.starts_with("key of "),
                Token::Symbol(symbol) => ["->", "[", "]"].contains(symbol),
                Token::Name(_) | Token::Text(_) | Token::Int(_) => true,
                _ => false,
            };
            if !place[1..].iter().all(is_fixed) {
                return Err("a foreach by reference of a place that isn't fixed".into());
            }
            // Where the body ends: at its `}`, or at the `;` of the only statement that it has.
            let start = self.at;
            let mut depth = 0;
            let mut end = start;
            loop {
                match self.tokens.get(end) {
                    None => return Err("an unclosed foreach".into()),
                    Some(Token::Symbol("{" | "(" | "[")) => depth += 1,
                    Some(Token::Symbol("}" | ")" | "]")) => {
                        depth -= 1;
                        if depth == 0 && matches!(self.tokens.get(end), Some(Token::Symbol("}"))) {
                            break;
                        }
                    }
                    Some(Token::Symbol(";")) if depth == 0 => break,
                    _ => {}
                }
                end += 1;
            }
            let body = &self.tokens[start..=end];
            let same = |one: &Token, other: &Token| format!("{one:?}") == format!("{other:?}");
            for (at, token) in body.iter().enumerate() {
                match token {
                    Token::Name(word) if matches!(word.trim_start_matches('\\'), "compact" | "extract" | "get_defined_vars") => return Err(format!("{word}() in a foreach by reference")),
                    // Another part of what holds the array is no matter: `$data['total'] += $row['total']`.
                    Token::Variable(other) if *other == root => {
                        let other = &body[at + 1..];
                        let apart = place[1..].iter().zip(other).position(|(one, other)| !same(one, other)).is_some_and(|at| {
                            matches!((&place[1 + at], &other[at]), (Token::Text(_), Token::Text(_)) | (Token::Int(_), Token::Int(_)) | (Token::Name(_), Token::Name(_)))
                                && !matches!(other.get(at + 1), Some(Token::Symbol("(")))
                        });
                        if !apart {
                            return Err("a foreach by reference whose body reads the array again".into());
                        }
                    }
                    _ => {}
                }
            }
            // `unset($row);` ends the reference. Without it, what is written in the variable later changes the array.
            let ends = [Token::Name("unset".into()), Token::Symbol("("), Token::Variable(name.clone()), Token::Symbol(")"), Token::Symbol(";")];
            let after = end + 1;
            if self.tokens.get(after..after + ends.len()).is_some_and(|found| found.iter().zip(&ends).all(|(one, other)| same(one, other))) {
                self.tokens.drain(after..after + ends.len());
            } else {
                let again = |tokens: &[Token]| tokens.iter().any(|token| matches!(token, Token::Variable(other) if *other == name));
                if again(&self.tokens[after..]) || again(&self.tokens[..start - 2]) {
                    return Err("a foreach by reference whose variable is used again without unset()".into());
                }
            }
            let position = format!("key of {name} at {start}");
            let element: Vec<Token> = place.into_iter().chain([Token::Symbol("["), Token::Variable(position.clone()), Token::Symbol("]")]).collect();
            let rest: Vec<Token> = self.tokens.drain(start..).collect();
            for (at, token) in rest.into_iter().enumerate() {
                match token {
                    Token::Variable(other) if other == name && start + at <= end => self.tokens.extend(element.iter().cloned()),
                    token => self.tokens.push(token),
                }
            }
            let mut body = self.block()?;
            if let Some(key) = key {
                body.insert(0, Stmt::Expr(Expr::Assign(Box::new(Expr::Variable(key)), Box::new(Expr::Variable(position.clone())))));
            }
            Ok(Stmt::Foreach(Expr::Call("array_keys".into(), vec![items]), None, Expr::Variable(position), body))
        }

        fn ternary(&mut self) -> std::result::Result<Expr, String> {
            let condition = self.expression(0)?;
            if !self.eat("?") {
                return Ok(condition);
            }
            let then = if self.eat(":") {
                None
            } else {
                let then = self.ternary()?;
                self.expect(":")?;
                Some(Box::new(then))
            };
            let otherwise = self.ternary()?;
            Ok(Expr::Ternary(Box::new(condition), then, Box::new(otherwise)))
        }

        /// `{ statements }`, or one statement.
        fn block(&mut self) -> std::result::Result<Vec<Stmt>, String> {
            // `while (next());`: nothing to do in each round.
            if self.eat(";") {
                return Ok(Vec::new());
            }
            if !self.eat("{") {
                return Ok(vec![self.statement_of_block()?]);
            }
            let mut statements = Vec::new();
            while !self.eat("}") {
                if self.peek().is_none() {
                    return Err("an unclosed {".into());
                }
                if self.eat(";") {
                    continue;
                }
                statements.push(self.statement_of_block()?);
            }
            Ok(statements)
        }

        /// Expressions between commas until `end`.
        fn list(&mut self, end: &str) -> std::result::Result<Vec<Expr>, String> {
            let mut items = Vec::new();
            while !self.eat(end) {
                items.push(self.whole()?);
                if !self.eat(",") {
                    self.expect(end)?;
                    break;
                }
            }
            Ok(items)
        }

        fn statement_of_block(&mut self) -> std::result::Result<Stmt, String> {
            if let Some(alias) = self.aliased()? {
                return Ok(Stmt::Expr(alias));
            }
            let keyword = match self.peek() {
                Some(Token::Name(name)) => name.to_ascii_lowercase(),
                _ => String::new(),
            };
            match keyword.as_str() {
                "return" => {
                    self.at += 1;
                    if self.eat(";") {
                        return Ok(Stmt::Return(None));
                    }
                    let value = self.whole()?;
                    self.eat(";");
                    Ok(Stmt::Return(Some(value)))
                }
                // unset($items[$key]), unset($a, $b[$k]): each target removed.
                "unset" => {
                    self.at += 1;
                    self.expect("(")?;
                    let mut targets = Vec::new();
                    while !self.eat(")") {
                        targets.push(self.expression(0)?);
                        self.eat(",");
                    }
                    self.eat(";");
                    Ok(Stmt::Expr(Expr::Call("__unset".into(), targets)))
                }
                "foreach" => {
                    self.at += 1;
                    self.expect("(")?;
                    let start = self.at;
                    let items = self.ternary()?;
                    let place = start..self.at;
                    match self.peek() {
                        Some(Token::Name(word)) if word.eq_ignore_ascii_case("as") => self.at += 1,
                        _ => return Err("expected as".into()),
                    }
                    if self.eat("&") {
                        return self.foreach_of_references(items, place, None);
                    }
                    let mut target = self.unary()?;
                    let mut key = None;
                    if self.eat("=>") {
                        let Expr::Variable(name) = target else { return Err("a foreach key that is not a variable".into()) };
                        if self.eat("&") {
                            return self.foreach_of_references(items, place, Some(name));
                        }
                        key = Some(name);
                        target = self.unary()?;
                    }
                    self.expect(")")?;
                    Ok(Stmt::Foreach(items, key, target, self.block()?))
                }
                "for" => {
                    self.at += 1;
                    self.expect("(")?;
                    let [first, conditions, step] = [self.list(";")?, self.list(";")?, self.list(")")?];
                    Ok(Stmt::For(false, first, conditions, step, self.block()?))
                }
                "while" => {
                    self.at += 1;
                    self.expect("(")?;
                    let condition = self.assignment()?;
                    self.expect(")")?;
                    Ok(Stmt::For(false, Vec::new(), vec![condition], Vec::new(), self.block()?))
                }
                // The body once, and then as a while.
                "do" => {
                    self.at += 1;
                    let body = self.block()?;
                    match self.peek() {
                        Some(Token::Name(word)) if word.eq_ignore_ascii_case("while") => self.at += 1,
                        _ => return Err("expected while".into()),
                    }
                    self.expect("(")?;
                    let condition = self.assignment()?;
                    self.expect(")")?;
                    self.eat(";");
                    Ok(Stmt::For(true, Vec::new(), vec![condition], Vec::new(), body))
                }
                "if" => {
                    let mut branches = Vec::new();
                    let mut otherwise = Vec::new();
                    self.at += 1;
                    loop {
                        self.expect("(")?;
                        let condition = self.assignment()?;
                        self.expect(")")?;
                        branches.push((condition, self.block()?));
                        let next = match self.peek() {
                            Some(Token::Name(name)) => name.to_ascii_lowercase(),
                            _ => break,
                        };
                        if next == "elseif" {
                            self.at += 1;
                            continue;
                        }
                        if next != "else" {
                            break;
                        }
                        self.at += 1;
                        if matches!(self.peek(), Some(Token::Name(name)) if name.eq_ignore_ascii_case("if")) {
                            self.at += 1;
                            continue;
                        }
                        otherwise = self.block()?;
                        break;
                    }
                    Ok(Stmt::If(branches, otherwise))
                }
                "break" | "continue" => {
                    self.at += 1;
                    let depth = match self.peek() {
                        Some(Token::Int(depth)) => {
                            let depth = u32::try_from(*depth).map_err(|_| "a break of a negative depth")?;
                            self.at += 1;
                            depth
                        }
                        _ => 1,
                    };
                    self.expect(";")?;
                    Ok(if keyword == "break" { Stmt::Break(depth) } else { Stmt::Continue(depth) })
                }
                "switch" => {
                    self.at += 1;
                    self.expect("(")?;
                    let subject = self.assignment()?;
                    self.expect(")")?;
                    self.expect("{")?;
                    let mut cases = Vec::new();
                    while !self.eat("}") {
                        let word = match self.peek() {
                            Some(Token::Name(word)) => word.to_ascii_lowercase(),
                            _ => return Err("expected case".into()),
                        };
                        self.at += 1;
                        let value = if word == "default" { None } else { Some(self.ternary()?) };
                        if !self.eat(":") {
                            self.expect(";")?;
                        }
                        let mut body = Vec::new();
                        loop {
                            if self.eat(";") {
                                continue;
                            }
                            match self.peek() {
                                None => return Err("an unclosed switch".into()),
                                Some(Token::Symbol("}")) => break,
                                Some(Token::Name(word)) if word.eq_ignore_ascii_case("case") || (word.eq_ignore_ascii_case("default") && matches!(self.tokens.get(self.at + 1), Some(Token::Symbol(":")))) => break,
                                _ => body.push(self.statement_of_block()?),
                            }
                        }
                        cases.push((value, body));
                    }
                    Ok(Stmt::Switch(subject, cases))
                }
                "try" => {
                    self.at += 1;
                    let body = self.block()?;
                    let (mut catches, mut last) = (Vec::new(), Vec::new());
                    while let Some(Token::Name(word)) = self.peek() {
                        if word.eq_ignore_ascii_case("finally") {
                            self.at += 1;
                            last = self.block()?;
                            break;
                        }
                        if !word.eq_ignore_ascii_case("catch") {
                            break;
                        }
                        self.at += 1;
                        self.expect("(")?;
                        let (mut classes, mut variable) = (Vec::new(), None);
                        while !self.eat(")") {
                            match self.peek().cloned() {
                                Some(Token::Name(class)) => classes.push(class),
                                Some(Token::Variable(name)) => variable = Some(name),
                                Some(Token::Symbol("|")) => {}
                                _ => return Err("an unclosed catch (".into()),
                            }
                            self.at += 1;
                        }
                        catches.push((classes, variable, self.block()?));
                    }
                    Ok(Stmt::Try(body, catches, last))
                }
                "echo" => {
                    self.at += 1;
                    let parts = self.list(";")?;
                    Ok(Stmt::Echo(parts))
                }
                // Each closure has a `static` of its own; a function of the tests has one for all its calls.
                "static" if matches!(self.tokens.get(self.at + 1), Some(Token::Variable(_))) => {
                    let Some(Token::Variable(name)) = self.tokens.get(self.at + 1).cloned() else { unreachable!() };
                    let own = if self.depth == 2 { 0 } else { OF_CLOSURE };
                    self.at += 2;
                    let value = if self.eat("=") { self.whole()? } else { Expr::Literal(Null) };
                    self.expect(";")?;
                    static PLACES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
                    Ok(Stmt::Static(PLACES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) | own, name, value))
                }
                "yield" => {
                    self.at += 1;
                    let parts = if self.eat(";") {
                        return Ok(Stmt::Expr(Expr::Call("__yield".into(), vec![Expr::Literal(Null)])));
                    } else if matches!(self.peek(), Some(Token::Name(word)) if word.eq_ignore_ascii_case("from")) {
                        self.at += 1;
                        Expr::Call("__yield_from".into(), vec![self.assignment()?])
                    } else {
                        let first = self.assignment()?;
                        let second = if self.eat("=>") { Some(self.assignment()?) } else { None };
                        Expr::Call("__yield".into(), std::iter::once(first).chain(second).collect())
                    };
                    self.expect(";")?;
                    Ok(Stmt::Expr(parts))
                }
                "global" => {
                    self.at += 1;
                    let mut shared = Vec::new();
                    while let Some(Token::Variable(name)) = self.peek().cloned() {
                        self.at += 1;
                        shared.push(Stmt::Static(GLOBAL, name, Expr::Literal(Null)));
                        self.eat(",");
                    }
                    self.expect(";")?;
                    Ok(Stmt::If(vec![(Expr::Literal(Bool(true)), shared)], Vec::new()))
                }
                _ => {
                    let expression = self.whole()?;
                    if !self.eat(";") && !matches!(self.peek(), Some(Token::Symbol("}"))) {
                        return Err("expected ;".into());
                    }
                    Ok(Stmt::Expr(expression))
                }
            }
        }

        /// Whether the statements of a function make it a generator.
        fn yields(statements: &[Stmt]) -> bool {
            statements.iter().any(|statement| match statement {
                Stmt::Expr(Expr::Call(name, _)) => matches!(name.as_str(), "__yield" | "__yield_from"),
                Stmt::Foreach(.., body) | Stmt::For(.., body) => Self::yields(body),
                Stmt::If(branches, other) => branches.iter().any(|(_, body)| Self::yields(body)) || Self::yields(other),
                Stmt::Switch(_, cases) => cases.iter().any(|(_, body)| Self::yields(body)),
                Stmt::Try(body, catches, last) => Self::yields(body) || catches.iter().any(|(.., body)| Self::yields(body)) || Self::yields(last),
                _ => false,
            })
        }

        // function (Type $a) use ($b): Type { statements }, after `function`.
        fn function(&mut self) -> std::result::Result<Expr, String> {
            let Expr::Lambda(params, _) = self.lambda_head()? else { unreachable!() };
            let mut kept = Vec::new();
            if matches!(self.peek(), Some(Token::Name(word)) if word.eq_ignore_ascii_case("use")) {
                // Captured variables: every variable of the step is in reach already.
                self.at += 1;
                self.expect("(")?;
                while !self.eat(")") {
                    if let (Some(Token::Symbol("&")), Some(Token::Variable(name))) = (self.tokens.get(self.at), self.tokens.get(self.at + 1)) {
                        kept.push(name.clone());
                    }
                    self.at += 1;
                    if self.peek().is_none() {
                        return Err("an unclosed use (".into());
                    }
                }
            }
            let mut returns = Vec::new();
            while !matches!(self.peek(), Some(Token::Symbol("{"))) {
                match self.peek() {
                    Some(Token::Name(name)) => {
                        returns.push(name.trim_start_matches('\\').to_owned());
                        self.at += 1;
                    }
                    Some(Token::Symbol(":" | "?" | "|" | "&")) => self.at += 1,
                    _ => return Err("a function without a body".into()),
                }
            }
            returns.retain(|name| !name.eq_ignore_ascii_case("null"));
            let outside = self.depth;
            self.depth = if outside == 1 { 2 } else { 0 };
            let body = self.block();
            self.depth = outside;
            let body = body?;
            let body = if !Self::yields(&body) {
                Expr::Block(body)
            } else if params.iter().any(|param| param.by_reference) {
                Expr::Call("__sent".into(), Vec::new())
            } else {
                // PHP runs a generator once somebody walks it, with the variables that its call gave it.
                let body = Expr::Block(body);
                let body = if kept.is_empty() { body } else { Expr::Keeping(kept.clone(), Box::new(body)) };
                Expr::Block(vec![Stmt::Return(Some(Expr::Call("__generator".into(), vec![Expr::Lambda(Vec::new(), Box::new(body))])))])
            };
            self.returns = if returns.len() == 1 { returns.remove(0) } else { String::new() };
            Ok(Expr::Lambda(params, Box::new(if kept.is_empty() { body } else { Expr::Keeping(kept, Box::new(body)) })))
        }

        fn expression(&mut self, level: u8) -> std::result::Result<Expr, String> {
            let mut left = self.unary()?;
            loop {
                let (symbol, power) = match self.peek() {
                    Some(Token::Symbol(s @ ("??"))) => (*s, 1),
                    Some(Token::Symbol(s @ ("||"))) => (*s, 2),
                    Some(Token::Symbol(s @ ("&&"))) => (*s, 3),
                    Some(Token::Symbol(s @ "|")) => (*s, 4),
                    Some(Token::Symbol(s @ "^")) => (*s, 5),
                    Some(Token::Symbol(s @ "&")) => (*s, 6),
                    Some(Token::Symbol(s @ ("===" | "!==" | "==" | "!=" | "<=>"))) => (*s, 7),
                    Some(Token::Symbol(s @ ("<" | ">" | "<=" | ">="))) => (*s, 8),
                    Some(Token::Symbol(s @ ".")) => (*s, 9),
                    Some(Token::Symbol(s @ ("<<" | ">>"))) => (*s, 10),
                    Some(Token::Symbol(s @ ("+" | "-"))) => (*s, 11),
                    Some(Token::Symbol(s @ ("*" | "/" | "%"))) => (*s, 12),
                    _ => return Ok(left),
                };
                if power <= level {
                    return Ok(left);
                }
                self.at += 1;
                // `$a ?? $b[$key] ?? null` is `$a ?? ($b[$key] ?? null)`: the key may lack in the middle too.
                let mut right = self.expression(if symbol == "??" { power - 1 } else { power })?;
                // `$a && $b = f()`: only a variable is on the left of `=`, so PHP assigns before it compares.
                if matches!(self.peek(), Some(Token::Symbol("="))) && matches!(right, Expr::Variable(_) | Expr::Property(..) | Expr::Index(..)) {
                    self.at += 1;
                    right = Expr::Assign(Box::new(right), Box::new(self.assignment()?));
                }
                left = Expr::Binary(symbol, Box::new(left), Box::new(right));
            }
        }

        /// `++$i` or `--$i` within an expression. PHP reads another `$i` of the same statement before or after the change,
        /// depending on the rest of it: only one that is alone has a sure value.
        fn changed_before(&mut self) -> std::result::Result<Option<Expr>, String> {
            let op = match self.peek() {
                Some(Token::Symbol("++")) => "+",
                Some(Token::Symbol("--")) => "-",
                _ => return Ok(None),
            };
            let Some(Token::Variable(name)) = self.tokens.get(self.at + 1).cloned() else { return Err("++ or -- of an expression".into()) };
            // `++$this->calls`: PHP reads a property when it comes to it, so another one of the statement is as it is there.
            let property = match (self.tokens.get(self.at + 2), self.tokens.get(self.at + 3), self.tokens.get(self.at + 4)) {
                (Some(Token::Symbol("->")), Some(Token::Name(property)), next) if !matches!(next, Some(Token::Symbol("[" | "->" | "?->" | "::" | "("))) => Some(property.clone()),
                (Some(Token::Symbol("[" | "->" | "?->" | "::")), ..) => return Err("++ or -- of an expression".into()),
                _ => None,
            };
            let mut depth = 0;
            let mut start = self.at;
            while start > 0 {
                match &self.tokens[start - 1] {
                    Token::Symbol("}") => depth += 1,
                    Token::Symbol("{") if depth == 0 => break,
                    Token::Symbol("{") => depth -= 1,
                    Token::Symbol(";") if depth == 0 => break,
                    _ => {}
                }
                start -= 1;
            }
            depth = 0;
            let mut end = self.at;
            while let Some(token) = self.tokens.get(end) {
                match token {
                    Token::Symbol("{") => depth += 1,
                    Token::Symbol("}") if depth == 0 => break,
                    Token::Symbol("}") => depth -= 1,
                    Token::Symbol(";") if depth == 0 => break,
                    _ => {}
                }
                end += 1;
            }
            // compact() and $$name read it without its name.
            let hidden = |token: &Token| matches!(token, Token::Name(word) if matches!(word.trim_start_matches('\\'), "compact" | "extract" | "get_defined_vars")) || matches!(token, Token::Symbol("&"));
            let statement = &self.tokens[start..end];
            if property.is_none() && (statement.iter().filter(|token| matches!(token, Token::Variable(other) if *other == name)).count() != 1 || statement.iter().any(hidden)) {
                return Err("++ or -- within an expression that reads the variable again".into());
            }
            // The place that an assignment writes, `$list[++$i] = 1`, is read more than once.
            let mut open = 0;
            for (at, token) in self.tokens[self.at..end].iter().enumerate() {
                match token {
                    Token::Symbol("[" | "(") => open += 1,
                    Token::Symbol("]") if open == 0 => {
                        if !matches!(self.tokens.get(self.at + at + 1), None | Some(Token::Symbol(";" | "," | ")" | "]"))) {
                            return Err("++ or -- within the place that an assignment writes".into());
                        }
                        break;
                    }
                    Token::Symbol(")") if open == 0 => break,
                    Token::Symbol("]" | ")") => open -= 1,
                    _ => {}
                }
            }
            self.at += if property.is_some() { 4 } else { 2 };
            let variable = || {
                let variable = Box::new(Expr::Variable(name.clone()));
                property.as_ref().map_or(variable.clone(), |property| Box::new(Expr::Property(variable, property.clone(), false)))
            };
            Ok(Some(Expr::Assign(variable(), Box::new(Expr::Binary(op, variable(), Box::new(Expr::Literal(Int(1))))))))
        }

        fn unary(&mut self) -> std::result::Result<Expr, String> {
            if self.eat("!") {
                let value = self.unary()?;
                if matches!(self.peek(), Some(Token::Symbol("="))) && matches!(value, Expr::Variable(_) | Expr::Property(..) | Expr::Index(..)) {
                    self.at += 1;
                    return Ok(Expr::Not(Box::new(Expr::Assign(Box::new(value), Box::new(self.assignment()?)))));
                }
                return Ok(Expr::Not(Box::new(value)));
            }
            if self.eat("-") {
                return Ok(Expr::Negate(Box::new(self.unary()?)));
            }
            if self.eat("+") {
                return Ok(Expr::Negate(Box::new(Expr::Negate(Box::new(self.unary()?)))));
            }
            if self.eat("~") {
                return Ok(Expr::Binary("^", Box::new(self.unary()?), Box::new(Expr::Literal(Int(-1)))));
            }
            // `@` hides a warning of PHP, which the evaluator doesn't give.
            if self.eat("@") {
                return self.unary();
            }
            if matches!(self.peek(), Some(Token::Name(word)) if word == "clone") && !matches!(self.tokens.get(self.at + 1), Some(Token::Symbol("("))) {
                self.at += 1;
                return Ok(Expr::Call("__clone".into(), vec![self.unary()?]));
            }
            if let Some(changed) = self.changed_before()? {
                return Ok(changed);
            }
            let mut expression = self.primary()?;
            loop {
                let nullsafe = self.eat("?->");
                if nullsafe || self.eat("->") {
                    // ->{$field}: the member named by a value.
                    if self.eat("{") {
                        let member = self.assignment()?;
                        self.expect("}")?;
                        expression = self.of_named(expression, member, nullsafe)?;
                        continue;
                    }
                    // `->$field`, the same.
                    if let Some(Token::Variable(member)) = self.peek().cloned() {
                        self.at += 1;
                        expression = self.of_named(expression, Expr::Variable(member), nullsafe)?;
                        continue;
                    }
                    let Some(Token::Name(name)) = self.peek().cloned() else { return Err("a dynamic member".into()) };
                    self.at += 1;
                    if self.eat("(") {
                        let args = self.arguments()?;
                        expression = Expr::Method(Box::new(expression), name, args, nullsafe);
                    } else {
                        expression = Expr::Property(Box::new(expression), name, nullsafe);
                    }
                    continue;
                }
                // `$object::class`, `$class::method()`, `$class::NAME`: the class that the value is of or names.
                if matches!(expression, Expr::Variable(..) | Expr::Property(..) | Expr::Index(..) | Expr::Method(..) | Expr::Call(..)) && self.eat("::") {
                    let Some(Token::Name(member)) = self.peek().cloned() else {
                        expression = self.of_named_static(expression)?;
                        continue;
                    };
                    self.at += 1;
                    let given = if self.eat("(") { vec![Expr::Static(String::new(), String::new(), self.arguments()?)] } else { Vec::new() };
                    expression = Expr::Call("__static".into(), [vec![expression, Expr::Literal(text(&member))], given].concat());
                    continue;
                }
                if self.eat("[") {
                    if self.eat("]") {
                        expression = Expr::Append(Box::new(expression));
                        continue;
                    }
                    let index = self.assignment()?;
                    self.expect("]")?;
                    expression = Expr::Index(Box::new(expression), Box::new(index));
                    continue;
                }
                if matches!(expression, Expr::Variable(..) | Expr::Property(..) | Expr::DynamicProperty(..) | Expr::Index(..)) {
                    if self.eat("++") {
                        expression = Self::counted(expression, 1);
                        continue;
                    }
                    if self.eat("--") {
                        expression = Self::counted(expression, -1);
                        continue;
                    }
                }
                // Only what is within parentheses, or gives a value, is before a `(`: `(new Double)(4)`, `($all[0])()`.
                if self.eat("(") {
                    expression = Expr::Invoke(Box::new(expression), self.arguments()?);
                    continue;
                }
                // `$value instanceof Class`, which binds tighter than `!`.
                if matches!(self.peek(), Some(Token::Name(word)) if word.eq_ignore_ascii_case("instanceof")) {
                    self.at += 1;
                    let Some(Token::Name(class)) = self.peek().cloned() else {
                        expression = Expr::InstanceOf(Box::new(expression), Box::new(self.unary()?));
                        continue;
                    };
                    self.at += 1;
                    expression = Expr::Call("__instanceof".into(), vec![expression, Expr::Literal(text(class.trim_start_matches('\\')))]);
                    continue;
                }
                // It binds tighter than the sign before it, and its right side first.
                if self.eat("**") {
                    return Ok(Expr::Binary("**", Box::new(expression), Box::new(self.unary()?)));
                }
                return Ok(expression);
            }
        }

        /// `$object->{$name}` or `$object->{$name}(...)`, after the name.
        fn of_named(&mut self, object: Expr, member: Expr, nullsafe: bool) -> std::result::Result<Expr, String> {
            if !self.eat("(") {
                return Ok(Expr::DynamicProperty(Box::new(object), Box::new(member), nullsafe));
            }
            let call = Expr::Method(Box::new(object), String::new(), self.arguments()?, nullsafe);
            Ok(Expr::Call("__named".into(), vec![member, call]))
        }

        /// `Class::{$name}`, `Class::$name(...)` or `Class::{$name}(...)`, after the `::`.
        fn of_named_static(&mut self, class: Expr) -> std::result::Result<Expr, String> {
            let member = match self.peek().cloned() {
                Some(Token::Variable(name)) => {
                    self.at += 1;
                    if !matches!(self.peek(), Some(Token::Symbol("("))) {
                        return Err("a static property of the class that a value names".into());
                    }
                    Expr::Variable(name)
                }
                Some(Token::Symbol("{")) => {
                    self.at += 1;
                    let member = self.assignment()?;
                    self.expect("}")?;
                    member
                }
                _ => return Err("a dynamic static member".into()),
            };
            let given = if self.eat("(") { vec![Expr::Static(String::new(), String::new(), self.arguments()?)] } else { Vec::new() };
            Ok(Expr::Call("__static".into(), [vec![class, member], given].concat()))
        }

        // fn(Type $a, $b): Type => body, after `fn`.
        fn lambda(&mut self) -> std::result::Result<Expr, String> {
            let Expr::Lambda(params, _) = self.lambda_head()? else { unreachable!() };
            while !self.eat("=>") {
                match self.peek() {
                    Some(Token::Name(_)) | Some(Token::Symbol(":" | "?" | "|" | "&")) => self.at += 1,
                    _ => return Err("an arrow function without =>".into()),
                }
            }
            Ok(Expr::Lambda(params, Box::new(self.assignment()?)))
        }

        // The parameters of a closure, `(Type $a = 1, int ...$rest)`.
        fn lambda_head(&mut self) -> std::result::Result<Expr, String> {
            self.expect("(")?;
            let mut params = Vec::new();
            let (mut variadic, mut by_reference) = (false, false);
            let mut kind = String::new();
            let mut written = String::new();
            loop {
                match self.peek().cloned() {
                    Some(Token::Symbol(")")) => {
                        self.at += 1;
                        break;
                    }
                    Some(Token::Variable(name)) => {
                        self.at += 1;
                        let default = if self.eat("=") { Some(self.ternary()?) } else { None };
                        params.push(Param { name, kind: std::mem::take(&mut kind), written: std::mem::take(&mut written), default, variadic, by_reference });
                        (variadic, by_reference) = (false, false);
                        continue;
                    }
                    Some(Token::Symbol("...")) => variadic = true,
                    // `Countable&Iterator $a` has one between its types.
                    Some(Token::Symbol("&")) => {
                        by_reference = matches!(self.tokens.get(self.at + 1), Some(Token::Variable(_) | Token::Symbol("...")));
                        if !by_reference {
                            written.push('&');
                        }
                    }
                    Some(Token::Name(name)) => {
                        written.push_str(&name.to_ascii_lowercase());
                        kind = name;
                    }
                    Some(Token::Symbol("?")) => written.push_str("null|"),
                    Some(Token::Symbol(symbol @ "|")) => written.push_str(symbol),
                    Some(Token::Symbol(",")) => {}
                    _ => return Err("an arrow function's parameters".into()),
                }
                self.at += 1;
            }
            Ok(Expr::Lambda(params, Box::new(Expr::Literal(Null))))
        }

        fn arguments(&mut self) -> std::result::Result<Vec<Expr>, String> {
            let mut args = Vec::new();
            while !self.eat(")") {
                // `imagepng(...)`: the function itself, which `function()` calls with what it is given.
                if args.is_empty() && matches!((self.peek(), self.tokens.get(self.at + 1)), (Some(Token::Symbol("...")), Some(Token::Symbol(")")))) {
                    self.at += 2;
                    return Ok(vec![Expr::Call("...".into(), Vec::new())]);
                }
                if let (Some(Token::Name(name)), Some(Token::Symbol(":"))) = (self.tokens.get(self.at).cloned(), self.tokens.get(self.at + 1)) {
                    self.at += 2;
                    args.push(Expr::Named(name, Box::new(self.assignment()?)));
                    if !self.eat(",") {
                        self.expect(")")?;
                        break;
                    }
                    continue;
                }
                let spread = self.eat("...");
                // `store($file = make())`: an assignment is a value.
                let arg = self.assignment()?;
                args.push(if spread { Expr::Call("...".into(), vec![arg]) } else { arg });
                if !self.eat(",") {
                    self.expect(")")?;
                    break;
                }
            }
            Ok(args)
        }

        /// The items of an array up to its end. `skips`: `[, $second] = $pair` has an element that nobody takes.
        fn items(&mut self, end: &str, skips: bool) -> std::result::Result<Expr, String> {
            // `['net' => $net = 5, 'total' => $net]`: an element that names its value.
            let item = if end == "]" { Self::assignment } else { Self::ternary };
            let mut items = Vec::new();
            while !self.eat(end) {
                if skips && self.eat(",") {
                    items.push((None, Expr::Skipped, false));
                    continue;
                }
                let spread = self.eat("...");
                let first = item(self)?;
                if !spread && self.eat("=>") {
                    items.push((Some(first), item(self)?, false));
                } else {
                    items.push((None, first, spread));
                }
                if !self.eat(",") {
                    self.expect(end)?;
                    break;
                }
            }
            Ok(Expr::Array(items))
        }

        fn primary(&mut self) -> std::result::Result<Expr, String> {
            let token = self.peek().cloned().ok_or("an incomplete expression")?;
            self.at += 1;
            Ok(match token {
                Token::Int(n) => Expr::Literal(Int(n)),
                Token::Float(f) => Expr::Literal(Float(f)),
                Token::Text(s) => Expr::Literal(Text(s)),
                Token::Variable(name) => Expr::Variable(name),
                Token::Symbol("(") => {
                    // A cast: (string) $value, (int) $value, ...
                    if let (Some(Token::Name(kind)), Some(Token::Symbol(")"))) = (self.tokens.get(self.at).cloned(), self.tokens.get(self.at + 1).cloned()) {
                        let kind = kind.to_ascii_lowercase();
                        if ["string", "int", "integer", "bool", "boolean", "float", "array", "object"].contains(&kind.as_str()) {
                            self.at += 2;
                            return Ok(Expr::Call(format!("({kind})"), vec![self.unary()?]));
                        }
                    }
                    // ($this->make = fn() => ...): an assignment is a value.
                    let inner = self.assignment()?;
                    self.expect(")")?;
                    inner
                }
                Token::Symbol("[") => self.items("]", true)?,
                Token::Name(name) => match name.to_ascii_lowercase().as_str() {
                    "true" => Expr::Literal(Bool(true)),
                    "false" => Expr::Literal(Bool(false)),
                    "null" => Expr::Literal(Null),
                    "static" if matches!(self.peek(), Some(Token::Name(next)) if next == "fn") => {
                        self.at += 1;
                        self.lambda()?
                    }
                    "static" if matches!(self.peek(), Some(Token::Name(next)) if next == "function") => {
                        self.at += 1;
                        self.function()?
                    }
                    "fn" => self.lambda()?,
                    // array(1, 2) and list($a, $b), the other names of [...].
                    word @ ("array" | "list") if matches!(self.peek(), Some(Token::Symbol("("))) => {
                        self.at += 1;
                        self.items(")", word == "list")?
                    }
                    "function" if matches!(self.peek(), Some(Token::Symbol("("))) => self.function()?,
                    "new" if matches!(self.peek(), Some(Token::Name(word)) if word.eq_ignore_ascii_case("class") || word.eq_ignore_ascii_case("readonly")) => {
                        while !matches!(self.peek(), Some(Token::Name(word)) if word.eq_ignore_ascii_case("class")) {
                            self.at += 1;
                        }
                        self.at += 1;
                        let args = if self.eat("(") { self.arguments()? } else { Vec::new() };
                        let class = self.class_body("class@anonymous")?;
                        Expr::Anonymous(language::declare(class), args)
                    }
                    "new" if matches!(self.peek(), Some(Token::Name(_))) => {
                        let Some(Token::Name(class)) = self.peek().cloned() else { return Err("new without a class".into()) };
                        self.at += 1;
                        let args = if self.eat("(") { self.arguments()? } else { Vec::new() };
                        Expr::New(class, args)
                    }
                    "new" => {
                        let class = self.peek().cloned();
                        self.at += 1;
                        let named = match class {
                            Some(Token::Variable(name)) => Expr::Variable(name),
                            Some(Token::Symbol("(")) => {
                                let class = self.assignment()?;
                                self.expect(")")?;
                                class
                            }
                            _ => return Err("new of a dynamic class".into()),
                        };
                        Expr::NewDynamic(Box::new(named), if self.eat("(") { self.arguments()? } else { Vec::new() })
                    }
                    // `$given = yield $item;`, which reads what who runs the generator sends.
                    "yield" => {
                        if matches!(self.peek(), Some(Token::Name(word)) if word.eq_ignore_ascii_case("from")) {
                            self.at += 1;
                        }
                        if !matches!(self.peek(), Some(Token::Symbol(";" | ")" | "," | "]"))) {
                            self.assignment()?;
                            if self.eat("=>") {
                                self.assignment()?;
                            }
                        }
                        Expr::Call("__sent".into(), Vec::new())
                    }
                    "require" | "require_once" | "include" | "include_once" => Expr::Call("require".into(), vec![self.unary()?]),
                    "match" if matches!(self.peek(), Some(Token::Symbol("("))) => {
                        self.at += 1;
                        let subject = self.assignment()?;
                        self.expect(")")?;
                        self.expect("{")?;
                        let mut arms = Vec::new();
                        while !self.eat("}") {
                            let conditions = if matches!(self.peek(), Some(Token::Name(word)) if word.eq_ignore_ascii_case("default")) {
                                self.at += 1;
                                None
                            } else {
                                let mut conditions = vec![self.ternary()?];
                                while self.eat(",") {
                                    if matches!(self.peek(), Some(Token::Symbol("=>"))) {
                                        break;
                                    }
                                    conditions.push(self.ternary()?);
                                }
                                Some(conditions)
                            };
                            self.expect("=>")?;
                            arms.push((conditions, self.ternary()?));
                            if !self.eat(",") {
                                self.expect("}")?;
                                break;
                            }
                        }
                        Expr::Match(Box::new(subject), arms)
                    }
                    // `fn () => throw new X(...)`: the exception, as the call `__throw`.
                    "throw" => Expr::Call("__throw".into(), vec![self.assignment()?]),
                    "function" | "static" | "match" | "clone" if !(name.eq_ignore_ascii_case("static") && matches!(self.peek(), Some(Token::Symbol("::")))) => return Err(format!("{name}")),
                    _ if self.eat("::") => {
                        let member = match self.peek().cloned() {
                            Some(Token::Name(member)) => member,
                            // Kept with the properties of the test: the case is its own process here.
                            Some(Token::Variable(member)) if !matches!(self.tokens.get(self.at + 1), Some(Token::Symbol("("))) => {
                                self.at += 1;
                                return Ok(Expr::Property(Box::new(Expr::Variable("this".into())), format!("{}::${member}", name.trim_start_matches('\\')), false));
                            }
                        _ => return self.of_named_static(Expr::Literal(text(&name))),
                        };
                        self.at += 1;
                        if self.eat("(") { Expr::Static(name, member, self.arguments()?) } else { Expr::Constant(name, member) }
                    }
                    _ if self.eat("(") => Expr::Call(name, self.arguments()?),
                    _ => match name.trim_start_matches('\\') {
                        // json_encode()'s flags; any other needs PHP.
                        "JSON_THROW_ON_ERROR" => Expr::Literal(Int(4_194_304)),
                        "JSON_UNESCAPED_SLASHES" => Expr::Literal(Int(64)),
                        "JSON_UNESCAPED_UNICODE" => Expr::Literal(Int(256)),
                        "JSON_PRESERVE_ZERO_FRACTION" => Expr::Literal(Int(1024)),
                        "PHP_EOL" => Expr::Literal(text("\n")),
                        // No value that a text can have: the evaluator makes it.
                        "STDERR" => Expr::Call("constant STDERR".into(), Vec::new()),
                        // parse_url()'s components.
                        "PHP_URL_SCHEME" => Expr::Literal(Int(0)),
                        "PHP_URL_HOST" => Expr::Literal(Int(1)),
                        "PHP_URL_PORT" => Expr::Literal(Int(2)),
                        "PHP_URL_USER" => Expr::Literal(Int(3)),
                        "PHP_URL_PASS" => Expr::Literal(Int(4)),
                        "PHP_URL_PATH" => Expr::Literal(Int(5)),
                        "PHP_URL_QUERY" => Expr::Literal(Int(6)),
                        "PHP_URL_FRAGMENT" => Expr::Literal(Int(7)),
                        "PHP_INT_MAX" => Expr::Literal(Int(i64::MAX)),
                        other => {
                            #[cfg(rust_data)]
                            if let Some(value) = steps::constant(other) {
                                return Ok(Expr::Literal(value));
                            }
                            match language::constant(other) {
                                Some(value) => Expr::Literal(value),
                                None => return Err(format!("the constant {name}")),
                            }
                        }
                    },
                },
                Token::Symbol(symbol) => return Err(format!("{symbol}")),
            })
        }
    }

    impl Parser {
        /// What follows the name of a class: its parents and its members.
        fn class_body(&mut self, name: &str) -> std::result::Result<language::Class, String> {
            let mut class = language::Class { name: name.to_owned(), ..Default::default() };
            let (mut extends, mut implements) = (false, false);
            while !self.eat("{") {
                match self.peek() {
                    Some(Token::Name(word)) if word.eq_ignore_ascii_case("extends") => extends = true,
                    Some(Token::Name(word)) if word.eq_ignore_ascii_case("implements") => implements = true,
                    Some(Token::Name(interface)) if implements => class.interfaces.push(interface.clone()),
                    Some(Token::Name(parent)) if extends => class.parents.push(parent.clone()),
                    Some(Token::Symbol(",")) if implements => {}
                    _ => return Err("a class without its {".into()),
                }
                self.at += 1;
            }
            while !self.eat("}") {
                let (mut shared, mut kind) = (false, String::new());
                let (start, mut member) = (self.at, language::Member::default());
                // The modifiers and the type of the member, which the evaluator doesn't check.
                loop {
                    match self.peek().cloned() {
                        Some(Token::Name(word)) => {
                            self.at += 1;
                            match word.to_ascii_lowercase().as_str() {
                                "static" => shared = true,
                                "use" => {
                                    while let Some(Token::Name(used)) = self.peek().cloned() {
                                        class.traits.push(used);
                                        self.at += 1;
                                        self.eat(",");
                                    }
                                    // `{ a as public; }` lets others call it, which nothing here forbids; `{ a as b; }` gives it another name.
                                    if self.eat("{") {
                                        while !self.eat("}") {
                                            let seen = |word: &Token| matches!(word, Token::Name(word) if ["public", "protected", "private"].contains(&word.to_ascii_lowercase().as_str()));
                                            match self.tokens.get(self.at..self.at + 4) {
                                                Some([Token::Name(_), Token::Name(as_), how, Token::Symbol(";")]) if as_.eq_ignore_ascii_case("as") && seen(how) => self.at += 4,
                                                _ => return Err("a trait of a class of the test, with changes".into()),
                                            }
                                        }
                                    } else if !self.eat(";") {
                                        return Err("a trait of a class of the test, with changes".into());
                                    }
                                    break;
                                }
                                "const" => {
                                    let mut constant = String::new();
                                    while !self.eat("=") {
                                        let Some(Token::Name(part)) = self.peek().cloned() else { return Err("a constant of a class".into()) };
                                        constant = part;
                                        self.at += 1;
                                    }
                                    class.constants.push((constant, self.ternary()?));
                                    self.expect(";")?;
                                    break;
                                }
                                "function" => {
                                    self.eat("&");
                                    let Some(Token::Name(method)) = self.peek().cloned() else { return Err("a method without a name".into()) };
                                    self.at += 1;
                                    // The properties that a constructor declares are its parameters with a modifier.
                                    let promoted = if method.eq_ignore_ascii_case("__construct") { self.promoted() } else { Vec::new() };
                                    class.declared.extend(promoted.iter().cloned());
                                    let promoted = promoted.into_iter().map(|member| member.name);
                                    let Expr::Lambda(params, body) = self.function()? else { unreachable!() };
                                    class.promoted.extend(promoted);
                                    class.methods.push((method, shared, Closure { params, body: *body, captured: Vec::new(), returns: std::mem::take(&mut self.returns) }));
                                    break;
                                }
                                "public" | "protected" | "private" | "readonly" | "var" | "final" | "abstract" => {}
                                _ => kind = word,
                            }
                        }
                        Some(Token::Symbol("?" | "|" | "&" | "(" | ")")) => self.at += 1,
                        Some(Token::Variable(property)) => {
                            member.name.clone_from(&property);
                            self.tokens[start..self.at].iter().for_each(|token| member.says(token));
                            if !shared {
                                class.declared.push(member);
                            }
                            self.at += 1;
                            let default = if self.eat("=") { Some(self.ternary()?) } else if kind.is_empty() { Some(Expr::Literal(Null)) } else { None };
                            self.expect(";")?;
                            class.properties.push((property, shared, default));
                            break;
                        }
                        _ => return Err("a member of a class".into()),
                    }
                }
            }
            Ok(class)
        }

        fn promoted(&self) -> Vec<language::Member> {
            let (mut depth, mut marked, mut names) = (0, false, Vec::new());
            let mut member = language::Member::default();
            for token in &self.tokens[self.at..] {
                match token {
                    Token::Symbol("(" | "[") => depth += 1,
                    Token::Symbol(")" | "]") => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    Token::Symbol(",") if depth == 1 => {
                        marked = false;
                        member = language::Member::default();
                    }
                    Token::Name(word) if depth == 1 && matches!(word.to_ascii_lowercase().as_str(), "public" | "protected" | "private" | "readonly") => {
                        marked = true;
                        member.says(token);
                    }
                    Token::Variable(name) if marked => {
                        names.push(language::Member { name: name.clone(), ..std::mem::take(&mut member) });
                        marked = false;
                    }
                    token if marked => member.says(token),
                    _ => {}
                }
            }
            names
        }
    }

    fn collect_variables(expression: &Expr, names: &mut Vec<String>) {
        let mut add = |name: &String| {
            if name != "this" && !names.contains(name) {
                names.push(name.clone());
            }
        };
        match expression {
            Expr::Variable(name) => add(name),
            Expr::Literal(_) | Expr::Constant(..) | Expr::Skipped => {}
            Expr::Array(items) => {
                for (key, value, _) in items {
                    if let Some(key) = key {
                        collect_variables(key, names);
                    }
                    collect_variables(value, names);
                }
            }
            Expr::Property(object, _, _) => collect_variables(object, names),
            Expr::Method(object, _, args, _) => {
                collect_variables(object, names);
                args.iter().for_each(|arg| collect_variables(arg, names));
            }
            Expr::Call(name, args) => {
                args.iter().for_each(|arg| collect_variables(arg, names));
                // What the call writes is noted apart: a function that has it doesn't take it from outside.
                if let Some(Expr::Variable(written)) = written_by(name, args) {
                    names.push(format!("&{written}"));
                }
            }
            Expr::Static(_, _, args) | Expr::Anonymous(_, args) => args.iter().for_each(|arg| collect_variables(arg, names)),
            Expr::Assign(a, b) | Expr::Binary(_, a, b) | Expr::Index(a, b) | Expr::InstanceOf(a, b) => {
                collect_variables(a, names);
                collect_variables(b, names);
            }
            Expr::Not(a) | Expr::Negate(a) | Expr::Append(a) | Expr::Increment(a, _) | Expr::Named(_, a) => collect_variables(a, names),
            Expr::New(_, args) => args.iter().for_each(|arg| collect_variables(arg, names)),
            Expr::NewDynamic(class, args) => {
                collect_variables(class, names);
                args.iter().for_each(|arg| collect_variables(arg, names));
            }
            Expr::DynamicProperty(object, member, _) => {
                collect_variables(object, names);
                collect_variables(member, names);
            }
            Expr::Match(subject, arms) => {
                collect_variables(subject, names);
                for (conditions, value) in arms {
                    conditions.iter().flatten().for_each(|condition| collect_variables(condition, names));
                    collect_variables(value, names);
                }
            }
            Expr::Ternary(a, b, c) => {
                collect_variables(a, names);
                if let Some(b) = b {
                    collect_variables(b, names);
                }
                collect_variables(c, names);
            }
            Expr::Keeping(_, body) => collect_variables(body, names),
            Expr::Block(statements) => {
                for statement in statements {
                    match statement {
                        Stmt::Expr(expression) | Stmt::Return(Some(expression)) => collect_variables(expression, names),
                        Stmt::Return(None) => {}
                        Stmt::Foreach(items, _, _, body) => {
                            collect_variables(items, names);
                            collect_variables(&Expr::Block(body.clone()), names);
                        }
                        Stmt::For(_, first, conditions, step, body) => {
                            first.iter().chain(conditions).chain(step).for_each(|part| collect_variables(part, names));
                            collect_variables(&Expr::Block(body.clone()), names);
                        }
                        Stmt::If(branches, otherwise) => {
                            for (condition, body) in branches {
                                collect_variables(condition, names);
                                collect_variables(&Expr::Block(body.clone()), names);
                            }
                            collect_variables(&Expr::Block(otherwise.clone()), names);
                        }
                        Stmt::Break(_) | Stmt::Continue(_) => {}
                        Stmt::Switch(subject, cases) => {
                            collect_variables(subject, names);
                            for (value, body) in cases {
                                value.iter().for_each(|value| collect_variables(value, names));
                                collect_variables(&Expr::Block(body.clone()), names);
                            }
                        }
                        Stmt::Try(body, catches, last) => {
                            for body in std::iter::once(body).chain(catches.iter().map(|(_, _, body)| body)).chain([last]) {
                                collect_variables(&Expr::Block(body.clone()), names);
                            }
                        }
                        Stmt::Echo(parts) => parts.iter().for_each(|part| collect_variables(part, names)),
                        Stmt::Static(_, name, value) => {
                            names.push(name.clone());
                            collect_variables(value, names);
                        }
                    }
                }
            }
            Expr::Lambda(params, body) => {
                let mut inner = Vec::new();
                collect_variables(body, &mut inner);
                // The variables a closure's statements assign are its own.
                let mut own = Vec::new();
                assigned_variables(body, &mut own);
                own.extend(inner.iter().filter_map(|name| name.strip_prefix('&')).map(str::to_owned));
                for name in inner.into_iter().filter(|name| !name.starts_with('&')) {
                    if !params.iter().any(|param| param.name == name) && !own.contains(&name) {
                        add(&name);
                    }
                }
            }
            Expr::Invoke(function, args) => {
                collect_variables(function, names);
                args.iter().for_each(|arg| collect_variables(arg, names));
            }
        }
    }

    /// The argument that a function of PHP writes.
    fn written_by<'a>(name: &str, args: &'a [Expr]) -> Option<&'a Expr> {
        args.get(match name {
            "parse_str" => 1,
            "preg_match" | "preg_match_all" => 2,
            "str_replace" => 3,
            _ => return None,
        })
    }

    fn assigned_variables(expression: &Expr, names: &mut Vec<String>) {
        if let Expr::Keeping(_, body) = expression {
            return assigned_variables(body, names);
        }
        let Expr::Block(statements) = expression else { return };
        let mut target = |target: &Expr, names: &mut Vec<String>| {
            let mut found = Vec::new();
            collect_variables(target, &mut found);
            names.extend(found);
        };
        for statement in statements {
            match statement {
                Stmt::Expr(Expr::Assign(to, _)) if matches!(&**to, Expr::Variable(_) | Expr::Array(_)) => target(to, names),
                Stmt::Foreach(_, key, value, body) => {
                    names.extend(key.iter().cloned());
                    target(value, names);
                    assigned_variables(&Expr::Block(body.clone()), names);
                }
                Stmt::For(_, first, _, _, body) => {
                    assigned_variables(&Expr::Block(first.iter().cloned().map(Stmt::Expr).collect()), names);
                    assigned_variables(&Expr::Block(body.clone()), names);
                }
                Stmt::If(branches, otherwise) => {
                    for (_, body) in branches {
                        assigned_variables(&Expr::Block(body.clone()), names);
                    }
                    assigned_variables(&Expr::Block(otherwise.clone()), names);
                }
                Stmt::Switch(_, cases) => cases.iter().for_each(|(_, body)| assigned_variables(&Expr::Block(body.clone()), names)),
                Stmt::Try(body, catches, last) => {
                    assigned_variables(&Expr::Block(body.clone()), names);
                    for (_, variable, body) in catches {
                        names.extend(variable.iter().cloned());
                        assigned_variables(&Expr::Block(body.clone()), names);
                    }
                    assigned_variables(&Expr::Block(last.clone()), names);
                }
                Stmt::Static(_, name, _) => names.push(name.clone()),
                _ => {}
            }
        }
    }

    struct Scope {
        locals: Vec<(String, Value)>,
    }

    /// Helpers of the project's tests end with the hash of their PHP: `makeInvoice_1a2b3c4d`.
    pub fn helper_name(name: &str) -> &str {
        match name.rsplit_once('_') {
            Some((base, hash)) if hash.len() == 8 && hash.bytes().all(|b| b.is_ascii_hexdigit()) => base,
            _ => name,
        }
    }

    pub fn short(class: &str) -> &str {
        class.rsplit('\\').next().unwrap_or(class)
    }

    /// The name of a facade or a class of the framework, without its namespace, as the steps answer it. A class of the
    /// application or of its models keeps its whole name: `App\\Models\\Notification` is not the facade Notification.
    pub fn facade(class: &str) -> &str {
        let class = class.trim_start_matches('\\');
        let Some((root, _)) = class.split_once('\\') else { return class };
        let of_application = root == "App" || crate::factories::MODELS.iter().any(|info| info.class == class || info.class.split('\\').next() == Some(root) && !matches!(root, "Illuminate" | "Laravel"));
        if of_application { class } else { short(class) }
    }

    /// What of a lazy collection gives another one, which asks the database once it is read, as in compiler.php.
    #[cfg(rust_data)]
    const LAZY: [&str; 83] = [
        "chunk", "chunkBy", "chunkWhile", "collapse", "collapseWithKeys", "combine", "concat", "countBy", "crossJoin", "diff", "diffAssoc",
        "diffAssocUsing", "diffKeys", "diffKeysUsing", "diffUsing", "dot", "duplicates", "duplicatesStrict", "each", "eachSpread", "ensure", "except",
        "filter", "flatMap", "flatten", "flip", "forPage", "groupBy", "intersect", "intersectAssoc", "intersectAssocUsing", "intersectByKeys",
        "intersectUsing", "keyBy", "keys", "map", "mapInto", "mapSpread", "mapToDictionary", "mapToGroups", "mapWithKeys", "merge", "mergeRecursive",
        "multiply", "nth", "only", "pad", "pluck", "reject", "remember", "replace", "replaceRecursive", "reverse", "select", "shuffle", "skip",
        "skipUntil", "skipWhile", "slice", "sliding", "sort", "sortBy", "sortByDesc", "sortDesc", "sortKeys", "sortKeysDesc", "sortKeysUsing",
        "split", "splitIn", "take", "takeUntil", "takeUntilTimeout", "takeWhile", "tap", "tapEach", "throttle", "undot", "union", "unique",
        "uniqueStrict", "values", "withHeartbeat", "zip",
    ];

    /// After the name of a variable: the enum that the parameter has, and the case that it got.
    const ENUM_OF: &str = "\0enum";
    /// After the name of a parameter: it is a text, and not an object that reads as one.
    const TEXT: &str = "\0text";
    const SHARED: &str = "\0shared";
    const NEXT_KEY: &str = " next key";
    /// Kept in the same way, of a variable or of a property of the test: the dates that it has, by their numbers.
    const DATED: &str = " dated";
    /// What a variable has: an object that is a text or an array here.
    const MADE: &str = " made";
    /// Of a variable with a collection that nothing else has.
    const OWN: &str = " own";
    /// Of a variable whose value is of a request whose values went as text.
    const SENT: &str = " sent";

    /// An object of PHP that the evaluator has as its text or its array, as far as the expression says so.
    #[derive(Clone, Copy, PartialEq)]
    enum Made {
        Date,
        /// The last moment of a day or of another unit, whose microseconds the text leaves out.
        End,
        Collection,
        /// An array that has a date.
        Dates,
        /// A row of a table without its model, a stdClass.
        Row,
    }

    impl Scope {
        /// The enum of a parameter that still has the case it got.
        fn enum_of_parameter(&self, name: &str) -> Option<String> {
            let of = |wanted: &str| self.locals.iter().find(|(local, _)| local == wanted).map(|(_, value)| value);
            let Array(known) = of(&format!("{name}{ENUM_OF}"))? else { return None };
            let [(_, class), (_, case)] = known.as_slice() else { return None };
            (of(name) == Some(case)).then(|| string(class).ok()).flatten()
        }

        /// `$users->map->only('id')`: Laravel calls the collection's method with a function that reads this of each item.
        fn each_of(&mut self, object: &Expr, member: impl FnOnce(Box<Expr>) -> Expr) -> Result<Option<Value>> {
            const PROXIES: &[&str] = &[
                "avg", "contains", "doesntContain", "each", "every", "filter", "first", "flatMap", "groupBy", "keyBy", "last", "map", "max", "min", "partition", "reject", "skipUntil", "skipWhile", "some", "sortBy", "sortByDesc", "sum",
                "takeUntil", "takeWhile", "unique",
            ];
            let Expr::Property(items, method, false) = object else { return Ok(None) };
            if !PROXIES.contains(&method.as_str()) || matches!(&**items, Expr::Variable(this) if this == "this") {
                return Ok(None);
            }
            let items = self.eval(items)?;
            // A row or a model may have a column of that name. A collection with keys, as the one of pluck(), has none.
            let is_list = matches!(&items, Array(all) if all.iter().all(|(key, _)| !matches!(key, Text(_)) || string(key).is_ok_and(|key| key != *method)));
            if !is_list || is_model(&items) {
                return Ok(None);
            }
            let item = Param { name: "__item".into(), kind: String::new(), written: String::new(), default: None, variadic: false, by_reference: false };
            let function = Expr::Lambda(vec![item], Box::new(member(Box::new(Expr::Variable("__item".into())))));
            self.eval(&Expr::Method(Box::new(Expr::Literal(items)), method.clone(), vec![function], false)).map(Some)
        }

        /// The arguments of a call to `callee` (`makeUser`, `Class::method`): its named arguments
        /// go to their parameters' places, and the places they skip take their defaults.
        fn eval_named(&mut self, args: &[Expr], callee: &str) -> Result<Vec<Value>> {
            if !args.iter().any(|arg| matches!(arg, Expr::Named(..))) {
                return self.eval_args(args);
            }
            let params = signature(callee).ok_or_else(|| format!("a named argument of {callee}, whose signature is not in the tests"))?;
            let mut slots: Vec<Option<Value>> = Vec::new();
            for arg in args {
                match arg {
                    Expr::Named(name, value) => {
                        let index = params.iter().position(|(param, _)| param == name).ok_or_else(|| format!("{callee} has no parameter ${name}"))?;
                        if slots.len() <= index {
                            slots.resize(index + 1, None);
                        }
                        slots[index] = Some(self.eval(value)?);
                    }
                    arg => {
                        let value = self.eval(arg)?;
                        let index = slots.iter().position(Option::is_none).unwrap_or(slots.len());
                        if index == slots.len() {
                            slots.push(None);
                        }
                        slots[index] = Some(value);
                    }
                }
            }
            let mut values = Vec::new();
            for (index, slot) in slots.into_iter().enumerate() {
                values.push(match slot {
                    Some(value) => value,
                    None => match params.get(index) {
                        Some((_, default)) if !default.is_empty() => php(default, Vec::new())?,
                        _ => return Err(format!("{callee} needs its parameter {}", index + 1).into()),
                    },
                });
            }
            Ok(values)
        }

        /// The arguments of a call to a function that the evaluator has: the named ones go to their parameters'
        /// places, and a skipped one takes its default.
        fn eval_for(&mut self, args: &[Expr], function: Option<&Closure>, callee: &str) -> Result<Vec<Value>> {
            let Some(function) = function.filter(|_| args.iter().any(|arg| matches!(arg, Expr::Named(..)))) else {
                return self.eval_args(args);
            };
            let start = args.iter().position(|arg| matches!(arg, Expr::Named(..))).unwrap_or(args.len());
            let mut slots: Vec<Option<Value>> = self.eval_args(&args[..start])?.into_iter().map(Some).collect();
            for arg in &args[start..] {
                let Expr::Named(name, value) = arg else { return Err("an argument after a named one".into()) };
                let index = function.params.iter().position(|param| param.name == *name && !param.variadic).ok_or_else(|| format!("{callee} has no parameter ${name}"))?;
                if slots.len() <= index {
                    slots.resize(index + 1, None);
                }
                slots[index] = Some(self.eval(value)?);
            }
            slots
                .into_iter()
                .zip(&function.params)
                .map(|(slot, param)| match (slot, &param.default) {
                    (Some(value), _) => Ok(value),
                    (None, Some(default)) => Scope { locals: function.captured.clone() }.eval(default),
                    (None, None) => Err(format!("{callee} needs its parameter ${}", param.name).into()),
                })
                .collect()
        }

        /// Whether the variables of a call take what the function leaves in its parameters by reference. The function
        /// works on copies, so it is refused where it could reach one of them by two ways, and see in one what it does in
        /// the other: the same variable twice, one that a closure has by reference, or something of an object.
        ///
        /// A test in Rust has a variable that it lends as the `value` of an object of its own, which is as good as a
        /// variable while nothing that the function has leads to it.
        fn lends(&self, closure: &Closure, args: &[Expr], values: &[Value]) -> Result<bool> {
            let params = &closure.params;
            let refused = |what: &str| Err(format!("needs PHP (an argument by reference that is {what})").into());
            let shared = |at: usize| params.get(at).or(params.last().filter(|last| last.variadic)).is_some_and(|param| param.by_reference);
            if !(0..args.len()).any(shared) {
                return Ok(false);
            }
            let is_cell = |name: &str| self.locals.iter().any(|(local, held)| local == name && cell_of(held).is_some());
            let (mut roots, mut keys, mut others, mut lends) = (Vec::new(), Vec::new(), Vec::new(), true);
            let mut slots = Vec::new();
            for (at, arg) in args.iter().enumerate() {
                if matches!(arg, Expr::Named(..)) {
                    return refused("given by its name");
                }
                if !shared(at) {
                    others.push(arg);
                    continue;
                }
                let mut place = arg;
                while let Expr::Index(array, key) = place {
                    match &**key {
                        Expr::Literal(_) => {}
                        Expr::Variable(name) if !is_cell(name) => keys.push(name),
                        _ => return refused("at a place that is not a plain key"),
                    }
                    // `$found['a']` of a collection, or of another object, is a copy in PHP too.
                    if self.made(array).is_some() || !matches!(self.known(array), Some(Null | Array(_))) {
                        return refused("of an object");
                    }
                    place = array;
                }
                match place {
                    Expr::Variable(name) if name == "this" || is_cell(name) => return refused("a variable that a closure has by reference"),
                    Expr::Variable(name) if roots.contains(&name) => return refused("the same variable as another"),
                    Expr::Variable(name) => roots.push(name),
                    Expr::Property(object, ..) if self.slot(place).is_some_and(|slot| !slots.contains(&slot)) => {
                        slots.extend(self.slot(place));
                        roots.extend(if let Expr::Variable(name) = &**object { Some(name) } else { None });
                    }
                    Expr::Property(..) | Expr::DynamicProperty(..) => return refused("of an object"),
                    // The value of an expression, which nothing keeps.
                    _ => {
                        lends = false;
                        others.push(arg);
                    }
                }
            }
            if keys.iter().any(|key| roots.contains(key)) {
                return refused("the key of another");
            }
            if !slots.is_empty() {
                let given = values.iter().chain(closure.captured.iter().map(|(_, value)| value)).cloned();
                let kept = STATE.with_borrow(|state| state.this.iter().map(|(_, value)| value.clone()).collect::<Vec<_>>());
                if leads_to(given.chain(kept).collect(), &slots) {
                    return refused("of an object");
                }
            }
            for other in others.into_iter().filter(|other| !reads(other)) {
                let mut named = Vec::new();
                collect_variables(other, &mut named);
                if named.iter().any(|name| roots.contains(&name) || keys.contains(&name)) {
                    return refused("also in the expression of another");
                }
            }
            Ok(lends)
        }

        /// The object `{value: ...}` whose value this is, by its number.
        fn slot(&self, place: &Expr) -> Option<u64> {
            let Expr::Property(object, name, false) = place else { return None };
            let Some(object @ Object(id)) = self.known(object).filter(|_| name == "value" && matches!(&**object, Expr::Variable(of) if of != "this")) else { return None };
            let (class, properties) = plain_object(&object)?;
            (class == "stdClass" && matches!(properties.as_slice(), [(only, _)] if only == "value")).then_some(id)
        }

        /// What a variable has, or an element of it; None for one that isn't there, or for another expression.
        fn known(&self, place: &Expr) -> Option<Value> {
            match place {
                Expr::Variable(name) => Some(self.locals.iter().find(|(local, _)| local == name).map_or(Null, |(_, held)| in_cell(held))),
                Expr::Index(array, key) => {
                    let key = match &**key {
                        Expr::Literal(key) => key.clone(),
                        key => self.known(key)?,
                    };
                    match self.known(array)? {
                        Null => Some(Null),
                        array @ Array(_) => Some(array.plain_entry(&array_key(&key).ok()?).cloned().unwrap_or(Null)),
                        _ => None,
                    }
                }
                Expr::Property(object, ..) if self.slot(place).is_some() => {
                    let (_, properties) = plain_object(&self.known(object)?)?;
                    properties.into_iter().next().map(|(_, value)| value)
                }
                _ => None,
            }
        }

        /// The arguments of a call, `...$list` spread into them.
        /// The arguments of a method of the cache, with what the test has for the value that it keeps.
        #[cfg(all(rust_data, not(php_application)))]
        fn eval_for_cache(&mut self, args: &[Expr], name: &str) -> Result<Vec<Value>> {
            let is_named = args.iter().any(|arg| matches!(arg, Expr::Named(..)) || matches!(arg, Expr::Call(name, _) if name == "..."));
            if is_named || args.len() < 2 || name.starts_with("remember") || name == "sear" {
                let values = self.eval_named(args, &format!("Cache::{name}"))?;
                caches::says(None);
                return Ok(values);
            }
            let (mut values, mut said) = (Vec::new(), None);
            for (at, arg) in args.iter().enumerate() {
                values.extend(self.eval_args(std::slice::from_ref(arg))?);
                // Before the next one, which may read a column too.
                if at == 1 {
                    said = Some(data::objects::as_test_has(arg, &values[at]).map_err(|error| error.to_string()));
                }
            }
            caches::says(said);
            Ok(values)
        }

        fn eval_args(&mut self, args: &[Expr]) -> Result<Vec<Value>> {
            let mut values = Vec::new();
            for arg in args {
                match arg {
                    Expr::Call(name, inner) if name == "..." => {
                        for (key, item) in spread_items(self.eval(&inner[0])?)? {
                            // In PHP it goes to the parameter of that name, or keeps it in a variadic one.
                            if !matches!(key, Int(_)) {
                                return Err("needs PHP (...$array with names, which are named arguments)".into());
                            }
                            values.push(item);
                        }
                    }
                    arg => {
                        values.push(self.eval(arg)?);
                        self.share(arg);
                    }
                }
            }
            if values.len() == args.len() {
                values.iter_mut().zip(args).for_each(|(value, arg)| self.is_now(arg, value));
            }
            Ok(values)
        }

        /// Runs statements, up to the one that leaves them.
        fn run(&mut self, statements: &[Stmt]) -> Result<Flow> {
            for statement in statements {
                match statement {
                    Stmt::Expr(expression) => {
                        let value = self.signed(expression);
                        // Nobody reads its size here.
                        if language::only_sign(&value).is_some() {
                            continue;
                        }
                        value?;
                    }
                    Stmt::Return(None) => return Ok(Flow::Return(Null)),
                    Stmt::Return(Some(expression)) => {
                        #[cfg(rust_data)]
                        self.keeps_lazy(expression)?;
                        let value = self.signed(expression)?;
                        let has_dates = matches!(self.made(expression), Some(Made::End | Made::Dates));
                        let returned = has_dates.then(|| (value.clone(), self.whole(expression, value.clone())));
                        STATE.with_borrow_mut(|state| state.returned = returned);
                        return Ok(Flow::Return(value));
                    }
                    Stmt::Foreach(items, key, target, body) => {
                        let listed = items;
                        let items = self.eval(items)?;
                        let dates = self.dates_in(listed, &items);
                        let sent = self.is_in_an_address(listed);
                        // The public properties of a plain object, or what an object that PHP walks gives.
                        let items = match plain_object(&items) {
                            _ if xml::is_simple(&items) => Array(xml::walked(&items)?),
                            Some((_, properties)) if properties.iter().any(|(name, _)| name == "getIterator()") => attribute(&items, "getIterator()")?,
                            Some((class, properties)) if class == "stdClass" => Array(properties.into_iter().map(|(name, value)| (text(&name), value)).collect()),
                            _ => items,
                        };
                        let mut walk = Walk::over(items)?;
                        while let Some((index, item)) = walk.next()? {
                            let of_item = Self::below(&dates, &index);
                            if let Some(key) = key {
                                self.assign(&Expr::Variable(key.clone()), index)?;
                            }
                            match target {
                                // foreach (... as [$a, $b]): each variable takes its element.
                                Expr::Array(parts) => {
                                    for (position, (part_key, part, _)) in parts.iter().enumerate().filter(|(_, (_, part, _))| !matches!(part, Expr::Skipped)) {
                                        let part_key = match part_key {
                                            Some(part_key) => self.eval(part_key)?,
                                            None => Int(position as i64),
                                        };
                                        let value = entry(&item, &part_key)?.cloned().unwrap_or(Null);
                                        self.assign(part, value)?;
                                        self.hold_dates(part, Self::below(&of_item, &part_key), Vec::new());
                                    }
                                }
                                target => {
                                    self.assign(target, item)?;
                                    self.hold_dates(target, of_item, Vec::new());
                                }
                            }
                            if sent {
                                self.note_sent(target);
                            }
                            match self.run(body)?.outside() {
                                Flow::Next | Flow::Continue(0) => {}
                                Flow::Break(0) => break,
                                left => return Ok(left),
                            }
                        }
                    }
                    Stmt::For(at_once, first, conditions, step, body) => {
                        for part in first {
                            self.eval(part)?;
                        }
                        let mut at_once = *at_once;
                        loop {
                            // Only the last condition decides, and none is always true.
                            let mut goes_on = true;
                            for condition in if std::mem::take(&mut at_once) { &[] } else { conditions.as_slice() } {
                                goes_on = self.truth(condition)?;
                            }
                            if !goes_on {
                                break;
                            }
                            match self.run(body)?.outside() {
                                Flow::Next | Flow::Continue(0) => {}
                                Flow::Break(0) => break,
                                left => return Ok(left),
                            }
                            for part in step {
                                self.eval(part)?;
                            }
                        }
                    }
                    Stmt::If(branches, otherwise) => {
                        let mut taken = false;
                        for (condition, body) in branches {
                            if self.truth(condition)? {
                                taken = true;
                                match self.run(body)? {
                                    Flow::Next => {}
                                    left => return Ok(left),
                                }
                                break;
                            }
                        }
                        if !taken {
                            match self.run(otherwise)? {
                                Flow::Next => {}
                                left => return Ok(left),
                            }
                        }
                    }
                    Stmt::Break(depth) => return Ok(Flow::Break(*depth)),
                    Stmt::Continue(depth) => return Ok(Flow::Continue(*depth)),
                    Stmt::Switch(subject, cases) => {
                        let subject = self.eval(subject)?;
                        let mut start = None;
                        for (index, (value, _)) in cases.iter().enumerate() {
                            if let Some(value) = value {
                                if loosely_equal(&subject, &self.eval(value)?).ok_or("a loose comparison")? {
                                    start = Some(index);
                                    break;
                                }
                            }
                        }
                        let Some(start) = start.or_else(|| cases.iter().position(|(value, _)| value.is_none())) else { continue };
                        // Without a break, the statements of the next case follow. A switch counts as a loop.
                        for (_, body) in &cases[start..] {
                            match self.run(body)?.outside() {
                                Flow::Next => {}
                                Flow::Break(0) | Flow::Continue(0) => break,
                                left => return Ok(left),
                            }
                        }
                    }
                    Stmt::Try(body, catches, last) => {
                        let mut ended = self.run(body);
                        // Only what PHP would throw: a step that the evaluator can't answer goes on failing.
                        if let Err(error) = ended {
                            ended = match error.downcast::<ServiceException>() {
                                Ok(thrown) => {
                                    let mut caught = None;
                                    for (classes, variable, body) in catches {
                                        if language::catches(&thrown, classes)? {
                                            caught = Some((variable, body));
                                            break;
                                        }
                                    }
                                    match caught {
                                        Some((variable, body)) => {
                                            if let Some(variable) = variable {
                                                self.assign(&Expr::Variable(variable.clone()), language::caught(&thrown))?;
                                            }
                                            self.run(body)
                                        }
                                        None => Err(thrown as Box<dyn std::error::Error>),
                                    }
                                }
                                Err(error) => Err(error),
                            };
                        }
                        if !matches!(&ended, Err(error) if !error.is::<ServiceException>()) {
                            match self.run(last)? {
                                Flow::Next => {}
                                left => return Ok(left),
                            }
                        }
                        match ended? {
                            Flow::Next => {}
                            left => return Ok(left),
                        }
                    }
                    // The translation keeps those that it reads in a place of its own, and here would be another one.
                    Stmt::Static(GLOBAL, name, _) => return Err(format!("needs PHP (global ${name} in a closure)").into()),
                    Stmt::Static(place, name, value) if place & OF_CLOSURE != 0 => {
                        let kept = static_of(*place);
                        let held = self.locals.iter().find(|(local, _)| *local == kept).map(|(_, held)| held.clone());
                        let held = held.ok_or("needs PHP (a static variable outside of a function)")?;
                        // Null until the closure first comes here.
                        let cell = match in_cell(&held) {
                            Null => {
                                let cell = new_cell(self.eval(value)?);
                                write_cell(&held, cell.clone());
                                cell
                            }
                            cell => cell,
                        };
                        self.locals.retain(|(local, _)| local != name);
                        self.locals.insert(0, (name.clone(), cell));
                    }
                    Stmt::Static(place, name, value) => {
                        let known = STATE.with_borrow(|state| state.statics.iter().find(|(known, _)| known == place).map(|(_, cell)| cell.clone()));
                        let cell = match known {
                            Some(cell) => cell,
                            None => {
                                let cell = new_cell(self.eval(value)?);
                                STATE.with_borrow_mut(|state| state.statics.push((*place, cell.clone())));
                                cell
                            }
                        };
                        self.locals.retain(|(local, _)| local != name);
                        self.locals.insert(0, (name.clone(), cell));
                    }
                    Stmt::Echo(parts) => {
                        for part in parts {
                            let bytes = bytes_of(&self.eval(part)?)?;
                            #[cfg(rust_data)]
                            let written = STATE.with_borrow_mut(|state| state.buffers.last_mut().map(|buffer| buffer.extend(&bytes))).is_some();
                            #[cfg(not(rust_data))]
                            let written = false;
                            if !written {
                                return Err("echo outside of ob_start()".into());
                            }
                        }
                    }
                }
            }
            Ok(Flow::Next)
        }

        /// `$name = ...`, `$this->name = ...`, `$list[] = ...`, `$array['key'] = ...`.
        /// The place of an array for next_key(): `$a` or `$a['b']['c']`, with keys that the code writes.
        fn place(array: &Expr) -> Option<String> {
            match array {
                Expr::Variable(name) => Some(format!("{name}[")),
                Expr::Index(array, key) if matches!(**key, Expr::Literal(_)) => Some(format!("{}{key:?}[", Self::place(array)?)),
                _ => None,
            }
        }

        /// The key of the next `$array[] =`, when unset() took the last one of the array. It is kept as one more
        /// variable, whose name no variable of PHP can have, until its place gets another array.
        fn next_key(&self, array: &Expr) -> Option<i64> {
            let place = Self::place(array)?;
            self.locals.iter().find(|(local, _)| local.strip_suffix(NEXT_KEY) == Some(&place)).and_then(|(_, next)| integer(next))
        }

        fn keep_next_key(&mut self, array: &Expr, next: i64) -> Result<()> {
            let place = Self::place(array).ok_or("unset() of the last item of an array that has no name")?;
            self.locals.push((format!("{place}{NEXT_KEY}"), Int(next)));
            Ok(())
        }

        /// The array of a place, with something else in it: the next keys of the others stay.
        fn assign_within(&mut self, array: &Expr, value: Value, changed: Option<&Expr>) -> Result<()> {
            let mut kept: Vec<(String, Value)> = self.locals.iter().filter(|(local, _)| local.ends_with(NEXT_KEY)).cloned().collect();
            let mut base = array;
            while let Expr::Index(array, _) = base {
                base = array;
            }
            let dates = self.rooted(base).map(|(name, of_test, _)| (self.numbered(&name, of_test), name, of_test));
            self.assign(array, value)?;
            if let Some((dates, name, of_test)) = dates {
                self.keep_numbers(&name, of_test, &dates);
            }
            if let Some(changed) = changed.and_then(Self::place) {
                kept.retain(|(local, _)| !local.starts_with(&changed));
            }
            self.locals.retain(|(local, _)| !local.ends_with(NEXT_KEY));
            self.locals.extend(kept);
            Ok(())
        }

        /// Whether what it gives is a text for sure, and no object that the evaluator has as one.
        fn is_text(&self, expression: &Expr) -> bool {
            match expression {
                Expr::Literal(Text(_)) => true,
                // `$day = '2026-01-01'` in the function would be another value: what is known is of the parameter.
                Expr::Variable(name) => {
                    let of = |note: &str| self.locals.iter().find(|(local, _)| local.strip_suffix(note) == Some(name)).map(|(_, value)| value);
                    of(TEXT).is_some() && of(MADE).is_none()
                }
                Expr::Method(_, name, ..) => matches!(name.as_str(), "toDateString" | "toDateTimeString" | "toTimeString" | "toIso8601String" | "toISOString"),
                _ => false,
            }
        }

        #[cfg(rust_data)]
        pub(super) fn without_locals() -> Self {
            Scope { locals: Vec::new() }
        }

        fn made(&self, expression: &Expr) -> Option<Made> {
            const ANOTHER: [&str; 20] = [
                "all", "average", "avg", "contains", "containsStrict", "count", "doesntContain", "every", "first", "firstWhere", "get", "has", "hasAny", "implode", "join", "last", "max", "min", "pipe", "pull",
            ];
            const MORE: [&str; 18] = [
                "isEmpty", "isNotEmpty", "containsOneItem", "firstOrFail", "median", "mode", "percentage", "pop", "random", "reduce", "search", "shift", "sole", "some", "sum", "toArray", "toJson", "value",
            ];
            let is_date = |class: &str| matches!(short(class), "Carbon" | "CarbonImmutable" | "Date");
            Some(match expression {
                Expr::Variable(_) | Expr::Property(..) | Expr::Index(..) if self.ends(expression).is_some() => if self.ends(expression) == Some(true) { Made::End } else { Made::Date },
                Expr::Variable(name) => match self.locals.iter().find(|(local, _)| local.strip_suffix(MADE) == Some(name))?.1 {
                    Int(0) => Made::Date,
                    Int(1) => Made::End,
                    Int(2) => Made::Collection,
                    Int(4) => Made::Row,
                    _ => Made::Dates,
                },
                Expr::Assign(_, given) => self.made(given)?,
                Expr::Call(name, args) => match name.trim_start_matches('\\') {
                    "__clone" => self.made(args.first()?)?,
                    "now" | "today" => Made::Date,
                    "collect" => Made::Collection,
                    _ => return None,
                },
                Expr::Static(class, name, _) if is_date(class) && matches!(name.as_str(), "parse" | "now" | "today" | "tomorrow" | "yesterday" | "create" | "createFromDate" | "createFromFormat" | "createFromTimestamp") => Made::Date,
                Expr::Static(class, name, _) if short(class) == "Collection" && matches!(name.as_str(), "make" | "times" | "range" | "wrap" | "empty") => Made::Collection,
                Expr::Array(items) if items.iter().any(|(_, item, _)| matches!(self.made(item), Some(Made::Date | Made::End | Made::Dates))) => Made::Dates,
                Expr::Method(query, name, ..) if matches!(name.as_str(), "first" | "firstOrFail" | "sole" | "find") && Self::asks_a_table(query) => Made::Row,
                Expr::Method(object, name, args, _) => match self.made(object)? {
                    Made::Collection if !ANOTHER.contains(&name.as_str()) && !MORE.contains(&name.as_str()) => Made::Collection,
                    Made::Date | Made::End if name.starts_with("endOf") => Made::End,
                    Made::Date | Made::End if ["startOf", "firstOf", "lastOf", "next", "previous"].iter().any(|start| name.starts_with(start)) || name.starts_with("setTime") && name != "setTimezone" => Made::Date,
                    Made::Date | Made::End if name.ends_with("Weekday") || name.ends_with("Weekdays") => Made::Date,
                    date @ (Made::Date | Made::End) if name == "modify" => match args.as_slice() {
                        // The day of a week starts it, and the others keep the time.
                        [Expr::Literal(Text(change))] if change.ends_with(b"day") && !change.ends_with(b" day") || change.ends_with(b"noon") || change.ends_with(b"midnight") || change.ends_with(b"tomorrow") => Made::Date,
                        [Expr::Literal(Text(_))] => date,
                        _ => return None,
                    },
                    // The one of the two has its microseconds.
                    Made::Date | Made::End if matches!(name.as_str(), "min" | "max" | "minimum" | "maximum") => Made::Date,
                    date @ (Made::Date | Made::End) if ["add", "sub", "set"].iter().any(|start| name.starts_with(start)) || matches!(name.as_str(), "copy" | "clone" | "toImmutable" | "toMutable" | "utc") || matches!(name.as_str(), "year" | "month" | "day" | "hour" | "minute" | "second" | "timezone" | "tz") && !args.is_empty() => date,
                    _ => return None,
                },
                _ => return None,
            })
        }

        /// A lazy collection of a query that is kept asks the database each time that it is read, and the evaluator has the
        /// rows of now. Read where it is made, both are the same.
        #[cfg(rust_data)]
        fn keeps_lazy(&mut self, expression: &Expr) -> Result<()> {
            match expression {
                Expr::Method(_, name, ..) | Expr::Static(_, name, _) if matches!(name.as_str(), "cursor" | "lazy" | "lazyById") => {
                    let of_query = match expression {
                        Expr::Method(object, ..) => self.asks_rows(object)?,
                        Expr::Static(class, ..) => !matches!(short(class), "Collection" | "LazyCollection"),
                        _ => false,
                    };
                    if of_query { Err(format!("needs PHP (->{name}() that is kept: it asks the database when it is read)").into()) } else { Ok(()) }
                }
                Expr::Method(object, name, ..) if name.starts_with("where") || LAZY.contains(&name.as_str()) => self.keeps_lazy(object),
                Expr::Assign(_, value) => self.keeps_lazy(value),
                Expr::Binary("??", one, other) => {
                    self.keeps_lazy(one)?;
                    self.keeps_lazy(other)
                }
                Expr::Ternary(condition, chosen, other) => {
                    self.keeps_lazy(chosen.as_deref().unwrap_or(condition))?;
                    self.keeps_lazy(other)
                }
                _ => Ok(()),
            }
        }

        /// Whether what `->cursor()` is called on is a query, and not a list or a page of one.
        #[cfg(rust_data)]
        fn asks_rows(&mut self, object: &Expr) -> Result<bool> {
            let reads = |name: &str| matches!(name, "get" | "all" | "pluck" | "collect" | "cursorPaginate" | "paginate" | "simplePaginate");
            Ok(match object {
                Expr::Method(_, name, ..) | Expr::Static(_, name, _) if reads(name) => false,
                Expr::Method(object, ..) => self.asks_rows(object)?,
                Expr::Static(class, ..) | Expr::New(class, _) => !matches!(short(class), "Collection" | "LazyCollection"),
                Expr::Call(name, _) => name.trim_start_matches('\\') != "collect",
                Expr::Property(this, ..) if !matches!(&**this, Expr::Variable(name) if name == "this") => false,
                Expr::Variable(_) | Expr::Property(..) | Expr::Literal(_) => {
                    let value = self.eval(object)?;
                    is_model(&value) || ["__query", "__relation"].iter().any(|kind| value.plain_entry(&text(kind)).is_some())
                }
                _ => false,
            })
        }

        /// Whether it is a query of `DB::table()`, whose rows have no model.
        fn asks_a_table(expression: &Expr) -> bool {
            match expression {
                Expr::Static(class, name, _) => facade(class) == "DB" && name == "table",
                Expr::Method(connection, name, ..) if name == "table" => matches!(&**connection, Expr::Static(class, name, _) if facade(class) == "DB" && name == "connection"),
                Expr::Method(query, name, ..) => (name.starts_with("where") || name.starts_with("orWhere") || name.starts_with("order") || name.ends_with("oin") || matches!(name.as_str(), "select" | "addSelect" | "selectRaw" | "latest" | "oldest" | "limit" | "take" | "skip" | "offset")) && Self::asks_a_table(query),
                _ => false,
            }
        }

        /// Whether PHP takes a value for true: a collection is one also when it is empty.
        fn holds(&self, expression: &Expr, value: &Value) -> bool {
            #[cfg(rust_data)]
            bindings::looked(value);
            value.truthy() || self.made(expression) == Some(Made::Collection)
        }

        /// Whether PHP takes for true what an expression gives.
        fn truth(&mut self, expression: &Expr) -> Result<bool> {
            let value = self.signed(expression);
            // It is no 0, whatever its size.
            Ok(language::only_sign(&value).is_some() || self.holds(expression, &value?))
        }

        /// The last moment of a unit with its microseconds, for what reads them.
        fn to_the_end(&self, expression: &Expr, value: Value) -> Value {
            // The clock that stopped there: `$this->travelTo(now()->endOfDay())`.
            let is_now = || match expression {
                Expr::Call(name, _) => name.trim_start_matches('\\') == "now",
                Expr::Static(_, name, _) => name == "now",
                _ => false,
            } && laravel::now().timestamp().subsec_microsecond() == 999_999;
            match value {
                Text(date) if date.len() == 19 && (self.made(expression) == Some(Made::End) || is_now()) => Text([&date[..], b".999999"].concat()),
                // The same of a date of another timezone, before its offset.
                Text(date) if told_with_offset(&date) && self.made(expression) == Some(Made::End) => Text([&date[..19], b".999999", &date[19..]].concat()),
                value => value,
            }
        }

        /// What an expression gives to the test, which has the dates with their microseconds.
        fn whole(&self, expression: &Expr, value: Value) -> Value {
            match (expression, value) {
                (Expr::Array(written), Array(items)) if written.len() == items.len() && written.iter().all(|(_, _, spread)| !spread) => {
                    Array(written.iter().zip(items).map(|((_, item, _), (key, value))| (key, self.whole(item, value))).collect())
                }
                (Expr::Invoke(..), value) => match STATE.with_borrow_mut(|state| state.returned.take()) {
                    Some((short, whole)) if short == value => whole,
                    _ => value,
                },
                (Expr::Assign(_, given), value) => self.whole(given, value),
                (_, value) => self.to_the_end(expression, value),
            }
        }

        /// An array written in the step, with its dates as json_encode() writes them.
        fn with_json_dates(&self, expression: &Expr, value: &Value) -> Result<Option<Value>> {
            let (Expr::Array(written), Array(items)) = (expression, value) else { return Ok(None) };
            if written.len() != items.len() || written.iter().any(|(_, _, spread)| *spread) {
                return Ok(None);
            }
            let mut all = Vec::new();
            for ((_, of, _), (key, item)) in written.iter().zip(items) {
                let item = match self.made(of) {
                    Some(Made::Date | Made::End) if *item != Null => method(&self.to_the_end(of, item.clone()), &Expr::Literal(Null), "toJSON", Vec::new())?,
                    Some(Made::Dates) => match self.with_json_dates(of, item)? {
                        Some(item) => item,
                        None => return Ok(None),
                    },
                    _ => item.clone(),
                };
                all.push((key.clone(), item));
            }
            Ok(Some(Array(all)))
        }

        /// What a function asks of an object that is a text or an array here, when that answers another thing.
        fn of_object(&self, name: &str, args: &[Expr], value: &Value) -> Result<Option<Value>> {
            #[cfg(rust_data)]
            if name.trim_start_matches('\\') == "var_export" && args.first().is_some_and(|arg| data::objects::has_case(arg, value)) {
                return Err("needs PHP (var_export() of a case of an enum)".into());
            }
            #[cfg(rust_data)]
            if let "is_array" | "is_object" | "is_string" | "is_scalar" | "is_int" | "is_numeric" | "gettype" | "get_debug_type" | "get_class" | "serialize" | "var_export" | "print_r" | "in_array" | "array_search" | "json_encode" | "(string)" | "strval" = name.trim_start_matches('\\') {
                data::objects::told_apart(name, value)?;
            }
            let Some(made) = args.first().and_then(|arg| self.made(arg)).filter(|_| *value != Null) else { return Ok(None) };
            let name = name.trim_start_matches('\\');
            Ok(match (name, made) {
                ("is_object", Made::Dates) => None,
                ("is_object", _) => Some(Bool(true)),
                ("is_string" | "is_scalar", Made::Date | Made::End) | ("is_array", Made::Collection | Made::Row) => Some(Bool(false)),
                ("gettype", Made::Date | Made::End | Made::Collection | Made::Row) => Some(text("object")),
                ("(string)" | "strval", Made::Date | Made::End) => match value {
                    Text(date) if date.get(19) == Some(&b'.') || told_with_offset(date) => Some(Text(date[..19].to_vec())),
                    _ => None,
                },
                ("json_encode", Made::Dates) if args.len() == 1 => match self.with_json_dates(&args[0], value)? {
                    Some(value) => Some(function("json_encode", vec![value])?),
                    None => return Err("needs PHP (json_encode() of dates in an array)".into()),
                },
                ("json_encode", Made::Date | Made::End) if args.len() == 1 => {
                    let date = method(&self.to_the_end(&args[0], value.clone()), &Expr::Literal(Null), "toJSON", Vec::new())?;
                    Some(function("json_encode", vec![date])?)
                }
                ("json_encode" | "serialize" | "var_export" | "get_debug_type" | "get_class" | "print_r", Made::Date | Made::End | Made::Dates) | ("serialize" | "var_export" | "get_debug_type" | "get_class" | "print_r", Made::Collection) => {
                    return Err(format!("needs PHP ({name}() of an object that the evaluator has as its value)").into());
                }
                _ => None,
            })
        }

        fn is_noted(&self, name: &str, note: &str) -> bool {
            self.locals.iter().any(|(local, _)| local.strip_suffix(note) == Some(name))
        }

        /// Whether an expression makes a collection that no variable has.
        fn makes_collection(&self, expression: &Expr) -> bool {
            const NEW: [&str; 32] = [
                "chunk", "collapse", "combine", "concat", "countBy", "diff", "except", "filter", "flatMap", "flatten", "flip", "groupBy", "intersect", "keyBy", "keys", "map", "mapWithKeys", "merge", "only", "pluck", "reject", "reverse",
                "skip", "slice", "sort", "sortBy", "sortByDesc", "take", "unique", "values", "where", "whereIn",
            ];
            match expression {
                Expr::Call(..) | Expr::Static(..) => self.made(expression) == Some(Made::Collection),
                Expr::Method(object, name, ..) => self.made(object) == Some(Made::Collection) && (NEW.contains(&name.as_str()) || language::changes_collection(name) && self.makes_collection(object)),
                _ => false,
            }
        }

        /// Whether PHP counts on from a key that these functions took out of the array, which the value here doesn't tell.
        fn lost_keys(expression: &Expr) -> bool {
            match expression {
                Expr::Method(object, name, ..) => matches!(name.as_str(), "except" | "intersect" | "unique") || matches!(name.as_str(), "each" | "tap" | "when" | "unless") && Self::lost_keys(object),
                Expr::Call(name, args) => name == "array_intersect" || name == "collect" && args.first().is_some_and(Self::lost_keys),
                _ => false,
            }
        }

        /// Whether the items of a collection are collections, which are arrays here.
        fn holds_collections(&self, expression: &Expr) -> bool {
            const KEEPS: [&str; 46] = ["collect", "concat", "diff", "diffAssoc", "diffKeys", "each", "except", "filter", "forPage", "intersect", "intersectByKeys", "keyBy", "merge", "nth", "only", "pad", "prepend", "push", "put", "reject", "replace", "reverse", "shuffle", "skip", "skipUntil", "skipWhile", "slice", "sort", "sortBy", "sortByDesc", "sortDesc", "sortKeys", "sortKeysDesc", "take", "takeUntil", "takeWhile", "tap", "union", "unique", "uniqueStrict", "unless", "values", "when", "where", "whereNotNull", "whereNull"];
            let Expr::Method(object, name, ..) = expression else { return false };
            matches!(name.as_str(), "chunk" | "chunkWhile" | "groupBy" | "mapToGroups" | "partition" | "sliding" | "split" | "splitIn" | "zip") && self.made(object) == Some(Made::Collection)
                || KEEPS.contains(&name.as_str()) && self.holds_collections(object)
        }

        /// `$items->push(1)`: PHP changes the collection, which is the same one for each variable that has it.
        fn change_collection(&mut self, object: &Expr, name: &str, args: &[Expr]) -> Result<Option<Value>> {
            // `$items->push(1)->push(2)` changes the one of `$items`.
            let mut place = object;
            while let Expr::Method(inner, method, ..) = place {
                if !language::changes_collection(method) && !matches!(method.as_str(), "each" | "tap" | "ensure") {
                    return Ok(None);
                }
                place = inner;
            }
            let of_model = matches!(place, Expr::Property(owner, ..) if !matches!(&**owner, Expr::Variable(this) if this == "this"));
            if !matches!(place, Expr::Variable(this) if this != "this") && !matches!(place, Expr::Property(..) | Expr::Index(..)) {
                return Ok(None);
            }
            // The evaluator's own, as a query, are arrays too.
            let is_collection = |value: &Value| matches!(value, Array(items) if !matches!(items.as_slice(), [(Text(key), _)] if key.starts_with(b"__")));
            let own = matches!(place, Expr::Variable(name) if self.is_noted(name, OWN));
            if !is_collection(&self.eval(place)?) {
                return Ok(None);
            }
            let Array(items) = self.eval(object)? else { return Ok(None) };
            let given = self.eval_named(args, &format!("Collection::{name}"))?;
            let next = self.next_key(place);
            let before = Array(items);
            let Array(items) = &before else { unreachable!() };
            if matches!(name, "push" | "add" | "put") && next > integer(&append_key(&before)?) {
                return Err(format!("->{name}() after the last item of the collection went").into());
            }
            let Some((answer, after)) = language::changing_collection(items, name, &given)? else { return Ok(None) };
            if after != before {
                if !own {
                    STATE.with_borrow_mut(|state| state.moved.push((before.clone(), false)));
                }
                if !of_model {
                    self.assign(place, after.clone())?;
                }
                // PHP counts on from the last key that there was.
                if matches!(name, "forget" | "pull" | "put") {
                    if let Some(next) = next.max(integer(&append_key(&before)?)).filter(|next| Some(*next) > append_key(&after).ok().as_ref().and_then(integer)) {
                        self.keep_next_key(place, next)?;
                    }
                }
            }
            if let Expr::Variable(name) = place {
                self.locals.retain(|(local, _)| ![MADE, OWN, SENT].iter().any(|note| local.strip_suffix(note) == Some(name)));
                self.locals.push((format!("{name}{MADE}"), Int(Made::Collection as i64)));
                if own {
                    self.locals.push((format!("{name}{OWN}"), Null));
                }
            }
            Ok(Some(answer.unwrap_or(after)))
        }

        /// Gives the collections of the test what the step changed in them.
        #[cfg(rust_data)]
        fn give_back(&self, collections: &[u64]) {
            let moved: Vec<Value> = STATE.with_borrow(|state| state.moved.iter().filter(|(value, _)| matches!(value, Array(_))).map(|(value, _)| value.clone()).collect());
            let keeps_a_key = self.locals.iter().any(|(name, _)| name.ends_with(NEXT_KEY));
            let given = self.locals.iter().find(|(name, _)| name == "args").map(|(_, given)| given);
            for before in &moved {
                let place = given.and_then(|given| if let Array(given) = given { given.iter().position(|(_, value)| value == before) } else { None });
                let after = place.and_then(|place| self.locals.iter().find(|(name, _)| *name == format!("value{place}"))).map(|(_, value)| value);
                let known = moved.len() == 1 && !keeps_a_key;
                data::objects::changed_collection(collections, before, after.filter(|after| known && *after != before));
            }
        }

        /// Whether a method like addDay() changes the date that an expression gives, or makes another one. None: nothing says.
        fn changes(&self, date: &Expr) -> Option<bool> {
            let of_laravel = || !language::constant("now() is immutable").is_some_and(|fixed| fixed.truthy());
            match date {
                Expr::Static(class, ..) | Expr::New(class, _) => match short(class) {
                    "CarbonImmutable" => Some(false),
                    "Date" => Some(of_laravel()),
                    "Carbon" => Some(true),
                    _ => None,
                },
                Expr::Call(name, _) if matches!(name.trim_start_matches('\\'), "now" | "today") => Some(of_laravel()),
                Expr::Method(_, name, ..) if name == "toImmutable" => Some(false),
                Expr::Method(_, name, ..) if name == "toMutable" => Some(true),
                Expr::Call(name, date) if name == "__clone" => self.changes(date.first()?),
                Expr::Method(date, name, ..) if name == "copy" || name == "clone" || Self::is_change(name) => self.changes(date),
                Expr::Assign(_, date) => self.changes(date),
                place => {
                    let known = self.number(place).and_then(|id| STATE.with_borrow(|state| state.dates.get(id).and_then(|date| date.changes)));
                    #[cfg(rust_data)]
                    let known = known.or_else(|| self.of_a_column(place, of_laravel));
                    known
                }
            }
        }

        /// The same of the date in a column of a model that a place has: Laravel makes those of a plain cast with the
        /// class of `now()`.
        #[cfg(rust_data)]
        fn of_a_column(&self, place: &Expr, of_laravel: impl Fn() -> bool) -> Option<bool> {
            let Expr::Property(object, column, _) = place else { return None };
            let (name, of_test, keys) = self.rooted(object)?;
            let find = |all: &[(String, Value)]| all.iter().find(|(own, _)| *own == name).map(|(_, value)| in_cell(value));
            let root = if of_test { STATE.with_borrow(|state| find(&state.this)) } else { find(&self.locals) }?;
            let object = keys.iter().try_fold(&root, |value, key| value.plain_entry(key))?;
            match data::date_cast(info(&model(object)?.class).ok()?, column)? {
                cast if cast.starts_with("immutable_") => Some(false),
                _ => Some(of_laravel()),
            }
        }

        /// The methods that change a date of Carbon, and give it back.
        fn is_change(method: &str) -> bool {
            const STARTS: [&str; 16] = ["add", "sub", "set", "startOf", "endOf", "firstOf", "lastOf", "nthOf", "next", "previous", "ceil", "floor", "round", "modify", "shiftTimezone", "utc"];
            const UNITS: [&str; 10] = ["year", "month", "day", "hour", "minute", "second", "millisecond", "microsecond", "timezone", "tz"];
            STARTS.iter().any(|start| method.starts_with(start)) || UNITS.contains(&method)
        }

        /// What a public property of a class of the application starts with, until the test gives it another value.
        fn declared(class: &str, name: &str) -> Option<Value> {
            crate::factories::SERVICE_PROPERTIES.iter().find(|(owner, property, _)| *owner == class.trim_start_matches('\\') && *property == name).and_then(|(.., value)| parse_json(value.as_bytes()))
        }

        fn is_dated(value: &Value) -> bool {
            matches!(value, Text(date) if date.len() >= 19 && date[..4].iter().all(u8::is_ascii_digit) && date[4] == b'-' && date[7] == b'-' && date[13] == b':')
        }

        /// The variable or the property of the test whose value has the place, and the keys down to it.
        fn rooted(&self, place: &Expr) -> Option<(String, bool, Vec<Value>)> {
            match place {
                Expr::Variable(name) if name != "this" => Some((name.clone(), false, Vec::new())),
                Expr::Property(object, name, _) if matches!(&**object, Expr::Variable(this) if this == "this") && !self.locals.iter().any(|(local, bound)| local == "this" && *bound != Object(u64::MAX)) => Some((name.clone(), true, Vec::new())),
                Expr::Index(array, key) => {
                    let (name, of_test, mut keys) = self.rooted(array)?;
                    keys.push(match &**key {
                        Expr::Literal(key @ (Text(_) | Int(_))) => key.clone(),
                        Expr::Variable(key) => self.locals.iter().find(|(local, _)| local == key).map(|(_, key)| in_cell(key)).filter(|key| matches!(key, Text(_) | Int(_)))?,
                        _ => return None,
                    });
                    Some((name, of_test, keys))
                }
                _ => None,
            }
        }

        fn note(places: &[(Vec<Value>, usize)]) -> Value {
            answers::list_of(places.iter().map(|(keys, id)| list![make_list(keys.clone()), Int(*id as i64)]))
        }

        /// The dates that a variable or a property of the test has.
        fn numbered(&self, name: &str, of_test: bool) -> Places {
            let (name, of_test) = &self.kept_as(name, of_test);
            let find = |all: &[(String, Value)]| all.iter().find(|(local, _)| local.strip_suffix(DATED) == Some(name)).map(|(_, note)| note.clone());
            let note = if *of_test { STATE.with_borrow(|state| find(&state.this)) } else { find(&self.locals) };
            let read = |(_, place): (Value, Value)| {
                let parts = array_items(place);
                let [(_, keys), (_, Int(id))] = parts.as_slice() else { return None };
                Some((array_items(keys.clone()).into_iter().map(|(_, key)| key).collect(), usize::try_from(*id).ok()?))
            };
            note.map(array_items).unwrap_or_default().into_iter().filter_map(read).collect()
        }

        /// The dates of a variable that a closure takes by reference are where its value is, for both.
        fn kept_as(&self, name: &str, of_test: bool) -> (String, bool) {
            let cell = if of_test { None } else { self.locals.iter().find(|(local, _)| local == name).and_then(|(_, held)| cell_of(held)) };
            cell.map_or_else(|| (name.to_owned(), of_test), |at| (format!("{CELL} {at}"), true))
        }

        fn keep_numbers(&mut self, name: &str, of_test: bool, places: &[(Vec<Value>, usize)]) {
            let (name, of_test) = &self.kept_as(name, of_test);
            let put = |all: &mut Vec<(String, Value)>| {
                all.retain(|(local, _)| local.strip_suffix(DATED) != Some(name));
                if !places.is_empty() {
                    all.push((format!("{name}{DATED}"), Self::note(places)));
                }
            };
            if *of_test { STATE.with_borrow_mut(|state| put(&mut state.this)) } else { put(&mut self.locals) }
        }

        fn number(&self, place: &Expr) -> Option<usize> {
            let (name, of_test, keys) = self.rooted(place)?;
            self.numbered(&name, of_test).into_iter().find(|(own, _)| *own == keys).map(|(_, id)| id)
        }

        /// Whether the date of a place that a method changed stops at the last moment of its second.
        fn ends(&self, place: &Expr) -> Option<bool> {
            let id = self.number(place)?;
            STATE.with_borrow(|state| state.dates.get(id).and_then(|date| date.end))
        }

        fn new_date(date: &[u8], changes: Option<bool>, shared: bool) -> usize {
            STATE.with_borrow_mut(|state| {
                state.dates.push(Dated { text: date.to_vec(), end: None, changes, shared, lost: false, handle: None });
                state.dates.len() - 1
            })
        }

        /// What an expression gave that doesn't say which date it is: it may be any of those with the same text.
        fn may_be(text: &[u8]) {
            STATE.with_borrow_mut(|state| state.dates.iter_mut().filter(|date| date.text == text).for_each(|date| date.shared = true));
        }

        /// What an expression gave, after others that come later in the same call or array: they may have changed it.
        fn is_now(&self, expression: &Expr, value: &mut Value) {
            if let (Text(_), Some(id)) = (&*value, self.date_of(expression)) {
                *value = Text(STATE.with_borrow(|state| state.dates[id].text.clone()));
            }
        }

        /// The dates of a value under these keys.
        fn below(places: &[(Vec<Value>, usize)], key: &Value) -> Places {
            places.iter().filter(|(keys, _)| keys.first() == Some(key)).map(|(keys, id)| (keys[1..].to_vec(), *id)).collect()
        }

        /// Gives a number to each date of a value that has none, whose origin nothing says.
        fn number_all(value: &Value, keys: &mut Vec<Value>, changes: Option<bool>, places: &mut Places) {
            match value {
                value @ Text(date) if Self::is_dated(value) && !places.iter().any(|(own, _)| own == keys) => {
                    Self::may_be(date);
                    let id = Self::new_date(date, changes, true);
                    places.push((keys.clone(), id));
                }
                // The evaluator's own are no arrays of the test.
                Array(items) if !matches!(items.as_slice(), [(Text(key), _)] if key.starts_with(b"__")) => {
                    for (key, item) in items {
                        keys.push(key.clone());
                        Self::number_all(item, keys, changes, places);
                        keys.pop();
                    }
                }
                _ => {}
            }
        }

        /// The dates of an argument that comes from a function of the framework: only its type says what they are.
        fn unknown(value: &Value, param: &Param) -> Places {
            let changes = match short(param.kind.trim_start_matches('?')) {
                "CarbonImmutable" | "DateTimeImmutable" => Some(false),
                "Carbon" => Some(true),
                _ => None,
            };
            let mut places = Vec::new();
            Self::number_all(value, &mut Vec::new(), changes, &mut places);
            places
        }

        /// Whether an expression makes a date that nothing else has.
        fn is_fresh(&self, date: &Expr) -> bool {
            match date {
                Expr::Static(..) => self.changes(date).is_some(),
                Expr::New(..) | Expr::Literal(_) => true,
                Expr::Call(name, _) => matches!(name.trim_start_matches('\\'), "now" | "today" | "__clone"),
                Expr::Method(_, name, ..) if matches!(name.as_str(), "copy" | "clone" | "toImmutable" | "toMutable") => true,
                Expr::Method(date, name, ..) if Self::is_change(name) => self.changes(date) == Some(false) || self.is_fresh(date),
                _ => false,
            }
        }

        /// The number of the date that an expression gave, when it is the one of a place.
        fn date_of(&self, expression: &Expr) -> Option<usize> {
            match expression {
                Expr::Assign(target, _) => self.number(target),
                Expr::Method(date, name, ..) if Self::is_change(name) && self.changes(date) == Some(true) => self.date_of(date),
                place => self.number(place),
            }
        }

        /// The dates of the value that an expression gave: those of its places, and a number for each that has none.
        fn dates_in(&mut self, expression: &Expr, value: &Value) -> Places {
            if !matches!(value, Text(_) | Array(_)) {
                return Vec::new();
            }
            if let (Expr::Array(written), Array(items)) = (expression, value) {
                if written.len() == items.len() && !written.iter().any(|(_, _, spread)| *spread) {
                    let mut places = Vec::new();
                    for ((_, item, _), (key, value)) in written.iter().zip(items) {
                        places.extend(self.dates_in(item, value).into_iter().map(|(mut keys, id)| {
                            keys.insert(0, key.clone());
                            (keys, id)
                        }));
                    }
                    return places;
                }
            }
            let place = if let Expr::Assign(target, _) = expression { target } else { expression };
            if let Some((name, of_test, keys)) = self.rooted(place) {
                let mut all = self.numbered(&name, of_test);
                let before = all.len();
                let mut at = keys.clone();
                Self::number_all(value, &mut at, None, &mut all);
                if all.len() != before {
                    self.keep_numbers(&name, of_test, &all);
                }
                return all.into_iter().filter(|(own, _)| own.starts_with(&keys)).map(|(own, id)| (own[keys.len()..].to_vec(), id)).collect();
            }
            match value {
                Text(_) if !Self::is_dated(value) => Vec::new(),
                Text(date) => {
                    let id = self.date_of(expression).unwrap_or_else(|| {
                        let fresh = self.is_fresh(expression);
                        if !fresh {
                            Self::may_be(date);
                        }
                        Self::new_date(date, self.changes(expression), !fresh)
                    });
                    vec![(Vec::new(), id)]
                }
                _ => {
                    let mut places = Vec::new();
                    Self::number_all(value, &mut Vec::new(), None, &mut places);
                    places
                }
            }
        }

        /// The dates of the variable that an assignment changes only in part.
        fn kept_dates(&self, target: &Expr) -> Places {
            let array = if let Expr::Append(array) = target { array } else { target };
            let Some((name, of_test, keys)) = self.rooted(array) else { return Vec::new() };
            let whole = !matches!(target, Expr::Append(_));
            self.numbered(&name, of_test).into_iter().filter(|(own, _)| !whole || !own.starts_with(&keys)).collect()
        }

        /// The dates of what an assignment gave to its target, beside those that its variable had in other places.
        fn hold_dates(&mut self, target: &Expr, dates: Places, mut kept: Places) {
            if let Expr::Array(parts) = target {
                for (position, (key, part, _)) in parts.iter().enumerate() {
                    let key = match key {
                        Some(Expr::Literal(key)) => key.clone(),
                        Some(_) => continue,
                        None => Int(position as i64),
                    };
                    self.hold_dates(part, Self::below(&dates, &key), Vec::new());
                }
                return;
            }
            let (array, appended) = if let Expr::Append(array) = target { (&**array, true) } else { (target, false) };
            let Some((name, of_test, mut keys)) = self.rooted(array) else {
                // A property of an object, or a place whose key takes work: whoever reads it there has the date too.
                STATE.with_borrow_mut(|state| dates.iter().for_each(|(_, id)| state.dates[*id].shared = true));
                return;
            };
            if appended {
                let Ok(Array(items)) = self.value_of(array) else { return };
                let Some((last, _)) = items.last() else { return };
                keys.push(last.clone());
            }
            kept.extend(dates.into_iter().map(|(own, id)| ([keys.clone(), own].concat(), id)));
            self.keep_numbers(&name, of_test, &kept);
        }

        /// An argument that something else may keep: what its dates are is no longer only of their places.
        fn share(&self, arg: &Expr) {
            if let Expr::Array(items) = arg {
                return items.iter().for_each(|(_, item, _)| self.share(item));
            }
            let place = if let Expr::Named(_, arg) = arg { arg } else { arg };
            let ids: Vec<usize> = match self.rooted(place) {
                Some((name, of_test, keys)) => self.numbered(&name, of_test).into_iter().filter(|(own, _)| own.starts_with(&keys)).map(|(_, id)| id).collect(),
                None => self.date_of(place).into_iter().collect(),
            };
            STATE.with_borrow_mut(|state| ids.into_iter().for_each(|id| state.dates[id].shared = true));
        }

        /// What a place has now: a method may have changed its dates through another that has them.
        fn as_it_is(&self, place: &Expr, value: &mut Value) -> Result<()> {
            fn at<'a>(value: &'a mut Value, keys: &[Value]) -> Option<&'a mut Value> {
                let Some((key, keys)) = keys.split_first() else { return Some(value) };
                let Array(items) = value else { return None };
                at(&mut items.iter_mut().find(|(own, _)| own == key)?.1, keys)
            }
            if !matches!(value, Text(_) | Array(_)) {
                return Ok(());
            }
            /// Whether the value has a date whose text a method changed elsewhere, but where the places say which one it is.
            fn has(value: &Value, moved: &[(Value, bool)], sure: &[Vec<Value>], keys: &mut Vec<Value>) -> bool {
                match value {
                    Text(_) => !sure.contains(keys) && moved.iter().any(|(date, _)| date == value),
                    Array(items) => items.iter().any(|(key, item)| {
                        keys.push(key.clone());
                        let found = has(item, moved, sure, keys);
                        keys.pop();
                        found
                    }),
                    _ => false,
                }
            }
            let mut sure = Vec::new();
            if let Some((name, of_test, keys)) = self.rooted(place) {
                for (own, id) in self.numbered(&name, of_test).into_iter().filter(|(own, _)| own.starts_with(&keys)) {
                    let Some(date) = STATE.with_borrow(|state| state.dates.get(id).cloned()) else { continue };
                    if date.lost {
                        return Err(format!("needs PHP (whether a method changed the date of ${name})").into());
                    }
                    let own = own[keys.len()..].to_vec();
                    if let Some(slot @ Text(_)) = at(value, &own) {
                        *slot = Text(date.text);
                    }
                    if !date.shared {
                        sure.push(own);
                    }
                }
            }
            // A model makes its dates again each time.
            let of_model = matches!(place, Expr::Property(owner, ..) if !matches!(&**owner, Expr::Variable(this) if this == "this") && {
                let owner = match &**owner {
                    Expr::Variable(name) => self.locals.iter().find(|(local, _)| local == name).map(|(_, owner)| in_cell(owner)),
                    Expr::Property(of, name, _) if matches!(&**of, Expr::Variable(this) if this == "this") => STATE.with_borrow(|state| state.this.iter().find(|(key, _)| key == name).map(|(_, owner)| owner.clone())),
                    _ => None,
                };
                owner.is_some_and(|owner| is_model(&owner))
            });
            if !of_model && STATE.with_borrow(|state| !state.moved.is_empty() && has(value, &state.moved, &sure, &mut Vec::new())) {
                return Err("needs PHP (a method changed a date that this may be)".into());
            }
            Ok(())
        }

        /// `$date->addDay()` changes the date that `$date` has, for all that have the same one.
        fn note_change(&mut self, object: &Expr, method: &str, before: &Value, after: &Value) {
            let (Text(old), Text(new)) = (before, after) else { return };
            if !old.first().is_some_and(u8::is_ascii_digit) || !Self::is_dated(after) || !Self::is_change(method) {
                return;
            }
            let ends = method.starts_with("endOf");
            if before == after && !ends && !method.starts_with("startOf") {
                return;
            }
            let object = if let Expr::Assign(target, _) = object { target } else { object };
            if self.changes(object) == Some(false) {
                return;
            }
            let id = match self.date_of(object) {
                Some(id) => id,
                None if self.rooted(object).is_some() => match self.dates_in(object, before).into_iter().find(|(keys, _)| keys.is_empty()) {
                    Some((_, id)) => id,
                    None => return,
                },
                // An item whose key takes work, or what a call gave: nothing says who else has it. A model makes its
                // dates again each time.
                None => {
                    if before != after && !matches!(object, Expr::Property(..)) && !self.is_fresh(object) {
                        Self::may_be(old);
                        self.may_have_changed(before, false);
                    }
                    return;
                }
            };
            let Some(date) = STATE.with_borrow(|state| state.dates.get(id).cloned()) else { return };
            if date.changes != Some(true) {
                if before != after || ends {
                    STATE.with_borrow_mut(|state| state.dates[id].lost = true);
                    self.may_have_changed(before, matches!(object, Expr::Property(..)));
                }
                return;
            }
            if date.shared && before != after {
                self.may_have_changed(before, matches!(object, Expr::Property(..)));
            }
            let end = if ends { true } else if method.starts_with("startOf") || method == "setTime" { false } else { self.made(object) == Some(Made::End) };
            STATE.with_borrow_mut(|state| {
                state.dates[id].text = new.clone();
                state.dates[id].end = Some(end);
            });
            #[cfg(rust_data)]
            if let Some(handle) = date.handle {
                data::objects::moved(handle, new, end);
            }
        }

        /// Something that has no number for a date may have it: who reads this text later needs PHP.
        fn may_have_changed(&self, before: &Value, of_case: bool) {
            STATE.with_borrow_mut(|state| state.moved.push((before.clone(), of_case)));
            #[cfg(rust_data)]
            data::objects::changed(before);
        }

        /// The dates of a value that a step gets, by the objects that the test has for them.
        #[cfg(rust_data)]
        fn taken(value: &Value) -> Places {
            fn within(value: &Value, keys: &mut Vec<Value>, places: &mut Places) {
                match value {
                    Object(handle) => {
                        if let Some(date) = data::objects::date(value) {
                            let id = STATE.with_borrow_mut(|state| {
                                state.dates.iter().position(|one| one.handle == Some(*handle)).unwrap_or_else(|| {
                                    let end = Some(data::objects::is_end(value));
                                    state.dates.push(Dated { text: date.into_bytes(), end, changes: data::objects::changes(value), shared: false, lost: false, handle: Some(*handle) });
                                    state.dates.len() - 1
                                })
                            });
                            places.push((keys.clone(), id));
                        }
                    }
                    Array(items) => {
                        for (key, item) in items {
                            keys.push(key.clone());
                            within(item, keys, places);
                            keys.pop();
                        }
                    }
                    _ => {}
                }
            }
            let mut places = Vec::new();
            within(value, &mut Vec::new(), &mut places);
            places
        }

        /// What a step gives, where a date that a place of it has stays the same object for the test.
        #[cfg(rust_data)]
        fn hand(value: Value, places: Places) -> Value {
            fn at(value: Value, keys: &[Value], id: usize) -> Value {
                match (keys.split_first(), value) {
                    (None, new @ Object(_)) if data::objects::date(&new).is_some() => STATE.with_borrow_mut(|state| {
                        let date = &mut state.dates[id];
                        match date.handle {
                            Some(handle) => Object(handle),
                            None => {
                                data::objects::noted(&new, date.changes);
                                if let Object(handle) = new {
                                    date.handle = Some(handle);
                                }
                                new
                            }
                        }
                    }),
                    (Some((key, keys)), Array(items)) => Array(items.into_iter().map(|(own, item)| if own == *key { (own, at(item, keys, id)) } else { (own, item) }).collect()),
                    (_, value) => value,
                }
            }
            places.into_iter().fold(value, |value, (keys, id)| at(value, &keys, id))
        }

        fn assign(&mut self, target: &Expr, value: Value) -> Result<()> {
            // Another array may have its dates at other places.
            if let (Array(_), Some((name, of_test, keys))) = (&value, self.rooted(target)) {
                let dates = self.numbered(&name, of_test);
                STATE.with_borrow_mut(|state| dates.iter().filter(|(own, _)| keys.is_empty() && !own.is_empty()).for_each(|(_, id)| state.dates[*id].shared = true));
            }
            #[cfg(rust_data)]
            if let Expr::Variable(name) = target {
                data::objects::wrote(name);
            }
            match target {
                Expr::Variable(name) if name != "this" => {
                    self.keep_numbers(name, false, &[]);
                    self.locals.retain(|(local, _)| ![MADE, OWN, SENT].iter().any(|note| local.strip_suffix(note) == Some(name)));
                    self.locals.retain(|(local, _)| !(local.ends_with(NEXT_KEY) && local.strip_prefix(name.as_str()).is_some_and(|rest| rest.starts_with('['))));
                    match self.locals.iter_mut().find(|(local, _)| local == name) {
                        Some((_, held)) if cell_of(held).is_some() => write_cell(held, value),
                        Some(entry) => entry.1 = value,
                        None => self.locals.insert(0, (name.clone(), value)),
                    }
                    Ok(())
                }
                Expr::Property(object, name, _) if name.contains("::$") || self.eval(object)? == Object(u64::MAX) => {
                    let name = &language::static_name(name)?;
                    STATE.with_borrow_mut(|state| {
                        state.this.retain(|(key, _)| key.strip_suffix(DATED) != Some(name));
                        events::put(&mut state.this, name, value);
                    });
                    Ok(())
                }
                Expr::Property(object, name, _) => {
                    let read = matches!(&**object, Expr::Property(..));
                    let object = self.eval(object)?;
                    // PHP keeps the object that a cast gave, and saves the model with what changes in it.
                    if read && plain_object(&object).is_some_and(|(class, _)| laravel_data::class_of(&class).is_some()) {
                        return Err(format!("needs PHP (->{name} = of the data of a model)").into());
                    }
                    if set_property(&object, name, value.clone()) {
                        return Ok(());
                    }
                    if events::set_property(&object, name, value.clone())? {
                        return Ok(());
                    }
                    if is_model(&object) {
                        method(&object, target, "forceFill", vec![array![name.as_str() => value]])?;
                        return Ok(());
                    }
                    if object == Null {
                        return Err(exception_of("Error", &format!("Attempt to assign property \"{name}\" on null")));
                    }
                    Err(format!("->{name} = of {}", shown(&object)).into())
                }
                // `$model->{$column} = $value`.
                Expr::DynamicProperty(object, member, nullsafe) => {
                    let name = string(&self.eval(member)?)?;
                    self.assign(&Expr::Property(object.clone(), name, *nullsafe), value)
                }
                Expr::Append(array) => {
                    // An array that isn't there yet starts here.
                    let mut current = match self.set_or_null(array)? {
                        Null => Array(Vec::new()),
                        current => current,
                    };
                    // An object stays the same one for all that have it.
                    if let Some(mut storage) = array_object(&current) {
                        append(&mut storage, value)?;
                        set_property(&current, "storage", storage);
                        return Ok(());
                    }
                    match self.next_key(array) {
                        Some(i64::MAX) => return Err("the next key of an array that lost some".into()),
                        Some(next) => {
                            let after = append_key(&current)?;
                            current.put(if integer(&after) > Some(next) { after } else { Int(next) }, value)?;
                        }
                        None => append(&mut current, value)?,
                    }
                    self.assign_within(array, current, Some(array))
                }
                Expr::Index(array, index) => {
                    let index = self.eval(index)?;
                    // An array that isn't there yet starts here.
                    let mut current = match self.set_or_null(array)? {
                        Null => Array(Vec::new()),
                        current => current,
                    };
                    if let Some(mut storage) = array_object(&current) {
                        put_key(&mut storage, index, value)?;
                        set_property(&current, "storage", storage);
                        return Ok(());
                    }
                    put_key(&mut current, index, value)?;
                    self.assign_within(array, current, Some(target))
                }
                // [$a, $b] = ..., ['name' => $name] = ...: PHP warns of a missing key, which fails the test.
                Expr::Array(parts) if parts.iter().all(|(_, _, spread)| !spread) && matches!(value, Array(_)) => {
                    for (position, (key, part, _)) in parts.iter().enumerate().filter(|(_, (_, part, _))| !matches!(part, Expr::Skipped)) {
                        let key = match key {
                            Some(key) => self.eval(key)?,
                            None => Int(position as i64),
                        };
                        let item = entry(&value, &key)?.cloned().ok_or_else(|| format!("no key {} to take", shown(&key)))?;
                        self.assign(part, item)?;
                    }
                    Ok(())
                }
                _ => Err("an assignment to something other than a variable, $this->property or an element".into()),
            }
        }

        /// `$request['page']` or `$request->data()` of a request whose values went as text, or what was kept of them.
        fn is_in_an_address(&self, expression: &Expr) -> bool {
            let is_request = |of: &Expr| matches!(of, Expr::Variable(name) if self.locals.iter().any(|(local, value)| local == name && is_untyped_request(&in_cell(value))));
            match expression {
                Expr::Variable(name) => self.is_noted(name, SENT),
                Expr::Index(of, _) => is_request(of) || self.is_in_an_address(of),
                Expr::Method(of, name, args, _) => name == "data" && args.is_empty() && is_request(of),
                Expr::Binary("??", one, other) => self.is_in_an_address(one) || self.is_in_an_address(other),
                Expr::Ternary(one, chosen, other) => self.is_in_an_address(chosen.as_deref().unwrap_or(one)) || self.is_in_an_address(other),
                Expr::Assign(_, given) | Expr::Named(_, given) => self.is_in_an_address(given),
                _ => false,
            }
        }

        /// What the variables of this target have now came from such a request.
        fn note_sent(&mut self, target: &Expr) {
            match target {
                Expr::Variable(name) if !self.is_noted(name, SENT) => self.locals.push((format!("{name}{SENT}"), Null)),
                Expr::Array(parts) => parts.iter().for_each(|(_, part, _)| self.note_sent(part)),
                _ => {}
            }
        }

        /// Whether two values are the same one, as === tells it, when neither lost a type that decides it.
        fn identical(&self, asked: &str, left_of: &Expr, left: &Value, right_of: &Expr, right: &Value) -> Result<bool> {
            let same = match (self.is_in_an_address(left_of), self.is_in_an_address(right_of)) {
                (true, false) => language::typeless(left, right),
                (false, true) => language::typeless(right, left),
                (true, true) if left == right && language::has_doubt(left) => None,
                _ => Some(left == right),
            };
            same.ok_or_else(|| language::lost_type(asked))
        }

        /// What a function of PHP that sees the type of a value says of one that an address has.
        fn of_sent(&self, name: &str, sources: &[Expr], args: &[Value]) -> Result<Option<Value>> {
            let name = name.trim_start_matches('\\');
            match (name, args) {
                ("expect", [value]) if self.is_in_an_address(&sources[0]) => return Ok(Some(language::expect(value, false, true))),
                ("in_array" | "array_search", [needle, Array(items), strict]) if strict.truthy() => {
                    let is_sent = |at: usize, named: &str| {
                        let is_it = |own: usize, source: &Expr| if let Expr::Named(name, _) = source { name == named } else { own == at };
                        sources.iter().enumerate().any(|(own, source)| is_it(own, source) && self.is_in_an_address(source))
                    };
                    let sent = (is_sent(0, "needle"), is_sent(1, "haystack"));
                    let same = |item: &Value| match sent {
                        (true, true) => (item != needle || !language::has_doubt(item)).then_some(item == needle),
                        (true, false) => language::typeless(needle, item),
                        (false, true) => language::typeless(item, needle),
                        _ => Some(item == needle),
                    };
                    // array_search() gives the first one.
                    let known = if name == "in_array" {
                        language::is_sure(items.iter().map(|(_, item)| same(item)))
                    } else {
                        items.iter().map(|(_, item)| same(item)).find(|answer| *answer != Some(false)) != Some(None)
                    };
                    if !known {
                        return Err(language::lost_type(name));
                    }
                }
                ("is_int" | "is_integer" | "is_long" | "is_float" | "is_double" | "is_string" | "is_bool" | "is_numeric" | "gettype" | "get_debug_type", [value]) if self.is_in_an_address(&sources[0]) => {
                    let answers: Vec<Value> = language::readings(value).into_iter().map(|one| function(name, vec![one])).collect::<Result<_>>()?;
                    if answers.iter().any(|answer| *answer != answers[0]) {
                        return Err(language::lost_type(name));
                    }
                }
                _ => {}
            }
            Ok(None)
        }

        /// What is before `??`: null also for a variable that no statement has set yet, and for a property or an item of null.
        fn set_or_null(&mut self, expression: &Expr) -> Result<Value> {
            let (Expr::Property(object, ..) | Expr::Index(object, _)) = expression else {
                return match expression {
                    Expr::Variable(name) if name != "this" && !self.locals.iter().any(|(local, _)| local == name) => Ok(Null),
                    other => self.eval(other),
                };
            };
            let whole = self.set_or_null(object)?;
            if whole == Null {
                return Ok(Null);
            }
            if reads(object) {
                return match (self.eval(expression), expression) {
                    // A property that the test hasn't set yet.
                    (Err(error), Expr::Property(_, name, _)) if whole == Object(u64::MAX) && error.to_string() == format!("$this->{name} is not set") => Ok(Null),
                    // Past the end of a text is not set either, nor is a key that the array lacks.
                    (Err(error), _) if is_unset(&*error) => Ok(Null),
                    (value, _) => value,
                };
            }
            // A call before it runs once.
            const HELD: &str = "\0before ??";
            self.locals.push((HELD.to_owned(), whole));
            let held = Box::new(Expr::Variable(HELD.to_owned()));
            let value = self.eval(&match expression {
                Expr::Property(_, name, nullsafe) => Expr::Property(held, name.clone(), *nullsafe),
                Expr::Index(_, index) => Expr::Index(held, index.clone()),
                other => other.clone(),
            });
            self.locals.retain(|(name, _)| name != HELD);
            match value {
                Err(error) if is_unset(&*error) => Ok(Null),
                value => value,
            }
        }

        fn eval(&mut self, expression: &Expr) -> Result<Value> {
            let value = self.signed(expression);
            // Who asks here may read its size.
            if let Some(only) = language::only_sign(&value) { Err(only.to_string().into()) } else { value }
        }

        /// The same for what reads only the sign of strcmp(), or gives on what it gets: the error is an OnlySign then.
        fn signed(&mut self, expression: &Expr) -> Result<Value> {
            if matches!(expression, Expr::Method(..) | Expr::Property(..) | Expr::DynamicProperty(..) | Expr::Index(..)) {
                CUT.set(0);
            }
            let changes = || STATE.with_borrow(|state| state.moved.len());
            let before = changes();
            // A method that only reads the collection leaves it to its variable.
            let own = match expression {
                Expr::Method(object, name, args, _) => match &**object {
                    Expr::Variable(variable) if self.is_noted(variable, OWN) && !matches!(name.as_str(), "each" | "tap" | "pipe" | "ensure") && !name.starts_with("when") && !name.starts_with("unless") => {
                        let mut read = Vec::new();
                        args.iter().for_each(|arg| collect_variables(arg, &mut read));
                        (!read.contains(variable)).then_some(variable)
                    }
                    _ => None,
                },
                _ => None,
            };
            let value = self.value_of(expression);
            if let Some(name) = own.filter(|name| !self.is_noted(name, OWN)) {
                self.locals.push((format!("{name}{OWN}"), Null));
            }
            if let Some(only) = language::only_sign(&value) {
                // Any other function got it from a callback of its own.
                let gives = match expression {
                    Expr::Call(name, _) => matches!(name.trim_start_matches('\\'), "strcmp" | "strncmp" | "substr_compare"),
                    Expr::Method(..) | Expr::Static(..) | Expr::New(..) | Expr::NewDynamic(..) | Expr::Anonymous(..) => false,
                    _ => true,
                };
                if !gives {
                    return Err(only.to_string().into());
                }
            }
            let mut value = value?;
            if let Some(only) = language::read_unsized(&value) {
                return Err(only.into());
            }
            let is_place = matches!(expression, Expr::Variable(_) | Expr::Property(..) | Expr::Index(..));
            if is_place {
                self.as_it_is(expression, &mut value)?;
            }
            if is_loose(&value) {
                if is_place {
                    return Err("needs PHP (an object that no code of PHP gave to who has it)".into());
                }
                value = as_object(value);
            }
            // A collection that a function changed as it ran may be what it gives.
            if matches!(value, Array(_)) {
                if STATE.with_borrow(|state| state.moved.iter().skip(if is_place { 0 } else { before }).any(|(changed, _)| *changed == value)) {
                    return Err("needs PHP (a method changed a collection that this may be)".into());
                }
            }
            Ok(value)
        }

        fn value_of(&mut self, expression: &Expr) -> Result<Value> {
            if let Some((facade, read, args)) = translated_fake(expression) {
                let args = self.eval_named(args, &format!("{facade}::{read}"))?;
                return fake_call(facade, &read, &args);
            }
            Ok(match expression {
                Expr::Literal(value) => value.clone(),
                // The object that `->call($object)` binds, or the test.
                Expr::Variable(name) if name == "this" => self.locals.iter().find(|(local, _)| local == "this").map_or(Object(u64::MAX), |(_, value)| value.clone()),
                Expr::Variable(name) => {
                    let value = self.locals.iter().find(|(local, _)| local == name).map(|(_, value)| in_cell(value)).ok_or_else(|| format!("${name} is not given to the step"))?;
                    if let Array(_) = value {
                        self.locals.retain(|(local, _)| local.strip_suffix(OWN) != Some(name));
                    }
                    value
                }
                Expr::Array(items) => {
                    let mut array = Array(Vec::new());
                    for (key, written, spread) in items {
                        let value = self.eval(written)?;
                        match (key, spread) {
                            (Some(key), _) => put_key(&mut array, self.eval(key)?, value)?,
                            (None, true) => {
                                for (key, item) in spread_items(value)? {
                                    if let Int(_) = key { append(&mut array, item)? } else { put_key(&mut array, key, item)? }
                                }
                            }
                            (None, false) => append(&mut array, value)?,
                        }
                    }
                    if let (Array(values), false) = (&mut array, items.iter().any(|(_, _, spread)| *spread)) {
                        if values.len() == items.len() {
                            values.iter_mut().zip(items).for_each(|((_, value), (_, item, _))| self.is_now(item, value));
                        }
                    }
                    array
                }
                Expr::Assign(target, value) => {
                    let given = value;
                    #[cfg(rust_data)]
                    self.keeps_lazy(given)?;
                    let value = self.signed(given);
                    let value = match (language::only_sign(&value), &**target) {
                        (Some(only), Expr::Variable(_) | Expr::Property(..)) => language::unsized_value(only),
                        _ => value?,
                    };
                    let made = self.made(given);
                    let is_text = self.is_text(given);
                    if let (Expr::Variable(name), false) = (&**target, is_text) {
                        self.locals.retain(|(local, _)| local.strip_suffix(TEXT) != Some(name));
                    }
                    let dates = self.dates_in(given, &value);
                    let kept = self.kept_dates(target);
                    let own = matches!(value, Array(_)) && self.makes_collection(given);
                    let sent = self.is_in_an_address(given);
                    // `$data['page'] = 2` leaves the others as they were.
                    let mut place = &**target;
                    while let Expr::Index(array, _) | Expr::Append(array) = place {
                        place = array;
                    }
                    let keeps = !std::ptr::eq(place, &**target) && self.is_in_an_address(place);
                    self.assign(target, value.clone())?;
                    if sent || keeps {
                        self.note_sent(if keeps { place } else { target });
                    }
                    self.hold_dates(target, dates, kept);
                    if matches!(&**target, Expr::Variable(_)) && Self::lost_keys(given) {
                        self.keep_next_key(target, i64::MAX)?;
                    }
                    if let (Expr::Variable(name), true) = (&**target, own) {
                        self.locals.push((format!("{name}{OWN}"), Null));
                    }
                    if let (Expr::Variable(name), Some(made), true) = (&**target, made, value != Null) {
                        self.locals.push((format!("{name}{MADE}"), Int(made as i64)));
                    }
                    value
                }
                Expr::Increment(target, delta) => {
                    let before = self.eval(target)?;
                    self.assign(target, before.clone().binary("plus", Int(*delta))?)?;
                    before
                }
                Expr::Append(_) => return Err("[] outside an assignment".into()),
                Expr::Skipped => return Err("Cannot use empty array elements in arrays".into()),
                Expr::DynamicProperty(object, member, nullsafe) => {
                    let name = string(&self.eval(member)?)?;
                    let from = &**object;
                    let object = if matches!(&**object, Expr::Variable(this) if this == "this") { Object(u64::MAX) } else { self.eval(object)? };
                    if object == Object(u64::MAX) {
                        return of_this(&name).ok_or_else(|| format!("$this->{name} is not set").into());
                    }
                    if object == Null && (*nullsafe || is_cut(from)) {
                        return Ok(cut(expression));
                    }
                    if let Some((class, properties)) = plain_object(&object) {
                        #[cfg(rust_data)]
                        forms::reads(&class, &properties, &name);
                        let held = properties.into_iter().find(|(key, _)| *key == name).map(|(_, value)| value).or_else(|| Self::declared(&class, &name));
                        #[cfg(rust_data)]
                        let held = held.or_else(|| (class == support::FLUENT).then_some(Null));
                        return held.ok_or_else(|| format!("->{name} of {} is not set", short(&class)).into());
                    }
                    model_property(&object, &name)?
                }
                // match compares with ===.
                Expr::Match(subject_of, arms) => {
                    let subject = self.eval(subject_of)?;
                    #[cfg(rust_data)]
                    bindings::unread("match", &[&subject])?;
                    #[cfg(rust_data)]
                    data::objects::told_apart("match", &subject)?;
                    for (conditions, value) in arms {
                        let Some(conditions) = conditions else { continue };
                        for condition in conditions {
                            let value_of_arm = self.eval(condition)?;
                            if self.identical("match", subject_of, &subject, condition, &value_of_arm)? {
                                return self.eval(value);
                            }
                        }
                    }
                    match arms.iter().find(|(conditions, _)| conditions.is_none()) {
                        Some((_, value)) => self.eval(value)?,
                        None => return Err(format!("UnhandledMatchError: {}", shown(&subject)).into()),
                    }
                }
                Expr::Ternary(condition, then, otherwise) => {
                    let asked = condition;
                    let condition = match (self.signed(condition), then) {
                        // `$module instanceof Module ? $module->value : $module` of what may be a case or its value: the
                        // answer is known when it's the same for both.
                        #[cfg(rust_data)]
                        (Err(error), Some(then)) if matches!(&**condition, Expr::Call(name, _) if name == "__instanceof") && error.is::<data::objects::Unsure>() => {
                            return match (self.eval(then), self.eval(otherwise)) {
                                (Ok(one), Ok(other)) if one == other => Ok(one),
                                _ => Err(error),
                            };
                        }
                        (condition, Some(then)) if language::only_sign(&condition).is_some() => return self.signed(then),
                        (condition, _) => condition?,
                    };
                    match (self.holds(asked, &condition), then) {
                        (true, Some(then)) => self.signed(then)?,
                        (true, None) => condition,
                        (false, _) => self.signed(otherwise)?,
                    }
                }
                Expr::Keeping(_, body) => self.signed(body)?,
                Expr::Block(statements) => match self.run(statements)? {
                    Flow::Return(value) => value,
                    _ => Null,
                },
                Expr::InstanceOf(value, class) => {
                    let class = self.eval(class)?;
                    let named = match (plain_object(&class), model(&class)) {
                        (Some((class, _)), _) => class,
                        (_, Some(found)) => found.class,
                        _ => string(&class)?,
                    };
                    self.eval(&Expr::Call("__instanceof".into(), vec![(**value).clone(), Expr::Literal(text(named.trim_start_matches('\\')))]))?
                }
                Expr::Anonymous(class, args) => {
                    let class = language::declared(*class);
                    let given = language::constructor(&class);
                    let args = self.eval_for(args, given.as_ref(), "class@anonymous::__construct")?;
                    language::instance(&class, args, &self.locals)?
                }
                Expr::Property(object, name, nullsafe) => {
                    if let Some(value) = self.each_of(object, |item| Expr::Property(item, name.clone(), *nullsafe))? {
                        return Ok(value);
                    }
                    // An enum case is its value already: Status::Done->value, Status::Done->name.
                    if let Expr::Constant(class, case) = &**object {
                        match name.as_str() {
                            "value" => return constant(class, case),
                            "name" => return Ok(text(case)),
                            _ => {}
                        }
                    }
                    // app(Service::class)->table: a public property that only its declaration gives a value.
                    if let Expr::Call(function, args) = &**object {
                        if let ("app" | "resolve", [Expr::Constant(class, kind)]) = (function.trim_start_matches('\\'), args.as_slice()) {
                            if kind == "class" {
                                let declared = format!("{}->{name}", class.trim_start_matches('\\'));
                                if let Some((_, value)) = crate::factories::PHP_CONSTANTS.iter().find(|(known, _)| *known == declared) {
                                    doubles::unbound()?;
                                    return parse_json(value.as_bytes()).ok_or_else(|| format!("{declared} is not JSON").into());
                                }
                            }
                        }
                    }
                    // A static property is of no object, also in the method of one.
                    let declared = if name.contains("::$") { Some(language::static_name(name)?) } else { None };
                    let name = declared.as_ref().unwrap_or(name);
                    if matches!(&**object, Expr::Variable(this) if this == "this") && (name.contains("::$") || !self.locals.iter().any(|(local, _)| local == "this")) {
                        #[cfg(rust_data)]
                        if name == "app" {
                            return Ok(steps::application());
                        }
                        // One of a class of the application or of a package, which the project tells: `Telescope::$entriesQueue`.
                        if let Some(read) = Some(name).filter(|name| name.contains("::$")).and_then(|name| helper(short(name))) {
                            return read(Vec::new());
                        }
                        return match of_this(name) {
                            Some(value) => Ok(value),
                            // WithFaker of the test case, or the generator of a factory whose columns this reads.
                            None if name == "faker" => Ok(array!["__faker" => Null]),
                            None => language::static_property(name)?.ok_or_else(|| format!("$this->{name} is not set").into()),
                        };
                    }
                    let from = &**object;
                    let object = self.eval(object)?;
                    if object == Object(u64::MAX) {
                        // `$this` of a method that a trait gives to the test.
                        #[cfg(rust_data)]
                        if name == "app" {
                            return Ok(steps::application());
                        }
                        return of_this(name).ok_or_else(|| format!("$this->{name} is not set").into());
                    }
                    if object == Null && (*nullsafe || is_cut(from)) {
                        return Ok(cut(expression));
                    }
                    // `$faker->word` is `$faker->word()`, and a factory has its generator.
                    if object.plain_entry(&text("__faker")).is_some() {
                        return method(&object, expression, name, Vec::new());
                    }
                    if let (Some(Array(parts)), "faker" | "count") = (object.plain_entry(&text("__factory")), name.as_str()) {
                        return Ok(if name == "faker" { array!["__faker" => Null] } else { parts.get(3).map_or(Null, |(_, count)| count.clone()) });
                    }
                    if let Some(value) = language::expectation_property(&object, name)? {
                        return Ok(value);
                    }
                    if let Some((class, properties)) = plain_object(&object) {
                        #[cfg(rust_data)]
                        if name == "faker" && class.starts_with(data::FACTORY_OF) {
                            return Ok(array!["__faker" => Null]);
                        }
                        #[cfg(rust_data)]
                        if let Some(value) = tenancy::property(&class, name) {
                            return Ok(value);
                        }
                        #[cfg(rust_data)]
                        if let Some(headers) = forms::bag_of(&object, &class, &properties, name) {
                            return Ok(headers);
                        }
                        #[cfg(rust_data)]
                        forms::reads(&class, &properties, name);
                        if xml::is_simple(&object) {
                            return xml::simple_property(&object, name);
                        }
                        if let Some((_, value)) = properties.into_iter().find(|(key, _)| key == name) {
                            // A queue in Rust knows when the job is for: PHP has it as a date.
                            #[cfg(rust_data)]
                            if name == "delay" && matches!(value, Text(_)) && jobs::app_job(&class).is_some() {
                                data::objects::read(Some("datetime"), &value);
                            }
                            return Ok(value);
                        }
                        #[cfg(rust_data)]
                        if class == support::FLUENT {
                            return Ok(Null);
                        }
                        // One that changes after the object is made: the helper `Client->$requests`.
                        return match helper(&format!("{}->${name}", short(&class))) {
                            Some(read) => read(vec![object]),
                            None => match language::of_outlined(&class, &format!("${name}"))? {
                                Some(why) => Err(why.into()),
                                None => Self::declared(&class, name).ok_or_else(|| format!("->{name} of {} is not set", short(&class)).into()),
                            },
                        };
                    }
                    if response_of(&object).is_some() {
                        if name == "headers" {
                            return Ok(object);
                        }
                        return Err(format!("->{name} of a response").into());
                    }
                    // A backed enum's case is its value: `$case->value`.
                    if name == "value" && matches!(object, Text(_) | Int(_)) {
                        return Ok(object);
                    }
                    // A row of the query builder is an array here. An array of PHP has no properties to read.
                    if let Array(row) = &object {
                        let is_row = row.iter().all(|(column, _)| matches!(column, Text(column) if !column.starts_with(b"__")));
                        if let Some((_, value)) = row.iter().find(|(column, _)| is_row && *column == text(name)) {
                            return Ok(value.clone());
                        }
                    }
                    if let ("micro" | "microsecond", Text(_)) = (name.as_str(), &object) {
                        return time_property(&string(&self.to_the_end(from, object))?, name);
                    }
                    // The name of a case, whose enum the variable or the expression tells.
                    if let ("name", Text(_) | Int(_), Some(class)) = (name.as_str(), &object, enum_named(from, &object)) {
                        let case = crate::factories::ENUMS.iter().find(|(owner, _, value)| *owner == class && parse_json(value.as_bytes()).as_ref() == Some(&object));
                        return case.map(|(_, case, _)| text(case)).ok_or_else(|| format!("->name of a case of {}", short(&class)).into());
                    }
                    if let Text(time) = &object {
                        return time_property(&String::from_utf8_lossy(time), name);
                    }
                    model_property(&object, name)?
                }
                // A date is text to the second here, and PHP's now has its fraction.
                Expr::Method(now, name, args, _)
                    if name == "format"
                        && args.len() == 1
                        && match &**now {
                            Expr::Call(function, none) => none.is_empty() && function.trim_start_matches('\\') == "now",
                            Expr::Static(class, function, none) => none.is_empty() && function == "now" && matches!(short(class), "Date" | "Carbon" | "CarbonImmutable"),
                            _ => false,
                        } =>
                {
                    let format = strftime_of(&string(&self.eval(&args[0])?)?)?;
                    text(&clock(laravel::now().timestamp()).strftime(&format).to_string())
                }
                // The first one that a query reads one by one: PHP stops there.
                #[cfg(rust_data)]
                Expr::Method(object, name, args, nullsafe)
                    if name == "first" && args.is_empty() && matches!(&**object, Expr::Method(query, cursor, none, _) if cursor == "cursor" && none.is_empty() && self.asks_rows(query)?) =>
                {
                    let Expr::Method(query, ..) = &**object else { return Err("a cursor".into()) };
                    self.eval(&Expr::Method(query.clone(), name.clone(), Vec::new(), *nullsafe))?
                }
                Expr::Method(object, name, args, _) if is_callable_syntax(args) => {
                    let target = Box::new(Expr::Literal(self.eval(object)?));
                    callable(|given| Expr::Method(target, name.clone(), given, false))
                }
                Expr::Static(class, name, args) if is_callable_syntax(args) => callable(|given| Expr::Static(class.clone(), name.clone(), given)),
                // `expect($one)->toBe(1)->and($request['page'])`
                Expr::Method(object, name, args, _) if name == "and" && matches!(args.as_slice(), [other] if self.is_in_an_address(other)) => {
                    let (target, other) = (self.eval(object)?, self.eval(&args[0])?);
                    if !language::is_expectation(&target) {
                        return method(&target, object, name, vec![other]);
                    }
                    language::expect(&other, false, true)
                }
                Expr::Method(object, name, args, nullsafe) => {
                    if let Some(value) = self.each_of(object, |item| Expr::Method(item, name.clone(), args.clone(), *nullsafe))? {
                        return Ok(value);
                    }
                    // tap($user)->update([...]): what the method was called on, not what it gives.
                    if let Expr::Call(tap, tapped) = &**object {
                        if let ("tap", [tapped]) = (tap.trim_start_matches('\\'), tapped.as_slice()) {
                            let target = self.eval(tapped)?;
                            self.eval(&Expr::Method(Box::new(Expr::Literal(target.clone())), name.clone(), args.clone(), false))?;
                            return Ok(target);
                        }
                    }
                    if (matches!(name.as_str(), "push" | "add" | "concat") || matches!(name.as_str(), "each" | "tap" | "when" | "unless" | "pipe") && args.iter().any(|arg| matches!(arg, Expr::Lambda(..)))) && Self::lost_keys(object) {
                        return Err("the next key of a collection that lost some".into());
                    }
                    if language::changes_collection(name) {
                        if let Some(value) = self.change_collection(object, name, args)? {
                            return Ok(value);
                        }
                    }
                    // A query, a factory or an object takes the function itself; what else has one is a collection.
                    let mut known = None;
                    #[cfg(rust_data)]
                    if lambda(args) {
                        let target = self.eval(object)?;
                        let own = |value: &Value| *value == Object(u64::MAX) || plain_object(value).is_some() || tenancy::takes_function(value, name) || ["__query", "__factory", "__disk"].iter().any(|kind| value.plain_entry(&text(kind)).is_some());
                        if own(&target) {
                            let args: Vec<Value> = self.eval_args(args)?;
                            return method(&target, object, name, args);
                        }
                        known = Some(target);
                    }
                    let closure = lambda(args);
                    if closure {
                        let target = known.map_or_else(|| self.eval(object), Ok)?;
                        if target == Null && (*nullsafe || is_cut(object)) {
                            return Ok(cut(expression));
                        }
                        let target = related(target)?;
                        let function = self.eval(&args[0])?;
                        #[cfg(rust_data)]
                        if target.plain_entry(&text("__query")).is_some() {
                            return method_of_query(&target, name, &[function]);
                        }
                        if let Array(items) = &target {
                            let of_collections = self.holds_collections(object);
                            if of_collections && matches!(name.as_str(), "chunkWhile" | "duplicates" | "transform" | "uniqueStrict") {
                                return Err(format!("->{name}(fn) of a collection of collections").into());
                            }
                            STATE.with_borrow_mut(|state| state.of_collections = of_collections);
                            let value = collected(items, name, std::slice::from_ref(&function));
                            STATE.with_borrow_mut(|state| state.of_collections = false);
                            return match value? {
                                Some(value) => Ok(value),
                                None => call_in_php("Collection", name, vec![target.clone(), function])?.ok_or_else(|| format!("->{name}(fn) of an array").into()),
                            };
                        }
                        if plain_object(&target).is_some() {
                            return method(&target, object, name, vec![function]);
                        }
                        return Err(format!("->{name}(fn) of {}", shown(&target)).into());
                    }
                    // With the data in Rust `$model->relation()` is a query, so what writes through the relation goes first.
                    #[cfg(rust_data)]
                    let target = match &**object {
                        Expr::Method(parent, relation, inner, false) if inner.is_empty() && matches!(name.as_str(), "create" | "make" | "associate" | "attach" | "detach" | "sync" | "syncWithoutDetaching" | "updateExistingPivot") => {
                            let owner = self.eval(parent)?;
                            if owner == Null && is_cut(parent) {
                                return Ok(cut(expression));
                            }
                            if writes_relation(&owner, relation, name)? {
                                array!["__relation" => list![owner, relation.as_str()]]
                            } else {
                                method(&owner, parent, relation, Vec::new())?
                            }
                        }
                        _ => self.eval(object)?,
                    };
                    #[cfg(not(rust_data))]
                    let target = self.eval(object)?;
                    if target == Null && (*nullsafe || is_cut(object)) {
                        return Ok(cut(expression));
                    }
                    if let (Expr::Variable(variable), []) = (&**object, args.as_slice()) {
                        if let Some(answer) = self.enum_of_parameter(variable).map_or(Ok(None), |class| enum_method(&target, name, Some(&class)))? {
                            return Ok(answer);
                        }
                    }
                    let callee = match (&target, model(&target), plain_object(&target)) {
                        (Object(u64::MAX), _, _) => format!("TestCase::{name}"),
                        (_, Some(found), _) => format!("{}::{name}", short(&found.class)),
                        (_, _, Some((class, _))) => format!("{}::{name}", short(&class)),
                        _ => format!("?::{name}"),
                    };
                    #[cfg(rust_data)]
                    if jobs::injected(&target, name, args) {
                        return method(&target, object, name, Vec::new());
                    }
                    // PHP warns when it compares a collection with a number, and a text is no collection.
                    if matches!(name.as_str(), "contains" | "containsStrict" | "doesntContain" | "duplicates" | "max" | "min" | "reject" | "search" | "some" | "sum" | "unique" | "uniqueStrict")
                        && !args.iter().any(|arg| matches!(arg, Expr::Lambda(..)))
                        && self.holds_collections(object)
                    {
                        return Err(format!("->{name}() of a collection of collections").into());
                    }
                    // The function would get arrays.
                    if matches!(name.as_str(), "first" | "last") && args.len() > 1 && self.holds_collections(object) {
                        return Err(format!("->{name}(fn, default) of a collection of collections").into());
                    }
                    // An empty collection is true.
                    if name == "filter" && args.is_empty() && self.holds_collections(object) {
                        let Array(items) = target else { return Ok(target) };
                        return Ok(Array(items.into_iter().filter(|(_, item)| matches!(item, Array(_)) || item.truthy()).collect()));
                    }
                    let own = plain_object(&target).and_then(|(class, _)| language::parameters(&class, name));
                    let sources = args;
                    #[cfg(rust_data)]
                    let own = if target == Object(u64::MAX) && args.iter().any(|arg| matches!(arg, Expr::Named(..))) { data::case_parameters(name)? } else { own };
                    #[cfg(rust_data)]
                    let own = if own.is_none() && args.iter().any(|arg| matches!(arg, Expr::Named(..))) { data::factory_parameters(&target, name)? } else { own };
                    #[cfg(rust_data)]
                    let own = if own.is_none() && matches!(target, Text(_) | Int(_)) && args.iter().any(|arg| matches!(arg, Expr::Named(..))) {
                        data::enum_parameters(&target, name, enum_named(object, &target).as_deref())?
                    } else {
                        own
                    };
                    let args: Vec<Value> = match own {
                        Some(function) => self.eval_for(args, Some(&function), &callee)?,
                        #[cfg(all(rust_data, not(php_application)))]
                        None if plain_object(&target).is_some_and(|(class, _)| class == steps::STORE) => self.eval_for_cache(args, name)?,
                        None => self.eval_named(args, &callee)?,
                    };
                    if (name == "json" || name.ends_with("Json")) && target == Object(u64::MAX) && sources.iter().any(|arg| matches!(self.made(arg), Some(Made::Date | Made::End | Made::Dates))) {
                        return Err("needs PHP (a date in the JSON of a request that a closure sends)".into());
                    }
                    let mut target = target;
                    if !args.is_empty() {
                        self.is_now(object, &mut target);
                    }
                    // The microseconds of the last moment of a day, for the methods that read them.
                    let reads = ["diff", "eq", "ne", "is", "gt", "lt", "greater", "less", "between", "to", "format", "rawFormat", "getPrecise", "getTimestampMs", "min", "max", "travelTo", "jsonSerialize"];
                    let (read, args) = if reads.iter().any(|start| name.starts_with(start)) && !matches!(name.as_str(), "toImmutable" | "toMutable") {
                        let sources = if sources.len() == args.len() { sources.as_slice() } else { &[] };
                        let args = args.into_iter().enumerate().map(|(at, arg)| if let Some(source) = sources.get(at) { self.to_the_end(source, arg) } else { arg }).collect();
                        (self.to_the_end(object, target.clone()), args)
                    } else {
                        (target.clone(), args)
                    };
                    let (mut dates, mut texts) = (Vec::new(), Vec::new());
                    if target.plain_entry(&text("__factory")).is_some() && sources.len() == args.len() {
                        for (source, arg) in sources.iter().zip(&args).filter(|(_, arg)| matches!(arg, Text(_))) {
                            let is_date = match self.made(source) {
                                Some(Made::Date | Made::End) => Some(true),
                                _ => self.is_text(source).then_some(false),
                            };
                            match is_date {
                                Some(true) => dates.push(arg.clone()),
                                Some(false) => texts.push(arg.clone()),
                                None => {}
                            }
                            STATE.with_borrow_mut(|state| state.handed.push((name.clone(), arg.clone(), is_date)));
                        }
                    }
                    #[cfg(rust_data)]
                    data::objects::hand(&sources, &args);
                    // A method that the tests write: no other one is called first with these.
                    if plain_object(&target).is_some_and(|(class, _)| language::parameters(&class, name).is_some()) {
                        #[cfg(rust_data)]
                        data::objects::passing(&sources, &args, |arg| self.is_text(arg));
                        IS_OWN.set(true);
                    }
                    let value = with_dates(dates, texts, || method(&read, object, name, args));
                    IS_OWN.set(false);
                    let value = value?;
                    // The text of another timezone has no fraction.
                    if matches!(&value, Text(date) if told_with_offset(date)) && self.to_the_end(object, target.clone()) != target {
                        return Err(format!("needs PHP (->{name}() of the last moment of a unit, to another timezone)").into());
                    }
                    for (position, value) in WRITTEN.take() {
                        match sources.get(position) {
                            Some(Expr::Named(..)) | None => return Err(format!("needs PHP ({callee}() writes in an argument that has a name)").into()),
                            Some(arg) if !super::rust_backend::reads(arg) => return Err(format!("needs PHP ({callee}() writes in the value of an expression)").into()),
                            Some(arg) => self.assign(arg, value)?,
                        }
                    }
                    self.note_change(object, name, &target, &value);
                    value
                }
                Expr::Constant(class, name) => constant(class, name)?,
                // `$object->{$name}(...)`: the call with its name.
                Expr::Call(of, parts) if of == "__named" => {
                    let [member, Expr::Method(object, _, args, nullsafe)] = parts.as_slice() else { return Err("a dynamic member".into()) };
                    let Text(member) = self.eval(member)? else { return Err("a method whose name is not a text".into()) };
                    self.eval(&Expr::Method(object.clone(), String::from_utf8(member)?, args.clone(), *nullsafe))?
                }
                Expr::Call(of, parts) if of == "__static" => {
                    let value = self.eval(&parts[0])?;
                    let Text(member) = self.eval(&parts[1])? else { return Err("a static member whose name is not a text".into()) };
                    let member = String::from_utf8(member)?;
                    let class = match (&value, model(&value), plain_object(&value)) {
                        (_, Some(found), _) => found.class,
                        (_, _, Some(_)) => string(&function("get_class", vec![value.clone()])?)?,
                        // PHP refuses `::class` of a text.
                        (Text(name), ..) if parts.len() > 2 || member != "class" => String::from_utf8_lossy(name).into_owned(),
                        _ => return Err(format!("::{member} of {}", shown(&value)).into()),
                    };
                    match parts.get(2) {
                        Some(Expr::Static(.., args)) => self.eval(&Expr::Static(class, member, args.clone()))?,
                        _ => constant(&class, &member)?,
                    }
                }
                Expr::Static(class, name, args) if facade(class) == "Http" && ["assertSent", "assertNotSent", "recorded"].contains(&name.as_str()) && lambda(args) => {
                    let function = self.eval(&args[0])?;
                    http_matching(name, &function)?
                }
                // Arr::set($array, 'a.b', 1) and Arr::forget($array, 'a.b'), which change their first argument.
                Expr::Static(class, name, args) if short(class) == "Arr" && matches!((name.as_str(), args.len()), ("set", 3) | ("forget", 2)) => {
                    let (before, path) = (self.eval(&args[0])?, self.eval(&args[1])?);
                    let (result, after) = if name == "set" {
                        let value = self.eval(&args[2])?;
                        match &path {
                            Null => (value.clone(), value),
                            path => {
                                let path = string(path)?;
                                if path.contains('*') {
                                    return Err("needs PHP (Arr::set() of a key with *)".into());
                                }
                                let after = language::changing("data_set", &before, &[text(&path), value])?.1;
                                // It gives the array that has the last key.
                                let inner = match path.rsplit_once('.') {
                                    Some((above, _)) => function("data_get", vec![after.clone(), text(above)])?,
                                    None => after.clone(),
                                };
                                (inner, after)
                            }
                        }
                    } else {
                        let paths = if let Array(paths) = &path { paths.iter().map(|(_, path)| path.clone()).collect() } else { vec![path] };
                        (Null, paths.iter().try_fold(before.clone(), |after, path| -> Result<Value> { language::forgotten(&after, &string(path)?) })?)
                    };
                    if after != before {
                        self.assign(&args[0], after)?;
                    }
                    result
                }
                Expr::Static(class, name, written) => {
                    let args = written;
                    let is_named = args.iter().any(|arg| matches!(arg, Expr::Named(..)));
                    let own = if is_named { language::parameters(class, name) } else { None };
                    #[cfg(rust_data)]
                    let own = if own.is_none() && is_named { data::factory_static_parameters(class, name)? } else { own };
                    let args: Vec<Value> = match own {
                        Some(function) => self.eval_for(args, Some(&function), name)?,
                        #[cfg(all(rust_data, not(php_application)))]
                        None if facade(class) == "Cache" => self.eval_for_cache(args, name)?,
                        None => self.eval_named(args, &format!("{}::{name}", short(class)))?,
                    };
                    #[cfg(rust_data)]
                    if let ([given], [value], "from" | "optional") = (written.as_slice(), args.as_slice(), name.as_str()) {
                        laravel_data::is_plain(class, given, value, self.made(given) == Some(Made::Collection))?;
                    }
                    // The last moment of a unit, with its fraction.
                    let args = match args.as_slice() {
                        [date] if name == "uuid7" && written.len() == 1 => vec![self.to_the_end(&written[0], date.clone())],
                        _ => args,
                    };
                    if let Some((_, this)) = self.locals.iter().find(|(local, _)| local == "this") {
                        // A class without a name keeps the word: whose code it is says whose parent.
                        let within = self.locals.iter().find(|(local, _)| local == language::WITHIN).filter(|_| class == "parent");
                        let parent = within.map(|(_, class)| string(class)).transpose()?.and_then(|class| language::parent_of(&class));
                        if let Some(value) = language::of_parent(this, parent.as_deref().unwrap_or(class), name, &args)? {
                            return Ok(value);
                        }
                    }
                    // `static::method()` in a case is of its test.
                    #[cfg(rust_data)]
                    if matches!(class.as_str(), "self" | "static") && self.locals.iter().find(|(local, _)| local == "this").is_none_or(|(_, this)| *this == Object(u64::MAX)) {
                        return method(&Object(u64::MAX), &Expr::Variable("this".into()), name, args);
                    }
                    // `self::method()` in what a factory writes.
                    #[cfg(rust_data)]
                    if let (Some((_, this)), "self" | "static") = (self.locals.iter().find(|(local, _)| local == "this"), class.as_str()) {
                        if let Some(value) = data::method(this, name, &args)? {
                            return Ok(value);
                        }
                    }
                    IS_OWN.set(language::parameters(class, name).is_some());
                    let value = static_call(class, name, args);
                    IS_OWN.set(false);
                    value?
                }
                // isset(...): each value set and not null; reading what is missing is not set.
                Expr::Call(name, args) if name == "isset" => {
                    for arg in args {
                        if self.set_or_null(arg)? == Null {
                            return Ok(Bool(false));
                        }
                    }
                    Bool(true)
                }
                // empty($x): as !isset($x) || !$x.
                Expr::Call(name, args) if name == "empty" && args.len() == 1 => {
                    let value = self.eval(&Expr::Binary("??", Box::new(args[0].clone()), Box::new(Expr::Literal(Null))))?;
                    if xml::is_simple(&value) {
                        return Err("needs PHP (empty() of a SimpleXMLElement)".into());
                    }
                    Bool(!self.holds(&args[0], &value))
                }
                // A copy leaves the date that it is of as it was: nothing else has it.
                Expr::Call(name, args) if name == "__clone" && args.len() == 1 => match self.eval(&args[0])? {
                    date @ Text(_) => date,
                    value => function(name, vec![value])?,
                },
                Expr::Call(name, args) if name == "__unset" => {
                    for target in args {
                        match target {
                            Expr::Index(base, key) => {
                                let key = self.eval(key)?;
                                if let Array(mut items) = self.eval(base)? {
                                    let key = array_key(&key)?;
                                    let next = match append_key(&Array(items.clone())) {
                                        Ok(Int(next)) => next,
                                        _ => return Err("unset() of an array without a next key".into()),
                                    };
                                    items.retain(|(existing, _)| !array_key(existing).is_ok_and(|existing| existing == key));
                                    // PHP doesn't give the number of an item that went to the next one.
                                    let goes_back = append_key(&Array(items.clone()))? != Int(next);
                                    let told = self.next_key(base).unwrap_or(next).max(next);
                                    self.assign_within(base, Array(items), Some(base))?;
                                    if goes_back || told != next {
                                        self.keep_next_key(base, told)?;
                                    }
                                }
                            }
                            Expr::Variable(_) => self.assign(target, Null)?,
                            _ => return Err("unset of a property".into()),
                        }
                    }
                    Null
                }
                Expr::Call(name, args) if args.len() == 1 && matches!(name.trim_start_matches('\\'), "(bool)" | "(boolean)" | "boolval") => Bool(self.truth(&args[0])?),
                Expr::Call(name, args) if name == "compact" => {
                    let mut names = Vec::new();
                    for arg in args {
                        match self.eval(arg)? {
                            Array(items) => names.extend(items.into_iter().map(|(_, name)| name)),
                            name => names.push(name),
                        }
                    }
                    let mut found = Vec::new();
                    for name in names {
                        let local = string(&name)?;
                        if self.locals.iter().any(|(known, _)| *known == local) {
                            found.push((name, self.eval(&Expr::Variable(local))?));
                        }
                    }
                    Array(found)
                }
                // once(fn () => ...): one answer for each place and each value of its variables, `$this` among them.
                Expr::Call(name, args) if name.trim_start_matches('\\') == "once" && matches!(args.as_slice(), [Expr::Lambda(..)]) => {
                    let place = format!("{args:?} {:?}", self.locals.iter().map(|(name, value)| (name, in_cell(value))).collect::<Vec<_>>());
                    if let Some(value) = STATE.with_borrow(|state| state.once.iter().find(|(known, _)| *known == place).map(|(_, value)| value.clone())) {
                        return Ok(value);
                    }
                    let function = self.eval(&args[0])?;
                    let value = invoke(&function, Vec::new())?;
                    STATE.with_borrow_mut(|state| state.once.push((place, value.clone())));
                    value
                }
                Expr::Call(name, args) if name == "__instanceof" => {
                    let value = self.eval(&args[0])?;
                    let class = string(&self.eval(&args[1])?)?;
                    if matches!(value, Text(_)) && self.is_text(&args[0]) {
                        return Ok(Bool(false));
                    }
                    #[cfg(rust_data)]
                    let known = matches!(&args[0], Expr::Variable(_)) && matches!(value, Text(_)) && matches!(self.made(&args[0]), Some(Made::Date | Made::End));
                    #[cfg(rust_data)]
                    if let Some(is) = if known { None } else { data::objects::instance(&args[0], &value, &class)? } {
                        return Ok(Bool(is));
                    }
                    if let Some(is) = doubles::is_a(&value, &class) {
                        return Ok(Bool(is));
                    }
                    // Without the models of the application, a relation doesn't say of which kind it is.
                    #[cfg(not(rust_data))]
                    if relation_parts(&value).is_some() {
                        return match class.trim_start_matches('\\').strip_prefix("Illuminate\\Database\\Eloquent\\Relations\\") {
                            Some("Relation") => Ok(Bool(true)),
                            Some(kind) => Err(format!("needs PHP (whether a relation is a {kind})").into()),
                            None => Ok(Bool(false)),
                        };
                    }
                    #[cfg(rust_data)]
                    if let Some(is) = data::is_relation(&value, &class)? {
                        return Ok(Bool(is));
                    }
                    // Two classes of the same name in other namespaces are not the same one.
                    let named = |actual: &str| {
                        let (actual, class) = (actual.trim_start_matches('\\'), class.trim_start_matches('\\'));
                        actual == class || !(actual.contains('\\') && class.contains('\\')) && short(actual) == short(class)
                    };
                    Bool(match &value {
                        Callback(_) => short(&class) == "Closure",
                        date if language::date_of(date).is_some() => short(&class) == "DateTimeInterface" || plain_object(date).is_some_and(|(actual, _)| named(&actual)),
                        _ => match (model(&value), self.made(&args[0]).filter(|_| value != Null)) {
                            (Some(found), _) => named(&found.class) || info(&found.class)?.ancestors.iter().any(|ancestor| named(ancestor)),
                            (None, Some(Made::Collection)) => matches!(short(&class), "Collection" | "Enumerable" | "Arrayable" | "Jsonable" | "Countable" | "ArrayAccess" | "Traversable" | "IteratorAggregate" | "JsonSerializable"),
                            (None, Some(Made::Date | Made::End)) => match (short(&class), self.changes(&args[0])) {
                                ("DateTimeInterface" | "CarbonInterface" | "JsonSerializable" | "Stringable", _) => true,
                                ("CarbonImmutable" | "DateTimeImmutable", Some(changes)) => !changes,
                                ("Carbon" | "DateTime", Some(changes)) => changes,
                                ("CarbonImmutable" | "DateTimeImmutable" | "Carbon" | "DateTime", None) => return Err(format!("needs PHP (whether a date is a {})", short(&class)).into()),
                                _ => false,
                            },
                            (None, _) => match plain_object(&value) {
                                None => false,
                                Some((actual, properties)) => {
                                    // The object of a helper names in `extends` what its class in PHP is besides.
                                    let said = properties.iter().find(|(name, _)| name == "extends").map_or_else(Vec::new, |(_, said)| array_items(said.clone()));
                                    let is_said = named(&actual) || said.iter().any(|(_, kind)| string(kind).is_ok_and(|kind| named(&kind)));
                                    match language::kind_of(&actual, &class) {
                                        _ if is_said => true,
                                        Some(is) => is,
                                        None if language::is_written(&actual) => return Err(format!("needs PHP (whether a {} is a {})", short(&actual), short(&class)).into()),
                                        None => false,
                                    }
                                }
                            },
                        },
                    })
                }
                Expr::Call(name, args) if name == "preg_match_all" && args.len() >= 3 => {
                    let values: Vec<Value> = args.iter().enumerate().filter(|(index, _)| *index != 2).map(|(_, arg)| self.eval(arg)).collect::<Result<_>>()?;
                    let (count, written) = language::match_all(&string(&values[0])?, &bytes_of(&values[1])?, values.get(2).map_or(Ok(1), int_of)?)?;
                    self.assign(&args[2], written)?;
                    count
                }
                // str_replace($search, $replace, $subject, $count): how many it replaced, one search after another.
                Expr::Call(name, args) if name == "str_replace" && args.len() == 4 && !args.iter().any(|arg| matches!(arg, Expr::Named(..))) => {
                    let values: Vec<Value> = args[..3].iter().map(|arg| self.eval(arg)).collect::<Result<_>>()?;
                    if matches!(values[2], Array(_)) {
                        return Err("needs PHP (str_replace() of an array with its count)".into());
                    }
                    let searches = match &values[0] {
                        Array(searches) => searches.iter().map(|(_, search)| search.clone()).collect(),
                        search => vec![search.clone()],
                    };
                    let (mut subject, mut count) = (values[2].clone(), 0);
                    for (at, search) in searches.into_iter().enumerate() {
                        let replace = match &values[1] {
                            Array(replaces) => replaces.get(at).map_or_else(|| text(""), |(_, replace)| replace.clone()),
                            replace => replace.clone(),
                        };
                        // Each one leaves a byte less than there was.
                        let (whole, searched) = (bytes_of(&subject)?, bytes_of(&search)?);
                        if let Some((_, shorter)) = searched.split_first() {
                            count += whole.len() - replace_bytes(whole, &searched, shorter).len();
                        }
                        subject = function("str_replace", vec![search, replace, subject])?;
                    }
                    self.assign(&args[3], Int(count as i64))?;
                    subject
                }
                // parse_str($query, $result) and preg_match($pattern, $subject, $matches): the
                // variable they write.
                Expr::Call(name, args) if (name == "parse_str" && args.len() == 2) || (name == "preg_match" && args.len() == 3) => {
                    let values: Vec<Value> = args[..args.len() - 1].iter().map(|arg| self.eval(arg)).collect::<Result<_>>()?;
                    let (result, written) = match name.as_str() {
                        // PHP reads the text as C does, up to a zero byte.
                        "parse_str" => (Null, parse_query(string(&values[0])?.split('\0').next().unwrap_or_default())),
                        _ => {
                            let groups = preg_match(&string(&values[0])?, &bytes_of(&values[1])?)?;
                            (Int(groups.is_some() as i64), Array(groups.unwrap_or_default()))
                        }
                    };
                    self.assign(&args[args.len() - 1], written)?;
                    result
                }
                Expr::Call(name, args) if name == "__throw" => {
                    // An exception of the test's, which a test may expect (toThrow) and a fake
                    // may answer with (Http::fake(fn () => throw new ConnectionException(...))).
                    let [Expr::New(class, args)] = args.as_slice() else {
                        let thrown = self.eval(&args[0])?;
                        return Err(language::thrown(&thrown)?);
                    };
                    let args: Vec<Value> = self.eval_named(args, &format!("{}::__construct", short(class)))?;
                    let class = class.trim_start_matches('\\');
                    if let Some(exception) = language::exception(class, &args) {
                        return Err(language::thrown(&exception?)?);
                    }
                    return Err(Box::new(ServiceException {
                        binding: None,
                        code: None,
                        classes: language::parents_of(class),
                        message: args.first().cloned().unwrap_or_else(|| text("")),
                        exception: Null,
                    }));
                }
                Expr::Call(name, args) if is_callable_syntax(args) => callable(|given| Expr::Call(name.clone(), given)),
                // openssl_sign($data, $signature, $key): what it writes is the second argument.
                Expr::Call(name, args) if openssl::writes(name).is_some_and(|at| args.len() > at) && helper(name).is_none() => {
                    let at = openssl::writes(name).ok_or("an argument")?;
                    let values: Vec<Value> = args.iter().enumerate().filter(|(index, _)| *index != at).map(|(_, arg)| self.eval(arg)).collect::<Result<_>>()?;
                    let (answer, written) = openssl::writing(name, &values)?;
                    if let Some(written) = written {
                        self.assign(&args[at], written)?;
                    }
                    answer
                }
                // The parameter that a closure of the test in Rust changes, which sees its value in an object.
                Expr::Call(name, args) if name == "sharedValue" && matches!(args.as_slice(), [Expr::Variable(_)]) => {
                    let [Expr::Variable(variable)] = args.as_slice() else { return Err("sharedValue()".into()) };
                    let slot = object("stdClass", vec![("value".into(), self.eval(&args[0])?)]);
                    self.locals.push((format!("{variable}{SHARED}"), slot.clone()));
                    slot
                }
                // The evaluator has a case as its value: only the enum tells the names.
                Expr::Call(name, args) if name == "array_column" && matches!(args.as_slice(), [Expr::Static(_, cases, given), _] if cases == "cases" && given.is_empty()) => {
                    let [Expr::Static(class, ..), column] = args.as_slice() else { return Err("array_column() of the cases".into()) };
                    let (class, column) = (class.trim_start_matches('\\'), string(&self.eval(column)?)?);
                    let cases = crate::factories::ENUMS.iter().filter(|(owner, ..)| *owner == class && !crate::factories::CONSTANTS.contains(owner));
                    let of = |case: &str, value: &str| match column.as_str() {
                        "name" => Ok(text(case)),
                        "value" => Ok(parse_json(value.as_bytes()).unwrap_or(Null)),
                        other => Err(format!("->{other} of a case")),
                    };
                    let columns = cases.enumerate().map(|(index, (_, case, value))| Ok((Int(index as i64), of(case, value)?))).collect::<Result<Vec<_>>>()?;
                    if columns.is_empty() {
                        return Err(format!("the cases of {}", short(class)).into());
                    }
                    Array(columns)
                }
                // sort($list), array_push($list, $item): PHP changes the variable that is the first argument.
                Expr::Call(name, args) if language::changes_first(name) && !args.is_empty() => {
                    let before = self.set_or_null(&args[0])?;
                    let rest = self.eval_named(&args[1..], name)?;
                    if name == "array_push" && self.next_key(&args[0]) == Some(i64::MAX) {
                        return Err("the next key of an array that lost some".into());
                    }
                    let (result, after) = language::changing(name, &before, &rest)?;
                    if after != before {
                        self.assign(&args[0], after)?;
                    }
                    result
                }
                // A case of an enum is its value here: the class is what it says.
                #[cfg(rust_data)]
                Expr::Call(name, args) if name.trim_start_matches('\\') == "method_exists" && matches!(args.as_slice(), [Expr::Constant(class, case), _] if case != "class" && data::objects::is_enum(class)) => {
                    let [Expr::Constant(class, _), method] = args.as_slice() else { return Err("a case of an enum".into()) };
                    function(name, vec![text(class.trim_start_matches('\\')), self.eval(method)?])?
                }
                Expr::Call(name, args) if name.starts_with("__yield") || matches!(name.as_str(), "__generator" | "__sent") => generators::step(name, args, |part| self.eval(part))?,
                // Whose code asks says which properties it reads.
                Expr::Call(name, args) if name.trim_start_matches('\\') == "get_object_vars" && args.len() == 1 && helper("get_object_vars").is_none() => {
                    let value = self.eval(&args[0])?;
                    let within = self.locals.iter().find(|(name, _)| name == language::WITHIN).map(|(_, class)| string(class)).transpose()?;
                    match language::object_vars(&value, within.as_deref())? {
                        Some(found) => found,
                        None => function(name, vec![value.clone()]).map_err(|error| -> Box<dyn std::error::Error> {
                            match plain_object(&value) {
                                Some((class, _)) if !speaks_for_itself(&*error) => format!("needs PHP (get_object_vars() of a {}, whose properties only PHP has: a helper `get_object_vars` gets the object)", short(&class)).into(),
                                _ => error,
                            }
                        })?,
                    }
                }
                Expr::Call(name, args) => {
                    let sources = args;
                    let written = if helper(name).is_none() { php_function(name)? } else { None };
                    let args: Vec<Value> = match &written {
                        Some(function) => self.eval_for(args, Some(function), helper_name(name))?,
                        None => self.eval_named(args, helper_name(name))?,
                    };
                    if let (None, Some(value)) = (&written, args.first()) {
                        if let Some(answer) = self.of_object(name, sources, value)? {
                            return Ok(answer);
                        }
                    }
                    if written.is_none() && helper(name).is_none() {
                        if let Some(answer) = self.of_sent(name, sources, &args)? {
                            return Ok(answer);
                        }
                    }
                    match written {
                        Some(closure) => {
                            #[cfg(rust_data)]
                            let returns = closure.returns.clone();
                            #[cfg(rust_data)]
                            data::objects::passing(sources, &args, |arg| self.is_text(arg));
                            let value = run_function(name, closure, args)?;
                            #[cfg(rust_data)]
                            data::objects::declares(name, &returns, &value);
                            value
                        }
                        _ => function(name, args)?,
                    }
                }
                Expr::Named(name, _) => return Err(format!("the named argument {name}: outside a call").into()),
                Expr::New(class, args) if laravel_data::class_of(class).is_some() && helper(&format!("{}::__construct", short(class))).is_none() => {
                    let mut given = Vec::new();
                    for arg in args {
                        match arg {
                            Expr::Named(name, value) => given.push((Some(name.clone()), self.eval(value)?)),
                            // The keys of `...$given` are names.
                            Expr::Call(name, inner) if name == "..." => {
                                for (key, value) in spread_items(self.eval(&inner[0])?)? {
                                    given.push((if let Text(_) = key { Some(string(&key)?) } else { None }, value));
                                }
                            }
                            value => given.push((None, self.eval(value)?)),
                        }
                    }
                    laravel_data::new(class, given)?
                }
                Expr::NewDynamic(class, args) => {
                    let class = string(&self.eval(class)?)?;
                    self.eval(&Expr::New(class, args.clone()))?
                }
                Expr::New(class, args) => {
                    let args: Vec<Value> = match language::parameters(class, "__construct") {
                        Some(function) => self.eval_for(args, Some(&function), class)?,
                        None => self.eval_named(args, &format!("{}::__construct", short(class)))?,
                    };
                    #[cfg(rust_data)]
                    if let Some(value) = mailer::construct(class, &args)? {
                        return Ok(value);
                    }
                    #[cfg(rust_data)]
                    if let Some(value) = forms::construct(class, &args)? {
                        return Ok(value);
                    }
                    #[cfg(rust_data)]
                    if let Some(value) = steps::construct(class, &args)? {
                        return Ok(value);
                    }
                    if let Some(reader) = spreadsheets::construct(class, &args).or_else(|| workbooks::construct(class, &args)).or_else(|| validators::construct(class, &args)).or_else(|| xml::construct(class, &args)) {
                        return Ok(reader);
                    }
                    #[cfg(all(rust_data, not(php_application)))]
                    if let Some(made) = guzzle::construct(class, &args)? {
                        return Ok(made);
                    }
                    if let Some(document) = pdfs::construct(class, &args)? {
                        return Ok(document);
                    }
                    if let Some(image) = images::construct(class, &args) {
                        return Ok(image);
                    }
                    if let Some(document) = word::construct(class, &args)? {
                        return Ok(document);
                    }
                    // The one that `response($body, $status, $headers)` makes.
                    #[cfg(rust_data)]
                    if class.trim_start_matches('\\') == "Illuminate\\Http\\Response" && args.len() <= 3 {
                        return routes::response("make", &if args.is_empty() { vec![text("")] } else { args });
                    }
                    if let Some(exception) = language::exception(class, &args) {
                        return exception;
                    }
                    if let Some(date) = language::new_date(class, &args)? {
                        return Ok(date);
                    }
                    if let Some(reflection) = language::reflection(class, &args) {
                        return Ok(reflection);
                    }
                    if let Some(value) = language::new_of_test(class, &args)? {
                        return Ok(value);
                    }
                    // A service of the application in PHP that the [rust] helpers make: `InvoiceService::__construct`.
                    if let Some(helper) = helper(&format!("{}::__construct", short(class))) {
                        return helper(args);
                    }
                    if let Some(object) = language::of_application(class, &args)? {
                        return Ok(object);
                    }
                    match (info(class), args.as_slice()) {
                        (_, [token, plain]) if class.trim_start_matches('\\') == "Laravel\\Sanctum\\NewAccessToken" => {
                            object("Laravel\\Sanctum\\NewAccessToken", vec![("accessToken".into(), token.clone()), ("plainTextToken".into(), plain.clone())])
                        }
                        // new Model([...]): a model not saved yet.
                        (Ok(info), []) => unsaved(info, Vec::new())?,
                        (Ok(info), [Array(attributes)]) => {
                            let attributes = by_name(attributes.clone())?;
                            unsaved(info, attributes)?
                        }
                        _ => return Err(lacks(class, &format!("new {}", short(class))).unwrap_or_else(|| format!("new {}: a PHP class", short(class))).into()),
                    }
                }
                Expr::Binary(op, left, right) => {
                    let (left_of, right_of) = (&**left, &**right);
                    if *op == "??" {
                        let left = self.set_or_null(left_of)?;
                        #[cfg(rust_data)]
                        if let Some(value) = bindings::or_else(&left, || self.eval(right))? {
                            return Ok(value);
                        }
                        return if left == Null { self.signed(right) } else { Ok(left) };
                    }
                    // && and || stop at the left operand, as PHP does.
                    if matches!(*op, "&&" | "||") {
                        let left = self.truth(left_of)?;
                        return Ok(Bool(if left == (*op == "||") { left } else { self.truth(right_of)? }));
                    }
                    // Of strcmp() a comparison may read only the sign.
                    let compares = matches!(*op, "===" | "!==" | "==" | "!=" | "<" | ">" | "<=" | ">=" | "<=>");
                    let left = if compares { self.signed(left_of) } else { self.eval(left_of) };
                    if let Some(only) = language::only_sign(&left).filter(|_| compares) {
                        return language::of_any_size(op, only, &self.eval(right_of)?, true);
                    }
                    let (left, right) = (left?, if compares { self.signed(right_of) } else { self.eval(right_of) });
                    if let Some(only) = language::only_sign(&right).filter(|_| compares) {
                        return language::of_any_size(op, only, &left, false);
                    }
                    let right = right?;
                    #[cfg(rust_data)]
                    bindings::unread(op, &[&left, &right])?;
                    #[cfg(rust_data)]
                    if matches!(*op, "." | "<" | ">" | "<=" | ">=" | "<=>") || matches!(*op, "===" | "!==" | "==" | "!=") && loosely_equal(&left, &right) != Some(false) {
                        data::objects::told_apart(op, &left)?;
                        data::objects::told_apart(op, &right)?;
                    }
                    let object = |made: Option<Made>| made.is_some_and(|made| made != Made::Dates);
                    let (made, other) = (object(self.made(left_of)), object(self.made(right_of)));
                    if matches!(*op, "===" | "!==") && (made || other) && left == right {
                        return match (left_of, right_of) {
                            (Expr::Variable(one), Expr::Variable(other)) if one == other => Ok(Bool(*op == "===")),
                            // What is written in the test is no object.
                            (Expr::Literal(_) | Expr::Array(_), _) | (_, Expr::Literal(_) | Expr::Array(_)) => Ok(Bool(*op == "!==")),
                            _ => Err("needs PHP (whether two objects are the same one)".into()),
                        };
                    }
                    if matches!(*op, "==" | "!=") && made != other && matches!((&left, &right), (Array(_), Array(_))) {
                        return match (left_of, right_of) {
                            (Expr::Array(_), _) | (_, Expr::Array(_)) => Ok(Bool(*op == "!=")),
                            _ => Err("needs PHP (a collection and what may be an array)".into()),
                        };
                    }
                    if matches!(*op, "==" | "!=" | "<" | ">" | "<=" | ">=" | "<=>") && [&left, &right].iter().any(|side| matches!(side, Text(date) if told_with_offset(date))) && (made || other) {
                        return Err("needs PHP (a date of another timezone, compared)".into());
                    }
                    let (left, right) = match *op {
                        "==" | "!=" | "<" | ">" | "<=" | ">=" | "<=>" => (self.to_the_end(left_of, left), self.to_the_end(right_of, right)),
                        _ => (left, right),
                    };
                    // PHP reads the number of a text: also to compare it with a number.
                    let is_number = |value: &Value| matches!(value, Int(_) | Float(_));
                    let (left, right) = match *op {
                        "+" if matches!((&left, &right), (Array(_), _) | (_, Array(_))) => (left, right),
                        "+" | "-" | "*" | "/" | "%" | "**" => (language::operand(left)?, language::operand(right)?),
                        "<" | ">" | "<=" | ">=" if matches!(right, Text(_)) && is_number(&left) => (left, language::operand(right)?),
                        "<" | ">" | "<=" | ">=" if matches!(left, Text(_)) && is_number(&right) => (language::operand(left)?, right),
                        _ => (left, right),
                    };
                    match *op {
                        "." if [&left, &right].iter().any(|side| language::stringable(side).is_some()) => text(&(string(&left)? + &string(&right)?)),
                        "." if made || other => {
                            // Without the fraction of its second, nor its offset.
                            let written = |date: Value, is: bool| -> Result<Vec<u8>> {
                                let mut bytes = date.concat_bytes()?;
                                if is && (bytes.get(19) == Some(&b'.') || told_with_offset(&bytes)) {
                                    bytes.truncate(19);
                                }
                                Ok(bytes)
                            };
                            Text([written(left, made)?, written(right, other)?].concat())
                        }
                        "." => Text([left.concat_bytes()?, right.concat_bytes()?].concat()),
                        "===" | "!==" => {
                            let same = self.identical(op, left_of, &left, right_of, &right)?;
                            Bool(same == (*op == "==="))
                        }
                        "==" => Bool(loosely_equal(&left, &right).ok_or("a loose comparison")?),
                        "!=" => Bool(!loosely_equal(&left, &right).ok_or("a loose comparison")?),
                        "+" => left.binary("plus", right)?,
                        "-" => left.binary("minus", right)?,
                        "*" => match (&left, &right) {
                            (Int(a), Int(b)) => Int(a.checked_mul(*b).ok_or("integer overflow")?),
                            _ => Float(left.number()? * right.number()?),
                        },
                        "/" => {
                            // Two integers that don't divide are the floats nearest to them.
                            let (a, b) = match (&left, &right) {
                                (Int(whole), Int(by)) => (*whole as f64, *by as f64),
                                _ => (left.number()?, right.number()?),
                            };
                            if b == 0.0 {
                                return Err("division by zero".into());
                            }
                            match (&left, &right) {
                                (Int(whole), Int(by)) if whole.checked_rem(*by) == Some(0) => Int(whole / by),
                                _ => Float(a / b),
                            }
                        }
                        "%" => Int(int_of(&left)?.checked_rem(int_of(&right)?).ok_or("modulo by zero")?),
                        "<" | ">" | "<=" | ">=" => {
                            let ordering = match (&left, &right) {
                                (Text(a), Text(b)) => text_order(a, b).ok_or("a comparison of long numbers")?,
                                (Int(a), Int(b)) => a.cmp(b),
                                _ => left.number()?.partial_cmp(&right.number()?).ok_or("a comparison with NAN")?,
                            };
                            Bool(match *op {
                                "<" => ordering.is_lt(),
                                ">" => ordering.is_gt(),
                                "<=" => ordering.is_le(),
                                _ => ordering.is_ge(),
                            })
                        }
                        "<=>" => Int(language::spaceship(&left, &right)?),
                        "**" => language::power(&left, &right)?,
                        "|" | "&" | "^" | "<<" | ">>" => language::bits(op, &left, &right)?,
                        other => return Err(format!("the operator {other}").into()),
                    }
                }
                Expr::Not(value) => Bool(!self.truth(value)?),
                Expr::Lambda(params, body) => {
                    // The function has the collections of the variables that it reads.
                    let mut read = Vec::new();
                    collect_variables(body, &mut read);
                    self.locals.retain(|(local, _)| !local.strip_suffix(OWN).is_some_and(|name| read.iter().any(|one| one == name)));
                    // `use (&$name)`: the variable is the same one inside and outside, also when nothing has set it yet.
                    let kept: &[String] = if let Expr::Keeping(kept, _) = &**body { kept } else { &[] };
                    for name in kept {
                        let dates = self.numbered(name, false);
                        self.keep_numbers(name, false, &[]);
                        match self.locals.iter_mut().find(|(local, _)| local == name) {
                            Some((_, held)) if cell_of(held).is_some() => {}
                            Some((_, held)) => *held = new_cell(std::mem::replace(held, Null)),
                            None => self.locals.insert(0, (name.clone(), new_cell(Null))),
                        }
                        self.keep_numbers(name, false, &dates);
                    }
                    // One that another closure took by reference, and this one by its value.
                    let shared = self.locals.iter().filter(|(name, value)| cell_of(value).is_some() && !kept.contains(name)).map(|(name, _)| (name, self.numbered(name, false)));
                    let dates: Vec<(String, Value)> = shared.filter(|(_, dates)| !dates.is_empty()).map(|(name, dates)| (format!("{name}{DATED}"), Self::note(&dates))).collect();
                    let captured = self.locals.iter().map(|(name, value)| (name.clone(), if kept.contains(name) { value.clone() } else { in_cell(value) }));
                    let mut places = Vec::new();
                    statics_of(body, &mut places);
                    let statics = places.into_iter().map(|place| (static_of(place), new_cell(Null)));
                    let captured = captured.filter(|(name, _)| !name.starts_with("static ")).chain(dates).chain(statics.collect::<Vec<_>>()).collect();
                    keep_closure(Closure { params: params.clone(), body: (**body).clone(), captured, returns: String::new() })
                }
                Expr::Invoke(function, args) => {
                    let function = self.eval(function)?;
                    let closure = match function {
                        Callback(id) => id.checked_sub(CLOSURES).and_then(|index| STATE.with_borrow(|state| state.closures.get(index).cloned())),
                        _ => None,
                    };
                    let values = self.eval_for(args, closure.as_ref(), "a closure")?;
                    if args.len() == values.len() && !args.iter().any(|arg| matches!(arg, Expr::Named(..)) || matches!(arg, Expr::Call(name, _) if name == "...")) {
                        let passed = args.iter().zip(&values).map(|(arg, value)| self.dates_in(arg, value)).collect();
                        STATE.with_borrow_mut(|state| state.passed = Some(passed));
                    }
                    let lends = closure.as_ref().map_or(Ok(false), |closure| self.lends(closure, args, &values))?;
                    GIVES_BACK.set(lends);
                    #[cfg(rust_data)]
                    data::objects::passing(args, &values, |arg| self.is_text(arg));
                    IS_OWN.set(true);
                    let value = language::call(&function, values);
                    IS_OWN.set(false);
                    #[cfg(rust_data)]
                    data::objects::passed();
                    GIVES_BACK.set(false);
                    STATE.with_borrow_mut(|state| state.passed = None);
                    let written = WRITTEN.take();
                    let value = value?;
                    for (position, value) in written {
                        self.assign(args.get(position).ok_or("an argument by reference")?, value)?;
                    }
                    #[cfg(rust_data)]
                    data::objects::answered(closure.as_ref().map(|closure| &closure.body), &value);
                    value
                }
                // PHP multiplies by -1: of 0.0 that is -0.0.
                Expr::Negate(value) => {
                    let value = self.signed(value);
                    if let Some(language::OnlySign(sign)) = language::only_sign(&value) {
                        return Err(language::OnlySign(-sign).into());
                    }
                    match value? {
                        Float(number) => Float(-number),
                        value => Int(0).binary("minus", value)?,
                    }
                }
                Expr::Index(array, index) => {
                    let from = &**array;
                    let array = self.eval(array)?;
                    if array == Null && is_cut(from) {
                        return Ok(cut(expression));
                    }
                    let index = self.eval(index)?;
                    // `$text[$n]`: a byte, counted from the end when it is negative.
                    if let (Text(bytes), Int(at)) = (&array, &index) {
                        let from_start = if *at < 0 { bytes.len() as i64 + at } else { *at };
                        let byte = usize::try_from(from_start).ok().and_then(|at| bytes.get(at));
                        return byte.map(|byte| Text(vec![*byte])).ok_or_else(|| format!("{NO_CHARACTER} {at}").into());
                    }
                    #[cfg(rust_data)]
                    if let Some(value) = environment::element(&array, &index)? {
                        return Ok(value);
                    }
                    if xml::is_simple(&array) {
                        return xml::simple_element(&array, &index);
                    }
                    let array = array_object(&array).unwrap_or(array);
                    // $model['column'], as its property.
                    if is_model(&array) {
                        return model_property(&array, &string(&index)?);
                    }
                    // A number has no keys, as if it lacked this one.
                    if matches!(array, Null | Bool(_) | Int(_) | Float(_)) {
                        return Err(format!("{NO_KEY} {} of {}", shown(&index), shown(&array)).into());
                    }
                    let Array(items) = &array else { return Err(format!("[] of {}", shown(&array)).into()) };
                    // $request['key'] of a request of the HTTP client.
                    if let [(key, Array(parts))] = items.as_slice() {
                        if *key == text("__http_request") {
                            let parts: Vec<Value> = parts.iter().map(|(_, part)| part.clone()).collect();
                            return Ok(entry(&http_request_data(&parts)?, &index)?.cloned().unwrap_or(Null));
                        }
                    }
                    // PHP warns, and Laravel throws it.
                    entry(&array, &index)?.cloned().ok_or_else(|| format!("{NO_KEY} {}", shown(&index)))?
                }
            })
        }
    }

    /// What fakes.php writes for an assertion of a fake that it doesn't call as the test does: the
    /// facade, what `fake_call` answers it with, and the arguments.
    /// - `notificationFake(Notification::getFacadeRoot())->assertSentTo(...)`: the assertion.
    /// - `Queue::pushed(...)->count()`, `Mail::sent(...)->count()`, `Mail::queued(...)->count()`: the
    ///   count the case compares.
    /// - `Bus::dispatched(...)->count() + Bus::dispatchedAfterResponse(...)->count() +
    ///   Bus::dispatchedSync(...)->count()`: the jobs dispatched in any way, which is what
    ///   laravel-rust's fake records. It doesn't tell them apart, so one of them alone needs PHP.
    fn translated_fake(expression: &Expr) -> Option<(&'static str, String, &[Expr])> {
        fn count(expression: &Expr) -> Option<(&str, &str, &[Expr])> {
            let Expr::Method(read, method, none, false) = expression else { return None };
            let Expr::Static(class, name, args) = &**read else { return None };
            (method == "count" && none.is_empty()).then_some((facade(class), name.as_str(), args.as_slice()))
        }
        match expression {
            Expr::Method(fake, name, args, false) => {
                if let Expr::Call(wrapper, root) = &**fake {
                    let of_notification = matches!(root.as_slice(), [Expr::Static(class, method, _)] if facade(class) == "Notification" && method == "getFacadeRoot");
                    return (short(wrapper) == "notificationFake" && of_notification).then(|| ("Notification", name.clone(), args.as_slice()));
                }
                match count(expression)? {
                    ("Queue", "pushed", args) => Some(("Queue", "pushed()->count".into(), args)),
                    ("Mail", read @ ("sent" | "queued"), args) => Some(("Mail", format!("{read}()->count"), args)),
                    _ => None,
                }
            }
            Expr::Binary(op @ ("+" | "||"), others, sync) => {
                let Expr::Binary(first, queued, after) = &**others else { return None };
                if first != op {
                    return None;
                }
                let (("Bus", "dispatched", args), ("Bus", "dispatchedAfterResponse", second), ("Bus", "dispatchedSync", third)) = (count(queued)?, count(after)?, count(sync)?) else {
                    return None;
                };
                let same = |other: &[Expr]| format!("{args:?}") == format!("{other:?}");
                (same(second) && same(third)).then(|| ("Bus", if *op == "+" { "dispatched()->count" } else { "dispatched()->any" }.into(), args))
            }
            _ => None,
        }
    }

    /// The ids of the arrow functions the steps make values, apart from the callbacks of the case's Rust.
    const CLOSURES: usize = 1 << 40;

    /// The PHP parameters of a function of the tests, or of the test case's request methods.
    fn signature(callee: &str) -> Option<Vec<(String, String)>> {
        let own = |params: &[(&str, &str)]| params.iter().map(|(name, default)| (name.to_string(), default.to_string())).collect();
        let request = |method: &str| match method {
            "get" | "getJson" => Some(own(&[("uri", ""), ("headers", "[]"), ("options", "0")])),
            "post" | "put" | "patch" | "delete" | "postJson" | "putJson" | "patchJson" | "deleteJson" => {
                Some(own(&[("uri", ""), ("data", "[]"), ("headers", "[]"), ("options", "0")]))
            }
            "call" => Some(own(&[("method", ""), ("uri", ""), ("parameters", "[]"), ("cookies", "[]"), ("files", "[]"), ("server", "[]"), ("content", "null")])),
            _ => None,
        };
        #[cfg(rust_data)]
        if let Some(params) = jobs::signature(callee) {
            return Some(params);
        }
        let signatures = crate::signatures::SIGNATURES;
        if let Some((_, params)) = signatures.iter().find(|(name, _)| *name == callee) {
            return Some(own(params));
        }
        #[cfg(rust_data)]
        if let Some(params) = facades::signature(callee) {
            return Some(own(params));
        }
        if let Some((_, params)) = crate::factories::PHP_SIGNATURES.iter().find(|(name, _)| *name == callee.trim_start_matches('\\')) {
            return Some(own(params));
        }
        if let Some(params) = language::signature(callee) {
            return Some(own(params));
        }
        let method = callee.rsplit_once("::").map(|(_, method)| method)?;
        if callee.starts_with("TestCase::") {
            if let Some(params) = request(method) {
                return Some(params);
            }
        }
        // A method of the test case or of an object: by its name, when one class of the tests has it.
        let mut found = signatures.iter().filter(|(name, _)| name.rsplit_once("::").is_some_and(|(_, other)| other == method));
        match (found.next(), found.next()) {
            (Some((_, params)), None) => Some(own(params)),
            // A method of the framework, whose class the step doesn't say.
            _ => match crate::factories::PHP_SIGNATURES.iter().find(|(name, _)| name.strip_prefix("?::") == Some(method)) {
                Some((_, params)) => Some(own(params)),
                // A query, also of a model that the step names.
                None if method == "whereLike" => Some(own(&[("column", ""), ("value", ""), ("caseSensitive", "false"), ("boolean", "'and'"), ("not", "false")])),
                None => None,
            },
        }
    }

    /// Calls an arrow function that a step made a value: `($this->make)(['name' => 'Ada'])`.
    fn with_dates<T>(dates: Vec<Value>, texts: Vec<Value>, run: impl FnOnce() -> T) -> T {
        let before = (DATES.replace(dates), TEXTS.replace(texts));
        let done = run();
        DATES.set(before.0);
        TEXTS.set(before.1);
        done
    }

    pub fn invoke(function: &Value, args: Vec<Value>) -> Result<Value> {
        #[cfg(rust_data)]
        let _turn = steps::Turn::of_test();
        invoke_seen(function, args).map(|(value, _)| value)
    }

    /// The query that a function given to `where()` gets, with what it does there. Laravel doesn't read what it gives.
    #[cfg(rust_data)]
    fn invoke_changing(function: &Value, query: Value) -> Result<Value> {
        let query = as_object(query);
        invoke(function, vec![query.clone()])?;
        Ok(query)
    }

    /// `strlen(...)`: the only argument is the three dots.
    fn is_callable_syntax(args: &[Expr]) -> bool {
        matches!(args, [Expr::Call(all, given)] if all == "..." && given.is_empty())
    }

    /// The value of a function that a step makes, for as long as its case runs.
    fn keep_closure(closure: Closure) -> Value {
        STATE.with_borrow_mut(|state| {
            state.closures.push(closure);
            Callback(CLOSURES + state.closures.len() - 1)
        })
    }

    /// The type of the first parameter of a function of the test, as it is written.
    #[cfg(rust_data)]
    fn first_type(id: usize) -> Option<String> {
        let index = id.checked_sub(CLOSURES)?;
        STATE.with_borrow(|state| state.closures.get(index)?.params.first().map(|param| param.kind.clone()))
    }

    /// The function that `strlen(...)`, `$user->notify(...)` or `Str::upper(...)` gives.
    fn callable(call: impl FnOnce(Vec<Expr>) -> Expr) -> Value {
        let given = Param { name: "given".into(), kind: String::new(), written: String::new(), default: None, variadic: true, by_reference: false };
        let body = call(vec![Expr::Call("...".into(), vec![Expr::Variable("given".into())])]);
        keep_closure(Closure { params: vec![given], body, captured: Vec::new(), returns: String::new() })
    }

    /// The object and the name of the method of `$object->method(...)`, as PHP writes the same callable in an array.
    #[cfg(rust_data)]
    pub fn method_of(function: &Value) -> Option<Value> {
        let Callback(id) = function else { return None };
        let index = id.checked_sub(CLOSURES)?;
        STATE.with_borrow(|state| match &state.closures.get(index)?.body {
            Expr::Method(object, name, args, _) => match (&**object, args.as_slice()) {
                (Expr::Literal(object), [Expr::Call(all, given)]) if all == "..." && matches!(given.as_slice(), [Expr::Variable(given)] if given == "given") => {
                    Some(answers::list_of([object.clone(), text(name)]))
                }
                _ => None,
            },
            _ => None,
        })
    }

    /// A list that a function of the test gives: the items of a collection that it made in Rust.
    fn unwrapped(value: Value) -> Value {
        #[cfg(rust_data)]
        return data::objects::opened(&value);
        #[cfg(not(rust_data))]
        value
    }

    /// What a parameter of the types of PHP gets: an integer is a float for `float`. Of other values PHP makes one of the
    /// type, or throws for them, as the file of who calls declares strict types or not. A call of Laravel's own files,
    /// which declare none, `is_weak`; None is a call whose file nobody knows.
    fn typed(param: &Param, value: Value, is_weak: Option<bool>) -> Result<Value> {
        let types: Vec<&str> = param.written.split('|').collect();
        if !types.iter().all(|kind| matches!(*kind, "null" | "int" | "float" | "string" | "bool" | "array")) {
            return Ok(value);
        }
        let own = match &value {
            Null => "null",
            Bool(_) => "bool",
            Int(_) => "int",
            Float(_) => "float",
            Text(_) => "string",
            Array(_) => "array",
            _ => return Ok(value),
        };
        if types.contains(&own) || value == Null && matches!(param.default, Some(Expr::Literal(Null))) {
            return Ok(value);
        }
        let refused = |value: &Value| {
            let given = match value {
                Null => "null",
                Bool(true) => "true",
                Bool(false) => "false",
                _ => own,
            };
            Err(exception_of("TypeError", &format!("Argument (${}) must be of type {}, {given} given", param.name, param.written)))
        };
        match (value, is_weak) {
            (Int(number), _) if types.contains(&"float") => Ok(Float(number as f64)),
            // Strict types or not, null and an array are of none of them.
            (value @ (Null | Array(_)), _) | (value, Some(false)) => refused(&value),
            (value, Some(true)) => match weakly(&types, &value) {
                Weak::Made(made) => Ok(made),
                Weak::Refused => refused(&value),
                Weak::Unsaid => Err(format!("needs PHP (${} gets {}, and it is of type {}: PHP warns of what it loses)", param.name, shown(&value), param.written).into()),
            },
            (value, None) => {
                let why = if crate::factories::STRICT_TYPES.is_none() { ", and not all the files of tests/ declare the same strict_types" } else { "" };
                Err(format!("needs PHP (${} gets {}, and it is of type {}{why})", param.name, shown(&value), param.written).into())
            }
        }
    }

    /// What a function of the tests gives, which declares one of the types of PHP: as a parameter of its own file gets it.
    fn given_as(kind: &str, value: Value) -> Result<Value> {
        let kind = kind.to_ascii_lowercase();
        if !matches!(kind.as_str(), "int" | "float" | "string" | "bool") || !matches!(value, Bool(_) | Int(_) | Float(_) | Text(_)) {
            return Ok(value);
        }
        let param = Param { name: "what it returns".to_owned(), kind: String::new(), written: kind, default: None, variadic: false, by_reference: false };
        typed(&param, value, crate::factories::STRICT_TYPES.map(|strict| !strict))
    }

    /// What a property of this type gets, as `typed()` says it of a parameter.
    pub(super) fn of_type(name: &str, kind: &str, value: Value) -> Result<Value> {
        let written = kind.strip_prefix('?').map_or_else(|| kind.to_ascii_lowercase(), |kind| format!("null|{}", kind.to_ascii_lowercase()));
        if written.is_empty() {
            return Ok(value);
        }
        typed(&Param { name: name.to_owned(), kind: String::new(), written, default: None, variadic: false, by_reference: false }, value, None)
    }

    /// What PHP makes of a value for a parameter of another type, in a call of a file without strict types.
    enum Weak {
        Made(Value),
        Refused,
        /// It changes the value and warns, or the type is a union, which has rules of its own.
        Unsaid,
    }

    fn weakly(types: &[&str], value: &Value) -> Weak {
        let mut own = types.iter().filter(|kind| **kind != "null");
        let (Some(kind), None) = (own.next(), own.next()) else { return Weak::Unsaid };
        let whole = |number: f64| {
            if number.is_nan() || !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&number) {
                Weak::Refused
            } else if number.fract() == 0.0 {
                Weak::Made(Int(number as i64))
            } else {
                Weak::Unsaid
            }
        };
        match (*kind, value) {
            (_, Float(number)) if number.is_nan() => Weak::Unsaid,
            ("string", Bool(_) | Int(_) | Float(_)) => string(value).map_or(Weak::Unsaid, |written| Weak::Made(text(&written))),
            ("int", Bool(is)) => Weak::Made(Int(i64::from(*is))),
            ("int", Float(number)) => whole(*number),
            ("float", Bool(is)) => Weak::Made(Float(f64::from(u8::from(*is)))),
            ("int" | "float", Text(written)) => match numeric(written) {
                None => Weak::Refused,
                Some(Int(number)) if *kind == "float" => Weak::Made(Float(number as f64)),
                Some(Float(number)) if *kind == "int" => whole(number),
                Some(number) => Weak::Made(number),
            },
            ("bool", Int(_) | Float(_) | Text(_)) => Weak::Made(Bool(value.truthy())),
            _ => Weak::Refused,
        }
    }

    /// The number that a text is for PHP, which lets white space be around it. None for another text.
    fn numeric(written: &[u8]) -> Option<Value> {
        let written = std::str::from_utf8(written).ok()?.trim_matches([' ', '\t', '\n', '\r', '\u{b}', '\u{c}']);
        let digits = written.strip_prefix(['+', '-']).unwrap_or(written);
        // Rust reads `inf` and `nan` too.
        if !digits.starts_with(|first: char| first.is_ascii_digit() || first == '.') {
            return None;
        }
        match written.parse() {
            Ok(number) => Some(Int(number)),
            Err(_) => written.parse().ok().map(Float),
        }
    }

    /// The place of a variable that a closure takes by reference, in the variables of both.
    const CELL: &str = "__variable";

    fn cell_of(held: &Value) -> Option<usize> {
        match held.plain_entry(&text(CELL)) {
            Some(Int(at)) => usize::try_from(*at).ok(),
            _ => None,
        }
    }

    fn new_cell(value: Value) -> Value {
        STATE.with_borrow_mut(|state| {
            state.cells.push(value);
            array![CELL => Int(state.cells.len() as i64 - 1)]
        })
    }

    /// What a variable has, wherever it is kept.
    fn in_cell(held: &Value) -> Value {
        match cell_of(held) {
            Some(at) => STATE.with_borrow(|state| state.cells.get(at).cloned()).unwrap_or(Null),
            None => held.clone(),
        }
    }

    /// Whether one of these objects is in what these values have, also through closures and other objects.
    fn leads_to(mut values: Vec<Value>, objects: &[u64]) -> bool {
        let mut seen = std::collections::HashSet::new();
        while let Some(value) = values.pop() {
            match in_cell(&value) {
                Object(id) if objects.contains(&id) => return true,
                value @ Object(id) => {
                    if seen.insert(id) {
                        values.extend(plain_object(&value).into_iter().flat_map(|(_, properties)| properties).map(|(_, value)| value));
                    }
                }
                Callback(id) => {
                    let closure = id.checked_sub(CLOSURES).filter(|_| seen.insert(u64::MAX - id as u64)).and_then(|index| STATE.with_borrow(|state| state.closures.get(index).cloned()));
                    values.extend(closure.into_iter().flat_map(|closure| closure.captured).map(|(_, value)| value));
                }
                Array(items) => values.extend(items.into_iter().map(|(_, value)| value)),
                _ => {}
            }
        }
        false
    }

    fn write_cell(held: &Value, value: Value) {
        if let Some(at) = cell_of(held) {
            STATE.with_borrow_mut(|state| if let Some(slot) = state.cells.get_mut(at) { *slot = value });
        }
    }

    thread_local! {
        /// Whether who calls the next function takes what it leaves in its first parameter.
        static TAKES_BACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Whether it gives what the next function leaves in its parameters by reference to the variables of its call.
        static GIVES_BACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Whether Laravel calls the next function itself, from a file without strict types.
        static IS_WEAK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Whether the code of the tests calls the next function, whose file says what its arguments may be.
        static IS_OWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// The first argument after a call: as it was, unless the function takes it by reference.
    fn left_in_first(function: &Value, args: Vec<Value>) -> Result<Value> {
        let before = args.first().cloned().unwrap_or(Null);
        let by_reference = match function {
            Callback(id) => STATE.with_borrow(|state| id.checked_sub(CLOSURES).and_then(|index| state.closures.get(index)).and_then(|closure| closure.params.first()).is_some_and(|param| param.by_reference)),
            _ => false,
        };
        TAKES_BACK.set(by_reference);
        let (_, after) = invoke_seen(function, args)?;
        Ok(after.filter(|_| by_reference).unwrap_or(before))
    }

    /// What a function gives, and what its first parameter is when it ends.
    fn invoke_seen(function: &Value, args: Vec<Value>) -> Result<(Value, Option<Value>)> {
        let takes_back = TAKES_BACK.replace(false);
        let gives_back = GIVES_BACK.replace(false);
        let is_own = IS_OWN.replace(false);
        let is_weak = if IS_WEAK.replace(false) { Some(true) } else { crate::factories::STRICT_TYPES.map(|strict| !strict).filter(|_| is_own) };
        let passed = STATE.with_borrow_mut(|state| state.passed.take()).unwrap_or_default();
        #[cfg(rust_data)]
        let said = data::objects::passed();
        let Callback(id) = function else { return Err(format!("a call of {}", shown(function)).into()) };
        let args: Vec<Value> = args.into_iter().map(as_object).collect();
        // Below the closures' range: a callback of the case's Rust (`app.register(...)`).
        let Some(index) = id.checked_sub(CLOSURES) else {
            let mut app = Application::current()?;
            let callback = app.shared.borrow().callbacks.get(*id).cloned().ok_or("a callback of another case")?;
            #[cfg(rust_data)]
            let value = data::objects::handing(args, |args| callback(&mut app, args))?;
            #[cfg(not(rust_data))]
            let value = callback(&mut app, args)?;
            #[cfg(rust_data)]
            data::objects::answered(None, &value);
            return Ok((value, None));
        };
        let Some(closure) = STATE.with_borrow(|state| state.closures.get(index).cloned()) else { return Err("a closure of another case".into()) };
        // An item of a collection, which the evaluator has as its text; what it was is still known.
        #[cfg(rust_data)]
        let args: Vec<Value> = args.iter().map(data::objects::opened).collect();
        let mut locals = Vec::new();
        // What is known of a parameter besides its value, which comes after all of them.
        let mut notes = Vec::new();
        let mut args = args.into_iter();
        for param in &closure.params {
            let value = if param.variadic {
                answers::list_of(args.by_ref().map(|value| typed(param, value, is_weak)).collect::<Result<Vec<_>>>()?)
            } else {
                match (args.next(), &param.default) {
                    // `fn (stdClass $row) => $row->total`: a row of the query builder, which is an array here.
                    (Some(Array(row)), _) if param.kind.trim_start_matches(['?', '\\']) == "stdClass" && row.iter().all(|(name, _)| matches!(name, Text(_))) => {
                        object("stdClass", by_name(row)?)
                    }
                    (Some(value), _) => typed(param, value, is_weak)?,
                    (None, Some(default)) => Scope { locals: closure.captured.clone() }.eval(default)?,
                    (None, None) => return Err(format!("${} is not given to the arrow function", param.name).into()),
                }
            };
            // The value of a case doesn't say which enum it is of, and the parameter does.
            let kind = param.kind.trim_start_matches(['?', '\\']);
            if crate::factories::ENUMS.iter().any(|(class, ..)| *class == kind) && matches!(value, Text(_) | Int(_)) {
                notes.push((format!("{}{ENUM_OF}", param.name), list![kind, value.clone()]));
            }
            if let Text(_) = value {
                let is_class = |kind: &str| matches!(kind.rsplit('\\').next(), Some("carbon" | "carbonimmutable" | "carboninterface" | "datetimeinterface" | "datetime" | "datetimeimmutable"));
                let mut kinds = param.written.split('|').filter(|kind| !matches!(*kind, "" | "null")).peekable();
                let untyped = kinds.peek().is_none();
                let could = kinds.clone().any(is_class);
                if could && kinds.all(is_class) || (could || untyped) && DATES.with_borrow(|dates| dates.contains(&value)) {
                    notes.push((format!("{}{MADE}", param.name), Int(Made::Date as i64)));
                } else if param.written == "string" || TEXTS.with_borrow(|texts| texts.contains(&value)) {
                    // PHP makes a text of what it gives to a `string`.
                    notes.push((format!("{}{TEXT}", param.name), Bool(true)));
                }
            }
            locals.push((param.name.clone(), value));
        }
        // They are of this call, and not of those that its body makes.
        let _ = (DATES.take(), TEXTS.take());
        let given = locals.clone();
        for (at, param) in closure.params.iter().enumerate().filter(|(_, param)| !param.variadic) {
            let places = match passed.get(at) {
                Some(places) => places.clone(),
                None => Scope::unknown(&locals[at].1, param),
            };
            if !places.is_empty() {
                locals.push((format!("{}{DATED}", param.name), Scope::note(&places)));
            }
        }
        locals.extend(notes);
        // What is known of a variable outside says nothing of a parameter with its name.
        let of_parameter = |local: &str| closure.params.iter().any(|param| [DATED, MADE, ENUM_OF, TEXT, SENT].iter().any(|note| local.strip_suffix(note) == Some(&param.name)));
        #[cfg(rust_data)]
        let taken: Vec<String> = closure.captured.iter().map(|(local, _)| local.clone()).collect();
        locals.extend(closure.captured.into_iter().filter(|(local, _)| !of_parameter(local)));
        let mut scope = Scope { locals };
        // This function's own calls get other things.
        let of_collections = STATE.with_borrow_mut(|state| std::mem::take(&mut state.of_collections));
        if let (true, Some(param), Some((_, Array(_)))) = (of_collections, closure.params.first(), given.first()) {
            scope.locals.push((format!("{}{MADE}", param.name), Int(Made::Collection as i64)));
        }
        #[cfg(rust_data)]
        if !matches!(closure.body, Expr::Block(_) | Expr::Keeping(..)) {
            scope.keeps_lazy(&closure.body)?;
        }
        #[cfg(rust_data)]
        let taken: Vec<String> = taken.into_iter().filter(|local| !closure.params.iter().any(|param| param.name == *local)).collect();
        #[cfg(rust_data)]
        let value = {
            let mut writes = Vec::new();
            assigned_variables(&closure.body, &mut writes);
            let params = closure.params.iter().zip(said).filter(|(param, _)| !param.variadic && !param.by_reference && !writes.contains(&param.name));
            let params = params.filter_map(|(param, said)| Some((param.name.clone(), said?))).collect();
            data::objects::in_function(|name| taken.iter().any(|local| local == name), params, || scope.signed(&closure.body))
        };
        #[cfg(not(rust_data))]
        let value = scope.signed(&closure.body);
        STATE.with_borrow_mut(|state| state.of_collections = of_collections);
        for param in closure.params.iter().filter(|param| param.by_reference) {
            let left = scope.locals.iter().find(|(name, _)| name.strip_suffix(SHARED) == Some(&param.name)).and_then(|(_, slot)| plain_object(slot));
            let left = left.and_then(|(_, properties)| properties.into_iter().find(|(name, _)| name == "value"));
            if let (Some((_, left)), Some((_, held))) = (left, scope.locals.iter_mut().find(|(name, _)| *name == param.name)) {
                *held = left;
            }
        }
        for (at, param) in closure.params.iter().enumerate().skip(usize::from(takes_back)).filter(|(_, param)| param.by_reference) {
            let held = scope.locals.iter().find(|(name, _)| *name == param.name).map(|(_, value)| value);
            // A closure that has it by reference may outlive the call, and change what the caller has.
            if value.is_ok() && held.is_some_and(|held| cell_of(held).is_some()) {
                return Err(format!("needs PHP (a function whose closure takes ${}, which is by reference, by reference too)", param.name).into());
            }
            let after = held.map(in_cell);
            if value.is_ok() && after != given.iter().find(|(name, _)| *name == param.name).map(|(_, value)| value.clone()) {
                // `&...$rest` is an array of what several variables have, and none of them has it. A date or a collection
                // is a text or an array here, and the variable of the call wouldn't know which.
                if let Some(after) = after.filter(|_| gives_back && !param.variadic && scope.made(&Expr::Variable(param.name.clone())).is_none() && scope.numbered(&param.name, false).is_empty()) {
                    write_argument(at, after);
                    continue;
                }
                return Err(format!("needs PHP (a function that changes ${}, which it takes by reference)", param.name).into());
            }
        }
        let value = given_as(&closure.returns, value?)?;
        #[cfg(rust_data)]
        data::objects::answered(Some(&closure.body), &value);
        let first = closure.params.first().and_then(|param| scope.locals.iter().find(|(name, _)| *name == param.name)).map(|(_, value)| in_cell(value));
        Ok((value, first))
    }

    fn text_of_key(model: &Value, key: &str) -> Result<Value> {
        Ok(text(&string(&attribute(model, key)?)?))
    }

    /// laravel-json-api's assertions (cloudcreativity/json-api-testing): the status and the media
    /// type, then the expected members as subsets (array_replace_recursive) of the document's.
    fn json_api_assert(response: &Response, kind: Option<&str>, name: &str, args: &[Value]) -> Result<()> {
        // A model, or its key, is the resource identifier of the request's type.
        let resource = |value: &Value| -> Result<Value> {
            let id = match value {
                // An identifier that a test writes may have the model as its id.
                Array(members) => {
                    let members = members.iter().map(|(name, member)| {
                        let of = if *name == text("id") { model(member) } else { None };
                        Ok((name.clone(), of.map_or_else(|| Ok(member.clone()), |of| text_of_key(member, info(&of.class)?.key))?))
                    });
                    return Ok(Array(members.collect::<Result<_>>()?));
                }
                Int(_) | Text(_) => value.clone(),
                other => {
                    let found = model(other).ok_or_else(|| format!("{} as a JSON:API resource", shown(other)))?;
                    attribute(other, info(&found.class)?.key)?
                }
            };
            let kind = kind.ok_or("You must set an expected resource type on your test.")?;
            Ok(array!["type" => text(kind), "id" => text(&string(&id)?)])
        };
        let resources = |value: &Value| -> Result<Vec<Value>> { array_items(value.clone()).into_iter().map(|(_, item)| resource(&item)).collect() };
        fn subset(expected: &Value, actual: &Value) -> bool {
            match (expected, actual) {
                (Array(expected), Array(actual)) => {
                    expected.iter().all(|(key, value)| actual.iter().find(|(member, _)| member == key).is_some_and(|(_, member)| subset(value, member)))
                }
                (Array(_), _) => false,
                _ => expected == actual,
            }
        }
        let identified = |expected: &Value, actual: &Value| {
            let has = |member: &str| actual.plain_entry(&text(member)).is_some();
            subset(expected, actual) && has("type") && has("id") && !["attributes", "relationships", "links"].into_iter().any(has)
        };
        let document = response.body_json().cloned().unwrap_or(Null);
        let at = |pointer: &str| document.plain_entry(&text(pointer)).cloned();
        let shown_document = || String::from_utf8_lossy(response.body.as_deref().unwrap_or_default()).chars().take(600).collect::<String>();
        let content = |status: Option<i64>| -> Result<()> {
            if let Some(status) = status {
                if response.status != status {
                    return Err(format!("expected the status {status}, the response was {}: {}", response.status, shown_document()).into());
                }
            }
            let media = response.header("content-type").unwrap_or_default();
            if media != "application/vnd.api+json" {
                return Err(format!("Expecting content with media type application/vnd.api+json, got {media:?}").into());
            }
            if response.body.as_deref().unwrap_or_default().is_empty() {
                return Err("Expecting HTTP body to have content.".into());
            }
            Ok(())
        };
        // OnlySubsetsInList: each member of the list is one of the expected, and each expected is in it.
        let only = |expected: &[Value], pointer: &str| -> Result<()> {
            let Some(Array(actual)) = at(pointer) else { return Err(format!("no list at /{pointer}: {}", shown_document()).into()) };
            let fits = actual.iter().all(|(_, item)| expected.iter().any(|wanted| subset(wanted, item)))
                && expected.iter().all(|wanted| actual.iter().any(|(_, item)| subset(wanted, item)));
            if !fits {
                return Err(format!("the list at /{pointer} is not only {}: {}", shown(&answers::list_of(expected.iter().cloned())), shown_document()).into());
            }
            Ok(())
        };
        match (name, args) {
            ("assertFetchedOne", [expected, ..]) => {
                content(Some(200))?;
                if !subset(&resource(expected)?, &at("data").unwrap_or(Null)) {
                    return Err(format!("/data is not {}: {}", shown(&resource(expected)?), shown_document()).into());
                }
            }
            ("assertFetchedMany", [expected, ..]) => {
                content(Some(200))?;
                only(&resources(expected)?, "data")?;
            }
            ("assertFetchedManyInOrder", [expected, ..]) if array_items(expected.clone()).is_empty() => {
                return json_api_assert(response, kind, "assertFetchedNone", &[]);
            }
            ("assertFetchedManyInOrder", [expected, ..]) => {
                content(Some(200))?;
                let expected = resources(expected)?;
                let Some(Array(actual)) = at("data") else { return Err(format!("no list at /data: {}", shown_document()).into()) };
                if expected.len() > actual.len() || !expected.iter().zip(&actual).all(|(wanted, (_, item))| subset(wanted, item)) {
                    return Err(format!("/data is not in order {}: {}", shown(&answers::list_of(expected)), shown_document()).into());
                }
            }
            // The resource identifiers of a relationship, which have nothing of the resources but their type and id.
            ("assertFetchedToOne", [expected]) => {
                content(Some(200))?;
                let wanted = resource(expected)?;
                if !at("data").is_some_and(|data| identified(&wanted, &data)) {
                    return Err(format!("/data is not the identifier {}: {}", shown(&wanted), shown_document()).into());
                }
            }
            ("assertFetchedToMany" | "assertFetchedToManyInOrder", [expected]) if array_items(expected.clone()).is_empty() => {
                return json_api_assert(response, kind, "assertFetchedNone", &[]);
            }
            ("assertFetchedToMany" | "assertFetchedToManyInOrder", [expected]) => {
                content(Some(200))?;
                let expected = resources(expected)?;
                let Some(Array(actual)) = at("data") else { return Err(format!("no list at /data: {}", shown_document()).into()) };
                let fits = if name == "assertFetchedToMany" {
                    actual.iter().all(|(_, item)| expected.iter().any(|wanted| identified(wanted, item))) && expected.iter().all(|wanted| actual.iter().any(|(_, item)| identified(wanted, item)))
                } else {
                    expected.len() <= actual.len() && expected.iter().zip(&actual).all(|(wanted, (_, item))| subset(wanted, item)) && actual.iter().all(|(_, item)| identified(&list![], item))
                };
                if !fits {
                    return Err(format!("/data is not the identifiers {}: {}", shown(&answers::list_of(expected)), shown_document()).into());
                }
            }
            ("assertFetchedNone", []) => {
                content(Some(200))?;
                if !matches!(at("data"), Some(Array(items)) if items.is_empty()) {
                    return Err(format!("/data is not an empty list: {}", shown_document()).into());
                }
            }
            ("assertFetchedNull", []) => {
                content(Some(200))?;
                if at("data") != Some(Null) {
                    return Err(format!("/data is not null: {}", shown_document()).into());
                }
            }
            // One of the errors has these members; without any, the status of the response.
            ("assertHasError", [status, rest @ ..]) if rest.len() <= 1 => {
                content(Some(int_of(status)?))?;
                let error = rest.first().filter(|error| !array_items((*error).clone()).is_empty()).cloned();
                let error = error.unwrap_or_else(|| array!["status" => text(&response.status.to_string())]);
                let Some(Array(errors)) = at("errors") else { return Err(format!("no list at /errors: {}", shown_document()).into()) };
                if !errors.iter().any(|(_, found)| subset(&error, found)) {
                    return Err(format!("no error is {}: {}", shown(&error), shown_document()).into());
                }
            }
            ("assertErrorStatus", [error, ..]) => {
                let status = error.plain_entry(&text("status")).ok_or("Expecting error to have a status member.")?;
                // (int) $error['status']: JSON:API gives it as a string.
                content(Some(string(status)?.trim().parse::<i64>().map_err(|_| format!("the error status {}", shown(status)))?))?;
                if at("data").is_some() {
                    return Err(format!("the error document has /data: {}", shown_document()).into());
                }
                only(std::slice::from_ref(error), "errors")?;
            }
            // Each error fits one of these and each of these an error, in any order. With $strict false PHP compares with ==.
            ("assertErrors", [status, Array(errors)] | [status, Array(errors), Bool(true)]) => {
                content(Some(int_of(status)?))?;
                only(&errors.iter().map(|(_, error)| error.clone()).collect::<Vec<_>>(), "errors")?;
            }
            ("assertCreatedWithServerId", [location, expected, ..]) => {
                content(Some(201))?;
                let expected = resource(expected)?;
                let data = at("data").unwrap_or(Null);
                if !subset(&expected, &data) {
                    return Err(format!("/data is not {}: {}", shown(&expected), shown_document()).into());
                }
                let id = data.plain_entry(&text("id")).cloned().unwrap_or(Null);
                if matches!(&id, Null) || id == text("") {
                    return Err("Expecting content to contain a resource id.".into());
                }
                let header = response.header("location");
                match location {
                    Null if header.is_some() => return Err(format!("Expecting no Location header, got {header:?}").into()),
                    Null => {}
                    location => {
                        let wanted = format!("{}/{}", string(location)?.trim_end_matches('/'), string(&id)?);
                        if header.as_deref() != Some(wanted.as_str()) {
                            return Err(format!("expected the Location {wanted}, got {header:?}").into());
                        }
                    }
                }
            }
            ("assertIncluded", [expected, ..]) => {
                content(None)?;
                only(&resources(expected)?, "included")?;
            }
            // The list may have others, and the type is the one of the check, not the one of the request.
            ("assertIsIncluded", [of, id, ..]) => {
                let id = model(id).map_or_else(|| Ok(id.clone()), |found| attribute(id, info(&found.class)?.key))?;
                let wanted = array!["type" => of.clone(), "id" => text(&string(&id)?)];
                let is_there = matches!(at("included"), Some(Array(all)) if all.iter().any(|(_, item)| subset(&wanted, item)));
                if !is_there {
                    return Err(format!("/included has no {}: {}", shown(&wanted), shown_document()).into());
                }
            }
            ("assertDoesntHaveIncluded", []) => {
                content(None)?;
                if at("included").is_some() {
                    return Err("Document has included resources.".into());
                }
            }
            ("assertExactMeta", [expected, ..]) => {
                content(None)?;
                let meta = at("meta").unwrap_or(Null);
                if !(subset(expected, &meta) && subset(&meta, expected)) {
                    return Err(format!("/meta is not {}: {}", shown(expected), shown(&meta)).into());
                }
            }
            _ => return Err(format!("->{name}() of a JSON:API response").into()),
        }
        Ok(())
    }

    fn response_of(value: &Value) -> Option<std::rc::Rc<Response>> {
        let Object(id) = value else { return None };
        RESPONSES.with_borrow(|all| all.get(id).cloned())
    }

    fn constant(class: &str, name: &str) -> Result<Value> {
        if name == "class" {
            return Ok(text(class));
        }
        if let Some(status) = answers::status(class, name) {
            return Ok(Int(status));
        }
        if let Some(value) = language::class_constant(class, name)? {
            return Ok(value);
        }
        let class = class.trim_start_matches('\\');
        let cases = || crate::factories::ENUMS.iter().filter(|(_, case, _)| *case == name);
        let mut named = cases().filter(|(owner, ..)| !class.contains('\\') && short(owner) == class);
        let first = named.next();
        let found = cases().find(|(owner, ..)| *owner == class).or_else(|| cases().find(|(owner, ..)| imports(owner, class)));
        if found.is_none() && first.is_some_and(|(_, _, value)| named.any(|(_, _, other)| other != value)) {
            return Err(format!("{class}::{name}, which several classes have").into());
        }
        found
            .or(first)
            .map(|(_, _, value)| parse_json(value.as_bytes()).unwrap_or(Null))
            .or_else(|| cases_of(class, name))
            .or_else(|| language::constant(&format!("{class}::{name}")))
            .ok_or_else(|| format!("{class}::{name}").into())
    }

    /// `['card' => Engine::Card]`, a constant of the application: its cases are noted, as the step has only their values.
    fn cases_of(class: &str, name: &str) -> Option<Value> {
        let (_kind, json) = case_constant(class, name)?;
        let cases = parse_json(json.as_bytes())?;
        #[cfg(rust_data)]
        data::objects::cases(_kind, &cases);
        Some(cases)
    }

    /// The enum and the JSON of such a constant.
    fn case_constant(class: &str, name: &str) -> Option<(&'static str, &'static str)> {
        let class = class.trim_start_matches('\\');
        let named = || crate::factories::CASE_CONSTANTS.iter().filter(|(_, constant, ..)| *constant == name);
        named().find(|(owner, ..)| *owner == class).or_else(|| named().find(|(owner, ..)| imports(owner, class))).map(|(.., kind, json)| (*kind, *json))
    }

    /// For a helper `Class->method` whose method has a parameter by reference (`&$total`): what it leaves in the
    /// argument at that position.
    pub fn write_argument(position: usize, value: Value) {
        WRITTEN.with_borrow_mut(|written| written.push((position, value)));
    }

    /// The helper of this name, for what the case gives it: see `language::unplaced()`.
    pub(crate) fn helper(name: &str) -> Option<impl Fn(Vec<Value>) -> Result<Value> + Copy + use<>> {
        let (name, found) = named_helper(name)?;
        Some(move |args: Vec<Value>| match language::unplaced(name, &args) {
            Some(why) => Err(why.into()),
            None => found(args),
        })
    }

    /// The same as it is, for what says where the application takes an object of the test.
    pub(crate) fn place_of(name: &str) -> Option<Helper> {
        named_helper(name).map(|(_, helper)| helper)
    }

    fn named_helper(name: &str) -> Option<(&'static str, Helper)> {
        let base = helper_name(name);
        static KNOWN: std::sync::OnceLock<HashMap<&'static str, Helper>> = std::sync::OnceLock::new();
        // The first of a name wins.
        let known = KNOWN.get_or_init(|| helpers().iter().rev().copied().collect());
        let found = known.get_key_value(base).map(|(name, helper)| (*name, *helper));
        #[cfg(rust_data)]
        if found.is_some() {
            logs::worked();
        }
        found
    }

    /// The helpers of the project, which has hundreds: read once.
    pub fn helpers() -> &'static [(&'static str, Helper)] {
        static ALL: std::sync::OnceLock<Vec<(&'static str, Helper)>> = std::sync::OnceLock::new();
        ALL.get_or_init(crate::helpers::helpers)
    }

    /// Notes what a step passed over: if its case then fails, it is one that needs PHP.
    pub fn skip(reason: String) {
        STATE.with_borrow_mut(|state| {
            if !state.skipped.contains(&reason) {
                state.skipped.push(reason);
            }
        });
    }

    /// The helper of the project for an event of a model, unless nothing hears that event now.
    fn hook(info: &ModelInfo, event: &str) -> Option<Helper> {
        #[cfg(rust_data)]
        if data::quiet() {
            return None;
        }
        place_of(&format!("{}::{event}", short(info.class))).filter(|_| !events::is_muted(event))
    }

    /// An event before a write (`saving`, `creating`, `updating`), wherever the write comes from
    /// (a step, a helper): the helper `Task::updating`
    /// gets the columns written and the model (null when new) and gives the columns back.
    fn before_event(info: &ModelInfo, event: &str, row: &mut Vec<(String, Value)>, model: &Value) -> Result<()> {
        if let Some(hook) = hook(info, event) {
            let columns = events::columns(row);
            if let Array(changed) = hook(vec![columns, model.clone()])? {
                *row = by_name(changed)?;
            }
        }
        Ok(())
    }

    /// An event after a write (`created`, `updated`, `saved`) or around a delete (`deleting`,
    /// `deleted`): the helper gets the model.
    fn after_event(info: &ModelInfo, event: &str, model: &Value) -> Result<()> {
        if let Some(hook) = hook(info, event) {
            hook(vec![model.clone()])?;
        }
        Ok(())
    }

    pub fn function(name: &str, args: Vec<Value>) -> Result<Value> {
        #[cfg(rust_data)]
        if let Some(value) = bindings::function(name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if matches!(name, "__" | "trans") && !args.is_empty() && args.len() <= 3 {
            if let Some(line) = line(&args)? {
                return Ok(line);
            }
        }
        #[cfg(rust_data)]
        if name == "trans_choice" && (2..=4).contains(&args.len()) {
            if let Some(line) = choice(&args)? {
                return Ok(line);
            }
        }
        if let Some(value) = openssl::function(name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = mailer::function(name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = forms::function(name, &args)? {
            return Ok(value);
        }
        // That of the configuration is asked only for what the case didn't set.
        if let Some(helper) = helper(name).filter(|_| name != "config") {
            return helper(args);
        }
        if let Some(value) = xml::function(name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = data::function(name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = steps::function(name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = logs::function(name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = facades::function(name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = tenancy::function(name, &args)? {
            return Ok(value);
        }
        let args = generators::opened(name, args)?;
        #[cfg(rust_data)]
        if let Some(value) = environment::function(name, &args)? {
            return Ok(value);
        }
        // One of the files that the tests share, which their classes call.
        #[cfg(rust_data)]
        if let Some((_, source)) = crate::factories::TEST_FUNCTIONS.iter().find(|(known, _)| *known == name.trim_start_matches('\\')) {
            return invoke(&php(source, Vec::new())?, args);
        }
        Ok(match (name, args.as_slice()) {
            ("now", []) => text(&now()),
            ("now", [name @ Text(_)]) if zone().iana_name() == Some(string(name)?.as_str()) => text(&now()),
            ("time", []) => Int(laravel::now().timestamp().as_second()),
            // The application in Rust has registered its routes and its channels when the test loads their file again.
            ("require", [file]) if string(file)?.contains("/routes/") => Null,
            #[cfg(rust_data)]
            ("setTestEnvironment", [setting]) => environment::put(&string(setting)?),
            #[cfg(rust_data)]
            ("require", [file]) => match environment::data_of(&string(file)?) {
                Ok(data) => {
                    data::objects::listed_by_helper(&data);
                    data
                }
                // The settings that the environment changes, which a helper of the project says.
                Err(why) => environment::file(&string(file)?).ok_or(why)?,
            },
            #[cfg(not(rust_data))]
            ("require", [file]) => return Err(format!("needs PHP (require {})", string(file)?).into()),
            // No PHP runs, so no double of PHPUnit expects a call.
            ("mockExpectations", []) => Int(doubles::count()),
            // A double of the test declares PHP classes; declaring them changes nothing in the
            // application in Rust. A step that uses one needs PHP there.
            (double, []) if short(double).starts_with("pestRustDouble_") => Null,
            #[cfg(rust_data)]
            ("resolve" | "app", [Text(class)]) if !crate::app_facts::ROLES.is_empty() && String::from_utf8_lossy(class).trim_start_matches('\\') == packages::REGISTRAR => packages::registrar(),
            #[cfg(rust_data)]
            ("resolve" | "app", [Text(class)]) if seeders::is_seeder(&String::from_utf8_lossy(class)) => seeders::make(&String::from_utf8_lossy(class))?,
            #[cfg(all(rust_data, not(php_application)))]
            ("recordHistory", [_]) if guzzle::function(name, &args).is_some() => guzzle::function(name, &args).ok_or("a history")?,
            ("mockTarget", [double]) => doubles::target(double),
            ("expectsTarget", [target]) => target.clone(),
            ("jsonApiType", [builder, kind]) => method_of_json_api(builder, "expects", std::slice::from_ref(kind))?,
            ("resolve" | "app", [Text(class)]) if doubles::resolved(&String::from_utf8_lossy(class)).is_some() => {
                doubles::resolved(&String::from_utf8_lossy(class)).ok_or("a bound service")?
            }
            #[cfg(rust_data)]
            ("resolve" | "app", [Text(class)]) if class.as_slice() == b"router" || String::from_utf8_lossy(class).trim_start_matches('\\') == support::ROUTER => object(support::ROUTER, Vec::new()),
            #[cfg(all(rust_data, not(php_application)))]
            ("resolve" | "app", [Text(class)]) if String::from_utf8_lossy(class).trim_start_matches('\\') == BUS => object(BUS, Vec::new()),
            // The [rust] helpers say which services of the application in PHP they have, by resolve().
            ("app", [Text(_)]) if helper("resolve").is_some() => helper("resolve").ok_or("a helper")?(args)?,
            #[cfg(rust_data)]
            ("resolve" | "app", [Text(class)]) if class.ends_with(steps::resources::SERVERS.as_bytes()) && helper("Server::resources").is_some() => object(steps::resources::SERVERS, Vec::new()),
            #[cfg(rust_data)]
            ("resolve" | "app", [Text(class)]) if class.ends_with(steps::schedule::SCHEDULE.as_bytes()) => object(steps::schedule::SCHEDULE, Vec::new()),
            ("resolve" | "app", [Text(class)]) => {
                doubles::unbound()?;
                let name = String::from_utf8_lossy(class).trim_start_matches('\\').to_owned();
                // The one of the container, when the application gives it more than `new` does.
                if let Some(helper) = helper(&format!("{}::resolve", short(&name))) {
                    return helper(Vec::new());
                }
                // A service whose work the helpers of the project give to the application in Rust: `Service->method`.
                if let Some(object) = language::of_application(&name, &[])? {
                    return Ok(object);
                }
                if let Some(made) = language::injected(&name, &[])? {
                    return Ok(made);
                }
                let asked = format!("resolve({})", short(&name));
                return Err(lacks(&name, &asked).unwrap_or_else(|| format!("needs PHP ({asked}: a service that only PHP has)")).into());
            }
            // `app($class, ['name' => $value])`: the arguments of its constructor by their names.
            ("resolve" | "app", [Text(name), Array(given)]) => {
                let class = String::from_utf8_lossy(name).into_owned();
                language::injected(&class, given)?.ok_or_else(|| {
                    let asked = format!("resolve({}, [...])", short(&class));
                    lacks(&class, &asked).unwrap_or_else(|| format!("needs PHP ({asked}: a service that only PHP has)"))
                })?
            }
            // The adapter's function that only says of which class the disk is.
            ("filesystemAdapter", [disk]) => disk.clone(),
            // The same of a file of a disk, before it writes on it.
            ("testDiskPath", [path]) => path.clone(),
            // The adapter's checks of what a dynamic step names: `$class::factory()` is of a model.
            ("modelClass", [class @ Text(name)]) if info(&String::from_utf8_lossy(name)).is_ok() => class.clone(),
            ("offsetValue", [object, key]) => php("$object[$key]\0object\0key", vec![object.clone(), key.clone()])?,
            // A static method of the traits of the test case, which only the case can call.
            #[cfg(rust_data)]
            ("traitFixture", [name, Array(_)]) if data::case_has(&format!("::{}", string(name)?)) || data::case_has(&string(name)?) => {
                method(&Object(u64::MAX), &Expr::Literal(Null), &string(name)?, Vec::new())?
            }
            // `Closure::bind(fn () => $this->{$method}(...$args), $service, Service::class)()`: a method of the application.
            ("boundApplicationCall", [_, subject, Text(method), Array(given)]) if args[3].is_list() => {
                let value = call_method(subject, &String::from_utf8_lossy(method), given.iter().map(|(_, value)| value.clone()).collect())?;
                // The arguments were copies.
                WRITTEN.take();
                value
            }
            // What the method gives, and its arguments as it leaves them.
            #[cfg(rust_data)]
            ("invokeWith", [reflected, on, Array(given)]) if args[2].is_list() => {
                let mut values: Vec<Value> = given.iter().map(|(_, value)| value.clone()).collect();
                let value = call_method(reflected, "invoke", std::iter::once(on.clone()).chain(values.iter().cloned()).collect())?;
                for (position, left) in WRITTEN.take() {
                    *values.get_mut(position).ok_or("an argument by reference")? = left;
                }
                list![value, answers::list_of(values)]
            }
            // A row of a provider of the tests, by its key.
            ("fixtureRow", [class, provider, _, key, Int(size)]) => {
                let rows = static_call(&string(class)?, &string(provider)?, Vec::new())?;
                match rows.plain_entry(&array_key(key)?) {
                    Some(row @ Array(items)) if row.is_list() && items.len() as i64 == *size => row.clone(),
                    _ => return Err("Unexpected fixture row shape".into()),
                }
            }
            // The adapter's wrappers of a closure: the closure itself here.
            ("asClosure" | "bindContext", [function @ Callback(_)]) => function.clone(),
            // Any object with __invoke, and `[$object, 'method']`.
            #[cfg(rust_data)]
            ("asClosure", [callable @ (Object(_) | Array(_))]) => callable.clone(),
            // A function of the application, by its name.
            #[cfg(rust_data)]
            ("applicationFunction", [function @ Text(_), ..]) => function.clone(),
            // A method of a service named as a check, which throws when it doesn't hold: `$service->method(...)`.
            ("applicationGuard", [service, method, ..]) => php(&format!("$service->{}(...)", string(method)?), vec![service.clone()])?,
            #[cfg(rust_data)]
            ("loadOperation", [file, _]) => seeders::operation(&string(file)?)?,
            // Its checks of a by-reference parameter, about classes that need PHP anyway.
            ("byValue", [value, _, _]) | ("byValueCall", [value, _]) => value.clone(),
            #[cfg(rust_data)]
            ("response", []) => object(routes::FACTORY, Vec::new()),
            #[cfg(rust_data)]
            ("response", args) => routes::response("make", args)?,
            ("throw_if" | "throw_unless", [condition, exception @ ..]) => {
                if condition.truthy() != (name == "throw_if") {
                    return Ok(condition.clone());
                }
                let (class, message) = match exception {
                    [] => ("RuntimeException".to_owned(), text("")),
                    [Text(class), message @ ..] if language::exception(&String::from_utf8_lossy(class), &[]).is_some() => {
                        (String::from_utf8_lossy(class).into_owned(), message.first().cloned().unwrap_or_else(|| text("")))
                    }
                    [Text(message), ..] => ("RuntimeException".to_owned(), Text(message.clone())),
                    [thrown, ..] => return Err(language::thrown(thrown)?),
                };
                let exception = language::exception(&class, &[message]).ok_or_else(|| format!("needs PHP ({name}() with {class})"))??;
                return Err(language::thrown(&exception)?);
            }
            ("tap", [value, function @ Callback(_)]) => {
                invoke(function, vec![value.clone()])?;
                value.clone()
            }
            // config('key', $default): a value the case set; the evaluator's own timezone, UTC.
            ("config", [key, rest @ ..]) if matches!(key, Text(_)) && rest.len() <= 1 => read_config(&string(key)?, rest.first())?,
            // config(): the repository, whose reads are ->get('key'), ->string('key')...
            ("config", []) => array!["__config" => Null],
            ("config", [Array(values)]) => {
                #[cfg(rust_data)]
                let given = values;
                let mut values = by_name(values.clone())?;
                #[cfg(all(rust_data, not(php_application)))]
                {
                    let mut rest = Vec::new();
                    for (key, value) in values {
                        if !connections::configure(&key, &value)? {
                            rest.push((key, value));
                        }
                    }
                    values = rest;
                }
                config(&mut values)?;
                #[cfg(rust_data)]
                crate::browser_data::configured(given)?;
                Null
            }
            ("(object)", [Array(properties)]) => object("stdClass", by_name(properties.clone())?),
            #[cfg(rust_data)]
            // What a helper gives for an object that PHP walks: its items are the property `getIterator()`.
            ("iterator_to_array", [value, rest @ ..]) if plain_object(value).is_some_and(|(_, properties)| properties.iter().any(|(name, _)| name == "getIterator()")) => {
                let items = attribute(value, "getIterator()")?;
                return function("iterator_to_array", std::iter::once(items).chain(rest.iter().cloned()).collect());
            }
            ("(string)" | "strval", [value]) if plain_object(value).is_some_and(|(class, _)| helper(&format!("{}->__toString", short(&class))).is_some()) => {
                method(value, &Expr::Literal(Null), "__toString", Vec::new())?
            }
            ("(string)" | "strval", [value]) if workbooks::is_rich(value) => method(value, &Expr::Literal(Null), "getPlainText", Vec::new())?,
            ("(string)" | "strval", [value]) => Text(bytes_of(value)?),
            // str_replace with lists: each search by the replacement at its place, or "".
            ("str_replace", [Array(searches), replace, subject]) if !matches!(subject, Array(_)) => {
                let mut subject = bytes_of(subject)?;
                for (index, (_, search)) in searches.iter().enumerate() {
                    let replacement = match replace {
                        Array(replacements) => replacements.get(index).map(|(_, value)| bytes_of(value)).transpose()?.unwrap_or_default(),
                        other => bytes_of(other)?,
                    };
                    subject = replace_bytes(subject, &bytes_of(search)?, &replacement);
                }
                Text(subject)
            }
            ("str_replace", [search, replace, subject]) if !matches!(subject, Array(_)) => Text(replace_bytes(bytes_of(subject)?, &bytes_of(search)?, &bytes_of(replace)?)),
            ("base64_encode", [value]) => text(&base64_encode(&value.clone().concat_bytes()?)),
            ("base64_decode", [value, rest @ ..]) if rest.len() <= 1 => match base64_decode(&bytes_of(value)?, rest.first().is_some_and(Value::truthy)) {
                Some(bytes) => Text(bytes),
                None => Bool(false),
            },
            // Byte by byte, up to the shorter list; the last of a repeated byte counts.
            ("strtr", [subject, from, to]) => {
                let mut table: Vec<u8> = (0..=255).collect();
                for (from, to) in bytes_of(from)?.into_iter().zip(bytes_of(to)?) {
                    table[usize::from(from)] = to;
                }
                Text(bytes_of(subject)?.into_iter().map(|byte| table[usize::from(byte)]).collect())
            }
            ("strtr", [subject, Array(pairs)]) => {
                // The longest key first, as PHP replaces.
                let mut pairs: Vec<(String, String)> = pairs.iter().map(|(key, value)| Ok((string(key)?, string(value)?))).collect::<Result<_>>()?;
                pairs.sort_by_key(|(key, _)| std::cmp::Reverse(key.len()));
                let subject = string(subject)?;
                let mut out = String::new();
                let mut at = 0;
                while at < subject.len() {
                    match pairs.iter().find(|(key, _)| !key.is_empty() && subject[at..].starts_with(key.as_str())) {
                        Some((key, value)) => {
                            out.push_str(value);
                            at += key.len();
                        }
                        None => {
                            let c = subject[at..].chars().next().unwrap_or_default();
                            out.push(c);
                            at += c.len_utf8();
                        }
                    }
                }
                text(&out)
            }
            ("(int)" | "(integer)" | "(float)", [value]) if xml::is_simple(value) => function(name, vec![text(&string(value)?)])?,
            ("(int)" | "(integer)", [value]) => match value {
                Float(number) => Int(float_to_int(*number)),
                Bool(flag) => Int(*flag as i64),
                Null => Int(0),
                Text(bytes) => match Number::prefix(bytes) {
                    // PHP reads "9223372036854775808e" as the smallest integer, not the largest.
                    Some(number) if number.overflows && number.end < bytes.len() => return Err("an integer too large, with text after it".into()),
                    number => Int(number.map_or(0, |number| number.int)),
                },
                other => Int(int_of(other)?),
            },
            // A number keeps its value: string() rounds a float to PHP's 14 digits.
            ("(float)", [value]) => match value {
                Float(number) => Float(*number),
                Int(number) => Float(*number as f64),
                Bool(flag) => Float(f64::from(u8::from(*flag))),
                Null => Float(0.0),
                Text(bytes) => Float(Number::prefix(bytes).map_or(0.0, |number| number.float)),
                other => return Err(format!("(float) of {}", shown(other)).into()),
            },
            ("(bool)" | "(boolean)", [value]) => Bool(value.truthy()),
            ("(array)", [value]) if xml::is_simple(value) => return Err("needs PHP ((array) of a SimpleXMLElement)".into()),
            ("(array)", [value]) => match value {
                Array(_) => value.clone(),
                Null => list![],
                object @ Object(_) if plain_object(object).is_some_and(|(class, _)| class == "stdClass") => {
                    Array(plain_object(object).map(|(_, properties)| properties).unwrap_or_default().into_iter().map(|(name, value)| Ok((array_key(&text(&name))?, value))).collect::<Result<_>>()?)
                }
                other => list![other.clone()],
            },
            ("urlencode" | "rawurlencode", [value]) => text(&url_encode(&string(value)?, name == "urlencode")),
            ("json_encode", [value, rest @ ..]) if rest.len() <= 1 => {
                let flags = rest.first().map_or(Ok(0), int_of)?;
                if flags & !(JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR | language::JSON_FLAGS) != 0 {
                    return Err(format!("json_encode() with the flags {flags}").into());
                }
                let mut out = String::new();
                php_json(value, flags, &mut out)?;
                text(&language::laid_out(&out, flags))
            }
            ("json_decode", [value, rest @ ..]) => match language::decoded(&bytes_of(value)?, rest)? {
                Some(found) => found,
                None if rest.get(2).is_some_and(|flags| int_of(flags).is_ok_and(|flags| flags & JSON_THROW_ON_ERROR != 0)) => {
                    return Err("json_decode() of invalid JSON, which throws".into());
                }
                None => Null,
            },
            ("count", [Array(items)]) => Int(items.len() as i64),
            ("count", [held]) if array_object(held).is_some() => Int(array_object(held).map_or(0, |storage| array_items(storage).len()) as i64),
            // What a false one does is a setting of PHP.
            ("assert", [value, rest @ ..]) if rest.len() <= 1 && value.truthy() => Bool(true),
            ("is_int", [value]) => Bool(matches!(value, Int(_))),
            ("is_float", [value]) => Bool(matches!(value, Float(_))),
            ("is_string", [value]) => Bool(matches!(value, Text(_))),
            ("is_bool", [value]) => Bool(matches!(value, Bool(_))),
            ("is_array", [value]) => Bool(matches!(value, Array(_))),
            ("is_object" | "is_numeric" | "is_string", [value]) if language::is_stream(value) => Bool(false),
            ("is_object", [Object(_) | Callback(_)]) => Bool(true),
            ("is_object", [value]) if matches!(value, Null | Bool(_) | Int(_) | Float(_) | Text(_)) => Bool(false),
            ("gethostname", []) => {
                let named = std::process::Command::new("uname").arg("-n").output()?;
                text(String::from_utf8_lossy(&named.stdout).trim_end())
            }
            ("getmypid", []) => Int(std::process::id() as i64),
            ("microtime", [Bool(true)]) => Float(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs_f64()),
            ("class_basename", [object]) if is_model(object) || plain_object(object).is_some() => {
                let class = model(object).map(|found| found.class).or_else(|| plain_object(object).map(|(class, _)| class)).unwrap_or_default();
                text(short(&class))
            }
            ("class_basename", [Text(class)]) => {
                let is_slash = |byte: &u8| matches!(byte, b'\\' | b'/');
                let end = class.iter().rposition(|byte| !is_slash(byte)).map_or(0, |last| last + 1);
                Text(class[..end].rsplit(is_slash).next().unwrap_or_default().to_vec())
            },
            // A file of the test's own, such as the one that tells a proxy where the application is.
            ("file_put_contents", [path, content @ (Text(_) | Int(_))]) => {
                let content = bytes_of(content)?;
                std::fs::write(string(path)?, &content)?;
                Int(content.len() as i64)
            }
            ("is_numeric", [value]) => Bool(match value {
                Text(bytes) => Number::read(bytes).is_some(),
                other => other.numeric(),
            }),
            ("intval", [value]) => function("(int)", vec![value.clone()])?,
            ("abs", [Int(number)]) => Int(number.abs()),
            ("abs", [value]) => Float(value.number()?.abs()),
            ("max" | "min", [Array(items)]) if items.iter().any(|(_, item)| matches!(item, Int(_) | Float(_))) => extreme(name == "max", items.iter().map(|(_, item)| item))?,
            // Of two equal numbers, 1 and 1.0, min() gives the second since PHP 8.4.
            ("min", [first, second]) if matches!(first, Int(_) | Float(_)) || matches!(second, Int(_) | Float(_)) => extreme(false, [second, first].into_iter())?,
            ("max" | "min", [_, _, ..]) if args.iter().any(|value| matches!(value, Int(_) | Float(_))) => extreme(name == "max", args.iter())?,
            ("array_sum", [Array(items)]) => {
                let mut sum = Int(0);
                for (_, item) in items {
                    sum = sum.binary("plus", language::operand(item.clone())?)?;
                }
                sum
            }
            // With one array, array_map keeps its keys.
            ("array_map", [function @ Callback(_), Array(items)]) => {
                let mut out = Vec::new();
                for (key, item) in items {
                    out.push((key.clone(), invoke(function, vec![item.clone()])?));
                }
                Array(out)
            }
            ("array_filter", [Array(items)]) => Array(items.iter().filter(|(_, item)| item.truthy()).cloned().collect()),
            ("array_filter", [Array(items), function @ Callback(_)]) => {
                let mut out = Vec::new();
                for (key, item) in items {
                    if invoke(function, vec![item.clone()])?.truthy() {
                        out.push((key.clone(), item.clone()));
                    }
                }
                Array(out)
            }
            ("array_key_exists", [key, Array(_)]) => Bool(entry(&args[1], key)?.is_some()),
            ("array_column", [Array(rows), column]) => Array(
                rows.iter()
                    .filter_map(|(_, row)| entry(row, column).transpose())
                    .map(|found| found.cloned())
                    .enumerate()
                    .map(|(index, value)| Ok((Int(index as i64), value?)))
                    .collect::<Result<_>>()?,
            ),
            ("range", [from @ Int(_), to @ Int(_)]) => {
                let (from, to) = (int_of(from)?, int_of(to)?);
                let numbers: Vec<i64> = if from <= to { (from..=to).collect() } else { (to..=from).rev().collect() };
                answers::list_of(numbers.into_iter().map(Int))
            }
            ("implode", [glue, Array(items)]) => {
                let parts: Vec<Vec<u8>> = items.iter().map(|(_, item)| bytes_of(item)).collect::<Result<_>>()?;
                Text(parts.join(&bytes_of(glue)?[..]))
            }
            ("explode", [separator, value]) => {
                let (separator, value) = (bytes_of(separator)?, bytes_of(value)?);
                if separator.is_empty() {
                    return Err("explode() with an empty separator, which throws".into());
                }
                answers::list_of(split_bytes(&value, &separator).into_iter().map(|part| Text(part.to_vec())))
            }
            ("e", [html]) if language::is_html(html) => text(&string(html)?),
            ("e", [value]) => text(&string(value)?.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#039;")),
            ("str_contains", [haystack, needle]) => Bool(find_bytes(&bytes_of(haystack)?, &bytes_of(needle)?).is_some()),
            ("strtok", [subject, delimiters]) => {
                let (subject, delimiters) = (bytes_of(subject)?, bytes_of(delimiters)?);
                match subject.split(|byte| delimiters.contains(byte)).find(|token| !token.is_empty()) {
                    Some(token) => Text(token.to_vec()),
                    None => Bool(false),
                }
            }
            ("array_unique", [items @ Array(_), Int(2)]) => function(name, vec![items.clone()])?,
            // As Collection::unique(), which is this one.
            ("array_unique", [items @ Array(all), Int(0)]) => match collected(all, "unique", &[])? {
                Some(found) => found,
                None => return Err(format!("array_unique() of {}", shown(items)).into()),
            },
            ("array_unique", [Array(items), Int(1)]) => {
                let mut kept: Vec<((Value, Value), f64)> = Vec::new();
                for item in items {
                    let number = match function("(float)", vec![item.1.clone()])? {
                        Float(number) if !number.is_nan() => number,
                        _ => return Err("needs PHP (array_unique() by a number that isn't one)".into()),
                    };
                    if kept.iter().all(|(_, other)| *other != number) {
                        kept.push((item.clone(), number));
                    }
                }
                Array(kept.into_iter().map(|(item, _)| item).collect())
            }
            ("array_unique", [Array(items)]) => {
                let mut kept: Vec<(Value, Value)> = Vec::new();
                for (key, item) in items {
                    // PHP compares them as strings.
                    if items.len() > 1 && matches!(item, Array(_)) {
                        return Err("Array to string conversion".into());
                    }
                    let seen = kept.iter().any(|(_, other)| match (string(other), string(item)) {
                        (Ok(a), Ok(b)) => a == b,
                        _ => other == item,
                    });
                    if !seen {
                        kept.push((key.clone(), item.clone()));
                    }
                }
                Array(kept)
            }
            // The adapter's requireMessage(): the message of a constant, as it is.
            ("requireMessage", [message]) => message.clone(),
            ("ltrim" | "rtrim" | "trim", [value, set]) if !string(set)?.contains("..") => {
                let set = string(set)?;
                Text(crate::trim_bytes(name, &value.clone().concat_bytes()?, set.as_bytes()).to_vec())
            }
            // The path may be the list of its keys, where a dot is of the key.
            ("data_get", [target, Array(path), rest @ ..]) if rest.len() <= 1 => {
                let keys: Vec<String> = path.iter().map(|(_, key)| string(key)).collect::<Result<_>>()?;
                let there = path.iter().try_fold(Some(target), |value, (_, key)| match value {
                    Some(value @ Array(_)) => entry(value, key),
                    _ => Ok(None),
                })?;
                match model_path(target, &keys.iter().map(String::as_str).collect::<Vec<_>>())? {
                    Null if there.is_none() => language::function("value", rest)?.unwrap_or(Null),
                    found => found,
                }
            }
            ("data_get", [target, Null, rest @ ..]) if rest.len() <= 1 => target.clone(),
            ("data_get", [target, path, rest @ ..]) if rest.len() <= 1 => match model_path(target, &string(path)?.split('.').collect::<Vec<_>>())? {
                // The default is for what isn't there: a null that is there stays.
                Null if rest.iter().all(|default| *default == Null) || matches!(target, Array(_)) && language::is_there(target, &string(path)?)? => Null,
                Null => language::function("value", rest)?.unwrap_or(Null),
                found => found,
            },
            ("crc32", [value]) => Int(i64::from(crc32(&value.clone().concat_bytes()?))),
            // fake(): the Faker generator, whose methods the steps call.
            ("fake", [] | [Null | Text(_)]) => array!["__faker" => Null],
            ("regexMatches", [subject, _]) if !matches!(subject, Text(_) | Object(_)) => return Err(Box::new(Failed("toMatch() is only for a text".into()))),
            ("regexMatches", [subject, pattern]) => Bool(preg_match(&string(pattern)?, &bytes_of(subject)?)?.is_some()),
            ("preg_match", [pattern, subject]) => Int(preg_match(&string(pattern)?, &bytes_of(subject)?)?.is_some() as i64),
            ("preg_replace", [pattern, replacement, subject]) if ![pattern, replacement, subject].iter().any(|value| matches!(value, Array(_))) => Text(preg_replace(&string(pattern)?, &bytes_of(replacement)?, &bytes_of(subject)?)?),
            ("preg_replace", [pattern, replacement, subject, Int(limit)]) if (*limit == -1 || *limit > 0) && ![pattern, replacement, subject].iter().any(|value| matches!(value, Array(_))) => {
                Text(preg_replace_first(&string(pattern)?, &bytes_of(replacement)?, &bytes_of(subject)?, usize::try_from(*limit).unwrap_or(0))?)
            }
            // false for a URL PHP cannot split; -1 is every component.
            ("parse_url", [url]) | ("parse_url", [url, Int(-1)]) => match parse_url(&bytes_of(url)?) {
                None => Bool(false),
                Some(parts) => {
                    let names = ["scheme", "host", "port", "user", "pass", "path", "query", "fragment"];
                    Array(names.into_iter().zip(parts).filter_map(|(name, part)| Some((text(name), part?))).collect())
                }
            },
            ("parse_url", [url, Int(component @ 0..=7)]) => match parse_url(&bytes_of(url)?) {
                None => Bool(false),
                Some(parts) => parts[*component as usize].clone().unwrap_or(Null),
            },
            ("str_starts_with", [haystack, needle]) => Bool(bytes_of(haystack)?.starts_with(&bytes_of(needle)?)),
            ("str_ends_with", [haystack, needle]) => Bool(bytes_of(haystack)?.ends_with(&bytes_of(needle)?)),
            ("strlen", [value]) => Int(bytes_of(value)?.len() as i64),
            // uniqid(): unique in the case, as the tests use it.
            ("uniqid", _) => {
                let prefix = match args.first() {
                    Some(prefix) => string(prefix)?,
                    None => String::new(),
                };
                text(&format!("{prefix}{:013x}", next_random() >> 12))
            }
            ("hash", [algorithm, data]) if string(algorithm)? == "sha256" => text(&sha256_hex(&bytes_of(data)?)),
            ("hash_hmac", [algorithm, data, key]) if string(algorithm)? == "sha256" => text(&hmac_sha256_hex(&bytes_of(key)?, &bytes_of(data)?)),
            ("hash_hmac", [algorithm, data, key, binary]) if string(algorithm)? == "sha256" => {
                let hash = hmac_sha256_hex(&bytes_of(key)?, &bytes_of(data)?);
                if binary.truthy() { Text(unhex(&hash)) } else { text(&hash) }
            }
            // ASCII letters only, since PHP 8: mb_strtoupper() reads the others.
            ("strtoupper", [value]) => Text(bytes_of(value)?.to_ascii_uppercase()),
            ("strtolower", [value]) => Text(bytes_of(value)?.to_ascii_lowercase()),
            ("mb_strtoupper", [value]) => text(&string(value)?.to_uppercase()),
            ("mb_strtolower", [value]) => text(&string(value)?.to_lowercase()),
            ("ucfirst", [value]) => ucfirst(value)?,
            ("str_repeat", [value, Int(times)]) => Text(bytes_of(value)?.repeat(usize::try_from(*times).map_err(|_| "str_repeat() of a negative count, which throws")?)),
            ("array_merge", arrays) => {
                // Integer keys start again from 0; a repeated name takes the last value.
                let mut merged = Array(Vec::new());
                let mut next = 0;
                for array in arrays {
                    let Array(items) = array else { return Err(format!("array_merge() of {}", shown(array)).into()) };
                    for (key, item) in items {
                        let key = if let Int(_) = key {
                            next += 1;
                            Int(next - 1)
                        } else {
                            key.clone()
                        };
                        merged.put(key, item.clone())?;
                    }
                }
                merged
            }
            // Its elements of one name have one key there, and one stays of them.
            ("collect", [value]) if xml::is_simple(value) => return Err("needs PHP (collect() of a SimpleXMLElement)".into()),
            ("collect", [value]) => match value {
                Null => list![],
                Bool(_) | Int(_) | Float(_) | Text(_) => list![value.clone()],
                value => value.clone(),
            },
            #[cfg(rust_data)]
            ("bcrypt", [plain]) => static_call("Hash", "make", vec![plain.clone()])?,
            // The adapter's guard for the assertions of Laravel's TestResponse: the response itself.
            ("httpResponse" | "apiResponse", [value]) if response_of(value).is_some() => value.clone(),
            #[cfg(rust_data)]
            ("__method", [target, name, given]) => {
                let given = array_items(given.clone()).into_iter().map(|(_, value)| value).collect();
                method(target, &Expr::Literal(Null), &string(name)?, given)?
            }
            // `->{$state}()` of a factory, as the adapter writes it.
            #[cfg(rust_data)]
            ("factoryState", [factory, name]) => method(factory, &Expr::Literal(Null), &string(name)?, Vec::new())?,
            // A model of its own with the same columns; what is no object is a copy already.
            #[cfg(rust_data)]
            ("__clone", [query]) if is_query(query) => as_object(copied_query(query)?),
            // Its copy has the same query and the same headers, until one of them gets others.
            ("__clone", [builder]) if is_changing(builder) => return Err("needs PHP (a clone of $this->jsonApi())".into()),
            ("__clone", [value]) => match model(value) {
                Some(found) => remember(found),
                None => language::copy(value)?,
            },
            #[cfg(rust_data)]
            ("mcpResponse" | "mcpList" | "httpResponse" | "mailable", [value @ Object(_)]) => value.clone(),
            #[cfg(rust_data)]
            ("responseOk", [value]) if steps::mcp::is_answer(value) => {
                method(value, &Expr::Literal(Null), "assertOk", Vec::new())?;
                Bool(true)
            }
            // The adapter's checks of a response: the status, 200, 2xx (or the status).
            ("responseStatus", [value]) if response_of(value).is_some() => Int(response_of(value).map_or(0, |response| response.status)),
            // assertSuccessful() of what the test only knows as it runs: a response, or a command that it began.
            ("successful", [value]) => match response_of(value) {
                Some(response) if (200..300).contains(&response.status) => Bool(true),
                Some(response) => Int(response.status),
                None => {
                    // The command waits for run(), and only notes until then what is expected of it.
                    let command = method(value, &Expr::Literal(Null), "assertSuccessful", Vec::new())?;
                    method(&command, &Expr::Literal(Null), "run", Vec::new())?;
                    Bool(true)
                }
            },
            ("responseOk", [value]) if response_of(value).is_some() => Bool(response_of(value).is_some_and(|response| response.status == 200)),
            // What the adapter has for parse_str(), whose answer is in an argument.
            ("queryParams", [query]) => parse_query(&string(query)?),
            // `test()` of Pest, in a class of the tests: the test case.
            #[cfg(rust_data)]
            ("test", []) => Object(u64::MAX),
            ("collect", []) => Array(Vec::new()),
            ("array_values", [Array(items)]) => answers::list_of(items.iter().map(|(_, item)| item.clone())),
            ("array_keys", [Array(items)]) => answers::list_of(items.iter().map(|(key, _)| key.clone())),
            ("in_array", [needle, Array(items), rest @ ..]) => {
                let strict = rest.first().is_some_and(Value::truthy);
                let mut found = false;
                for (_, item) in items {
                    found |= if strict { item == needle } else { loosely_equal(needle, item).ok_or("a loose comparison")? };
                }
                Bool(found)
            }
            ("array_search", [needle, Array(items), rest @ ..]) => {
                let strict = rest.first().is_some_and(Value::truthy);
                let mut found = Bool(false);
                for (key, item) in items {
                    if if strict { item == needle } else { loosely_equal(needle, item).ok_or("a loose comparison")? } {
                        found = key.clone();
                        break;
                    }
                }
                found
            }
            ("is_null", [value]) => Bool(*value == Null),
            ("ltrim" | "rtrim" | "trim", [value]) => Text(crate::trim_bytes(name, &bytes_of(value)?, b" \n\r\t\x0b\0").to_vec()),
            _ => match language::function(name, &args)? {
                Some(value) => value,
                None => return call_in_php("", name, args)?.ok_or_else(|| format!("{name}()").into()),
            },
        })
    }

    /// `config([...])`: the application in Rust reads its configuration once, when it is created,
    /// so the values set before the case's first request are the ones it is created with. After a
    /// request, a value that changes takes it to another one.
    fn config(values: &mut Vec<(String, Value)>) -> Result<()> {
        let mut changed = false;
        STATE.with_borrow_mut(|state| {
            for (key, value) in values.drain(..) {
                if state.requested {
                    let current = state.config_set.iter().chain(&state.config).find(|(other, _)| *other == key).map(|(_, set)| set);
                    if current != Some(&value) && state.ended {
                        state.config_late = Some(key.clone());
                    } else if current != Some(&value) {
                        if cfg!(not(rust_data)) {
                            return Err(format!("needs PHP (config('{key}') changes after a request)").into());
                        }
                        changed = true;
                    }
                }
                state.config_set.retain(|(other, _)| *other != key);
                state.config_set.push((key, value));
            }
            Ok::<_, Box<dyn std::error::Error>>(())
        })?;
        #[cfg(rust_data)]
        if changed {
            return settings::change(STATE.with_borrow(State::wanted));
        }
        #[cfg(not(rust_data))]
        let _ = changed;
        Ok(())
    }

    /// What the case, or its tenant, set in the configuration.
    #[cfg(rust_data)]
    fn set_config(key: &str) -> Option<Value> {
        let set = STATE.with_borrow(|state| state.config_set.iter().find(|(other, _)| other == key).map(|(_, value)| value.clone()));
        set.or_else(|| tenancy::configured(key))
    }

    thread_local! {
        /// What the application answered for a key before the test set it, for the next runs of the case: theirs has the
        /// value of the test from its start.
        static ORIGINALS: RefCell<Vec<(String, Value)>> = const { RefCell::new(Vec::new()) };
    }

    /// Whether a key of the configuration is `other` or one inside it.
    fn is_key_of(key: &str, other: &str) -> bool {
        key.strip_prefix(other).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    }

    /// config('key'): the value the case set, or what the evaluator knows of the application.
    fn read_config(key: &str, default: Option<&Value>) -> Result<Value> {
        let set = STATE.with_borrow(|state| state.config_set.clone());
        let around = set.iter().rposition(|(other, _)| is_key_of(key, other));
        let inside: Vec<&(String, Value)> = set[around.map_or(0, |at| at + 1)..].iter().filter(|(other, _)| is_key_of(other, key)).collect();
        let default = default.filter(|_| inside.is_empty());
        let base = match around.map(|at| &set[at]) {
            Some((other, value)) if other == key => value.clone(),
            Some((other, value)) => language::static_call("Arr", "get", &[value.clone(), text(&key[other.len() + 1..]), default.cloned().unwrap_or(Null)])?.unwrap_or(Null),
            None => original_config(key, default, !inside.is_empty())?,
        };
        inside.into_iter().try_fold(base, |all, (other, value)| {
            let path = &other[key.len() + 1..];
            if path.contains('*') {
                return Err(format!("needs PHP (config('{key}') after the key {other})").into());
            }
            Ok(language::changing("data_set", &all, &[text(path), value.clone()])?.1)
        })
    }

    /// What the application has for a key that the case didn't set. `in_part`: the case set something inside it.
    fn original_config(key: &str, default: Option<&Value>, in_part: bool) -> Result<Value> {
        #[cfg(rust_data)]
        if let Some(value) = tenancy::configured(key) {
            return Ok(value);
        }
        // The application of now may have what the test only sets in a later step.
        let is_later = sets_later(key);
        if is_later || in_part {
            if let Some(value) = ORIGINALS.with_borrow(|known| known.iter().find(|(other, _)| other == key).map(|(_, value)| value.clone())) {
                return Ok(value);
            }
            #[cfg(rust_data)]
            if let Some((_, json)) = crate::app_facts::CONFIG.iter().find(|(name, _)| *name == key) {
                return parse_json(json.as_bytes()).ok_or_else(|| format!("the value of {key}").into());
            }
            if is_later {
                return Err(format!("needs PHP (config('{key}') before the test sets it)").into());
            }
        }
        let value = match key {
            // The steps keep their dates in UTC, and the rows made in Rust in the zone of the application or of its tenant.
            #[cfg(not(rust_data))]
            "app.timezone" => text("UTC"),
            #[cfg(rust_data)]
            "app.timezone" => text(data::zone().iana_name().unwrap_or("UTC")),
            _ => match helper("config") {
                // The [rust] helpers may read the application's configuration: config(key).
                Some(read) => {
                    let value = read(vec![text(key), default.cloned().unwrap_or(Null)])?;
                    if in_part && value == Null {
                        return Err(format!("needs PHP (config('{key}'), of which the test set a part)").into());
                    }
                    value
                }
                // The keys that the tests name, as the application in PHP has them.
                None => {
                    #[cfg(rust_data)]
                    if let Some((_, json)) = crate::app_facts::CONFIG.iter().find(|(name, _)| *name == key) {
                        return parse_json(json.as_bytes()).ok_or_else(|| format!("the value of {key}").into());
                    }
                    return Err(format!("needs PHP (config('{key}') reads the application's configuration)").into());
                }
            },
        };
        if !in_part && default != Some(&value) {
            ORIGINALS.with_borrow_mut(|known| {
                known.retain(|(other, _)| other != key);
                known.push((key.to_owned(), value.clone()));
            });
        }
        Ok(value)
    }

    impl State {
        /// The settings of the application with those that config([...]) set over them.
        fn wanted(&self) -> Vec<(String, Value)> {
            let mut wanted = self.config.clone();
            for (key, value) in &self.config_set {
                wanted.retain(|(other, _)| other != key);
                wanted.push((key.clone(), value.clone()));
            }
            wanted
        }
    }

    /// The body of the case ended, and its afterEach() runs. What that sets back in the configuration is for the next case,
    /// which has an application of its own, unless something asks this one again.
    pub fn body_ended() {
        STATE.with_borrow_mut(|state| state.ended = true);
    }

    #[cfg(all(rust_data, not(php_application)))]
    pub fn open<T>(work: impl FnOnce(&mut Option<(String, Option<laravel::db::Transaction<'static>>)>) -> T) -> T {
        STATE.with_borrow_mut(|state| work(&mut state.open))
    }

    /// Before the case's first request: run the case again when config([...]) set values the
    /// application was not created with.
    fn configured() -> Result<()> {
        #[cfg(rust_data)]
        if STATE.with_borrow(|state| !state.requested && (settings::goes_on_from_here() || settings::only_moves(&state.config, &state.wanted()))) {
            settings::change(STATE.with_borrow(State::wanted))?;
        }
        STATE.with_borrow_mut(|state| {
            if let Some(key) = &state.config_late {
                return Err(format!("needs PHP (config('{key}') changes after a request)").into());
            }
            if std::mem::replace(&mut state.requested, true) {
                return Ok(());
            }
            let wanted = state.wanted();
            if wanted.iter().all(|entry| state.config.contains(entry)) && wanted.len() == state.config.len() {
                Ok(())
            } else {
                WANTED.set(Some(wanted.clone()));
                Err(Box::new(Restart(wanted)) as Box<dyn std::error::Error>)
            }
        })
    }

    /// Whether the test sets this key in a step that is still to come. The application in Rust has the value from the
    /// start, and PHP's doesn't yet: a helper that does what a listener of PHP does asks this first. So with a key around
    /// this one or inside it.
    pub fn sets_later(key: &str) -> bool {
        let is_near = |own: &str| is_key_of(own, key) || is_key_of(key, own);
        STATE.with_borrow(|state| state.config.iter().any(|(own, _)| is_near(own) && !state.config_set.iter().any(|(set, _)| set == own)))
    }

    /// The case from its start, in an application that has this value too, whatever it did until now.
    #[cfg(rust_data)]
    pub fn again_with(key: &str, value: Value) -> Box<dyn std::error::Error> {
        STATE.with_borrow(|state| {
            let mut wanted = state.wanted();
            wanted.retain(|(other, _)| other != key);
            wanted.push((key.to_owned(), value));
            WANTED.set(Some(wanted.clone()));
            Box::new(Restart(wanted))
        })
    }

    /// Whether the application has the values that config([...]) set.
    #[cfg(rust_data)]
    pub fn as_configured() -> bool {
        STATE.with_borrow(|state| state.config_set.iter().enumerate().all(|(at, (key, value))| state.config_set[at + 1..].iter().any(|(later, _)| later == key) || state.config.iter().any(|(had, before)| had == key && before == value)))
    }

    /// Whether the values only add items to the lists that the application was created with: what it did until now
    /// it would have done with them too, for the items that it knew.
    #[cfg(rust_data)]
    pub fn only_adds(values: &[(Value, Value)]) -> Result<bool> {
        for (key, value) in values {
            let key = string(key)?;
            let had = STATE.with_borrow(|state| state.config.iter().find(|(name, _)| *name == key).map(|(_, value)| value.clone()));
            let had = match had {
                Some(had) => had,
                None => match crate::app_facts::CONFIG.iter().find(|(name, _)| *name == key) {
                    Some((_, json)) => parse_json(json.as_bytes()).unwrap_or(Null),
                    None => return Ok(false),
                },
            };
            let (Array(had), Array(now)) = (&had, value) else { return Ok(false) };
            if !had.iter().all(|(_, item)| now.iter().any(|(_, other)| other == item)) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The same at once, for a job, or for a browser test, whose application already serves the page.
    pub fn reconfigured() -> Result<()> {
        // What an earlier helper answered is of the settings of then. Where the case can't go on with the new ones, it
        // starts again with them, as before a first helper.
        #[cfg(rust_data)]
        if let Some(wanted) = STATE.with_borrow(|state| state.read.then(|| state.wanted())) {
            let _ = settings::change(wanted);
        }
        configured().inspect(|()| STATE.with_borrow_mut(|state| (state.requested, state.read) = (false, true)))
    }

    pub fn url_encode(value: &str, plus: bool) -> String {
        let mut out = String::new();
        for byte in value.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(byte as char),
                b'~' if !plus => out.push('~'),
                b' ' if plus => out.push('+'),
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
        out
    }

    /// `chmod()`: whether the file has these permissions now.
    #[cfg(all(unix, rust_data))]
    fn permitted(path: &std::path::Path, mode: i64) -> bool {
        use std::os::unix::fs::PermissionsExt;
        u32::try_from(mode & 0o7777).is_ok_and(|mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).is_ok())
    }

    /// The program with its input, until it ends. None when its time is over before.
    pub fn finish(command: &mut std::process::Command, input: Vec<u8>, timeout: Option<std::time::Duration>) -> std::io::Result<Option<std::process::Output>> {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        // What it leaves in the background may keep its ends of these open: they are read without waiting, and are over with it.
        let (mut stdout, mut stderr) = (Said::of(child.stdout.take())?, Said::of(child.stderr.take())?);
        let stdin = child.stdin.take();
        // One that ends without reading all of it is no error.
        std::thread::spawn(move || stdin.map(|mut stdin| stdin.write_all(&input)));
        let ends = timeout.map(|timeout| std::time::Instant::now() + timeout);
        let status = loop {
            let ended = child.try_wait()?;
            // After it ended, all that it said is there.
            let more = stdout.read()? | stderr.read()?;
            if let Some(status) = ended {
                break status;
            }
            if ends.is_some_and(|ends| std::time::Instant::now() > ends) {
                child.kill()?;
                child.wait()?;
                return Ok(None);
            }
            if !more {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        };
        Ok(Some(std::process::Output { status, stdout: stdout.1, stderr: stderr.1 }))
    }

    /// One end of a pipe that is read without waiting, and what came by it.
    struct Said(Option<std::fs::File>, Vec<u8>);

    impl Said {
        fn of(pipe: Option<impl Into<std::os::fd::OwnedFd>>) -> std::io::Result<Self> {
            let Some(pipe) = pipe else { return Ok(Self(None, Vec::new())) };
            // Only the type of a socket has the option in the standard library, which is one of any descriptor.
            let socket = std::os::unix::net::UnixStream::from(pipe.into());
            socket.set_nonblocking(true)?;
            Ok(Self(Some(std::os::fd::OwnedFd::from(socket).into()), Vec::new()))
        }

        /// Takes what there is now, up to 16 MB: whether there was something.
        fn read(&mut self) -> std::io::Result<bool> {
            use std::io::Read;
            let (before, mut part) = (self.1.len(), vec![0; 1 << 16]);
            while let Some(pipe) = &mut self.0 {
                match pipe.read(&mut part) {
                    Ok(0) => self.0 = None,
                    Ok(count) => self.1.extend(&part[..count]),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(error) => return Err(error),
                }
                // One that never stops still has its time limit.
                if self.1.len() - before >= 1 << 24 {
                    break;
                }
            }
            Ok(self.1.len() > before)
        }
    }

    /// The folder of the files of the case, which goes with it.
    #[cfg(rust_data)]
    fn case_folder() -> Result<std::path::PathBuf> {
        STATE.with_borrow_mut(|state| {
            if state.files.is_none() {
                // By the name of the case: one that starts again to give the application a path of it has the same.
                let case = answers::hex(&answers::sha1(CASE.get().as_bytes()));
                state.files = Some(Folder(std::env::temp_dir().canonicalize()?.join(format!("laravel-test-{}-{}", std::process::id(), &case[..16]))));
                std::fs::create_dir_all(&state.files.as_ref().ok_or("a folder")?.0)?;
            }
            Ok(state.files.as_ref().ok_or("a folder")?.0.clone())
        })
    }

    #[cfg(not(rust_data))]
    fn case_folder() -> Result<std::path::PathBuf> {
        Ok(std::env::temp_dir())
    }

    /// A path that the test may write at: nothing outside of that folder is written.
    pub(crate) fn case_path(path: &Value, of: &str) -> Result<std::path::PathBuf> {
        let path = std::path::PathBuf::from(string(path)?);
        if !path.starts_with(case_folder()?) || path.components().any(|part| part == std::path::Component::ParentDir) {
            return Err(format!("needs PHP ({of} of {}, which is not a file of the test)", path.display()).into());
        }
        Ok(path)
    }

    /// The file that a class of a package writes for the test.
    pub(crate) fn write_file(path: &Value, bytes: &[u8], of: &str) -> Result<()> {
        let path = case_path(path, of)?;
        std::fs::write(&path, bytes).map_err(|error| format!("needs PHP ({of} of {}: {error})", path.display()).into())
    }

    /// The files that a test makes to send them: in a folder of the case, which goes with it.
    #[cfg(rust_data)]
    fn case_files(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
        let class = short(class);
        if !matches!(class, "File" | "TemporaryFiles" | "FixtureStreams") || helper(&format!("{class}::{name}")).is_some() {
            return Ok(None);
        }
        let folder = case_folder;
        let own = |path: &Value| case_path(path, &format!("{class}::{name}()"));
        // In memory, a file that is there to read, or one of the case to write.
        let opened = |path: &Value, mode: &Value| -> Result<Value> {
            if string(path)?.starts_with("php://") {
                return language::function("fopen", &[path.clone(), mode.clone()])?.ok_or_else(|| format!("needs PHP (fopen() of {})", shown(path)).into());
            }
            let mode = string(mode)?;
            let path = if matches!(mode.as_str(), "r" | "rb") { std::path::PathBuf::from(string(path)?) } else { own(path)? };
            language::open_file(&path, &mode)
        };
        if class == "FixtureStreams" {
            return Ok(match (name, args) {
                ("open" | "openFile", [path, mode]) => Some(opened(path, mode)?),
                ("openCsv", [path]) => Some(opened(path, &text("r"))?),
                // The adapter's look at what a test hands on: here a stream is always one of the test.
                ("check", [stream]) if language::is_stream(stream) => Some(stream.clone()),
                _ => None,
            });
        }
        // The files of the application are only read: a test reads the text of a seeder or of a template.
        let readable = |path: &Value| -> Result<std::path::PathBuf> {
            let given = std::path::PathBuf::from(string(path)?);
            let known = given.starts_with(crate::app_facts::ROOT) && given.components().all(|part| part != std::path::Component::ParentDir);
            if known { Ok(given) } else { own(path) }
        };
        Ok(Some(match (name, args) {
            ("touch", [path]) if class == "TemporaryFiles" => return case_files(class, "nativeWrite", &[text("touch"), path.clone()]),
            ("directory", []) if class == "TemporaryFiles" => text(&folder()?.display().to_string()),
            ("create", [prefix]) if class == "TemporaryFiles" => {
                let path = folder()?.join(format!("{}{}", string(prefix)?, uuid4().replace('-', "")));
                std::fs::write(&path, b"")?;
                text(&path.display().to_string())
            }
            ("clear", []) if class == "TemporaryFiles" => {
                std::fs::remove_dir_all(folder()?)?;
                std::fs::create_dir_all(folder()?)?;
                Null
            }
            ("nativeWrite", [function, path, rest @ ..]) if class == "TemporaryFiles" => {
                match (string(function)?.trim_start_matches('\\'), rest) {
                    ("fopen", [mode]) => opened(path, mode)?,
                    ("file_put_contents", [contents]) => return case_files(class, "write", &[path.clone(), contents.clone()]),
                    ("unlink", []) => return case_files(class, "delete", &[path.clone()]),
                    ("mkdir", _) => Bool(std::fs::create_dir_all(own(path)?).is_ok()),
                    ("rmdir", []) => Bool(std::fs::remove_dir(own(path)?).is_ok()),
                    ("touch", []) => Bool(std::fs::OpenOptions::new().create(true).append(true).open(own(path)?).is_ok()),
                    #[cfg(unix)]
                    ("symlink", [to]) => Bool(std::os::unix::fs::symlink(string(to)?, own(path)?).is_ok()),
                    ("rename", [to]) => Bool(std::fs::rename(own(path)?, own(to)?).is_ok()),
                    ("copy", [to]) => Bool(std::fs::copy(string(path)?, own(to)?).is_ok()),
                    #[cfg(unix)]
                    ("chmod", [Int(mode)]) => Bool(permitted(&own(path)?, *mode)),
                    (other, _) => return Err(format!("{other}() of a file of the test").into()),
                }
            }
            #[cfg(unix)]
            ("permissions", [path, Int(mode)]) if class == "TemporaryFiles" => {
                if !permitted(&own(path)?, *mode) {
                    return Err(format!("the permissions of {}", string(path)?).into());
                }
                Bool(true)
            }
            ("ensureDirectoryExists" | "makeDirectory", [path, ..]) => {
                std::fs::create_dir_all(own(path)?)?;
                Bool(true)
            }
            ("put" | "write", [path, contents]) => {
                let contents = bytes_of(contents)?;
                // As the test does in PHP: a file of /tmp by which it tells another program something.
                let shared = std::path::PathBuf::from(string(path)?);
                let shared = Some(shared).filter(|path| path.parent() == Some(std::path::Path::new("/tmp")) && !path.is_dir() && !path.is_symlink());
                std::fs::write(shared.map_or_else(|| own(path), Ok)?, &contents)?;
                Int(contents.len() as i64)
            }
            ("delete" | "remove", [path, ..]) => Bool(std::fs::remove_file(own(path)?).is_ok()),
            // What is in it goes, and the folder stays.
            ("deleteDirectory", [path, Bool(true)]) | ("cleanDirectory", [path]) => {
                let folder = own(path)?;
                let is_folder = folder.is_dir();
                if is_folder {
                    for entry in std::fs::read_dir(folder)? {
                        let entry = entry?;
                        if entry.file_type()?.is_dir() { std::fs::remove_dir_all(entry.path())? } else { std::fs::remove_file(entry.path())? }
                    }
                }
                Bool(is_folder)
            }
            ("deleteDirectory", [path] | [path, Bool(false)]) | ("removeDirectory", [path, ..]) => Bool(std::fs::remove_dir_all(own(path)?).is_ok()),
            ("exists", [path]) => Bool(readable(path)?.exists()),
            ("get", [path]) => {
                let found = readable(path)?;
                if !found.is_file() {
                    return Err(exception_of("Illuminate\\Contracts\\Filesystem\\FileNotFoundException", &format!("File does not exist at path {}.", string(path)?)));
                }
                Text(std::fs::read(found)?)
            }
            // The files of a folder, not those that are hidden: objects of PHP.
            ("files", [path]) => {
                for entry in std::fs::read_dir(own(path)?)? {
                    let entry = entry?;
                    if entry.path().is_file() && !entry.file_name().to_string_lossy().starts_with('.') {
                        return Err("needs PHP (File::files() of a folder with files)".into());
                    }
                }
                list![]
            }
            _ => return Ok(None),
        }))
    }

    pub fn static_call(class: &str, name: &str, args: Vec<Value>) -> Result<Value> {
        if let ("PestRustUnit\\Suite", "row", [Text(test), Text(row), Int(count)]) = (class.trim_start_matches('\\'), name, args.as_slice()) {
            return language::computed_row(test, row, *count);
        }
        #[cfg(rust_data)]
        bindings::unread(&format!("{}::{name}()", short(class)), &args.iter().collect::<Vec<_>>())?;
        if let Some(value) = events::static_call(class, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = openssl::static_call(class, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = case_files(class, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = steps::static_call_of(class, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = logs::static_call(class, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = facades::static_call(class, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = mailer::static_call(class, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = forms::static_call(class, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = tenancy::static_call_of(class, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = packages::static_call_of(class, name, &args)? {
            return Ok(value);
        }
        // `Status::OPEN()` of an enum with the InvokableCases of archtechx/enums: the value of the case.
        if args.is_empty() && name.starts_with(|letter: char| letter.is_ascii_uppercase()) {
            let owner = class.trim_start_matches('\\');
            let case = crate::factories::ENUMS.iter().find(|(known, case, _)| *known == owner && *case == name && !crate::factories::CONSTANTS.contains(known));
            if let Some(value) = case.and_then(|(.., value)| parse_json(value.as_bytes())) {
                return Ok(value);
            }
        }
        #[cfg(all(rust_data, not(php_application)))]
        if let Some(value) = connections::static_call(class, name, &args)? {
            return Ok(value);
        }
        #[cfg(all(rust_data, not(php_application)))]
        if short(class) == "Storage" {
            if let Some(value) = doubled_disks::static_call(name, &args)? {
                return Ok(value);
            }
        }
        if let Some(value) = doubles::static_call(class, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = language::of_flysystem(class, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = language::of_validation(class, name, &args)? {
            return Ok(value);
        }
        // The project makes a data class whose from() runs PHP of its own.
        if let Some(helper) = laravel_data::class_of(class).and_then(|_| helper(&format!("{}::{name}", short(class)))) {
            return helper(args);
        }
        if let Some(value) = laravel_data::static_call(class, name, &args)? {
            return Ok(value);
        }
        // What the project wrote for its model comes before what every model has.
        #[cfg(rust_data)]
        if let Some(helper) = info(class).ok().and_then(|info| helper(&format!("{}::{name}", short(info.class)))) {
            return helper(args);
        }
        #[cfg(rust_data)]
        if let Some(value) = data::static_call(class, name, &args)? {
            return Ok(value);
        }
        Ok(match (facade(class), name, args.as_slice()) {
            ("Factory", "create", [] | [Text(_)]) if class.trim_start_matches('\\') == "Faker\\Factory" => array!["__faker" => Null],
            // The same response, for the assertions of laravel-json-api.
            _ if class.trim_start_matches('\\') == "LaravelJsonApi\\Testing\\TestResponse" && name == "cast" && matches!(args.as_slice(), [answer] if response_of(answer).is_some()) => args[0].clone(),
            #[cfg(rust_data)]
            ("TestResponse" | "Illuminate\\Testing\\TestResponse", "fromBaseResponse", [answer]) if response_of(answer).is_none() => routes::tested(answer.clone())?,
            #[cfg(rust_data)]
            ("FixtureEnvironment", name, args) => environment::static_call(name, args)?.ok_or_else(|| format!("FixtureEnvironment::{name}()"))?,
            // getenv() of the test, with false for a variable that isn't there.
            ("FixtureEnvironment", "read", [name]) => std::env::var(string(name)?).map_or(Bool(false), |value| text(&value)),
            // Memoized values live in PHP; the Rust application keeps none between steps.
            ("Once", "flush", []) => Null,
            // Sleep::fake(): the application in Rust sleeps in no time too, and tells how long.
            ("Sleep", "fake", rest) => {
                let fakes = rest.first().is_none_or(Value::truthy);
                let travels = rest.get(1).is_some_and(Value::truthy);
                SLEEPS.with_borrow_mut(|current| {
                    // The one before has to go first: the last one made is the one that hears.
                    *current = None;
                    *current = fakes.then(|| sleep::fake(travels)).transpose()?;
                    Result::Ok(())
                })?;
                Null
            }
            ("Sleep", "assertNeverSlept", []) => slept_times(0, slept()?.len())?,
            ("Sleep", "assertSleptTimes", [Int(wanted)]) => slept_times(*wanted, slept()?.len())?,
            ("Sleep", "assertSlept", [matches, rest @ ..]) if rest.len() <= 1 => {
                let mut found = 0;
                for duration in slept()? {
                    found += usize::from(invoke(matches, vec![duration])?.truthy());
                }
                slept_times(rest.first().map_or(Ok(1), int_of)?, found)?
            }
            #[cfg(all(rust_data, not(php_application)))]
            ("Process", _, args) => processes::facade(name, args)?,
            ("Sleep", _, _) => return Err(format!("needs PHP (Sleep::{name}())").into()),
            // Storage::fake('s3'): the disk of that name, faked in the application in Rust.
            ("Storage", "fake", args) => {
                let disk = match args {
                    [] => "local".to_owned(),
                    [disk, ..] => string(disk)?,
                };
                #[cfg(rust_data)]
                STATE.with_borrow_mut(|state| state.faked_disks.push(disk.clone()));
                #[cfg(all(rust_data, not(php_application)))]
                if let [_, Array(options), ..] = args {
                    if let Some((option, _)) = options.first() {
                        return Err(format!("needs PHP (Storage::fake('{disk}', ['{}' => ...]): a local disk of laravel-rust has no such option)", string(option)?).into());
                    }
                }
                #[cfg(all(rust_data, not(php_application)))]
                if STATE.with_borrow(|state| state.config.iter().any(|(key, _)| key.strip_prefix(EARLY_DISK) == Some(&disk))) {
                    let on_disk = |name: &str, args: &[Value]| storage_method(Some(&disk), name, args);
                    on_disk("delete", &[on_disk("allFiles", &[])?])?;
                    for (_, folder) in array_items(on_disk("directories", &[])?) {
                        on_disk("deleteDirectory", &[folder])?;
                    }
                    return Ok(array!["__disk" => disk.as_str()]);
                }
                #[cfg(all(rust_data, php_application))]
                crate::browser_data::disk(&disk)?;
                #[cfg(not(all(rust_data, php_application)))]
                if let Err(error) = here(|| laravel::storage::fake(&disk)) {
                    // A disk that the application in Rust doesn't have is of the test alone.
                    #[cfg(rust_data)]
                    if error.to_string().contains("isn't defined") {
                        let folder = std::path::PathBuf::from(string(&static_call("TemporaryFiles", "directory", Vec::new())?)?).join(format!("disk-{disk}"));
                        std::fs::create_dir_all(folder)?;
                        // The application gets it when it is created again, before the first request.
                        STATE.with_borrow_mut(|state| {
                            let key = format!("{FAKE_DISK}{disk}");
                            if !state.requested && !state.config_set.iter().any(|(other, _)| *other == key) {
                                state.config_set.push((key, Bool(true)));
                            }
                        });
                        return Ok(array!["__disk" => disk.as_str()]);
                    }
                    #[cfg(all(rust_data, not(php_application)))]
                    if error.to_string().contains("before resolving disks") {
                        return Err(again_with(&format!("{EARLY_DISK}{disk}"), Bool(true)));
                    }
                    return Err(format!("needs PHP (Storage::fake('{disk}'): {error})").into());
                }
                array!["__disk" => disk.as_str()]
            }
            #[cfg(all(rust_data, not(php_application)))]
            ("Storage", "set", [name, disk]) if doubles::only_answers(disk).is_some() => {
                disks::set(&string(name)?, disk)?.ok_or("needs PHP (Storage::set() with a double of the disk that answers more than whether it signs)")?
            }
            // The application in Rust makes its disks of the settings of each moment, so there is none to forget but a fake.
            #[cfg(rust_data)]
            ("Storage", "forgetDisk", [names @ (Text(_) | Array(_))]) => {
                let names = if let Array(names) = names { names.iter().map(|(_, name)| string(name)).collect::<Result<Vec<_>>>()? } else { vec![string(names)?] };
                if let Some(name) = STATE.with_borrow(|state| names.into_iter().find(|name| state.faked_disks.contains(name))) {
                    return Err(format!("needs PHP (Storage::forgetDisk('{name}') of a disk that the test faked)").into());
                }
                Null
            }
            #[cfg(all(rust_data, not(php_application)))]
            ("Storage", "disk", []) => array!["__disk" => disks::name_of(None)?.as_str()],
            #[cfg(all(rust_data, php_application))]
            ("Storage", "disk", []) if read_config("filesystems.default", None).is_ok_and(|name| matches!(name, Text(_))) => array!["__disk" => read_config("filesystems.default", None)?],
            #[cfg(rust_data)]
            ("Storage", "disk", [disk]) => array!["__disk" => disk.clone()],
            // Uri::of()->withHost(...): the address, whose parts change in its text.
            ("Uri", "of" | "to", [address]) => object(URI, vec![("address".into(), text(&string(address)?))]),
            #[cfg(rust_data)]
            ("Route", "get" | "post" | "put" | "patch" | "delete", [uri, Callback(closure)]) => routes::add(name, uri, *closure)?,
            #[cfg(rust_data)]
            ("Response", _, _) => routes::response(name, &args)?,
            #[cfg(rust_data)]
            ("Storage", _, _) => storage_method(None, name, &args)?,
            // Http::swap(new Factory): the client as it starts, with no answer given and no request recorded.
            #[cfg(rust_data)]
            ("Http", "swap", [client]) if plain_object(client).is_some_and(|(class, _)| class == steps::CLIENT) => {
                forget_http();
                STATE.with_borrow_mut(|state| state.http_patterns = false);
                Null
            }
            ("Http", "fake", []) => {
                http_fake(|fake| fake)?;
                Null
            }
            ("Http", "fake", [handler @ Callback(_)]) => {
                let handler = http_handler(handler)?;
                http_fake(move |fake| fake.with("*", handler.clone()))?;
                STATE.with_borrow_mut(|state| state.http_patterns = true);
                Null
            }
            ("Http", "fake", [Array(handlers)]) => {
                for (pattern, handler) in handlers {
                    let pattern = string(pattern)?;
                    let handler = http_handler(handler)?;
                    http_fake(move |fake| fake.with(&pattern, handler.clone()))?;
                    STATE.with_borrow_mut(|state| state.http_patterns = true);
                }
                Null
            }
            // The answers that the test gives one after the other, also after the fake has them.
            #[cfg(rust_data)]
            ("Http", "sequence", [] | [Array(_)]) => {
                let given = args.first().map(|given| array_items(given.clone())).unwrap_or_default();
                steps::sequence(&given.into_iter().map(|(_, answer)| answer).collect::<Vec<_>>())?
            }
            #[cfg(rust_data)]
            ("Http", "fakeSequence", rest) if rest.len() <= 1 => {
                let answers = steps::sequence(&[])?;
                let handler = http_handler(&answers)?;
                let pattern = rest.first().map_or_else(|| Ok("*".to_owned()), string).unwrap_or_default();
                http_fake(move |fake| fake.with(&pattern, handler.clone()))?;
                answers
            }
            ("Http", "preventStrayRequests", []) => {
                http_fake(laravel::http::client::HttpFake::prevent_stray_requests)?;
                Null
            }
            // A fake response for Http::fake([...]): [body, status, headers].
            ("Http", "response", rest) if rest.len() <= 3 => array![
                "__http_response" => list![
                    rest.first().cloned().unwrap_or(Null),
                    rest.get(1).cloned().unwrap_or(Int(200)),
                    rest.get(2).cloned().unwrap_or(list![])
                ]
            ],
            // Http::recorded(): [request, response] pairs.
            ("Http", "recorded", []) => {
                let pairs = http_recorded()?.into_iter().map(|(request, response)| Ok(list![request, response.ok_or_else(untold_response)?]));
                answers::list_of(pairs.collect::<Result<Vec<_>>>()?)
            }
            ("Http", "assertSent" | "assertNotSent" | "recorded", [function @ Callback(_)]) => http_matching(name, function)?,
            ("Http", "assertNothingSent", []) => {
                let sent = http_sent()?.len();
                if sent > 0 {
                    return Err(Box::new(Failed(format!("Http::assertNothingSent(): {sent} requests were sent"))));
                }
                Null
            }
            // Each request with the function, or the address, of its place.
            ("Http", "assertSentInOrder", [Array(wanted)]) => {
                let sent = http_sent()?;
                if sent.len() != wanted.len() {
                    return Err(Box::new(Failed(format!("Http::assertSentInOrder(): {} requests were sent, expected {}", sent.len(), wanted.len()))));
                }
                for ((_, wanted), request) in wanted.iter().zip(sent) {
                    let is_wanted = match wanted {
                        Callback(_) => invoke(wanted, vec![request.clone()])?.truthy(),
                        address => php("$request->url() == $address", vec![request.clone(), address.clone()])?.truthy(),
                    };
                    if !is_wanted {
                        return Err(Box::new(Failed(format!("Http::assertSentInOrder(): {} was not expected there", shown(&request)))));
                    }
                }
                Null
            }
            ("Http", "assertSentCount", [count]) => {
                let sent = http_sent()?.len() as i64;
                if sent != int_of(count)? {
                    return Err(Box::new(Failed(format!("Http::assertSentCount(): {sent} requests were sent"))));
                }
                Null
            }
            // The application in Rust sends its mail, notifications and jobs through laravel-rust's
            // fakes, whose assertions take the Rust type: a PHP class names it by its last segment.
            #[cfg(all(rust_data, not(php_application)))]
            ("Mail", "raw" | "mailer", _) if FAKES.with_borrow(|fakes| fakes.mail.is_none()) && helper("Mail::deliver").is_some() => forms::mail(name, &args)?,
            ("Mail" | "Notification" | "Queue" | "Bus", _, _) => fake_call(facade(class), name, &args)?,
            ("Sanctum", "actingAs", [user, rest @ ..]) => {
                acting_as(user.clone(), rest.first().cloned().unwrap_or(list![]), rest.get(1).unwrap_or(&text("sanctum")))?;
                user.clone()
            }
            (_, "create", [Array(attributes)]) if info(class).is_ok() => create_plain(class, attributes.clone())?,
            // Model::factory()->count(2)->state([...])->admin()->create([...]).
            (_, "factory", rest) if info(class).is_ok() => {
                let count = match rest.first() {
                    Some(count @ Int(_)) => count.clone(),
                    _ => Null,
                };
                array!["__factory" => list![text(info(class)?.class), list![], list![], count]]
            }
            // Model::query(), Model::where(...), DB::table('t'): a query of the database.
            ("DB", "table", [table]) => query_new(Null, &string(table)?),
            #[cfg(rust_data)]
            ("DB", "table", [table, other @ Text(_)]) => data::query_method(&query_new(Null, &string(table)?), "from", &[text(&format!("{} as {}", string(table)?, string(other)?))])?,
            #[cfg(rust_data)]
            ("Event", "listen", [event, listener]) if (matches!(listener, Callback(_)) || is_method(listener)) && string(event)?.trim_start_matches('\\') == "Illuminate\\Foundation\\Http\\Events\\RequestHandled" => {
                crate::browser_data::hears()?;
                STATE.with_borrow_mut(|state| state.listeners.push(listener.clone()));
                Null
            }
            #[cfg(all(rust_data, not(php_application)))]
            ("Event", "listen", [event, listener @ Callback(_)]) if string(event)?.trim_start_matches('\\') == "Illuminate\\Queue\\Events\\JobProcessing" => {
                doubles::queue::listen(listener)?;
                Null
            }
            // The events of the application stay in its process: this listener would hear nothing, and a test that
            // expects nothing of it would pass.
            #[cfg(rust_data)]
            ("Event", "listen", [event, Callback(_)]) => {
                return Err(format!("needs PHP (Event::listen({}): the events of the application in Rust are its own)", short(&string(event)?)).into());
            }
            #[cfg(rust_data)]
            ("Hash", "make", [plain]) => text(AsRef::<str>::as_ref(&wait(laravel::hash::make(&string(plain)?)).map_err(|error| format!("Hash::make(): {error:#}"))?)),
            #[cfg(rust_data)]
            ("Hash", "check", [plain, hashed]) => Bool(wait(laravel::hash::check(&string(plain)?, &string(hashed)?))),
            ("DB", "getDriverName", []) => text("pgsql"),
            // DB::transaction(fn): what it throws undoes its writes. Without the data in Rust, the closure as committed: the evaluator's queries share no
            // connection to hold a transaction on; a closure that throws needs PHP before it rolls
            // anything back.
            #[cfg(all(rust_data, not(php_application)))]
            ("DB", "transaction", [callback @ Callback(_), ..]) => events::transaction(|| match helper("DB::within") {
                Some(within) => within(vec![callback.clone()]),
                None if connections::is_shared() => connections::shared_transaction(callback),
                None => data::atomically(|| invoke(callback, Vec::new())),
            })?,
            ("DB", "transaction", [callback @ Callback(_), ..]) => match events::transaction(|| invoke(callback, Vec::new())) {
                Ok(value) => value,
                Err(error) if error.is::<Restart>() || error.is::<Failed>() => return Err(error),
                Err(error) => return Err(format!("needs PHP (DB::transaction() whose closure throws: the evaluator can't roll back its writes): {error}").into()),
            },
            // Schema::hasIndex($table, 'name') by its name, Schema::hasIndex($table, [columns]) by its
            // columns in order; a type to match needs PHP.
            ("Schema", "hasIndex", [table, Array(columns)]) => {
                let json = json_text(&Array(columns.iter().enumerate().map(|(i, (_, column))| Ok((Int(i as i64), text(&string(column)?)))).collect::<Result<_>>()?))?;
                let sql = "SELECT to_json(EXISTS (SELECT 1 FROM pg_index i JOIN pg_class t ON t.oid = i.indrelid WHERE t.relname = $1 \
                    AND ARRAY(SELECT a.attname::text FROM unnest(i.indkey) WITH ORDINALITY k(n, o) JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = k.n ORDER BY k.o) \
                    = ARRAY(SELECT json_array_elements_text($2::json))))::text";
                query_json(sql, vec![string(table)?, json])?.into_iter().next().unwrap_or(Bool(false))
            }
            ("Schema", "hasIndex", [table, name]) => {
                let sql = "SELECT to_json(EXISTS (SELECT 1 FROM pg_index i JOIN pg_class t ON t.oid = i.indrelid JOIN pg_class c ON c.oid = i.indexrelid \
                    WHERE t.relname = $1 AND c.relname = $2))::text";
                query_json(sql, vec![string(table)?, string(name)?])?.into_iter().next().unwrap_or(Bool(false))
            }
            // As Laravel asks for them, in the order that the server gives them.
            #[cfg(rust_data)]
            ("Schema", "getIndexes", [table]) if !string(table)?.contains('.') => {
                let sql = "SELECT json_build_object('name', lower(ic.relname), 'columns', coalesce(to_json(string_to_array(string_agg(a.attname, ',' ORDER BY k.o), ',')), '[]'::json), \
                    'type', lower(am.amname), 'unique', i.indisunique, 'primary', i.indisprimary)::text \
                    FROM pg_index i JOIN pg_class tc ON tc.oid = i.indrelid JOIN pg_namespace tn ON tn.oid = tc.relnamespace \
                    JOIN pg_class ic ON ic.oid = i.indexrelid JOIN pg_am am ON am.oid = ic.relam \
                    JOIN LATERAL unnest(i.indkey) WITH ORDINALITY AS k(n, o) ON true LEFT JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = k.n \
                    WHERE tc.relname = $1 AND tn.nspname = current_schema() GROUP BY ic.relname, am.amname, i.indisunique, i.indisprimary";
                steps::list_of(query_json(sql, vec![string(table)?])?)
            }
            // As Laravel reads them, of the schema that a table without one is in.
            #[cfg(rust_data)]
            ("Schema", "getForeignKeys", [table]) => {
                let rule = |column: &str| format!("CASE c.{column} WHEN 'a' THEN 'no action' WHEN 'r' THEN 'restrict' WHEN 'c' THEN 'cascade' WHEN 'n' THEN 'set null' WHEN 'd' THEN 'set default' END");
                let sql = format!(
                    "SELECT json_build_object('name', c.conname, 'columns', json_agg(la.attname ORDER BY k.o), 'foreign_schema', fn.nspname, 'foreign_table', fc.relname, \
                     'foreign_columns', json_agg(fa.attname ORDER BY k.o), 'on_update', {}, 'on_delete', {})::text \
                     FROM pg_constraint c JOIN pg_class tc ON c.conrelid = tc.oid JOIN pg_namespace tn ON tn.oid = tc.relnamespace \
                     JOIN pg_class fc ON c.confrelid = fc.oid JOIN pg_namespace fn ON fn.oid = fc.relnamespace \
                     JOIN LATERAL unnest(c.conkey) WITH ORDINALITY AS k(n, o) ON true \
                     JOIN pg_attribute la ON la.attrelid = c.conrelid AND la.attnum = k.n JOIN pg_attribute fa ON fa.attrelid = c.confrelid AND fa.attnum = c.confkey[k.o] \
                     WHERE c.contype = 'f' AND tc.relname = $1 AND tn.nspname = current_schema() \
                     GROUP BY c.conname, fn.nspname, fc.relname, c.confupdtype, c.confdeltype",
                    rule("confupdtype"),
                    rule("confdeltype")
                );
                steps::list_of(query_json(&sql, vec![string(table)?])?)
            }
            // The application in Rust loads nothing lazily: nothing to prevent.
            ("Model", "preventLazyLoading" | "preventSilentlyDiscardingAttributes" | "shouldBeStrict", _) => Null,
            (_, "query", []) if info(class).is_ok() => query_new(text(info(class)?.class), info(class)?.table),
            #[cfg(rust_data)]
            (_, method, _) if info(class).is_ok_and(|info| packages::of_cached_query(info.class, method, &args)) => query_new(text(info(class)?.class), info(class)?.table),
            (_, method, _) if QUERY_METHODS.contains(&method) && info(class).is_ok() => {
                let query = query_new(text(info(class)?.class), info(class)?.table);
                query_method(&query, name, &args)?
            }
            // One of PHP's own dates, as Carbon's.
            ("Date" | "Carbon" | "CarbonImmutable", "parse" | "instance" | "make", [value]) if language::date_of(value).is_some() => language::date_of(value).unwrap_or(Null),
            // Told in its own timezone, as PHP keeps it, unless the text says another.
            ("Date" | "Carbon" | "CarbonImmutable", "parse", [value, other @ Text(_)]) if local_time(&string(value)?).is_some() && zone().iana_name() != Some(string(other)?.as_str()) => {
                let named = string(other)?;
                let other = laravel::time::tz::TimeZone::get(&named).map_err(|_| format!("the timezone {named}"))?;
                language::note_clocks(&other);
                let local = local_time(&string(value)?).ok_or("a date")?;
                let time = other.to_ambiguous_timestamp(local);
                // Of an hour that the change of the clocks repeats, PHP takes the one whose offset holds at that hour in UTC.
                let time = match time.offset() {
                    laravel::time::tz::AmbiguousOffset::Fold { after, .. } if other.to_offset(laravel::time::tz::TimeZone::UTC.to_timestamp(local)?) == after => time.later()?,
                    _ => time.compatible()?,
                };
                language::told_in(time, &named)?
            }
            ("Date" | "Carbon" | "CarbonImmutable", "parse", [value, ..]) => {
                let time = parse_time(&string(value)?)?;
                // One that says an offset stays at it, and not at the timezone of the application.
                if let Some(offset) = offset_of(&string(value)?).filter(|offset| *offset != clock(time).offset()) {
                    if time.subsec_nanosecond() != 0 {
                        return Err("needs PHP (a date of another offset with a fraction)".into());
                    }
                    let told = time.to_zoned_datetime(offset.to_time_zone()).strftime("%Y-%m-%d %H:%M:%S%:z").to_string();
                    // PHP names the timezone of a text by what the text says.
                    let named = if string(value)?.ends_with(['Z', 'z']) { "Z" } else { &told[19..] };
                    return Ok(language::told(&told, named));
                }
                // The fraction that the test writes: travelTo() and format('u') read it.
                text(&if string(value)?.contains('.') && time.subsec_nanosecond() != 0 { clock(time).strftime("%Y-%m-%d %H:%M:%S.%6f").to_string() } else { format_time(time) })
            }
            ("Date" | "Carbon" | "CarbonImmutable", "createFromFormat", [format @ Text(_), value @ Text(_)]) => language::from_format(&string(format)?, &string(value)?)?,
            ("Date" | "Carbon" | "CarbonImmutable", "now", []) => text(&now()),
            // In the timezone of the steps' dates; the text of another one has no place for it.
            ("Date" | "Carbon" | "CarbonImmutable", "now", [name @ Text(_)]) if zone().iana_name() == Some(string(name)?.as_str()) => text(&now()),
            ("Date" | "Carbon" | "CarbonImmutable", "today", []) => text(&format!("{} 00:00:00", &now()[..10])),
            ("Date" | "Carbon" | "CarbonImmutable", "yesterday", []) => time_method(&format!("{} 00:00:00", &now()[..10]), "subDay", &[])?,
            ("Date" | "Carbon" | "CarbonImmutable", "tomorrow", []) => time_method(&format!("{} 00:00:00", &now()[..10]), "addDay", &[])?,
            ("Date" | "Carbon" | "CarbonImmutable", "create", [date @ Text(written)]) if std::str::from_utf8(written).is_ok_and(|written| !written.is_empty() && written.parse::<f64>().is_err()) => return static_call(class, "parse", vec![date.clone()]),
            ("Date" | "Carbon" | "CarbonImmutable", "create", parts) => text(&created_date(parts)?),
            // A day that exists, at the time that it is now; Carbon rolls the others over.
            ("Date" | "Carbon" | "CarbonImmutable", "createFromDate", [Int(year @ 1000..=9999), Int(month), Int(day)])
                if i8::try_from(*month).ok().zip(i8::try_from(*day).ok()).is_some_and(|(month, day)| laravel::time::civil::Date::new(*year as i16, month, day).is_ok()) =>
            {
                text(&format!("{year}-{month:02}-{day:02} {}", &now()[11..19]))
            }
            ("Date" | "Carbon" | "CarbonImmutable", "createFromTimestamp", [seconds, rest @ ..])
                if rest.first().is_none_or(|zone| string(zone).is_ok_and(|zone| zone == "UTC")) =>
            {
                text(&format_time(laravel::time::Timestamp::from_second(int_of(seconds)?)?))
            }
            // laravel-rust does not say whether its clock is stopped: one that runs is never at the same time a millisecond later.
            ("Date" | "Carbon" | "CarbonImmutable", "hasTestNow", []) => {
                let before = laravel::now();
                std::thread::sleep(std::time::Duration::from_millis(1));
                Bool(laravel::now() == before)
            }
            // Laravel gives Carbon the language of the application, which has no other one for its dates in Rust.
            ("Carbon" | "CarbonImmutable", "getLocale", []) => text(&current_locale()),
            ("Carbon" | "CarbonImmutable", "setLocale", [locale @ Text(_)]) => {
                if *locale != text(&current_locale()) {
                    return Err(format!("needs PHP ({class}::setLocale() of a language that isn't the one of the application)").into());
                }
                Null
            }
            ("Date" | "Carbon" | "CarbonImmutable", "setTestNow", [] | [Null]) => {
                app()?.travel_back();
                Null
            }
            ("Date" | "Carbon" | "CarbonImmutable", "setTestNow", [value]) => {
                app()?.travel_to(parse_time(&string(value)?)?);
                Null
            }
            // Of a closure, it is the same one.
            ("Closure", "fromCallable", [function @ Callback(_)]) => function.clone(),
            // The class that it is bound to only lets it call what is private.
            ("Closure", "bind", [function @ Callback(id), this, rest @ ..]) if rest.len() <= 1 => bound_to(function, *id, this)?,
            ("Str", "random", [Int(length)]) => text(&random_text(*length as usize)),
            ("Str", "ulid", []) => text(&laravel::str::ulid().to_string()),
            #[cfg(rust_data)]
            ("Relation", "getMorphAlias", [class]) => text(data::morph_name(string(class)?.trim_start_matches('\\'))?),
            ("Str", "uuid", []) => text(&uuid4()),
            ("Str", "orderedUuid", []) => text(&ordered_uuid()),
            ("Str", "uuid7", []) | ("Str", "uuid7", [Null]) => text(&uuid7()),
            // The time of a UUIDv7 is its first 48 bits, in milliseconds.
            ("Str", "uuid7", [date @ Text(_)]) => {
                let time = parse_time(&string(date)?)?.as_microsecond().div_euclid(1000);
                if !(0..1 << 48).contains(&time) {
                    return Err("needs PHP (Str::uuid7() of a date before 1970)".into());
                }
                let (time, random) = (format!("{time:012x}"), uuid7());
                text(&format!("{}-{}{}", &time[..8], &time[8..], &random[13..]))
            }
            ("Str", "lower", [value]) => text(&string(value)?.to_lowercase()),
            ("Str", "upper", [value]) => text(&string(value)?.to_uppercase()),
            _ => {
                if let Some(helper) = helper(&format!("{}::{name}", short(class))) {
                    return helper(args);
                }
                if let ("Event", "fake" | "fakeExcept") = (facade(class), name) {
                    return events::fake(name, &args);
                }
                #[cfg(rust_data)]
                if let Some(value) = data::own_static(class, name, &args)? {
                    return Ok(value);
                }
                if class.trim_start_matches('\\') == "Illuminate\\Log\\Context\\Repository" {
                    if let Some(value) = events::context(name, &args)? {
                        return Ok(value);
                    }
                }
                if let Some(value) = language::static_method(class, name, &args)? {
                    return Ok(value);
                }
                if let Some(value) = workbooks::static_call_of(class, name, &args)? {
                    return Ok(value);
                }
                if let Some(value) = validators::static_call_of(class, name, &args)? {
                    return Ok(value);
                }
                #[cfg(all(rust_data, not(php_application)))]
                if let Some(value) = guzzle::static_call_of(class, name, &args)? {
                    return Ok(value);
                }
                if let Some(value) = pdfs::static_call_of(class, name, &args) {
                    return Ok(value);
                }
                if let Some(value) = word::static_call_of(class, name, &args) {
                    return Ok(value);
                }
                if let Some(value) = language::of_package(class, name, &args)? {
                    return Ok(value);
                }
                if let Some(value) = language::static_call(facade(class), name, &args)? {
                    return Ok(value);
                }
                let class = facade(class);
                if let Some(value) = call_in_php(if matches!(class, "Carbon" | "CarbonImmutable") { "Date" } else { class }, name, args)? {
                    return Ok(value);
                }
                return Err(lacks_method(class, &format!("{}::{name}()", short(class))).unwrap_or_else(|| format!("{class}::{name}()")).into());
            }
        })
    }

    /// `Lang::hasForLocale()`, and `Lang::has()` in the language of the application or in the one it falls back to.
    #[cfg(rust_data)]
    pub fn has_line(key: &str, locale: Option<&str>, falls_back: bool) -> bool {
        let current = locale.map_or_else(current_locale, str::to_owned);
        let within = |locale: &str| LINES["groups"][locale].as_object().is_some_and(|lines| lines.keys().any(|line| line.strip_prefix(key).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))));
        !LINES["json"][current.as_str()][key].is_null() || within(&current) || falls_back && within(LINES["fallback"].as_str().unwrap_or("en"))
    }

    /// The one of the forms of a line that a number takes: `MessageSelector::choose()`.
    #[cfg_attr(not(rust_data), allow(dead_code))]
    pub fn form_for(line: &str, number: &Value, locale: &str) -> Result<String> {
        let given = match number {
            Int(number) => *number as f64,
            Float(number) => *number,
            other => return Err(format!("needs PHP (the form of a line for {})", shown(other)).into()),
        };
        // `[2,*]` or `{1}` at the start of a form, and what comes after it.
        let condition = |form: &str| -> Option<(String, String)> {
            let space = |letter: char| matches!(letter, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}');
            let inside = form.trim_start_matches(space).strip_prefix(['{', '['])?.trim_start_matches(space);
            let end = inside.find(|letter: char| !(letter.is_ascii_digit() || "-?|*,.".contains(letter))).unwrap_or(inside.len());
            let rest = inside[end..].trim_start_matches(space).strip_prefix(['}', ']'])?;
            Some((inside[..end].to_owned(), rest.to_owned()))
        };
        let forms: Vec<&str> = line.split('|').collect();
        for form in &forms {
            let Some((asked, form)) = condition(form) else { continue };
            let bound = |bound: &str| bound.parse::<f64>().map_err(|_| format!("needs PHP (the condition {asked} of a line)"));
            let holds = match asked.split_once(',') {
                Some((from, "*")) => given >= bound(from)?,
                Some(("*", to)) => given <= bound(to)?,
                Some((from, to)) => given >= bound(from)? && given <= bound(to)?,
                None => asked.parse::<f64>().is_ok_and(|asked| asked == given),
            };
            if holds {
                return Ok(form.trim_matches([' ', '\t', '\n', '\r', '\0', '\u{b}']).to_owned());
            }
        }
        let forms: Vec<String> = forms.iter().map(|form| condition(form).map_or_else(|| (*form).to_owned(), |(_, rest)| rest)).collect();
        let size = given.abs();
        let (whole, two) = (size as i64, size as i64 % 100);
        let one = whole % 10;
        let few = (2..=4).contains(&one);
        let at = match locale {
            "af" | "bn" | "bg" | "ca" | "da" | "de" | "el" | "en" | "eo" | "es" | "et" | "eu" | "fa" | "fi" | "fo" | "fur" | "fy" | "gl" | "gu" | "ha" | "he" | "hu" | "is" | "it" | "ku" | "lb" | "ml" | "mn"
            | "mr" | "nah" | "nb" | "ne" | "nl" | "nn" | "no" | "om" | "or" | "pa" | "pap" | "ps" | "pt" | "pt_BR" | "pt_PT" | "en_US" | "en_GB" | "es_ES" | "es_MX" | "so" | "sq" | "sv" | "sw" | "ta" | "te" | "tk" | "ur" | "zu" => usize::from(size != 1.0),
            "am" | "bh" | "fil" | "fr" | "gun" | "hi" | "hy" | "ln" | "mg" | "nso" | "ti" | "wa" | "xbr" => usize::from(size != 0.0 && size != 1.0),
            "be" | "bs" | "hr" | "ru" | "sr" | "uk" if one == 1 && two != 11 => 0,
            "be" | "bs" | "hr" | "ru" | "sr" | "uk" => if few && !(10..20).contains(&two) { 1 } else { 2 },
            "cs" | "sk" => if size == 1.0 { 0 } else if (2.0..=4.0).contains(&size) { 1 } else { 2 },
            "ga" => if size == 1.0 { 0 } else if size == 2.0 { 1 } else { 2 },
            "lt" => if one == 1 && two != 11 { 0 } else if one >= 2 && !(10..20).contains(&two) { 1 } else { 2 },
            "sl" => match two { 1 => 0, 2 => 1, 3 | 4 => 2, _ => 3 },
            "mk" => usize::from(one != 1),
            "mt" => if size == 1.0 { 0 } else if size == 0.0 || (2..11).contains(&two) { 1 } else if (11..20).contains(&two) { 2 } else { 3 },
            "lv" => if size == 0.0 { 0 } else if one == 1 && two != 11 { 1 } else { 2 },
            "pl" => if size == 1.0 { 0 } else if few && !(12..=14).contains(&two) { 1 } else { 2 },
            "cy" => if size == 1.0 { 0 } else if size == 2.0 { 1 } else if size == 8.0 || size == 11.0 { 2 } else { 3 },
            "ro" => if size == 1.0 { 0 } else if size == 0.0 || (1..20).contains(&two) { 1 } else { 2 },
            "ar" => if size == 0.0 { 0 } else if size == 1.0 { 1 } else if size == 2.0 { 2 } else if (3..=10).contains(&two) { 3 } else if two >= 11 { 4 } else { 5 },
            // Laravel names each country of a language, and has a single form for one that it doesn't know.
            other if other.contains(['_', '-']) => return Err(format!("needs PHP (the plurals of {other})").into()),
            _ => 0,
        };
        Ok(forms.get(at).or(forms.first()).cloned().unwrap_or_default())
    }

    /// `trans_choice('cart.lines', 2)`: the form of the line for that number, whose `:count` it is.
    #[cfg(rust_data)]
    fn choice(args: &[Value]) -> Result<Option<Value>> {
        let locale = args.get(3).filter(|locale| **locale != Null).map(string).transpose()?.unwrap_or_else(current_locale);
        let fallback = LINES["fallback"].as_str().unwrap_or("en");
        let key = string(&args[0])?;
        let has = |locale: &str| ["json", "groups"].into_iter().any(|kind| LINES[kind][locale][&key].is_string());
        let locale = if has(&locale) { locale } else { fallback.to_owned() };
        let Some(line) = line(&[args[0].clone(), Null, text(&locale)])? else { return Ok(None) };
        let number = match &args[1] {
            Array(items) => Int(items.len() as i64),
            number => number.clone(),
        };
        let mut replaced = array_items(args.get(2).cloned().unwrap_or(Null));
        if !replaced.iter().any(|(name, value)| *name == text("count") && *value != Null) {
            replaced.retain(|(name, _)| *name != text("count"));
            replaced.push((text("count"), number.clone()));
        }
        Ok(Some(text(&with_values(form_for(&string(&line)?, &number, &locale)?, replaced)?)))
    }

    /// `__('Saved')`: the line of the project's lang folder, in the language of the last request as the application
    /// leaves it. None when neither that one nor the fallback has it.
    #[cfg(rust_data)]
    fn line(args: &[Value]) -> Result<Option<Value>> {
        if args[0] == Null {
            return Ok(Some(Null));
        }
        let key = string(&args[0])?;
        let locale = match args.get(2) {
            Some(locale) if *locale != Null => string(locale)?,
            _ => current_locale(),
        };
        let fallback = LINES["fallback"].as_str().unwrap_or("en");
        // Only the groups fall back to the other language: a line of the JSON file that this one lacks gives its key.
        let found = LINES["json"][locale.as_str()][&key].as_str().or_else(|| [locale.as_str(), fallback].into_iter().find_map(|locale| LINES["groups"][locale][&key].as_str()));
        if found.is_none() {
            // The lines of a package, and a key that names several.
            let several = |locale: &str| LINES["groups"][locale].as_object().is_some_and(|lines| lines.keys().any(|line| line.strip_prefix(&key).is_some_and(|rest| rest.starts_with('.'))));
            if key.contains("::") || several(&locale) || several(fallback) {
                return Ok(None);
            }
        }
        // PHP takes the key for an empty line too.
        let found = found.filter(|line| !matches!(*line, "" | "0")).unwrap_or(&key).to_owned();
        Ok(Some(text(&with_values(found, array_items(args.get(1).cloned().unwrap_or(Null)))?)))
    }

    /// Whether a language has a line for all the names that a `*` stands for, `validation.custom.*.max`, and `key` is one.
    #[cfg(rust_data)]
    pub fn has_wild_line(key: &str) -> bool {
        let is_wild = |line: &String| line.contains('*') && like_star(line, key);
        LINES["groups"].as_object().is_some_and(|groups| groups.values().filter_map(|lines| lines.as_object()).any(|lines| lines.keys().any(is_wild)))
    }

    /// A line with `:name` in each of its forms replaced: `Translator::makeReplacements()`.
    #[cfg(rust_data)]
    fn with_values(mut found: String, values: Vec<(Value, Value)>) -> Result<String> {
        let mut replaced = values.into_iter().map(|(name, value)| Ok((string(&name)?, string(&value)?))).collect::<Result<Vec<_>>>()?;
        // The longest first, as Laravel: `:name` inside of `:names`.
        replaced.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        let first = |text: &str| {
            let mut letters = text.chars();
            letters.next().map_or_else(String::new, |letter| letter.to_uppercase().chain(letters).collect())
        };
        for (name, value) in replaced {
            for (mark, value) in [(name.clone(), value.clone()), (first(&name), first(&value)), (name.to_uppercase(), value.to_uppercase())] {
                found = found.replace(&format!(":{mark}"), &value);
            }
        }
        Ok(found)
    }

    // --- Files --------------------------------------------------------------------

    /// The folder of a disk that is of files: a fake one always is.
    #[cfg(all(rust_data, not(php_application)))]
    fn disk_root(name: Option<&str>) -> Result<std::path::PathBuf> {
        if let Some(folder) = doubled_disks::folder(name)? {
            return Ok(folder);
        }
        if let Some(name) = name {
            let own = STATE.with_borrow(|state| state.files.as_ref().map(|files| files.0.join(format!("disk-{name}"))));
            if let Some(own) = own.filter(|own| own.is_dir()) {
                return Ok(own);
            }
        }
        let disk = match name {
            Some(name) => laravel::storage::disk(name),
            None => laravel::storage::default_disk(),
        };
        let path = disk.and_then(|disk| disk.path("x")).map_err(|error| format!("needs PHP (a disk of the application: {error:#})"))?;
        path.and_then(|path| path.parent().map(std::path::Path::to_path_buf)).ok_or_else(|| "needs PHP (a disk that is not of files, without Storage::fake())".into())
    }

    #[cfg(all(rust_data, php_application))]
    use crate::browser_data::disk_root;

    /// `Storage::disk('s3')->get($path)`: the files that the application wrote, and those that the test gives it.
    #[cfg(rust_data)]
    fn storage_method(disk: Option<&str>, name: &str, args: &[Value]) -> Result<Value> {
        use std::fs;
        use std::path::{Path, PathBuf};
        // The address of a file needs no folder, which a bucket doesn't have.
        #[cfg(not(php_application))]
        if let ("url", [path]) = (name, args) {
            reconfigured()?;
            let (disk, path) = (disk.map(str::to_owned), string(path)?);
            let url = wait(async move {
                match disk {
                    Some(disk) => laravel::storage::disk(&disk)?.url(&path).await,
                    None => laravel::storage::default_disk()?.url(&path).await,
                }
            });
            return Ok(text(&url.map_err(|error| format!("{error:#}"))?));
        }
        let root = disk_root(disk)?;
        let relative = |value: &Value| -> Result<String> {
            let path = string(value)?.trim_matches('/').to_owned();
            // As Flysystem writes it, which refuses one that goes out of the disk.
            let mut parts = Vec::new();
            for part in path.split('/').filter(|part| !matches!(*part, "" | ".")) {
                if part != ".." {
                    parts.push(part);
                } else if parts.pop().is_none() {
                    return Err(format!("needs PHP (the path {path:?} of a disk)").into());
                }
            }
            Ok(parts.join("/"))
        };
        let file = |value: &Value| -> Result<PathBuf> { Ok(root.join(relative(value)?)) };
        fn listed(root: &Path, folder: &Path, deep: bool, folders: bool, found: &mut Vec<String>) -> Result<()> {
            for entry in fs::read_dir(folder).into_iter().flatten() {
                let path = entry?.path();
                if path.is_dir() == folders {
                    found.push(path.strip_prefix(root)?.to_string_lossy().into_owned());
                }
                if deep && path.is_dir() {
                    listed(root, &path, deep, folders, found)?;
                }
            }
            Ok(())
        }
        let list = |folder: Option<&Value>, deep: bool, folders: bool| -> Result<Vec<String>> {
            let mut found = Vec::new();
            let folder = folder.filter(|folder| **folder != Null).map(&file).transpose()?.unwrap_or_else(|| root.clone());
            listed(&root, &folder, deep, folders, &mut found)?;
            found.retain(|path| !path.rsplit('/').next().unwrap_or_default().starts_with(".laravel-storage-"));
            found.sort();
            Ok(found)
        };
        let several = |value: &Value| -> Vec<Value> {
            match value {
                Array(items) => items.iter().map(|(_, item)| item.clone()).collect(),
                one => vec![one.clone()],
            }
        };
        let texts = |paths: Vec<String>| answers::list_of(paths.iter().map(|path| text(path)));
        let failed = |message: String| -> Result<Value> { Err(Box::new(Failed(message))) };
        let this = || disk.map_or_else(|| Object(u64::MAX), |disk| array!["__disk" => disk]);
        Ok(match (name, args) {
            ("get", [path]) => fs::read(file(path)?).map_or(Null, Text),
            ("json", [path]) => fs::read(file(path)?).ok().and_then(|body| parse_json(&body)).unwrap_or(Null),
            ("put", [path, contents @ (Text(_) | Int(_) | Float(_) | Null), ..]) => {
                let path = file(path)?;
                fs::create_dir_all(path.parent().ok_or("a path of a file")?)?;
                fs::write(path, if let Text(bytes) = contents { bytes.clone() } else if *contents == Null { Vec::new() } else { string(contents)?.into_bytes() })?;
                Bool(true)
            }
            ("exists", [path]) => Bool(file(path)?.exists()),
            ("fileExists", [path]) => Bool(file(path)?.is_file()),
            ("directoryExists", [path]) => Bool(file(path)?.is_dir()),
            ("missing", [path]) => Bool(!file(path)?.exists()),
            ("size", [path]) => Int(fs::metadata(file(path)?).map_err(|error| Failed(format!("Unable to retrieve the file_size for file at location: {}. {error}", shown(path))))?.len() as i64),
            ("path", [path]) => text(&file(path)?.display().to_string()),
            ("files" | "allFiles", folder) if folder.len() <= 1 => texts(list(folder.first(), name == "allFiles", false)?),
            ("directories" | "allDirectories", folder) if folder.len() <= 1 => texts(list(folder.first(), name == "allDirectories", true)?),
            ("delete", [paths]) => {
                for path in several(paths) {
                    let _ = fs::remove_file(file(&path)?);
                }
                Bool(true)
            }
            ("makeDirectory", [path]) => Bool(fs::create_dir_all(file(path)?).is_ok()),
            ("deleteDirectory", [path]) => {
                let folder = file(path)?;
                if folder == root {
                    return Err("needs PHP (->deleteDirectory() of a whole disk)".into());
                }
                Bool(fs::remove_dir_all(folder).is_ok())
            }
            ("copy" | "move", [from, to]) => {
                let (from, to) = (file(from)?, file(to)?);
                fs::create_dir_all(to.parent().ok_or("a path of a file")?)?;
                Bool(if name == "copy" { fs::copy(from, to).is_ok() } else { fs::rename(from, to).is_ok() })
            }
            ("mimeType", [path]) => {
                if !file(path)?.is_file() {
                    return Err(format!("needs PHP (->mimeType() of {:?}, which the disk doesn't have)", string(path)?).into());
                }
                text(stored_type(&string(path)?, &fs::read(file(path)?)?)?)
            }
            // The URLs of a fake disk that the page asks for: the application in Rust answers its own.
            ("buildTemporaryUrlsUsing", [builder @ Callback(_)]) => {
                #[cfg(php_application)]
                {
                    const PATH: &str = "a-path-of-the-disk";
                    let address = string(&invoke(builder, vec![text(PATH), text(&now()), list![]])?)?;
                    if address.matches(PATH).count() != 1 {
                        return Err("needs PHP (->buildTemporaryUrlsUsing() with a URL that isn't one text around the path)".into());
                    }
                    crate::browser_data::disk_urls(disk, &address.replace(PATH, "{path}"))?;
                }
                #[cfg(not(php_application))]
                disks::build_using(disk, disks::DOWNLOAD, builder)?;
                Null
            }
            #[cfg(not(php_application))]
            ("buildTemporaryUploadUrlsUsing", [builder @ Callback(_)]) => {
                disks::build_using(disk, disks::UPLOAD, builder)?;
                Null
            }
            ("assertExists", [paths, contents @ ..]) if contents.len() <= 1 => {
                for path in several(paths) {
                    let found = fs::read(file(&path)?);
                    if !file(&path)?.exists() {
                        return failed(format!("Unable to find a file or directory at path [{}].", string(&path)?));
                    }
                    if let Some(expected) = contents.first().filter(|expected| **expected != Null) {
                        if found.ok() != Some(expected.clone().concat_bytes()?) {
                            return failed(format!("File or directory [{}] was found, but content does not match.", string(&path)?));
                        }
                    }
                }
                this()
            }
            ("assertMissing", [paths]) => {
                for path in several(paths) {
                    if file(&path)?.exists() {
                        return failed(format!("Found unexpected file or directory at path [{}].", string(&path)?));
                    }
                }
                this()
            }
            ("assertDirectoryEmpty", [path]) => {
                if !list(Some(path), true, false)?.is_empty() {
                    return failed(format!("Directory [{}] is not empty.", string(path)?));
                }
                this()
            }
            ("assertCount", [path, count]) => {
                let found = list(Some(path), false, false)?.len() as i64;
                if found != int_of(count)? {
                    return failed(format!("Expected [{}] files at [{}], but found [{found}].", string(count)?, string(path)?));
                }
                this()
            }
            _ => return Err(format!("needs PHP (Storage::{name}() with these arguments)").into()),
        })
    }

    // --- Mail, notifications and jobs -------------------------------------------

    /// A record of the application in PHP as the callback of an assertion reads it: its models are of the database, and
    /// its other objects have their properties, private ones too.
    #[cfg(all(rust_data, php_application))]
    fn caught_value(json: &serde_json::Value) -> Result<Value> {
        use serde_json::Value as Json;
        Ok(match json {
            Json::Object(map) => {
                if let Some(Json::Array(parts)) = map.get("__model") {
                    let class = parts[0].as_str().ok_or("a class")?;
                    if info(class).is_err() {
                        return Ok(object(class, vec![("id".into(), caught_value(&parts[1])?)]));
                    }
                    return data::query_method(&query_new(text(info(class)?.class), info(class)?.table), "find", &[caught_value(&parts[1])?]);
                }
                if let Some(Json::String(bytes)) = map.get("__bytes") {
                    return Ok(Text(base64_decode(bytes.as_bytes(), false).ok_or("bytes")?));
                }
                if let Some(Json::Array(parts)) = map.get("__object") {
                    let properties = parts[1].as_object().into_iter().flatten().map(|(name, value)| Ok((name.clone(), caught_value(value)?))).collect::<Result<_>>()?;
                    return Ok(object(parts[0].as_str().ok_or("a class")?, properties));
                }
                Array(map.iter().map(|(key, value)| Ok((key.parse().map_or_else(|_| text(key), Int), caught_value(value)?))).collect::<Result<_>>()?)
            }
            Json::Array(items) => Array(items.iter().enumerate().map(|(index, item)| Ok((Int(index as i64), caught_value(item)?))).collect::<Result<_>>()?),
            other => parse_json(other.to_string().as_bytes()).ok_or("a value")?,
        })
    }

    /// The class, how it went, the classes of the jobs after it, the class and the key of whom a notification reached,
    /// and the object.
    #[cfg(all(rust_data, php_application))]
    type CaughtInPhp = (String, String, Vec<String>, Option<(String, Value)>, Value);

    /// What the fakes of the application in PHP recorded.
    #[cfg(all(rust_data, php_application))]
    fn caught_in_php(facade: &str) -> Result<Vec<CaughtInPhp>> {
        crate::browser_data::caught(facade)?
            .iter()
            .map(|one| {
                let words = |value: &serde_json::Value| value.as_array().into_iter().flatten().filter_map(|word| word.as_str().map(str::to_owned)).collect();
                let to = one["to"][0].as_str().map(|class| Ok::<_, Box<dyn std::error::Error>>((class.to_owned(), caught_value(&one["to"][1])?))).transpose()?;
                Ok((one["class"].as_str().unwrap_or_default().to_owned(), one["how"].as_str().unwrap_or_default().to_owned(), words(&one["with"]), to, caught_value(&one["object"])?))
            })
            .collect()
    }


    #[derive(Default)]
    pub struct Fakes {
        mail: Option<std::rc::Rc<laravel::mail::MailFake>>,
        notification: Option<laravel::notification::NotificationFake>,
        /// The one fake of Queue::fake() and Bus::fake(), which records every job.
        queue: Option<laravel::queue::QueueFake>,
        /// What Queue::fake() and Bus::fake() fake, when the case called them.
        pushed: Option<Selection>,
        bus: Option<Selection>,
        /// The records of Notification::fake(), for an application that sends its notifications with jobs of its own.
        #[cfg(rust_data)]
        notices: Option<forms::Notices>,
        /// The emails that the mailer of the tests keeps, when no fake of the test has them.
        #[cfg(rust_data)]
        outbox: Option<laravel::mail::MailFake>,
        /// What a fake of the queue recorded of the mails and the notifications, which Mail::fake() and
        /// Notification::fake() go on having when another takes its place.
        #[cfg(rust_data)]
        kept: Vec<(&'static str, Vec<serde_json::Value>)>,
        /// The locks of the unique jobs that the test dispatched itself, when those of the application in Rust don't declare theirs.
        #[cfg(rust_data)]
        locked: Vec<jobs::Locked>,
    }

    /// The jobs a fake takes: those of Queue::fake([...]) (`only`), or all but those of
    /// Queue::fakeExcept([...]). laravel-rust selects them by their Rust type, so its fake takes all.
    #[derive(Default, Clone)]
    struct Selection {
        only: bool,
        classes: Vec<String>,
    }

    impl Selection {
        fn all(&self) -> bool {
            !self.only && self.classes.is_empty()
        }

        /// A fake that takes these jobs; the others run, when the application in Rust has those of the list. PHP's fake
        /// of the `bus` has every batch too, whatever its list says: no job that waits in one runs.
        #[cfg_attr(not(rust_data), allow(unused_variables))]
        fn fake(&self, bus: bool) -> laravel::queue::QueueFake {
            let fake = here(laravel::queue::fake);
            #[cfg(rust_data)]
            let batched = |job: &&'static crate::app_jobs::AppJob| bus && jobs::php_class((job.queued_as)()).is_some_and(only_in_batches);
            #[cfg(rust_data)]
            let fake = match self.classes.iter().map(|class| jobs::app_job(class)).collect::<Option<Vec<_>>>() {
                // The jobs that send notifications too, after Notification::fake().
                Some(jobs) if self.only => jobs.into_iter().chain(forms::jobs_of_notices()).chain(jobs::all().filter(batched)).fold(fake, |fake, job| (job.only)(fake)),
                Some(jobs) => jobs.into_iter().filter(|job| !batched(job)).fold(fake, |fake, job| (job.except)(fake)),
                None => fake,
            };
            fake
        }

        /// Whether it takes a job, by what `is` says of the job and each class. None when that
        /// can't be told.
        fn takes(&self, is: impl Fn(&str) -> Option<bool>) -> Option<bool> {
            let of: Vec<Option<bool>> = self.classes.iter().map(|class| is(class)).collect();
            if of.contains(&Some(true)) {
                Some(self.only)
            } else {
                of.iter().all(Option::is_some).then_some(!self.only)
            }
        }
    }

    /// Where PHP has a job that laravel-rust's fake recorded, which it names.
    enum Caught {
        Bus(String),
        Queue(String),
        /// In one of PHP's fakes, under a class that isn't told: SendQueuedMailable of a mail,
        /// CallQueuedListener of a listener.
        Unnamed(String),
        /// In none of them, as far as can be told: PHP may run it.
        Loose(String),
        /// In a batch that Bus::fake() has, or in what one does when it ends: no assertion about jobs finds it.
        Batch,
        /// A notification, which Notification::fake() has.
        #[cfg(rust_data)]
        Notice,
    }

    /// The jobs that laravel-rust 0.5 itself pushes.
    const FRAMEWORK_JOBS: [&str; 6] =
        ["laravel.broadcast.deliver.v1", "laravel.mail.deliver.v1", "laravel.search.sync", "laravel.slack.deliver.v1", "laravel.sms.deliver.v1", "laravel.workflow.advance.v1"];

    #[cfg(rust_data)]
    impl Fakes {
        /// Whether another application can go on with the fakes: they have nothing yet, and are the test's own.
        fn can_follow(&self) -> bool {
            self.notices.is_none()
                && self.outbox.is_none()
                && self.mail.as_deref().is_none_or(|mail| recorded_emails(mail).is_ok_and(|sent| sent.is_empty()))
                && self.notification.as_ref().is_none_or(|sent| recorded_notifications(sent).is_ok_and(|sent| sent.is_empty()))
                && self.queue.as_ref().is_none_or(|queue| queue.batches().is_empty() && debug_strings(&format!("{queue:?}"), "recorded_jobs").is_ok_and(|jobs| jobs.is_empty()))
        }

        /// The same fakes in the application that the case is in now.
        fn follow() {
            let every = Selection::default();
            let (mail, notification, queue) = FAKES.with_borrow(|fakes| {
                // One that takes only some is there for those alone when the other facade fakes nothing.
                let selection = || fakes.pushed.iter().chain(&fakes.bus).find(|selection| !selection.only).or(fakes.pushed.as_ref()).or(fakes.bus.as_ref()).unwrap_or(&every).clone();
                (fakes.mail.is_some(), fakes.notification.is_some(), fakes.queue.is_some().then(selection))
            });
            if mail {
                let fake = std::rc::Rc::new(here(laravel::mail::fake));
                FAKES.with_borrow_mut(|fakes| fakes.mail = Some(fake));
            }
            if notification {
                let fake = here(laravel::notification::fake);
                FAKES.with_borrow_mut(|fakes| fakes.notification = Some(fake));
            }
            // It asks what the others fake.
            if let Some(fake) = queue.map(|selection| selection.fake(FAKES.with_borrow(|fakes| fakes.bus.is_some()))) {
                FAKES.with_borrow_mut(|fakes| fakes.queue = Some(fake));
            }
        }
    }

    /// Whether Bus::fake() has the job when the test dispatches it.
    pub fn dispatches_to_a_fake(job: &str) -> bool {
        FAKES.with_borrow(|fakes| fakes.bus_takes(job))
    }

    impl Fakes {
        fn caught(&self) -> Result<Vec<Caught>> {
            let Some(queue) = &self.queue else { return Ok(Vec::new()) };
            let recorded = debug_strings(&format!("{queue:?}"), "recorded_jobs")?;
            // What Mail::fake() and Notification::fake() have, PHP pushes to no queue.
            #[cfg(rust_data)]
            let recorded = recorded.into_iter().filter(|job| !self.carries(job));
            #[cfg(not(rust_data))]
            let recorded = recorded.into_iter();
            #[cfg(rust_data)]
            let recorded = jobs::php_classes(queue, recorded.collect())?.into_iter();
            let mut caught = recorded.map(|job| self.catch(job, false)).collect::<Result<Vec<Caught>>>()?;
            for batch in queue.batches() {
                if format!("{batch:?}").contains("continuation: Some(") {
                    // A chain that starts with a batch, which PHP dispatches as a job, ChainedBatch.
                    let batch = "batch".to_owned();
                    caught.push(if self.bus.as_ref().is_some_and(Selection::all) { Caught::Unnamed(batch) } else { self.held(batch) });
                } else if self.bus.is_none() {
                    // PHP pushes the jobs of a batch to the queue; Bus::fake() keeps batches apart.
                    let jobs = batch.jobs();
                    for (index, job) in jobs.names().into_iter().map(|job| in_php(job.to_owned())).enumerate() {
                        caught.push(if jobs.batch(index).is_some() { self.held(job) } else { self.catch(job, true)? });
                    }
                }
            }
            Ok(caught)
        }

        fn catch(&self, job: String, batched: bool) -> Result<Caught> {
            #[cfg(rust_data)]
            if forms::sends_notices(&job) {
                // PHP queues a notification as SendQueuedNotifications.
                return Ok(if self.notices.is_some() { Caught::Notice } else { self.held(job) });
            }
            if !is_job(&job) {
                return Ok(self.catch_unnamed(job));
            }
            one_class(&job, Kind::Job)?;
            if self.bus.is_some() && only_in_batches(&job) {
                return Ok(Caught::Batch);
            }
            // Bus's fake asks whether the job is of a class; Queue's, whether it is an instance.
            if !batched && self.bus_takes(&job) {
                return Ok(Caught::Bus(job));
            }
            // PHP runs a job that isn't ShouldQueue at once, except in a batch.
            let queued = batched || is_a(&job, r"Illuminate\Contracts\Queue\ShouldQueue", Kind::Job) == Some(true);
            let taken = queued && self.pushed.as_ref().is_some_and(|pushed| pushed.takes(|class| is_a(&job, class, Kind::Job)) == Some(true));
            Ok(if taken { Caught::Queue(job) } else { Caught::Loose(job) })
        }

        fn bus_takes(&self, job: &str) -> bool {
            self.bus.as_ref().is_some_and(|bus| bus.takes(|class| Some(is_class(job, class, Kind::Job))) == Some(true))
        }

        fn catch_unnamed(&self, job: String) -> Caught {
            // SendQueuedMailable and SendQueuedNotifications in PHP.
            #[cfg(rust_data)]
            if CARRIERS.iter().any(|carrier| carried_by(&job, carrier)) {
                return self.held(job);
            }
            // Any other name may be the one that a job of the application has of its own.
            if FRAMEWORK_JOBS.contains(&job.as_str()) || names_listener(&job) { self.held(job) } else { Caught::Loose(job) }
        }

        /// What PHP queues and is no instance of a job of the application.
        fn held(&self, job: String) -> Caught {
            let takes = |pushed: &Selection| pushed.takes(|class| is_job(class).then_some(false)) == Some(true);
            if self.pushed.as_ref().is_some_and(takes) { Caught::Unnamed(job) } else { Caught::Loose(job) }
        }

        /// Why the case needs PHP when the fake recorded what PHP would have run. Asked before the
        /// record goes: at the end, and when a fake replaces it.
        fn let_run(&self) -> Option<String> {
            let caught = match self.caught() {
                Ok(caught) => caught,
                Err(error) => return Some(error.to_string()),
            };
            // A broadcast that PHP runs reaches the broadcaster of the tests, which sends nothing.
            let run: Vec<&str> = caught
                .iter()
                .filter_map(|caught| if let Caught::Loose(job) = caught { Some(job.as_str()) } else { None })
                .filter(|job| *job != "laravel.broadcast.deliver.v1")
                .collect();
            (!run.is_empty()).then(|| format!("needs PHP (the application dispatched {}, which PHP's Queue::fake() or Bus::fake() may let run and laravel-rust's fake records)", run.join(", ")))
        }

        /// An error when PHP may count fewer jobs of a class than the fake recorded: the application and the test dispatched it,
        /// or the test did with other arguments, and PHP asks the `uniqueId()` of each one.
        #[cfg(rust_data)]
        fn tells_the_unique(&self, caught: &[Caught], asked: Option<&Value>) -> Result<()> {
            for locked in &self.locked {
                let class = locked.class();
                if asked.is_some_and(|asked| matches!(asked, Text(_)) && string(asked).is_ok_and(|asked| asked.trim_start_matches('\\') != class)) {
                    continue;
                }
                let of_it: Vec<&jobs::Locked> = self.locked.iter().filter(|other| other.class() == class).collect();
                let recorded = caught.iter().filter(|caught| matches!(caught, Caught::Bus(job) | Caught::Queue(job) if is_class(job, class, Kind::Job))).count();
                if recorded > 1 && (recorded > of_it.len() || !of_it.iter().all(|locked| locked.is_by_id())) {
                    return Err(format!("needs PHP ({} is unique, and the job in Rust doesn't say so: the helper `{0}->uniqueId` tells which of its dispatches are one)", short(class)).into());
                }
            }
            Ok(())
        }

        /// Whether a new Queue::fake() or Bus::fake() (`bus`) goes on with the record, which both
        /// facades share. An error when PHP's fakes would keep what the record can't tell.
        fn goes_on(&self, bus: bool) -> Result<bool> {
            if let Some(reason) = self.let_run() {
                return Err(reason.into());
            }
            let caught = self.caught()?;
            if if bus { self.pushed.is_some() } else { self.bus.is_some() } {
                if !caught.is_empty() || self.queue.as_ref().is_some_and(|queue| !queue.batches().is_empty()) {
                    return Err("needs PHP (Queue::fake() and Bus::fake(), one of them after the application dispatched a job: laravel-rust's fake records for both)".into());
                }
                return Ok(true);
            }
            let unique = |caught: &Caught| matches!(caught, Caught::Bus(job) if is_a(job, r"Illuminate\Contracts\Queue\ShouldBeUnique", Kind::Job) == Some(true));
            if bus && caught.iter().any(unique) {
                return Err("needs PHP (Bus::fake() after the application dispatched a unique job, whose lock PHP keeps and laravel-rust's new fake doesn't)".into());
            }
            Ok(false)
        }
    }

    // An application may send its mails and its notifications in jobs of its own, which laravel-rust's fakes of both don't
    // record. The project's helper `SendWelcome::mail` or `Notify::notification` says so: it gets the fields of the job,
    // and gives the mailable or the notification that PHP has for it, or null when it is none. `hasTo()` among the
    // properties of a mailable has its addresses; `notifiable()` and `channels()` of a notification, whom it reaches and how.
    #[cfg(rust_data)]
    const CARRIERS: [&str; 2] = ["mail", "notification"];

    #[cfg(rust_data)]
    fn carried_by(job: &str, carrier: &str) -> bool {
        helper(&format!("{}::{carrier}", jobs::short_name(job))).is_some()
    }

    #[cfg(rust_data)]
    fn carriers(carrier: &'static str) -> impl Iterator<Item = &'static crate::app_jobs::AppJob> {
        jobs::all().filter(move |job| carried_by(job.name, carrier))
    }

    #[cfg(rust_data)]
    impl Fakes {
        /// The carriers that the fakes of the case take in.
        fn faked(&self) -> impl Iterator<Item = &'static str> {
            CARRIERS.into_iter().zip([self.mail.is_some(), self.notification.is_some()]).filter(|(_, is_faked)| *is_faked).map(|(carrier, _)| carrier)
        }

        fn carries(&self, job: &str) -> bool {
            self.faked().any(|carrier| carried_by(job, carrier))
        }

        /// The jobs that a fake of the queue takes in for them.
        fn with_carriers(&self, fake: laravel::queue::QueueFake) -> laravel::queue::QueueFake {
            self.faked().flat_map(carriers).fold(fake, |fake, job| (job.only)(fake))
        }

        /// After Mail::fake() or Notification::fake(): from now on those jobs are recorded and don't run.
        fn carry(&mut self) -> Result<()> {
            if self.faked().flat_map(carriers).next().is_none() {
                return Ok(());
            }
            let some = [&self.pushed, &self.bus].into_iter().flatten().any(|selection| !selection.all());
            if self.queue.is_some() && (some || self.pushed.is_none() && self.bus.is_none()) {
                let queue = self.queue.as_ref().map(|queue| debug_strings(&format!("{queue:?}"), "recorded_jobs")).transpose()?.unwrap_or_default();
                // The one that Notification::fake() put for the jobs that send them takes the carriers too.
                #[cfg(not(php_application))]
                if self.notices.is_some() {
                    self.queue = self.queue.take().map(|queue| self.with_carriers(queue));
                    return Ok(());
                }
                if some || !queue.is_empty() {
                    return Err("needs PHP (Mail::fake() or Notification::fake() after another fake of the queue)".into());
                }
                self.queue = None;
            }
            if self.queue.is_none() {
                self.queue = Some(self.with_carriers(here(laravel::queue::fake)));
            }
            Ok(())
        }

        /// Before a new fake of the queue, which begins without what the one before it recorded.
        fn keep_carried(&mut self) -> Result<()> {
            let kept = self.faked().map(|carrier| Ok((carrier, self.carried(carrier)?))).collect::<Result<Vec<_>>>()?;
            self.kept = kept;
            Ok(())
        }

        /// What the jobs recorded carry.
        fn carried(&self, carrier: &'static str) -> Result<Vec<serde_json::Value>> {
            let mut found: Vec<serde_json::Value> = self.kept.iter().filter(|(of, _)| *of == carrier).flat_map(|(_, jobs)| jobs.clone()).collect();
            let Some(queue) = &self.queue else { return Ok(found) };
            for job in carriers(carrier) {
                let jobs = (job.recorded)(queue).map_err(|error| error.to_string())?;
                found.extend(jobs.into_iter().map(|(fields, ..)| serde_json::json!([job.name, fields])));
            }
            Ok(found)
        }
    }

    /// The mailables or the notifications that the application sent in jobs of its own, each with its class.
    #[cfg(rust_data)]
    fn carried(carrier: &'static str) -> Result<Vec<(String, Value)>> {
        let jobs = FAKES.with_borrow(|fakes| fakes.carried(carrier))?;
        let mut found = Vec::new();
        for job in jobs {
            let name = job[0].as_str().unwrap_or_default();
            let helper = helper(&format!("{}::{carrier}", jobs::short_name(name))).ok_or("a helper")?;
            let value = helper(vec![parse_json(job[1].to_string().as_bytes()).ok_or("the fields of a job")?])?;
            if value == Null {
                continue;
            }
            let (class, properties) = plain_object(&value).ok_or_else(|| format!("{name}::{carrier} gives {}", shown(&value)))?;
            // Its job waits for the commit, as every one that laravel-rust queues.
            if !properties.iter().any(|(own, _)| own == "afterCommit") {
                set_property(&value, "afterCommit", Bool(true));
            }
            found.push((class, value));
        }
        Ok(found)
    }

    /// The class in PHP of a job that laravel-rust names, when its name alone doesn't say it.
    fn in_php(job: String) -> String {
        #[cfg(rust_data)]
        if let Some(class) = jobs::php_class(&job) {
            return class.to_owned();
        }
        job
    }

    fn outcome_needs_php(outcome: &Outcome) -> bool {
        match outcome {
            Ok(Err(error)) => is_refusal(&error.to_string()),
            Ok(Ok(())) => false,
            Err(payload) => payload.downcast_ref::<String>().map(String::as_str).or_else(|| payload.downcast_ref::<&str>().copied()).is_some_and(|message| is_refusal(message)),
        }
    }

    /// Whether a Rust type or job name names the PHP class: `app::mail::TicketCreated` and
    /// `App\Mail\TicketCreated`. PHP looks the class up by its name, which has no leading backslash:
    /// `'\App\Mail\TicketCreated'` names none (`::class` never gives one).
    fn names_class(rust: &str, class: &str) -> bool {
        if class.starts_with('\\') {
            return false;
        }
        rust == class || rust.rsplit("::").next().and_then(|last| last.rsplit('\\').next()) == Some(short(class))
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Job,
        Mailable,
        Notification,
    }

    fn kind_of(ancestors: &[&str]) -> Kind {
        if ancestors.contains(&r"Illuminate\Contracts\Mail\Mailable") {
            Kind::Mailable
        } else if ancestors.contains(&r"Illuminate\Notifications\Notification") {
            Kind::Notification
        } else {
            Kind::Job
        }
    }

    /// The classes of `app/` that a Rust name may be of, as `names_class` says: several when they
    /// share their short name.
    fn classes_of(rust: &str, kind: Kind) -> Vec<&'static (&'static str, &'static [&'static str])> {
        let rust = port_of(rust, kind).unwrap_or(rust);
        crate::factories::ANCESTORS.iter().filter(|(class, ancestors)| names_class(rust, class) && kind_of(ancestors) == kind).collect()
    }

    /// The class of `app/` that the documentation of a mailable names first: whose port it is, as with the jobs.
    #[cfg(rust_data)]
    fn port_of(rust: &str, kind: Kind) -> Option<&'static str> {
        let inside = rust.split_once("::").filter(|_| kind == Kind::Mailable)?.1;
        let (_, says) = crate::app_jobs::MAILS.iter().find(|(name, _)| *name == inside)?;
        says.first().copied().filter(|name| crate::factories::ANCESTORS.iter().any(|(class, _)| names_class(name, class)))
    }

    /// Whether the documentation of a mailable says first that it is the mail of a notification, `InvoicePaid::toMail`, which
    /// in PHP is no mailable: Mail::fake() has none of it.
    fn is_message_of_a_notification(rust: &str) -> bool {
        #[cfg(rust_data)]
        {
            let says = rust.split_once("::").and_then(|(_, inside)| crate::app_jobs::MAILS.iter().find(|(name, _)| *name == inside)).and_then(|(_, says)| says.first());
            let Some(notification) = says.and_then(|says| says.strip_suffix("::toMail")) else { return false };
            let classes = classes_of(notification, Kind::Notification);
            !classes.is_empty() && classes.iter().all(|(class, _)| crate::factories::MAIL_MESSAGES.contains(class))
        }
        #[cfg(not(rust_data))]
        {
            let _ = rust;
            false
        }
    }

    #[cfg(not(rust_data))]
    fn port_of(_: &str, _: Kind) -> Option<&'static str> {
        None
    }

    /// An error when the name may be of several classes of `app/`, which PHP tells apart.
    fn one_class(rust: &str, kind: Kind) -> Result<()> {
        let classes: Vec<&str> = classes_of(rust, kind).into_iter().map(|(class, _)| *class).collect();
        if classes.len() > 1 { Err(format!("needs PHP (the application's {rust} may be any of {}, which have one short name)", classes.join(", ")).into()) } else { Ok(()) }
    }

    /// Whether PHP only dispatches a job in a batch, or when one ends. The application in Rust may dispatch it alone.
    fn only_in_batches(job: &str) -> bool {
        let of = classes_of(job, Kind::Job);
        !of.is_empty() && of.iter().all(|(class, _)| crate::factories::BATCHED.iter().any(|(batched, _)| batched == class))
    }

    /// Whether what has this Rust name is of the class that a test names, and not of one that
    /// extends it. A full name, as `imported` gives, is compared whole, as PHP does.
    fn is_class(rust: &str, class: &str, kind: Kind) -> bool {
        match classes_of(rust, kind).as_slice() {
            [(own, _)] if class.contains('\\') => *own == class,
            _ => names_class(port_of(rust, kind).unwrap_or(rust), class),
        }
    }

    /// Whether a mailable or a job with this Rust name is an instance of the PHP class, as
    /// `instanceof` says of its class in the application, whatever the case of the letters. None
    /// when that can't be told.
    fn is_a(rust: &str, class: &str, kind: Kind) -> Option<bool> {
        let class = class.trim_start_matches('\\');
        let classes = crate::factories::ANCESTORS;
        let same = |name: &str| short(name).eq_ignore_ascii_case(short(class));
        let own = classes_of(rust, kind);
        if own.is_empty() {
            // A mail that the application writes as laravel-rust's own message has no class to tell.
            if kind == Kind::Mailable && rust.starts_with("laravel") {
                return None;
            }
            // A name of no class of the application: it isn't of a class that no other extends.
            let named = names_class(&rust.to_ascii_lowercase(), &class.to_ascii_lowercase());
            let known = classes.iter().any(|(name, _)| same(name)) && !classes.iter().any(|(_, ancestors)| ancestors.iter().any(|ancestor| same(ancestor)));
            // A mail may have another name in Rust than the class it comes from: only its documentation tells that it is of none asked for.
            let is_told = kind != Kind::Mailable || port_of(rust, kind).is_some() || is_message_of_a_notification(rust);
            return if named { Some(true) } else { (known && is_told).then_some(false) };
        }
        // The classes the name may be of: several for a short name, and the answer is the one they
        // all give; none for a name unknown here, which may be an alias of one of them.
        let of_kind = classes.iter().filter(|(_, ancestors)| kind_of(ancestors) == kind);
        let names = of_kind.flat_map(|(name, ancestors)| std::iter::once(name).chain(ancestors.iter())).copied();
        let asked: Vec<&str> = names.filter(|name| if class.contains('\\') { name.eq_ignore_ascii_case(class) } else { same(name) }).collect();
        let mut answers = own.iter().flat_map(|(name, ancestors)| asked.iter().map(move |asked| name.eq_ignore_ascii_case(asked) || ancestors.iter().any(|ancestor| ancestor.eq_ignore_ascii_case(asked))));
        let is = answers.next()?;
        answers.all(|answer| answer == is).then_some(is)
    }

    /// Whether a Rust name, or a PHP class, names a job of the application and no queued listener,
    /// which PHP queues as another class.
    fn is_job(name: &str) -> bool {
        !classes_of(name, Kind::Job).is_empty() && !names_listener(name)
    }

    /// By its class or, of a listener that is a function in Rust, in snake case:
    /// `app::listeners::send_receipt` of `SendReceipt`.
    fn names_listener(name: &str) -> bool {
        let function = name.rsplit_once("::").map(|(_, last)| last).filter(|last| last.starts_with(|first: char| first.is_ascii_lowercase()));
        let function = function.map(|function| function.replace('_', ""));
        crate::factories::QUEUED_LISTENERS.iter().any(|class| names_class(name, class) || function.as_ref().is_some_and(|function| function.eq_ignore_ascii_case(short(class))))
    }

    // laravel-rust's fakes list what they recorded only in their `Debug`, which names each
    // record's type, how it went and to whom; their typed views need the Rust type, which a PHP
    // class doesn't give. The views below read that list.

    /// The strings of the list `field: [...]` in a `Debug` output.
    fn debug_strings(debug: &str, field: &str) -> Result<Vec<String>> {
        let unreadable = || -> Box<dyn std::error::Error> { format!("needs PHP (laravel-rust's fake lists what it recorded in a form this version of laravel-testing-rs doesn't read: {debug})").into() };
        let at = debug.find(&format!("{field}: [")).ok_or_else(unreadable)? + field.len() + 3;
        let mut chars = debug[at..].chars().peekable();
        let mut out = Vec::new();
        loop {
            match chars.next().ok_or_else(unreadable)? {
                ']' => return Ok(out),
                ',' | ' ' => {}
                '"' => {
                    let mut text = String::new();
                    loop {
                        match chars.next().ok_or_else(unreadable)? {
                            '"' => break,
                            '\\' => match chars.next().ok_or_else(unreadable)? {
                                'n' => text.push('\n'),
                                'r' => text.push('\r'),
                                't' => text.push('\t'),
                                '0' => text.push('\0'),
                                'u' => {
                                    let code: String = chars.by_ref().skip(1).take_while(|c| *c != '}').collect();
                                    text.push(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32).ok_or_else(unreadable)?);
                                }
                                other => text.push(other),
                            },
                            other => text.push(other),
                        }
                    }
                    out.push(text);
                }
                _ => return Err(unreadable()),
            }
        }
    }

    /// The addresses of `[Name <a@b.c>, d@e.f]`.
    fn addresses(list: &str) -> Vec<String> {
        list.split(", ")
            .filter_map(|address| {
                let address = address.trim();
                let email = match (address.rfind('<'), address.ends_with('>')) {
                    (Some(open), true) => &address[open + 1..address.len() - 1],
                    _ => address,
                };
                email.contains('@').then(|| email.to_owned())
            })
            .collect()
    }

    /// An email the mail fake recorded: `app::mail::Welcome sent via `smtp` to [a@b.c]: "Hi"`.
    struct RecordedEmail {
        name: String,
        queued: bool,
        /// The mail itself, of the application in PHP.
        value: Value,
    }

    fn recorded_emails(fake: &laravel::mail::MailFake) -> Result<Vec<RecordedEmail>> {
        let mut before: Vec<String> = Vec::new();
        debug_strings(&format!("{fake:?}"), "recorded")?
            .into_iter()
            .map(|record| {
                let (name, queued) = match (record.find(" sent via `"), record.find(" queued via `")) {
                    (Some(at), queued) if queued.is_none_or(|queued| at < queued) => (&record[..at], false),
                    (_, Some(at)) => (&record[..at], true),
                    _ => return Err(format!("needs PHP (laravel-rust's mail fake recorded {record:?}, which this version of laravel-testing-rs doesn't read)").into()),
                };
                // What it says of whom the mail goes to: `hasTo()` of a callback reads it.
                let to = record.split_once("` to [").and_then(|(_, rest)| rest.split_once("]: ")).map(|(list, _)| addresses(list));
                let known = to.map(|to| ("hasTo()".to_owned(), answers::list_of(to.iter().map(|address| text(address)))));
                // The fields of a mail are of its Rust type: a helper `InvoicePaid::sent` of the project gives those of
                // the one in this place among the mails of the class, by what `outbox()` has.
                #[cfg(rust_data)]
                let known = {
                    let place = before.iter().filter(|other| *other == name).count();
                    before.push(name.to_owned());
                    let told = helper(&format!("{}::sent", jobs::short_name(name))).map(|sent| sent(vec![Int(place as i64)])).transpose()?;
                    let told = told.map(array_items).unwrap_or_default().into_iter().map(|(name, value)| Ok((string(&name)?, value)));
                    known.into_iter().map(Ok).chain(told).collect::<Result<Vec<_>>>()?
                };
                Ok(RecordedEmail { name: name.to_owned(), queued, value: object(name, known.into_iter().collect()) })
            })
            .collect()
    }

    /// A notification the fake recorded: `app::Invoiced sent by mail to [a@b.c]: "Paid" and ...`;
    /// the addresses of its mail, when it went by mail.
    struct RecordedNotification {
        name: String,
        mail: Option<Vec<String>>,
        /// The class and the key of the one that it reached, which the fake of laravel-rust doesn't record.
        notifiable: Option<(String, Value)>,
        /// The notification, its channels, whom it reaches and in what language, when they are told: what a callback gets.
        value: Option<Vec<Value>>,
    }

    fn recorded_notifications(fake: &laravel::notification::NotificationFake) -> Result<Vec<RecordedNotification>> {
        debug_strings(&format!("{fake:?}"), "recorded")?
            .into_iter()
            .map(|record| {
                let at = match (record.find(" sent by "), record.find(" queued by ")) {
                    (Some(at), queued) if queued.is_none_or(|queued| at < queued) => at,
                    (_, Some(at)) => at,
                    _ => return Err(format!("needs PHP (laravel-rust's notification fake recorded {record:?}, which this version of laravel-testing-rs doesn't read)").into()),
                };
                let mail = record[at..].find(" by mail to [").map(|start| {
                    let list = &record[at + start + " by mail to [".len()..];
                    addresses(&list[..list.find("]: ").unwrap_or(list.len())])
                });
                Ok(RecordedNotification { name: record[..at].to_owned(), mail, notifiable: None, value: None })
            })
            .collect()
    }

    /// What a step gives a fake, with the full name of each class that the case's file imports.
    fn imported(value: &Value) -> Value {
        match value {
            Text(name) => {
                let uses = STATE.with_borrow(|state| state.uses);
                uses.iter().find(|class| short(class).as_bytes() == name.as_slice()).map_or_else(|| value.clone(), |class| text(class))
            }
            Array(items) => Array(items.iter().map(|(key, item)| (key.clone(), imported(item))).collect()),
            other => other.clone(),
        }
    }

    /// What a fake answers about the jobs of a class with their fields: with a callback, a queue, or the jobs themselves.
    #[cfg(rust_data)]
    fn recorded_jobs(facade: &str, name: &str, args: &[Value], caught: &[Caught]) -> Result<Option<Value>> {
        // `assertPushed(fn (SendInvoiceJob $job) => ...)`: the class is the type of the parameter.
        let typed;
        let args = match args {
            [filter @ Callback(id)] => match first_type(*id) {
                Some(class) => {
                    typed = [text(class.trim_start_matches('\\')), filter.clone()];
                    typed.as_slice()
                }
                None => args,
            },
            args => args,
        };
        if name == "dispatched()->any" {
            return Ok(recorded_jobs(facade, "dispatched()->count", args, caught)?.map(|count| Bool(count != Int(0))));
        }
        let sends = |class: &Value| facade == "Queue" && string(class).is_ok_and(|class| class.trim_start_matches('\\') == jobs::SENDS) && !forms::notice_jobs().is_empty();
        let (class, filter, queue) = match (name, args) {
            ("assertPushed" | "assertNotPushed", [class]) if sends(class) => (class, None, None),
            ("assertPushedOn", [queue, class, filter @ ..]) if filter.len() <= 1 => (class, filter.first(), Some(queue)),
            ("assertPushed" | "assertDispatched" | "assertNotPushed" | "assertNotDispatched" | "pushed" | "dispatched" | "pushed()->count" | "dispatched()->count", [class, filter @ Callback(_)]) => (class, Some(filter), None),
            ("pushed" | "dispatched", [class]) => (class, None, None),
            _ => return Ok(None),
        };
        let of_sends = sends(class);
        let class = string(class)?;
        let of_mails = facade == "Queue" && class.trim_start_matches('\\') == jobs::SENDS_MAIL && carriers("mail").next().is_some();
        if !of_sends && !of_mails && jobs::app_job(&class).is_none() {
            return Ok(None);
        }
        let (all, own): (Vec<(Value, Value)>, usize) = if of_sends {
            // Notification::fake() has the notifications, and the queue none of them.
            let faked = FAKES.with_borrow(|fakes| fakes.notices.is_some() || fakes.notification.is_some());
            if caught.iter().any(|caught| matches!(caught, Caught::Unnamed(job) | Caught::Loose(job) if job == "laravel.mail.deliver.v1" || matches!(caught, Caught::Loose(_)) && forms::sends_notices(job))) {
                return Err(format!("needs PHP ({facade}::{name}(): the application in Rust doesn't tell which of its emails are notifications)").into());
            }
            let all: Vec<_> = if faked { Vec::new() } else { jobs::recorded_sends(queue.is_some())? };
            let count = all.len();
            (all, count)
        } else if of_mails {
            // Mail::fake() has the mails, and the queue none of them.
            let is_faked = FAKES.with_borrow(|fakes| fakes.mail.is_some());
            if caught.iter().any(|caught| matches!(caught, Caught::Unnamed(job) | Caught::Loose(job) if job == "laravel.mail.deliver.v1")) {
                return Err(format!("needs PHP ({facade}::{name}(): laravel-rust doesn't tell the class of a mail that waits in the queue)").into());
            }
            let all = if is_faked { Vec::new() } else { jobs::recorded_mails(carriers("mail"))? };
            let count = all.len();
            (all, count)
        } else if FAKES.with_borrow(|fakes| fakes.bus.is_some()) && only_in_batches(&class) {
            (Vec::new(), 0)
        } else {
            let all = FAKES.with_borrow(|fakes| fakes.queue.as_ref().map(|queue| jobs::recorded(queue, &class))).ok_or("no fake")??;
            // Those of the other facade are recorded with them, and their fields don't say whose they are.
            let own = caught.iter().filter(|caught| matches!((caught, facade), (Caught::Bus(job), "Bus") | (Caught::Queue(job), "Queue") if is_class(job, &class, Kind::Job))).count();
            (all, own)
        };
        if own != all.len() {
            return Err(format!("needs PHP ({facade}::{name}(): {} jobs {} recorded, {own} of them by {facade}::fake())", all.len(), short(&class)).into());
        }
        let mut found = Vec::new();
        for (job, on) in all {
            let fits = match filter {
                Some(filter) if *filter != Null => invoke(filter, vec![job.clone(), on.clone()])?.truthy(),
                _ => true,
            };
            if fits && queue.is_none_or(|queue| *queue == on) {
                found.push(job);
            }
        }
        let failed = |message: String| -> Result<Option<Value>> { Err(Box::new(Failed(format!("{facade}::{name}(): {message}")))) };
        match name {
            "pushed" | "dispatched" => Ok(Some(answers::list_of(found))),
            "pushed()->count" | "dispatched()->count" => Ok(Some(Int(found.len() as i64))),
            "assertNotPushed" | "assertNotDispatched" if found.is_empty() => Ok(Some(Null)),
            "assertNotPushed" | "assertNotDispatched" => failed(format!("{} {class} were recorded", found.len())),
            _ if found.is_empty() => failed(format!("no {class} like that was recorded, of {own}")),
            _ => Ok(Some(Null)),
        }
    }

    const QUEUE_FAKE: &str = "Illuminate\\Support\\Testing\\Fakes\\QueueFake";
    /// The bus itself, which Bus::fake() leaves in the container.
    #[cfg(all(rust_data, not(php_application)))]
    const BUS: &str = "Illuminate\\Bus\\Dispatcher";
    const BUS_FAKE: &str = "Illuminate\\Support\\Testing\\Fakes\\BusFake";

    /// Mail::, Notification::, Queue:: and Bus::: the fake, then what it recorded. Bus and Queue
    /// share the application's one queue fake, which `dispatch_sync` records too: `Caught` tells
    /// which of PHP's two fakes has each job. The names that end
    /// in `()->count` are the counts of `translated_fake`.
    fn fake_call(facade: &str, name: &str, args: &[Value]) -> Result<Value> {
        let args: Vec<Value> = args.iter().map(imported).collect();
        let args = args.as_slice();
        let classes = |value: Option<&Value>| -> Result<Vec<String>> {
            match value {
                None => Ok(Vec::new()),
                Some(Array(items)) => items.iter().map(|(_, class)| string(class)).collect(),
                Some(class) => Ok(vec![string(class)?]),
            }
        };
        #[cfg(all(rust_data, php_application))]
        if name.starts_with("fake") && args.len() <= 1 {
            let classes = classes(args.first())?;
            crate::browser_data::fake(facade, serde_json::json!({"except": name == "fakeExcept", "classes": classes}))?;
            return Ok(Null);
        }
        match (facade, name, args) {
            ("Mail", "fake", []) => {
                let fake = here(laravel::mail::fake);
                FAKES.with_borrow_mut(|fakes| fakes.mail = Some(std::rc::Rc::new(fake)));
                #[cfg(rust_data)]
                FAKES.with_borrow_mut(|fakes| fakes.kept.retain(|(carrier, _)| *carrier != "mail"));
                #[cfg(rust_data)]
                FAKES.with_borrow_mut(Fakes::carry)?;
                return Ok(Null);
            }
            ("Notification", "fake", []) => {
                let fake = here(laravel::notification::fake);
                FAKES.with_borrow_mut(|fakes| fakes.notification = Some(fake));
                #[cfg(rust_data)]
                FAKES.with_borrow_mut(|fakes| fakes.kept.retain(|(carrier, _)| *carrier != "notification"));
                #[cfg(all(rust_data, not(php_application)))]
                forms::fake_notices()?;
                #[cfg(rust_data)]
                FAKES.with_borrow_mut(Fakes::carry)?;
                return Ok(Null);
            }
            // laravel-rust selects the jobs a fake records by their Rust type only: the fake
            // records them all, and a case whose application dispatched another job needs PHP.
            ("Queue" | "Bus", "fake" | "fakeExcept", rest) if rest.len() <= 1 => {
                let classes = classes(rest.first())?;
                let selection = Selection { only: name == "fake" && !classes.is_empty(), classes };
                let bus = facade == "Bus";
                if !FAKES.with_borrow(|fakes| fakes.goes_on(bus))? {
                    // Those of mails and notifications go on in the fakes of both.
                    #[cfg(rust_data)]
                    FAKES.with_borrow_mut(Fakes::keep_carried)?;
                    let fake = selection.fake(bus);
                    #[cfg(rust_data)]
                    FAKES.with_borrow_mut(forms::keep_notices);
                    #[cfg(rust_data)]
                    let fake = if selection.only { FAKES.with_borrow(|fakes| fakes.with_carriers(fake)) } else { fake };
                    FAKES.with_borrow_mut(|fakes| fakes.queue = Some(fake));
                    #[cfg(rust_data)]
                    FAKES.with_borrow_mut(|fakes| fakes.locked.clear());
                }
                FAKES.with_borrow_mut(|fakes| *(if bus { &mut fakes.bus } else { &mut fakes.pushed }) = Some(selection));
                // `$queue = Queue::fake()`, whose methods are those of the facade.
                return Ok(object(if bus { BUS_FAKE } else { QUEUE_FAKE }, Vec::new()));
            }
            // Bus::fake()->except([...]) of one that records everything: those go on, as with fakeExcept().
            ("Bus", "except", [excepted]) => {
                let Some(had) = FAKES.with_borrow(|fakes| fakes.bus.as_ref().filter(|had| !had.only).map(|had| had.classes.clone())) else {
                    return Err("needs PHP (Bus::except() of a fake of some jobs)".into());
                };
                let every = had.into_iter().chain(classes(Some(excepted))?).enumerate().map(|(index, class)| (Int(index as i64), text(&class)));
                return fake_call(facade, "fakeExcept", &[Array(every.collect())]);
            }
            // `Bus::swap(app(Dispatcher::class))`: from now on the jobs run, and what the fake had is forgotten.
            #[cfg(all(rust_data, not(php_application)))]
            ("Bus", "swap", [bus]) if plain_object(bus).is_some_and(|(class, _)| class == BUS) => {
                if doubles::resolved(BUS).is_some() {
                    return Err("needs PHP (Bus::swap() after a double of the bus)".into());
                }
                let (fakes_bus, fakes_more) = FAKES.with_borrow(|fakes| (fakes.bus.is_some(), fakes.pushed.is_some() || fakes.notices.is_some()));
                if fakes_bus && fakes_more {
                    return Err("needs PHP (Bus::swap() after another fake of the jobs: laravel-rust's fake records for both)".into());
                }
                if fakes_bus {
                    FAKES.with_borrow(|fakes| fakes.goes_on(true))?;
                    FAKES.with_borrow_mut(|fakes| {
                        fakes.keep_carried()?;
                        (fakes.queue, fakes.bus) = (None, None);
                        fakes.carry()
                    })?;
                }
                return Ok(Null);
            }
            _ => {}
        }
        let failed = |message: String| -> Result<Value> { Err(Box::new(Failed(format!("{facade}::{name}(): {message}")))) };
        let count_of = |count: usize, expected: &Value| -> Result<Value> {
            let expected = int_of(expected)?;
            if count as i64 == expected { Ok(Null) } else { failed(format!("{count} recorded, {expected} expected")) }
        };
        // Queue::pushedJobs() and Notification::sentNotifications(), which a case compares with []:
        // what they list are PHP objects, so more than nothing is an object that only differs from it.
        let listed = |names: Vec<String>| if names.is_empty() { list![] } else { object(&format!("what {facade}::fake() recorded"), names.into_iter().map(|name| (name, Null)).collect()) };
        #[cfg(all(rust_data, php_application))]
        if matches!(facade, "Queue" | "Bus") {
            let caught = caught_in_php(facade)?;
            let matching = |class: &Value, filter: Option<&Value>, how: &[&str]| -> Result<Vec<Value>> {
                let class = string(class)?;
                let mut found = Vec::new();
                for (own, went, _, _, job) in &caught {
                    if own.trim_start_matches('\\') != class.trim_start_matches('\\') || !how.is_empty() && !how.contains(&went.as_str()) {
                        continue;
                    }
                    if match filter.filter(|filter| **filter != Null) {
                        Some(filter) => invoke(filter, vec![job.clone()])?.truthy(),
                        None => true,
                    } {
                        found.push(job.clone());
                    }
                }
                Ok(found)
            };
            return match (name, args) {
                ("assertPushed" | "assertDispatched", [class, times @ Int(_)]) | ("assertPushedTimes" | "assertDispatchedTimes", [class, times]) => count_of(matching(class, None, &[])?.len(), times),
                ("assertPushedTimes" | "assertDispatchedTimes" | "assertPushedOnce" | "assertDispatchedOnce", [class]) => count_of(matching(class, None, &[])?.len(), &Int(1)),
                ("assertPushed" | "assertDispatched" | "assertDispatchedSync" | "assertDispatchedAfterResponse", [class, rest @ ..]) if rest.len() <= 1 => {
                    let how: &[&str] = match name {
                        "assertDispatchedSync" => &["sync"],
                        "assertDispatchedAfterResponse" => &["after"],
                        _ => &[],
                    };
                    if matching(class, rest.first(), how)?.is_empty() { failed(format!("no {} was recorded", string(class)?)) } else { Ok(Null) }
                }
                ("assertNotPushed" | "assertNotDispatched" | "assertNotDispatchedSync", [class, rest @ ..]) if rest.len() <= 1 => {
                    let count = matching(class, rest.first(), if name == "assertNotDispatchedSync" { &["sync"] } else { &[] })?.len();
                    if count > 0 { failed(format!("{count} {} were recorded", string(class)?)) } else { Ok(Null) }
                }
                ("assertNothingPushed" | "assertNothingDispatched", []) => {
                    if caught.is_empty() { Ok(Null) } else { failed(format!("recorded {}", caught.iter().map(|(class, ..)| class.as_str()).collect::<Vec<_>>().join(", "))) }
                }
                ("assertCount", [count]) => count_of(caught.len(), count),
                ("assertChained", [Array(chain)]) if chain.iter().all(|(_, job)| matches!(job, Text(_))) && !chain.is_empty() => {
                    let chain = chain.iter().map(|(_, job)| string(job)).collect::<Result<Vec<String>>>()?;
                    let same = |(class, _, with, ..): &CaughtInPhp| *class == chain[0] && with[..] == chain[1..];
                    if caught.iter().any(same) { Ok(Null) } else { failed(format!("the chain {} was not dispatched", chain.join(", "))) }
                }
                ("pushed", [class, rest @ ..]) if rest.len() <= 1 => Ok(answers::list_of(matching(class, rest.first(), &[])?)),
                ("dispatched" | "dispatchedSync" | "dispatchedAfterResponse", [class, rest @ ..]) if rest.len() <= 1 => {
                    let how = match name {
                        "dispatched" => "queued",
                        "dispatchedSync" => "sync",
                        _ => "after",
                    };
                    Ok(answers::list_of(matching(class, rest.first(), &[how])?))
                }
                ("hasPushed" | "hasDispatched", [class]) => Ok(Bool(!matching(class, None, &[])?.is_empty())),
                ("pushed()->count" | "dispatched()->count", [class]) => Ok(Int(matching(class, None, &[])?.len() as i64)),
                ("pushedJobs", []) => Ok(listed(caught.into_iter().map(|(class, ..)| class).collect())),
                _ => Err(format!("needs PHP ({facade}::{name}() with these arguments)").into()),
            };
        }
        match facade {
            "Queue" | "Bus" => {
                // The job as the callback of an assertion reads it: its fields, as the queue keeps them.
                let caught = FAKES.with_borrow(|fakes| (if facade == "Bus" { &fakes.bus } else { &fakes.pushed }).as_ref().map(|_| fakes.caught()));
                let caught = caught.ok_or_else(|| format!("{facade}::{name}() without {facade}::fake()"))??;
                #[cfg(rust_data)]
                if matches!(args.last(), Some(Int(_))) || !matches!(name, "assertPushed" | "assertDispatched" | "assertNotPushed" | "assertNotDispatched" | "dispatched()->any") {
                    FAKES.with_borrow(|fakes| fakes.tells_the_unique(&caught, args.first()))?;
                }
                #[cfg(rust_data)]
                if let Some(answer) = recorded_jobs(facade, name, args, &caught)? {
                    return Ok(answer);
                }
                // laravel-rust's fake names the jobs it recorded, without their fields.
                if matches!(args.last(), Some(Callback(_))) {
                    return Err(format!("needs PHP ({facade}::{name}() with a callback: laravel-rust doesn't list a recorded job's fields)").into());
                }
                let (mut jobs, mut unnamed) = (Vec::new(), Vec::new());
                for caught in caught {
                    match caught {
                        Caught::Bus(job) if facade == "Bus" => jobs.push(job),
                        Caught::Queue(job) if facade == "Queue" => jobs.push(job),
                        Caught::Unnamed(job) => unnamed.push(job),
                        // PHP has it in the other fake; one that PHP runs is told when the case ends.
                        Caught::Bus(_) | Caught::Queue(_) | Caught::Loose(_) | Caught::Batch => {}
                        #[cfg(rust_data)]
                        Caught::Notice => {}
                    }
                }
                let untold = format!("needs PHP ({facade}::{name}(): laravel-rust doesn't tell the PHP class of {}, which the application dispatched)", unnamed.join(", "));
                let matching = |class: &Value| -> Result<usize> {
                    let class = string(class)?;
                    if !unnamed.is_empty() && !is_job(&class) {
                        return Err(untold.clone().into());
                    }
                    Ok(jobs.iter().filter(|job| is_class(job, &class, Kind::Job)).count())
                };
                if matches!(name, "assertNothingPushed" | "assertNothingDispatched" | "assertCount" | "pushedJobs") && !unnamed.is_empty() {
                    return Err(untold.into());
                }
                match (name, args) {
                    ("assertDispatchedSync" | "assertNotDispatchedSync", _) => {
                        return Err(format!("needs PHP ({facade}::{name}(): laravel-rust's fake doesn't record whether a job ran synchronously)").into());
                    }
                    ("assertPushed" | "assertDispatched", [class]) => {
                        if matching(class)? == 0 {
                            return failed(format!("no {} was recorded", string(class)?));
                        }
                    }
                    ("assertPushed" | "assertDispatched", [class, times @ Int(_)]) | ("assertPushedTimes" | "assertDispatchedTimes", [class, times]) => {
                        return count_of(matching(class)?, times);
                    }
                    ("assertPushedTimes" | "assertDispatchedTimes", [class]) => return count_of(matching(class)?, &Int(1)),
                    ("assertNotPushed" | "assertNotDispatched", [class]) => {
                        let count = matching(class)?;
                        if count > 0 {
                            return failed(format!("{count} {} were recorded", string(class)?));
                        }
                    }
                    ("assertNothingPushed" | "assertNothingDispatched", []) => {
                        if !jobs.is_empty() {
                            return failed(format!("recorded {}", jobs.join(", ")));
                        }
                    }
                    ("assertCount", [count]) => return count_of(jobs.len(), count),
                    ("pushed()->count" | "dispatched()->count", [class]) => return Ok(Int(matching(class)? as i64)),
                    ("dispatched()->any", [class]) => return Ok(Bool(matching(class)? > 0)),
                    ("pushedJobs", []) if facade == "Queue" => return Ok(listed(jobs)),
                    // Each one has its class only.
                    ("pushed" | "dispatched", [class]) => {
                        let count = matching(class)? as i64;
                        let class = string(class)?;
                        return Ok(Array((0..count).map(|index| (Int(index), object(&class, Vec::new()))).collect()));
                    }
                    _ => return Err(format!("needs PHP ({facade}::{name}() with these arguments)").into()),
                }
                Ok(Null)
            }
            "Mail" => {
                #[cfg(all(rust_data, php_application))]
                let emails: Vec<RecordedEmail> = caught_in_php(facade)?.into_iter().map(|(class, how, _, _, mail)| RecordedEmail { name: class, queued: how == "queued", value: mail }).collect();
                #[cfg(not(all(rust_data, php_application)))]
                let emails = FAKES.with_borrow(|fakes| fakes.mail.as_deref().map(recorded_emails));
                #[cfg(not(all(rust_data, php_application)))]
                let emails = emails.ok_or_else(|| format!("Mail::{name}() without Mail::fake()"))??;
                #[cfg(all(rust_data, not(php_application)))]
                let emails: Vec<RecordedEmail> = emails.into_iter().chain(carried("mail")?.into_iter().map(|(name, value)| RecordedEmail { name, queued: true, value })).collect();
                // The callback of the assertion, which reads the mail.
                let filter = match args {
                    [_, filter @ Callback(_)] => Some(filter),
                    _ => None,
                };
                let args = if filter.is_some() { &args[..1] } else { args };
                let of = |class: &Value, queued: Option<bool>| -> Result<usize> {
                    let class = string(class)?;
                    let mut count = 0;
                    for email in emails.iter().filter(|email| queued.is_none_or(|queued| email.queued == queued)) {
                        let mailable = &email.name;
                        let is = is_a(mailable, &class, Kind::Mailable).ok_or_else(|| format!("needs PHP (Mail::{name}(): whether {mailable} is a {class}, which their names don't tell)"))?;
                        count += usize::from(is && filter.map(|filter| invoke(filter, vec![email.value.clone()])).transpose().map_err(|error| -> Box<dyn std::error::Error> {
                            // laravel-rust lists of a mail whom it goes to: its fields are of its Rust type.
                            if error.is::<Failed>() || error.is::<ServiceException>() || error.is::<Restart>() { error } else { format!("needs PHP (Mail::{name}() with a callback: {error})").into() }
                        })?.is_none_or(|answer| answer.truthy()));
                    }
                    Ok(count)
                };
                let total = |queued: bool| emails.iter().filter(|email| email.queued == queued).count();
                match (name, args) {
                    ("assertSent" | "assertQueued", [class]) => {
                        if of(class, Some(name == "assertQueued"))? == 0 {
                            return failed(format!("no {} was {}", string(class)?, if name == "assertQueued" { "queued" } else { "sent" }));
                        }
                    }
                    ("assertSent" | "assertQueued", [class, times @ Int(_)]) => return count_of(of(class, Some(name == "assertQueued"))?, times),
                    ("assertNotSent" | "assertNotQueued", [class]) => {
                        let count = of(class, Some(name == "assertNotQueued"))?;
                        if count > 0 {
                            return failed(format!("{count} {} were recorded", string(class)?));
                        }
                    }
                    ("assertNotOutgoing", [class]) => {
                        if of(class, None)? > 0 {
                            return failed(format!("{} was recorded", string(class)?));
                        }
                    }
                    ("assertNothingSent", []) if total(false) > 0 => return failed(format!("{} were sent", total(false))),
                    ("assertNothingQueued", []) if total(true) > 0 => return failed(format!("{} were queued", total(true))),
                    ("assertNothingOutgoing", []) if !emails.is_empty() => return failed(format!("{} were recorded", emails.len())),
                    ("assertNothingSent" | "assertNothingQueued" | "assertNothingOutgoing", []) => {}
                    ("assertSentCount", [count]) => return count_of(total(false), count),
                    ("assertQueuedCount", [count]) => return count_of(total(true), count),
                    ("assertOutgoingCount", [count]) => return count_of(emails.len(), count),
                    ("sent()->count" | "queued()->count", [class]) => return Ok(Int(of(class, Some(name == "queued()->count"))? as i64)),
                    _ => return Err(format!("needs PHP (Mail::{name}() with these arguments)").into()),
                }
                Ok(Null)
            }
            "Notification" => {
                #[cfg(all(rust_data, not(php_application)))]
                if let Some(answer) = forms::notices(name, args)? {
                    return Ok(answer);
                }
                // A check that nothing was sent would pass whatever the application does.
                #[cfg(not(all(rust_data, php_application)))]
                let is_told = std::env::var_os("UNIT_NO_NOTIFICATIONS").is_none();
                #[cfg(all(rust_data, not(php_application)))]
                let is_told = is_told || carriers("notification").next().is_some();
                #[cfg(not(all(rust_data, php_application)))]
                if !is_told {
                    return Err(format!("needs PHP (Notification::{name}(): the application in Rust sends none through laravel-rust, whose fake is what a test can read)").into());
                }
                #[cfg(all(rust_data, php_application))]
                let recorded: Vec<RecordedNotification> = caught_in_php(facade)?.into_iter().map(|(class, _, _, notifiable, _)| RecordedNotification { name: class, mail: None, notifiable, value: None }).collect();
                #[cfg(not(all(rust_data, php_application)))]
                let recorded = FAKES.with_borrow(|fakes| fakes.notification.as_ref().map(recorded_notifications));
                #[cfg(not(all(rust_data, php_application)))]
                let recorded = recorded.ok_or_else(|| format!("Notification::{name}() without Notification::fake()"))??;
                #[cfg(all(rust_data, not(php_application)))]
                let recorded = {
                    let mut recorded = recorded;
                    for (name, value) in carried("notification")? {
                        let (_, properties) = plain_object(&value).ok_or("a notification")?;
                        let part = |name: &str| steps::property(&properties, name).clone();
                        let notifiable = part("notifiable()");
                        // What is no model has no key, as an address alone: it is none of the models that a test names.
                        let who = Some(match model(&notifiable) {
                            Some(found) => (found.class, key(&notifiable)?),
                            None => (String::new(), Null),
                        });
                        let locale = properties.iter().find(|(own, _)| own == "locale()").map(|(_, locale)| locale.clone());
                        let given = [value, part("channels()"), notifiable].into_iter().chain(locale).collect();
                        recorded.push(RecordedNotification { name, mail: None, notifiable: who, value: Some(given) });
                    }
                    recorded
                };
                // The callback of an assertion, which reads the notification.
                let (filter, args) = match args {
                    [rest @ .., filter @ Callback(_)] if matches!(name, "assertSentTo" | "assertNotSentTo" | "sent") => (Some(filter), rest),
                    args => (None, args),
                };
                // The models that the assertion names.
                let notifiables = |value: &Value| -> Result<Vec<Value>> {
                    let models = match value {
                        Array(items) if items.is_empty() => return Err(Box::new(Failed(format!("{facade}::{name}(): No notifiable given.")))),
                        Array(items) => items.iter().map(|(_, item)| item.clone()).collect(),
                        other => vec![other.clone()],
                    };
                    if let Some(other) = models.iter().find(|one| model(one).is_none()) {
                        return Err(format!("needs PHP (Notification::{name}() of {}, which is no model)", shown(other)).into());
                    }
                    Ok(models)
                };
                let who = |one: &Value| -> Result<String> { Ok(format!("{} {}", model(one).map(|found| short(&found.class).to_owned()).unwrap_or_default(), string(&key(one)?)?)) };
                // Whether it reached this model: by its class and its key, as in PHP, or by its mail address when that is
                // all that the fake recorded, if no other row of its table has the same.
                let reached = |sent: &RecordedNotification, one: &Value| -> Result<bool> {
                    let class = model(one).ok_or("expected a model")?.class;
                    if let Some((own, id)) = &sent.notifiable {
                        return Ok(own.trim_start_matches('\\') == class.trim_start_matches('\\') && string(id)? == string(&key(one)?)?);
                    }
                    let Some(addresses) = &sent.mail else {
                        return Err(format!("needs PHP (Notification::{name}(): {} reached a notifiable without a mail address)", short(&sent.name)).into());
                    };
                    let email = attribute(one, "email")?;
                    let address = string(&email)?;
                    if !addresses.iter().any(|own| own.eq_ignore_ascii_case(&address)) {
                        return Ok(false);
                    }
                    let own = info(&class)?;
                    let same = (text("email"), email);
                    if count_rows(own.table, &[same.clone()])? > count_rows(own.table, &[same, (text(key_name(own)?), key(one)?)])? {
                        return Err(format!("needs PHP (Notification::{name}(): several rows of {} have the mail address that {} reached)", own.table, short(&sent.name)).into());
                    }
                    Ok(true)
                };
                let of = |class: &str| -> Result<Vec<&RecordedNotification>> {
                    let sent: Vec<&RecordedNotification> = recorded.iter().filter(|sent| is_class(&sent.name, class, Kind::Notification)).collect();
                    sent.iter().try_for_each(|sent| one_class(&sent.name, Kind::Notification))?;
                    Ok(sent)
                };
                let to = |notifiable: &Value, class: &str| -> Result<usize> {
                    let mut count = 0;
                    for sent in of(class)? {
                        if !reached(sent, notifiable)? {
                            continue;
                        }
                        count += usize::from(match (filter, &sent.value) {
                            (Some(filter), Some(given)) => invoke(filter, given.to_vec())?.truthy(),
                            (Some(_), None) => return Err(format!("needs PHP (Notification::{name}() with a callback: it reads the PHP notification)").into()),
                            (None, _) => true,
                        });
                    }
                    Ok(count)
                };
                match (name, args) {
                    (_, [.., Callback(_)]) => return Err(format!("needs PHP (Notification::{name}() with a callback: it reads the PHP notification)").into()),
                    ("assertSentTo", [notifiable, class]) | ("assertSentTo", [notifiable, class, Int(_)]) => {
                        let class = string(class)?;
                        for one in notifiables(notifiable)? {
                            let count = to(&one, &class)?;
                            match args.get(2) {
                                Some(times) => count_of(count, times)?,
                                None if count == 0 => return failed(format!("no {} reached {}", short(&class), who(&one)?)),
                                None => Null,
                            };
                        }
                    }
                    ("assertSentToTimes" | "assertSentToOnce", [Array(_), ..]) => return failed("it takes one notifiable".into()),
                    ("assertSentToTimes", [notifiable, class, ..]) | ("assertSentToOnce", [notifiable, class]) if args.len() <= 3 => {
                        let class = string(class)?;
                        for one in notifiables(notifiable)? {
                            count_of(to(&one, &class)?, args.get(2).unwrap_or(&Int(1)))?;
                        }
                    }
                    ("assertNotSentTo", [notifiable, class]) => {
                        let class = string(class)?;
                        for one in notifiables(notifiable)? {
                            if to(&one, &class)? > 0 {
                                return failed(format!("{} reached {}", short(&class), who(&one)?));
                            }
                        }
                    }
                    ("assertNothingSentTo", [notifiable]) => {
                        for one in notifiables(notifiable)? {
                            for sent in &recorded {
                                if reached(sent, &one)? {
                                    return failed(format!("{} reached {}", sent.name, who(&one)?));
                                }
                            }
                        }
                    }
                    ("assertNothingSent", []) if !recorded.is_empty() => return failed(format!("{} were sent", recorded.len())),
                    ("assertNothingSent", []) => {}
                    ("assertSentTimes", [class, times]) => {
                        let class = string(class)?;
                        return count_of(of(&class)?.len(), times);
                    }
                    ("assertNotSent" | "assertNothingSentOf", [class]) => {
                        let class = string(class)?;
                        if !of(&class)?.is_empty() {
                            return failed(format!("{} was sent", short(&class)));
                        }
                    }
                    ("assertCount", [count]) => return count_of(recorded.len(), count),
                    ("sent", [notifiable, class]) => {
                        let class = string(class)?;
                        let mut values: Vec<Value> = Vec::new();
                        let mut count = 0;
                        for one in notifiables(notifiable)? {
                            count += to(&one, &class)?;
                            for sent in of(&class)? {
                                let Some(given) = &sent.value else { continue };
                                if !reached(sent, &one)? {
                                    continue;
                                }
                                if filter.map(|filter| invoke(filter, given.to_vec())).transpose()?.is_none_or(|kept| kept.truthy()) {
                                    values.push(given[0].clone());
                                }
                            }
                        }
                        if values.len() == count {
                            return Ok(answers::list_of(values));
                        }
                        return Ok(Array((0..count as i64).map(|index| (Int(index), object(&class, Vec::new()))).collect()));
                    }
                    ("sentNotifications", []) => return Ok(listed(recorded.into_iter().map(|sent| sent.name).collect())),
                    _ => return Err(format!("needs PHP (Notification::{name}() with these arguments)").into()),
                }
                Ok(Null)
            }
            _ => Err(format!("{facade}::{name}()").into()),
        }
    }

    const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn base64_encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
            for index in 0..4 {
                if index <= chunk.len() {
                    out.push(BASE64[((n >> (18 - 6 * index)) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    /// base64_decode(): it skips what isn't base64, unless it is strict.
    pub fn base64_decode(text: &[u8], strict: bool) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let (mut buffer, mut count, mut padding) = (0u32, 0usize, 0);
        for byte in text {
            if *byte == b'=' {
                padding += 1;
                continue;
            }
            let Some(value) = BASE64.iter().position(|c| c == byte) else {
                if strict && !matches!(byte, b' ' | b'\t' | b'\n' | b'\r') {
                    return None;
                }
                continue;
            };
            if strict && padding > 0 {
                return None;
            }
            buffer = (buffer << 6) | value as u32;
            count += 1;
            if count % 4 != 1 {
                out.push((buffer >> (6 - 2 * ((count + 3) % 4))) as u8);
            }
        }
        if strict && (count % 4 == 1 || (padding > 0 && (padding > 2 || (count + padding) % 4 != 0))) {
            return None;
        }
        Some(out)
    }

    /// A query string as PHP's parse_str() reads it; `a[]=1` and `a[b]=1` make arrays.
    fn parse_query(query: &str) -> Value {
        let mut out: Vec<(Value, Value)> = Vec::new();
        for pair in query.split('&').filter(|pair| !pair.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let (key, value) = (url_decode(key), text(&url_decode(value)));
            // filter[customer][id]=5, ids[]=5: an array in another, and the next number for [].
            let (name, rest) = key.split_once('[').map_or((key.as_str(), ""), |(name, rest)| (name, rest));
            let inner: Vec<&str> = if rest.is_empty() { Vec::new() } else { rest.trim_end_matches(']').split("][").collect() };
            fn place(items: &mut Vec<(Value, Value)>, key: Value, inner: &[&str], value: Value) {
                let at = items.iter().position(|(existing, _)| *existing == key).unwrap_or_else(|| {
                    items.push((key, Null));
                    items.len() - 1
                });
                let Some((next, inner)) = inner.split_first() else {
                    items[at].1 = value;
                    return;
                };
                if !matches!(items[at].1, Array(_)) {
                    items[at].1 = Array(Vec::new());
                }
                if let Array(below) = &mut items[at].1 {
                    let last = below.iter().filter_map(|(key, _)| if let Int(key) = key { Some(*key) } else { None }).max();
                    let key = if next.is_empty() { Int(last.map_or(0, |last| last.saturating_add(1))) } else { key_of(next) };
                    place(below, key, inner, value);
                }
            }
            // A variable of PHP can't have these in its name.
            let name = name.trim_start_matches(' ').replace([' ', '.'], "_");
            if name.is_empty() {
                continue;
            }
            place(&mut out, key_of(&name), &inner, value);
        }
        Array(out)
    }

    fn url_decode(value: &str) -> String {
        let bytes = value.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut at = 0;
        while at < bytes.len() {
            match bytes[at] {
                b'+' => out.push(b' '),
                b'%' if at + 2 < bytes.len() && u8::from_str_radix(std::str::from_utf8(&bytes[at + 1..at + 3]).unwrap_or(""), 16).is_ok() => {
                    out.push(u8::from_str_radix(std::str::from_utf8(&bytes[at + 1..at + 3]).unwrap_or("0"), 16).unwrap_or(b'%'));
                    at += 2;
                }
                byte => out.push(byte),
            }
            at += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// Without u, PCRE reads a letter such as é as its bytes: é+ repeats only the last one, and [é] is either.
    fn in_bytes(pattern: &str) -> String {
        let mut out = String::new();
        let mut escaping = false;
        for letter in pattern.chars() {
            if letter.is_ascii() {
                escaping = letter == '\\' && !escaping;
                out.push(letter);
                continue;
            }
            // A backslash before one of them says nothing.
            if std::mem::take(&mut escaping) {
                out.pop();
            }
            out.extend(letter.encode_utf8(&mut [0; 4]).bytes().map(|byte| format!("\\x{byte:02X}")));
        }
        out
    }

    /// A PCRE pattern, `~...~flags`, as the regex crate reads it: over bytes, where \w, \d and \s are
    /// ASCII without the flag u. What the crate would match otherwise needs PHP.
    fn pcre(pattern: &str, subject: &[u8]) -> Result<regex::bytes::Regex> {
        let delimiter = pattern.chars().next().ok_or("an empty pattern")?;
        let closing = match delimiter {
            '(' => ')',
            '{' => '}',
            '[' => ']',
            '<' => '>',
            other => other,
        };
        let end = pattern.rfind(closing).filter(|end| *end > 0).ok_or("a pattern without its closing delimiter")?;
        let (body, flags) = (&pattern[delimiter.len_utf8()..end], &pattern[end + closing.len_utf8()..]);
        let unicode = flags.contains('u');
        let body = language::line_breaks(body, unicode);
        let body = &if unicode { body } else { in_bytes(&body) };
        let mut regex = regex::bytes::RegexBuilder::new(body);
        regex.unicode(unicode);
        for flag in flags.chars() {
            match flag {
                'i' => regex.case_insensitive(true),
                'm' => regex.multi_line(true),
                's' => regex.dot_matches_new_line(true),
                'x' => regex.ignore_whitespace(true),
                'u' | 'D' => &mut regex,
                other => return Err(format!("the pattern flag {other}").into()),
            };
        }
        // PCRE's $ also matches before a last line break.
        if body.contains('$') && !flags.contains(['m', 'D']) && subject.ends_with(b"\n") {
            return Err("a pattern with $ on a text that ends in a line break".into());
        }
        if unicode && std::str::from_utf8(subject).is_err() {
            return Err("a pattern with the flag u on bytes that aren't UTF-8".into());
        }
        // Operators of the crate's character classes, which PCRE reads as characters.
        if ["&&", "--", "~~"].iter().any(|operator| body.contains(operator)) {
            return Err("a character class that only PCRE reads".into());
        }
        Ok(regex.build()?)
    }

    /// preg_match()'s groups, the whole match first, a named one also under its name. PHP leaves out
    /// the last groups that didn't match; one before them is "".
    fn preg_match(pattern: &str, subject: &[u8]) -> Result<Option<Vec<(Value, Value)>>> {
        let regex = pcre(pattern, subject)?;
        Ok(regex.captures(subject).map(|captures| {
            let last = (0..captures.len()).rev().find(|index| captures.get(*index).is_some()).unwrap_or(0);
            let mut groups = Vec::new();
            for (index, name) in regex.capture_names().enumerate().take(last + 1) {
                let group = Text(captures.get(index).map_or(Vec::new(), |group| group.as_bytes().to_vec()));
                if let Some(name) = name {
                    groups.push((text(name), group.clone()));
                }
                groups.push((Int(index as i64), group));
            }
            groups
        }))
    }

    enum Piece {
        Byte(u8),
        Group(usize),
    }

    /// preg_replace()'s replacement: $1, \1 and ${1} are groups, up to two digits, and a backslash
    /// before $ or \ leaves it as it is.
    fn replacement_pieces(replacement: &[u8]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let mut at = 0;
        let mut escaping = false;
        while at < replacement.len() {
            let byte = replacement[at];
            if matches!(byte, b'$' | b'\\') {
                if escaping {
                    pieces.pop();
                    pieces.push(Piece::Byte(byte));
                    escaping = false;
                    at += 1;
                    continue;
                }
                if let Some((group, end)) = group_reference(replacement, at) {
                    pieces.push(Piece::Group(group));
                    at = end;
                    continue;
                }
            }
            pieces.push(Piece::Byte(byte));
            escaping = byte == b'\\';
            at += 1;
        }
        pieces
    }

    /// The group that $1, \1 or ${1} names at a place, and where it ends.
    fn group_reference(replacement: &[u8], at: usize) -> Option<(usize, usize)> {
        let brace = replacement[at] == b'$' && replacement.get(at + 1) == Some(&b'{');
        let start = at + 1 + usize::from(brace);
        let digits = replacement.get(start..)?.iter().take(2).take_while(|byte| byte.is_ascii_digit()).count();
        let group = std::str::from_utf8(&replacement[start..start + digits]).ok()?.parse().ok()?;
        let end = start + digits;
        if brace && replacement.get(end) != Some(&b'}') {
            return None;
        }
        Some((group, end + usize::from(brace)))
    }

    fn preg_replace(pattern: &str, replacement: &[u8], subject: &[u8]) -> Result<Vec<u8>> {
        preg_replace_first(pattern, replacement, subject, 0)
    }

    /// Only the first `limit` matches, or all of them with 0.
    fn preg_replace_first(pattern: &str, replacement: &[u8], subject: &[u8], limit: usize) -> Result<Vec<u8>> {
        let regex = pcre(pattern, subject)?;
        // PCRE also takes an empty match right after another one, and tries a longer one where it
        // found an empty one. Neither shows when the matches are only removed.
        let alternatives = ["|", "*?", "+?", "??", "}?"].iter().any(|operator| pattern.contains(operator));
        if !replacement.is_empty() || alternatives {
            for found in regex.find_iter(subject) {
                if found.is_empty() || regex.find_at(subject, found.end()).is_some_and(|next| next.is_empty() && next.start() == found.end()) {
                    return Err("preg_replace() of a pattern that matches an empty text".into());
                }
            }
        }
        let pieces = replacement_pieces(replacement);
        Ok(regex
            .replacen(subject, limit, |captures: &regex::bytes::Captures| {
                let mut out = Vec::new();
                for piece in &pieces {
                    match piece {
                        Piece::Byte(byte) => out.push(*byte),
                        Piece::Group(group) => out.extend_from_slice(captures.get(*group).map_or(&b""[..], |group| group.as_bytes())),
                    }
                }
                out
            })
            .into_owned())
    }

    /// The parts of a URL as PHP's parse_url() splits it (php_url_parse_ex2): scheme, host, port,
    /// user, pass, path, query and fragment. None when PHP answers false.
    fn parse_url(url: &[u8]) -> Option<[Option<Value>; 8]> {
        const SCHEME: usize = 0;
        const HOST: usize = 1;
        const PORT: usize = 2;
        const USER: usize = 3;
        const PASS: usize = 4;
        const PATH: usize = 5;
        const QUERY: usize = 6;
        const FRAGMENT: usize = 7;
        // Where the text goes on: at the host, at the path, or at a port after the first colon.
        enum Next {
            Host(usize),
            Path(usize),
            Port(usize),
        }
        // PHP writes control characters as _.
        let part = |bytes: &[u8]| Some(Text(bytes.iter().map(|byte| if byte.is_ascii_control() { b'_' } else { *byte }).collect()));
        // strtol(): the digits before the first other byte, after whitespace and a sign.
        let port_of = |port: &[u8]| {
            let port = port.trim_ascii_start();
            let digits = port.strip_prefix(b"+").unwrap_or(port);
            let digits = &digits[..digits.iter().take_while(|byte| byte.is_ascii_digit()).count()];
            std::str::from_utf8(digits).ok()?.parse::<i64>().ok().filter(|port| *port <= 65535)
        };
        let count_digits = |from: usize, most: usize| url[from..].iter().take(most).take_while(|byte| byte.is_ascii_digit()).count();
        let mut parts: [Option<Value>; 8] = Default::default();
        let relative = url.starts_with(b"//");
        let next = match url.iter().position(|byte| *byte == b':') {
            Some(0) => Next::Port(0),
            Some(colon) if !url[..colon].iter().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-')) => {
                let query = url.iter().position(|byte| matches!(byte, b'?' | b'#')).unwrap_or(url.len());
                if colon + 1 < url.len() && colon < query {
                    Next::Port(colon)
                } else if relative {
                    Next::Host(2)
                } else {
                    Next::Path(0)
                }
            }
            Some(colon) if colon + 1 == url.len() => {
                parts[SCHEME] = part(&url[..colon]);
                return Some(parts);
            }
            Some(colon) if url[colon + 1] != b'/' => {
                // a.com:80 has a port; mailto:a@b.com, a scheme.
                let end = colon + 1 + count_digits(colon + 1, 6);
                if end - colon < 7 && url.get(end).is_none_or(|byte| *byte == b'/') {
                    Next::Port(colon)
                } else {
                    parts[SCHEME] = part(&url[..colon]);
                    Next::Path(colon + 1)
                }
            }
            Some(colon) => {
                parts[SCHEME] = part(&url[..colon]);
                if url.get(colon + 2) != Some(&b'/') {
                    Next::Path(colon + 1)
                } else if url[..colon].eq_ignore_ascii_case(b"file") && url.get(colon + 3) == Some(&b'/') {
                    // file:///c:/file.txt
                    Next::Path(if url.get(colon + 5) == Some(&b':') { colon + 4 } else { colon + 3 })
                } else {
                    Next::Host(colon + 3)
                }
            }
            None if relative => Next::Host(2),
            None => Next::Path(0),
        };
        let next = match next {
            Next::Port(colon) => {
                let digits = count_digits(colon + 1, 6);
                let end = colon + 1 + digits;
                if (1..6).contains(&digits) && url.get(end).is_none_or(|byte| *byte == b'/') {
                    parts[PORT] = Some(Int(port_of(&url[colon + 1..end])?));
                    Next::Host(if relative { 2 } else { 0 })
                } else if digits == 0 && end == url.len() {
                    return None;
                } else if relative {
                    Next::Host(2)
                } else {
                    Next::Path(0)
                }
            }
            other => other,
        };
        let path = match next {
            Next::Path(at) => at,
            Next::Port(at) | Next::Host(at) => {
                let end = url[at..].iter().position(|byte| matches!(byte, b'/' | b'?' | b'#')).map_or(url.len(), |found| at + found);
                let mut host = &url[at..end];
                if let Some(login) = host.iter().rposition(|byte| *byte == b'@') {
                    match host[..login].iter().position(|byte| *byte == b':') {
                        Some(colon) => {
                            parts[USER] = part(&host[..colon]);
                            parts[PASS] = part(&host[colon + 1..login]);
                        }
                        None => parts[USER] = part(&host[..login]),
                    }
                    host = &host[login + 1..];
                }
                // The colons of an IPv6 address, [::1], start no port.
                let ipv6 = host.starts_with(b"[") && host.ends_with(b"]");
                if let Some(colon) = host.iter().rposition(|byte| *byte == b':').filter(|_| !ipv6) {
                    let port = &host[colon + 1..];
                    if parts[PORT].is_none() && !port.is_empty() {
                        if port.len() > 5 {
                            return None;
                        }
                        parts[PORT] = Some(Int(port_of(port)?));
                    }
                    host = &host[..colon];
                }
                if host.is_empty() {
                    return None;
                }
                parts[HOST] = part(host);
                if end == url.len() {
                    return Some(parts);
                }
                end
            }
        };
        let mut rest = &url[path..];
        for (index, mark) in [(FRAGMENT, b'#'), (QUERY, b'?')] {
            if let Some(at) = rest.iter().position(|byte| *byte == mark) {
                parts[index] = part(&rest[at + 1..]);
                rest = &rest[..at];
            }
        }
        if !rest.is_empty() || path == url.len() {
            parts[PATH] = part(rest);
        }
        Some(parts)
    }

    // Some months or years later. PHP keeps the day: a month after January 31 is March 3, or 2 in a leap year.
    fn on_the_calendar(start: laravel::time::Timestamp, span: laravel::time::Span) -> Result<laravel::time::Timestamp> {
        use laravel::time::ToSpan;
        let start = clock(start);
        let days = (i64::from(start.day()) - 1).days();
        Ok(start.checked_sub(days)?.checked_add(span)?.checked_add(days)?.timestamp())
    }

    // A date as the steps keep it: text in UTC, "Y-m-d H:i:s".
    fn time_method(time: &str, name: &str, args: &[Value]) -> Result<Value> {
        // PHP reads the name of a method in any case, and this one is written in both ways.
        let name = if name.eq_ignore_ascii_case("toISOString") { "toISOString" } else { name };
        let parsed = parse_time(time)?;
        if let (Some(unit), Some(Int(amount))) = (name.strip_prefix("add").or_else(|| name.strip_prefix("sub")), args.first()) {
            language::within_the_years(unit, *amount)?;
        }
        if let Some(value) = language::of_time(parsed, name, args)? {
            return Ok(value);
        }
        match (name, args) {
            ("getTimestamp", []) => return Ok(Int(whole_second(parsed))),
            // In the timezone that it has.
            ("setTimestamp", [Int(seconds)]) if !told_with_offset(time.as_bytes()) => return Ok(text(&format_time(laravel::time::Timestamp::from_second(*seconds)?))),
            ("toIso8601ZuluString", [precision @ ..]) => {
                let digits = match precision {
                    [] => 0,
                    [Text(unit)] => match unit.as_slice() {
                        b"second" | b"seconds" => 0,
                        b"millisecond" | b"milliseconds" => 3,
                        b"microsecond" | b"microseconds" => 6,
                        _ => return Err("needs PHP (toIso8601ZuluString() with that precision)".into()),
                    },
                    _ => return Err("needs PHP (toIso8601ZuluString() with that precision)".into()),
                };
                let format = match digits { 0 => "%Y-%m-%dT%H:%M:%SZ", 3 => "%Y-%m-%dT%H:%M:%S%.3fZ", _ => "%Y-%m-%dT%H:%M:%S%.6fZ" };
                return Ok(text(&parsed.strftime(format).to_string()));
            }
            ("toIso8601String", []) => return Ok(text(&clock(parsed).strftime("%Y-%m-%dT%H:%M:%S%:z").to_string())),
            ("toDateTimeString", []) => return Ok(text(&format_time(parsed))),
            ("toDateString", []) => return Ok(text(&format_time(parsed)[..10])),
            ("copy" | "clone" | "toImmutable" | "toMutable", []) => return Ok(text(&format_time(parsed))),
            ("startOfDay", []) => return Ok(text(&format!("{} 00:00:00", &format_time(parsed)[..10]))),
            // The steps keep seconds: a second starts where it is.
            ("startOfSecond", []) => return Ok(text(&format_time(parsed))),
            ("startOfMinute", []) => return Ok(text(&format!("{}:00", &format_time(parsed)[..16]))),
            ("startOfHour", []) => return Ok(text(&format!("{}:00:00", &format_time(parsed)[..13]))),
            ("endOfDay", []) => return Ok(text(&format!("{} 23:59:59", &format_time(parsed)[..10]))),
            ("setTime", [_, _, _, Int(micros @ 1..=999_999)]) => {
                let whole = string(&time_method(time, name, &args[..3])?)?;
                return Ok(text(&format!("{whole}.{micros:06}")));
            }
            ("setTime", [hour, minute, rest @ ..]) if matches!(rest, [] | [_] | [_, Int(0)]) => {
                let second = rest.first().map_or(Ok(0), int_of)?;
                let (hour, minute) = (int_of(hour)?, int_of(minute)?);
                if (0..24).contains(&hour) && (0..60).contains(&minute) && (0..60).contains(&second) {
                    return Ok(text(&format!("{} {hour:02}:{minute:02}:{second:02}", &format_time(parsed)[..10])));
                }
                // An hour past the last one runs into the next day, on the clock.
                let day = local_time(&format_time(parsed)[..10]).ok_or("a date")?;
                let seconds = hour.checked_mul(3600).and_then(|all| all.checked_add(minute.checked_mul(60)?)?.checked_add(second)).ok_or("->setTime() that far")?;
                return Ok(text(&day.checked_add(laravel::time::SignedDuration::from_secs(seconds))?.strftime("%Y-%m-%d %H:%M:%S").to_string()));
            }
            ("equalTo" | "eq" | "is" | "notEqualTo" | "ne" | "greaterThan" | "gt" | "isAfter" | "greaterThanOrEqualTo" | "gte" | "lessThan" | "lt" | "isBefore" | "lessThanOrEqualTo" | "lte", [other]) => {
                let other = parse_time(&string(other)?)?;
                return Ok(Bool(match name {
                    "equalTo" | "eq" | "is" => parsed == other,
                    "notEqualTo" | "ne" => parsed != other,
                    "greaterThan" | "gt" | "isAfter" => parsed > other,
                    "greaterThanOrEqualTo" | "gte" => parsed >= other,
                    "lessThan" | "lt" | "isBefore" => parsed < other,
                    _ => parsed <= other,
                }));
            }
            ("isToday", []) => return Ok(Bool(format_time(parsed)[..10] == now()[..10])),
            ("isPast", []) => return Ok(Bool(parsed < laravel::now().timestamp())),
            ("isFuture", []) => return Ok(Bool(parsed > laravel::now().timestamp())),
            _ => {}
        }
        if let Some(value) = call_in_php("Date", name, std::iter::once(text(time)).chain(args.iter().cloned()).collect())? {
            return Ok(value);
        }
        let amount = match args.first() {
            Some(Int(n)) => *n,
            None => 1,
            Some(other) => return Err(format!("->{name}({})", shown(other)).into()),
        };
        let (unit, amount) = match (name.strip_prefix("add"), name.strip_prefix("sub")) {
            (Some(unit), _) => (unit, amount),
            (_, Some(unit)) => (unit, -amount),
            _ => return Err(format!("->{name}() of a date").into()),
        };
        use laravel::time::ToSpan;
        let seconds = match unit.trim_end_matches('s') {
            // Months and years count on the calendar, in UTC.
            "Month" => return Ok(text(&format_time(on_the_calendar(parsed, amount.months())?))),
            "Year" => return Ok(text(&format_time(on_the_calendar(parsed, amount.years())?))),
            // A day later is the same time of the next day, also when the clocks change.
            #[cfg(rust_data)]
            "Day" => return Ok(text(&format_time(clock(parsed).checked_add(amount.days())?.timestamp()))),
            #[cfg(rust_data)]
            "Week" => return Ok(text(&format_time(clock(parsed).checked_add((amount * 7).days())?.timestamp()))),
            "Second" => 1,
            "Minute" => 60,
            "Hour" => 3600,
            #[cfg(not(rust_data))]
            "Day" => 86_400,
            #[cfg(not(rust_data))]
            "Week" => 7 * 86_400,
            _ => return Err(format!("->{name}() of a date").into()),
        };
        let moved = parsed.checked_add(laravel::time::SignedDuration::from_secs(amount * seconds))?;
        Ok(text(&format_time(moved)))
    }

    /// The second that a time is in, also before 1970.
    fn whole_second(time: laravel::time::Timestamp) -> i64 {
        time.as_microsecond().div_euclid(1_000_000)
    }

    fn time_property(time: &str, name: &str) -> Result<Value> {
        let parsed = parse_time(time)?;
        if told_with_offset(time.as_bytes()) && name != "timestamp" {
            return language::elsewhere(time, name, &[]);
        }
        Ok(match name {
            "timestamp" => Int(whole_second(parsed)),
            "timezoneName" | "tzName" => text(zone().iana_name().ok_or("a timezone without a name")?),
            _ => match language::part_of_time(parsed, name) {
                Some(part) => part,
                None => call_in_php("Date", name, vec![text(time)])?.ok_or_else(|| format!("->{name} of a date"))?,
            },
        })
    }

    /// What a method without arguments of an enum answers for a case, as the application in PHP said when its
    /// factories were read. The evaluator has a case as its value: two enums that answer apart need PHP, unless the
    /// expression says which one it is.
    fn enum_method(case: &Value, name: &str, class: Option<&str>) -> Result<Option<Value>> {
        let mut found: Option<Value> = None;
        let of = |name: &str| crate::factories::ENUM_METHODS.iter().filter(|(owner, method, _)| *method == name && class.is_none_or(|class| *owner == class)).collect::<Vec<_>>();
        let mut methods = of(name);
        methods.extend(of(&format!("{name}@{}", current_locale())));
        for (_, _, answers) in methods {
            for (_, answer) in answers.iter().filter(|(value, _)| parse_json(value.as_bytes()).as_ref() == Some(case)) {
                let answer = parse_json(answer.as_bytes()).ok_or("the answer of an enum")?;
                if found.as_ref().is_some_and(|other| *other != answer) {
                    return Err(format!("needs PHP (->{name}() of two enums that have the case {})", shown(case)).into());
                }
                found = Some(answer);
            }
        }
        Ok(found)
    }

    /// The enum that an expression names, or that what it read has.
    fn enum_named(source: &Expr, case: &Value) -> Option<String> {
        match source {
            Expr::Constant(class, _) => {
                let class = class.trim_start_matches('\\');
                crate::factories::ENUMS.iter().find(|(owner, ..)| *owner == class || imports(owner, class)).map(|(owner, ..)| (*owner).to_owned())
            }
            Expr::Static(class, from, _) if matches!(from.as_str(), "from" | "tryFrom") => {
                let class = class.trim_start_matches('\\');
                crate::factories::ENUMS.iter().find(|(owner, ..)| *owner == class || imports(owner, class)).map(|(owner, ..)| (*owner).to_owned())
            }
            #[cfg(rust_data)]
            Expr::Property(..) => data::objects::last_enum(),
            #[cfg(rust_data)]
            _ => data::objects::enum_of(source, case),
            #[cfg(not(rust_data))]
            _ => None,
        }
    }

    /// The last request and its status, for a helper that tells what it did: `GET /api/invoices/7/pdf -> 200`.
    #[cfg(rust_data)]
    pub fn request_made() -> String {
        STATE.with_borrow(|state| state.last_request.clone())
    }

    /// The body of the last answer, for a helper that reads what the test got.
    #[cfg(rust_data)]
    pub fn body_made() -> Option<Vec<u8>> {
        let last = STATE.with_borrow(|state| state.responses);
        RESPONSES.with_borrow(|all| all.get(&last)?.body.clone())
    }

    /// The language of the last request as the application leaves it.
    fn current_locale() -> String {
        #[cfg(rust_data)]
        return STATE.with_borrow(|state| state.locale.clone()).or_else(crate::browser_data::locale).unwrap_or_else(|| LINES["locale"].as_str().unwrap_or("en").to_owned());
        #[cfg(not(rust_data))]
        "en".to_owned()
    }

    #[cfg(rust_data)]
    static LINES: std::sync::LazyLock<serde_json::Value> = std::sync::LazyLock::new(|| serde_json::from_str(crate::app_facts::LINES).unwrap_or_default());

    /// Str::is(): `*` is any text.
    #[cfg(rust_data)]
    fn like_star(pattern: &str, text: &str) -> bool {
        match pattern.split_once('*') {
            None => pattern == text,
            Some((start, rest)) => text.strip_prefix(start).is_some_and(|text| (0..=text.len()).filter(|at| text.is_char_boundary(*at)).any(|at| like_star(rest, &text[at..]))),
        }
    }

    /// The request of an event `RequestHandled`, for the listener of a test.
    #[cfg(rust_data)]
    fn handled_method(request: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
        let part = |name: &str| steps::property(request, name).clone();
        let path = string(&part("path"))?;
        let scheme = if part("scheme") == Null { "http".to_owned() } else { string(&part("scheme"))? };
        // One that the test made has it in its headers.
        let asks_host = matches!(name, "fullUrl" | "getHost" | "host" | "getPort" | "getHttpHost" | "httpHost" | "getSchemeAndHttpHost" | "root" | "url");
        let host = if asks_host && part("server headers") != Null { text(&forms::http_host(request)?) } else { part("host") };
        Ok(match (name, args) {
            ("method", []) => part("method"),
            ("isMethodSafe", []) => Bool(matches!(string(&part("method"))?.to_ascii_uppercase().as_str(), "GET" | "HEAD" | "OPTIONS" | "TRACE")),
            ("isMethod", [method]) => Bool(string(&part("method"))?.eq_ignore_ascii_case(&string(method)?)),
            ("path", []) => text(&path),
            ("is", patterns) => {
                let patterns: Vec<Value> = patterns.iter().flat_map(|pattern| if let Array(items) = pattern { items.iter().map(|(_, item)| item.clone()).collect() } else { vec![pattern.clone()] }).collect();
                let mut found = false;
                for pattern in &patterns {
                    found = found || like_star(&string(pattern)?, &path);
                }
                Bool(found)
            }
            ("query", []) => part("query"),
            // Symfony sorts what it writes back.
            ("getQueryString" | "fullUrl", []) => {
                let mut query = array_items(part("query"));
                query.sort_by_key(|(name, _)| string(name).unwrap_or_default());
                let query = if query.is_empty() { Null } else { php("http_build_query($query, '', '&', PHP_QUERY_RFC3986)\0query", vec![Array(query)])? };
                if name == "getQueryString" { query } else {
                    let url = format!("{scheme}://{}/{path}", string(&host)?);
                    let url = url.trim_end_matches('/');
                    text(&if query == Null { url.to_owned() } else { format!("{url}{}?{}", if path.is_empty() { "/" } else { "" }, string(&query)?) })
                }
            }
            ("query", [key, rest @ ..]) if rest.len() <= 1 => {
                let found = part("query").plain_entry(&key_of(&string(key)?)).cloned().unwrap_or(Null);
                if found == Null { rest.first().cloned().unwrap_or(Null) } else { found }
            }
            // That of Symfony: the whole key, and a null that is there stays.
            ("get", [key, rest @ ..]) if rest.len() <= 1 => {
                part("query").plain_entry(&key_of(&string(key)?)).cloned().unwrap_or_else(|| rest.first().cloned().unwrap_or(Null))
            }
            ("string" | "str" | "input", [key, rest @ ..]) if rest.len() <= 1 => {
                let found = found_at(&part("query"), &string(key)?).unwrap_or_else(|| rest.first().cloned().unwrap_or(Null));
                if found == Null && matches!(name, "string" | "str") { text("") } else { found }
            }
            ("integer", [key]) => Int(string(&descend(&part("query"), &string(key)?)).unwrap_or_default().parse().unwrap_or(0)),
            // Arr::has(), which knows no `*`.
            ("has", [key]) => Bool(super::entry(&part("query"), &string(key)?).is_some()),
            ("filled", [key]) => Bool(match descend(&part("query"), &string(key)?) {
                Null => false,
                Bool(_) | Array(_) => true,
                value => !string(&value)?.trim_matches([' ', '\t', '\n', '\r', '\0', '\u{b}']).is_empty(),
            }),
            ("getHost" | "host", []) if host != Null => text(string(&host)?.split(':').next().unwrap_or_default()),
            ("getPort", []) if host != Null => Int(string(&host)?.split_once(':').and_then(|(_, port)| port.parse().ok()).unwrap_or(if scheme == "https" { 443 } else { 80 })),
            ("getHttpHost" | "httpHost", []) if host != Null => host,
            ("getSchemeAndHttpHost" | "root", []) if host != Null => text(&format!("{scheme}://{}", string(&host)?)),
            ("url", []) if host != Null => text(format!("{scheme}://{}/{path}", string(&host)?).trim_end_matches('/')),
            _ => return Err(format!("needs PHP (->{name}() of a request that the application had)").into()),
        })
    }

    const URI: &str = "Illuminate\\Support\\Uri";

    fn uri_method(properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
        let address = string(properties.first().map_or(&Null, |(_, address)| address))?;
        let (scheme, rest) = address.split_once("://").ok_or("needs PHP (a Uri without its origin)")?;
        let (authority, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
        let (host, port) = authority.split_once(':').map_or((authority, None), |(host, port)| (host, Some(port)));
        let made = |scheme: &str, host: &str, port: Option<&str>, path: &str| {
            let port = port.map(|port| format!(":{port}")).unwrap_or_default();
            object(URI, vec![("address".into(), text(&format!("{scheme}://{host}{port}{path}")))])
        };
        Ok(match (name, args) {
            ("withHost", [host]) => made(scheme, &string(host)?, port, path),
            ("withPort", [port]) => made(scheme, host, Some(&string(port)?), path),
            ("withScheme", [scheme]) => made(&string(scheme)?, host, port, path),
            ("withPath", [new]) => made(scheme, host, port, &format!("/{}{}", string(new)?.trim_start_matches('/'), path.find(['?', '#']).map_or("", |at| &path[at..]))),
            ("host" | "getHost", []) => text(host),
            ("port", []) => port.map_or(Null, |port| Int(port.parse().unwrap_or(0))),
            ("scheme" | "getScheme", []) => text(scheme),
            ("value" | "toString" | "__toString", []) => text(&address),
            _ => return Err(format!("needs PHP (->{name}() of a Uri)").into()),
        })
    }

    /// The items of a foreach: those of an array, or the ones that an Iterator of the application gives one at a time,
    /// by the helpers `Class->valid`, `Class->current` and `Class->next` of the project.
    pub enum Walk {
        Listed(std::vec::IntoIter<(Value, Value)>),
        Asked { iterator: Value, class: String, place: i64 },
    }

    impl Walk {
        fn over(items: Value) -> Result<Self> {
            if let Some(items) = generators::walked(&items)? {
                return Ok(Self::Listed(items.into_iter()));
            }
            match items {
                Array(items) => Ok(Self::Listed(items.into_iter())),
                other => Self::of_iterator(&other).ok_or_else(|| format!("foreach over {}", shown(&other)).into()),
            }
        }

        pub fn of_iterator(object: &Value) -> Option<Self> {
            let (class, _) = plain_object(object)?;
            let class = short(&class).to_owned();
            let is_iterator = ["valid", "current", "next"].iter().all(|name| helper(&format!("{class}->{name}")).is_some());
            is_iterator.then(|| Self::Asked { iterator: object.clone(), class, place: -1 })
        }

        pub fn next(&mut self) -> Result<Option<(Value, Value)>> {
            let (iterator, class, place) = match self {
                Self::Listed(items) => return Ok(items.next()),
                Self::Asked { iterator, class, place } => (iterator, class, place),
            };
            let ask = |name: &str| helper(&format!("{class}->{name}")).ok_or("an Iterator")?(vec![iterator.clone()]);
            // PHP moves on once the body ends, and not before.
            if *place >= 0 {
                ask("next")?;
            }
            *place += 1;
            Ok(if ask("valid")? == Bool(true) { Some((Int(*place), ask("current")?)) } else { None })
        }
    }

    /// What the helper of a method gets: the object that it is of, and its arguments.
    fn with_target(target: &Value, args: Vec<Value>) -> Vec<Value> {
        std::iter::once(target.clone()).chain(args).collect()
    }

    /// The method of this name, for a caller that read the name as the case ran.
    pub fn call_method(target: &Value, name: &str, args: Vec<Value>) -> Result<Value> {
        method(target, &Expr::Literal(target.clone()), name, args)
    }

    fn method(target: &Value, source: &Expr, name: &str, args: Vec<Value>) -> Result<Value> {
        #[cfg(rust_data)]
        bindings::method(target, name, &args)?;
        // Str::uuid()->toString(), a Stringable.
        if args.is_empty() && matches!(name, "toString" | "value") && matches!(target, Text(_)) && matches!(source, Expr::Method(_, from, ..) if matches!(from.as_str(), "string" | "str"))
            || args.is_empty() && name == "toString" && matches!(target, Text(value) if value.len() == 36 && value.iter().filter(|byte| **byte == b'-').count() == 4) {
            return Ok(target.clone());
        }
        if matches!(target, Text(_) | Int(_)) {
            let class = enum_named(source, target);
            if args.is_empty() {
                if let Some(answer) = enum_method(target, name, class.as_deref())? {
                    return Ok(answer);
                }
            }
            if let Some(helper) = class.as_deref().and_then(|class| helper(&format!("{}->{name}", short(class)))) {
                return helper([vec![target.clone()], args].concat());
            }
            #[cfg(rust_data)]
            if let Some(answer) = data::enum_written(target, name, class.as_deref(), &args)? {
                return Ok(answer);
            }
            // The case is its value here, a text that would take the methods of a date or of a Stringable.
            if let (Expr::Constant(..), Some(class)) = (source, class) {
                return Err(format!("needs PHP ({}->{name}() of a case: a helper `{}->{name}` says it)", short(&class), short(&class)).into());
            }
        }
        if let Some((_, properties)) = plain_object(target).filter(|(class, _)| class == URI) {
            return uri_method(&properties, name, &args);
        }
        if let Some(value) = spreadsheets::method(target, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = workbooks::method(target, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = validators::method(target, name, &args)? {
            return Ok(value);
        }
        #[cfg(all(rust_data, not(php_application)))]
        if let Some(value) = guzzle::method(target, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = pdfs::method(target, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = images::method(target, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = word::method(target, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = xml::method(target, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = language::expectation_method(target, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = language::method(target, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = language::date_method(target, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = language::reflected(target, name, &args)? {
            return Ok(value);
        }
        #[cfg(all(rust_data, not(php_application)))]
        if let Some(value) = processes::method(target, name, &args)? {
            return Ok(value);
        }
        #[cfg(all(rust_data, not(php_application)))]
        if let Some(value) = connections::method(target, name, &args)? {
            return Ok(value);
        }
        if let Some(value) = doubles::method(target, name, &args)? {
            return Ok(value);
        }
        // What the project has for one of its services comes first.
        if helper(&format!("TestCase::{name}")).is_none() {
            if let Some(value) = doubles::bound(target, name, &args)? {
                return Ok(value);
            }
        }
        if let Some(value) = laravel_data::method(target, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if *target == Object(u64::MAX) && name == "seed" && !data::case_has(name) {
            seeders::seed(&args)?;
            return Ok(target.clone());
        }
        #[cfg(rust_data)]
        if let Some(value) = mailer::method(target, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = facades::method(target, name, &args)?.map_or_else(|| forms::method(target, name, &args), |value| Ok(Some(value)))? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some((class, properties)) = plain_object(target) {
            // One that the test made with Request::create() has no path of its own: steps::method_of has it.
            if class == HANDLED && properties.iter().any(|(name, _)| name == "path") {
                if let Some(value) = forms::request_method(target, &properties, name, &args)? {
                    return Ok(value);
                }
                return handled_method(&properties, name, &args);
            }
            if let Some(value) = logs::method(&class, &properties, name, &args)? {
                return Ok(value);
            }
            if class == QUEUE_FAKE || class == BUS_FAKE {
                return fake_call(if class == BUS_FAKE { "Bus" } else { "Queue" }, name, &args);
            }
            if class == facades::EVENT_FAKE {
                return static_call("Event", name, args);
            }
            // A helper may give the routes of the application, which are of the same class.
            if class == routes::ROUTE && properties.first().is_some_and(|(name, _)| name == "index") {
                return routes::method(target, &properties, name, &args);
            }
            if class == routes::FACTORY {
                return routes::response(name, &args);
            }
            if let Some(value) = steps::method_of(target, &class, &properties, name, &args)? {
                return Ok(value);
            }
        }
        #[cfg(rust_data)]
        if let Some(helper) = model(target).and_then(|found| helper(&format!("{}->{name}", short(&found.class)))) {
            let relation = args.is_empty();
            let mut found = helper(with_target(target, args))?;
            // $customer->products() of the project's own: its query, which attach() and sync() ask whose it is.
            if relation && found.plain_entry(&text("__query")).is_some() {
                found = as_object(data::through_pivot(target, name, found)?);
                STATE.with_borrow_mut(|state| state.relations.push((found.clone(), target.clone(), name.to_owned())));
            }
            return Ok(found);
        }
        #[cfg(rust_data)]
        if matches!(name, "attach" | "detach" | "sync" | "syncWithoutDetaching" | "updateExistingPivot") {
            if let Some((_, parent, relation)) = STATE.with_borrow(|state| state.relations.iter().find(|(query, ..)| query == target).cloned()) {
                if name != "attach" && data::asks_pivot(target)? {
                    return Err(format!("needs PHP (->{name}() of a relation after ->wherePivot())").into());
                }
                return pivot(&parent, &relation, name, &args);
            }
        }
        #[cfg(rust_data)]
        if let Some(value) = tenancy::method(target, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = packages::method(target, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = media::method(target, name, &args)? {
            return Ok(value);
        }
        #[cfg(rust_data)]
        if let Some(value) = data::method(target, name, &args)? {
            return Ok(value);
        }
        // $this->...: the test case.
        if *target == Object(u64::MAX) {
            return Ok(match (name, args.as_slice()) {
                ("actingAs" | "be", [user, rest @ ..]) => {
                    acting_as(user.clone(), list!["*"], rest.first().unwrap_or(&Null))?;
                    Object(u64::MAX)
                }
                // Nobody is signed in: the requests after it carry no token.
                ("actingAsGuest", [] | [Null]) => {
                    STATE.with_borrow_mut(|state| {
                        state.actor = None;
                        leave_token(state);
                    });
                    Object(u64::MAX)
                }
                ("travelTo", [time]) => {
                    app()?.travel_to(parse_time(&string(time)?)?);
                    Null
                }
                // The clock goes back when the function ends, and not when it throws.
                ("travelTo", [time, function @ Callback(_)]) => {
                    app()?.travel_to(parse_time(&string(time)?)?);
                    let answer = invoke(function, vec![time.clone()])?;
                    method(target, source, "travelBack", Vec::new())?;
                    answer
                }
                // The application in Rust has its own middleware: this holds while it refuses no request for it.
                #[cfg(rust_data)]
                ("withoutMiddleware", [Text(class)]) if short(&String::from_utf8_lossy(class)) == "ThrottleRequests" => {
                    STATE.with_borrow_mut(|state| state.unthrottled = true);
                    Object(u64::MAX)
                }
                // Only the limits are ever without theirs. What the application counted before, PHP didn't.
                #[cfg(rust_data)]
                ("withMiddleware", [] | [Null | Text(_) | Array(_)]) => {
                    let classes = match args.first() {
                        Some(Array(classes)) => classes.iter().map(|(_, class)| string(class)).collect::<Result<Vec<_>>>()?,
                        Some(Text(class)) => vec![String::from_utf8_lossy(class).into_owned()],
                        _ => Vec::new(),
                    };
                    if classes.iter().any(|class| short(class) == "ThrottleRequests") {
                        STATE.with_borrow_mut(|state| {
                            if state.unthrottled && !state.last_request.is_empty() {
                                return Err("needs PHP ($this->withMiddleware(ThrottleRequests::class) after a request without it)");
                            }
                            state.unthrottled = false;
                            Ok(())
                        })?;
                    }
                    Object(u64::MAX)
                }
                ("withHeaders", [Array(values)]) => {
                    for (header, value) in values {
                        default_header(header.clone(), value.clone());
                    }
                    Object(u64::MAX)
                }
                ("flushHeaders", []) => {
                    STATE.with_borrow_mut(|state| state.headers.clear());
                    Object(u64::MAX)
                }
                #[cfg(rust_data)]
                ("refreshApplication", []) => environment::refresh()?,
                ("withoutExceptionHandling", []) | ("withExceptionHandling", []) => {
                    STATE.with_borrow_mut(|state| state.unhandled = name == "withoutExceptionHandling");
                    Object(u64::MAX)
                }
                ("withHeader", [header, value]) => {
                    default_header(header.clone(), value.clone());
                    Object(u64::MAX)
                }
                // PHP takes out the name as it is written.
                ("withoutHeader", [header]) => {
                    STATE.with_borrow_mut(|state| state.headers.retain(|(name, _)| name != header));
                    Object(u64::MAX)
                }
                ("withoutHeaders", [Array(names)]) => {
                    STATE.with_borrow_mut(|state| state.headers.retain(|(name, _)| !names.iter().any(|(_, header)| name == header)));
                    Object(u64::MAX)
                }
                ("withoutToken", []) => {
                    STATE.with_borrow_mut(|state| state.headers.retain(|(name, _)| *name != text("Authorization")));
                    Object(u64::MAX)
                }
                ("withToken", [token, rest @ ..]) if rest.len() <= 1 => {
                    let kind = rest.first().map(string).transpose()?.unwrap_or_else(|| "Bearer".into());
                    default_header(text("Authorization"), text(&format!("{kind} {}", string(token).unwrap_or_default())));
                    Object(u64::MAX)
                }
                // $this->json($method, $uri, $data, $headers): a JSON request of any method.
                ("json", [method, uri, rest @ ..]) if rest.len() <= 2 => {
                    let method = string(method)?.to_ascii_uppercase();
                    let body = rest.first().cloned().unwrap_or(list![]);
                    let headers = rest.get(1).cloned().unwrap_or(list![]);
                    request(vec![text(&method), uri.clone(), text("json"), body, headers, Null, Null])?
                }
                // The name of the test, for what a run says of it.
                ("name", []) => text(CASE.get()),
                ("withoutMockingConsoleOutput", []) => {
                    STATE.with_borrow_mut(|state| state.runs_commands = true);
                    target.clone()
                }
                #[cfg(rust_data)]
                ("expectsDatabaseQueryCount", [Int(count)] | [Int(count), Null]) => {
                    steps::expect_queries(*count)?;
                    target.clone()
                }
                #[cfg(rust_data)]
                ("artisan", [command, rest @ ..]) if rest.len() <= 1 && STATE.with_borrow(|state| state.runs_commands) => {
                    Int(steps::run_command(command, rest.first().unwrap_or(&list![]), &[])?.0)
                }
                #[cfg(rust_data)]
                ("artisan" | "mockArtisan", [command, rest @ ..]) if rest.len() <= 1 => {
                    let arguments = rest.first().cloned().unwrap_or(list![]);
                    steps::construct("PendingCommand", &[Null, Null, command.clone(), arguments])?.ok_or("a command")?
                }
                ("withServerVariables", [Array(variables)]) => {
                    for (variable, value) in variables {
                        match header_of_server(&string(variable)?)? {
                            Some(header) => default_header(text(&header), value.clone()),
                            None => {
                                let address = string(value)?;
                                STATE.with_borrow_mut(|state| state.address = Some(address));
                            }
                        }
                    }
                    target.clone()
                }
                // Laravel runs it after the hooks of the case, before the application goes.
                ("beforeApplicationDestroyed", [callback @ Callback(_)]) => {
                    let kept = Application::current()?;
                    STATE.with_borrow_mut(|state| state.leaving.push((callback.clone(), kept)));
                    Null
                }
                ("travelBack", []) => {
                    app()?.travel_back();
                    Null
                }
                // $this->jsonApi('posts'): a JSON:API request, built until its method names the URI.
                ("jsonApi", rest) if rest.len() <= 1 => array!["__jsonapi" => list![list![], list![], Null, Null, rest.first().cloned().unwrap_or(Null)]],
                // $this->call($method, $uri, $parameters, $cookies, $files, $server, $content):
                // the server's HTTP_* (and CONTENT_TYPE) are the headers, and its REMOTE_ADDR the address, of this request
                // alone; the content, the raw body.
                ("call", [method, uri, rest @ ..]) if rest.len() <= 5 => {
                    let parameters = rest.first().cloned().unwrap_or(list![]);
                    if rest.get(1).is_some_and(|cookies| !array_items(cookies.clone()).is_empty()) || rest.get(2).is_some_and(|files| !array_items(files.clone()).is_empty()) {
                        return Err("$this->call() with cookies or files".into());
                    }
                    let mut headers = list![];
                    let before = STATE.with_borrow(|state| state.address.clone());
                    let mut address = before.clone();
                    for (key, value) in array_items(rest.get(3).cloned().unwrap_or(list![])) {
                        match header_of_server(&string(&key)?)? {
                            Some(header) => headers.put(text(&header), value)?,
                            None => address = Some(string(&value)?),
                        }
                    }
                    let (kind, body) = match rest.get(4) {
                        Some(Null) | None => ("http", parameters),
                        Some(content) => ("raw", content.clone()),
                    };
                    let method = text(&string(method)?.to_ascii_uppercase());
                    STATE.with_borrow_mut(|state| state.address = address);
                    let response = request(vec![method, uri.clone(), text(kind), body, headers, Null, Null]);
                    STATE.with_borrow_mut(|state| state.address = before);
                    response?
                }
                // freezeTime() and freezeSecond() stop the application's clock, as Carbon's test now.
                ("freezeTime", []) => {
                    app()?.freeze_time();
                    php("now()", Vec::new())?
                }
                ("freezeSecond", []) => {
                    app()?.freeze_second();
                    php("now()", Vec::new())?
                }
                // $this->travel(5)->minutes(): the amount waits for its unit.
                ("travel", [amount]) => array!["__travel" => Int(int_of(amount)?)],
                // $this->getJson($uri), $this->postJson($uri, $data, $headers), $this->get($uri, $headers)...
                (
                    "get" | "post" | "put" | "patch" | "delete" | "getJson" | "postJson" | "putJson" | "patchJson" | "deleteJson",
                    [uri, rest @ ..],
                ) if rest.len() <= 3 => {
                    let json = name.ends_with("Json");
                    let method = name.trim_end_matches("Json").to_ascii_uppercase();
                    let (body, headers) = match (method.as_str(), rest) {
                        ("GET", [headers, ..]) => (list![], headers.clone()),
                        (_, [body, headers, ..]) => (body.clone(), headers.clone()),
                        (_, [body]) => (body.clone(), list![]),
                        _ => (list![], list![]),
                    };
                    let flags = if json { rest.get(if method == "GET" { 1 } else { 2 }).map(int_of).transpose()?.unwrap_or(0) } else { 0 };
                    if flags & !(JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR) != 0 {
                        return Err(format!("needs PHP (a request with the JSON flags {flags})").into());
                    }
                    request(vec![text(&method), uri.clone(), text(&if json { format!("json:{flags}") } else { "http".to_owned() }), body, headers, Null, Null])?
                }
                _ => {
                    if let Some(helper) = helper(&format!("TestCase::{name}")) {
                        return helper(args);
                    }
                    #[cfg(rust_data)]
                    if let Some(value) = data::case_method(name, &args)? {
                        return Ok(value);
                    }
                    return Err(format!("$this->{name}()").into());
                }
            });
        }
        // config()->string('key'), ->get('key', $default)...: the reads of config('key').
        if let Array(items) = target {
            if items.len() == 1 && items[0].0 == text("__config") {
                return match (name, args.as_slice()) {
                    ("get" | "string" | "integer" | "boolean" | "float" | "array", [key, rest @ ..]) if rest.len() <= 1 => read_config(&string(key)?, rest.first()),
                    // config()->set('key', value) and config()->set([...]): as config([...]).
                    ("set", [Array(values)]) => function("config", vec![Array(values.clone())]),
                    ("set", [key]) => function("config", vec![array![string(key)?.as_str() => Null]]),
                    ("set", [key, value]) => function("config", vec![array![string(key)?.as_str() => value.clone()]]),
                    _ => Err(format!("config()->{name}()").into()),
                };
            }
            // fake()->uuid(), ->word()...: the values Faker makes, random.
            if items.len() == 1 && items[0].0 == text("__faker") {
                Faker::unseeded()?;
                return match (name, args.as_slice()) {
                    ("uuid", []) => Ok(text(&uuid4())),
                    ("word", []) if items[0].1 != text("unique") => Ok(text(&random_text(8).to_lowercase())),
                    ("sentence", []) => Ok(text(&format!("{} {}.", random_text(8), random_text(6).to_lowercase()))),
                    ("email" | "safeEmail", []) => Ok(text(&format!("{}@example.com", random_text(10).to_lowercase()))),
                    ("unique", []) => Ok(array!["__faker" => "unique"]),
                    ("optional", _) => Ok(target.clone()),
                    _ => Faker { factory: Null }.value(name, &args, items[0].1 == text("unique")),
                };
            }
        }
        if let Some(response) = response_of(target) {
            let is_headers = matches!(source, Expr::Property(_, property, _) if property == "headers");
            return Ok(match (name, args.as_slice()) {
                ("get", [header]) if is_headers => response.header(&string(header)?).map_or(Null, |value| text(&value)),
                ("has", [header]) if is_headers => Bool(response.header(&string(header)?).is_some()),
                ("json" | "collect", []) => response.body_json().cloned().unwrap_or(Null),
                // laravel-json-api: the id of the resource that the response carries.
                ("id", []) => descend(response.json(), "data.id"),
                ("json", [Null]) => response.body_json().cloned().unwrap_or(Null),
                ("json" | "collect", [path]) => descend(response.json(), &string(path)?),
                ("status" | "getStatusCode", []) => Int(response.status),
                ("isSuccessful", []) => Bool((200..300).contains(&response.status)),
                ("isRedirection", []) => Bool((300..400).contains(&response.status)),
                ("isClientError", []) => Bool((400..500).contains(&response.status)),
                ("isServerError", []) => Bool((500..600).contains(&response.status)),
                ("isOk", []) => Bool(response.status == 200),
                ("isForbidden", []) => Bool(response.status == 403),
                ("isNotFound", []) => Bool(response.status == 404),
                ("getContent" | "content" | "streamedContent", []) => Text(response.body.clone().unwrap_or_default()),
                ("assertOk" | "assertSuccessful" | "assertCreated" | "assertNoContent" | "assertNotFound" | "assertForbidden" | "assertUnauthorized" | "assertStatus" | "assertStatusCode", _) => {
                    let expected = match (name, args.as_slice()) {
                        ("assertStatus" | "assertStatusCode", [status]) => int_of(status)?,
                        ("assertOk" | "assertSuccessful", _) => 200,
                        ("assertCreated", _) => 201,
                        ("assertNoContent", [status]) => int_of(status)?,
                        ("assertNoContent", _) => 204,
                        ("assertNotFound", _) => 404,
                        ("assertForbidden", _) => 403,
                        ("assertUnauthorized", _) => 401,
                        _ => return Err(format!("->{name}() of a response").into()),
                    };
                    let ok = if name == "assertSuccessful" { (200..300).contains(&response.status) } else { response.status == expected };
                    if !ok {
                        return Err(Box::new(Failed(format!("expected the status {expected}, the response was {}", response.status))));
                    }
                    if name == "assertNoContent" && response.body.as_ref().is_some_and(|body| !body.is_empty()) {
                        return Err(Box::new(Failed("expected an empty response body".into())));
                    }
                    target.clone()
                }
                // Laravel's assertJsonValidationErrors: each key under `errors`, and each message
                // given contained in one of the key's messages.
                ("assertJsonValidationErrors", [errors, rest @ ..]) if rest.len() <= 1 => {
                    let response_key = match rest.first() {
                        Some(key) => string(key)?,
                        None => "errors".to_owned(),
                    };
                    let mut expected: Vec<(String, Vec<String>)> = Vec::new();
                    if matches!(errors, Null) || matches!(errors, Array(items) if items.is_empty()) {
                        return Err(Box::new(Failed("no validation errors were provided".into())));
                    }
                    match errors {
                        Array(items) => {
                            for (key, value) in items {
                                match key {
                                    Int(_) => expected.push((string(value)?, Vec::new())),
                                    key => {
                                        let messages = match value {
                                            Array(messages) => messages.iter().map(|(_, message)| string(message)).collect::<Result<_>>()?,
                                            // Any message: Laravel looks for the field alone.
                                            Null => Vec::new(),
                                            message => vec![string(message)?],
                                        };
                                        expected.push((string(key)?, messages));
                                    }
                                }
                            }
                        }
                        key => expected.push((string(key)?, Vec::new())),
                    }
                    let found = match response.body_json() {
                        Some(Array(body)) => body.iter().find(|(key, _)| *key == text(&response_key)).map(|(_, errors)| errors.clone()),
                        _ => None,
                    };
                    let Some(Array(found)) = found else {
                        return Err(Box::new(Failed(format!("expected validation errors under `{response_key}`; the response was {} with the body:\n{}", response.status, String::from_utf8_lossy(response.body.as_deref().unwrap_or_default())))));
                    };
                    for (key, messages) in expected {
                        let Some((_, actual)) = found.iter().find(|(name, _)| *name == text(&key)) else {
                            return Err(Box::new(Failed(format!("expected a validation error for `{key}`; the errors were {}", shown(&Array(found.clone()))))));
                        };
                        let actual: Vec<String> = match actual {
                            Array(list) => list.iter().map(|(_, message)| string(message)).collect::<Result<_>>()?,
                            message => vec![string(message)?],
                        };
                        for message in messages {
                            if !actual.iter().any(|candidate| !message.is_empty() && candidate.contains(&message)) {
                                return Err(Box::new(Failed(format!("expected the validation error of `{key}` to contain {message:?}; it was {actual:?}"))));
                            }
                        }
                    }
                    target.clone()
                }
                (
                    "assertFetchedOne" | "assertFetchedToOne" | "assertFetchedToMany" | "assertFetchedToManyInOrder" | "assertFetchedMany" | "assertFetchedManyInOrder" | "assertFetchedNone" | "assertFetchedNull" | "assertHasError" | "assertErrors" | "assertErrorStatus" | "assertCreatedWithServerId" | "assertIncluded"
                    | "assertIsIncluded" | "assertDoesntHaveIncluded" | "assertExactMeta",
                    _,
                ) => {
                    let id = match target { Object(id) => *id, _ => 0 };
                    let kind = STATE.with_borrow(|state| state.json_api_types.iter().rev().find(|(response, _)| *response == id).map(|(_, kind)| kind.clone()));
                    json_api_assert(&response, kind.as_deref(), name, &args).map_err(|error| -> Box<dyn std::error::Error> {
                        if is_refusal(&error.to_string()) { error } else { Box::new(Failed(error.to_string())) }
                    })?;
                    target.clone()
                }
                ("willSeeResourceType" | "willSeeType", [kind @ Text(_)]) => {
                    if let Object(id) = target {
                        let kind = string(kind)?;
                        STATE.with_borrow_mut(|state| state.json_api_types.push((*id, kind)));
                    }
                    target.clone()
                }
                ("assertJsonPath", [path, expected]) => {
                    let actual = descend(response.json(), &string(path)?);
                    let matches = if matches!(expected, Callback(_)) { invoke(expected, vec![actual.clone()])? == Bool(true) } else { actual == *expected };
                    if !matches {
                        return Err(Box::new(Failed(format!("assertJsonPath {}: got {}, expected {}", string(path)?, shown(&actual), shown(expected)))));
                    }
                    target.clone()
                }
                _ => return Err(format!("needs PHP (->{name}() of a response)").into()),
            });
        }
        if let Text(time) = target {
            if told_with_offset(time) && !matches!(name, "copy" | "clone" | "toImmutable" | "toMutable") {
                return language::elsewhere(&String::from_utf8_lossy(time), name, &args);
            }
            match (name, args.as_slice()) {
                ("utc", []) => return language::told_in(parse_time(&String::from_utf8_lossy(time))?, "UTC"),
                ("setTimezone" | "timezone" | "tz", [to]) => return language::told_in(parse_time(&String::from_utf8_lossy(time))?, &language::zone_name(to)?),
                ("getTimezone", []) => return Ok(language::zone_of_php(zone().iana_name().ok_or("a timezone without a name")?)),
                _ => {}
            }
            if name == "toDateTimeString" && args.is_empty() && !time.contains(&b'.') || name == "copy" || name == "toImmutable" {
                return Ok(target.clone());
            }
            if name == "format" {
                let format = string(args.first().ok_or("->format() needs a format")?)?;
                return Ok(text(&clock(parse_time(&String::from_utf8_lossy(time))?).strftime(&strftime_of(&format)?).to_string()));
            }
            return time_method(&String::from_utf8_lossy(time), name, &args);
        }
        if let Array(items) = target {
            if let [(key, Array(parts))] = items.as_slice() {
                if *key == text("__http_request") {
                    let parts: Vec<Value> = parts.iter().map(|(_, part)| part.clone()).collect();
                    return http_request_method(&parts, name, &args);
                }
            }
            if let [(key, _)] = items.as_slice() {
                if *key == text("__relation") {
                    return relation_method(target, source, name, args);
                }
                #[cfg(rust_data)]
                if *key == text("__disk") {
                    return storage_method(Some(&string(&items[0].1)?), name, &args);
                }
                if *key == text("__query") {
                    return method_of_query(target, name, &args);
                }
                if *key == text("__factory") {
                    return factory_method(target, name, &args);
                }
                if *key == text("__jsonapi") {
                    return method_of_json_api(target, name, &args);
                }
            }
            if let [(key, Int(amount))] = items.as_slice() {
                if *key == text("__travel") && args.is_empty() {
                    use laravel::time::ToSpan;
                    let amount = *amount;
                    let span = match name.trim_end_matches('s') {
                        "second" => amount.seconds(),
                        "minute" => amount.minutes(),
                        "hour" => amount.hours(),
                        "day" => amount.days(),
                        "week" => amount.weeks(),
                        "month" => amount.months(),
                        "year" => amount.years(),
                        _ => return Err(format!("$this->travel()->{name}()").into()),
                    };
                    if matches!(name, "month" | "months" | "year" | "years") {
                        app()?.travel_to(on_the_calendar(laravel::now().timestamp(), span)?);
                    } else {
                        app()?.travel(span);
                    }
                    return Ok(Null);
                }
            }
        }
        if let Some((class, properties)) = plain_object(target) {
            // What the application said of a job or a mail that it recorded.
            if let Some((_, known)) = properties.iter().find(|(property, _)| property.strip_suffix("()") == Some(name)) {
                match args.as_slice() {
                    [] => return Ok(known.clone()),
                    [address] if name.starts_with("has") => {
                        let wanted = match address {
                            Text(_) => string(address)?,
                            other => string(&attribute(other, "email")?)?,
                        };
                        return Ok(Bool(array_items(known.clone()).iter().any(|(_, address)| string(address).is_ok_and(|address| address.eq_ignore_ascii_case(&wanted)))));
                    }
                    _ => {}
                }
            }
            if let Some(helper) = helper(&format!("{}->{name}", short(&class))) {
                #[cfg(all(rust_data, not(php_application)))]
                events::heard_by_service();
                let answer = helper(with_target(target, args))?;
                #[cfg(rust_data)]
                data::objects::listed_by_helper(&answer);
                return Ok(answer);
            }
            if let Some(value) = events::observer_method(&class, name, target, &args)? {
                return Ok(value);
            }
            let asked = format!("{}->{name}()", short(&class));
            return Err(lacks_method(&class, &asked).unwrap_or_else(|| format!("needs PHP ({asked})")).into());
        }
        if args.is_empty() && has_relation(target, name)? {
            return Ok(array!["__relation" => list![target.clone(), name]]);
        }
        if let ("setAttribute", Some(_), [column, value]) = (name, model(target), args.as_slice()) {
            return method(target, source, "forceFill", vec![Array(vec![(column.clone(), value.clone())])]);
        }
        #[cfg(rust_data)]
        if let ("newQuery", Some(found), []) = (name, model(target), args.as_slice()) {
            return data::static_call(&found.class, "query", &[])?.ok_or_else(|| "a query of the model".into());
        }
        if model(target).is_some_and(|found| !found.exists) {
            let found = model(target).ok_or("expected a model")?;
            return Ok(match (name, args.as_slice()) {
                ("refresh", []) => target.clone(),
                #[cfg(not(rust_data))]
                ("fresh", _) => Null,
                ("forceFill" | "fill", [Array(changes)]) => {
                    #[cfg(rust_data)]
                    let changes = &if name == "fill" { data::assignable(info(&model(target).ok_or("expected a model")?.class)?, changes.clone())? } else { changes.clone() };
                    fill(target, changes)?;
                    target.clone()
                }
                ("update", [Array(_)]) => Bool(false),
                // A deleted model keeps its key, and a new one has it once somebody gives it.
                ("getRouteKey", []) if info(&found.class)?.route_key.is_some() => attribute(target, info(&found.class)?.route_key.ok_or("expected a route key")?)?,
                // save(): the row goes in, and the value becomes the saved model.
                ("save" | "saveQuietly", []) => {
                    Bool(save(target, name == "save")?)
                }
                #[cfg(rust_data)]
                _ => return data::own_method(target, name, &args)?.ok_or_else(|| format!("->{name}() of a {} not saved yet", short(&found.class)).into()),
                #[cfg(not(rust_data))]
                _ => return events::method(target, name, &args)?.ok_or_else(|| format!("->{name}() of a {} not saved yet", short(&found.class)).into()),
            });
        }
        if is_model(target) {
            return Ok(match (name, args.as_slice()) {
                // Sanctum's $user->createToken($name, $abilities): ->plainTextToken and ->accessToken.
                ("createToken", [token_name, rest @ ..]) if rest.len() <= 1 && rest.first().is_none_or(|abilities| matches!(abilities, Array(_))) => {
                    let found = model(target).ok_or("expected a model")?;
                    let plain = random_text(40);
                    let abilities = rest.first().cloned().unwrap_or(list!["*"]);
                    let row = array![
                        "tokenable_type" => owner_name(&found.class)?,
                        "tokenable_id" => key(target)?,
                        "name" => token_name.clone(),
                        "token" => Text(sha256_hex(plain.as_bytes()).into_bytes()),
                        "abilities" => abilities
                    ];
                    let token = create(crate::factories::TOKEN_MODEL, &[], array_items(row))?;
                    let plain = format!("{}|{plain}", string(&key(&token)?)?);
                    object("Laravel\\Sanctum\\NewAccessToken", vec![("plainTextToken".into(), text(&plain)), ("accessToken".into(), token)])
                }
                // Sanctum's, which a `createToken()` of the application calls: the end is the checksum of the rest.
                ("generateTokenString", []) if !crate::factories::TOKEN_MODEL.is_empty() => {
                    let prefix = read_config("sanctum.token_prefix", Some(&text("")))?;
                    let entropy = random_text(40);
                    text(&format!("{}{entropy}{:08x}", string(&prefix)?, crc32(entropy.as_bytes())))
                }
                // update([...]) is fill([...]) and save(): earlier changes go with it.
                ("update", [Array(changes)]) => {
                    #[cfg(rust_data)]
                    let changes = &data::assignable(info(&model(target).ok_or("expected a model")?.class)?, changes.clone())?;
                    fill(target, changes)?;
                    Bool(save(target, true)?)
                }
                ("forceFill" | "fill", [Array(changes)]) => {
                    #[cfg(rust_data)]
                    let changes = &if name == "fill" { data::assignable(info(&model(target).ok_or("expected a model")?.class)?, changes.clone())? } else { changes.clone() };
                    fill(target, changes)?;
                    target.clone()
                }
                ("save", []) => {
                    Bool(save(target, true)?)
                }
                ("saveQuietly", []) => {
                    Bool(save(target, false)?)
                }
                // $model->delete(): its deleted_at set under SoftDeletes, else the row gone;
                // ->forceDelete() removes it. The deleting and deleted events run as for a write.
                ("delete" | "forceDelete", []) => delete_row(target, name == "forceDelete")?,
                ("refresh", []) => refresh(target)?,
                ("fresh", []) => {
                    let copy = remember(model(target).ok_or("expected a model")?);
                    refresh(&copy)?
                }
                ("getKey" | "getAuthIdentifier", []) => key(target)?,
                ("getRememberToken", []) => attribute(target, "remember_token")?,
                ("getRouteKey", []) if model(target).is_some_and(|found| info(&found.class).is_ok_and(|info| info.route_key.is_some())) => {
                    let class = model(target).ok_or("expected a model")?.class;
                    attribute(target, info(&class)?.route_key.ok_or("expected a route key")?)?
                }
                // $model->is($other): the same row of the same table.
                ("is" | "isNot", [other]) => {
                    let same = match (model(target), model(other)) {
                        (Some(mine), Some(theirs)) => info(&mine.class)?.table == info(&theirs.class)?.table && key(target)? == key(other)?,
                        _ => false,
                    };
                    Bool(same == (name == "is"))
                }
                _ => {
                    let class = model(target).map(|found| found.class).unwrap_or_default();
                    if let Some(helper) = helper(&format!("{}->{name}", short(&class))) {
                        return helper(with_target(target, args));
                    }
                    #[cfg(rust_data)]
                    if let Some(value) = data::own_method(target, name, &args)? {
                        return Ok(value);
                    }
                    // A relation of a kind that has no writes here: that of `morphTo()`, whose columns say the class.
                    #[cfg(rust_data)]
                    if args.is_empty() {
                        if let Some(query) = data::relation_query(target, name)? {
                            return Ok(query);
                        }
                    }
                    #[cfg(not(rust_data))]
                    if let Some(value) = events::method(target, name, &args)? {
                        return Ok(value);
                    }
                    return Err(format!("->{name}() of {class}").into());
                }
            });
        }
        // Collections: PHP's arrays and Laravel's collection methods that tests chain.
        if let Array(items) = target {
            return Ok(match (name, args.as_slice()) {
                #[cfg(rust_data)]
                ("toArray", []) if items.iter().any(|(_, item)| is_model(item)) => Array(items.iter().map(|(key, item)| Ok((key.clone(), data::to_array(item)?))).collect::<Result<_>>()?),
                ("toArray", []) => laravel_data::items_to_array(target.clone())?,
                // The second is of the package's collection.
                ("all" | "items", []) => target.clone(),
                ("values", []) => answers::list_of(items.iter().map(|(_, item)| item.clone())),
                ("keys", []) => answers::list_of(items.iter().map(|(key, _)| key.clone())),
                ("count", []) => Int(items.len() as i64),
                ("pluck", [Null]) => answers::list_of(items.iter().map(|(_, item)| item.clone())),
                ("pluck", [path]) => {
                    let path = string(path)?;
                    let segments: Vec<&str> = path.split('.').collect();
                    Array(items.iter().enumerate().map(|(i, (_, item))| Ok((Int(i as i64), model_path(item, &segments)?))).collect::<Result<_>>()?)
                }
                ("sort", []) => {
                    Array(sorted(items, false)?)
                }
                ("sortDesc", []) => {
                    Array(sorted(items, true)?)
                }
                ("first", []) => items.first().map_or(Null, |(_, item)| item.clone()),
                ("last", []) => items.last().map_or(Null, |(_, item)| item.clone()),
                ("get", [key]) => entry(target, key)?.cloned().unwrap_or(Null),
                _ => {
                    if let Some(value) = collected(items, name, &args)? {
                        return Ok(value);
                    }
                    let given = std::iter::once(target.clone()).chain(args).collect();
                    return call_in_php("Collection", name, given)?.ok_or_else(|| format!("->{name}() of an array").into());
                }
            });
        }
        // $function->bindTo($this, $class) gives another function.
        if let (Callback(id), "bindTo", [this, rest @ ..]) = (target, name, args.as_slice()) {
            if rest.len() <= 1 {
                return bound_to(target, *id, this);
            }
        }
        // Closure::call($newThis, ...$args): the case's `$this` is the test's already.
        if let (Callback(id), "call", [object, rest @ ..]) = (target, name, args.as_slice()) {
            if plain_object(object).is_some() || is_model(object) {
                let closure = id.checked_sub(CLOSURES).and_then(|index| STATE.with_borrow(|state| state.closures.get(index).cloned()));
                let mut closure = closure.ok_or("a closure of the test")?;
                closure.captured.push(("this".to_owned(), object.clone()));
                return invoke(&keep_closure(closure), rest.to_vec());
            }
            return invoke(target, rest.to_vec());
        }
        if *target == Null {
            return Err(exception_of("Error", &format!("Call to a member function {name}() on null")));
        }
        Err(format!("->{name}() of {}", shown(target)).into())
    }

    /// `$function->bindTo($this)` and `Closure::bind($function, $this)`: the same function, on that object.
    fn bound_to(function: &Value, id: usize, this: &Value) -> Result<Value> {
        if *this == Null {
            return Ok(function.clone());
        }
        if plain_object(this).is_none() && !is_model(this) {
            return Err(format!("needs PHP (a function bound to {})", shown(this)).into());
        }
        let closure = id.checked_sub(CLOSURES).and_then(|index| STATE.with_borrow(|state| state.closures.get(index).cloned()));
        let mut closure = closure.ok_or("needs PHP (a function that the test doesn't write, bound to an object)")?;
        closure.captured.retain(|(name, _)| name != "this");
        closure.captured.push(("this".to_owned(), this.clone()));
        // It starts from the static variables of the other one, and changes its own.
        for (_, held) in closure.captured.iter_mut().filter(|(name, _)| name.starts_with("static ")) {
            let own = match in_cell(held) {
                Null => Null,
                cell => new_cell(in_cell(&cell)),
            };
            *held = new_cell(own);
        }
        Ok(keep_closure(closure))
    }

    // PHP has no single order for two numbers and another text: "10" < "9a" < "9" is not "10" < "9".
    fn sorted(items: &[(Value, Value)], descending: bool) -> Result<Vec<(Value, Value)>> {
        let all = |is: &dyn Fn(&Value) -> bool| items.iter().all(|(_, item)| is(item));
        let read = |value: &Value| if let Text(bytes) = value { Number::read(bytes) } else { None };
        // PHP compares two integers as such and the rest as floats, which are exact below this.
        let small = |value: &Value| match value {
            Int(n) => n.unsigned_abs() < 1 << 53,
            Float(n) => n.abs() < (1_u64 << 53) as f64,
            value => read(value).is_some_and(|number| number.float.abs() < (1_u64 << 53) as f64),
        };
        let known = items.len() < 2
            || all(&|value| matches!(value, Bool(_)))
            || all(&|value| integer(value).is_some())
            || all(&small)
            // Null is less than a number, but the same as 0, and "" for a text.
            || all(&|value| matches!(value, Null) || small(value) && (matches!(value, Int(n) if *n > 0) || matches!(value, Float(n) if *n > 0.0)))
            || all(&|value| matches!(value, Null | Bool(_)))
            || all(&|value| matches!(value, Text(_)) || small(value)) && items.iter().filter(|(_, item)| !matches!(item, Text(_)) || read(item).is_some()).count() < 2
            || all(&|value| matches!(value, Null | Text(_))) && items.iter().filter(|(_, item)| read(item).is_some()).count() < 2;
        if !known {
            return Err("the order of these values".into());
        }
        language::sorted_with(items.to_vec(), &|(_, a), (_, b)| Ok(if descending { language::spaceship(b, a)? } else { language::spaceship(a, b)? }.cmp(&0)))
    }

    /// The items of an array of PHP: a model or another object is one too, with a name that starts with `__`.
    fn plain_array(value: &Value) -> Option<&[(Value, Value)]> {
        match value {
            Array(items) if !items.iter().any(|(key, _)| matches!(key, Text(key) if key.starts_with(b"__"))) => Some(items),
            _ => None,
        }
    }

    /// The methods of a Laravel collection that choose by a closure, by the path of a value, or by nothing.
    fn collected(items: &[(Value, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
        let part = |chosen: Option<&Value>, (key, item): &(Value, Value)| -> Result<Value> {
            match chosen {
                None | Some(Null) => Ok(item.clone()),
                Some(function @ Callback(_)) => invoke(function, vec![item.clone(), key.clone()]),
                Some(path) => model_path(item, &string(path)?.split('.').collect::<Vec<_>>()),
            }
        };
        // max(), min() and avg() give a function the item without its key.
        let alone = |entry: &(Value, Value)| match args.first() {
            Some(function @ Callback(_)) => invoke(function, vec![entry.1.clone()]),
            path => part(path, entry),
        };
        let same = |a: &Value, b: &Value| loosely_equal(a, b).unwrap_or(a == b);
        let no_array = |others: &[Value]| {
            // PHP warns, which Laravel throws.
            let is_array = |item: &Value| matches!(item, Array(_)) && model(item).is_none();
            if items.iter().map(|(_, item)| item).chain(others).any(is_array) { Err(Box::<dyn std::error::Error>::from("Array to string conversion")) } else { Ok(()) }
        };
        // array_diff() and array_intersect() compare what each is as text.
        let written = |a: &Value, b: &Value| match (string(a), string(b)) {
            (Ok(a), Ok(b)) => a == b,
            _ => a == b,
        };
        // array_merge(): the numbers of the keys start again, and a text is the last of its name.
        fn merged<'a>(entries: impl Iterator<Item = &'a (Value, Value)>) -> Result<Value> {
            let mut made = Array(Vec::new());
            let mut next = 0;
            for (key, item) in entries {
                match array_key(key)? {
                    Int(_) => {
                        made.put(Int(next), item.clone())?;
                        next += 1;
                    }
                    key => made.put(key, item.clone())?,
                }
            }
            Ok(made)
        }
        // Those that a condition keeps, with their keys.
        let kept = |keep: &dyn Fn(&(Value, Value)) -> Result<bool>| -> Result<Vec<(Value, Value)>> {
            let mut found = Vec::new();
            for entry in items {
                if keep(entry)? {
                    found.push(entry.clone());
                }
            }
            Ok(found)
        };
        // where($key, $value), where($key, '>', $value) and first(fn).
        let holds = |entry: &(Value, Value)| -> Result<bool> {
            Ok(match args {
                [chosen] => part(Some(chosen), entry)?.truthy(),
                [path, value] => same(&part(Some(path), entry)?, value),
                [path, operator, value] => {
                    let found = part(Some(path), entry)?;
                    match string(operator)?.as_str() {
                        "=" | "==" => same(&found, value),
                        "===" => found == *value,
                        "!=" | "<>" => !same(&found, value),
                        "!==" => found != *value,
                        "<" => language::spaceship(&found, value)? < 0,
                        ">" => language::spaceship(&found, value)? > 0,
                        "<=" => language::spaceship(&found, value)? <= 0,
                        ">=" => language::spaceship(&found, value)? >= 0,
                        other => return Err(format!("a collection's where() with {other}").into()),
                    }
                }
                _ => return Err("a condition of a collection".into()),
            })
        };
        // The first one of which that is so. Laravel asks no more of them: a function may do something else or throw.
        let found = |is: bool| -> Result<Option<&(Value, Value)>> {
            for entry in items {
                if holds(entry)? == is {
                    return Ok(Some(entry));
                }
            }
            Ok(None)
        };
        let chosen = args.first();
        let whole = |value: &Value| if let Array(items) = value { items.iter().map(|(_, item)| item.clone()).collect() } else { vec![value.clone()] };
        Ok(Some(match (name, args) {
            ("map", [Callback(_)]) => Array(items.iter().map(|entry| Ok((entry.0.clone(), part(chosen, entry)?))).collect::<Result<_>>()?),
            ("flatMap", [Callback(_)]) => {
                // map() and then collapse(), which skips what is no array.
                let made = items.iter().map(|entry| Ok((entry.0.clone(), unwrapped(part(chosen, entry)?)))).collect::<Result<Vec<_>>>()?;
                return collected(&made, "collapse", &[]);
            }
            // [$key => $value] pairs of the result; a later key replaces an earlier one.
            ("mapWithKeys", [Callback(_)]) => {
                let mut found = Vec::new();
                for entry in items {
                    found.extend(array_items(part(chosen, entry)?));
                }
                keyed(found)?
            }
            ("each", [Callback(_)]) => {
                for entry in items {
                    if part(chosen, entry)? == Bool(false) {
                        break;
                    }
                }
                Array(items.to_vec())
            }
            ("filter", [Text(_)]) => return Err("needs PHP (->filter() with the name of a function)".into()),
            ("filter", [] | [_]) => Array(kept(&|entry| Ok(part(chosen, entry)?.truthy()))?),
            ("reject", [Callback(_)]) => Array(kept(&|entry| Ok(!part(chosen, entry)?.truthy()))?),
            ("reject", [value]) => Array(kept(&|(_, item)| Ok(!same(item, value)))?),
            ("where", [_, ..]) => Array(kept(&holds)?),
            ("whereNull", [path]) => Array(kept(&|entry| Ok(part(Some(path), entry)? == Null))?),
            ("whereNotNull", [path]) => Array(kept(&|entry| Ok(part(Some(path), entry)? != Null))?),
            ("whereIn", [path, among]) => {
                let among = whole(among);
                Array(kept(&|entry| Ok(part(Some(path), entry).map(|found| among.iter().any(|one| same(one, &found)))?))?)
            }
            ("whereNotIn", [path, among]) => {
                let among = whole(among);
                Array(kept(&|entry| Ok(part(Some(path), entry).map(|found| !among.iter().any(|one| same(one, &found)))?))?)
            }
            ("first", [Callback(_)]) | ("firstWhere", [_, ..]) => found(true)?.map_or(Null, |(_, item)| item.clone()),
            ("last", [Callback(_)]) => {
                for entry in items.iter().rev() {
                    if holds(entry)? {
                        return Ok(Some(entry.1.clone()));
                    }
                }
                Null
            }
            ("firstOrFail", []) if !items.is_empty() => items[0].1.clone(),
            ("firstOrFail", [Callback(_)] | [_, _, ..]) => match found(true)? {
                None => return Err(Box::new(Failed("->firstOrFail() of a collection found none".into()))),
                Some((_, item)) => item.clone(),
            },
            ("firstOrFail", []) => return Err(Box::new(Failed("->firstOrFail() of an empty collection".into()))),
            ("sole", []) if items.len() == 1 => items[0].1.clone(),
            ("sole", []) => return Err(Box::new(Failed(format!("->sole() of a collection found {}", items.len())))),
            ("sole", [_, ..]) => match kept(&holds)?.as_slice() {
                [(_, item)] => item.clone(),
                found => return Err(Box::new(Failed(format!("->sole() of a collection found {}", found.len())))),
            },
            // A collection of collections is this too, and PHP makes no number of one.
            ("contains" | "doesntContain" | "some" | "search", [Int(_) | Float(_)]) if items.iter().any(|(_, item)| matches!(item, Array(_))) => return Err("a number and what may be a collection".into()),
            ("contains" | "some", [value]) if !matches!(value, Callback(_)) => Bool(items.iter().any(|(_, item)| same(item, value))),
            ("contains" | "some", [_, ..]) => Bool(found(true)?.is_some()),
            ("doesntContain", [value]) if !matches!(value, Callback(_)) => Bool(!items.iter().any(|(_, item)| same(item, value))),
            ("doesntContain", [_, ..]) => Bool(found(true)?.is_none()),
            ("every", [_, ..]) => Bool(found(false)?.is_none()),
            ("whereInstanceOf", [kinds]) => {
                let kinds = whole(kinds).iter().map(string).collect::<Result<Vec<_>>>()?;
                let is = |item: &Value, kind: &String| -> Result<bool> { Ok(php(&format!("$item instanceof \\{}\0item", kind.trim_start_matches('\\')), vec![item.clone()])?.truthy()) };
                Array(kept(&|(_, item)| kinds.iter().try_fold(false, |found, kind| Ok(found || is(item, kind)?)))?)
            }
            ("replaceRecursive", [Array(_)]) => function("array_replace_recursive", vec![Array(items.to_vec()), args[0].clone()])?,
            ("ensure", [kinds]) => {
                let kinds: Vec<String> = whole(kinds).iter().map(string).collect::<Result<_>>()?;
                for (_, item) in items {
                    let is = kinds.iter().try_fold(false, |is, kind| -> Result<bool> { Ok(is || php(&format!("get_debug_type($item) === '{kind}' || $item instanceof \\{}\0item", kind.trim_start_matches('\\')), vec![item.clone()])?.truthy()) })?;
                    if !is {
                        return Err(Box::new(Failed(format!("->ensure() of a collection: {} is no {}", shown(item), kinds.join(" nor ")))));
                    }
                }
                Array(items.to_vec())
            }
            ("isEmpty", []) => Bool(items.is_empty()),
            ("isNotEmpty", []) => Bool(!items.is_empty()),
            ("has", [key]) => {
                let keys = whole(key).iter().map(array_key).collect::<Result<Vec<_>>>()?;
                Bool(keys.iter().all(|key| items.iter().any(|(found, _)| array_key(found).is_ok_and(|found| found == *key))))
            }
            ("sum", [] | [_]) => {
                items.iter().try_fold(Int(0), |sum, entry| sum.binary("plus", language::operand(part(chosen, entry)?)?))?
            }
            ("max" | "min", [] | [_]) => {
                let mut found = Null;
                for entry in items {
                    if name == "max" && entry.1 == Null {
                        continue;
                    }
                    let value = alone(entry)?;
                    let better = if name == "max" { 1 } else { -1 };
                    if value != Null && (found == Null || language::spaceship(&value, &found)? == better) {
                        found = value;
                    }
                }
                found
            }
            ("unique", [] | [_]) => {
                // array_unique() sorts them and compares neighbours: equal ones may stay apart without one order.
                if matches!(chosen, None | Some(Null)) && !language::one_order(items) && items.iter().enumerate().any(|(at, (_, item))| items[..at].iter().any(|(_, other)| same(item, other))) {
                    return Err("needs PHP (->unique() of values that have no single order)".into());
                }
                let mut seen: Vec<Value> = Vec::new();
                Array(items.iter().map(|entry| Ok((entry, part(chosen, entry)?))).collect::<Result<Vec<_>>>()?.into_iter().filter(|(_, value)| {
                    let new = !seen.iter().any(|one| same(one, value));
                    if new {
                        seen.push(value.clone());
                    }
                    new
                }).map(|(entry, _)| entry.clone()).collect())
            }
            ("sortBy" | "sortByDesc", [_]) => {
                let by = items.iter().enumerate().map(|(at, entry)| Ok((Int(at as i64), part(chosen, entry)?))).collect::<Result<Vec<_>>>()?;
                Array(sorted(&by, name == "sortByDesc")?.iter().filter_map(|(at, _)| Some(items[usize::try_from(integer(at)?).ok()?].clone())).collect())
            }
            ("sortKeys", []) => language::changing("ksort", &Array(items.to_vec()), &[])?.1,
            ("sortKeysDesc", []) => language::changing("krsort", &Array(items.to_vec()), &[])?.1,
            ("keyBy", [_]) => {
                keyed(items.iter().map(|entry| Ok((part(chosen, entry)?, entry.1.clone()))).collect::<Result<_>>()?)?
            }
            ("groupBy", [by]) if !matches!(by, Array(_)) => {
                let mut found: Vec<(Value, Vec<Value>)> = Vec::new();
                for entry in items {
                    let key = match part(chosen, entry)? {
                        Array(_) => return Err("->groupBy() of many keys".into()),
                        key @ Object(_) => key_of(&string(&key)?),
                        key => array_key(&key)?,
                    };
                    match found.iter_mut().find(|(existing, _)| *existing == key) {
                        Some((_, group)) => group.push(entry.1.clone()),
                        None => found.push((key, vec![entry.1.clone()])),
                    }
                }
                Array(found.into_iter().map(|(key, group)| (key, answers::list_of(group))).collect())
            }
            ("pluck", [path, by]) => keyed(items.iter().map(|entry| Ok((part(Some(by), entry)?, part(Some(path), entry)?))).collect::<Result<_>>()?)?,
            ("implode" | "join", [glue]) if !matches!(glue, Callback(_)) => text(&items.iter().map(|(_, item)| string(item)).collect::<Result<Vec<_>>>()?.join(&string(glue)?)),
            ("implode", [path, glue]) => text(&items.iter().map(|entry| string(&part(Some(path), entry)?)).collect::<Result<Vec<_>>>()?.join(&string(glue)?)),
            ("reverse", []) => Array(items.iter().rev().cloned().collect()),
            ("flip", []) => {
                // PHP leaves out the others with a warning, which Laravel throws.
                if let Some((_, item)) = items.iter().find(|(_, item)| !matches!(item, Int(_) | Text(_))) {
                    return Err(format!("needs PHP (->flip() of {})", shown(item)).into());
                }
                keyed(items.iter().map(|(key, item)| (item.clone(), key.clone())).collect())?
            }
            ("take" | "skip", [Int(count)]) if *count >= 0 => {
                let at = (*count as usize).min(items.len());
                Array(if name == "take" { items[..at].to_vec() } else { items[at..].to_vec() })
            }
            ("only" | "except", [Null]) => Array(items.to_vec()),
            ("only" | "except", [keys]) => {
                let items = items.iter().map(|(key, item)| Ok((array_key(key)?, item.clone()))).collect::<Result<_>>()?;
                return language::static_call("Arr", name, &[Array(items), keys.clone()]);
            }
            ("diff", [others]) => {
                let others = whole(others);
                no_array(&others)?;
                Array(kept(&|(_, item)| Ok(!others.iter().any(|one| written(one, item))))?)
            }
            ("intersect", [others]) => {
                let others = whole(others);
                no_array(&others)?;
                Array(kept(&|(_, item)| Ok(others.iter().any(|one| written(one, item))))?)
            }
            ("merge" | "concat", [Array(others)]) => {
                if name == "merge" {
                    merged(items.iter().chain(others))?
                } else {
                    let mut found = Array(items.to_vec());
                    for (_, item) in others {
                        append(&mut found, item.clone())?;
                    }
                    found
                }
            }
            // array_merge() of the items that are arrays.
            ("collapse", []) => merged(items.iter().filter_map(|(_, item)| if let Array(inside) = item { Some(inside) } else { None }).flatten())?,
            // As many levels as it is told, or all of them.
            ("flatten", [] | [Int(_)]) => {
                fn flat(value: &Value, levels: i64, found: &mut Vec<Value>) {
                    match plain_array(value) {
                        Some(items) if levels > 0 => items.iter().for_each(|(_, item)| flat(item, levels - 1, found)),
                        _ => found.push(value.clone()),
                    }
                }
                let levels = if let [Int(levels)] = args { (*levels).max(1) } else { i64::MAX };
                let mut found = Vec::new();
                items.iter().for_each(|(_, item)| flat(item, levels, &mut found));
                answers::list_of(found)
            }
            _ => match language::changing_collection(items, name, args)? {
                Some((answer, after)) => answer.unwrap_or(after),
                None => return language::of_collection(items, name, args),
            },
        }))
    }

    fn integer(value: &Value) -> Option<i64> {
        match value {
            Int(n) => Some(*n),
            Text(bytes) => Number::read(bytes).filter(|number| number.exact).map(|number| number.int),
            _ => None,
        }
    }
}
