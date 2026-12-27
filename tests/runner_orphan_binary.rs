#![cfg(unix)]
//! A test binary has the sockets of its pool: when a signal kills the pool, a case would wait on them
//! for ever, with the lock of what it inherited.
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const BATCH: &str = r#"
#![allow(dead_code, unused)]
include!("runtime.rs");
include!("batch.rs");
fn main() -> Result<()> {
    run_batch(&[("case_f0_0", || {
        let alive = std::fs::File::create("alive")?;
        alive.lock()?;
        std::fs::write("started", "")?;
        std::thread::sleep(std::time::Duration::from_secs(120));
        Ok(())
    })], &[])
}
"#;

#[test]
fn a_binary_ends_with_its_pool() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().canonicalize().unwrap();
    let unit = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/unit");
    for file in ["runtime.rs", "batch.rs"] {
        std::fs::copy(unit.join(file), dir.join(file)).unwrap();
    }
    std::fs::write(dir.join("tests.rs"), BATCH).unwrap();
    let built = Command::new("rustc")
        .current_dir(&dir)
        .args(["--edition", "2021", "tests.rs", "-o", "run"])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let mut pool = Command::new("sh")
        .current_dir(&dir)
        .args(["-c", "UNIT_OCTANE_POOL=$$ ./run & wait"])
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let limit = |what: &str, done: &dyn Fn() -> bool| {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(60), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    limit("the case did not start", &|| dir.join("started").exists());
    // An exited orphan can stay a zombie under a container's PID 1. Its PID still
    // answers kill -0, but its file descriptions and locks are already gone.
    let alive = std::fs::File::open(dir.join("alive")).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert!(matches!(
        alive.try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    pool.kill().unwrap();
    pool.wait().unwrap();
    limit("the binary goes on without its pool", &|| {
        alive.try_lock().is_ok()
    });
}
