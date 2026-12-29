//! The application behind a bridge: a case sends the frames that migration/unit/runtime.rs sends to PHP, and gets the
//! same answers. Two ways in: a C ABI for a client in the same process, and a Unix socket (src/main.rs).
//!
//! PHP gives a step a number, for the closure that the translator copied to bindings.php. An application in Rust has no
//! such closures, so the step has a name and the host has to know it. That is the main difference between them.
mod app;
#[allow(dead_code, unused, clippy::all)]
#[path = "../../../../migration/unit/runtime.rs"]
mod runtime;

use app::Account;
use laravel::testing::prelude::*;
use laravel_testing::TestApp;
use laravel_testing::direct;
pub use runtime::Value;
use runtime::Value::*;
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError, mpsc as sync};
use tokio::sync::mpsc;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// One case: its own thread, runtime, application and database transaction.
pub struct Case {
    requests: mpsc::UnboundedSender<String>,
    answers: sync::Receiver<String>,
    thread: std::thread::JoinHandle<()>,
}

impl Case {
    pub fn start() -> Self {
        let (requests, inbox) = mpsc::unbounded_channel();
        let (outbox, answers) = sync::channel();
        let thread = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");
            let inbox = std::cell::RefCell::new(inbox);
            runtime.block_on(laravel_testing::run_rust(
                app::application,
                async |browser| {
                    serve(browser, &mut inbox.borrow_mut(), &outbox).await;
                },
            ));
        });
        Self {
            requests,
            answers,
            thread,
        }
    }

    pub fn request(&self, frame: &str) -> String {
        let sent = self.requests.send(frame.to_owned());
        sent.ok()
            .and_then(|()| self.answers.recv().ok())
            .unwrap_or_else(|| failure("the case is over"))
    }

    pub fn finish(self) -> bool {
        drop(self.requests);
        self.thread.join().is_ok()
    }
}

/// `! ` with the classes, the message and the object, as PHP answers an exception.
fn failure(message: &str) -> String {
    let mut out = String::from("! ");
    Array(vec![(Int(0), runtime::text("Exception"))]).encode(&mut out);
    runtime::text(message).encode(&mut out);
    Null.encode(&mut out);
    out.push('\n');
    out
}

async fn serve(
    browser: TestApp,
    inbox: &mut mpsc::UnboundedReceiver<String>,
    outbox: &sync::Sender<String>,
) {
    use futures_core::FutureExt;
    let browser = direct::TestApp::new(browser);
    app::migrate().await.expect("the tables of the application");
    let mut state = State::default();
    while let Some(frame) = inbox.recv().await {
        let step = AssertUnwindSafe(step(&browser, &mut state, &frame));
        let answer = match step.catch_unwind().await {
            Ok(Ok(value)) => {
                let mut line = String::new();
                value.encode(&mut line);
                line.push('\n');
                line
            }
            Ok(Err(error)) => failure(&error.to_string()),
            // The assertions of the browser and of the framework panic. The case goes on, as after an exception.
            Err(panic) => failure(
                panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("panicked"),
            ),
        };
        if outbox.send(answer).is_err() {
            break;
        }
    }
}

/// `catch_unwind` of a future, without another dependency.
mod futures_core {
    use super::*;
    use std::future::Future;
    use std::task::Poll;
    pub trait FutureExt: Future + Sized {
        async fn catch_unwind(self) -> std::thread::Result<Self::Output> {
            let mut future = std::pin::pin!(self);
            std::future::poll_fn(|cx| {
                match catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(cx))) {
                    Ok(Poll::Pending) => Poll::Pending,
                    Ok(Poll::Ready(value)) => Poll::Ready(Ok(value)),
                    Err(panic) => Poll::Ready(Err(panic)),
                }
            })
            .await
        }
    }
    impl<F: Future> FutureExt for F {}
}

#[derive(Default)]
struct State {
    // The key: a later update of the row is of this user too, as with the model of PHP.
    user: Option<i64>,
    page: Option<direct::Page>,
}

fn from_json(json: serde_json::Value) -> Value {
    use serde_json::Value as J;
    match json {
        J::Null => Null,
        J::Bool(b) => Bool(b),
        J::Number(n) => n
            .as_i64()
            .map_or_else(|| Float(n.as_f64().unwrap_or(f64::NAN)), Int),
        J::String(s) => runtime::text(&s),
        J::Array(items) => Array(
            items
                .into_iter()
                .enumerate()
                .map(|(i, item)| (Int(i as i64), from_json(item)))
                .collect(),
        ),
        J::Object(items) => Array(
            items
                .into_iter()
                .map(|(key, item)| (runtime::text(&key), from_json(item)))
                .collect(),
        ),
    }
}

async fn step(browser: &direct::TestApp, state: &mut State, frame: &str) -> Result<Value> {
    use laravel::model::{Model, create, update};
    let mut words = frame.trim_end().split(' ').peekable();
    let name = words.next().ok_or("an empty frame")?;
    let mut args = Vec::new();
    while words.peek().is_some() {
        args.push(Value::decode(&mut words, 0)?);
    }
    let string = |at: usize| -> Result<String> {
        match args.get(at) {
            Some(Text(bytes)) => Ok(String::from_utf8(bytes.clone())?),
            other => Err(format!("{name}: expected a text at {at}, got {other:?}").into()),
        }
    };
    let id = |at: usize| match args.get(at) {
        Some(Int(id)) => Ok(*id),
        _ => Err(format!("{name}: expected a key at {at}")),
    };
    let account = |row: &Account| from_json(serde_json::json!({ "id": row.id, "name": row.name }));
    let page = || state.page.as_ref().ok_or("no page is open");
    Ok(match name {
        // Factories, models and rows.
        "factory" => account(&app::said(
            create!(Account::factory() { name: string(0)? }).await,
        )?),
        "update" => {
            let mut row = app::said(Account::find_or_fail(id(0)?).await)?;
            app::said(update!(row { name: string(1)? }).await)?;
            account(&row)
        }
        "fresh" => account(&app::said(Account::find_or_fail(id(0)?).await)?),
        "count" => Int(app::said(Account::query().count().await)? as i64),
        // The signed in user and requests.
        "acting_as" => {
            state.user = Some(id(0)?);
            Null
        }
        "get_json" => {
            let app = app::current();
            let request = app.get(&string(0)?).header("Accept", "application/json");
            let response = match state.user {
                Some(key) => {
                    request
                        .acting_as(&app::said(Account::find_or_fail(key).await)?)
                        .await
                }
                None => request.await,
            };
            let body = serde_json::from_str(&response.text()).unwrap_or(serde_json::Value::Null);
            Array(vec![
                (
                    runtime::text("status"),
                    Int(response.status().as_u16().into()),
                ),
                (runtime::text("json"), from_json(body)),
            ])
        }
        // The clock of the application.
        "travel" => {
            app::current().travel(std::time::Duration::from_secs(id(0)? as u64));
            Null
        }
        "now" => Int(laravel::now().timestamp().as_second()),
        // The page.
        "visit" => {
            // The direct engine has one tab for each test.
            match &state.page {
                Some(page) => drop(page.visit(&string(0)?).await),
                None => state.page = Some(browser.visit(&string(0)?).await),
            }
            Null
        }
        "press" => {
            page()?.press(&string(0)?).await;
            Null
        }
        "click_text" => {
            let tab = page()?.playwright().clone();
            tab.get_by_text(&string(0)?, false)
                .first()
                .click(None)
                .await?;
            Null
        }
        "text" => runtime::text(&page()?.text(&string(0)?).await),
        "see" => {
            page()?.assert_see(&string(0)?).await;
            Null
        }
        "path" => {
            page()?.assert_path(&string(0)?).await;
            Null
        }
        _ => return Err(format!("the host has no step {name}").into()),
    })
}

/// A client of the socket: one connection is one case.
pub fn serve_stream(reader: impl BufRead, mut writer: impl Write) {
    let case = Case::start();
    for line in reader.lines().map_while(std::result::Result::ok) {
        if writer.write_all(case.request(&line).as_bytes()).is_err() {
            break;
        }
    }
    case.finish();
}

// The C ABI. The caller owns both buffers. The host keeps an answer that does not fit until `bridge_answer` takes it.
static CASES: Mutex<Option<HashMap<u64, (Case, String)>>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);

fn with_cases<T>(work: impl FnOnce(&mut HashMap<u64, (Case, String)>) -> T) -> T {
    work(
        CASES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_default(),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn bridge_open() -> u64 {
    // A panic must not cross into another language: it would abort the process.
    catch_unwind(|| {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        with_cases(|all| all.insert(id, (Case::start(), String::new())));
        id
    })
    .unwrap_or(0)
}

/// The length of the answer, or -1.
///
/// # Safety
/// `frame` has `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bridge_request(id: u64, frame: *const u8, len: usize) -> i64 {
    // SAFETY: the caller promises it, and nothing keeps the slice after this call.
    let frame = unsafe { std::slice::from_raw_parts(frame, len) };
    catch_unwind(AssertUnwindSafe(|| {
        let frame = std::str::from_utf8(frame).ok()?;
        // The case leaves the table while it works, so that others go on.
        let (case, _) = with_cases(|all| all.remove(&id))?;
        let answer = case.request(frame);
        let size = answer.len() as i64;
        with_cases(|all| all.insert(id, (case, answer)));
        Some(size)
    }))
    .ok()
    .flatten()
    .unwrap_or(-1)
}

/// Copies the last answer.
///
/// # Safety
/// `out` has room for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bridge_answer(id: u64, out: *mut u8, len: usize) -> i64 {
    with_cases(|all| match all.get(&id) {
        Some((_, answer)) if answer.len() <= len => {
            // SAFETY: the answer fits, and the two buffers are apart.
            unsafe { std::ptr::copy_nonoverlapping(answer.as_ptr(), out, answer.len()) };
            answer.len() as i64
        }
        _ => -1,
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn bridge_close(id: u64) -> i32 {
    catch_unwind(|| {
        with_cases(|all| all.remove(&id))
            .is_some_and(|(case, _)| case.finish())
            .into()
    })
    .unwrap_or(0)
}
