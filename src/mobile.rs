//! What the tests of a mobile app translated by `cargo laravel-test mobile-batch` use, besides
//! [`Mobile`] and its locators. Text and numbers behave as in the JavaScript they come from.
use futures_util::FutureExt;
use laravel::routing::Router;
pub use laravel_browser::{Direction, Frame, Mobile, MobileApp, MobileLocator, Regex, TextPattern};
#[doc(hidden)]
pub use serde;
use serde::de::DeserializeOwned;
pub use serde_json::{Value, json};
use std::cell::RefCell;
use std::fmt::Debug;
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const POLL_INTERVAL: Duration = Duration::from_millis(100);
/// How far the drag that hides the keyboard goes, as a share of the screen: a scroll view takes
/// it as a drag, and its content barely moves.
const KEYBOARD_DRAG: f64 = 0.03;

/// The account a test signs in with, given by `credentials` in the suite's `support/mobile.rs`.
#[derive(Debug, Clone)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

impl Credentials {
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            password: password.into(),
        }
    }
}

/// The phone that a run of the suite uses, given by `platform` in the suite's `support/mobile.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Ios,
    Android,
}

impl Platform {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ios => "ios",
            Self::Android => "android",
        }
    }
}

/// Whether a test for `platforms` runs on `this` one. It says so when it doesn't, as Rust counts
/// a test that returns at once as passed.
pub fn runs_on(this: Platform, platforms: &[Platform]) -> bool {
    let runs = platforms.contains(&this);
    if !runs {
        eprintln!("skipped: it doesn't run on {}", this.name());
    }
    runs
}

/// How a step that a test recovers from ended, when it did not end well.
pub struct Failure(Box<dyn std::any::Any + Send>);

impl Failure {
    pub fn message(&self) -> &str {
        self.0
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| self.0.downcast_ref::<&str>().copied())
            .unwrap_or_default()
    }
    /// Whether the step failed because the screen never showed the element.
    pub fn is_not_found(&self) -> bool {
        self.message().contains("0 elements match")
    }
    /// Fail the test with it after all.
    pub fn resume(self) -> ! {
        resume_unwind(self.0)
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message())
    }
}

impl Debug for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Failure({:?})", self.message())
    }
}

/// How the block of a `try` ended, for the code around it to go on from there.
#[derive(Debug)]
pub enum Flow<T> {
    Next,
    Return(T),
    Break,
    Continue,
}

/// Run a step that the test recovers from when it fails, as a `try` does.
pub async fn attempt<T>(step: impl Future<Output = T>) -> Result<T, Failure> {
    AssertUnwindSafe(step).catch_unwind().await.map_err(Failure)
}

/// Read a value until `holds` accepts it.
///
/// # Panics
/// Panics with the last value if it is not accepted in time.
pub async fn poll<T: Debug>(
    timeout: Duration,
    expected: &str,
    mut read: impl AsyncFnMut() -> T,
    holds: impl Fn(&T) -> bool,
) {
    let deadline = Instant::now() + timeout;
    loop {
        let value = read().await;
        if holds(&value) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "expected {expected} within {timeout:?}, the last value was {value:?}"
        );
        pause(POLL_INTERVAL).await;
    }
}

pub async fn pause(duration: Duration) {
    tokio::time::sleep(duration).await;
}

/// A number of milliseconds, as JavaScript gives its durations.
pub fn ms(milliseconds: f64) -> Duration {
    Duration::from_secs_f64((milliseconds / 1000.).max(0.))
}

/// The milliseconds since 1970, `Date.now()`.
pub fn now() -> f64 {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is set before 1970");
    elapsed.as_millis() as f64
}

/// `locator`, with a timeout of its own only if there is one.
pub fn within(locator: MobileLocator<'_>, timeout: Option<f64>) -> MobileLocator<'_> {
    match timeout {
        Some(timeout) => locator.timeout(ms(timeout)),
        None => locator,
    }
}

/// The direction a test names as `up`, `down`, `left` or `right`, or down if it names none.
///
/// # Panics
/// Panics if it is another word.
pub fn direction(name: Option<&str>) -> Direction {
    match name {
        None | Some("down") => Direction::Down,
        Some("up") => Direction::Up,
        Some("left") => Direction::Left,
        Some("right") => Direction::Right,
        Some(other) => panic!("{other:?} is not a direction"),
    }
}

/// Scroll the screen once.
pub async fn scroll<S>(mobile: &Mobile<S>, direction: Direction) {
    let name = match direction {
        Direction::Up => "up",
        Direction::Down => "down",
        Direction::Left => "left",
        Direction::Right => "right",
    };
    mobile.agent_device(&["scroll", name]).await;
}

/// Scroll once inside `area`, over half of it.
pub async fn scroll_inside<S>(mobile: &Mobile<S>, area: &MobileLocator<'_>, direction: Direction) {
    let area = area.frame().await;
    let (x, y) = (area.x + area.width / 2., area.y + area.height / 2.);
    let (dx, dy) = match direction {
        Direction::Down => (0., area.height / 4.),
        Direction::Up => (0., -area.height / 4.),
        Direction::Right => (area.width / 4., 0.),
        Direction::Left => (-area.width / 4., 0.),
    };
    swipe(mobile, (x + dx, y + dy), (x - dx, y - dy)).await;
}

/// Move a finger from one point of the screen to another.
pub async fn swipe<S>(mobile: &Mobile<S>, from: (f64, f64), to: (f64, f64)) {
    let points = [from.0, from.1, to.0, to.1].map(|point| point.to_string());
    let [x1, y1, x2, y2] = &points;
    mobile.agent_device(&["swipe", x1, y1, x2, y2]).await;
}

/// Tap a point of the screen.
pub async fn tap_at<S>(mobile: &Mobile<S>, x: f64, y: f64) {
    mobile
        .agent_device(&["press", &x.to_string(), &y.to_string()])
        .await;
}

/// Tap a point of `locator`, counted from its top left corner.
pub async fn tap_inside<S>(mobile: &Mobile<S>, locator: &MobileLocator<'_>, x: f64, y: f64) {
    let frame = locator.frame().await;
    tap_at(mobile, frame.x + x, frame.y + y).await;
}

/// Hide the keyboard: with its own key, or, as an iPhone's has none, with a short drag in the
/// middle of the screen, as a user does.
///
/// # Panics
/// Panics if the keyboard is still there.
pub async fn dismiss_keyboard<S>(mobile: &Mobile<S>) {
    if attempt(mobile.agent_device(&["keyboard", "dismiss"]))
        .await
        .is_ok()
    {
        return;
    }
    // The key is not there either when there is no keyboard.
    let Some((width, height)) = keyboard(mobile).await else {
        return;
    };
    let center = (width / 2., height / 2.);
    for to in [
        (center.0 - width * KEYBOARD_DRAG, center.1),
        (center.0, center.1 - height * KEYBOARD_DRAG),
    ] {
        swipe(mobile, center, to).await;
        if keyboard(mobile).await.is_none() {
            return;
        }
    }
    panic!("the keyboard is still there after two drags in the middle of the screen");
}

/// The size of the screen, if it shows the keyboard.
async fn keyboard<S>(mobile: &Mobile<S>) -> Option<(f64, f64)> {
    let screen = mobile.agent_device(&["snapshot", "--force-full"]).await;
    keyboard_in(&screen)
}

fn keyboard_in(screen: &serde_json::Value) -> Option<(f64, f64)> {
    let nodes = screen["nodes"].as_array()?;
    let shown = nodes.iter().any(|node| {
        let kind = node["type"].as_str().unwrap_or_default();
        kind.eq_ignore_ascii_case("keyboard") || kind.eq_ignore_ascii_case("key")
    });
    let extent = |start: &str, length: &str| {
        nodes
            .iter()
            .filter_map(|node| Some(node["rect"][start].as_f64()? + node["rect"][length].as_f64()?))
            .fold(0., f64::max)
    };
    shown.then(|| (extent("x", "width"), extent("y", "height")))
}

/// The text of each element there is now, in order.
pub async fn texts(locator: &MobileLocator<'_>) -> Vec<String> {
    let mut texts = Vec::new();
    for position in 0..locator.count().await {
        texts.push(locator.nth(position).text().await);
    }
    texts
}

/// Open a link of the app, such as `shop://orders/42`.
pub async fn open_link<S>(mobile: &Mobile<S>, url: &str) {
    mobile.agent_device(&["open", url]).await;
}

/// Where a test asks its project for data, in the server of either backend.
const DATA_PATH: &str = "/api/laravel-testing/data";

thread_local! {
    // Each test runs on a thread of its own, with its server.
    static SERVER: RefCell<Option<Server>> = const { RefCell::new(None) };
}

#[derive(Clone)]
struct Server {
    http: reqwest::Client,
    url: String,
    case_id: Option<String>,
}

/// Point [`data`] to the server of the test that starts.
pub(crate) fn serve(url: &str, case_id: Option<&str>) {
    let server = Server {
        http: crate::http_client(),
        url: url.trim_end_matches('/').to_owned(),
        case_id: case_id.map(str::to_owned),
    };
    SERVER.set(Some(server));
}

/// What a test makes and reads without the app. The project answers each call: the PHP backend with
/// the methods of `tests/mobile-data.php`, and the Rust one with [`answer_data`].
#[derive(Clone)]
pub struct Data(Server);

impl Debug for Data {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_tuple("Data").field(&self.0.url).finish()
    }
}

/// The data of the test that is running.
///
/// # Panics
/// Panics outside a `laravel_test`.
pub fn data() -> Data {
    Data(SERVER.with_borrow(|server| server.clone().expect("data() needs a running test")))
}

impl Data {
    /// Call `method` of the project with `args`, a list.
    ///
    /// # Panics
    /// Panics if the project has no such method, if it fails, or if it gives something else.
    pub async fn call<T: DeserializeOwned>(&self, method: &str, args: Value) -> T {
        let Server { http, url, case_id } = &self.0;
        let mut request = http
            .post(format!("{url}{DATA_PATH}"))
            .header("accept", "application/json")
            .header("content-type", "application/json")
            .body(json!({"method": method, "args": whole(args)}).to_string());
        if let Some(id) = case_id {
            request = request.header("x-laravel-test-case", id);
        }
        let response = request
            .send()
            .await
            .unwrap_or_else(|error| panic!("cannot ask for {method}: {error}"));
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        assert!(status.is_success(), "{method} answered {status}: {body}");
        let mut answer: Value = serde_json::from_str(&body)
            .unwrap_or_else(|error| panic!("{method} did not answer JSON, {error}: {body}"));
        let value = answer
            .get_mut("value")
            .unwrap_or_else(|| panic!("{method} answered without a value: {body}"))
            .take();
        serde_json::from_value(value)
            .unwrap_or_else(|error| panic!("{method} gave another kind of value, {error}: {body}"))
    }
}

/// Numbers without decimals travel without them, as JavaScript writes them.
fn whole(value: Value) -> Value {
    match value {
        Value::Number(number) => match number.as_f64() {
            Some(float) if number.is_f64() && float.fract() == 0. && float.abs() < 9e15 => {
                json!(float as i64)
            }
            _ => Value::Number(number),
        },
        Value::Array(list) => list.into_iter().map(whole).collect(),
        Value::Object(fields) => fields.into_iter().map(|(k, v)| (k, whole(v))).collect(),
        other => other,
    }
}

/// Make what a test starts from, which another test of the original suite left behind.
///
/// # Panics
/// Panics as [`Data::call`].
pub async fn given(scene: &str) {
    data().call::<serde::de::IgnoredAny>(scene, json!([])).await;
}

/// Answer the calls of [`Data`] in the Rust application under test, inside its `routing.api`. `answer`
/// takes the name of the method and its arguments, and gives `None` for a method it doesn't have.
pub fn answer_data<F>(
    route: &mut Router,
    answer: impl Fn(String, Vec<Value>) -> F + Clone + Send + Sync + 'static,
) where
    F: Future<Output = laravel::Result<Option<Value>>> + Send + 'static,
{
    use axum::{Json, http::StatusCode, response::IntoResponse};
    #[derive(serde::Deserialize)]
    struct Call {
        method: String,
        args: Vec<Value>,
    }
    route.post("/laravel-testing/data", move |Json(call): Json<Call>| {
        let answer = answer.clone();
        async move {
            let Call { method, args } = call;
            match answer(method.clone(), args).await {
                Ok(Some(value)) => Json(json!({ "value": value })).into_response(),
                Ok(None) => {
                    let missing = format!("the application's data has no {method}");
                    (StatusCode::NOT_FOUND, missing).into_response()
                }
                Err(error) => {
                    (StatusCode::INTERNAL_SERVER_ERROR, format!("{error:?}")).into_response()
                }
            }
        }
    });
}

/// `String(value ?? missing)`, of a value of unknown type.
///
/// # Panics
/// Panics if it is a list or an object.
pub fn json_text(value: &Value, missing: &str) -> String {
    match value {
        Value::Null => missing.to_owned(),
        Value::String(text) => text.clone(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN).to_string(),
        other => panic!("{other} is not a text"),
    }
}

/// `Number(value)`, of a value of unknown type.
pub fn json_number(value: &Value) -> f64 {
    match value {
        Value::Number(value) => value.as_f64().unwrap_or(f64::NAN),
        Value::String(text) => number(text),
        Value::Bool(value) => f64::from(u8::from(*value)),
        _ => f64::NAN,
    }
}

/// `new Date().toISOString()`.
pub fn now_iso() -> String {
    let now = laravel::time::Timestamp::from_millisecond(now() as i64).expect("a valid date");
    format!("{now:.3}")
}

/// The values of `list.slice(start, end)`: a negative position counts from the end.
pub fn part<T: Clone>(list: &[T], start: i64, end: Option<i64>) -> Vec<T> {
    let (start, end) = span(list.len(), start, end);
    list.iter()
        .skip(start)
        .take(end.saturating_sub(start))
        .cloned()
        .collect()
}

fn span(length: usize, start: i64, end: Option<i64>) -> (usize, usize) {
    let length = length as i64;
    let at = |position: i64| {
        let from = if position < 0 { length } else { 0 };
        (from + position).clamp(0, length) as usize
    };
    (at(start), end.map_or(length as usize, at))
}

/// A day in this Mac's time zone, `Date`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day(laravel::time::civil::Date);

impl Day {
    pub fn today() -> Self {
        use laravel::time::{Timestamp, tz::TimeZone};
        let now = Timestamp::from_millisecond(now() as i64).expect("today is a valid date");
        Self(TimeZone::system().to_datetime(now).date())
    }
    /// `new Date(year, month, day)`: the month counts from 0, and what goes over the end of a
    /// year or of a month goes on in the next.
    ///
    /// # Panics
    /// Panics outside the years from -9999 to 9999.
    pub fn new(year: f64, month: f64, day: f64) -> Self {
        use laravel::time::{ToSpan, civil};
        let months = year as i64 * 12 + month as i64;
        let first = i16::try_from(months.div_euclid(12))
            .ok()
            .and_then(|year| civil::Date::new(year, months.rem_euclid(12) as i8 + 1, 1).ok());
        let day = first.and_then(|first| first.checked_add((day as i64 - 1).days()).ok());
        Self(day.expect("a date between the years -9999 and 9999"))
    }
    pub fn full_year(self) -> f64 {
        self.0.year().into()
    }
    /// From 0.
    pub fn month(self) -> f64 {
        f64::from(self.0.month()) - 1.
    }
    /// The day of the month.
    pub fn date(self) -> f64 {
        self.0.day().into()
    }
}

/// The text of a `text.slice(start, end)`: a negative position counts from the end.
pub fn slice(text: &str, start: i64, end: Option<i64>) -> String {
    let (start, end) = span(text.chars().count(), start, end);
    text.chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect()
}

/// `text.padStart(length, fill)`.
pub fn pad_start(text: &str, length: usize, fill: &str) -> String {
    let missing = length.saturating_sub(text.chars().count());
    fill.chars()
        .cycle()
        .take(missing)
        .chain(text.chars())
        .collect()
}

/// `Number(text)`.
pub fn number(text: &str) -> f64 {
    match text.trim() {
        "" => 0.,
        text => text.parse().unwrap_or(f64::NAN),
    }
}

/// `Number.parseInt(text, 10)`.
pub fn parse_int(text: &str) -> f64 {
    let text = text.trim_start();
    let digits = text.trim_start_matches(['-', '+']);
    let end = digits
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(digits.len());
    let sign = if text.starts_with('-') { -1. } else { 1. };
    digits[..end]
        .parse::<f64>()
        .map_or(f64::NAN, |value| sign * value)
}

/// A regular expression the translator has already checked, or one a test builds.
///
/// # Panics
/// Panics if it is not valid.
pub fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap_or_else(|error| panic!("{error}"))
}

/// What the group of `regex` takes of `text`, or all of it for the group 0.
pub fn capture(regex: &Regex, text: &str, group: usize) -> Option<String> {
    Some(regex.captures(text)?.get(group)?.as_str().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cut_and_filled_as_in_javascript() {
        assert_eq!(slice("1734890000123", -6, None), "000123");
        assert_eq!(slice("1250", 0, Some(-2)), "12");
        assert_eq!(slice("5", 0, Some(-2)), "");
        assert_eq!(slice("año", 1, Some(9)), "ño");
        assert_eq!(slice("abc", 2, Some(1)), "");
        assert_eq!(pad_start("7", 2, "0"), "07");
        assert_eq!(pad_start("2026", 2, "0"), "2026");
    }

    #[test]
    fn text_is_read_as_a_number_as_in_javascript() {
        assert_eq!(number(" 12.5 "), 12.5);
        assert_eq!(number(""), 0.);
        assert!(number("12 o'clock").is_nan());
        assert_eq!(parse_int("12 o'clock"), 12.);
        assert_eq!(parse_int("-3"), -3.);
        assert!(parse_int("o'clock").is_nan());
        // Text shows a whole number without decimals.
        assert_eq!((parse_int("7") + 1.).to_string(), "8");
    }

    #[test]
    fn data_is_read_as_in_javascript() {
        let row = json!({"name": "Silla", "total": "12.50", "units": 3, "paid": null});
        assert_eq!(json_text(&row["name"], ""), "Silla");
        assert_eq!(json_text(&row["units"], ""), "3");
        assert_eq!(json_text(&row["paid"], "no"), "no");
        assert_eq!(json_text(&row["other"]["field"], ""), "");
        assert_eq!(json_number(&row["total"]), 12.5);
        assert!(json_number(&row["other"]).is_nan());
        assert_eq!(part(&[1, 2, 3], 0, Some(2)), [1, 2]);
        assert_eq!(part(&[1, 2, 3], -1, None), [3]);
        assert_eq!(
            whole(json!([12.0, 0.5, {"n": 3.0}])).to_string(),
            r#"[12,0.5,{"n":3}]"#
        );
        let now = now_iso();
        assert!(now.len() == 24 && now.ends_with('Z'), "{now}");
    }

    #[test]
    fn a_day_goes_over_the_end_of_the_month_and_of_the_year() {
        let day = Day::new(2026., 13., 30.);
        assert_eq!((day.full_year(), day.month(), day.date()), (2027., 2., 2.));
        let day = Day::new(2026., 0., 0.);
        assert_eq!(
            (day.full_year(), day.month(), day.date()),
            (2025., 11., 31.)
        );
    }

    #[test]
    fn the_keyboard_is_found_in_a_snapshot() {
        let rect = serde_json::json!({"x": 0, "y": 0, "width": 402, "height": 874});
        let mut screen = serde_json::json!({"nodes": [{"type": "Application", "rect": rect}]});
        assert_eq!(keyboard_in(&screen), None);
        let key = serde_json::json!({"type": "Key", "rect": {"x": 5, "y": 700, "width": 30, "height": 40}});
        screen["nodes"].as_array_mut().unwrap().push(key);
        assert_eq!(keyboard_in(&screen), Some((402., 874.)));
    }

    #[tokio::test]
    async fn a_failed_step_is_caught_with_its_message() {
        let failure = attempt(async { panic!("{} elements match", 0) })
            .await
            .unwrap_err();
        assert!(failure.is_not_found());
        assert_eq!(attempt(async { 3 }).await.unwrap(), 3);
        let again = attempt(async { failure.resume() }).await;
        assert_eq!(again.unwrap_err().message(), "0 elements match");
    }

    #[tokio::test]
    async fn a_poll_reads_until_the_value_is_accepted() {
        let mut reads = 0;
        let read = async || {
            reads += 1;
            reads
        };
        poll(ms(5_000.), "3", read, |value| *value == 3).await;
        assert_eq!(reads, 3);
        let never = attempt(poll(ms(0.), "true", async || false, |value| *value)).await;
        assert!(never.unwrap_err().message().starts_with("expected true"));
    }
}
