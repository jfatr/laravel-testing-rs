use std::path::Path;
use std::process::Command;

fn git(repo: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(repo)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

/// `--plan-json` prints one JSON plan on stdout and returns before any test case runs.
#[test]
fn plan_json_prints_the_plan_and_runs_no_test() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    std::fs::write(
        repo.join("Cargo.toml"),
        "[package]\nname = \"tiny\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .unwrap();
    std::fs::create_dir(repo.join("src")).unwrap();
    std::fs::write(
        repo.join("src/lib.rs"),
        "#[test]\nfn writes_marker() {\n    std::fs::write(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/marker\"), \"ran\").unwrap();\n}\n",
    )
    .unwrap();
    std::fs::write(repo.join(".gitignore"), "/target\n").unwrap();
    git(repo, &["init", "-q"]);
    git(repo, &["add", "."]);
    git(repo, &["commit", "-q", "-m", "base"]);

    let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(repo)
        .env("CARGO_TARGET_DIR", repo.join("target"))
        .args(["tia", "run", "--plan-json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).unwrap();
    let plan: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(plan["version"], 1);
    assert!(plan["full_reason"].is_string());
    assert!(plan["build_s"].is_number());
    let target = &plan["targets"]["tiny"];
    assert_eq!(target["all"], true);
    assert_eq!(target["listed"], serde_json::json!(["writes_marker"]));
    assert!(target["executable"].is_string());
    assert!(!repo.join("marker").exists(), "a test case ran");
}
