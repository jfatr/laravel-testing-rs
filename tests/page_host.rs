#![cfg(unix)]
//! The host of the pages lends a browser again only when the page of the case before is closed.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A Playwright that writes down what it is asked. As in the real one, a second close() of a context answers at
/// once while the first goes on. STUCK is the number of a context that never closes.
const PLAYWRIGHT: &str = r#"
const log = text => require('node:fs').appendFileSync(process.env.LOG, text + '\n')
let contexts = 0, browsers = 0
const launch = async () => {
    const browser = ++browsers
    log(`launch ${browser}`)
    return {
        isConnected: () => true,
        close: async () => log(`end ${browser}`),
        newContext: async () => {
            const context = ++contexts
            let closing = false
            log(`context ${context} in ${browser}`)
            return {
                exposeBinding: async () => {}, addInitScript: async () => {},
                newPage: async () => ({mainFrame: () => ({}), goto: async () => {}, evaluate: async () => { log('emptied'); return true }}),
                close: async () => {
                    if (closing) return
                    closing = true
                    if (process.env.STUCK === String(context)) return new Promise(() => {})
                    await new Promise(done => setTimeout(done, 300))
                    log(`closed ${context}`)
                },
            }
        },
    }
}
module.exports = {chromium: {launch}}
"#;

struct Host {
    node: Child,
    dir: tempfile::TempDir,
}

impl Host {
    fn start(stuck: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let module = dir.path().join("node_modules/playwright");
        std::fs::create_dir_all(&module).unwrap();
        std::fs::create_dir(dir.path().join("pages")).unwrap();
        std::fs::write(module.join("index.js"), PLAYWRIGHT).unwrap();
        let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/unit/page.cjs");
        std::fs::copy(page, dir.path().join("page.cjs")).unwrap();
        let node = Command::new("node")
            .arg(dir.path().join("page.cjs"))
            .arg(dir.path().join("pages/s"))
            .env("LOG", dir.path().join("log"))
            .env("STUCK", stuck)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        Self { node, dir }
    }

    /// A case: it opens a page and ends, and waits for the host as PHP does.
    fn case(&self) {
        let end = Instant::now() + Duration::from_secs(20);
        let mut socket = loop {
            match UnixStream::connect(self.dir.path().join("pages/s")) {
                Ok(socket) => break socket,
                Err(error) => assert!(Instant::now() < end, "{error}"),
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        socket
            .write_all(b"{\"cwd\":\"/\",\"env\":{}}\n[\"open\",[\"http://127.0.0.1/\",{},{}],0,5000,5000]\n")
            .unwrap();
        let mut reader = BufReader::new(socket.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line, "{}\n");
        socket.shutdown(Shutdown::Write).unwrap();
        reader.read_to_string(&mut line).unwrap();
    }

    fn log(&self) -> Vec<String> {
        let log = std::fs::read_to_string(self.dir.path().join("log")).unwrap();
        log.lines().map(Into::into).collect()
    }

    fn end(&mut self) {
        drop(self.node.stdin.take());
        assert!(self.node.wait().unwrap().success());
        assert!(!self.dir.path().join("pages").exists());
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.node.kill();
        let _ = self.node.wait();
    }
}

#[test]
fn a_browser_is_lent_again_when_its_page_is_closed() {
    let mut host = Host::start("");
    host.case();
    // The case has waited for its page, so its server can end.
    assert_eq!(host.log()[..3], ["launch 1", "context 1 in 1", "closed 1"]);
    host.case();
    // Context 2 empties the clipboard, and only after the page is closed.
    assert_eq!(
        host.log()[3..7],
        ["context 2 in 1", "emptied", "context 3 in 1", "closed 3"]
    );
    host.end();
}

#[test]
fn a_browser_that_does_not_close_its_page_is_not_lent_again() {
    let mut host = Host::start("1");
    host.case();
    host.case();
    assert_eq!(
        host.log()[..4],
        ["launch 1", "context 1 in 1", "end 1", "launch 2"]
    );
    host.end();
}
