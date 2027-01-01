use crate::process::Start;
use std::collections::{BTreeSet, HashMap};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::Value;

pub const WRAPPER_ENV: &str = "LARAVEL_TIA_WRAPPER";
pub const CONFIG_FILE: &str = "laravel-tia.toml";
pub const CONFIG_ENV: &str = "LARAVEL_TIA_CONFIG";

#[derive(Debug, Clone)]
pub struct Package {
    pub name: String,
    pub manifest_dir: PathBuf,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Workspace {
    pub root: PathBuf,
    pub target_dir: PathBuf,
    pub packages: Vec<Package>,
    pub config: Value,
}

#[derive(Debug, Clone)]
pub struct Artifact {
    pub package: String,
    pub manifest_dir: PathBuf,
    pub target_name: String,
    pub kinds: Vec<String>,
    pub executable: Option<PathBuf>,
    pub dep_info: Option<PathBuf>,
    pub is_test: bool,
}

impl Artifact {
    /// Returns the nextest binary id of a test artifact.
    pub fn binary_id(&self) -> String {
        let kind = self.kinds.first().map(String::as_str).unwrap_or("lib");
        match kind {
            "lib" | "rlib" | "dylib" | "cdylib" | "staticlib" | "proc-macro" => {
                self.package.clone()
            }
            "test" => format!("{}::{}", self.package, self.target_name),
            other => format!("{}::{}/{}", self.package, other, self.target_name),
        }
    }

    /// Returns the target kind with library crate types folded into `lib`.
    pub fn kind(&self) -> String {
        match self.kinds.first().map(String::as_str).unwrap_or("lib") {
            "rlib" | "dylib" | "cdylib" | "staticlib" => "lib".to_string(),
            other => other.to_string(),
        }
    }
}

#[derive(Deserialize)]
struct RawMetadata {
    workspace_root: PathBuf,
    target_directory: PathBuf,
    workspace_members: Vec<String>,
    packages: Vec<RawPackage>,
    resolve: Option<RawResolve>,
    #[serde(default)]
    metadata: Value,
}

#[derive(Deserialize)]
struct RawPackage {
    id: String,
    name: String,
    manifest_path: PathBuf,
    #[serde(default)]
    metadata: Value,
}

#[derive(Deserialize)]
struct RawResolve {
    nodes: Vec<RawNode>,
}

#[derive(Deserialize)]
struct RawNode {
    id: String,
    dependencies: Vec<String>,
}

/// Reads `cargo metadata` for the workspace that contains `dir`.
/// Returns the feature selection flags of `cargo_args`, which change the dependency graph `cargo metadata` resolves.
fn feature_args(cargo_args: &[String]) -> Vec<String> {
    let mut selected = Vec::new();
    let mut arguments = cargo_args.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--all-features" | "--no-default-features" => selected.push(argument.clone()),
            "--features" | "-F" => {
                selected.push("--features".to_string());
                selected.extend(arguments.next().cloned());
            }
            _ if argument.starts_with("--features=") => selected.push(argument.clone()),
            _ if argument.starts_with("-F") => {
                selected.push("--features".to_string());
                let features = &argument["-F".len()..];
                selected.push(features.strip_prefix('=').unwrap_or(features).to_string());
            }
            _ => {}
        }
    }
    selected
}

pub fn workspace(dir: &Path, cargo_args: &[String]) -> Result<Workspace> {
    let output = Command::new("cargo")
        .current_dir(dir)
        .args(["metadata", "--format-version=1"])
        .args(feature_args(cargo_args))
        .answer_with(Stdio::inherit())
        .context("running cargo metadata")?;
    if !output.status.success() {
        bail!("cargo metadata failed");
    }
    let raw: RawMetadata = serde_json::from_slice(&output.stdout)?;
    let members: BTreeSet<&str> = raw.workspace_members.iter().map(String::as_str).collect();
    let names: HashMap<&str, &str> = raw
        .packages
        .iter()
        .map(|p| (p.id.as_str(), p.name.as_str()))
        .collect();
    let dependencies: HashMap<&str, Vec<String>> = raw
        .resolve
        .iter()
        .flat_map(|resolve| &resolve.nodes)
        .filter(|node| members.contains(node.id.as_str()))
        .map(|node| {
            let deps = node
                .dependencies
                .iter()
                .filter(|dep| members.contains(dep.as_str()))
                .filter_map(|dep| names.get(dep.as_str()).map(|name| name.to_string()))
                .collect();
            (node.id.as_str(), deps)
        })
        .collect();
    let mut config = raw
        .metadata
        .get("laravel-tia")
        .cloned()
        .unwrap_or(Value::Null);
    let packages: Vec<Package> = raw
        .packages
        .iter()
        .filter(|p| members.contains(p.id.as_str()))
        .map(|p| {
            if config.is_null() && p.manifest_path.parent() == Some(raw.workspace_root.as_path()) {
                config = p
                    .metadata
                    .get("laravel-tia")
                    .cloned()
                    .unwrap_or(Value::Null);
            }
            Package {
                name: p.name.clone(),
                manifest_dir: p
                    .manifest_path
                    .parent()
                    .unwrap_or(Path::new("."))
                    .to_path_buf(),
                dependencies: dependencies.get(p.id.as_str()).cloned().unwrap_or_default(),
            }
        })
        .collect();
    let config_file = std::env::var_os(CONFIG_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| raw.workspace_root.join(CONFIG_FILE));
    if config_file.exists() {
        let text = std::fs::read_to_string(&config_file)?;
        config = serde_json::to_value(
            toml::from_str::<toml::Value>(&text)
                .with_context(|| format!("parsing {}", config_file.display()))?,
        )?;
    }
    Ok(Workspace {
        root: raw.workspace_root,
        target_dir: raw.target_directory,
        packages,
        config,
    })
}

impl Workspace {
    /// Returns the workspace packages reachable from `package`, itself included.
    pub fn closure(&self, package: &str) -> Vec<String> {
        let by_name: HashMap<&str, &Package> =
            self.packages.iter().map(|p| (p.name.as_str(), p)).collect();
        let mut seen = BTreeSet::new();
        let mut stack = vec![package.to_string()];
        while let Some(name) = stack.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            if let Some(package) = by_name.get(name.as_str()) {
                stack.extend(package.dependencies.iter().cloned());
            }
        }
        seen.into_iter().collect()
    }

    /// Returns the package whose manifest directory most deeply contains `path`.
    pub fn owner_of(&self, path: &Path) -> Option<&Package> {
        self.packages
            .iter()
            .filter(|p| path.starts_with(&p.manifest_dir))
            .max_by_key(|p| p.manifest_dir.components().count())
    }
}

/// Builds the workspace tests without running them and returns every artifact cargo reports.
pub fn build_tests(
    workspace: &Workspace,
    cargo_args: &[String],
    target_dir: Option<&Path>,
    instrument: bool,
) -> Result<Vec<Artifact>> {
    let mut command = Command::new("cargo");
    command
        .current_dir(&workspace.root)
        .args([
            "test",
            "--no-run",
            "--message-format=json-render-diagnostics",
        ])
        .args(cargo_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    if let Some(dir) = target_dir {
        command.arg("--target-dir").arg(dir);
    }
    if instrument {
        command
            .env("RUSTC_WORKSPACE_WRAPPER", std::env::current_exe()?)
            .env(WRAPPER_ENV, "1")
            .env("CARGO_INCREMENTAL", "0");
        for profile in ["DEV", "TEST"] {
            if std::env::var_os(format!("CARGO_PROFILE_{profile}_DEBUG")).is_none() {
                command.env(format!("CARGO_PROFILE_{profile}_DEBUG"), "line-tables-only");
            }
        }
    }
    let mut child = command.launch().context("running cargo test --no-run")?;
    let stdout = child.stdout.take().unwrap();
    let mut artifacts = Vec::new();
    for line in BufReader::new(stdout).lines() {
        let line = line?;
        if !line.starts_with('{') {
            continue;
        }
        let message: Value = serde_json::from_str(&line)?;
        if message["reason"] != "compiler-artifact" {
            continue;
        }
        if let Some(artifact) = parse_artifact(&message) {
            artifacts.push(artifact);
        }
    }
    if !child.wait()?.success() {
        bail!("cargo test --no-run failed");
    }
    Ok(artifacts)
}

fn parse_artifact(message: &Value) -> Option<Artifact> {
    let manifest = PathBuf::from(message["manifest_path"].as_str()?);
    let package_id = message["package_id"].as_str()?;
    if !package_id.starts_with("path+") {
        return None;
    }
    let target = &message["target"];
    let kinds: Vec<String> = target["kind"]
        .as_array()?
        .iter()
        .filter_map(|k| k.as_str().map(str::to_string))
        .collect();
    if kinds.iter().any(|k| k == "custom-build") {
        return None;
    }
    let first = PathBuf::from(message["filenames"].as_array()?.first()?.as_str()?);
    Some(Artifact {
        package: package_name(package_id, &manifest),
        manifest_dir: manifest.parent()?.to_path_buf(),
        target_name: target["name"].as_str()?.to_string(),
        kinds,
        executable: message["executable"].as_str().map(PathBuf::from),
        dep_info: dep_info_path(&first),
        is_test: message["profile"]["test"].as_bool().unwrap_or(false),
    })
}

fn package_name(package_id: &str, manifest: &Path) -> String {
    if let Some((_, fragment)) = package_id.rsplit_once('#')
        && let Some((name, _)) = fragment.split_once('@')
    {
        return name.to_string();
    }
    std::fs::read_to_string(manifest)
        .ok()
        .and_then(|text| {
            text.lines()
                .skip_while(|line| line.trim() != "[package]")
                .find_map(|line| {
                    line.trim().strip_prefix("name").map(|rest| {
                        rest.trim_start_matches([' ', '=', '"'])
                            .trim_end_matches('"')
                            .to_string()
                    })
                })
        })
        .unwrap_or_else(|| {
            manifest
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into())
                .unwrap_or_default()
        })
}

fn dep_info_path(artifact: &Path) -> Option<PathBuf> {
    let file_name = artifact.file_name()?.to_string_lossy();
    let stem = file_name.split('.').next()?;
    let stem = if artifact.extension().is_some() {
        stem.strip_prefix("lib").unwrap_or(stem)
    } else {
        stem
    };
    let candidate = artifact.with_file_name(format!("{stem}.d"));
    candidate.exists().then_some(candidate)
}

/// Returns the files a rustc dep-info file lists, absolute.
pub fn read_dep_info(path: &Path, base: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut files = BTreeSet::new();
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let Some((_, deps)) = split_rule(line) else {
            continue;
        };
        for dep in split_escaped(deps) {
            let path = PathBuf::from(&dep);
            files.insert(if path.is_absolute() {
                path
            } else {
                base.join(path)
            });
        }
    }
    files.into_iter().collect()
}

fn split_rule(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b':' if bytes.get(i + 1).is_none_or(|b| *b == b' ') => {
                return Some((&line[..i], &line[i + 1..]));
            }
            _ => i += 1,
        }
    }
    None
}

fn split_escaped(deps: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = deps.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            ' ' => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Runs as `RUSTC_WORKSPACE_WRAPPER`: adds coverage instrumentation to workspace crates.
pub fn wrap_rustc(args: &[String]) -> Result<i32> {
    let (rustc, rest) = args.split_first().context("wrapper called without rustc")?;
    let is_crate = rest.iter().any(|a| a == "--crate-name");
    let is_build_script = rest
        .windows(2)
        .any(|w| w[0] == "--crate-name" && w[1].starts_with("build_script_"));
    let is_proc_macro = rest
        .windows(2)
        .any(|w| w[0] == "--crate-type" && w[1] == "proc-macro");
    let mut command = Command::new(rustc);
    command.args(rest);
    if is_crate && !is_build_script && !is_proc_macro {
        command.args(["-C", "instrument-coverage"]);
    }
    Ok(command.finish()?.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_feature_selection_of_cargo_args() {
        let args: Vec<String> = [
            "--workspace",
            "-F",
            "a",
            "--features=b",
            "-Fc",
            "-F=d/e",
            "--all-features",
            "--no-default-features",
            "-p",
            "x",
        ]
        .map(String::from)
        .into();
        assert_eq!(
            feature_args(&args),
            [
                "--features",
                "a",
                "--features=b",
                "--features",
                "c",
                "--features",
                "d/e",
                "--all-features",
                "--no-default-features"
            ]
        );
    }

    #[test]
    fn reads_dep_info_with_escaped_spaces_and_relative_paths() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.d");
        std::fs::write(
            &file,
            "/out/x: src/lib.rs src/my\\ file.txt /abs/a.rs\n\nsrc/lib.rs:\n# env-dep:FOO=bar\n",
        )
        .unwrap();
        let files = read_dep_info(&file, Path::new("/repo"));
        assert_eq!(
            files,
            vec![
                PathBuf::from("/abs/a.rs"),
                PathBuf::from("/repo/src/lib.rs"),
                PathBuf::from("/repo/src/my file.txt")
            ]
        );
    }

    #[test]
    fn binary_ids_follow_nextest() {
        let artifact = |kind: &str, name: &str| Artifact {
            package: "laravel-rust".into(),
            manifest_dir: PathBuf::new(),
            target_name: name.into(),
            kinds: vec![kind.into()],
            executable: None,
            dep_info: None,
            is_test: true,
        };
        assert_eq!(artifact("lib", "laravel").binary_id(), "laravel-rust");
        assert_eq!(artifact("test", "core").binary_id(), "laravel-rust::core");
        assert_eq!(
            artifact("bin", "artisan").binary_id(),
            "laravel-rust::bin/artisan"
        );
        assert_eq!(artifact("rlib", "m").kind(), "lib");
        assert_eq!(artifact("proc-macro", "m").kind(), "proc-macro");
    }
}
