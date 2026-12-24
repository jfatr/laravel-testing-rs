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
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// As long as an action of the app waits.
const SETTLED_TIMEOUT: Duration = Duration::from_secs(10);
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

/// What laravel-browser-rs writes between the step and the reason, in `src/mobile/locator.rs`.
const FAILED: &str = " failed in the app: ";
/// Its reasons when no element matches, in `src/mobile/screen.rs` and in `scroll_until_visible`.
const NOT_FOUND: [&str; 2] = ["nothing on the screen matches", "0 elements match"];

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
    /// Whether an action or a reading failed because the screen never showed the element. An
    /// assertion that fails is another thing, as in the original.
    pub fn is_not_found(&self) -> bool {
        self.message()
            .split_once(FAILED)
            .is_some_and(|(step, reason)| {
                !step.starts_with("assert_")
                    && NOT_FOUND.iter().any(|text| reason.starts_with(text))
            })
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

/// Read a value every `interval` until `holds` accepts it. The first reading takes what it needs, and
/// the others only what is left of `timeout`.
///
/// # Panics
/// Panics with the last value if it is not accepted in time.
pub async fn poll<T: Debug>(
    timeout: Duration,
    interval: Duration,
    expected: &str,
    mut read: impl AsyncFnMut() -> T,
    holds: impl Fn(&T) -> bool,
) {
    let deadline = tokio::time::Instant::now() + timeout;
    let mut value = read().await;
    while !holds(&value) {
        let next = async {
            pause(interval).await;
            // A reading that is ready at once would be taken after the deadline.
            if tokio::time::Instant::now() >= deadline {
                return None;
            }
            Some(read().await)
        };
        match tokio::time::timeout_at(deadline, next).await {
            Ok(Some(next)) => value = next,
            _ => panic!("expected {expected} within {timeout:?}, the last value was {value:?}"),
        }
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

/// Scroll once inside `area`, over a `share` of it.
pub async fn scroll_inside<S>(
    mobile: &Mobile<S>,
    area: &MobileLocator<'_>,
    direction: Direction,
    share: f64,
) {
    let (from, to) = stroke(area.frame().await, direction, share);
    swipe(mobile, from, to).await;
}

/// The way of a finger through the middle of `area`: to see what is below, it goes up.
fn stroke(area: Frame, direction: Direction, share: f64) -> ((f64, f64), (f64, f64)) {
    let (x, y) = (area.x + area.width / 2., area.y + area.height / 2.);
    let (width, height) = (area.width * share / 2., area.height * share / 2.);
    let (dx, dy) = match direction {
        Direction::Down => (0., height),
        Direction::Up => (0., -height),
        Direction::Right => (width, 0.),
        Direction::Left => (-width, 0.),
    };
    ((x + dx, y + dy), (x - dx, y - dy))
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
    if !shown {
        return None;
    }
    // The first one is the application. The others may be out of the screen.
    let rect = &nodes.first()?["rect"];
    let end = |start: &str, length: &str| Some(rect[start].as_f64()? + rect[length].as_f64()?);
    Some((end("x", "width")?, end("y", "height")?))
}

/// The text of each element there is now, in order.
///
/// # Panics
/// Panics if they don't stop changing in time.
pub async fn texts(locator: &MobileLocator<'_>) -> Vec<String> {
    settled(async || {
        attempt(async {
            let mut texts = Vec::new();
            for position in 0..locator.count().await {
                let one = locator.nth(position).timeout(Duration::ZERO);
                texts.push(one.text().await);
            }
            texts
        })
        .await
    })
    .await
}

/// A list whose elements are read one by one, each from the screen of its moment: two readings
/// that agree are of one screen.
async fn settled(mut read: impl AsyncFnMut() -> Result<Vec<String>, Failure>) -> Vec<String> {
    let deadline = Instant::now() + SETTLED_TIMEOUT;
    let mut before = None;
    loop {
        let now = read().await;
        match (&before, &now) {
            (_, Ok(texts)) if texts.len() < 2 => return now.unwrap_or_default(),
            (Some(Ok(texts)), Ok(same)) if texts == same => return now.unwrap_or_default(),
            _ => {}
        }
        if let Some(before) = &before {
            assert!(
                Instant::now() < deadline,
                "the elements kept changing for {SETTLED_TIMEOUT:?}: {before:?}, then {now:?}"
            );
        }
        before = Some(now);
    }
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
    // Most tests never ask for data.
    http: Arc<OnceLock<reqwest::Client>>,
    url: String,
    case_id: Option<String>,
}

/// Point [`data`] to the server of the test that starts.
pub(crate) fn serve(url: &str, case_id: Option<&str>) {
    let server = Server {
        http: Arc::default(),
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
            .get_or_init(|| crate::http_client(url))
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

/// `value ?? text`, of a value of unknown type. JSON has null where JavaScript has undefined.
pub fn json_or(value: &Value, text: &str) -> Value {
    if value.is_null() {
        Value::from(text)
    } else {
        value.clone()
    }
}

/// `String(value)`, of a value of unknown type.
///
/// # Panics
/// Panics if it is a list or an object.
pub fn json_text(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::String(text) => text.clone(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN).to_string(),
        other => panic!("{other} is not a text"),
    }
}

/// `Number(value)`, of a value of unknown type, or of one that isn't there.
pub fn json_number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Null) => 0.,
        Some(Value::Number(value)) => value.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(text)) => number(text),
        Some(Value::Bool(value)) => f64::from(u8::from(*value)),
        _ => f64::NAN,
    }
}

/// `new Date().toISOString()`.
pub fn now_iso() -> String {
    let now = laravel::time::Timestamp::from_millisecond(now() as i64).expect("a valid date");
    format!("{now:.3}")
}

/// The value at a position of a list, if there is one: not before the first, nor between two.
pub fn at<T>(list: &[T], position: f64) -> Option<&T> {
    list.get(counted(position)?)
}

/// A number that is a position or a count. Any other stops the test, as Rust would make it 0.
#[track_caller]
pub fn position(number: f64) -> usize {
    counted(number).unwrap_or_else(|| panic!("{number} is not a position or a count"))
}

fn counted(number: f64) -> Option<usize> {
    (number >= 0.0 && number.fract() == 0.0).then_some(number as usize)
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
    /// year or of a month goes on in the next. The years from 0 to 99 are those of the 1900s.
    ///
    /// # Panics
    /// Panics outside the years from -9999 to 9999.
    pub fn new(year: f64, month: f64, day: f64) -> Self {
        use laravel::time::{ToSpan, civil};
        let year = year as i64;
        let year = if (0..=99).contains(&year) {
            year + 1900
        } else {
            year
        };
        let months = year * 12 + month as i64;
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

/// The text of a `text.slice(start, end)`: a negative position counts from the end. As in
/// JavaScript, one of the characters out of the first 65,536 counts as two, and half of one is `�`.
pub fn slice(text: &str, start: i64, end: Option<i64>) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&part(&units, start, end))
}

/// `text.padStart(length, fill)`, which counts as [`slice`].
pub fn pad_start(text: &str, length: usize, fill: &str) -> String {
    let missing = length.saturating_sub(text.encode_utf16().count());
    let units: Vec<u16> = fill.encode_utf16().cycle().take(missing).collect();
    String::from_utf16_lossy(&units) + text
}

/// `Math.max()`: a number that is none makes the answer none, where `f64::max` leaves it out.
pub fn greatest(numbers: &[f64]) -> f64 {
    if includes(numbers, f64::NAN) {
        return f64::NAN;
    }
    numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max)
}

/// `Math.min()`, as [`greatest`].
pub fn least(numbers: &[f64]) -> f64 {
    if includes(numbers, f64::NAN) {
        return f64::NAN;
    }
    numbers.iter().copied().fold(f64::INFINITY, f64::min)
}

/// `numbers.includes(number)`, which finds a `NaN` where `==` doesn't.
pub fn includes(numbers: &[f64], number: f64) -> bool {
    numbers.iter().any(|one| same(&[*one], &[number]))
}

/// Whether `expect(one).toEqual(other)`, for which a `NaN` is the same as another.
pub fn same(one: &[f64], other: &[f64]) -> bool {
    let is_same = |(one, other): (&f64, &f64)| one == other || (one.is_nan() && other.is_nan());
    one.len() == other.len() && one.iter().zip(other).all(is_same)
}

/// `number.toFixed(digits)`: an exact half goes away from zero, where `format!` goes to the even digit.
pub fn to_fixed(number: f64, digits: usize) -> String {
    let size = number.abs();
    // Every digit that the number has.
    let exact = format!("{size:.1074}");
    let is_half = exact.split_once('.').is_some_and(|(_, decimals)| {
        decimals[digits.min(decimals.len())..]
            .strip_prefix('5')
            .is_some_and(|rest| rest.bytes().all(|digit| digit == b'0'))
    });
    let mut text = format!("{size:.digits$}");
    // `format!` goes to the even digit, so the one before an exact half that it left has room for one more.
    if is_half && exact.starts_with(&text) {
        let last = text.pop().unwrap_or_default();
        text.push(char::from(last as u8 + 1));
    }
    let sign = if number < 0.0 { "-" } else { "" };
    sign.to_owned() + &text
}

/// `Number(text)`.
pub fn number(text: &str) -> f64 {
    let text = text.trim();
    let radix = match text.get(..2) {
        Some("0x" | "0X") => 16,
        Some("0o" | "0O") => 8,
        Some("0b" | "0B") => 2,
        _ => 10,
    };
    if radix != 10 {
        let (value, rest) = digits(&text[2..], radix);
        return value.filter(|_| rest.is_empty()).unwrap_or(f64::NAN);
    }
    match text {
        "" => 0.,
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        // Rust also reads words, such as `inf`.
        _ if text.contains(|one: char| !one.is_ascii_digit() && !".eE+-".contains(one)) => f64::NAN,
        _ => text.parse().unwrap_or(f64::NAN),
    }
}

/// `Number.parseInt(text, radix)`, with 0 when the test gives none.
pub fn parse_int(text: &str, radix: u32) -> f64 {
    let text = text.trim_start();
    let (sign, text) = match text.strip_prefix('-') {
        Some(text) => (-1., text),
        None => (1., text.strip_prefix('+').unwrap_or(text)),
    };
    let hexadecimal = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"));
    let (text, radix) = match (hexadecimal, radix) {
        (Some(text), 0 | 16) => (text, 16),
        (_, 0) => (text, 10),
        _ => (text, radix),
    };
    digits(text, radix).0.map_or(f64::NAN, |value| sign * value)
}

/// The number that `text` starts with, if it does, and what comes after.
fn digits(text: &str, radix: u32) -> (Option<f64>, &str) {
    let end = text
        .find(|one: char| !one.is_digit(radix))
        .unwrap_or(text.len());
    let (digits, rest) = text.split_at(end);
    let value = digits
        .chars()
        .filter_map(|one| one.to_digit(radix))
        .fold(0., |value, digit| {
            value * f64::from(radix) + f64::from(digit)
        });
    ((!digits.is_empty()).then_some(value), rest)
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
    fn compares_numbers_as_javascript_does() {
        assert_eq!(greatest(&[1.5, -2.0, 1.0]), 1.5);
        assert_eq!(least(&[1.5, -2.0, 1.0]), -2.0);
        assert!(greatest(&[f64::NAN, 100.0]).is_nan());
        assert!(least(&[100.0, f64::NAN]).is_nan());
        assert!(includes(&[1.0, 2.0], 2.0) && !includes(&[1.0, 2.0], f64::NAN));
        assert!(includes(&[1.0, f64::NAN], f64::NAN));
        assert!(same(&[1.0, f64::NAN], &[1.0, f64::NAN]));
        assert!(!same(&[1.0], &[f64::NAN]) && !same(&[1.0], &[1.0, 2.0]));
    }

    #[test]
    fn writes_a_number_with_its_decimals() {
        assert_eq!(to_fixed(2.5 * 1.25, 2), "3.13");
        assert_eq!(to_fixed(12.5 * 0.21, 2), "2.63");
        assert_eq!(to_fixed(0.375, 2), "0.38");
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(to_fixed(0.5, 0), "1");
        assert_eq!(to_fixed(-2.5, 0), "-3");
        assert_eq!(to_fixed(-0.001, 2), "-0.00");
        assert_eq!(to_fixed(-0.0, 2), "0.00");
        assert_eq!(to_fixed(1234.5, 2), "1234.50");
        assert_eq!(to_fixed(9.995, 2), "9.99");
        assert_eq!(to_fixed(999.5, 0), "1000");
        assert_eq!(to_fixed(1005651637275384.4, 2), "1005651637275384.38");
    }

    #[test]
    fn text_is_cut_and_filled_as_in_javascript() {
        assert_eq!(slice("1734890000123", -6, None), "000123");
        assert_eq!(slice("1250", 0, Some(-2)), "12");
        assert_eq!(slice("5", 0, Some(-2)), "");
        assert_eq!(slice("año", 1, Some(9)), "ño");
        assert_eq!(slice("abc", 2, Some(1)), "");
        assert_eq!(pad_start("7", 2, "0"), "07");
        assert_eq!(pad_start("2026", 2, "0"), "2026");
        assert_eq!(pad_start("7", 4, "ab"), "aba7");
        // An emoji counts as two.
        assert_eq!(slice("👍 ok", 3, None), "ok");
        assert_eq!(slice("👍 ok", 0, Some(1)), "�");
        assert_eq!(pad_start("👍", 3, "0"), "0👍");
    }

    #[test]
    fn a_position_that_is_not_in_a_list_gives_nothing() {
        let list = ["a", "b"];
        assert_eq!((at(&list, 0.0), at(&list, 1.0)), (Some(&"a"), Some(&"b")));
        for position in [-1.0, 0.5, 2.0, f64::NAN, f64::INFINITY] {
            assert_eq!(at(&list, position), None, "{position}");
        }
        assert_eq!((position(0.0), position(3.0)), (0, 3));
        for number in [-1.0, 0.5, f64::NAN, f64::INFINITY] {
            assert!(std::panic::catch_unwind(|| position(number)).is_err());
        }
    }

    #[test]
    fn text_is_read_as_a_number_as_in_javascript() {
        assert_eq!(number(" 12.5 "), 12.5);
        assert_eq!(number(""), 0.);
        assert!(number("12 o'clock").is_nan());
        assert_eq!(
            (number("1e3"), number(".5"), number("+7")),
            (1000., 0.5, 7.)
        );
        assert_eq!((number("0x1F"), number("0b11")), (31., 3.));
        assert_eq!(number("-Infinity"), f64::NEG_INFINITY);
        for text in ["inf", "nan", "infinity", "-0x1F", "0x", "0x1G", "1_000"] {
            assert!(number(text).is_nan(), "{text}");
        }
        assert_eq!(parse_int("12 o'clock", 10), 12.);
        assert_eq!(parse_int("-3", 10), -3.);
        assert_eq!((parse_int("ff", 16), parse_int("0xff", 16)), (255., 255.));
        assert_eq!((parse_int("0x1F", 0), parse_int("0x1F", 10)), (31., 0.));
        assert_eq!((parse_int("102", 2), parse_int("010", 0)), (2., 10.));
        for text in ["o'clock", "--3", "+-3", ""] {
            assert!(parse_int(text, 10).is_nan(), "{text}");
        }
        // Text shows a whole number without decimals.
        assert_eq!((parse_int("7", 10) + 1.).to_string(), "8");
    }

    #[test]
    fn data_is_read_as_in_javascript() {
        let row = json!({"name": "Silla", "total": "12.50", "units": 3, "paid": null});
        assert_eq!(json_text(&json_or(&row["name"], "")), "Silla");
        assert_eq!(json_text(&json_or(&row["units"], "")), "3");
        assert_eq!(json_or(&row["paid"], "no"), "no");
        assert_eq!(json_or(&row["other"]["field"], ""), "");
        assert_eq!(json_number(row.get("total")), 12.5);
        assert_eq!(json_number(row.get("paid")), 0.);
        assert!(json_number(row.get("other")).is_nan());
        assert_eq!(json_number(Some(&json_or(&row["other"], "0"))), 0.);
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
        assert_eq!(Day::new(26., 0., 1.).full_year(), 1926.);
        assert_eq!(Day::new(100., 0., 1.).full_year(), 100.);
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
        // A list goes on below the screen, and a drawer waits at its right.
        for (x, y) in [(0, 2400), (402, 0)] {
            let rect = json!({"x": x, "y": y, "width": 402, "height": 80});
            let nodes = screen["nodes"].as_array_mut().unwrap();
            nodes.push(json!({"type": "Other", "rect": rect}));
        }
        assert_eq!(keyboard_in(&screen), Some((402., 874.)));
    }

    #[tokio::test]
    async fn an_element_that_never_came_is_told_from_other_failures() {
        let not_found = async |message: &str| {
            let failure = attempt(async { panic!("{message}") }).await.unwrap_err();
            failure.is_not_found()
        };
        for message in [
            "click on get_by_text(\"Pay\") failed in the app: nothing on the screen matches after 10s",
            "scroll_until_visible on get_by_text(\"Pay\") failed in the app: 0 elements match after 30s",
        ] {
            assert!(not_found(message).await, "{message}");
        }
        for message in [
            "click on get_by_text(\"Pay\") failed in the app: 10 elements match after 10s",
            "assert_visible on get_by_text(\"Pay\") failed in the app: nothing on the screen matches",
            "the app stopped",
        ] {
            assert!(!not_found(message).await, "{message}");
        }
    }

    #[tokio::test]
    async fn a_list_is_read_until_two_readings_agree() {
        let list = |texts: &[&str]| Ok(texts.iter().map(|&text| text.to_owned()).collect());
        let left = attempt(async { panic!("an element left") })
            .await
            .map(|()| vec![]);
        let mut screens = vec![
            list(&["a", "b"]),
            list(&["b", "c"]),
            left,
            list(&["b", "c"]),
            list(&["b", "c"]),
        ]
        .into_iter();
        let texts = settled(async || screens.next().unwrap()).await;
        assert_eq!(texts, ["b", "c"]);
        assert_eq!(screens.len(), 0);
        let mut one = [list(&["a"])].into_iter();
        assert_eq!(settled(async || one.next().unwrap()).await, ["a"]);
    }

    #[tokio::test]
    async fn a_failed_step_is_caught_with_its_message() {
        let failure = attempt(async { panic!("{} left", 2) }).await.unwrap_err();
        assert_eq!(attempt(async { 3 }).await.unwrap(), 3);
        let again = attempt(async { failure.resume() }).await;
        assert_eq!(again.unwrap_err().message(), "2 left");
    }

    #[tokio::test]
    async fn a_poll_reads_until_the_value_is_accepted() {
        let mut reads = 0;
        let read = async || {
            reads += 1;
            reads
        };
        poll(ms(5_000.), ms(1.), "3", read, |value| *value == 3).await;
        assert_eq!(reads, 3);
        let never = attempt(poll(ms(0.), ms(1.), "true", async || false, |value| *value)).await;
        assert!(never.unwrap_err().message().starts_with("expected true"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_poll_takes_no_value_after_its_deadline() {
        // Each reading takes a time, and the last one gives what the test waits for.
        let ends = async |timeout: f64, interval: f64, readings: &[f64]| {
            let mut left = readings.iter();
            let read = async || {
                pause(ms(*left.next().unwrap())).await;
                left.len() == 0
            };
            let accepted = |value: &bool| *value;
            attempt(poll(ms(timeout), ms(interval), "true", read, accepted))
                .await
                .is_ok()
        };
        assert!(ends(1_000., 300., &[0., 0., 0., 0.]).await);
        // It waits for the whole interval, though it ends after the deadline.
        assert!(!ends(50., 100., &[0., 0.]).await);
        assert!(!ends(100., 50., &[0., 80.]).await);
        // The first reading can take longer than all the wait.
        assert!(ends(50., 10., &[5_000.]).await);
    }

    #[test]
    fn a_finger_goes_over_a_share_of_the_element() {
        let area = Frame {
            x: 10.,
            y: 100.,
            width: 200.,
            height: 400.,
        };
        let down = stroke(area, Direction::Down, 0.5);
        assert_eq!(down, ((110., 400.), (110., 200.)));
        let left = stroke(area, Direction::Left, 0.25);
        assert_eq!(left, ((85., 300.), (135., 300.)));
    }
}
