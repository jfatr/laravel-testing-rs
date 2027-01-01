use crate::process::Start;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::tia::cargo::Artifact;

const NULL_DEVICE: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

pub struct Listing {
    pub tests: Vec<String>,
    pub ignored: Vec<String>,
}

/// Lists the tests of a libtest-compatible binary, or `None` when its harness cannot list.
pub fn list(artifact: &Artifact, binary: &Path) -> Option<Listing> {
    let all = list_with(artifact, binary, &[])?;
    let ignored = list_with(artifact, binary, &["--ignored"]).unwrap_or_default();
    let tests = all
        .into_iter()
        .filter(|name| !ignored.contains(name))
        .collect();
    Some(Listing { tests, ignored })
}

fn list_with(artifact: &Artifact, binary: &Path, extra: &[&str]) -> Option<Vec<String>> {
    let output = base_command(artifact, binary)
        .args(["--list", "--format", "terse"])
        .args(extra)
        .env("LLVM_PROFILE_FILE", NULL_DEVICE)
        .answer_with(Stdio::null())
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.strip_suffix(": test"))
            .map(str::to_string)
            .collect(),
    )
}

/// Returns a command for `binary` set up the way cargo and nextest run test binaries.
pub fn base_command(artifact: &Artifact, binary: &Path) -> Command {
    let mut command = Command::new(binary);
    command
        .current_dir(&artifact.manifest_dir)
        .env("CARGO_MANIFEST_DIR", &artifact.manifest_dir)
        .env("CARGO_PKG_NAME", &artifact.package)
        .env("CARGO_CRATE_NAME", artifact.target_name.replace('-', "_"))
        .env(LIBRARY_PATH_ENV, library_path(binary));
    command
}

const LIBRARY_PATH_ENV: &str = if cfg!(target_os = "macos") {
    "DYLD_FALLBACK_LIBRARY_PATH"
} else if cfg!(windows) {
    "PATH"
} else {
    "LD_LIBRARY_PATH"
};

/// Returns the dynamic library search path cargo gives test binaries: their own directory and the sysroot.
fn library_path(binary: &Path) -> std::ffi::OsString {
    static SYSROOT_LIBS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    let sysroot_libs = SYSROOT_LIBS.get_or_init(|| {
        let Ok(output) = Command::new("rustc").args(["--print", "sysroot"]).answer() else {
            return Vec::new();
        };
        let sysroot = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
        let mut libs = vec![sysroot.join("lib")];
        if let Some(host) = crate::tia::llvm::rustc_field("host") {
            libs.push(sysroot.join("lib/rustlib").join(host).join("lib"));
        }
        libs
    });
    let mut paths: Vec<PathBuf> = binary.parent().map(Path::to_path_buf).into_iter().collect();
    paths.extend(sysroot_libs.iter().cloned());
    if let Some(existing) = std::env::var_os(LIBRARY_PATH_ENV) {
        paths.extend(std::env::split_paths(&existing));
    } else if cfg!(target_os = "macos") {
        paths.extend([PathBuf::from("/usr/local/lib"), PathBuf::from("/usr/lib")]);
    }
    std::env::join_paths(paths).unwrap_or_default()
}

pub struct Outcome {
    pub passed: bool,
    pub elapsed: Duration,
    pub output: String,
}

/// Runs one test (or the whole binary when `test` is `None`) in its own process.
pub fn run_one(
    artifact: &Artifact,
    binary: &Path,
    test: Option<&str>,
    include_ignored: bool,
    profile_pattern: Option<&Path>,
    env: &[(&str, &Path)],
    timeout: Duration,
) -> Result<Outcome> {
    let mut command = base_command(artifact, binary);
    if let Some(name) = test {
        command.args(["--exact", name, "--test-threads=1"]);
    }
    if include_ignored {
        command.arg("--include-ignored");
    }
    if let Some(pattern) = profile_pattern {
        command.env("LLVM_PROFILE_FILE", pattern);
    }
    command.envs(env.iter().copied());
    let log = tempfile_path()?;
    let file = std::fs::File::create(&log)?;
    command
        .stdout(file.try_clone()?)
        .stderr(file)
        .stdin(Stdio::null());
    let started = Instant::now();
    let mut child = command
        .launch()
        .with_context(|| format!("spawning {}", binary.display()))?;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let output = std::fs::read_to_string(&log).unwrap_or_default();
    let _ = std::fs::remove_file(&log);
    Ok(Outcome {
        passed: status.is_some_and(|s| s.success()),
        elapsed: started.elapsed(),
        output,
    })
}

fn tempfile_path() -> Result<std::path::PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    Ok(std::env::temp_dir().join(format!("laravel-tia-{}-{id}.log", std::process::id())))
}
