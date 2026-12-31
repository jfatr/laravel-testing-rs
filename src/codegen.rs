// The compiler of the batches. Forge (https://github.com/0xtlt/forge) generates the code instead of
// LLVM where a release of it is known: a build takes about a third less CPU, which the runs that
// share the machine use. It needs the Rust release it was built for, which rustup installs, and its
// release archive is checked against the digest below. When anything of it is missing or fails, the
// batches compile with the rustc on PATH.
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const FORGE_VERSION: &str = "v0.3.0";
const FORGE_TOOLCHAIN: &str = "1.101.0";

// The release archives of FORGE_VERSION, by target.
const FORGE_RELEASES: &[(&str, &str)] = &[
    (
        "aarch64-apple-darwin",
        "f0a09017ce229f696278d63c19e6d25d1ed1023b75352d53e3baacda987d0e09",
    ),
    (
        "aarch64-unknown-linux-gnu",
        "76e9ace42aec461f8e4ea5b189078f10dde161746b4520e2f121835abbeb47d5",
    ),
    (
        "x86_64-unknown-linux-gnu",
        "e2f921c2a88765954240a2792266e385a6cbb1c0570dd123e7ba763e0b007ceb",
    ),
];

pub struct Rustc {
    program: PathBuf,
    args: Vec<String>,
    forge: bool,
    // What a cached binary depends on: the compiler's version and its code generator.
    pub describe: Vec<u8>,
}

impl Rustc {
    /// Select the compiler. An explicit Forge request may install its toolchain and backend.
    pub fn select(codegen: Option<&str>, provision: bool) -> Result<Self> {
        let override_name = std::env::var("LARAVEL_TESTING_CODEGEN").ok();
        match override_name.as_deref().or(codegen) {
            Some("llvm") => Self::llvm(),
            Some("forge") => Self::forge_or_llvm(true),
            None => Self::forge_or_llvm(provision),
            Some(other) => bail!("Unknown codegen {other:?}: use \"forge\" or \"llvm\""),
        }
    }

    fn forge_or_llvm(provision: bool) -> Result<Self> {
        Self::forge(provision).or_else(|error| {
            if provision {
                eprintln!("Forge is not available, so the batches compile with LLVM: {error:#}");
            }
            Self::llvm()
        })
    }

    pub fn llvm() -> Result<Self> {
        let mut rustc = Rustc {
            program: "rustc".into(),
            args: Vec::new(),
            forge: false,
            describe: Vec::new(),
        };
        rustc.describe = rustc.version()?;
        Ok(rustc)
    }

    fn forge(provision: bool) -> Result<Self> {
        let target = target();
        let Some(&(_, sha256)) = FORGE_RELEASES.iter().find(|(name, _)| *name == target) else {
            bail!("no release of Forge {FORGE_VERSION} for {target}");
        };
        let home = std::env::var_os("HOME").context("HOME is not set")?;
        let dir = Path::new(&home)
            .join(".cache/laravel-testing-rs/forge")
            .join(FORGE_VERSION)
            .join(&target);
        let backend = dir.join(backend());
        if !backend.is_file() {
            ensure!(provision, "Forge is not installed");
            // Before a download that would be of no use without it.
            let rustup = Command::new("rustup").arg("--version").output();
            ensure!(
                rustup.is_ok_and(|out| out.status.success()),
                "it needs rustup"
            );
            install(&dir, &target, sha256)?;
        }
        let program = toolchain(provision)?;
        let mut rustc = Rustc {
            program,
            args: vec![format!("-Zcodegen-backend={}", backend.display())],
            forge: true,
            describe: Vec::new(),
        };
        rustc.describe = rustc.version()?;
        rustc
            .describe
            .extend(format!("codegen forge {FORGE_VERSION} {sha256}\n").bytes());
        // Once per toolchain: the program of the check is a new executable, which macOS checks
        // before it runs, one at a time for the whole machine.
        let checked = dir.join("checked");
        if fs::read(&checked).ok().as_deref() != Some(rustc.describe.as_slice()) {
            rustc.check()?;
            let _ = fs::write(&checked, &rustc.describe);
        }
        Ok(rustc)
    }

    /// What to add to the error of a build: only a program of one line has tried the backend.
    pub fn advice(&self) -> &'static str {
        if self.forge {
            ". It compiled with Forge: LARAVEL_TESTING_CODEGEN=llvm compiles with LLVM"
        } else {
            ""
        }
    }

    pub fn is_forge(&self) -> bool {
        self.forge
    }

    pub fn name(&self) -> &'static str {
        if self.forge { "Forge" } else { "LLVM" }
    }

    /// A `cargo` command that compiles with this compiler: with LLVM, as it was; with Forge, the
    /// toolchain's rustc and the backend's flag after the caller's own flags.
    pub fn cargo(&self, command: &mut Command) {
        if !self.forge {
            return;
        }
        let mut flags: Vec<String> = match std::env::var("CARGO_ENCODED_RUSTFLAGS") {
            Ok(encoded) => encoded
                .split('\x1f')
                .filter(|flag| !flag.is_empty())
                .map(str::to_owned)
                .collect(),
            Err(_) => std::env::var("RUSTFLAGS")
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
        };
        flags.extend(self.args.iter().cloned());
        command
            .env("RUSTC", &self.program)
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
            .env_remove("RUSTFLAGS");
        let rustc = self.command();
        for (key, value) in rustc.get_envs() {
            if let Some(value) = value {
                command.env(key, value);
            }
        }
    }

    pub fn executable(&self) -> Option<PathBuf> {
        if self.program.components().count() > 1 {
            return self.program.canonicalize().ok();
        }
        let path = std::env::var_os("PATH")?;
        std::env::split_paths(&path)
            .map(|dir| dir.join(&self.program))
            .find(|path| path.is_file())?
            .canonicalize()
            .ok()
    }

    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        // Forge's flag is unstable; the release it was built for accepts it this way.
        if self.forge {
            command.env("RUSTC_BOOTSTRAP", "1");
            // As rustup does for the rustc it runs: the tools of the toolchain, such as the strip
            // of -Cstrip, load the toolchain's own libraries. On Linux they find them by themselves.
            if cfg!(target_os = "macos")
                && let Some(lib) = self
                    .program
                    .parent()
                    .and_then(Path::parent)
                    .map(|t| t.join("lib"))
            {
                command.env("DYLD_FALLBACK_LIBRARY_PATH", lib);
            }
        }
        command
    }

    fn version(&self) -> Result<Vec<u8>> {
        let out = self
            .command()
            .arg("-vV")
            .output()
            .with_context(|| format!("Cannot run {}", self.program.display()))?;
        ensure!(
            out.status.success(),
            "{} -vV failed: {}",
            self.program.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
        Ok(out.stdout)
    }

    // A program it compiles runs, or the batches use LLVM.
    fn check(&self) -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join("check.rs"),
            "fn main() { println!(\"{}\", 6 * 7); }\n",
        )?;
        let out = self
            .command()
            .arg("--edition=2021")
            .arg(dir.path().join("check.rs"))
            .arg("-o")
            .arg(dir.path().join("check"))
            .output()?;
        ensure!(
            out.status.success(),
            "it cannot compile: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
        let run = Command::new(dir.path().join("check")).output()?;
        ensure!(
            run.status.success() && run.stdout == b"42\n",
            "what it compiles does not run"
        );
        Ok(())
    }
}

/// The cargo configuration that gives rustc flags to the crate in `dir`. The backend's flag goes in
/// the environment, which would replace them.
pub fn configured_flags(dir: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cargo")));
    dir.ancestors()
        .map(|dir| dir.join(".cargo"))
        .chain(home)
        .flat_map(|dir| [dir.join("config.toml"), dir.join("config")])
        .find(|path| fs::read_to_string(path).is_ok_and(|text| text.contains("rustflags")))
}

// The machine's target, as the releases name it. Forge's Linux releases need glibc: with musl, the
// target has none.
fn target() -> String {
    let system = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else if cfg!(all(target_os = "linux", target_env = "gnu")) {
        "unknown-linux-gnu"
    } else if cfg!(all(target_os = "linux", target_env = "musl")) {
        "unknown-linux-musl"
    } else {
        std::env::consts::OS
    };
    format!("{}-{system}", std::env::consts::ARCH)
}

// The unversioned backend targets the release's default rustc, which must be FORGE_TOOLCHAIN: those
// of its other rustc releases are in `backend/<version>/`.
fn backend() -> String {
    format!(
        "backend/librustc_codegen_forge{}",
        std::env::consts::DLL_SUFFIX
    )
}

// The rustc of FORGE_TOOLCHAIN, installed by rustup when missing.
fn toolchain(provision: bool) -> Result<PathBuf> {
    let which = || {
        Command::new("rustup")
            .args(["which", "--toolchain", FORGE_TOOLCHAIN, "rustc"])
            // Recent rustup can install the toolchain as a side effect of lookup.
            .env("RUSTUP_AUTO_INSTALL", "0")
            .output()
    };
    let mut out = which().context("Cannot run rustup")?;
    if !out.status.success() {
        ensure!(provision, "Rust {FORGE_TOOLCHAIN} is not installed");
        eprintln!("Installing Rust {FORGE_TOOLCHAIN} for Forge");
        let status = Command::new("rustup")
            .args([
                "toolchain",
                "install",
                FORGE_TOOLCHAIN,
                "--profile",
                "minimal",
            ])
            .status()?;
        ensure!(
            status.success(),
            "rustup could not install Rust {FORGE_TOOLCHAIN}"
        );
        out = which()?;
        ensure!(
            out.status.success(),
            "rustup has no rustc for Rust {FORGE_TOOLCHAIN}"
        );
    }
    Ok(PathBuf::from(String::from_utf8(out.stdout)?.trim()))
}

// Download the release archive, check its digest and unpack it. Jobs of one machine may do it at
// once: each unpacks into a folder of its own and the first to finish keeps its copy.
fn install(dir: &Path, target: &str, sha256: &str) -> Result<()> {
    let parent = dir.parent().context("Forge folder")?;
    fs::create_dir_all(parent)?;
    let stage = tempfile::Builder::new()
        .prefix(".forge-")
        .tempdir_in(parent)?;
    let archive = stage.path().join("forge.tar.gz");
    let url = format!(
        "https://github.com/0xtlt/forge/releases/download/{FORGE_VERSION}/forge-{FORGE_VERSION}-{target}.tar.gz"
    );
    eprintln!("Downloading Forge {FORGE_VERSION}");
    let status = Command::new("curl")
        // Without these, every run would wait minutes for a network that does not answer.
        .args(["--connect-timeout", "10"])
        .args(["--speed-limit", "10000", "--speed-time", "20"])
        .args(["-fsSL", "--retry", "2", "-o"])
        .arg(&archive)
        .arg(&url)
        .status()
        .context("Cannot run curl")?;
    ensure!(status.success(), "cannot download {url}");
    let found = crate::suite::hex(&Sha256::digest(fs::read(&archive)?));
    ensure!(
        found == sha256,
        "the archive of Forge {FORGE_VERSION} has digest {found}, not {sha256}"
    );
    let unpacked = stage.path().join("forge");
    fs::create_dir(&unpacked)?;
    let status = Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(&unpacked)
        .status()
        .context("Cannot run tar")?;
    ensure!(status.success(), "cannot unpack the archive of Forge");
    ensure!(
        unpacked.join(backend()).is_file(),
        "the archive of Forge has no backend"
    );
    if fs::rename(&unpacked, dir).is_err() && !dir.join(backend()).is_file() {
        bail!("cannot install Forge in {}", dir.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::configured_flags;

    #[test]
    fn the_flags_of_the_cargo_configuration_are_seen() {
        let dir = tempfile::tempdir().unwrap();
        let inner = dir.path().join("a/b");
        std::fs::create_dir_all(dir.path().join(".cargo")).unwrap();
        std::fs::create_dir_all(&inner).unwrap();
        let config = dir.path().join(".cargo/config.toml");
        std::fs::write(&config, "[build]\njobs = 2\n").unwrap();
        assert_ne!(configured_flags(&inner), Some(config.clone()));
        std::fs::write(&config, "[build]\nrustflags = [\"--cfg\", \"a\"]\n").unwrap();
        assert_eq!(configured_flags(&inner), Some(config));
    }
}
