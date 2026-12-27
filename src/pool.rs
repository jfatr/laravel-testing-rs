//! The CLI owns processes for one round. The test binary leases one slot per case.
#[path = "octane.rs"]
mod octane;
use crate::Php;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;
const KEY: &str = "LARAVEL_TEST_POOL_DIR";
#[derive(Serialize, Deserialize)]
struct Slot {
    dir: PathBuf,
    url: String,
}
struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
pub struct Pool {
    workers: Vec<Worker>,
    owner: Option<octane::Owner>,
    root: TempDir,
}
impl Pool {
    pub fn start(cfg: &Php, size: usize) -> Result<Self> {
        ensure!(size > 0, "empty PHP pool");
        let router = cfg
            .path
            .join(&cfg.router)
            .canonicalize()
            .context("missing PHP router")?;
        let mut pool = Self {
            workers: Vec::new(),
            owner: None,
            root: tempfile::tempdir()?,
        };
        let root = pool.root.path().canonicalize()?;
        let wrapper = root.join("pool-router.php");
        fs::write(&wrapper, include_str!("../php/pool-router.php"))?;
        let mut pending = Vec::new();
        for i in 0..size {
            let dir = root.join(i.to_string());
            fs::create_dir(&dir)?;
            File::create(dir.join("lock"))?;
            let mut worker = Worker(
                Command::new("php")
                    .current_dir(&cfg.path)
                    .args(["-S", "127.0.0.1:0"])
                    .arg(&wrapper)
                    .env_remove("PHP_CLI_SERVER_WORKERS")
                    .env("APP_ENV", "testing")
                    .env("LARAVEL_TEST_ROUTER", &router)
                    .env("LARAVEL_TEST_SLOT", &dir)
                    .stderr(Stdio::piped())
                    .stdout(Stdio::null())
                    .spawn()
                    .context("cannot start PHP worker")?,
            );
            let stderr = worker.0.stderr.take().unwrap();
            let (tx, rx) = mpsc::channel();
            thread::spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if let Some(port) = super::startup_port(&line) {
                        let _ = tx.send(port);
                    } else if !line.ends_with(" Accepted") && !line.ends_with(" Closing") {
                        eprintln!("PHP worker {i}: {line}");
                    }
                }
            });
            pending.push((dir, rx));
            pool.workers.push(worker);
        }
        let mut slots = vec![];
        for (i, (dir, rx)) in pending.into_iter().enumerate() {
            let port = rx
                .recv_timeout(Duration::from_secs(10))
                .with_context(|| format!("PHP worker {i} did not start"))?;
            slots.push(Slot {
                dir,
                url: format!("http://127.0.0.1:{port}"),
            });
        }
        fs::write(root.join("slots.json"), serde_json::to_vec(&slots)?)?;
        Ok(pool)
    }
    pub fn attach(&self, cmd: &mut Command) {
        cmd.env(KEY, self.root.path());
    }
    pub fn check(&mut self) -> Result<()> {
        for worker in &mut self.workers {
            ensure!(
                worker.0.try_wait()?.is_none(),
                "PHP worker exited during the suite"
            );
        }
        Ok(())
    }
}

pub struct Lease {
    pub url: String,
    pub id: String,
    pub dir: TempDir,
    marker: PathBuf,
    _lock: File,
}
impl Drop for Lease {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.marker);
    }
}
impl Lease {
    pub async fn acquire() -> Result<Option<Self>> {
        let Some(root) = std::env::var_os(KEY) else {
            return Ok(None);
        };
        Self::from_root(PathBuf::from(root)).await.map(Some)
    }
    async fn from_root(root: PathBuf) -> Result<Self> {
        let slots: Vec<Slot> = serde_json::from_slice(&fs::read(root.join("slots.json"))?)?;
        let start = Instant::now();
        loop {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            ensure!(!slots.is_empty(), "no slots available");
            let first = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % slots.len();
            for slot in slots[first..].iter().chain(&slots[..first]) {
                let lock = File::options()
                    .read(true)
                    .write(true)
                    .open(slot.dir.join("lock"))?;
                match lock.try_lock() {
                    Ok(()) => {}
                    Err(std::fs::TryLockError::WouldBlock) => continue,
                    Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
                }
                let dir = tempfile::Builder::new()
                    .prefix("case-")
                    .rand_bytes(18)
                    .tempdir_in(&slot.dir)?;
                let id = dir.path().file_name().unwrap().to_str().unwrap().to_owned();
                let marker = slot.dir.join("active");
                fs::write(&marker, &id)?;
                return Ok(Self {
                    url: slot.url.clone(),
                    id,
                    dir,
                    marker,
                    _lock: lock,
                });
            }
            ensure!(
                start.elapsed() < Duration::from_secs(30),
                "timeout waiting for a PHP slot"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::Recorder;

    #[tokio::test]
    async fn late_request_does_not_enter_the_next_case() {
        let mut pool = Pool::start(
            &Php {
                path: "php".into(),
                router: "router.php".into(),
                pool: true,
            },
            1,
        )
        .unwrap();
        let root = pool.root.path().to_owned();
        let pid = pool.workers[0].0.id();
        let client = crate::http_client("http://127.0.0.1");
        let first = Lease::from_root(root.clone()).await.unwrap();
        let mut log = Recorder::create(&first.dir.path().join("effects.jsonl"));
        let target = format!("{}/api/issue", first.url);
        let post = |id: &str| client.post(&target).header("x-laravel-test-case", id);
        assert_eq!(
            post(&first.id).send().await.unwrap().text().await.unwrap(),
            "Issued"
        );
        assert_eq!(log.count("sent", "Receipt"), 1);
        let late = post(&first.id);
        let old_dir = first.dir.path().to_owned();
        drop(log);
        drop(first);
        assert!(!old_dir.exists());
        let next = Lease::from_root(root.clone()).await.unwrap();
        let mut next_log = Recorder::create(&next.dir.path().join("effects.jsonl"));
        assert_eq!(late.send().await.unwrap().status(), 409);
        assert_eq!(client.post(&target).send().await.unwrap().status(), 409);
        let home = client
            .get(&next.url)
            .header("x-laravel-test-case", &next.id)
            .send()
            .await
            .unwrap();
        assert!(home.text().await.unwrap().contains("Submit"));
        for (kind, name) in [
            ("sent", "Receipt"),
            ("queued", "Receipt"),
            ("pushed", "GeneratePdf"),
        ] {
            assert_eq!(next_log.count(kind, name), 0);
        }
        assert_eq!(
            post(&next.id).send().await.unwrap().text().await.unwrap(),
            "Issued"
        );
        assert_eq!(next_log.count("pushed", "GeneratePdf"), 1);
        assert_eq!(pid, pool.workers[0].0.id());
        pool.check().unwrap();
        drop(next_log);
        drop(next);
        drop(pool);
        assert!(!root.exists());
    }
    #[tokio::test]
    async fn two_simultaneous_leases_get_distinct_workers() {
        let pool = Pool::start(
            &Php {
                path: "php".into(),
                router: "router.php".into(),
                pool: true,
            },
            2,
        )
        .unwrap();
        let root = pool.root.path().to_owned();
        let a = Lease::from_root(root.clone()).await.unwrap();
        let b = Lease::from_root(root.clone()).await.unwrap();
        assert_ne!(a.url, b.url);
        let wait = Lease::from_root(root);
        tokio::pin!(wait);
        assert!(
            tokio::time::timeout(Duration::from_millis(30), &mut wait)
                .await
                .is_err()
        );
        let old = a.url.clone();
        drop(a);
        let c = wait.await.unwrap();
        assert_eq!(c.url, old);
    }
}
