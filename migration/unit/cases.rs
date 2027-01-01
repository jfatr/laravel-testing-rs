// What the evaluator of backend.rs asks of a case of `suite rust`, a unit or a feature test: the application is in
// this process, and the steps make its requests one by one. A browser case has browser.rs instead.
pub mod browser_data {
    use super::*;
    pub use rust_backend::front::{Signed, SignIn};
    use rust_backend::front::{Front, Requests};
    use std::sync::{Arc, Mutex, PoisonError};

    /// The requests are steps, with the token of who acts: nothing here stands for a page.
    pub const PAGE: bool = false;

    thread_local! {
        static HANDLED: Requests = Arc::default();
        static LOCALE: Arc<Mutex<Option<String>>> = Arc::default();
        static SIGNED: Signed = Arc::default();
        /// The configuration of the case's application, by which its lines are told from those of another case.
        static LOG: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
        /// The same, once the case called Exceptions::fake().
        static SILENCED: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    }

    type Line = (String, Value, Value);

    /// The lines of the cases that read the log, by the configuration of their application.
    static LOGS: Mutex<Vec<(usize, Vec<Line>)>> = Mutex::new(Vec::new());
    static UNREPORTED: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    static READS_LOGS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// The subscriber of the whole process, where laravel-rust installs its own for a server: an application logs
    /// from its tasks too, which run in other threads than their case.
    struct Recorder;

    /// Whose configuration the running code has: one for each application.
    fn application() -> Option<usize> {
        use laravel_core::context::Internals;
        laravel_core::context::Context::current().map(|context| Arc::as_ptr(context.config()) as usize)
    }

    #[derive(Default)]
    struct Fields(Vec<(&'static str, Value)>);

    impl tracing::field::Visit for Fields {
        fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
            self.0.push((field.name(), Int(value)));
        }

        fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
            self.0.push((field.name(), i64::try_from(value).map_or_else(|_| Float(value as f64), Int)));
        }

        fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
            self.0.push((field.name(), Float(value)));
        }

        fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
            self.0.push((field.name(), Bool(value)));
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            self.0.push((field.name(), text(value)));
        }

        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.push((field.name(), text(&format!("{value:?}"))));
        }
    }

    /// The crates below the application tell of their own work what Laravel tells nobody. The exceptions that
    /// laravel-rust reports are of the application.
    fn is_of_the_application(target: &str) -> bool {
        const OTHERS: [&str; 12] = ["laravel", "sqlx", "hyper", "reqwest", "rustls", "tokio", "tower", "h2", "axum", "aws", "tungstenite", "log"];
        target == "laravel::errors" || !OTHERS.iter().any(|other| target.starts_with(other))
    }

    /// The span of laravel-rust around each job that it runs at once, which ends with the job.
    fn is_job(metadata: &tracing::Metadata<'_>) -> bool {
        cfg!(rust_data) && metadata.is_span() && metadata.target() == "laravel::queue" && metadata.name() == "job"
    }

    /// The jobs that run now: their spans, and the configuration of their application.
    static JOBS: Mutex<(u64, Vec<(u64, usize)>)> = Mutex::new((1, Vec::new()));
    static HEARS_JOBS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    impl tracing::Subscriber for Recorder {
        fn register_callsite(&self, metadata: &'static tracing::Metadata<'static>) -> tracing::subscriber::Interest {
            if is_job(metadata) || metadata.is_event() && is_of_the_application(metadata.target()) { tracing::subscriber::Interest::sometimes() } else { tracing::subscriber::Interest::never() }
        }

        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            if is_job(metadata) {
                return HEARS_JOBS.load(std::sync::atomic::Ordering::Relaxed);
            }
            READS_LOGS.load(std::sync::atomic::Ordering::Relaxed) && metadata.is_event() && is_of_the_application(metadata.target())
        }

        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            let Some(application) = application() else { return tracing::span::Id::from_u64(1) };
            let mut jobs = locked(&JOBS);
            jobs.0 += 1;
            let id = jobs.0;
            jobs.1.push((id, application));
            tracing::span::Id::from_u64(id)
        }

        fn try_close(&self, id: tracing::span::Id) -> bool {
            let ended = {
                let mut jobs = locked(&JOBS);
                jobs.1.iter().position(|(known, _)| *known == id.into_u64()).map(|at| jobs.1.swap_remove(at))
            };
            #[cfg(rust_data)]
            if let Some((_, application)) = ended {
                rust_backend::features::job_ran(application);
            }
            ended.is_some()
        }

        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            let Some(application) = application() else { return };
            if !locked(&LOGS).iter().any(|(reads, _)| *reads == application) {
                return;
            }
            // Exceptions::fake() has what Laravel would report, which doesn't reach its log.
            if event.metadata().target() == "laravel::errors" && locked(&UNREPORTED).contains(&application) {
                return;
            }
            let mut fields = Fields::default();
            event.record(&mut fields);
            let level = match *event.metadata().level() {
                tracing::Level::ERROR => "error",
                tracing::Level::WARN => "warning",
                tracing::Level::INFO => "info",
                _ => "debug",
            };
            let told = |name: &str| fields.0.iter().find(|(field, _)| *field == name).map(|(_, value)| value.clone());
            // A field that is `None` is one that PHP gives as null.
            let context = event.metadata().fields().iter().filter(|field| field.name() != "message").map(|field| (text(field.name()), told(field.name()).unwrap_or(Null)));
            let line = (level.to_owned(), told("message").unwrap_or_else(|| text("")), Array(context.collect()));
            if let Some((_, lines)) = locked(&LOGS).iter_mut().find(|(reads, _)| *reads == application) {
                lines.push(line);
            }
        }

        fn enter(&self, _: &tracing::span::Id) {}

        fn exit(&self, _: &tracing::span::Id) {}
    }

    fn installed() -> Result<()> {
        static INSTALLED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| tracing::subscriber::set_global_default(Recorder).is_ok());
        if !*INSTALLED {
            return Err("needs PHP (the log: the tests have another subscriber of tracing)".into());
        }
        Ok(())
    }

    /// Hears of the jobs that the applications run from now on, and tells which of them this one is.
    #[cfg(rust_data)]
    pub fn hears_jobs() -> Result<Option<usize>> {
        installed()?;
        HEARS_JOBS.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(application())
    }

    /// Reads the log from now on, until the case ends.
    pub fn logs() -> Result<()> {
        if LOG.get().is_some() {
            return Ok(());
        }
        installed()?;
        let application = application().ok_or("no Rust application is running")?;
        LOG.set(Some(application));
        locked(&LOGS).push((application, Vec::new()));
        READS_LOGS.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    pub fn logged() -> Result<Vec<Line>> {
        let application = LOG.get();
        Ok(locked(&LOGS).iter_mut().find(|(reads, _)| Some(*reads) == application).map(|(_, lines)| std::mem::take(lines)).unwrap_or_default())
    }

    /// After Exceptions::fake(): what the application reports isn't written to its log.
    pub fn quiet_reports() {
        if let Some(application) = application() {
            SILENCED.set(Some(application));
            locked(&UNREPORTED).push(application);
        }
    }

    pub fn forget_logs() {
        if let Some(application) = SILENCED.take() {
            locked(&UNREPORTED).retain(|silenced| *silenced != application);
        }
        if let Some(application) = LOG.take() {
            let mut logs = locked(&LOGS);
            logs.retain(|(reads, _)| *reads != application);
            READS_LOGS.store(!logs.is_empty(), std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The routes of the test, and what it asks of the requests, before the application's own middleware.
    pub fn front() -> Front {
        let (handled, locale, signed) = (HANDLED.with(Clone::clone), LOCALE.with(Clone::clone), SIGNED.with(Clone::clone));
        locked(&handled).clear();
        *locked(&locale) = None;
        *locked(&signed) = None;
        let routes = rust_backend::routes::all();
        rust_backend::routes::locked(&routes).clear();
        Front { signed, stale: Arc::default(), handled, locale, routes, open: rust_backend::front::open() }
    }

    /// Where the URLs of the application in PHP start in its tests.
    pub fn origin() -> String {
        rust_backend::forced_root().unwrap_or_else(|| crate::app_facts::URL.trim_end_matches('/').to_owned())
    }

    pub fn unlike(_: String) {}

    pub fn acting_as(_: &Value, _: &rust_backend::data::TypedModel) -> Result<()> {
        Err("a step signs its user in with a token".into())
    }

    /// Who the next request is of, for a project whose guard refuses the token of somebody that actingAs() lets in.
    pub fn sign_in(user: SignIn) -> Result<()> {
        SIGNED.with(|signed| *locked(signed) = Some(user));
        Ok(())
    }

    pub fn signed_out() {
        SIGNED.with(|signed| *locked(signed) = None);
    }

    pub fn configured(_: &[(Value, Value)]) -> Result<()> {
        Ok(())
    }

    /// The requests answered since the last time.
    pub fn handled() -> Result<Vec<(String, String, i64)>> {
        Ok(HANDLED.with(|handled| std::mem::take(&mut *locked(handled))))
    }

    /// The language that the last request left, as `app()->getLocale()` says in PHP.
    pub fn locale() -> Option<String> {
        LOCALE.with(|locale| locked(locale).clone())
    }

    pub fn routed() -> Result<()> {
        Ok(())
    }

    pub fn hears() -> Result<()> {
        Ok(())
    }

    pub fn clock(at: Option<laravel::time::Timestamp>) -> Result<()> {
        let app = rust_backend::app()?;
        match at {
            Some(at) => app.travel_to(at),
            None => app.travel_back(),
        };
        Ok(())
    }
}
