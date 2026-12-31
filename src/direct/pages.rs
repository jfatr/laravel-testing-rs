//! The pages that PHP holds, on the direct engine: what `migration/unit/page.cjs` does through Node and
//! Playwright, with the same lines of JSON on the same kind of socket, served by this process.
//!
//! What a call can't do here has no answer: the case is over, whatever PHP makes of it. Before any page of the
//! case is open, [`run_case`] begins it again on Playwright. After that the pages may have written something that
//! a second run would write again, so the case fails, and says how to run it on Playwright. A case that fails for
//! any other reason isn't run again.
use std::cell::RefCell;
use std::os::unix::net::UnixListener;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use laravel_browser::direct::{Browser, Context};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::UnixStream;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

mod checks;
mod locators;
mod value;
mod visit;

use super::chosen;
use value::quoted;
use visit::{Failure, Visit};

/// For what a browser that stopped answering would hold for ever.
const LIMIT: Duration = Duration::from_secs(10);

/// What the cases of this process share.
struct Host {
    runtime: tokio::runtime::Handle,
    /// The browsers that no page has. Each may still be starting, or forgetting the page before.
    idle: Mutex<Vec<JoinHandle<Option<Idle>>>>,
}

/// A browser, and a page of it that no test sees: see [`empty_clipboard`].
struct Idle {
    browser: Browser,
    blank: Option<Context>,
}

/// The host of this process, or `None` when it can't have one.
fn host() -> Option<&'static Host> {
    static HOST: OnceLock<Option<Host>> = OnceLock::new();
    HOST.get_or_init(|| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()?;
        let handle = runtime.handle().clone();
        std::thread::Builder::new()
            .name("pages".into())
            .spawn(move || runtime.block_on(std::future::pending::<()>()))
            .ok()?;
        // While PHP boots the application of the first case.
        let first = handle.spawn(async { launch().await.ok() });
        Some(Host {
            runtime: handle,
            idle: Mutex::new(vec![first]),
        })
    })
    .as_ref()
}

async fn launch() -> Result<Idle, laravel_browser::direct::Error> {
    Ok(Idle {
        browser: chosen::launch().await?,
        blank: None,
    })
}

impl Host {
    /// A browser that no other page has at this time.
    async fn take(&self) -> Result<Idle, laravel_browser::direct::Error> {
        loop {
            let last = self.idle().pop();
            let Some(last) = last else {
                return launch().await;
            };
            if let Ok(Some(idle)) = last.await
                && idle.browser.is_running()
            {
                return Ok(idle);
            }
        }
    }

    /// Close a page and lend its browser again. This waits for the page, and for nothing else.
    async fn give(&self, idle: Idle, context: Option<Context>) {
        if let Some(context) = context {
            match tokio::time::timeout(LIMIT, context.close_and_wait()).await {
                Ok(Ok(())) => {}
                // Without its last handle the browser quits.
                _ => return,
            }
        }
        let emptied = self.runtime.spawn(async move {
            match tokio::time::timeout(LIMIT, empty_clipboard(idle)).await {
                Ok(Ok(idle)) => Some(idle),
                _ => None,
            }
        });
        self.idle().push(emptied);
    }

    fn idle(&self) -> std::sync::MutexGuard<'_, Vec<JoinHandle<Option<Idle>>>> {
        self.idle.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The contexts of a browser share its clipboard, which a paste reads without a permission. An empty copy of a
/// page that no test sees leaves nothing in it.
async fn empty_clipboard(mut idle: Idle) -> Result<Idle, laravel_browser::direct::Error> {
    let blank = match idle.blank.take() {
        Some(blank) => blank,
        None => idle.browser.context("").await?,
    };
    let emptied = blank
        .page()
        .evaluate(
            "() => { addEventListener('copy', event => { event.preventDefault(); \
             event.clipboardData.setData('text/plain', '') }, {once: true}); return document.execCommand('copy') }",
            None,
        )
        .await?;
    if emptied != true {
        return Err(laravel_browser::direct::Error::Closed(
            "its clipboard is not empty".into(),
        ));
    }
    idle.blank = Some(blank);
    Ok(idle)
}

/// A case that runs on the direct engine.
#[derive(Default)]
struct Case {
    /// The first thing it asked for that isn't here.
    lacks: Mutex<Option<String>>,
    /// Whether the application may have answered a page.
    has_opened: AtomicBool,
    /// A page acquired Blood Browser. Opening the socket alone does not count.
    used_blood: AtomicBool,
    listeners: Mutex<Vec<JoinHandle<()>>>,
}

impl Case {
    fn lacks(&self) -> Option<String> {
        let lacks = self.lacks.lock();
        lacks.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

thread_local! {
    static CASE: RefCell<Option<Arc<Case>>> = const { RefCell::new(None) };
}

/// Runs a case whose page PHP holds on the direct engine. If it asks for something that this engine lacks before
/// any page is open, it has no result: it runs again from its beginning, on Playwright, and only that counts.
///
/// # Errors
/// Those of the case.
///
/// # Panics
/// When the case asks for something that this engine lacks after a page is open.
pub fn run_case<E>(name: &str, run: impl Fn() -> Result<(), E>) -> Result<(), E> {
    let case = Arc::new(Case::default());
    CASE.set(Some(Arc::clone(&case)));
    let result = catch_unwind(AssertUnwindSafe(&run));
    CASE.set(None);
    let listeners = case.listeners.lock();
    for listener in &*listeners.unwrap_or_else(PoisonError::into_inner) {
        listener.abort();
    }
    if case.used_blood.load(Ordering::Relaxed) {
        chosen::note(true);
    }
    let Some(lacks) = case.lacks() else {
        return result.unwrap_or_else(|panic| resume_unwind(panic));
    };
    assert!(
        !case.has_opened.load(Ordering::Relaxed),
        "{name}: the direct engine lacks {lacks}. The case had opened a page, so running it again could write \
         twice what it wrote. Put the comment `// browser-engine: playwright` in the test and translate it again"
    );
    // Past the capture of the test runner, which shows nothing of a test that passes.
    let note = format!(
        "{name}: the direct engine lacks {lacks}, so the case begins again on Playwright\n"
    );
    let _ = std::io::Write::write_all(&mut std::io::stderr(), note.as_bytes());
    chosen::note(false);
    run()
}

/// A socket in the directory of the case that [`run_case`] runs, for the pages it opens. `None` leaves them to
/// Playwright.
pub fn socket(directory: &Path) -> Option<PathBuf> {
    let case = CASE.with_borrow(Clone::clone)?;
    let host = host()?;
    let path = directory.join("s");
    // The path of a socket has room for about a hundred bytes.
    let listener = listen(host, &path, Some(Arc::clone(&case))).ok()?;
    let listeners = case.listeners.lock();
    listeners
        .unwrap_or_else(PoisonError::into_inner)
        .push(listener);
    Some(path)
}

/// Serves the pages of a socket for as long as the process lives, each as a case of its own, to check the
/// protocol by itself.
///
/// # Errors
/// When the socket can't be there.
#[doc(hidden)]
pub fn serve(path: &Path) -> std::io::Result<()> {
    let host = host().ok_or(std::io::ErrorKind::Unsupported)?;
    listen(host, path, None).map(drop)
}

fn listen(
    host: &'static Host,
    path: &Path,
    case: Option<Arc<Case>>,
) -> std::io::Result<JoinHandle<()>> {
    let listener = UnixListener::bind(path)?;
    listener.set_nonblocking(true)?;
    let _inside = host.runtime.enter();
    let listener = tokio::net::UnixListener::from_std(listener)?;
    Ok(host.runtime.spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(page(host, stream, case.clone().unwrap_or_default()));
        }
    }))
}

/// One page of PHP: its first line is the directory and the variables of its process, and each other one a
/// call, that waits for its answer. The page closes with the end of the lines, also in the middle of a call.
async fn page(host: &'static Host, stream: UnixStream, case: Arc<Case>) {
    let (input, mut output) = stream.into_split();
    let mut lines = BufReader::new(input).lines();
    let Ok(Some(place)) = lines.next_line().await else {
        return;
    };
    let Ok(place) = serde_json::from_str(&place) else {
        return;
    };
    let (sender, mut calls) = mpsc::unbounded_channel();
    let (end, mut ended) = oneshot::channel::<()>();
    let reader = tokio::spawn(async move {
        while let Ok(Some(line)) = lines.next_line().await {
            if sender.send(line).is_err() {
                break;
            }
        }
        drop(end);
    });
    let mut visit = Visit::new(place);
    let mut browser = None;
    loop {
        let call = tokio::select! {
            biased;
            _ = &mut ended => break,
            call = calls.recv() => call,
        };
        let Some(call) = call else {
            break;
        };
        let answered = async {
            // After something that isn't here nothing of this case counts.
            if let Some(lacks) = case.lacks() {
                return Err(Failure::Lacks(lacks));
            }
            if browser.is_none() {
                let taken = host.take().await;
                browser = Some(taken.map_err(|error| match chosen::is_quick() {
                    Ok(false) => Failure::Lacks(error.to_string()),
                    // Who asks for Blood Browser, or for something unknown, isn't given another one.
                    _ => Failure::Failed(error.to_string()),
                })?);
                if chosen::is_quick() == Ok(true) {
                    case.used_blood.store(true, Ordering::Relaxed);
                }
            }
            let browser = browser.as_ref().map(|idle| &idle.browser);
            visit.answer(&call, browser).await
        };
        let answer = tokio::select! {
            biased;
            _ = &mut ended => break,
            answer = answered => answer,
        };
        if !matches!(answer, Err(Failure::Lacks(_))) {
            case.has_opened.store(true, Ordering::Relaxed);
        }
        let line = match answer {
            Ok(None) => "{}\n".to_owned(),
            Ok(Some(value)) => format!("{{\"value\":{value}}}\n"),
            Err(failure) => {
                let message = match failure {
                    Failure::Failed(message) | Failure::Refused(message) => message,
                    Failure::Lacks(what) => {
                        let lacks = case.lacks.lock();
                        lacks
                            .unwrap_or_else(PoisonError::into_inner)
                            .get_or_insert_with(|| what.clone());
                        format!("The direct engine lacks {what}")
                    }
                };
                let url = visit.url().map(|url| format!(",\"url\":{}", quoted(&url)));
                let url = url.unwrap_or_default();
                format!("{{\"error\":{}{url}}}\n", quoted(&message))
            }
        };
        if output.write_all(line.as_bytes()).await.is_err() {
            break;
        }
    }
    reader.abort();
    if let Some(browser) = browser {
        host.give(browser, visit.end()).await;
    }
    // PHP waits for this, and only then ends the server that the page could still ask.
    let _ = output.shutdown().await;
}
