//! One single-thread Octane process per leased slot, one database owner per round.
use super::{KEY, Pool, Slot, Worker};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn port() -> Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}
fn ready(p: u16) -> bool {
    let check = || -> Result<bool> {
        let mut stream = TcpStream::connect(("127.0.0.1", p))?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.write_all(b"GET /ready HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")?;
        let mut s = String::new();
        stream.take(16384).read_to_string(&mut s)?;
        Ok(s.starts_with("HTTP/1.1 200") && s.contains("dev-master"))
    };
    check().unwrap_or(false)
}
pub(super) struct Owner(pub Child);
impl Owner {
    fn close(&mut self) -> Result<()> {
        drop(self.0.stdin.take());
        ensure!(self.0.wait()?.success(), "database cleanup failed");
        Ok(())
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        if let Err(e) = self.close() {
            eprintln!("{e}");
        }
    }
}
impl Pool {
    pub fn finish(mut self) -> Result<()> {
        self.workers.clear();
        if let Some(mut o) = self.owner.take() {
            o.close()?;
        }
        Ok(())
    }
    pub fn octane(path: &Path, n: usize, driver: &str, redis: bool, max: usize) -> Result<Self> {
        let app = path.canonicalize()?;
        ensure!(
            app.join("vendor/autoload.php").exists(),
            "install Composer dependencies in {}",
            app.display()
        );
        for folder in ["bootstrap/cache", "storage/framework/views", "storage/logs"] {
            fs::create_dir_all(app.join(folder))?;
        }
        let lock: serde_json::Value =
            serde_json::from_slice(&fs::read(app.join("composer.lock"))?)?;
        let reference = lock["packages"]
            .as_array()
            .context("missing packages")?
            .iter()
            .find(|x| x["name"] == "stancl/tenancy" && x["version"] == "dev-master")
            .and_then(|x| x["source"]["reference"].as_str())
            .context("expected Stancl dev-master")?;
        let mut pool = Self {
            workers: vec![],
            owner: None,
            root: tempfile::tempdir()?,
        };
        let root = pool.root.path().canonicalize()?;
        let mut vars = vec![
            ("APP_ENV", "testing".to_string()),
            ("APP_BASE_PATH", app.display().to_string()),
            ("APP_KEY", "A".repeat(32)),
            ("APP_DEBUG", "false".into()),
            ("ENGINE", "octane".into()),
            ("OCTANE_LAB", "1".into()),
            ("LAB_DRIVER", driver.into()),
            ("LAB_STANCL_REF", reference.into()),
            ("MAX_REQUESTS", max.to_string()),
            ("LOG_CHANNEL", "stderr".into()),
            ("CACHE_STORE", "array".into()),
            ("SESSION_DRIVER", "array".into()),
            ("GOMAXPROCS", "2".into()),
            ("LAB_R8", "1".into()),
        ];
        if driver != "sqlite" {
            let tag = if driver == "pgsql" { "PG" } else { "MY" };
            for key in ["PORT", "USER", "PASSWORD"] {
                let var = format!("LAB_{tag}_{key}");
                let value = std::env::var(&var)
                    .or_else(|e| {
                        if key == "PASSWORD" {
                            Ok(String::new())
                        } else {
                            Err(e)
                        }
                    })
                    .with_context(|| format!("missing {var}"))?;
                vars.push((
                    match key {
                        "PORT" => "LAB_PORT",
                        "USER" => "LAB_USER",
                        _ => "LAB_PASSWORD",
                    },
                    value,
                ));
            }
        }
        let cmd = || {
            let mut c = Command::new("frankenphp");
            c.current_dir(&app)
                .envs(vars.iter().cloned())
                .env_remove("PHPRC")
                .env_remove("PHP_INI_SCAN_DIR")
                .env_remove("DB_URL")
                .env_remove("DATABASE_URL");
            c
        };
        let child = cmd()
            .args(["php-cli", "templates.php"])
            .env("LAB_ROOT", &root)
            .env("LAB_SIZE", n.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("cannot start FrankenPHP database owner")?;
        pool.owner = Some(Owner(child));
        let mut line = String::new();
        BufReader::new(pool.owner.as_mut().unwrap().0.stdout.take().unwrap())
            .read_line(&mut line)?;
        let prefixes: Vec<String> = serde_json::from_str(&line).context("template setup failed")?;
        ensure!(prefixes.len() == n, "missing database prefix");
        let mut slots = vec![];
        // Spawn the next slot while earlier Octane processes are booting.
        let mut pending = Vec::new();
        let mut setups = Vec::new();
        let mut redis_pending = Vec::new();
        let mut ports = std::collections::BTreeSet::new();
        let mut next_port = || -> Result<u16> {
            loop {
                let p = port()?;
                if ports.insert(p) {
                    return Ok(p);
                }
            }
        };
        for (i, prefix) in prefixes.iter().enumerate() {
            let dir = root.join(i.to_string());
            fs::create_dir_all(&dir)?;
            File::create(dir.join("lock"))?;
            let redis_port = if redis {
                let r = next_port()?;
                let child = Command::new("redis-server")
                    .current_dir(&dir)
                    .args([
                        "--bind",
                        "127.0.0.1",
                        "--port",
                        &r.to_string(),
                        "--save",
                        "",
                        "--appendonly",
                        "no",
                    ])
                    .stdout(Stdio::null())
                    .spawn()
                    .context("redis-server required by --redis")?;
                pool.workers.push(Worker(child));
                redis_pending.push((pool.workers.len() - 1, r, Instant::now()));
                r
            } else {
                0
            };
            let p = next_port()?;
            let cfg = dir.join("Caddyfile");
            let public = app.join("public");
            let base = public.to_str().context("invalid path")?;
            ensure!(
                !base.contains(['"', '\n', '\r', '{', '}']),
                "unsupported path"
            );
            fs::write(
                &cfg,
                format!(
                    "{{\n admin off\n auto_https off\n frankenphp {{\n num_threads 1\n worker \"{base}/index.php\" 1\n }}\n}}\nhttp://127.0.0.1:{p} {{\n root * \"{base}\"\n php_server {{\n try_files index.php\n }}\n}}\n"
                ),
            )?;
            let log = dir.join("server.log");
            let slot_command = || {
                let mut c = cmd();
                c.env(KEY, &root)
                    .env("LAB_SLOT", &dir)
                    .env("TEST_TOKEN", (i + 1).to_string())
                    .env("LAB_PREFIX", prefix)
                    .env("LAB_REDIS", redis_port.to_string())
                    .env("VIEW_COMPILED_PATH", dir.join("views"))
                    .env_remove("LARAVEL_PARALLEL_TESTING_RECREATE_DATABASES")
                    .env_remove("LARAVEL_PARALLEL_TESTING_DROP_DATABASES");
                c
            };
            // Isolate CLI seeders from Octane's long-lived tenant connections.
            let setup = Worker(
                slot_command()
                    .args(["php-cli", "worker.php"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .spawn()?,
            );
            setups.push((setup, slot_command(), cfg, log, dir, p));
        }
        for (i, (mut setup, mut worker, cfg, log, dir, p)) in setups.into_iter().enumerate() {
            ensure!(
                setup.0.wait()?.success(),
                "parallel setup failed for worker {}",
                i + 1
            );
            let child = worker
                .args(["run", "--adapter", "caddyfile", "--config"])
                .arg(&cfg)
                .stderr(File::create(&log)?)
                .stdout(Stdio::null())
                .spawn()?;
            pool.workers.push(Worker(child));
            pending.push((pool.workers.len() - 1, p, log));
            slots.push(Slot {
                dir,
                url: format!("http://127.0.0.1:{p}"),
            });
        }
        // Launch all children before polling readiness. No case is leased until
        // both services for every slot have answered.
        for (index, port, started) in redis_pending {
            while TcpStream::connect(("127.0.0.1", port)).is_err() {
                ensure!(
                    pool.workers[index].0.try_wait()?.is_none()
                        && started.elapsed() < Duration::from_secs(4),
                    "redis startup"
                );
                thread::sleep(Duration::from_millis(10));
            }
        }
        for (index, p, log) in pending {
            let start = Instant::now();
            while !ready(p) {
                if start.elapsed() > Duration::from_secs(12)
                    || pool.workers[index].0.try_wait()?.is_some()
                {
                    let s = fs::read_to_string(log)?;
                    bail!(
                        "Octane startup failed: {}",
                        s.lines().rev().take(6).collect::<Vec<_>>().join("\n")
                    );
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
        fs::write(root.join("slots.json"), serde_json::to_vec(&slots)?)?;
        Ok(pool)
    }
}
