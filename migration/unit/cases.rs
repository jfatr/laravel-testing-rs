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
        rust_backend::forced_root().unwrap_or_else(|| crate::app_facts::URL.trim_end_matches('/').to_owned())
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
