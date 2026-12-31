#![cfg(any(
    all(target_os = "macos", target_arch = "aarch64"),
    all(
        target_os = "linux",
        target_env = "gnu",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
//! `codegen = "forge"` through the binary, on the systems with a release of Forge: the batches
//! compile with its backend, or with the rustc on PATH when something of it fails.
use sha2::{Digest, Sha256};
use std::env::consts::DLL_SUFFIX;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

const PHP: &str = r#"#!/bin/sh
[ "$1" = -l ] && exit 0
while [ "${1##*/}" != run.php ]; do shift; done
printf 'BATCH 0\nPASS case_f0_0 0.1\n'
echo "PASS case_f0_0 0.1" > "$2/0.results"
touch "$2/0.time"
"#;

/// Notes its first argument, and writes to the path of `-o` a program that is a batch and Forge's check.
const RUSTC: &str = r#"#!/bin/sh
echo "$1" >> "$HOME/rustc.log"
while [ $# -gt 0 ] && [ "$1" != -o ]; do shift; done
[ $# -gt 0 ] || { echo "rustc 1.0.0"; exit 0; }
printf '#!/bin/sh\n[ "$1" ] && echo "case_f0_0: test" || echo 42\n' > "$2"
chmod +x "$2"
"#;

/// Downloads another file than the release's archive.
const CURL: &str = r#"#!/bin/sh
while [ "$1" != -o ]; do shift; done
echo other > "$2"
"#;

/// Has the toolchain only when the folder `toolchain` is there, and cannot install it.
const RUSTUP: &str = r#"#!/bin/sh
[ "$1" = --version ] && exit 0
[ "$1" = which ] && [ "$RUSTUP_AUTO_INSTALL" = 0 ] && [ -d "$HOME/toolchain" ] && echo "$HOME/bin/rustc"
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn batches_compile_with_forge_or_without_it() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let test = "<?php\n";
    let sha256: String = Sha256::digest(test)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    write(&base.join("app/tests/Unit/Alpha.php"), test);
    write(
        &base.join("translated/Unit/Alpha.rs"),
        "pub fn one() -> Result<()> { Ok(()) }\n",
    );
    write(
        &base.join("translated/manifest.json"),
        &format!(
            r#"{{"tests/Unit/Alpha.php": {{"sha256": "{sha256}", "cases": [["one", "one"]]}}}}"#
        ),
    );
    write(
        &base.join("laravel-testing.toml"),
        "root = \"app\"\ntests = \"translated\"\ndatabase = \"app_testing\"\n",
    );
    for (name, script) in [
        ("php", PHP),
        ("rustc", RUSTC),
        ("curl", CURL),
        ("rustup", RUSTUP),
    ] {
        let path = base.join("bin").join(name);
        write(&path, script);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = std::env::var("PATH").unwrap();
    let log = base.join("rustc.log");
    // The output of a run that ends well, and whether a rustc ran with Forge's backend.
    let run = |codegen: Option<&str>| {
        let _ = std::fs::remove_file(&log);
        let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"));
        command
            .current_dir(base)
            .env("PATH", format!("{}:{path}", base.join("bin").display()))
            .env("HOME", base)
            .env_remove("LARAVEL_TESTING_CODEGEN")
            .args(["suite", "test"]);
        if let Some(codegen) = codegen {
            command.env("LARAVEL_TESTING_CODEGEN", codegen);
        }
        let output = command.output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout).to_string()
            + &String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{text}");
        let forge = std::fs::read_to_string(&log)
            .unwrap()
            .contains("-Zcodegen-backend=");
        (text, forge)
    };

    let (text, forge) = run(None);
    assert!(!text.contains("Downloading Forge"), "{text}");
    assert!(text.contains("Compiling with LLVM.") && !forge, "{text}");

    let (text, forge) = run(Some("forge"));
    assert!(text.contains(" has digest "), "{text}");
    assert!(text.contains("Compiling with LLVM.") && !forge, "{text}");

    // The release is installed, but not its toolchain.
    let version = text
        .lines()
        .find_map(|line| line.strip_prefix("Downloading Forge "))
        .unwrap();
    let folder = base.join(".cache/laravel-testing-rs/forge").join(version);
    let target = if cfg!(target_os = "macos") {
        "aarch64-apple-darwin"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64-unknown-linux-gnu"
    } else {
        "x86_64-unknown-linux-gnu"
    };
    let release = folder.join(target);
    write(
        &release.join(format!("backend/librustc_codegen_forge{DLL_SUFFIX}")),
        "",
    );
    let (text, forge) = run(None);
    assert!(!text.contains("Installing Rust"), "{text}");
    assert!(text.contains("Compiling with LLVM.") && !forge, "{text}");

    let (text, forge) = run(Some("forge"));
    assert!(text.contains("rustup could not install"), "{text}");
    assert!(text.contains("Compiling with LLVM.") && !forge, "{text}");

    std::fs::create_dir(base.join("toolchain")).unwrap();
    let (text, forge) = run(None);
    assert!(text.contains("Compiling with Forge.") && forge, "{text}");
}
