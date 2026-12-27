use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Result, bail};

use crate::tia::cargo::Workspace;
use crate::tia::git;
use crate::tia::git::{ChangeKind, FileChange, Hunk};
use crate::tia::map::Index;
use crate::tia::map::Map;
use crate::tia::run;
use crate::tia::select::{self, Config, Context, Granularity};

const LISTED: usize = 25;

/// Explains a file (optionally `path:line`) or a test against the map and the working tree.
pub fn explain(
    workspace: &Workspace,
    map: &Map,
    target: &str,
    granularity: Granularity,
) -> Result<()> {
    let repo = git::toplevel(&workspace.root)?;
    let index = map.index();
    let (path_part, line) = match target.rsplit_once(':') {
        Some((path, line)) if line.chars().all(|c| c.is_ascii_digit()) && !line.is_empty() => {
            (path, line.parse::<u32>().ok())
        }
        _ => (target, None),
    };
    if let Some(file) =
        resolve_file(&repo, path_part).and_then(|p| index.file_ids.get(p.as_str()).copied())
    {
        let path = &map.files[file as usize];
        let tests = &index.tests_by_file[file as usize];
        println!("{path}: {} tests executed code in it", tests.len());
        let spans = &index.spans_by_file[file as usize];
        match line {
            Some(line) => {
                let enclosing: Vec<_> = spans
                    .iter()
                    .filter(|(s, e, _)| *s <= line && line <= *e)
                    .collect();
                if enclosing.is_empty() {
                    println!("line {line} is outside every function");
                }
                let mut grouped: BTreeMap<(u32, u32, &str), BTreeSet<u32>> = BTreeMap::new();
                for (start, end, function) in enclosing {
                    grouped
                        .entry((
                            *start,
                            *end,
                            map.functions[*function as usize].name.as_str(),
                        ))
                        .or_default()
                        .extend(&index.tests_by_function[*function as usize]);
                }
                for ((start, end, name), runners) in grouped {
                    println!(
                        "line {line} is in `{name}` (lines {start}-{end}), executed by {} tests:",
                        runners.len()
                    );
                    for &test in runners.iter().take(LISTED) {
                        println!("  {}", map.test_label(test));
                    }
                    if runners.len() > LISTED {
                        println!("  … {} more", runners.len() - LISTED);
                    }
                }
                explain_change(workspace, &repo, &index, path, line, granularity)?;
            }
            None => {
                for (start, end, function) in spans {
                    println!(
                        "  {start:>5}-{end:<5} {:>5} tests  {}",
                        index.tests_by_function[*function as usize].len(),
                        map.functions[*function as usize].name
                    );
                }
                let units: Vec<_> = index
                    .units_for(file)
                    .map(|u| format!("{} {}", u.package, u.kind))
                    .collect();
                if !units.is_empty() {
                    println!("compiled into: {}", units.join(", "));
                }
            }
        }
        return Ok(());
    }
    let matches: Vec<u32> = (0..map.tests.len() as u32)
        .filter(|&t| {
            let label = map.test_label(t);
            label == target || map.tests[t as usize].name == target
        })
        .collect();
    let matches = if matches.is_empty() {
        (0..map.tests.len() as u32)
            .filter(|&t| map.test_label(t).contains(target))
            .collect()
    } else {
        matches
    };
    match matches.as_slice() {
        [] => bail!("{target} is neither a file nor a test in the map"),
        [test] => explain_test(workspace, &repo, map, *test, granularity),
        many => {
            println!("{} tests match {target}:", many.len());
            for &test in many.iter().take(LISTED) {
                println!("  {}", map.test_label(test));
            }
            Ok(())
        }
    }
}

fn explain_test(
    workspace: &Workspace,
    repo: &Path,
    map: &Map,
    test: u32,
    granularity: Granularity,
) -> Result<()> {
    let t = &map.tests[test as usize];
    let binary = &map.binaries[t.binary as usize];
    println!(
        "{} ({} when recorded, {} ms, {} functions)",
        map.test_label(test),
        if t.passed { "passed" } else { "failed" },
        t.millis,
        t.functions.len()
    );
    let mut files: BTreeMap<&str, usize> = BTreeMap::new();
    for &function in &t.functions {
        for span in &map.functions[function as usize].spans {
            *files
                .entry(map.files[span.file as usize].as_str())
                .or_default() += 1;
        }
    }
    println!("covered {} files:", files.len());
    for (file, count) in &files {
        println!("  {count:>4} fn  {file}");
    }
    let selection = run::plan(workspace, repo, map, granularity, None)?;
    if let Some(reason) = &selection.full {
        println!("selected by the current changes: the whole suite runs ({reason})");
    } else if let Some(reasons) = selection.binaries.get(&binary.id) {
        println!(
            "selected by the current changes, whole binary: {}",
            reasons.join("; ")
        );
    } else if let Some(reasons) = selection.tests.get(&(binary.id.clone(), t.name.clone())) {
        println!("selected by the current changes: {}", reasons.join("; "));
    } else {
        println!(
            "not selected by the current changes since {}",
            run::short(&map.commit)
        );
    }
    Ok(())
}

fn resolve_file(repo: &Path, target: &str) -> Option<String> {
    let path = Path::new(target);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let absolute = absolute.canonicalize().unwrap_or(absolute);
    let repo = repo.canonicalize().unwrap_or_else(|_| repo.to_path_buf());
    absolute
        .strip_prefix(&repo)
        .ok()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .or_else(|| Some(target.to_string()))
}

/// Prints what `run` would select for a change on `line` of `path`, with the same selection rules.
fn explain_change(
    workspace: &Workspace,
    repo: &Path,
    index: &Index,
    path: &str,
    line: u32,
    granularity: Granularity,
) -> Result<()> {
    let config = Config::from_metadata(&workspace.config)?;
    let context = Context {
        index,
        workspace,
        repo,
        config: &config,
        granularity,
        current: None,
    };
    let change = FileChange {
        path: path.to_string(),
        kind: ChangeKind::Modified,
        hunks: vec![Hunk {
            old_start: line,
            old_count: 1,
            new_start: line,
            removed: vec!["code".to_string()],
            added: vec!["changed code".to_string()],
            ..Hunk::default()
        }],
    };
    let selection = select::select(&context, &[change]);
    if let Some(reason) = selection.full {
        println!("a change on line {line} runs the whole suite: {reason}");
        return Ok(());
    }
    println!(
        "a change on line {line} selects {} tests and {} whole binaries:",
        selection.tests.len(),
        selection.binaries.len()
    );
    let entries = selection
        .binaries
        .iter()
        .map(|(binary, reasons)| (format!("{binary} (whole binary)"), reasons))
        .chain(
            selection
                .tests
                .iter()
                .map(|((binary, name), reasons)| (format!("{binary} {name}"), reasons)),
        );
    let total = selection.tests.len() + selection.binaries.len();
    for (label, reasons) in entries.take(LISTED) {
        println!("  {label}: {}", reasons.first().map_or("", String::as_str));
    }
    if total > LISTED {
        println!("  … {} more", total - LISTED);
    }
    Ok(())
}
