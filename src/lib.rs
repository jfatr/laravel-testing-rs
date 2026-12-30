//! Shared Laravel browser tests with native Rust fakes and a per-test PHP recorder.
mod browser;
mod browser_probe;
#[cfg(unix)]
#[doc(hidden)]
pub mod direct;
mod download;
mod effects;
mod frontend;
pub mod mobile;
mod snapshots;
#[doc(hidden)]
pub use browser::{assert_path_within_limit, limit_waits, set_wait_limit, wait_limit};
pub use snapshots::ScreenshotSnapshots;
#[doc(hidden)]
pub mod pool;
pub mod unit;
// Every file of a suite with pages of PHP shares this one.
use effects::Recorder;
use laravel::{
    Application,
    mail::{self, MailFake, Mailable},
    queue::{self, Job, QueueFake},
};
use laravel_browser::{Browse, Mobile, MobileApp, Page, TestServer};
pub use laravel_testing_macros::laravel_test;
// The crate that `cargo laravel-test browser` writes names it as this one does.
#[doc(hidden)]
pub use laravel_browser;
use serde::Deserialize;
use std::sync::{Arc, Mutex, OnceLock};
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::sync::OnceCell;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    time::timeout,
};
#[doc(hidden)]
pub use unit::{page_host, starting};

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub testing: Settings,
    pub php: Php,
}
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub backend: String,
    pub workers: usize,
    pub parallel: bool,
    pub suite: String,
    pub tia: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            backend: "php".into(),
            workers: 1,
            parallel: false,
            suite: "parity".into(),
            tia: false,
        }
    }
}
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Php {
    pub path: PathBuf,
    pub router: PathBuf,
    pub pool: bool,
}
pub fn config() -> Config {
    let path = std::env::var_os("LARAVEL_TEST_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|| "laravel-test.toml".into());
    toml::from_str(&std::fs::read_to_string(path).expect("missing laravel-test.toml"))
        .expect("invalid laravel-test.toml")
}

enum Effects {
    Native(MailFake, QueueFake),
    Php(Box<Mutex<Recorder>>),
    External,
}
/// Whether a request to this application can need the certificates of the system.
/// The client follows no redirects, so it never leaves the scheme of the application.
fn needs_system_roots(url: &str) -> bool {
    !url.starts_with("http://")
}
fn http_client(url: &str) -> reqwest::Client {
    http_builder(url, None)
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap()
}
fn http_builder(url: &str, proxy: Option<&str>) -> reqwest::ClientBuilder {
    // PHP-only tests can run before Laravel Rust initializes the process.
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    }
    let mut builder = reqwest::Client::builder();
    if !needs_system_roots(url) {
        // Linux reads and parses every system certificate for each new client.
        builder = builder.tls_certs_only(std::iter::empty());
    }
    builder = builder
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none());
    match proxy {
        Some(proxy) => builder.proxy(reqwest::Proxy::all(proxy).expect("expected a proxy URL")),
        None => builder,
    }
}

/// The contexts of the other visits of a case, which end with it.
type Apart = Arc<std::sync::Mutex<Vec<Browse<()>>>>;

pub struct TestApp {
    fixture_dir: Option<PathBuf>,
    url: String,
    served: OnceLock<String>,
    case_id: Option<String>,
    browser: Arc<OnceCell<Browse<()>>>,
    /// The contexts of the other pages of a case that opens several.
    apart: Apart,
    http: OnceLock<reqwest::Client>,
    effects: Effects,
}
impl TestApp {
    pub async fn visit(&self, path: &str) -> Page {
        self.browser
            .get_or_init(|| async {
                match &self.case_id {
                    Some(id) => Browse::connect_case(self.url(), id).await,
                    None => Browse::connect(self.url()).await,
                }
            })
            .await
            .visit(path)
            .await
    }
    /// Open the app in its simulator or emulator against this test's server, whichever backend it has.
    /// Its API must be at the port of [`MobileApp::api_port`].
    ///
    /// A phone runs one test at a time. Close it before opening it again.
    ///
    /// # Panics
    /// Panics if the phone or the app cannot start.
    pub async fn mobile(&self, app: &MobileApp) -> Mobile<()> {
        match &self.case_id {
            Some(id) => app.connect_case(self.url(), id).await,
            None => app.connect(self.url()).await,
        }
    }
    /// Open a page of the case's application with a browser context of its own, as each `visit()` of Pest has:
    /// it shares no session with the others. `target` is a path, or a whole URL of a host that this server answers.
    ///
    /// # Panics
    /// Panics when the page doesn't load.
    #[doc(hidden)]
    pub async fn visit_at(&self, target: &str) -> Page {
        // A path that the page goes to later is of this server, wherever it began.
        let browser = Browse::connect(self.url()).await;
        let page = browser.visit(&self.address(target)).await;
        self.apart.lock().unwrap().push(browser);
        page
    }
    /// The URL of a path of the application, or `target` when it is a whole URL.
    #[doc(hidden)]
    pub fn address(&self, target: &str) -> String {
        if target.starts_with('/') {
            format!("{}{target}", self.url())
        } else {
            target.to_owned()
        }
    }
    /// A path of the case's own server, by another name of this machine: `visit()->withHost()`.
    ///
    /// # Panics
    /// Panics when the server has no port, or `path` is no path.
    #[doc(hidden)]
    pub fn address_on(&self, host: &str, path: &str) -> String {
        assert!(path.starts_with('/'), "expected a path with another host");
        let port = self
            .url()
            .rsplit_once(':')
            .expect("a server with a port")
            .1
            .trim_end_matches('/');
        format!("http://{host}:{port}{path}")
    }
    pub fn url(&self) -> &str {
        self.served.get().unwrap_or(&self.url)
    }
    /// Visit the application that the PHP process of this case serves, at its loopback origin.
    ///
    /// # Panics
    /// Panics outside `#[laravel_test(only = "case")]`, or when the case already has a server.
    #[doc(hidden)]
    pub fn serve_from(&self, url: &str) {
        assert!(self.url.is_empty(), "this case has a server");
        assert!(
            url.starts_with("http://127.0.0.1:"),
            "expected a loopback origin"
        );
        assert!(
            self.served.set(url.into()).is_ok(),
            "this case has a server"
        );
    }
    /// Direct requests for API tests. This client has no shared browser cookies.
    pub fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        assert!(
            path.starts_with('/') && !path.starts_with("//"),
            "expected an application path"
        );
        let request = self
            .http
            .get_or_init(|| http_client(self.url()))
            .request(method, format!("{}{path}", self.url()));
        match &self.case_id {
            Some(id) => request.header("x-laravel-test-case", id),
            None => request,
        }
    }
    pub fn browser_started(&self) -> bool {
        self.browser.initialized()
    }
    fn count(&self, kind: &str, class: &str) -> usize {
        let Effects::Php(recorder) = &self.effects else {
            panic!("external URL has no recorder")
        };
        recorder.lock().unwrap().count(kind, class)
    }
    /// Outgoing HTTP requests recorded by the isolated Laravel HTTP fake.
    ///
    /// # Panics
    /// Panics if any server response lacks an HTTP recording.
    pub fn php_http_total(&self) -> usize {
        let Effects::Php(recorder) = &self.effects else {
            panic!("requires the local PHP recorder")
        };
        recorder.lock().unwrap().http_total()
    }
    /// Deliveries recorded by the isolated PHP HTTP server for a mailable.
    pub fn php_mail_count(&self, class: &str, queued: bool) -> usize {
        self.count(if queued { "queued" } else { "sent" }, class)
    }
    /// Deliveries across all recorded mailable classes in the isolated PHP server.
    pub fn php_mail_total(&self, queued: bool) -> usize {
        let Effects::Php(recorder) = &self.effects else {
            panic!("requires the local PHP recorder")
        };
        recorder.lock().unwrap().mail_total(queued)
    }
    /// Jobs recorded by the isolated PHP HTTP server.
    pub fn php_pushed_count(&self, class: &str) -> usize {
        self.count("pushed", class)
    }
    /// Count a job across normal, synchronous and after-response bus dispatches.
    pub fn php_bus_count(&self, class: &str) -> usize {
        self.count("bus", class)
    }
    /// Only available when every recorded PHP response includes event counts.
    pub fn assert_php_dispatched(&self, class: &str, n: usize) {
        assert_eq!(self.count("dispatched", class), n, "dispatched {class}")
    }
    /// Deliveries to an exact address recorded by the local PHP adapter.
    pub fn php_mail_recipient_count(&self, class: &str, address: &str, queued: bool) -> usize {
        let Effects::Php(recorder) = &self.effects else {
            panic!("requires the local PHP recorder")
        };
        recorder.lock().unwrap().recipient(queued, class, address)
    }
    /// Assert the number of deliveries to an exact address.
    pub fn assert_php_recipient(&self, class: &str, address: &str, queued: bool, n: usize) {
        assert_eq!(
            self.php_mail_recipient_count(class, address, queued),
            n,
            "recipient {class}"
        );
    }
    pub fn assert_sent<M: Mailable>(&self, class: &str, n: usize) {
        let actual = match &self.effects {
            Effects::Native(m, _) => m.sent::<M>().len(),
            _ => self.count("sent", class),
        };
        assert_eq!(actual, n, "sent {class}")
    }
    pub fn assert_queued<M: Mailable>(&self, class: &str, n: usize) {
        let actual = match &self.effects {
            Effects::Native(m, _) => m.queued::<M>().len(),
            _ => self.count("queued", class),
        };
        assert_eq!(actual, n, "queued {class}")
    }
    pub fn assert_pushed<J: Job>(&self, class: &str, n: usize) {
        let actual = match &self.effects {
            Effects::Native(_, q) => q.pushed::<J>().len(),
            _ => self.count("pushed", class),
        };
        assert_eq!(actual, n, "pushed {class}")
    }
}
// Compile the runtime and both server lifecycles once for all macro-generated
// tests. Only the scenario future itself varies from case to case.
#[doc(hidden)]
pub fn run_case(
    module: &str,
    factory: Option<fn() -> Application>,
    test: fn(TestApp) -> std::pin::Pin<Box<dyn Future<Output = ()>>>,
) {
    on_big_stack(async || {
        let _timer = Timer::start(module, if factory.is_some() { "rust" } else { "php" });
        match factory {
            Some(create) => run_rust(create, test).await,
            None => run_php(test).await,
        }
    });
}

// A test that walks through a long wizard is one function of thousands of steps, and without
// optimizations it needs more than the 2 MiB that a test has. Only what it uses takes memory.
const STACK: usize = 64 << 20;

fn on_big_stack(case: impl AsyncFnOnce() + Send) {
    let thread = std::thread::current();
    let asked = std::env::var("RUST_MIN_STACK")
        .ok()
        .and_then(|size| size.parse().ok());
    let mut builder =
        std::thread::Builder::new().stack_size(asked.map_or(STACK, |size: usize| size.max(STACK)));
    // The name of the test, which its failure shows.
    if let Some(name) = thread.name() {
        builder = builder.name(name.to_owned());
    }
    std::thread::scope(|scope| {
        let running = builder
            .spawn_scoped(scope, || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("cannot create test runtime")
                    .block_on(case());
            })
            .expect("cannot start the test");
        if let Err(panic) = running.join() {
            std::panic::resume_unwind(panic);
        }
    });
}

#[cfg(test)]
mod big_stack {
    // Each call takes 1 MiB of the stack, in any profile.
    #[inline(never)]
    fn deep(calls: usize) -> usize {
        let used = std::hint::black_box([1u8; 1 << 20]);
        if calls == 0 {
            0
        } else {
            deep(calls - 1) + usize::from(used[calls])
        }
    }

    #[test]
    fn a_case_can_use_more_than_the_stack_of_a_test() {
        super::on_big_stack(async || assert_eq!(deep(20), 20));
    }

    #[test]
    #[should_panic(expected = "of the case")]
    fn the_failure_of_a_case_is_the_one_of_its_test() {
        super::on_big_stack(async || panic!("of the case"));
    }
}

/// A browser case whose application is served by its own PHP process, which `serve_from` tells.
#[doc(hidden)]
pub fn run_served(module: &str, test: fn(TestApp) -> std::pin::Pin<Box<dyn Future<Output = ()>>>) {
    on_big_stack(async || {
        let _timer = Timer::start(module, "php");
        exercise(None, "", None, Effects::External, test).await;
    });
}

/// A browser case of `cargo laravel-test browser`, whose application answers at `url`.
#[doc(hidden)]
pub async fn run_at(url: &str, test: impl AsyncFn(TestApp)) {
    exercise(None, url, None, Effects::External, test).await;
}

async fn exercise(
    fixture_dir: Option<PathBuf>,
    url: &str,
    case_id: Option<String>,
    effects: Effects,
    test: impl AsyncFn(TestApp),
) {
    let url = if url.is_empty() {
        String::new()
    } else {
        let url = Browse::normalize_url(url);
        mobile::serve(&url, case_id.as_deref());
        url
    };
    let browser = Arc::new(OnceCell::new());
    let apart = Apart::default();
    // A panic would otherwise leave Browse::drop to schedule cleanup in
    // the background, racing the next case on the same Playwright driver.
    use futures_util::FutureExt;
    let outcome = std::panic::AssertUnwindSafe(async {
        test(TestApp {
            fixture_dir: fixture_dir.clone(),
            case_id,
            url,
            served: OnceLock::new(),
            apart: Arc::clone(&apart),
            browser: browser.clone(),
            http: OnceLock::new(),
            effects,
        })
        .await;
        if let Some(dir) = fixture_dir {
            assert!(
                !dir.join("browser.json").exists() || dir.join("browser.ready").exists(),
                "PHP did not acknowledge the browser fake plan"
            );
        }
    })
    .catch_unwind()
    .await;
    let cell = Arc::try_unwrap(browser).expect("test retained its application after returning");
    if let Some(context) = cell.into_inner() {
        context.close().await;
    }
    let apart = std::mem::take(&mut *apart.lock().unwrap_or_else(|error| error.into_inner()));
    for context in apart {
        context.close().await;
    }
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}
fn startup_port(line: &str) -> Option<u16> {
    line.split_once("(http://127.0.0.1:")?
        .1
        .split_once(')')?
        .0
        .parse()
        .ok()
}
#[doc(hidden)]
pub async fn run_php(test: impl AsyncFn(TestApp)) {
    if let Ok(url) = std::env::var("PHP_BASE_URL") {
        return exercise(None, &url, None, Effects::External, test).await;
    }
    if let Some(lease) = pool::Lease::acquire()
        .await
        .expect("cannot lease PHP worker")
    {
        let recorder = Recorder::create(&lease.dir.path().join("effects.jsonl"));
        exercise(
            None,
            &lease.url,
            Some(lease.id.clone()),
            Effects::Php(Box::new(Mutex::new(recorder))),
            test,
        )
        .await;
        return;
    }
    static CONFIG: OnceLock<Config> = OnceLock::new();
    let cfg = &CONFIG.get_or_init(config).php;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("effects.jsonl");
    let recorder = Recorder::create(&path);
    // A single-worker Next.js lane may have a fixed rewrite target.
    let port = std::env::var("PEST_PHP_PORT")
        .map(|value| value.parse::<u16>().expect("invalid PEST_PHP_PORT"))
        .unwrap_or(0);
    let mut child = Command::new("php")
        .current_dir(&cfg.path)
        // This server starts with an empty OPcache and lives for one case. Optimizing the code of the
        // application takes longer than the few requests of a case get back.
        .args(["-d", "opcache.optimization_level=0"])
        .args(["-S", &format!("127.0.0.1:{port}")])
        .arg(&cfg.router)
        .env_remove("PHP_CLI_SERVER_WORKERS")
        .env("APP_ENV", "testing")
        .env("LARAVEL_TEST_EFFECTS", &path)
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("cannot start PHP");
    let mut lines = BufReader::new(child.stderr.take().unwrap()).lines();
    let url = timeout(Duration::from_secs(10), async {
        while let Some(line) = lines.next_line().await.unwrap() {
            if let Some(port) = startup_port(&line) {
                return format!("http://127.0.0.1:{port}");
            }
            eprintln!("{line}");
        }
        panic!("PHP stopped before startup")
    })
    .await
    .expect("PHP startup timeout");
    tokio::spawn(async move {
        while let Ok(Some(line)) = lines.next_line().await {
            eprintln!("{line}")
        }
    });
    exercise(
        Some(dir.path().to_owned()),
        &url,
        None,
        Effects::Php(Box::new(Mutex::new(recorder))),
        test,
    )
    .await;
    child.kill().await.unwrap();
}
#[doc(hidden)]
pub async fn run_rust(factory: fn() -> Application, test: impl AsyncFn(TestApp)) {
    if let Ok(url) = std::env::var("RUST_BASE_URL") {
        return exercise(None, &url, None, Effects::External, test).await;
    }
    let app = factory();
    app.scope(async || {
        let effects = Effects::Native(mail::fake(), queue::fake());
        let server = TestServer::start(&app).await;
        exercise(None, &server.url(), None, effects, test).await;
        server.shutdown().await
    })
    .await;
}
pub mod observations;

/// Optional per-case timings for the CLI. One writer lock per test binary.
#[doc(hidden)]
pub struct Timer(Option<(std::path::PathBuf, String, std::time::Instant)>);
impl Timer {
    pub fn start(module: &str, side: &str) -> Self {
        direct::was_quick();
        Self(std::env::var_os("LARAVEL_TEST_TIMINGS").map(|path| {
            let (_, name) = module.split_once("::").expect("scenario module");
            (
                path.into(),
                format!("{name}::{side}"),
                std::time::Instant::now(),
            )
        }))
    }
}
impl Drop for Timer {
    fn drop(&mut self) {
        use std::io::Write;
        if let Some((path, name, start)) = &self.0 {
            let elapsed = start.elapsed().as_secs_f64();
            static WRITER: Mutex<()> = Mutex::new(());
            let _guard = WRITER.lock().unwrap_or_else(|e| e.into_inner());
            if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(path) {
                let _ = writeln!(
                    file,
                    "{}",
                    serde_json::json!([name, elapsed, direct::was_quick()])
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_http_skips_the_system_certificates() {
        assert!(!needs_system_roots("http://127.0.0.1:8000"));
        for url in ["https://app.test", "HTTP://app.test", "app.test"] {
            assert!(needs_system_roots(url), "{url}");
        }
    }

    #[tokio::test]
    async fn a_redirect_to_https_needs_no_certificates() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = stream.read(&mut [0; 1024]).await.unwrap();
            let reply =
                b"HTTP/1.1 302 Found\r\nLocation: https://app.test/\r\nContent-Length: 0\r\n\r\n";
            stream.write_all(reply).await.unwrap();
        });
        // A redirect to https comes back as it is, without a TLS connection.
        let response = http_client(&url).get(&url).send().await.unwrap();
        assert_eq!(response.status(), 302);
    }
}
