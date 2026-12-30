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
        /// The log of the case, while the test reads it.
        static LOG: std::cell::RefCell<Option<(Lines, tracing::subscriber::DefaultGuard)>> = const { std::cell::RefCell::new(None) };
    }

    type Line = (String, Value, Value);
    type Lines = Arc<Mutex<Vec<Line>>>;

    /// What the case's thread writes to the log, in the place of a subscriber that laravel-rust installs for a server.
    struct Recorder(Lines);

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

    impl tracing::Subscriber for Recorder {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            metadata.is_event() && is_of_the_application(metadata.target())
        }

        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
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
            locked(&self.0).push((level.to_owned(), told("message").unwrap_or_else(|| text("")), Array(context.collect())));
        }

        fn enter(&self, _: &tracing::span::Id) {}

        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// Reads the log from now on, until the case ends.
    pub fn logs() -> Result<()> {
        LOG.with_borrow_mut(|log| {
            if log.is_none() {
                let lines = Lines::default();
                *log = Some((lines.clone(), tracing::subscriber::set_default(Recorder(lines))));
            }
        });
        Ok(())
    }

    pub fn logged() -> Result<Vec<Line>> {
        Ok(LOG.with_borrow(|log| log.as_ref().map(|(lines, _)| std::mem::take(&mut *locked(lines))).unwrap_or_default()))
    }

    pub fn forget_logs() {
        LOG.with_borrow_mut(Option::take);
    }

    fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The routes of the test, and what it asks of the requests, before the application's own middleware.
    pub fn front() -> Front {
        let (handled, locale) = (HANDLED.with(Clone::clone), LOCALE.with(Clone::clone));
        locked(&handled).clear();
        *locked(&locale) = None;
        let routes = rust_backend::routes::all();
        rust_backend::routes::locked(&routes).clear();
        Front { signed: Arc::default(), stale: Arc::default(), handled, locale, routes }
    }

    /// Where the URLs of the application in PHP start in its tests.
    pub fn origin() -> String {
        crate::app_facts::URL.trim_end_matches('/').to_owned()
    }

    pub fn unlike(_: String) {}

    pub fn acting_as(_: &Value, _: &rust_backend::data::TypedModel) -> Result<()> {
        Err("a step signs its user in with a token".into())
    }

    pub fn sign_in(_: SignIn) -> Result<()> {
        Err("a step signs its user in with a token".into())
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
