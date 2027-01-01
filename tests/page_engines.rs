#![cfg(unix)]
//! The pages that PHP holds, on their two hosts: Node with Playwright, and this library with the direct
//! engine. Both get the same calls for the same page, and each answer has to be the same.
//!
//! `bash migration/verify-page-engines.sh` runs this. `PAGE_CASE=drag` runs the cases whose name has that
//! word, and `PAGE_PRINT=1` shows every answer.
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[path = "page_engines/cases.rs"]
mod cases;
use cases::{CASES, Case, DIFFERENT, LACKING, NEVER_FAIL};

/// Writes down the events that reach the page, in `#log`.
const LOG: &str = "<!doctype html><title>Case</title><link rel=icon href='data:,'><p id=log hidden></p><script>const log = text => document.getElementById('log').textContent += text + ' ';\
    for (const type of ['click', 'dblclick', 'contextmenu', 'input', 'change']) addEventListener(type, event => log(type + ':' + (event.target.id || event.target.localName)), true)</script>";

/// How long a call waits: what must fail does so after this.
const LIMIT: u32 = 900;

/// How far the times of the two hosts may be when both waited. It is less than what a limit that is not heeded
/// makes: 100 ms and `LIMIT`.
const MARGIN: Duration = Duration::from_millis(500);

/// The pages of the cases, `/p/3`, and a few more that they go to.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || answer(stream));
        }
    });
    format!("http://{address}")
}

fn answer(stream: TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut headers = String::new();
    while reader.read_line(&mut headers).is_ok_and(|size| size > 2) {}
    let target = line.split(' ').nth(1).unwrap_or("/").to_owned();
    let path = target.split('?').next().unwrap();
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let page = |at: &str| {
        let case = at.parse::<usize>().ok().and_then(|at| CASES.get(at));
        case.map(|case| format!("{LOG}{}", case.page))
    };
    let (mut status, mut more) = ("200 OK", String::new());
    let body = match parts[..] {
        ["p", at] => page(at),
        // A policy without `unsafe-eval`.
        ["policy", at] => {
            more = "content-security-policy: script-src 'unsafe-inline'\r\n".into();
            page(at)
        }
        ["other"] => Some(format!("{LOG}<h1>Other</h1><a href=/third>Third</a>")),
        ["third"] => Some(format!("{LOG}<h1>Third</h1>")),
        ["error"] => {
            status = "500 Internal Server Error";
            Some(format!("{LOG}<h1>Oops</h1>"))
        }
        ["moved"] => {
            status = "302 Found";
            more = "location: /other\r\n".into();
            Some(String::new())
        }
        ["file"] => {
            more = "content-disposition: attachment; filename=\"a.txt\"\r\n".into();
            Some("file".into())
        }
        ["headers"] => Some(format!("{LOG}<pre>{}</pre>", headers.replace('<', "&lt;"))),
        // It takes so many milliseconds.
        ["slow", time] => {
            std::thread::sleep(Duration::from_millis(time.parse().unwrap()));
            Some(format!("{LOG}<h1>Slow</h1>"))
        }
        _ => None,
    };
    if body.is_none() {
        status = "404 Not Found";
    }
    let body = body.unwrap_or_else(|| format!("{LOG}Not found"));
    let mut stream = stream;
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\ncache-control: no-store\r\nconnection: close\r\n{more}\r\n{body}",
        body.len()
    );
}

struct Host {
    /// It names the directory of its captures.
    name: &'static str,
    process: Option<Child>,
    socket: PathBuf,
    _directory: tempfile::TempDir,
}

impl Host {
    fn node() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("pages/s");
        std::fs::create_dir(socket.parent().unwrap()).unwrap();
        let process = Command::new("node")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/unit/page.cjs"))
            .arg(&socket)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            name: "node",
            process: Some(process),
            socket,
            _directory: directory,
        }
    }

    fn direct() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("s");
        laravel_testing::direct::pages::serve(&socket).unwrap();
        Self {
            name: "direct",
            process: None,
            socket,
            _directory: directory,
        }
    }

    fn connect(&self) -> UnixStream {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            match UnixStream::connect(&self.socket) {
                Ok(stream) => return stream,
                Err(error) => assert!(Instant::now() < end, "{error}"),
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn shots(&self, at: usize, files: &Path) -> PathBuf {
        files.join(format!("shots-{}-{at}", self.name))
    }

    /// The answers to the calls of a case, and what the page wrote down.
    fn run(&self, at: usize, case: &Case, url: &str, files: &Path) -> Vec<Outcome> {
        let mut stream = self.connect();
        let shots = self.shots(at, files);
        let env = serde_json::json!({
            "UNIT_BROWSER_URL": url, "PEST_SCREENSHOTS_DIR": shots,
            "UNIT_LARAVEL_ROOT": Path::new(env!("CARGO_MANIFEST_DIR")).join("baseline"),
        });
        let place = serde_json::json!({ "cwd": files, "env": env });
        writeln!(stream, "{place}").unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let folder = if case.name.starts_with("policy") {
            "policy"
        } else {
            "p"
        };
        let open = format!("[\"open\",[\"/{folder}/{at}\",{},{{}}]]", case.options);
        let calls = case
            .calls
            .lines()
            .map(str::trim)
            .filter(|call| !call.is_empty());
        let log = r#"["script",["document.getElementById('log')?.textContent.trim() ?? ''"]]"#;
        let mut outcomes = Vec::new();
        // Playwright lets a navigation go on after its limit, so its page may have come by now, or not.
        let log = (!case.name.starts_with("late: ")).then_some(log);
        for call in std::iter::once(open.as_str()).chain(calls).chain(log) {
            let port = url.rsplit(':').next().unwrap();
            let text = call.replace("PORT", port).replace("BASE", url);
            let call: Vec<serde_json::Value> = serde_json::from_str(&text).expect(&text);
            let limit = if outcomes.is_empty() { 10_000 } else { LIMIT };
            let line = serde_json::json!([call[0], call[1], 0, limit, limit]);
            let began = Instant::now();
            writeln!(stream, "{line}").unwrap();
            let mut answer = String::new();
            reader.read_line(&mut answer).unwrap();
            outcomes.push(Outcome {
                method: if Some(&*text) == log {
                    "the log".into()
                } else {
                    method(&call)
                },
                call: serde_json::to_string(&call).unwrap(),
                answer: answer
                    .trim()
                    .replace(url, "BASE")
                    .replace(&*shots.to_string_lossy(), "SHOTS")
                    .replace(&*files.to_string_lossy(), "FILES"),
                time: began.elapsed(),
            });
        }
        stream.shutdown(Shutdown::Write).unwrap();
        reader.read_to_string(&mut String::new()).unwrap();
        outcomes
    }
}

/// The captures of a case: the name of each, and the width and height that a PNG says.
fn pictures(directory: &Path) -> Vec<(String, u32, u32)> {
    let files = std::fs::read_dir(directory).into_iter().flatten();
    let mut found: Vec<_> = files
        .map(|file| {
            let file = file.unwrap();
            let name = file.file_name().into_string().unwrap();
            let bytes = std::fs::read(file.path()).unwrap();
            assert!(
                bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.len() > 24,
                "{name} is no PNG"
            );
            let side = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
            (name, side(16), side(20))
        })
        .collect();
    found.sort();
    found
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(mut process) = self.process.take() {
            drop(process.stdin.take());
            let _ = process.wait();
        }
    }
}

struct Outcome {
    method: String,
    call: String,
    answer: String,
    time: Duration,
}

/// `click`, or `locator.click` for a call of a locator.
fn method(call: &[serde_json::Value]) -> String {
    let name = call[0].as_str().unwrap();
    match call[1][1].as_str() {
        Some(step) if name == "locator" => format!("locator.{step}"),
        _ => name.to_owned(),
    }
}

impl Outcome {
    fn is_error(&self) -> bool {
        self.answer.starts_with("{\"error\"")
    }

    /// What both hosts have to say alike: a value, the message of a check, and of Playwright's steps only that
    /// they failed, and whether by their limit.
    fn told(&self) -> String {
        let answer: serde_json::Value = serde_json::from_str(&self.answer).unwrap();
        let Some(error) = answer["error"].as_str() else {
            return answer
                .get("value")
                .unwrap_or(&serde_json::Value::Null)
                .to_string();
        };
        if error.starts_with("The direct engine lacks") {
            return "lacks".into();
        }
        let url = answer["url"].as_str().unwrap_or_default();
        let first = error.lines().next().unwrap_or_default();
        let is_step = [
            "locator.",
            "page.",
            "frame.",
            "keyboard.",
            "browser.",
            "browserContext.",
        ]
        .iter()
        .any(|prefix| first.starts_with(prefix));
        if !is_step {
            return format!("fails at {url}: {error}");
        }
        let why = if first.contains("Timeout") {
            "late"
        } else if error.contains("strict mode violation") {
            "strict"
        } else if first.starts_with("frame.evaluate") {
            first
        } else {
            "error"
        };
        format!("fails at {url}: {why}")
    }
}

#[test]
#[ignore = "needs Playwright: bash migration/verify-page-engines.sh"]
fn both_hosts_answer_alike() {
    let only = std::env::var("PAGE_CASE").unwrap_or_default();
    let is_printing = std::env::var_os("PAGE_PRINT").is_some();
    let url = &serve();
    let files = tempfile::tempdir().unwrap();
    let files = files.path();
    std::fs::write(files.join("a.txt"), "first").unwrap();
    std::fs::write(files.join("b.csv"), "x,y").unwrap();
    let hosts = [Host::node(), Host::direct()];
    let next = AtomicUsize::new(0);
    let results = std::sync::Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(case) = CASES.get(at) else { break };
                    if case.name.contains(&only) {
                        let pair = hosts.each_ref().map(|host| host.run(at, case, url, files));
                        results.lock().unwrap().insert(at, pair);
                    }
                }
            });
        }
    });
    let results = results.into_inner().unwrap();

    let mut wrong = Vec::new();
    let (mut holds, mut fails) = (BTreeSet::new(), BTreeSet::new());
    for (at, [node, direct]) in &results {
        let name = CASES[*at].name;
        // Two lists without headers are alike too.
        if CASES[*at].calls.contains("\"/headers\"")
            && !node
                .iter()
                .any(|one| one.answer.to_lowercase().contains("user-agent:"))
        {
            wrong.push(format!("{name}: the page with the headers has none"));
        }
        for (one, other) in node.iter().zip(direct) {
            let (expected, told) = (one.told(), other.told());
            if is_printing {
                println!(
                    "{name} | {} | {:?} {expected} | {:?} {told}",
                    one.call, one.time, other.time
                );
            }
            if told == "lacks" {
                // Nothing after it counts.
                if !LACKING.contains(&(name, &one.method)) {
                    wrong.push(format!(
                        "{name}: {} isn't covered: {}",
                        one.call, other.answer
                    ));
                }
                break;
            }
            let known = DIFFERENT
                .iter()
                .find(|known| (known.0, known.1) == (name, &one.method));
            let is_right = match known {
                Some((_, _, does)) => {
                    expected != told && *does == [!one.is_error(), !other.is_error()]
                }
                None => expected == told,
            };
            if !is_right {
                wrong.push(format!(
                    "{name}: {}\n    Playwright {}\n    direct     {}",
                    one.call, one.answer, other.answer
                ));
            }
            let has_waited = told.ends_with(": late") || one.time > MARGIN;
            if one.is_error()
                && other.is_error()
                && has_waited
                && one.time.abs_diff(other.time) > MARGIN
            {
                wrong.push(format!(
                    "{name}: {} fails after {:?} on Playwright and {:?} on direct",
                    one.call, one.time, other.time
                ));
            }
            if one.is_error() && other.is_error() {
                fails.insert(one.method.clone());
            } else if !one.is_error() && !other.is_error() {
                holds.insert(one.method.clone());
            }
        }
        let is_lacking = direct.iter().any(|one| one.told() == "lacks");
        if LACKING.iter().any(|lacking| lacking.0 == name) && !is_lacking {
            wrong.push(format!("{name}: it is covered now"));
        }
        let [expected, taken] = hosts
            .each_ref()
            .map(|host| pictures(&host.shots(*at, files)));
        if !is_lacking && expected != taken {
            wrong.push(format!(
                "{name}: the pictures\n    Playwright {expected:?}\n    direct     {taken:?}"
            ));
        }
    }
    // Every operation has a case where it holds and one where it has to fail, on both.
    if only.is_empty() {
        for method in holds.union(&fails) {
            if !holds.contains(method) {
                wrong.push(format!("{method} never holds"));
            }
            if !fails.contains(method) && !NEVER_FAIL.contains(&method.as_str()) {
                wrong.push(format!("{method} never fails"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differences\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    println!(
        "Verified {} cases and {} operations of a page on both hosts",
        results.len(),
        holds.len()
    );
}

/// A page of PHP on the direct engine, call by call.
struct Php {
    stream: UnixStream,
    reader: BufReader<UnixStream>,
}

impl Php {
    fn open(host: &Host, url: &str, path: &str) -> Self {
        let mut stream = host.connect();
        writeln!(
            stream,
            "{}",
            serde_json::json!({ "cwd": "/", "env": { "UNIT_BROWSER_URL": url } })
        )
        .unwrap();
        let reader = BufReader::new(stream.try_clone().unwrap());
        let mut php = Self { stream, reader };
        assert_eq!(
            php.ask(&format!("[\"open\",[\"{path}\",{{}},{{}}],0,9000,9000]")),
            "{}"
        );
        php
    }

    fn say(&mut self, line: &str) {
        writeln!(self.stream, "{line}").unwrap();
    }

    fn ask(&mut self, line: &str) -> String {
        self.say(line);
        let mut answer = String::new();
        self.reader.read_line(&mut answer).unwrap();
        answer.trim().to_owned()
    }

    /// What PHP does at the end of a case: it waits until the page is closed.
    fn end(mut self) -> Duration {
        let began = Instant::now();
        self.stream.shutdown(Shutdown::Write).unwrap();
        let limit = Some(Duration::from_secs(10));
        self.stream.set_read_timeout(limit).unwrap();
        let end = self.reader.read_to_string(&mut String::new());
        end.expect("the host has not closed the page");
        began.elapsed()
    }
}

/// Its limit is far beyond what a test waits for the end.
fn script(source: &str) -> String {
    serde_json::json!(["evaluate", [source], 0, 60000, 60000]).to_string()
}

#[test]
#[ignore = "needs a Chrome: bash migration/verify-page-engines.sh"]
fn a_case_can_end_in_the_middle_of_a_step() {
    let url = serve();
    let host = Host::direct();
    for step in [
        r##"["click",["#absent"],0,60000,60000]"##.to_owned(),
        r#"["assertSee",["absent"],0,60000,60000]"#.to_owned(),
        r#"["wait",[60],0,60000,60000]"#.to_owned(),
        r#"["navigate",["/slow/60000"],0,60000,60000]"#.to_owned(),
        r#"["waitForFunction",["false"],0,60000,60000]"#.to_owned(),
        script("new Promise(() => {})"),
        // The page itself never answers again.
        script("for (;;) {}"),
    ] {
        let mut php = Php::open(&host, &url, "/other");
        php.say(&step);
        std::thread::sleep(Duration::from_millis(200));
        let time = php.end();
        assert!(
            time < Duration::from_secs(5),
            "{step} held the case for {time:?}"
        );
    }
    let mut php = Php::open(&host, &url, "/other");
    assert_eq!(php.ask(&script("document.title")), r#"{"value":"Case"}"#);
    php.end();
}

#[test]
#[ignore = "needs a Chrome: bash migration/verify-page-engines.sh"]
fn pages_at_the_same_time_share_nothing() {
    const LEFT: &str =
        "[document.cookie, localStorage.length, sessionStorage.length, window.name].join()";
    let url = &serve();
    let host = &Host::direct();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..5 {
                    // Two pages of one test have two contexts, as in Pest.
                    let mut pages = [Php::open(host, url, "/other"), Php::open(host, url, "/other")];
                    for (at, page) in pages.iter_mut().enumerate() {
                        assert_eq!(page.ask(&script(LEFT)), r#"{"value":",0,0,"}"#);
                        let leave = format!(
                            "document.cookie='a={at}'; localStorage.a=sessionStorage.a=window.name='{at}';\
                             document.body.insertAdjacentHTML('beforeend','<input id=in>'); 1"
                        );
                        assert_eq!(page.ask(&script(&leave)), r#"{"value":1}"#);
                        // Nothing of the clipboard of a case before, and then something for the next one.
                        for (call, value) in [
                            (r##"["keys",["#in","ControlOrMeta+v"],0,5000,5000]"##, ""),
                            (r##"["fill",["#in","left"],0,5000,5000]"##, "left"),
                            (r##"["keys",["#in",["ControlOrMeta+a","ControlOrMeta+c"]],0,5000,5000]"##, "left"),
                        ] {
                            assert_eq!(page.ask(call), "{}");
                            let read = r##"["value",["#in"],0,5000,5000]"##;
                            assert_eq!(page.ask(read), format!("{{\"value\":\"{value}\"}}"));
                        }
                    }
                    for (at, page) in pages.iter_mut().enumerate() {
                        assert_eq!(page.ask(&script(LEFT)), format!("{{\"value\":\"a={at},1,1,{at}\"}}"));
                    }
                    for page in pages {
                        page.end();
                    }
                }
            });
        }
    });
}

#[test]
#[ignore = "needs a Chrome: bash migration/verify-page-engines.sh"]
fn a_browser_that_stops_is_not_lent_again() {
    let url = serve();
    let directory = tempfile::tempdir().unwrap();
    let mark = format!("--user-agent=stops-{}", std::process::id());
    // A Chrome of its own, to find its processes by a switch.
    let real = laravel_browser::direct::find_chrome().unwrap();
    let chrome = directory.path().join("chrome");
    std::fs::write(
        &chrome,
        format!(
            "#!/bin/sh\nexec '{}' '{mark}' \"$@\"\n",
            real.display().to_string().replace('\'', "'\\''")
        ),
    )
    .unwrap();
    let executable = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&chrome, executable).unwrap();
    let socket = directory.path().join("s");
    // A process of its own has the browsers, and its variable.
    let program = Path::new(env!("CARGO_BIN_EXE_cargo-laravel-test"));
    let program = program.parent().unwrap().join("examples/page-host");
    let process = Command::new(program)
        .arg(&socket)
        .env("LARAVEL_BROWSER_CHROME", &chrome)
        .stdin(Stdio::piped())
        .spawn()
        .expect("cargo build --example page-host");
    let host = Host {
        name: "alone",
        process: Some(process),
        socket,
        _directory: directory,
    };
    let mut php = Php::open(&host, &url, "/other");
    assert!(
        Command::new("pkill")
            .args(["-9", "-f", "--", &mark])
            .status()
            .unwrap()
            .success()
    );
    let began = Instant::now();
    let answer = php.ask(r#"["assertSee",["Other"],0,1000,1000]"#);
    assert!(answer.starts_with("{\"error\""), "{answer}");
    assert!(began.elapsed() < Duration::from_secs(5));
    assert!(php.end() < Duration::from_secs(5));
    let mut php = Php::open(&host, &url, "/other");
    assert_eq!(php.ask(r#"["assertSee",["Other"],0,1000,1000]"#), "{}");
    php.end();
}
