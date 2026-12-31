//! `rust_data = true`: Rust evaluates supported data operations on the case's connection.
//!
//! PostgreSQL lends its socket to the data process. SQLite has no server socket, so Rust
//! prepares the supported queries and PHP executes them on the PDO that owns the transaction.
use super::{Suite, browser, digest_text};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
#[cfg(unix)]
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

pub(super) struct Data {
    process: Child,
    application_lock: Option<std::fs::File>,
    folder: tempfile::TempDir,
    driver: &'static str,
    /// Where the steps of the last run stay, one per line: who made the rows, the step and why PHP made them.
    kept: PathBuf,
}

impl Data {
    pub(super) fn start(suite: &Suite) -> Result<Self> {
        let env = super::rust::php_env(suite);
        let configured = env.get("DB_CONNECTION").map(String::as_str);
        let (mut command, driver, application_lock, _build_lock) = match configured {
            Some("pgsql" | "mysql" | "mariadb") => {
                let (binary, lock, build) = browser::data(suite)?;
                (Command::new(binary), "pgsql", Some(lock), Some(build))
            }
            // Laravel connection names are configurable. The PHP worker checks the actual driver.
            _ => {
                // On Linux this still addresses the running build if Cargo replaced its file.
                #[cfg(target_os = "linux")]
                let executable = PathBuf::from("/proc/self/exe");
                #[cfg(not(target_os = "linux"))]
                let executable = std::env::current_exe()?;
                let mut command = Command::new(executable);
                command.args(["suite", "__data-sqlite"]);
                (command, "sqlite", None, None)
            }
        };
        let home = suite.base.join(".laravel-test/data");
        std::fs::create_dir_all(&home)?;
        super::rust::write_if_changed(&home.join(".gitignore"), b"*\n")?;
        // The path of a Unix socket has at most 103 bytes on macOS, and the temporary folder can be long.
        let folder = tempfile::Builder::new()
            .prefix("laravel-test-")
            .tempdir_in("/tmp")?;
        // What PHP is told, such as CACHE_STORE=array, has other names in laravel-rust.
        let kept = std::env::vars_os().filter(|(name, _)| {
            ["PATH", "HOME", "TMPDIR", "LARAVEL_TESTING_RS_DATA_DEBUG"]
                .iter()
                .any(|known| name == known)
        });
        let mut process = command
            .env_clear()
            .envs(kept)
            .arg(folder.path().join("data.sock"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .with_context(|| format!("Cannot start the {driver} data process"))?;
        let mut ready = String::new();
        let output = process.stdout.take().context("No output of the data")?;
        BufReader::new(output).read_line(&mut ready)?;
        let kept = home.join("steps.jsonl");
        let data = Self {
            process,
            application_lock: application_lock,
            folder,
            driver,
            kept,
        };
        ensure!(
            ready.trim() == "ready",
            "The process of the data in Rust did not start"
        );
        Ok(data)
    }

    fn log(&self) -> PathBuf {
        self.folder.path().join("steps.log")
    }

    pub(super) fn variables(&self) -> [(&'static str, PathBuf); 3] {
        [
            (
                "LARAVEL_TESTING_RS_DATA",
                self.folder.path().join("data.sock"),
            ),
            ("LARAVEL_TESTING_RS_DATA_LOG", self.log()),
            ("LARAVEL_TESTING_RS_DATA_DRIVER", self.driver.into()),
        ]
    }

    /// Who made the rows, and why PHP made some.
    pub(super) fn report(&self) -> String {
        let steps = std::fs::read_to_string(self.log()).unwrap_or_default();
        let mut text = summary(&steps);
        let publish = || -> Result<()> {
            let file = super::temporary_output(self.kept.parent().context("Data report folder")?)?;
            std::fs::write(file.path(), &steps)?;
            file.persist(&self.kept)?;
            Ok(())
        };
        if !steps.is_empty() && publish().is_ok() {
            text.push_str(&format!("\n  All of them: {}", self.kept.display()));
        }
        text
    }
}

pub(super) fn parent_lock(suite: &Suite) -> String {
    format!(
        "LARAVEL_TESTING_RS_APPLICATION_LOCK_{}",
        digest_text(&format!("{:?}", suite.base))
    )
}

/// `suite data [--config FILE] COMMAND [ARGUMENT]...`: runs a command, such as the browser tests of `migrate`,
/// whose cases have a PHP process each, with the process of the data.
pub(super) fn wrap(args: &[String]) -> Result<()> {
    let (config, command) = match args {
        [flag, config, command @ ..] if flag == "--config" => (config.as_str(), command),
        _ => ("laravel-testing.toml", args),
    };
    let [program, arguments @ ..] = command else {
        bail!("Usage: cargo laravel-test suite data [--config FILE] COMMAND [ARGUMENT]...");
    };
    let suite = Suite::load(&PathBuf::from(config))?;
    let data = Data::start(&suite)?;
    let mut command = Command::new(program);
    if data.application_lock.is_some() {
        command.env(parent_lock(&suite), "1");
    }
    let status = command
        .args(arguments)
        .envs(data.variables())
        // The PHP of the suite reads this file itself, and the one of a case does it for this variable.
        .env(
            "LARAVEL_TESTING_RS_DATA_PHP",
            suite.asset("runner/rust-data.php"),
        )
        .env("LARAVEL_TESTING_RS_DATA_ROOT", &suite.root)
        .status()
        .with_context(|| format!("Cannot start {program}"))?;
    println!("{}", data.report());
    drop(data);
    if !status.success() {
        std::process::exit(status.code().unwrap_or(1));
    }
    Ok(())
}

/// SQLite queries are executed by PHP on its existing PDO, including for in-memory databases.
#[cfg(unix)]
pub(super) fn sqlite(path: &str) -> Result<()> {
    use std::os::unix::net::{UnixListener, UnixStream};
    let listener = UnixListener::bind(path)?;
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
        std::process::exit(0);
    });
    println!("ready");
    for stream in listener.incoming() {
        let mut stream = stream?;
        std::thread::Builder::new().spawn(move || {
            if let Err(error) = sqlite_queries(&mut stream) {
                eprintln!("SQLite data process: {error:#}");
            }
        })?;
    }

    fn sqlite_queries(stream: &mut UnixStream) -> Result<()> {
        loop {
            let mut size = [0; 4];
            if stream.read(&mut size[..1])? == 0 {
                return Ok(());
            }
            stream.read_exact(&mut size[1..])?;
            let size = u32::from_be_bytes(size);
            ensure!(size <= 1024 * 1024, "SQLite data request is too large");
            let mut bytes = vec![0; size as usize];
            stream.read_exact(&mut bytes)?;
            let request = serde_json::from_slice(&bytes)?;
            let response = match sqlite_query(&request) {
                Ok(query) => serde_json::json!({"query": query}),
                Err(error) => serde_json::json!({"php": format!("needs PHP ({error})")}),
            };
            let bytes = serde_json::to_vec(&response)?;
            stream.write_all(&u32::try_from(bytes.len())?.to_be_bytes())?;
            stream.write_all(&bytes)?;
        }
    }

    Ok(())
}

#[cfg(not(unix))]
pub(super) fn sqlite(_: &str) -> Result<()> {
    bail!("needs PHP (the SQLite data process requires Unix sockets)")
}

#[cfg(any(unix, test))]
fn sqlite_query(request: &serde_json::Value) -> Result<String> {
    fn identifier(name: &str) -> Result<String> {
        ensure!(
            !name.is_empty()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'),
            "SQLite table or column name requires Laravel's query grammar"
        );
        Ok(format!("\"{name}\""))
    }
    let table = request["table"]
        .as_str()
        .context("SQLite table name is missing")?;
    let prefix = request["prefix"]
        .as_str()
        .context("SQLite table prefix is missing")?;
    ensure!(!table.is_empty(), "SQLite table name is empty");
    let table = identifier(&format!("{prefix}{table}"))?;
    match request["step"].as_u64() {
        Some(3) => Ok(format!("select count(*) as \"aggregate\" from {table}")),
        Some(2) => {
            let columns = request["columns"]
                .as_array()
                .context("SQLite columns are missing")?;
            let conditions = columns
                .iter()
                .map(|column| {
                    let name = identifier(
                        column[0]
                            .as_str()
                            .context("SQLite column name is missing")?,
                    )?;
                    let null = column[1]
                        .as_bool()
                        .context("SQLite column has no binding type")?;
                    Ok(format!("{name} {}", if null { "is null" } else { "= ?" }))
                })
                .collect::<Result<Vec<_>>>()?;
            let filter = if conditions.is_empty() {
                String::new()
            } else {
                format!(" where ({})", conditions.join(" and "))
            };
            Ok(format!(
                "select exists(select * from {table}{filter}) as \"exists\""
            ))
        }
        _ => bail!("SQLite data step is unsupported"),
    }
}

fn summary(log: &str) -> String {
    let steps: Vec<(String, String, String, String)> = log
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let count = |who: &str, kind: &str| {
        steps
            .iter()
            .filter(|step| step.0 == who && step.3 == kind)
            .count()
    };
    let mut text = format!(
        "Factories: {} in Rust, {} in PHP. Questions about the rows: {} in Rust, {} in PHP",
        count("rust", "rows"),
        count("php", "rows"),
        count("rust", "reads"),
        count("php", "reads")
    );
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    for (_, _, why, _) in steps.iter().filter(|step| step.0 == "php") {
        let why = why.trim_start_matches("needs PHP (").trim_end_matches(')');
        *reasons
            .entry(why.lines().next().unwrap_or_default().to_owned())
            .or_default() += 1;
    }
    let mut reasons: Vec<(String, usize)> = reasons.into_iter().collect();
    reasons.sort_by(|(a, one), (b, other)| other.cmp(one).then_with(|| a.cmp(b)));
    for (why, count) in reasons.iter().take(10) {
        text.push_str(&format!("\n  {count} in PHP: {why}"));
    }
    for (_, step, why, _) in steps.iter().filter(|step| step.0 == "differs") {
        text.push_str(&format!("\n  Differs: {step}: {why}"));
    }
    text
}

impl Drop for Data {
    fn drop(&mut self) {
        // It ends with its input.
        drop(self.process.stdin.take());
        let _ = self.process.wait();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_summary_says_why_php_made_the_rows() {
        let log = "[\"rust\",\"A::factory()->create()\",\"\",\"rows\"]\n[\"php\",\"B::factory()->create()\",\"needs PHP (B runs PHP)\",\"rows\"]\n[\"rust\",\"assertDatabaseHas\",\"\",\"reads\"]\n[\"differs\",\"A::count()\",\"PHP says 1 and Rust 2\",\"reads\"]\nhalf a li";
        assert_eq!(
            super::summary(log),
            "Factories: 1 in Rust, 1 in PHP. Questions about the rows: 1 in Rust, 0 in PHP\n  1 in PHP: B runs PHP\n  Differs: A::count(): PHP says 1 and Rust 2"
        );
    }
}
