use crate::process::Start;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::{Context as _, Result};

use crate::tia::cargo::{self, Workspace};
use crate::tia::git;
use crate::tia::libtest;
use crate::tia::map::{self, Map};
use crate::tia::select::{self, Config, Context, Granularity, Selection};

const MAX_FILTER_BYTES: usize = 200_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runner {
    Nextest,
    Cargo,
}

#[derive(Clone)]
pub struct Options {
    pub base: Option<String>,
    pub map: Option<PathBuf>,
    pub map_dir: PathBuf,
    pub cargo_args: Vec<String>,
    pub runner_args: Vec<String>,
    pub runner: Option<Runner>,
    pub granularity: Granularity,
    pub dry_run: bool,
    pub plan_json: bool,
    pub list: bool,
}

/// Finds the map to compare against: an explicit file, or the newest recorded ancestor.
pub fn locate_map(
    repo: &Path,
    base: Option<&str>,
    explicit: Option<&Path>,
    dir: &Path,
) -> Result<Option<(Map, PathBuf)>> {
    if let Some(path) = explicit {
        return Ok(Some((Map::load(path)?, path.to_path_buf())));
    }
    let start = match base {
        Some(base) => {
            let resolved =
                git::resolve(repo, base).with_context(|| format!("unknown base {base}"))?;
            git::merge_base(repo, "HEAD", &resolved)?
        }
        None => git::git(repo, &["rev-parse", "HEAD"])?,
    };
    for commit in git::ancestors(repo, &start, 1000)? {
        let path = map::path_for(dir, &commit);
        if path.exists() {
            return Ok(Some((Map::load(&path)?, path)));
        }
    }
    Ok(None)
}

/// Builds the selection for the working tree against `map`, listing the current suite when asked.
pub fn plan(
    workspace: &Workspace,
    repo: &Path,
    map: &Map,
    granularity: Granularity,
    current: Option<&BTreeMap<String, BTreeSet<String>>>,
) -> Result<Selection> {
    if map.format != map::FORMAT {
        return Ok(Selection {
            full: Some(format!(
                "the map uses format {} and this tool reads {}",
                map.format,
                map::FORMAT
            )),
            ..Default::default()
        });
    }
    if git::resolve(repo, &map.commit).is_none() {
        return Ok(Selection {
            full: Some(format!(
                "the map's commit {} is not in this clone",
                short(&map.commit)
            )),
            ..Default::default()
        });
    }
    let changes = git::changes_since(repo, &map.commit)?;
    let config = Config::from_metadata(&workspace.config)?;
    let index = map.index();
    let context = Context {
        index: &index,
        workspace,
        repo,
        config: &config,
        granularity,
        current,
    };
    Ok(select::select(&context, &changes))
}

/// Lists the tests the working tree has now, per nextest binary id.
fn current_tests(artifacts: &[cargo::Artifact]) -> BTreeMap<String, BTreeSet<String>> {
    let mut tests = BTreeMap::new();
    for artifact in artifacts.iter().filter(|a| a.is_test) {
        let Some(executable) = &artifact.executable else {
            continue;
        };
        let names = match libtest::list(artifact, executable) {
            Some(listing) => listing.tests.into_iter().collect(),
            None => BTreeSet::from([map::OPAQUE_BINARY_TEST.to_string()]),
        };
        tests.insert(artifact.binary_id(), names);
    }
    tests
}

/// Selects the affected tests and runs them with nextest or the libtest binaries.
pub fn run(workspace: &Workspace, options: &Options) -> Result<i32> {
    let repo = git::toplevel(&workspace.root)?;
    let started = Instant::now();
    let located = locate_map(
        &repo,
        options.base.as_deref(),
        options.map.as_deref(),
        &options.map_dir,
    )?;
    let resolved;
    let options = match &located {
        Some((map, _)) if options.cargo_args.is_empty() && !map.cargo_args.is_empty() => {
            eprintln!(
                "tia: building with the map's cargo arguments: {}",
                map.cargo_args.join(" ")
            );
            resolved = Options {
                cargo_args: map.cargo_args.clone(),
                ..options.clone()
            };
            &resolved
        }
        _ => options,
    };
    let build_start = Instant::now();
    let artifacts = if options.list || located.is_none() {
        Some(cargo::build_tests(
            workspace,
            &options.cargo_args,
            None,
            false,
        )?)
    } else {
        eprintln!(
            "tia: --no-list: tests and binaries added since the map are not detected and do not run"
        );
        None
    };
    let build_s = build_start.elapsed().as_secs_f64();
    let current = artifacts.as_deref().map(current_tests);
    let selection = match &located {
        Some((map, path)) => {
            eprintln!(
                "tia: map {} (commit {})",
                path.display(),
                short(&map.commit)
            );
            plan(workspace, &repo, map, options.granularity, current.as_ref())?
        }
        None => Selection {
            full: Some("no map recorded for this commit or its ancestors".to_string()),
            ..Default::default()
        },
    };
    let total: usize = current
        .as_ref()
        .map(|c| c.values().map(BTreeSet::len).sum())
        .unwrap_or(0);
    report(&selection, total);
    eprintln!(
        "tia: selection took {:.1}s",
        started.elapsed().as_secs_f64()
    );
    if options.plan_json {
        let current = current
            .as_ref()
            .context("test listing required for a plan")?;
        let output = plan_output(
            &selection,
            current,
            artifacts.as_deref().unwrap_or_default(),
            build_s,
        )?;
        println!("{output}");
        return Ok(0);
    }
    let runner = options.runner.unwrap_or_else(|| {
        if nextest_available() {
            Runner::Nextest
        } else {
            Runner::Cargo
        }
    });
    if selection.full.is_none() && selection.tests.is_empty() && selection.binaries.is_empty() {
        eprintln!("tia: no test is affected");
        return Ok(0);
    }
    match runner {
        Runner::Nextest => {
            let mut command = Command::new("cargo");
            command
                .current_dir(&workspace.root)
                .args(["nextest", "run"])
                .args(&options.cargo_args);
            if selection.full.is_none() {
                command
                    .arg("-E")
                    .arg(filterset(&selection, current.as_ref()));
            }
            command.args(&options.runner_args);
            if options.dry_run {
                println!("{}", shell_line(&command));
                return Ok(0);
            }
            Ok(command.finish()?.code().unwrap_or(1))
        }
        Runner::Cargo => run_with_libtest(workspace, options, &selection, artifacts.as_deref()),
    }
}

fn run_with_libtest(
    workspace: &Workspace,
    options: &Options,
    selection: &Selection,
    built: Option<&[cargo::Artifact]>,
) -> Result<i32> {
    if selection.full.is_some() {
        let mut command = Command::new("cargo");
        command
            .current_dir(&workspace.root)
            .arg("test")
            .args(&options.cargo_args)
            .arg("--")
            .args(&options.runner_args);
        if options.dry_run {
            println!("{}", shell_line(&command));
            return Ok(0);
        }
        return Ok(command.finish()?.code().unwrap_or(1));
    }
    let fresh;
    let artifacts = if let Some(built) = built {
        built
    } else {
        fresh = cargo::build_tests(workspace, &options.cargo_args, None, false)?;
        &fresh
    };
    let mut code = 0;
    for artifact in artifacts.iter().filter(|a| a.is_test) {
        let Some(executable) = &artifact.executable else {
            continue;
        };
        let id = artifact.binary_id();
        let names: Vec<&str> = selection
            .tests
            .keys()
            .filter(|(b, _)| *b == id)
            .map(|(_, n)| n.as_str())
            .collect();
        let whole = selection.binaries.contains_key(&id);
        if !whole && names.is_empty() {
            continue;
        }
        for chunk in if whole {
            vec![Vec::new()]
        } else {
            names.chunks(500).map(<[&str]>::to_vec).collect()
        } {
            let mut command = libtest::base_command(artifact, executable);
            if !whole {
                command.arg("--exact").args(&chunk);
            }
            command.args(&options.runner_args);
            if options.dry_run {
                println!("{}", shell_line(&command));
                continue;
            }
            eprintln!("tia: running {id}");
            if !command.finish()?.success() {
                code = 101;
            }
        }
    }
    Ok(code)
}

fn nextest_available() -> bool {
    Command::new("cargo")
        .args(["nextest", "--version"])
        .answer()
        .is_ok_and(|output| output.status.success())
}

/// Builds the nextest filterset that runs exactly the selection.
pub fn filterset(
    selection: &Selection,
    current: Option<&BTreeMap<String, BTreeSet<String>>>,
) -> String {
    let mut by_binary: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (binary, name) in selection.tests.keys() {
        by_binary.entry(binary).or_default().push(name);
    }
    let mut whole: BTreeSet<&str> = selection.binaries.keys().map(String::as_str).collect();
    let render = |by_binary: &BTreeMap<&str, Vec<&str>>, whole: &BTreeSet<&str>| {
        let mut terms: Vec<String> = whole
            .iter()
            .map(|b| format!("binary_id(={})", escape(b)))
            .collect();
        for (binary, names) in by_binary.iter().filter(|(b, _)| !whole.contains(*b)) {
            let tests: Vec<String> = names
                .iter()
                .map(|n| format!("test(={})", escape(n)))
                .collect();
            terms.push(format!(
                "(binary_id(={}) & ({}))",
                escape(binary),
                tests.join(" | ")
            ));
        }
        terms.join(" | ")
    };
    let mut expression = render(&by_binary, &whole);
    if expression.len() > MAX_FILTER_BYTES {
        let mut ranked: Vec<(&str, f64)> = by_binary
            .iter()
            .map(|(binary, names)| {
                let total = current
                    .and_then(|c| c.get(*binary))
                    .map(BTreeSet::len)
                    .unwrap_or(names.len())
                    .max(1);
                (*binary, names.len() as f64 / total as f64)
            })
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (binary, _) in ranked {
            whole.insert(binary);
            expression = render(&by_binary, &whole);
            if expression.len() <= MAX_FILTER_BYTES {
                break;
            }
        }
    }
    expression
}

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace(')', "\\)")
        .replace(',', "\\,")
}

fn report(selection: &Selection, total: usize) {
    if let Some(reason) = &selection.full {
        eprintln!("tia: running the full suite: {reason}");
        return;
    }
    let of = if total > 0 {
        format!(" of {total}")
    } else {
        String::new()
    };
    eprintln!(
        "tia: selected {} tests{of} by name and {} binaries whole",
        selection.tests.len(),
        selection.binaries.len()
    );
    for (binary, reasons) in &selection.binaries {
        eprintln!("  {binary} (whole): {}", reasons[0]);
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for reasons in selection.tests.values() {
        *counts.entry(reasons[0].as_str()).or_default() += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by_key(|count| std::cmp::Reverse(count.1));
    for (reason, count) in counts.iter().take(10) {
        eprintln!("  {count:>5} × {reason}");
    }
    for skipped in &selection.skipped {
        eprintln!("  skipped {skipped}");
    }
}

fn shell_line(command: &Command) -> String {
    let mut parts = vec![command.get_program().to_string_lossy().into_owned()];
    for arg in command.get_args() {
        let arg = arg.to_string_lossy();
        if arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_=/.:@".contains(c))
        {
            parts.push(arg.into_owned());
        } else {
            parts.push(format!("'{}'", arg.replace('\'', "'\\''")));
        }
    }
    parts.join(" ")
}

/// Returns the first 10 characters of a commit id.
pub fn short(commit: &str) -> &str {
    &commit[..commit.len().min(10)]
}

fn selection_plan(
    selection: &Selection,
    current: &BTreeMap<String, BTreeSet<String>>,
) -> serde_json::Value {
    let targets: BTreeMap<_, _> = current
        .iter()
        .map(|(id, names)| {
            // An opaque binary (listed as `*`) is in `binaries` exactly when select() runs it.
            let all = selection.full.is_some() || selection.binaries.contains_key(id);
            let selected: Vec<_> = names
                .iter()
                .filter(|name| all || selection.tests.contains_key(&(id.clone(), (*name).clone())))
                .collect();
            (
                id,
                serde_json::json!({"all":all,"selected":selected,"listed":names}),
            )
        })
        .collect();
    serde_json::json!({"version":1,"full_reason":selection.full,"targets":targets})
}

/// The JSON plan: the selection per binary, plus the build time and each test target's executable.
fn plan_output(
    selection: &Selection,
    current: &BTreeMap<String, BTreeSet<String>>,
    artifacts: &[cargo::Artifact],
    build_s: f64,
) -> Result<serde_json::Value> {
    let mut output = selection_plan(selection, current);
    output["build_s"] = serde_json::json!(build_s);
    for artifact in artifacts.iter().filter(|a| a.is_test) {
        if let Some(exe) = &artifact.executable {
            let target = &mut output["targets"][artifact.binary_id()];
            anyhow::ensure!(
                target.get("executable").is_none(),
                "multiple artifacts for {}",
                artifact.binary_id()
            );
            target["executable"] = serde_json::json!(exe);
        }
    }
    Ok(output)
}

#[test]
fn plans_select_opaque_binaries_only_when_select_runs_them() {
    let current = BTreeMap::from([(
        "app::harness".to_string(),
        BTreeSet::from([map::OPAQUE_BINARY_TEST.to_string()]),
    )]);
    let mut s = Selection::default();
    let p = selection_plan(&s, &current);
    assert_eq!(p["targets"]["app::harness"]["all"], false);
    assert_eq!(
        p["targets"]["app::harness"]["selected"],
        serde_json::json!([])
    );
    s.binaries.insert("app::harness".into(), vec![]);
    let p = selection_plan(&s, &current);
    assert_eq!(p["targets"]["app::harness"]["all"], true);
    assert_eq!(
        p["targets"]["app::harness"]["selected"],
        serde_json::json!(["*"])
    );
}

#[test]
fn plan_output_adds_build_time_and_executables() {
    let artifact = |target: &str, is_test: bool, executable: Option<&str>| cargo::Artifact {
        package: "app".into(),
        manifest_dir: PathBuf::new(),
        target_name: target.into(),
        kinds: vec!["test".into()],
        executable: executable.map(PathBuf::from),
        dep_info: None,
        is_test,
    };
    let current = BTreeMap::from([
        ("app::a".to_string(), BTreeSet::from(["x".to_string()])),
        ("app::b".to_string(), BTreeSet::from(["y".to_string()])),
    ]);
    let mut s = Selection::default();
    let artifacts = [
        artifact("a", true, Some("/t/a")),
        artifact("b", true, None),
        artifact("c", false, Some("/t/c")),
    ];
    let p = plan_output(&s, &current, &artifacts, 1.5).unwrap();
    assert_eq!(p["build_s"], 1.5);
    assert_eq!(p["full_reason"], serde_json::Value::Null);
    assert_eq!(p["targets"]["app::a"]["executable"], "/t/a");
    assert!(p["targets"]["app::b"].get("executable").is_none());
    assert!(p["targets"].get("app::c").is_none());
    s.full = Some("missing map".into());
    let p = plan_output(&s, &current, &artifacts, 1.5).unwrap();
    assert_eq!(p["full_reason"], "missing map");
    let duplicate = [
        artifact("a", true, Some("/t/a")),
        artifact("a", true, Some("/u/a")),
    ];
    let error = plan_output(&s, &current, &duplicate, 0.0).unwrap_err();
    assert!(error.to_string().contains("multiple artifacts for app::a"));
}

#[test]
fn plans_preserve_binary_boundaries_and_empty_selections() {
    let current = BTreeMap::from([
        ("app::a".into(), BTreeSet::from(["x".into(), "y".into()])),
        ("app::b".into(), BTreeSet::from(["x".into()])),
    ]);
    let mut s = Selection::default();
    s.tests.insert(("app::a".into(), "x".into()), vec![]);
    let p = selection_plan(&s, &current);
    assert_eq!(p["targets"]["app::a"]["selected"], serde_json::json!(["x"]));
    assert_eq!(p["targets"]["app::b"]["selected"], serde_json::json!([]));
    s.full = Some("missing map".into());
    assert_eq!(
        selection_plan(&s, &current)["targets"]["app::a"]["all"],
        true
    );
}
