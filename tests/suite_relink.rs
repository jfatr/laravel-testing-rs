#![cfg(unix)]
//! `suite test` through the binary: a run that changes nothing but the durations links nothing again.
use sha2::{Digest, Sha256};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

/// Runs both batches, with the durations of `FIRST` and `SECOND`.
const PHP: &str = r#"#!/bin/sh
[ "$1" = -l ] && exit 0
while [ "${1##*/}" != run.php ]; do shift; done
for batch in 0 1; do
    [ $batch = 0 ] && time=$FIRST || time=$SECOND
    printf 'BATCH %s\nPASS case_f0_0 %s\n' $batch "$time"
    touch "$2/$batch.time"
done
"#;

/// Writes to the path of `-o` a binary that lists the case of its batch.
const RUSTC: &str = r#"#!/bin/sh
while [ $# -gt 0 ] && [ "$1" != -o ]; do shift; done
[ $# -gt 0 ] || { echo "rustc 1.0.0"; exit 0; }
printf '#!/bin/sh\necho "case_f0_0: test"\n' > "$2"
chmod +x "$2"
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn other_durations_keep_the_linked_binary() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let test = "<?php\n";
    let sha256: String = Sha256::digest(test)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    let mut rows = Vec::new();
    for name in ["Alpha", "Beta"] {
        write(&base.join(format!("app/tests/Unit/{name}.php")), test);
        write(
            &base.join(format!("translated/Unit/{name}.rs")),
            "pub fn one() -> Result<()> { Ok(()) }\n",
        );
        rows.push(format!(
            r#""tests/Unit/{name}.php": {{"sha256": "{sha256}", "cases": [["one", "one"]]}}"#
        ));
    }
    write(
        &base.join("translated/manifest.json"),
        &format!("{{{}}}", rows.join(",")),
    );
    // A file with processes of its own has a batch of its own.
    write(
        &base.join("laravel-testing.toml"),
        "root = \"app\"\ntests = \"translated\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\n\
         [[fresh]]\nfile = \"tests/Unit/Beta.php\"\n",
    );
    for (name, script) in [("php", PHP), ("rustc", RUSTC)] {
        let path = base.join("bin").join(name);
        write(&path, script);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = std::env::var("PATH").unwrap();
    let run = |first: &str, second: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
            .current_dir(base)
            .env("PATH", format!("{}:{path}", base.join("bin").display()))
            .env("FIRST", first)
            .env("SECOND", second)
            .env_remove("LARAVEL_TESTING_CODEGEN")
            .args(["suite", "test"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout).to_string()
            + &String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{text}");
        text
    };
    let text = run("0.1", "0.9");
    assert!(
        text.contains("Reused 0/2 batches and 0/1 binaries"),
        "{text}"
    );
    // Each run starts with the batch that took longest in the one before.
    for (first, second) in [("0.9", "0.1"), ("0.1", "0.9")] {
        let text = run(first, second);
        assert!(
            text.contains("Reused 2/2 batches and 1/1 binaries"),
            "{text}"
        );
    }
}
