use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use globset::{Glob, GlobSet, GlobSetBuilder};
use serde_json::Value;

use crate::tia::cargo::Workspace;
use crate::tia::git::{ChangeKind, FileChange, Hunk};
use crate::tia::map::{Index, OPAQUE_BINARY_TEST};

const FULL_RUN_FILES: &[&str] = &[
    "Cargo.lock",
    "Cargo.toml",
    "build.rs",
    "rust-toolchain",
    "rust-toolchain.toml",
];
const FULL_RUN_PATHS: &[&str] = &[".cargo/config", ".cargo/config.toml"];
const MAX_REASONS_PER_TEST: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Granularity {
    Function,
    File,
}

#[derive(Default)]
pub struct Config {
    full_run: Option<GlobSet>,
    ignore: Option<GlobSet>,
    inputs: Vec<Input>,
}

struct Input {
    paths: GlobSet,
    binaries: Option<GlobSet>,
    tests: Option<GlobSet>,
    fallback: bool,
}

impl Config {
    /// Reads `[workspace.metadata.laravel-tia]` (or the root package's metadata table).
    pub fn from_metadata(value: &Value) -> anyhow::Result<Self> {
        let globs = |value: &Value| -> anyhow::Result<Option<GlobSet>> {
            let Some(items) = value.as_array() else {
                return Ok(None);
            };
            let mut builder = GlobSetBuilder::new();
            for item in items.iter().filter_map(Value::as_str) {
                builder.add(Glob::new(item)?);
            }
            Ok(Some(builder.build()?))
        };
        let mut inputs = Vec::new();
        for input in value["inputs"].as_array().into_iter().flatten() {
            if let Some(paths) = globs(&input["paths"])? {
                inputs.push(Input {
                    paths,
                    binaries: globs(&input["binaries"])?,
                    tests: globs(&input["tests"])?,
                    fallback: input["fallback"].as_bool().unwrap_or(false),
                });
            }
        }
        Ok(Self {
            full_run: globs(&value["full-run"])?,
            ignore: globs(&value["ignore"])?,
            inputs,
        })
    }
}

pub struct Context<'a> {
    pub index: &'a Index<'a>,
    pub workspace: &'a Workspace,
    pub repo: &'a Path,
    pub config: &'a Config,
    pub granularity: Granularity,
    pub current: Option<&'a BTreeMap<String, BTreeSet<String>>>,
}

#[derive(Debug, Default)]
pub struct Selection {
    pub full: Option<String>,
    pub tests: BTreeMap<(String, String), Vec<String>>,
    pub binaries: BTreeMap<String, Vec<String>>,
    pub skipped: Vec<String>,
}

impl Selection {
    fn add_test(&mut self, binary: &str, name: &str, reason: impl FnOnce() -> String) {
        if name == OPAQUE_BINARY_TEST {
            self.add_binary(binary, reason());
            return;
        }
        let reasons = self
            .tests
            .entry((binary.to_string(), name.to_string()))
            .or_default();
        if reasons.len() < MAX_REASONS_PER_TEST {
            reasons.push(reason());
        }
    }

    fn add_binary(&mut self, binary: &str, reason: String) {
        let reasons = self.binaries.entry(binary.to_string()).or_default();
        if reasons.len() < MAX_REASONS_PER_TEST {
            reasons.push(reason);
        }
    }
}

/// Decides which tests a set of changes affects, with the reason for each.
pub fn select(context: &Context, changes: &[FileChange]) -> Selection {
    let mut selection = Selection::default();
    for change in changes {
        if let Some(reason) = full_run_reason(context, &change.path) {
            selection.full = Some(reason);
            return selection;
        }
    }
    for change in changes {
        select_change(context, change, &mut selection);
    }
    if let Some(change) = changes
        .iter()
        .find(|change| !change.path.ends_with(".rs") && !is_ignored(context, &change.path))
    {
        add_incomplete_js(context, &change.path, &mut selection);
    }
    add_unmapped_and_failed(context, &mut selection);
    if let Some(current) = context.current {
        selection.tests.retain(|(binary, name), _| {
            current
                .get(binary)
                .is_some_and(|tests| tests.contains(name))
        });
        selection
            .binaries
            .retain(|binary, _| current.contains_key(binary));
    }
    let whole: BTreeSet<String> = selection.binaries.keys().cloned().collect();
    selection
        .tests
        .retain(|(binary, _), _| !whole.contains(binary));
    selection
}

fn workspace_relative<'p>(context: &Context, path: &'p str) -> std::borrow::Cow<'p, str> {
    let absolute = context.repo.join(path);
    match absolute.strip_prefix(&context.workspace.root) {
        Ok(relative) => relative.to_string_lossy().into_owned().into(),
        Err(_) => path.into(),
    }
}

fn full_run_reason(context: &Context, path: &str) -> Option<String> {
    let relative = workspace_relative(context, path);
    if context
        .config
        .ignore
        .as_ref()
        .is_some_and(|set| set.is_match(relative.as_ref()))
    {
        return None;
    }
    let file_name = Path::new(path).file_name()?.to_string_lossy();
    if FULL_RUN_FILES.contains(&file_name.as_ref()) {
        return Some(format!("{path} changed: it can affect every crate's build"));
    }
    if FULL_RUN_PATHS
        .iter()
        .any(|suffix| path == *suffix || path.ends_with(&format!("/{suffix}")))
    {
        return Some(format!("{path} changed: it configures every build"));
    }
    if context
        .config
        .full_run
        .as_ref()
        .is_some_and(|set| set.is_match(relative.as_ref()))
    {
        return Some(format!("{path} matches the configured full-run paths"));
    }
    None
}

fn is_ignored(context: &Context, path: &str) -> bool {
    context
        .config
        .ignore
        .as_ref()
        .is_some_and(|set| set.is_match(workspace_relative(context, path).as_ref()))
}

fn add_incomplete_js(context: &Context, path: &str, selection: &mut Selection) {
    let map = context.index.map;
    for test in map.tests.iter().filter(|t| !t.js_gaps.is_empty()) {
        selection.add_test(&map.binaries[test.binary as usize].id, &test.name, || {
            format!("{path} changed and its JavaScript coverage is incomplete")
        });
    }
}

fn select_change(context: &Context, change: &FileChange, selection: &mut Selection) {
    let path = change.path.as_str();
    let relative = workspace_relative(context, path);
    if is_ignored(context, path) {
        selection
            .skipped
            .push(format!("{path}: ignored by configuration"));
        return;
    }
    let file = context.index.file_ids.get(path).copied();
    let has_spans = file.is_some_and(|f| !context.index.spans_by_file[f as usize].is_empty());
    let mut matched_input = false;
    for input in &context.config.inputs {
        if !input.paths.is_match(relative.as_ref()) || (input.fallback && has_spans) {
            continue;
        }
        matched_input = true;
        select_input(context, input, path, selection);
    }
    if let Some(file) = file {
        for unit in context
            .index
            .units_for(file)
            .filter(|u| u.kind == "proc-macro")
        {
            select_linking(
                context,
                &unit.package,
                path,
                "changes what the proc-macro expands to",
                selection,
            );
        }
    }
    if has_spans {
        let file = file.unwrap();
        select_by_lines(context, file, change, selection);
        let embedded = !path.ends_with(".rs") && context.index.units_for(file).len() != 0;
        if embedded {
            select_by_unit(context, file, path, selection);
        }
    } else if let Some(file) = file {
        select_by_unit(context, file, path, selection);
    } else if path.ends_with(".rs") && change.kind == ChangeKind::Added {
        select_by_package(
            context,
            path,
            "is a Rust file added since the map",
            selection,
        );
    } else if path.ends_with(".rs") {
        selection.skipped.push(format!(
            "{path}: no recorded target compiled it (feature-gated or unused)"
        ));
    } else if !matched_input && is_package_test_input(context, path) {
        select_by_package_tests(context, path, selection);
    } else if !matched_input {
        selection
            .skipped
            .push(format!("{path}: not a build input of any recorded test"));
    }
}

fn select_input(context: &Context, input: &Input, path: &str, selection: &mut Selection) {
    let map = context.index.map;
    let mut candidates: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for test in &map.tests {
        candidates
            .entry(map.binaries[test.binary as usize].id.as_str())
            .or_default()
            .insert(test.name.as_str());
    }
    for (binary, tests) in context.current.into_iter().flatten() {
        candidates
            .entry(binary.as_str())
            .or_default()
            .extend(tests.iter().map(String::as_str));
    }
    for (binary, tests) in candidates {
        if input
            .binaries
            .as_ref()
            .is_some_and(|set| !set.is_match(binary))
        {
            continue;
        }
        match &input.tests {
            None => selection.add_binary(
                binary,
                format!("{path} is a configured input of this binary"),
            ),
            Some(patterns) => {
                for name in tests.into_iter().filter(|name| patterns.is_match(name)) {
                    selection.add_test(binary, name, || {
                        format!("{path} is a configured input of this test")
                    });
                }
            }
        }
    }
}

fn select_by_lines(context: &Context, file: u32, change: &FileChange, selection: &mut Selection) {
    let index = context.index;
    let map = index.map;
    let path = &change.path;
    let spans = &index.spans_by_file[file as usize];
    let mut outside: Option<u32> = None;
    let mut functions: BTreeMap<u32, u32> = BTreeMap::new();
    if change.kind == ChangeKind::Added && change.hunks.is_empty() {
        outside = Some(1);
    }
    for hunk in &change.hunks {
        if hunk.is_comment_only() {
            continue;
        }
        let (first, enclosing, uncovered) = affected(spans, hunk);
        for function in enclosing {
            functions.entry(function).or_insert(first);
        }
        if uncovered && outside.is_none() {
            outside = Some(first);
        }
    }
    let rust_outside = outside.is_some() && path.ends_with(".rs");
    if rust_outside {
        select_by_unit(context, file, path, selection);
    }
    if context.granularity == Granularity::File && (outside.is_some() || !functions.is_empty()) {
        let line = outside
            .or_else(|| functions.values().next().copied())
            .unwrap_or(1);
        for &test in &index.tests_by_file[file as usize] {
            let t = &map.tests[test as usize];
            selection.add_test(&map.binaries[t.binary as usize].id, &t.name, || {
                format!("{path}:{line} changed in a file it covered")
            });
        }
        return;
    }
    for (function, line) in &functions {
        for &test in &index.tests_by_function[*function as usize] {
            let t = &map.tests[test as usize];
            selection.add_test(&map.binaries[t.binary as usize].id, &t.name, || {
                format!(
                    "{path}:{line} changed inside `{}`, which it executed",
                    map.functions[*function as usize].name
                )
            });
        }
    }
    if let Some(line) = outside.filter(|_| !rust_outside) {
        for &test in &index.tests_by_file[file as usize] {
            let t = &map.tests[test as usize];
            selection.add_test(&map.binaries[t.binary as usize].id, &t.name, || {
                format!("{path}:{line} changed outside any function, in a file it covered")
            });
        }
    }
}

/// Returns the first changed line, the functions a change reaches (the innermost one inside a nested function's body, every enclosing one on its first or last line) and whether a line lies outside every function.
/// Spans must be sorted by start line, as supplied by `Map::index`.
pub fn affected(spans: &[(u32, u32, u32)], hunk: &Hunk) -> (u32, Vec<u32>, bool) {
    let insertion = hunk.old_count == 0;
    let first = if insertion {
        hunk.old_start.max(1)
    } else {
        hunk.old_start
    };
    let mut line = hunk.old_start;
    let last = line.saturating_add(hunk.old_count.saturating_sub(1));
    // Map::index sorts spans by start. Between consecutive starts and ends
    // the same functions cover every line, so inspect that interval once.
    let mut pending = spans.iter().copied().peekable();
    let mut active = Vec::new();
    let mut enclosing = Vec::new();
    let mut uncovered = false;
    loop {
        while let Some(span) = pending.next_if(|&(start, _, _)| start <= line) {
            if span.1 > line || (!insertion && span.1 == line) {
                active.push(span);
            }
        }
        let mut until = last;
        if let Some(&(start, _, _)) = pending.peek() {
            until = until.min(start - 1);
        }
        let mut narrowest = u32::MAX;
        for &(start, end, _) in &active {
            until = until.min(end);
            narrowest = narrowest.min(end - start);
        }
        uncovered |= active.is_empty();
        // Only the endpoints can touch a narrowest function's boundary.
        let boundary = active
            .iter()
            .any(|&(start, end, _)| end - start == narrowest && (start == line || end == until));
        enclosing.extend(
            active.iter().filter_map(|&(start, end, id)| {
                (boundary || end - start == narrowest).then_some(id)
            }),
        );
        if until == last {
            break;
        }
        line = until + 1;
        active.retain(|&(_, end, _)| end >= line);
    }
    enclosing.sort_unstable();
    enclosing.dedup();
    (first, enclosing, uncovered)
}

fn select_by_unit(context: &Context, file: u32, path: &str, selection: &mut Selection) {
    let index = context.index;
    let map = index.map;
    let units = index.units_for(file);
    if units.len() == 0 {
        select_by_package(
            context,
            path,
            "is not listed by any compiled target",
            selection,
        );
        return;
    }
    for unit in units {
        if let Some(binary) = unit.binary {
            selection.add_binary(
                &map.binaries[binary as usize].id,
                format!("{path} is compiled into this test binary"),
            );
            continue;
        }
        let why = if unit.kind == "proc-macro" {
            format!(
                "is an input of the {} {}, which coverage cannot see",
                unit.package, unit.kind
            )
        } else {
            format!(
                "changed outside any function of the {} {}, where a value can be compiled into the crates that link it",
                unit.package, unit.kind
            )
        };
        select_linking(context, &unit.package, path, &why, selection);
    }
}

fn select_by_package(context: &Context, path: &str, why: &str, selection: &mut Selection) {
    let Some(package) = context.workspace.owner_of(&context.repo.join(path)) else {
        selection
            .skipped
            .push(format!("{path}: {why} and no workspace package owns it"));
        return;
    };
    select_linking(context, &package.name, path, why, selection);
}

fn select_linking(
    context: &Context,
    package: &str,
    path: &str,
    why: &str,
    selection: &mut Selection,
) {
    let map = context.index.map;
    for binary in map
        .binaries
        .iter()
        .filter(|b| b.packages.iter().any(|p| p == package))
    {
        selection.add_binary(
            &binary.id,
            format!("{path} {why}; this binary links {package}"),
        );
    }
    let known: BTreeSet<&str> = map.binaries.iter().map(|b| b.id.as_str()).collect();
    if let Some(current) = context.current {
        for id in current.keys().filter(|id| !known.contains(id.as_str())) {
            if id == package || id.starts_with(&format!("{package}::")) {
                selection.add_binary(
                    id,
                    format!("{path} {why}; this binary is new since the map"),
                );
            }
        }
    }
}

fn is_package_test_input(context: &Context, path: &str) -> bool {
    let absolute = context.repo.join(path);
    context
        .workspace
        .owner_of(&absolute)
        .is_some_and(|package| absolute.starts_with(package.manifest_dir.join("tests")))
}

fn select_by_package_tests(context: &Context, path: &str, selection: &mut Selection) {
    let package = context
        .workspace
        .owner_of(&context.repo.join(path))
        .unwrap();
    for binary in context
        .index
        .map
        .binaries
        .iter()
        .filter(|b| b.package == package.name && b.kind == "test")
    {
        selection.add_binary(
            &binary.id,
            format!("{path} sits in {}'s tests directory", package.name),
        );
    }
}

fn add_unmapped_and_failed(context: &Context, selection: &mut Selection) {
    let map = context.index.map;
    for test in map.tests.iter().filter(|t| !t.passed) {
        let binary = &map.binaries[test.binary as usize];
        if binary.opaque {
            selection.add_binary(
                &binary.id,
                "it failed when the map was recorded".to_string(),
            );
        } else {
            selection.add_test(&binary.id, &test.name, || {
                "it failed when the map was recorded".to_string()
            });
        }
    }
    let Some(current) = context.current else {
        return;
    };
    let mut known: HashMap<&str, BTreeSet<&str>> = map
        .binaries
        .iter()
        .map(|binary| (binary.id.as_str(), BTreeSet::new()))
        .collect();
    for test in &map.tests {
        known
            .entry(map.binaries[test.binary as usize].id.as_str())
            .or_default()
            .insert(test.name.as_str());
    }
    for (binary, tests) in current {
        let Some(recorded) = known.get(binary.as_str()) else {
            selection.add_binary(binary, "the binary is new since the map".to_string());
            continue;
        };
        if recorded.contains(OPAQUE_BINARY_TEST) {
            continue;
        }
        for name in tests
            .iter()
            .filter(|name| !recorded.contains(name.as_str()))
        {
            selection.add_test(binary, name, || {
                "it has no recorded run: new, or ignored when the map was recorded".to_string()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::tia::cargo::Package;
    use crate::tia::map::{Binary, Function, Map, Span, Test, Unit};
    use std::path::PathBuf;

    fn hunk(old_start: u32, old_count: u32) -> Hunk {
        Hunk {
            old_start,
            old_count,
            removed: vec!["x".into()],
            added: vec!["y".into()],
            ..Hunk::default()
        }
    }

    fn fixture() -> (Map, Workspace) {
        let span = |file, start, end| Span { file, start, end };
        let map = Map {
            format: crate::tia::map::FORMAT,
            commit: "c".into(),
            created_at: 0,
            rustc: String::new(),
            cargo_args: Vec::new(),
            files: vec![
                "src/lib.rs".into(),
                "tests/a.rs".into(),
                "macros/src/lib.rs".into(),
                "src/sql/schema.sql".into(),
            ],
            functions: vec![
                Function {
                    name: "app::add".into(),
                    spans: vec![span(0, 1, 5)],
                },
                Function {
                    name: "app::mul".into(),
                    spans: vec![span(0, 8, 12)],
                },
                Function {
                    name: "a::adds".into(),
                    spans: vec![span(1, 1, 3)],
                },
                Function {
                    name: "a::muls".into(),
                    spans: vec![span(1, 5, 7)],
                },
                Function {
                    name: "m::expand".into(),
                    spans: vec![span(2, 1, 10)],
                },
            ],
            binaries: vec![Binary {
                id: "app::a".into(),
                package: "app".into(),
                kind: "test".into(),
                packages: vec!["app".into(), "macros".into()],
                opaque: false,
            }],
            units: vec![
                Unit {
                    package: "app".into(),
                    kind: "lib".into(),
                    binary: None,
                    files: vec![0, 3],
                },
                Unit {
                    package: "app".into(),
                    kind: "test".into(),
                    binary: Some(0),
                    files: vec![1],
                },
                Unit {
                    package: "macros".into(),
                    kind: "proc-macro".into(),
                    binary: None,
                    files: vec![2],
                },
            ],
            tests: vec![
                Test {
                    binary: 0,
                    name: "adds".into(),
                    functions: vec![0, 2],
                    passed: true,
                    millis: 1,
                    js_gaps: Vec::new(),
                    reads: Vec::new(),
                },
                Test {
                    binary: 0,
                    name: "muls".into(),
                    functions: vec![0, 1, 3],
                    passed: true,
                    millis: 1,
                    js_gaps: Vec::new(),
                    reads: Vec::new(),
                },
            ],
            ignored: Vec::new(),
            reads: None,
            boot: Vec::new(),
        };
        let package = |name: &str, dir: &str| Package {
            name: name.into(),
            manifest_dir: PathBuf::from(dir),
            dependencies: Vec::new(),
        };
        let workspace = Workspace {
            root: PathBuf::from("/repo"),
            target_dir: PathBuf::from("/repo/target"),
            packages: vec![package("app", "/repo"), package("macros", "/repo/macros")],
            config: Value::Null,
        };
        (map, workspace)
    }

    fn modified(path: &str, hunks: Vec<Hunk>) -> FileChange {
        FileChange {
            path: path.into(),
            kind: ChangeKind::Modified,
            hunks,
        }
    }

    fn selected(
        changes: &[FileChange],
        current: Option<&BTreeMap<String, BTreeSet<String>>>,
    ) -> Selection {
        selected_with(changes, current, &Config::default())
    }

    fn selected_with(
        changes: &[FileChange],
        current: Option<&BTreeMap<String, BTreeSet<String>>>,
        config: &Config,
    ) -> Selection {
        let (map, workspace) = fixture();
        let index = map.index();
        let context = Context {
            index: &index,
            workspace: &workspace,
            repo: Path::new("/repo"),
            config,
            granularity: Granularity::Function,
            current,
        };
        select(&context, changes)
    }

    fn names(selection: &Selection) -> Vec<String> {
        selection
            .tests
            .keys()
            .map(|(_, name)| name.clone())
            .collect()
    }

    #[test]
    fn a_line_inside_a_function_selects_only_its_tests() {
        let selection = selected(&[modified("src/lib.rs", vec![hunk(10, 1)])], None);
        assert_eq!(names(&selection), vec!["muls"]);
    }

    #[test]
    fn a_line_outside_functions_runs_every_binary_linking_its_crate() {
        let selection = selected(&[modified("src/lib.rs", vec![hunk(6, 1)])], None);
        assert!(selection.binaries.contains_key("app::a"));
    }

    #[test]
    fn an_opaque_binary_is_selected_whole_instead_of_by_its_placeholder_name() {
        let mut selection = Selection::default();
        selection.add_test("app::harness", OPAQUE_BINARY_TEST, || "covered".into());
        assert!(selection.tests.is_empty());
        assert!(selection.binaries.contains_key("app::harness"));
    }

    #[test]
    fn a_comment_only_change_selects_nothing() {
        let comment = Hunk {
            old_start: 10,
            old_count: 1,
            removed: vec!["// a".into()],
            added: vec!["// b".into()],
            ..Hunk::default()
        };
        assert!(
            selected(&[modified("src/lib.rs", vec![comment])], None)
                .tests
                .is_empty()
        );
    }

    #[test]
    fn reverse_lookups_match_scans_for_shared_and_repeated_files() {
        let (mut map, _) = fixture();
        map.files.push("unused.rs".into());
        map.units[1].files.extend([0, 1, 0]);
        map.tests[0].functions.extend([1, 2]);
        map.functions[1].spans.push(Span {
            file: 0,
            start: 15,
            end: 17,
        });
        let index = map.index();
        for file in 0..map.files.len() as u32 {
            let expected: Vec<_> = map
                .units
                .iter()
                .filter(|unit| unit.files.contains(&file))
                .collect();
            let units = index.units_for(file);
            assert_eq!(units.len(), expected.len());
            assert!(units.zip(expected).all(|(a, b)| std::ptr::eq(a, b)));
        }
        assert_eq!(index.tests_by_file[0], [0, 1]);
        assert_eq!(index.tests_by_file[1], [0, 1]);
        assert!(index.tests_by_file[4].is_empty());
    }

    #[test]
    fn a_proc_macro_change_runs_every_binary_linking_it() {
        let selection = selected(&[modified("macros/src/lib.rs", vec![hunk(1, 1)])], None);
        assert!(selection.binaries.contains_key("app::a"));
    }

    #[test]
    fn a_covered_file_that_a_crate_embeds_also_runs_the_binaries_linking_that_crate() {
        let (mut map, workspace) = fixture();
        map.files.push("web/app.js".into());
        map.functions.push(Function {
            name: "js web/app.js:1-5 render".into(),
            spans: vec![Span {
                file: 4,
                start: 1,
                end: 5,
            }],
        });
        map.units[0].files.push(4);
        map.tests[0].functions.push(5);
        let index = map.index();
        let context = Context {
            index: &index,
            workspace: &workspace,
            repo: Path::new("/repo"),
            config: &Config::default(),
            granularity: Granularity::Function,
            current: None,
        };
        let selection = select(&context, &[modified("web/app.js", vec![hunk(2, 1)])]);
        assert!(selection.binaries.contains_key("app::a"));
    }

    #[test]
    fn an_include_str_input_runs_every_binary_linking_its_crate() {
        let selection = selected(&[modified("src/sql/schema.sql", vec![hunk(1, 1)])], None);
        assert!(selection.binaries.contains_key("app::a"));
    }

    #[test]
    fn a_modified_file_no_target_compiled_is_skipped_but_a_new_one_is_not() {
        let gated = selected(&[modified("src/other.rs", vec![hunk(1, 1)])], None);
        assert!(gated.tests.is_empty() && gated.binaries.is_empty());
        let added = selected(
            &[FileChange {
                path: "src/new.rs".into(),
                kind: ChangeKind::Added,
                hunks: Vec::new(),
            }],
            None,
        );
        assert!(added.binaries.contains_key("app::a"));
    }

    #[test]
    fn a_runtime_input_selects_the_configured_tests() {
        let config = Config::from_metadata(&serde_json::json!({
            "inputs": [{ "paths": ["src/**/*.rs"], "binaries": ["app::*"], "tests": ["mul*"] }]
        }))
        .unwrap();
        let comment = Hunk {
            old_start: 1,
            old_count: 1,
            removed: vec!["// a".into()],
            added: vec!["// b".into()],
            ..Hunk::default()
        };
        let selection = selected_with(&[modified("src/lib.rs", vec![comment])], None, &config);
        assert_eq!(names(&selection), vec!["muls"]);
    }

    #[test]
    fn a_fallback_input_only_applies_to_files_without_coverage() {
        let config = Config::from_metadata(&serde_json::json!({
            "inputs": [{ "paths": ["src/**"], "tests": ["mul*"], "fallback": true }]
        }))
        .unwrap();
        let comment = Hunk {
            old_start: 1,
            old_count: 1,
            removed: vec!["// a".into()],
            added: vec!["// b".into()],
            ..Hunk::default()
        };
        assert!(
            selected_with(&[modified("src/lib.rs", vec![comment])], None, &config)
                .tests
                .is_empty()
        );
        let uncovered = selected_with(&[modified("src/page.tsx", vec![hunk(1, 1)])], None, &config);
        assert_eq!(names(&uncovered), vec!["muls"]);
    }

    #[test]
    fn a_configured_input_under_tests_replaces_the_tests_directory_rule() {
        let config = Config::from_metadata(&serde_json::json!({
            "inputs": [{ "paths": ["tests/fixtures/**"], "tests": ["mul*"] }]
        }))
        .unwrap();
        let selection = selected_with(
            &[modified("tests/fixtures/app/page.js", vec![hunk(1, 1)])],
            None,
            &config,
        );
        assert_eq!(names(&selection), vec!["muls"]);
        assert!(selection.binaries.is_empty());
        let unconfigured = selected(
            &[modified("tests/fixtures/app/page.js", vec![hunk(1, 1)])],
            None,
        );
        assert!(unconfigured.binaries.contains_key("app::a"));
    }

    #[test]
    fn the_boundary_lines_of_a_nested_function_reach_its_enclosing_function() {
        let spans = [(1, 30, 0), (5, 8, 1), (10, 10, 2)];
        assert_eq!(affected(&spans, &hunk(5, 1)), (5, vec![0, 1], false));
        assert_eq!(affected(&spans, &hunk(10, 1)), (10, vec![0, 2], false));
        assert_eq!(affected(&spans, &hunk(6, 1)), (6, vec![1], false));
    }

    #[test]
    fn a_rust_line_outside_functions_selects_by_the_unit_it_is_compiled_into() {
        let selection = selected(&[modified("tests/a.rs", vec![hunk(4, 1)])], None);
        assert!(selection.binaries.contains_key("app::a"));
    }

    #[test]
    fn a_test_ignored_when_the_map_was_recorded_runs_once_it_is_enabled() {
        let current = BTreeMap::from([(
            "app::a".to_string(),
            BTreeSet::from(["adds".to_string(), "muls".to_string(), "slow".to_string()]),
        )]);
        let (mut map, workspace) = fixture();
        map.ignored = vec![(0, "slow".to_string())];
        let index = map.index();
        let config = Config::default();
        let context = Context {
            index: &index,
            workspace: &workspace,
            repo: Path::new("/repo"),
            config: &config,
            granularity: Granularity::Function,
            current: Some(&current),
        };
        assert_eq!(names(&select(&context, &[])), vec!["slow"]);
    }

    #[test]
    fn tests_with_incomplete_javascript_coverage_run_on_any_non_rust_change() {
        let (mut map, workspace) = fixture();
        map.tests[0].js_gaps = vec!["teardown did not finish".into()];
        let index = map.index();
        let config = Config::default();
        let context = Context {
            index: &index,
            workspace: &workspace,
            repo: Path::new("/repo"),
            config: &config,
            granularity: Granularity::Function,
            current: None,
        };
        let frontend = select(&context, &[modified("web/app.js", vec![hunk(1, 1)])]);
        assert_eq!(names(&frontend), vec!["adds"]);
        let rust = select(&context, &[modified("src/lib.rs", vec![hunk(10, 1)])]);
        assert_eq!(names(&rust), vec!["muls"]);
    }

    #[test]
    fn manifests_force_a_full_run() {
        assert!(
            selected(&[modified("macros/Cargo.toml", vec![hunk(1, 1)])], None)
                .full
                .is_some()
        );
    }

    #[test]
    fn tests_new_since_the_map_always_run() {
        let current = BTreeMap::from([(
            "app::a".to_string(),
            BTreeSet::from(["adds".to_string(), "muls".to_string(), "fresh".to_string()]),
        )]);
        assert_eq!(names(&selected(&[], Some(&current))), vec!["fresh"]);
    }

    #[test]
    fn a_change_inside_a_function_is_not_uncovered() {
        let spans = [(1, 10, 0), (12, 20, 1)];
        assert_eq!(affected(&spans, &hunk(3, 2)), (3, vec![0], false));
    }

    #[test]
    fn a_change_between_functions_is_uncovered() {
        let spans = [(1, 10, 0), (12, 20, 1)];
        assert_eq!(affected(&spans, &hunk(10, 3)), (10, vec![0, 1], true));
        assert_eq!(affected(&spans, &hunk(11, 1)), (11, vec![], true));
    }

    #[test]
    fn nested_spans_cover_their_parent() {
        let spans = [(1, 30, 0), (5, 8, 1)];
        assert_eq!(affected(&spans, &hunk(6, 10)), (6, vec![0, 1], false));
    }

    #[test]
    fn a_change_inside_a_nested_function_selects_only_the_innermost() {
        let spans = [(1, 30, 0), (5, 8, 1)];
        assert_eq!(affected(&spans, &hunk(6, 1)), (6, vec![1], false));
        assert_eq!(affected(&spans, &hunk(20, 1)), (20, vec![0], false));
    }

    #[test]
    fn an_insertion_after_a_closing_line_is_outside() {
        let spans = [(1, 10, 0)];
        assert_eq!(affected(&spans, &hunk(10, 0)), (10, vec![], true));
        assert_eq!(affected(&spans, &hunk(4, 0)), (4, vec![0], false));
    }

    #[test]
    fn intervals_match_individual_lines_with_overlaps_and_gaps() {
        let spans = [
            (1, 12, 0),
            (2, 8, 1),
            (2, 8, 2),
            (4, 6, 3),
            (5, 7, 4),
            (10, 10, 5),
            (14, 17, 1),
        ];
        for first in 1..=18 {
            for last in first..=18 {
                let mut ids = Vec::new();
                let mut uncovered = false;
                for line in first..=last {
                    let (_, hits, gap) = affected(&spans, &hunk(line, 1));
                    ids.extend(hits);
                    uncovered |= gap;
                }
                ids.sort_unstable();
                ids.dedup();
                assert_eq!(
                    affected(&spans, &hunk(first, last - first + 1)),
                    (first, ids, uncovered)
                );
            }
        }
    }

    #[test]
    fn the_last_representable_line_is_inclusive() {
        let spans = [(1, u32::MAX, 0), (u32::MAX, u32::MAX, 1)];
        assert_eq!(affected(&spans, &hunk(1, u32::MAX)), (1, vec![0, 1], false));
        assert_eq!(affected(&spans, &hunk(0, 0)), (1, vec![], true));
    }
}
