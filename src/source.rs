// The versioned form of a suite is one Rust file per Pest file, with the PHP of
// each step inside php!(...). This module groups those files into batches and
// writes what rustc and PHP need for each: tests.rs, bindings.php and report.json.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// Source bytes per binary: more binaries compile in parallel, fewer start faster.
const BATCH_BYTES: u64 = 320_000;
/// Batches smaller than this share a binary with others.
const SMALL_BATCH_BYTES: u64 = BATCH_BYTES / 4;

struct TestFile {
    path: String,
    source: Option<PathBuf>,
    row: Value,
}

pub fn read_manifest(dir: &Path) -> Result<BTreeMap<String, Value>> {
    let path = dir.join("manifest.json");
    let text = fs::read(&path)
        .with_context(|| format!("Cannot read {}. Run suite translate", path.display()))?;
    serde_json::from_slice(&text).with_context(|| format!("Invalid {}", path.display()))
}

pub fn rust_path(dir: &Path, test: &str) -> Result<PathBuf> {
    // Those of phpunit.xml that are not below tests/ keep their whole path.
    let relative = test
        .strip_prefix("tests/")
        .unwrap_or(test)
        .strip_suffix(".php")
        .context("test path")?;
    ensure!(
        !relative.starts_with('/') && !relative.split('/').any(|part| part == ".."),
        "Unexpected test path {test}"
    );
    Ok(dir.join(format!("{relative}.rs")))
}

/// Whether a test file is one of the paths, or inside one of them. No paths: every file.
pub fn selected(paths: &[String], file: &str) -> bool {
    paths.is_empty()
        || paths.iter().any(|path| {
            file == path
                || file
                    .strip_prefix(path.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
}

/// A cold run can select every file by name. Index those names once per manifest
/// scan instead of comparing every row with the entire list.
pub fn selection(paths: &[String]) -> impl Fn(&str) -> bool {
    let index =
        (paths.len() > 8).then(|| paths.iter().map(String::as_str).collect::<BTreeSet<_>>());
    move |file| match &index {
        None => selected(paths, file),
        Some(index) => {
            index.contains(file)
                || file
                    .match_indices('/')
                    .any(|(end, _)| index.contains(&file[..end]))
        }
    }
}

/// `cases`: the only cases to run of the files it has; the other files run whole.
/// `excluded`: the tests of each file whose group phpunit.xml leaves out of the suite.
/// `fresh`: the files whose cases each run in a new PHP process.
pub fn generate(
    dir: &Path,
    target: &Path,
    only: &[String],
    cases: &BTreeMap<String, BTreeSet<String>>,
    excluded: &BTreeMap<String, Vec<String>>,
    fresh: &[&str],
    shared_boot: &[String],
) -> Result<Vec<PathBuf>> {
    // A folder's tests share binaries. Cases that need their own PHP process keep
    // a binary from sharing the pool's boot, so their files go apart.
    let mut groups: BTreeMap<(String, bool), Vec<TestFile>> = BTreeMap::new();
    let includes = selection(only);
    for (path, mut row) in read_manifest(dir)? {
        if !includes(&path) {
            continue;
        }
        if let Some(left_out) = excluded.get(&path)
            && !leave_out(&mut row, left_out)
        {
            continue;
        }
        if let (Some(names), Some(all)) = (cases.get(&path), row["cases"].as_array_mut()) {
            all.retain(|case| case[1].as_str().is_some_and(|name| names.contains(name)));
        }
        let cases = row["cases"].as_array().context("manifest cases")?;
        let isolated = fresh.contains(&path.as_str())
            || cases
                .iter()
                .any(|case| case[2].as_str() == Some("isolated"));
        let folders: Vec<&str> = path.split('/').skip(1).collect();
        let group = folders[..folders.len().saturating_sub(1).min(2)].join("-");
        let source = if cases.is_empty() {
            None
        } else {
            Some(rust_path(dir, &path)?)
        };
        groups
            .entry((group, isolated))
            .or_default()
            .push(TestFile { path, source, row });
    }
    let shared = read_shared(dir)?;
    let enums = read_enums(&dir.join(ENUMS))?;
    // Each binary costs a compilation of the runtime and a process start, so the
    // small batches of different folders go together, when they run the same way.
    // The name, whether it is isolated and shares the pool's boot, the files and their bytes.
    type Chunk = (String, (bool, bool), Vec<TestFile>, u64);
    let mut chunks: Vec<Chunk> = Vec::new();
    for ((group, isolated), files) in groups {
        // A partial run keeps its binaries apart from those of the whole suite.
        let group = if !only.is_empty() {
            format!("only-{group}")
        } else {
            group
        };
        let group = match (group.as_str(), isolated) {
            ("", false) => "root".to_string(),
            ("", true) => "root-isolated".to_string(),
            (name, false) => name.to_string(),
            (name, true) => format!("{name}-isolated"),
        };
        let mut batch: Vec<TestFile> = Vec::new();
        let mut size = 0;
        let mut number = 1;
        for file in files {
            let bytes = match &file.source {
                Some(source) => fs::metadata(source)
                    .with_context(|| format!("Missing {}", source.display()))?
                    .len(),
                None => 0,
            };
            if !batch.is_empty() && size + bytes > BATCH_BYTES {
                chunks.push((
                    format!("{group}-{number}"),
                    (isolated, true),
                    std::mem::take(&mut batch),
                    size,
                ));
                size = 0;
                number += 1;
            }
            size += bytes;
            batch.push(file);
        }
        chunks.push((format!("{group}-{number}"), (isolated, true), batch, size));
    }
    // Only files that all share the pool's boot, or all do not, share a binary.
    for (_, (_, boot), files, _) in &mut chunks {
        *boot = files.iter().all(|file| {
            shared_boot
                .iter()
                .any(|prefix| file.path.starts_with(prefix.as_str()))
        });
    }
    let mut planned: Vec<(String, Vec<TestFile>)> = Vec::new();
    let mut open: BTreeMap<(bool, bool), (String, Vec<TestFile>, u64)> = BTreeMap::new();
    for (name, kind, files, size) in chunks {
        if size >= SMALL_BATCH_BYTES {
            planned.push((name, files));
            continue;
        }
        if let Some((_, _, packed)) = open.get(&kind)
            && packed + size > BATCH_BYTES / 2
        {
            let (first, files, _) = open.remove(&kind).unwrap();
            planned.push((first, files));
        }
        let entry = open.entry(kind).or_insert_with(|| (name, Vec::new(), 0));
        entry.1.extend(files);
        entry.2 += size;
    }
    for (name, files, _) in open.into_values() {
        planned.push((name, files));
    }
    // The batches are written at the same time: a large suite has hundreds of megabytes of them.
    let next = std::sync::atomic::AtomicUsize::new(0);
    let written: Vec<std::sync::Mutex<Option<Result<PathBuf>>>> =
        planned.iter().map(|_| Default::default()).collect();
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(planned.len());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((name, files)) = planned.get(index) else {
                        break;
                    };
                    *written[index].lock().unwrap() =
                        Some(write_batch(&target.join(name), files, &shared, &enums));
                }
            });
        }
    });
    let batches = written
        .into_iter()
        .map(|slot| slot.into_inner().unwrap().context("unwritten batch")?)
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        !batches.is_empty(),
        "No test matches {}",
        if only.is_empty() {
            "the suite".into()
        } else {
            only.join(", ")
        }
    );
    Ok(batches)
}

#[derive(Default)]
struct Php {
    uses: [Vec<String>; 2],
    arms: [BTreeMap<u64, String>; 2],
}

/// PHP functions that more than one test file calls, by mode and name.
type Shared = [BTreeMap<String, String>; 2];
const SHARED_FILES: [&str; 2] = ["helpers.php", "helpers-strict.php"];

// Move the functions that several files repeat into helpers.php. A shared name ends in the
// hash of its body, so equal names are equal functions.
pub fn share(dir: &Path, files: &[PathBuf]) -> Result<()> {
    const NOTE: &str = "\n// PHP functions of the test file that the steps above call.\n";
    let mut seen: [BTreeMap<String, usize>; 2] = Default::default();
    let mut sources = Vec::new();
    for file in files {
        let code = fs::read_to_string(file)?;
        let Some((head, tail)) = code.rsplit_once(NOTE) else {
            continue;
        };
        let mut items: [Vec<String>; 2] = Default::default();
        let mut loaders: [Option<String>; 2] = Default::default();
        let mut rest = tail.trim_start();
        while !rest.is_empty() {
            let word = identifier(rest);
            let mode = match word {
                "php_items" => 0,
                "php_items_strict" => 1,
                _ => bail!("Unexpected code after the functions of {}", file.display()),
            };
            let (text, after) = literal(
                rest[word.len()..]
                    .strip_prefix("!(")
                    .context("php_items!")?,
            )?;
            let functions = match text.trim_start().strip_prefix("//loaders\n") {
                None => text,
                Some(both) => {
                    let (first, second) = both
                        .split_once("\n//functions\n")
                        .context("php_items! loaders")?;
                    loaders[mode] = Some(first.to_string());
                    second
                }
            };
            items[mode] = top_level(functions, "function ");
            for item in &items[mode] {
                *seen[mode].entry(item.clone()).or_default() += 1;
            }
            rest = after
                .trim_start()
                .strip_prefix(");")
                .context("php_items! end")?
                .trim_start();
        }
        sources.push((file, head.to_string(), items, loaders));
    }
    let shared: [BTreeMap<String, &String>; 2] = [0, 1].map(|mode| {
        seen[mode]
            .iter()
            .filter(|(_, count)| **count > 1)
            .filter_map(|(item, _)| Some((shared_name(item)?.to_string(), item)))
            .collect()
    });
    for (file, head, items, loaders) in sources {
        let mut tail = String::new();
        for mode in 0..2 {
            let own: Vec<&str> = items[mode]
                .iter()
                .filter(|i| !shared_name(i).is_some_and(|n| shared[mode].contains_key(n)))
                .map(String::as_str)
                .collect();
            if own.is_empty() && loaders[mode].is_none() {
                continue;
            }
            let loaders = loaders[mode]
                .as_ref()
                .map_or(String::new(), |l| format!("//loaders\n{l}\n//functions\n"));
            let text = format!("\n{loaders}{}\n", own.join("\n"));
            writeln!(
                tail,
                "php_items{}!({});",
                if mode == 1 { "_strict" } else { "" },
                raw_string(&text)
            )?;
        }
        fs::write(
            file,
            if tail.is_empty() {
                head
            } else {
                format!("{head}{NOTE}{tail}")
            },
        )?;
    }
    for (mode, items) in shared.iter().enumerate() {
        write_shared(dir, mode, items.values().copied())?;
    }
    Ok(())
}

/// The text as a raw string of Rust, with the marks that it needs.
pub fn raw_string(text: &str) -> String {
    let mut marks = "#".to_string();
    while text.contains(&format!("\"{marks}")) {
        marks.push('#');
    }
    format!("r{marks}\"{text}\"{marks}")
}

fn shared_name(function: &str) -> Option<&str> {
    let name = identifier(function.strip_prefix("function ")?);
    let (_, hash) = name.rsplit_once('_')?;
    (hash.len() == 8 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(name)
}

pub const ENUMS: &str = "enums.rs";

// The enums of enums.rs by their Rust name.
pub fn read_enums(path: &Path) -> Result<BTreeMap<String, String>> {
    let mut enums = BTreeMap::new();
    if !path.is_file() {
        return Ok(enums);
    }
    let text = fs::read_to_string(path)?;
    let Some(start) = text.find("// enum ") else {
        return Ok(enums);
    };
    for item in top_level(&text[start..], "// enum ") {
        let name = item
            .split_once("pub enum ")
            .map(|(_, rest)| identifier(rest))
            .with_context(|| format!("Invalid {}", path.display()))?;
        enums.insert(name.to_string(), item);
    }
    Ok(enums)
}

/// Add a partial translation's enums and shared functions to the ones that the other tests use.
pub fn merge(dir: &Path, stage: &Path) -> Result<()> {
    let mut enums = read_enums(&dir.join(ENUMS))?;
    enums.extend(read_enums(&stage.join(ENUMS))?);
    if !enums.is_empty() {
        let note = "// Generated by `cargo laravel-test suite translate`: the application's enums that the tests use.\n";
        let items: Vec<&str> = enums.values().map(|item| item.trim_end()).collect();
        fs::write(
            stage.join(ENUMS),
            format!("{note}\n{}\n", items.join("\n\n")),
        )?;
    }
    let (mut shared, new) = (read_shared(dir)?, read_shared(stage)?);
    for (mode, functions) in new.into_iter().enumerate() {
        shared[mode].extend(functions);
        write_shared(stage, mode, shared[mode].values())?;
    }
    Ok(())
}

fn write_shared<'a>(
    dir: &Path,
    mode: usize,
    functions: impl Iterator<Item = &'a String>,
) -> Result<()> {
    let mut php = format!(
        "<?php\ndeclare(strict_types={mode});\n// Generated by `cargo laravel-test suite translate`: PHP functions that several tests call.\nnamespace PestRustUnit;\n"
    );
    let mut empty = true;
    for item in functions {
        write!(php, "\n{}\n", item.trim_end())?;
        empty = false;
    }
    if !empty {
        fs::write(dir.join(SHARED_FILES[mode]), php)?;
    }
    Ok(())
}

/// Drops the excluded tests of a file's row in the manifest. False when phpunit.xml leaves out every
/// test it had, so that the file is not in the suite.
pub fn leave_out(row: &mut Value, left_out: &[String]) -> bool {
    let Some(cases) = row["cases"].as_array_mut() else {
        return true;
    };
    cases.retain(|case| !excluded_case(case[1].as_str().unwrap_or(""), left_out));
    !cases.is_empty()
        || row["inactive"]
            .as_array()
            .is_some_and(|all| !all.is_empty())
}

/// Whether a case is one of the tests phpunit.xml leaves out: a dataset adds its row to the name.
pub fn excluded_case(name: &str, left_out: &[String]) -> bool {
    left_out.iter().any(|test| {
        name.strip_prefix(test.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(" with data set "))
    })
}

pub fn shared_files(dir: &Path) -> [PathBuf; 2] {
    SHARED_FILES.map(|name| dir.join(name))
}

fn read_shared(dir: &Path) -> Result<Shared> {
    let mut shared = Shared::default();
    for (mode, path) in shared_files(dir).iter().enumerate() {
        if !path.is_file() {
            continue;
        }
        let text = fs::read_to_string(path)?;
        let (_, functions) = text
            .split_once("\nnamespace PestRustUnit;\n")
            .with_context(|| format!("Invalid {}", path.display()))?;
        for item in top_level(functions, "function ") {
            let name = shared_name(&item)
                .with_context(|| format!("Unexpected function in {}", path.display()))?;
            shared[mode].insert(name.to_string(), item);
        }
    }
    Ok(shared)
}

/// The PHP functions of the shared helpers files, read once for every translated file: with
/// each file's own (file_php_functions), the ones the application in Rust's evaluator runs.
pub fn shared_php_functions(dir: &Path) -> Result<Vec<String>> {
    let mut functions = Vec::new();
    for name in shared_files(dir).iter().filter(|path| path.is_file()) {
        let text = fs::read_to_string(name)?;
        if let Some((_, items)) = text.split_once("\nnamespace PestRustUnit;\n") {
            functions.extend(
                top_level(items, "function ")
                    .into_iter()
                    .filter(|item| item.starts_with("function ")),
            );
        }
    }
    Ok(functions)
}

/// The PHP functions a translated file declares in its `php_items!`.
pub fn file_php_functions(code: &str) -> Result<Vec<String>> {
    let mut functions = Vec::new();
    let mut rest = code;
    while let Some(at) = rest.find("\nphp_items") {
        rest = &rest[at + 1..];
        let word = identifier(rest);
        let Some(after) = rest[word.len()..].strip_prefix("!(") else {
            continue;
        };
        let (text, after) = literal(after)?;
        let text = text
            .split_once("\n//functions\n")
            .map_or(text, |(_, functions)| functions);
        functions.extend(
            top_level(text, "function ")
                .into_iter()
                .filter(|item| item.starts_with("function ")),
        );
        rest = after;
    }
    Ok(functions)
}

/// The PHP classes a translated file imports in its `php_use!`: its steps name them by their last
/// segment.
pub fn file_php_uses(code: &str) -> Result<Vec<String>> {
    let mut php = Php::default();
    collect(
        code,
        0,
        &mut php,
        &mut Default::default(),
        &mut Default::default(),
    )?;
    let [uses, _] = php.uses;
    Ok(uses)
}

/// The classes and traits that a translated file gives its test case, `pest()->use(FakesPayments::class)`: Laravel calls
/// their `setUpFakesPayments()` before each case, whether a step names them or not.
pub fn file_php_context(code: &str) -> Vec<String> {
    let named: BTreeSet<&str> = code
        .split("require_context(")
        .skip(1)
        .filter_map(|rest| rest.split_once("::class()").map(|(class, _)| class))
        .collect();
    // `classes!` has the full name of each one.
    code.lines()
        .filter_map(|line| line.trim().split_once(" {").map(|(class, _)| class))
        .filter(|class| {
            class.contains("::") && named.contains(class.rsplit("::").next().unwrap_or_default())
        })
        .map(|class| class.replace("::", "\\"))
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect()
}

// The shared functions that this code names, and those that they name in turn.
fn add_shared(code: &str, shared: &Shared, functions: &mut [BTreeSet<String>; 2]) {
    let mut pending = vec![code];
    while let Some(text) = pending.pop() {
        for name in text
            .split(|c: char| !(c == '_' || c.is_ascii_alphanumeric()))
            .filter(|word| word.len() > 9)
        {
            for mode in 0..2 {
                if let Some(item) = shared[mode].get(name)
                    && functions[mode].insert(item.clone())
                {
                    pending.push(item);
                }
            }
        }
    }
}

/// Whether the PHP file of this translation declares strict types.
fn strict_types(code: &str) -> bool {
    code.lines().any(|line| line == "strict_types!();")
}

fn write_batch(
    dest: &Path,
    files: &[TestFile],
    shared: &Shared,
    enums: &BTreeMap<String, String>,
) -> Result<PathBuf> {
    fs::create_dir_all(dest)?;
    let mut rust = String::from(
        "#![forbid(unsafe_code)]\n#![allow(dead_code, unused_variables, unused_assignments, unused_macros, unused_mut, unused_parens)]\n// The suite build compiles runtime.rs, testing.rs and batch.rs once, as this crate.\nuse unit_runtime::*;\n",
    );
    let (mut active, mut ignored) = (String::new(), String::new());
    let (mut cases, mut inactive, mut isolated, mut listed) = (vec![], vec![], vec![], vec![]);
    // The cases that PHP runs whole.
    let mut whole = vec![];
    // Functions and class loaders are named after their content, so equal ones are one.
    let mut functions: [BTreeSet<String>; 2] = Default::default();
    let mut loaders: [BTreeSet<String>; 2] = Default::default();
    let mut used_enums = BTreeSet::new();
    let mut scopes = Vec::new();
    for (index, file) in files.iter().enumerate() {
        listed.push(json!({"path": file.path, "sha256": file.row["sha256"]}));
        // The files that it loads itself, which PHP needs before its test case.
        // Whether it writes in the application's folders.
        for key in ["loads", "writes", "alone"] {
            if !file.row[key].is_null() {
                listed[index][key] = file.row[key].clone();
            }
        }
        let code = file.source.as_ref().map(fs::read_to_string).transpose()?;
        let strict = code.as_deref().is_some_and(strict_types);
        for (n, case) in file.row["cases"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let (Some(function), Some(name)) = (case[0].as_str(), case[1].as_str()) else {
                bail!("Invalid case in {}", file.path)
            };
            let id = format!("case_f{index}_{n}");
            // Only a future needs a closure. Synchronous cases already have the runner's signature.
            if code
                .as_ref()
                .is_some_and(|code| code.contains(&format!("pub async fn {function}(")))
            {
                writeln!(
                    active,
                    "        (\"{id}\", false, || run(f{index}::{function}())),"
                )?;
            } else {
                writeln!(
                    active,
                    "        (\"{id}\", {strict}, f{index}::{function}),"
                )?;
            }
            match case[2].as_str() {
                Some("isolated") => isolated.push(id.clone()),
                Some("php") => whole.push(id.clone()),
                _ => {}
            }
            cases.push(json!({"file": index, "name": name, "rust": id, "test": function}));
        }
        for (n, name) in file.row["inactive"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let id = format!("case_f{index}_x{n}");
            writeln!(ignored, "        \"{id}\",")?;
            inactive.push(json!({"file": index, "name": name, "rust": id}));
        }
        let mut php = Php::default();
        if let (Some(source), Some(code)) = (&file.source, code) {
            collect(&code, index as u64, &mut php, &mut functions, &mut loaders)
                .with_context(|| format!("Cannot read the PHP of {}", source.display()))?;
            add_shared(&code, shared, &mut functions);
            used_enums.extend(
                code.split(|c: char| !(c == '_' || c.is_ascii_alphanumeric()))
                    .filter_map(|word| enums.get_key_value(word)),
            );
            let code = raising(&code)
                .with_context(|| format!("Cannot read the Rust of {}", source.display()))?;
            write!(
                rust,
                "#[rustfmt::skip]\nmod f{index} {{\nuse super::*;\nconst PHP_FILE: usize = {index};\n{code}\n}}\n"
            )?;
        }
        scopes.push(php);
    }
    let used: String = used_enums
        .into_iter()
        .map(|(_, item)| item.as_str())
        .collect();
    // php_enum! comes from the runtime crate, which a module only sees by importing it.
    let import = if used.is_empty() {
        ""
    } else {
        "use unit_runtime::php_enum;\n"
    };
    write!(rust, "mod enums {{\n{import}{used}}}\n")?;
    // A lone batch runs this main directly. A shared binary calls it through the batch library.
    write!(
        rust,
        "#[cfg(not(test))]\npub fn main() -> Result<()> {{\n    run_suite_batch(&[\n{active}    ], &[\n{ignored}    ])\n}}\n"
    )?;
    fs::write(dest.join("tests.rs"), rust)?;
    let strict = scopes.iter().any(|s| !s.arms[1].is_empty())
        || !functions[1].is_empty()
        || !loaders[1].is_empty();
    fs::write(
        dest.join("bindings.php"),
        bindings(0, strict, &scopes, &functions[0], &loaders[0])?,
    )?;
    if strict {
        fs::write(
            dest.join("strict.php"),
            bindings(1, strict, &scopes, &functions[1], &loaders[1])?,
        )?;
    }
    let mut report = json!({"cases": cases, "inactive": inactive, "files": listed});
    if !isolated.is_empty() {
        report["isolated"] = json!(isolated);
    }
    if !whole.is_empty() {
        report["whole"] = json!(whole);
    }
    fs::write(dest.join("report.json"), serde_json::to_vec(&report)?)?;
    Ok(dest.to_path_buf())
}

fn bindings(
    mode: usize,
    strict: bool,
    scopes: &[Php],
    functions: &BTreeSet<String>,
    loaders: &BTreeSet<String>,
) -> Result<String> {
    let mut out = format!(
        "<?php\ndeclare(strict_types={mode});\n// Generated from the php!(...) steps of the Rust tests.\n"
    );
    for loader in loaders {
        writeln!(out, "{loader}")?;
    }
    out.push_str("namespace PestRustUnit {\n");
    if mode == 0 {
        if strict {
            out.push_str("require __DIR__.'/strict.php';\n");
        }
        out.push_str("require __DIR__.'/adapter.php';\n");
        out.push_str("function invokeService(int $id,#[\\SensitiveParameter] array $args): mixed {\n    return match ($id >> 48) {\n");
        for index in 0..scopes.len() {
            writeln!(out, "        {index} => phpFile{index}($id,$args),")?;
        }
        out.push_str(
            "        default => throw new \\RuntimeException('Unknown service'),\n    };\n}\n",
        );
    }
    for function in functions {
        if RUST_DATA.load(std::sync::atomic::Ordering::Relaxed) {
            writeln!(out, "{}", factory_steps(function, mode == 1))?;
        } else {
            writeln!(out, "{function}")?;
        }
    }
    out.push_str("}\n");
    for (index, scope) in scopes.iter().enumerate() {
        if mode == 1 && scope.arms[1].is_empty() {
            continue;
        }
        out.push_str("namespace PestRustUnit {\n");
        for name in &scope.uses[0] {
            writeln!(out, "use {name};")?;
        }
        let name = if mode == 1 { "phpStrict" } else { "phpFile" };
        // As the compiler's own bindings: see `inTest` in adapter.php.
        let in_test = scope.arms[mode]
            .iter()
            .any(|(_, php)| php.contains("context()"));
        let parameters = "int $id,#[\\SensitiveParameter] array $args";
        let (opens, closes) = if in_test {
            (
                format!("inTest(static fn({parameters}): mixed => "),
                ")($id,$args)",
            )
        } else {
            (String::new(), "")
        };
        writeln!(
            out,
            "function {name}{index}({parameters}): mixed {{\n    return {opens}match ($id) {{"
        )?;
        for (id, php) in &scope.arms[mode] {
            writeln!(out, "        {id} => {php},")?;
        }
        let default = if mode == 0 && !scope.arms[1].is_empty() {
            format!("phpStrict{index}($id,$args)")
        } else {
            "throw new \\RuntimeException('Unknown service')".into()
        };
        writeln!(
            out,
            "        default => {default},\n    }}{closes};\n}}\n}}"
        )?;
    }
    Ok(out)
}

// The same hash as php_id in runtime.rs.
fn php_id(scope: u64, strict: bool, code: &str) -> u64 {
    let mut hash: u64 = if strict {
        0x9ae1_6a3b_2f90_404f
    } else {
        0xcbf2_9ce4_8422_2325
    };
    for byte in code.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    (scope << 48) | (hash & 0xffff_ffff_ffff)
}

fn collect(
    code: &str,
    scope: u64,
    php: &mut Php,
    functions: &mut [BTreeSet<String>; 2],
    loaders: &mut [BTreeSet<String>; 2],
) -> Result<()> {
    let mut at = 0;
    while at < code.len() {
        if let Some(end) = skip(code, at)? {
            at = end;
            continue;
        }
        let word = identifier(&code[at..]);
        if word.is_empty() {
            at += code[at..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let after = at + word.len();
        let strict = usize::from(word.ends_with("_strict"));
        let kind = word.strip_suffix("_strict").unwrap_or(word);
        if !matches!(kind, "php" | "scalar" | "php_use" | "php_items")
            || !code[after..].starts_with('!')
        {
            at = after;
            continue;
        }
        let open = after + 1 + (code[after + 1..].len() - code[after + 1..].trim_start().len());
        let body = &code[open + 1..];
        match kind {
            "php_use" => {
                let end = body.find('}').context("php_use!")?;
                for name in body[..end]
                    .split(';')
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                {
                    php.uses[0].push(
                        name.split_whitespace()
                            .collect::<String>()
                            .replace("::", "\\"),
                    );
                }
            }
            "php_items" => {
                let (text, _) = literal(body)?;
                let functions_text = match text.trim_start().strip_prefix("//loaders\n") {
                    None => text,
                    Some(rest) => {
                        let (first, second) = rest
                            .split_once("\n//functions\n")
                            .context("php_items! loaders")?;
                        loaders[strict].extend(top_level(first, "namespace "));
                        second
                    }
                };
                functions[strict].extend(top_level(functions_text, "function "));
            }
            _ => {
                let parts = arguments(body)?;
                let first = if kind == "scalar" { 2 } else { 1 };
                let (text, rest) = literal(parts.get(first).context("php! code")?)?;
                let raw = rest.trim_start().starts_with(';');
                let mut key = text.to_string();
                let mut names = Vec::new();
                if !raw {
                    for part in &parts[first + 1..] {
                        let name = identifier(part.trim_start());
                        ensure!(!name.is_empty(), "Expected an argument name in {part}");
                        key.push('\0');
                        key.push_str(name);
                        names.push(name);
                    }
                }
                let id = php_id(scope, strict == 1, &key);
                let snippet = resolve(text, &names);
                if let Some(old) = php.arms[strict].insert(id, snippet.clone()) {
                    ensure!(old == snippet, "Two steps share the id {id}");
                }
            }
        }
        // Arguments can hold further steps, so continue inside the macro.
        at = open + 1;
    }
    Ok(())
}

/// `$name` is the argument of that name, and `$this` is the test case. PHP does not read
/// variables in a single-quoted string, a nowdoc or a comment.
fn resolve(text: &str, names: &[&str]) -> String {
    let own = text.starts_with("/* own $this */");
    let mut out = String::with_capacity(text.len() + 16);
    let mut quoted = false; // Inside "...", where an apostrophe is text.
    let mut heredoc = 0; // The end of the heredoc that started last.
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let first = rest.chars().next().unwrap();
        if !quoted && at >= heredoc && rest.starts_with("<<<") && !rest.starts_with("<<<'") {
            heredoc = at + document(rest, 3 + usize::from(rest.starts_with("<<<\"")));
        }
        let inside = quoted || at < heredoc;
        let plain = if inside { None } else { php_literal(rest) };
        let length = match first {
            _ if plain.is_some() => plain.unwrap(),
            '\\' if inside => 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
            '$' => {
                let word = identifier(&rest[1..]);
                match names.iter().position(|name| *name == word) {
                    Some(i) => write!(out, "$args[{i}]").unwrap(),
                    None if word == "this" && !own => out.push_str("context()"),
                    None => out.push_str(&rest[..1 + word.len()]),
                }
                at += 1 + word.len();
                continue;
            }
            _ => {
                quoted ^= first == '"' && at >= heredoc;
                first.len_utf8()
            }
        };
        out.push_str(&rest[..length]);
        at += length;
    }
    out
}

/// The length of any PHP string or comment that starts here: php_literal's, a double-quoted
/// string with its escapes, or a heredoc up to its closing label.
pub(crate) fn skip_php_literal(rest: &str) -> Option<usize> {
    if let Some(length) = php_literal(rest) {
        return Some(length);
    }
    if rest.starts_with('"') {
        return Some(quoted_end(rest));
    }
    rest.starts_with("<<<")
        .then(|| document(rest, 3 + usize::from(rest.starts_with("<<<\""))))
}

/// The length of the PHP string that starts here, up to the quote like its first one that no
/// backslash escapes.
fn quoted_end(rest: &str) -> usize {
    let bytes = rest.as_bytes();
    let mut at = 1;
    while at < bytes.len() && bytes[at] != bytes[0] {
        at += if bytes[at] == b'\\' { 2 } else { 1 };
    }
    (at + 1).min(rest.len())
}

/// The length of the single-quoted string, nowdoc or comment that starts here.
pub(crate) fn php_literal(rest: &str) -> Option<usize> {
    if rest.starts_with('\'') {
        return Some(quoted_end(rest));
    }
    if let Some(body) = rest.strip_prefix("/*") {
        return Some(body.find("*/").map_or(rest.len(), |i| i + 4));
    }
    if rest.starts_with("//") || rest.starts_with('#') && !rest.starts_with("#[") {
        return Some(rest.find('\n').unwrap_or(rest.len()));
    }
    rest.starts_with("<<<'").then(|| document(rest, 4))
}

/// Whether the suite has `rust_data`: only then a helper gives its rows to a step.
pub(crate) static RUST_DATA: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Hands the rows that a helper function of the tests makes to the step that makes those of the cases, which
/// `rust_data` answers in Rust: `User::factory()->create(['email' => $email])` gives its code and its variables.
fn factory_steps(function: &str, strict: bool) -> String {
    const START: &str = "::factory(";
    let mut out = String::with_capacity(function.len() + 256);
    let mut copied = 0;
    let mut at = 0;
    while at < function.len() {
        let rest = &function[at..];
        if let Some(length) = skip_php_literal(rest) {
            at += length;
            continue;
        }
        if !rest.starts_with(START) {
            at += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let class = function[copied..at]
            .rfind(|c: char| !(is_name(c) || c == '\\'))
            .map_or(copied, |before| copied + before + 1);
        let made = function[class..]
            .starts_with('\\')
            .then(|| rows_end(&function[at..]))
            .flatten()
            .map(|length| (at + length, &function[class..at + length]))
            .and_then(|(end, step)| Some((end, step, step_of(step)?)));
        let Some((end, step, (code, variables))) = made else {
            at += START.len();
            continue;
        };
        out.push_str(&function[copied..class]);
        let code = code.replace('\\', "\\\\").replace('\'', "\\'");
        write!(
            out,
            "\\PestRustUnit\\rowsMade('{code}', [{}], {strict}, static fn () => {step})",
            variables.join(", ")
        )
        .unwrap();
        copied = end;
        at = end;
    }
    out.push_str(&function[copied..]);
    out
}

/// Where the chain that starts with `::factory(` makes its rows: after its first `->create(...)`.
fn rows_end(chain: &str) -> Option<usize> {
    let mut at = 2;
    loop {
        let method = identifier(&chain[at..]);
        at += method.len();
        if method.is_empty() || !chain[at..].starts_with('(') {
            return None;
        }
        let mut depth = 0;
        loop {
            let rest = &chain[at..];
            let next = rest.chars().next()?;
            at += skip_php_literal(rest).unwrap_or(next.len_utf8());
            match next {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                break;
            }
        }
        if matches!(method, "create" | "createOne" | "createMany") {
            return Some(at);
        }
        at += chain[at..].len() - chain[at..].trim_start().len();
        at += chain[at..].starts_with("->").then_some(2)?;
    }
}

/// The functions and methods, in lower case, that take their arguments by value: another one could change a
/// variable that it gets by reference. The same as BY_VALUE of migration/runner/rust-data.php.
const BY_VALUE: &[&str] = &[
    "create",
    "createone",
    "createmany",
    "for",
    "has",
    "hasattached",
    "state",
    "count",
    "recycle",
    "sequence",
    "factory",
    "make",
    "raw",
    "json_encode",
    "implode",
    "sprintf",
    "str",
    "strtolower",
    "strtoupper",
    "ucfirst",
    "trim",
    "substr",
    "round",
    "bcrypt",
    "now",
    "array",
    "in_array",
    "array_merge",
    "array_keys",
    "array_values",
    "array_map",
    "from",
    "tryfrom",
    "parse",
    "lower",
    "upper",
    "slug",
];

/// The code of a step with the mark of an argument for each variable, and the variables. None for what has
/// variables of its own, or can change one.
fn step_of(code: &str) -> Option<(String, Vec<String>)> {
    let mut step = String::with_capacity(code.len());
    let mut variables = Vec::new();
    let mut at = 0;
    // Whether the function of each open parenthesis can change a variable that it gets, and what is before one.
    let mut open = Vec::new();
    let mut called = Some("");
    while at < code.len() {
        let rest = &code[at..];
        if let Some(length) = skip_php_literal(rest) {
            let text = &rest[..length];
            called = None;
            if !text.starts_with('\'') && (!text.starts_with('"') || text.contains('$')) {
                return None;
            }
            step.push_str(text);
            at += length;
            continue;
        }
        let word = identifier(rest);
        if matches!(
            word,
            "fn" | "function"
                | "match"
                | "new"
                | "static"
                | "self"
                | "parent"
                | "yield"
                | "compact"
                | "isset"
                | "empty"
                | "func_get_args"
                | "func_get_arg"
                | "func_num_args"
                | "get_defined_vars"
        ) {
            return None;
        }
        if !word.is_empty() {
            step.push_str(word);
            at += word.len();
            called = Some(word);
            continue;
        }
        // A variable without a value is one too for `??`, and not for an argument.
        if ["++", "--", "??"].iter().any(|sign| rest.starts_with(sign)) {
            return None;
        }
        // What has a `=` or a `&` and is no assignment and no reference.
        let signs = ["===", "!==", "=>", "==", "!=", "<=", ">=", "&&"];
        if let Some(sign) = signs.iter().find(|sign| rest.starts_with(**sign)) {
            step.push_str(sign);
            at += sign.len();
            called = Some("");
            continue;
        }
        let next = rest.chars().next()?;
        match next {
            '$' => {
                let name = identifier(&rest[1..]);
                if name.is_empty() || name == "this" || open.last() == Some(&true) {
                    return None;
                }
                variables.push(format!("${name}"));
                step.push('\u{1}');
                at += 1 + name.len();
                called = None;
                continue;
            }
            '=' | '&' | '`' => return None,
            '(' => open.push(match called {
                // Parentheses alone are of the call around them.
                Some("") => open.last() == Some(&true),
                Some(name) => !BY_VALUE.contains(&name.to_ascii_lowercase().as_str()),
                None => true,
            }),
            '[' | '{' => open.push(false),
            ')' | ']' | '}' => {
                open.pop();
            }
            _ => {}
        }
        step.push(next);
        if !next.is_whitespace() {
            called = (!matches!(next, ')' | ']' | '}')).then_some("");
        }
        at += next.len_utf8();
    }
    Some((step, variables))
}

/// The length of the heredoc or nowdoc that starts here, up to its closing label.
fn document(rest: &str, label: usize) -> usize {
    let word = identifier(&rest[label..]);
    let mut lines = rest.match_indices('\n').map(|(i, _)| i + 1);
    lines
        .find(|i| rest[*i..].trim_start().starts_with(word))
        .unwrap_or(rest.len())
}

fn top_level(text: &str, keyword: &str) -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    for line in text.trim().split_inclusive('\n') {
        if line.starts_with(keyword) || items.is_empty() {
            items.push(String::new());
        }
        items.last_mut().unwrap().push_str(line);
    }
    items
        .into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

// Only the literal grammar emitted for Value arrays. Keep the original tokens
// for rustc to type and round. A variable, spread or call leaves the array alone.
struct Fixture<'a> {
    rest: &'a str,
    entries: usize,
}

impl<'a> Fixture<'a> {
    fn take(&mut self, prefix: &str) -> bool {
        if let Some(tail) = self.rest.trim_start().strip_prefix(prefix) {
            self.rest = tail;
            true
        } else {
            false
        }
    }

    fn scalar(&mut self, json: bool) -> Option<String> {
        self.rest = self.rest.trim_start();
        let s = self.rest;
        if s.starts_with(['"', 'r']) {
            let end = skip(s, 0).ok()??;
            self.rest = &s[end..];
            return Some(format!("__Fixture::Text({})", &s[..end]));
        }
        if self.take(if json { "null" } else { "Null" }) {
            return Some("__Fixture::Null".into());
        }
        if self.take("true") || self.take("false") {
            return Some(format!(
                "__Fixture::Bool({})",
                &s[..s.len() - self.rest.len()]
            ));
        }
        if !json && self.take("Text(vec![") {
            let (bytes, tail) = self.rest.split_once("])")?;
            if !bytes.split(',').all(|b| b.trim().parse::<u8>().is_ok()) {
                return None;
            }
            self.rest = tail;
            return Some(format!("__Fixture::Bytes(&[{bytes}])"));
        }
        let end = s.find(|c: char| !matches!(c, '0'..='9' | '.' | 'e' | 'E' | '+' | '-'))?;
        let n = &s[..end];
        if n.starts_with(['+', '.']) || n.starts_with("-.") || (json && n.starts_with('-')) {
            return None;
        }
        let kind = if n.parse::<i64>().is_ok() {
            "Int"
        } else if n.contains(['.', 'e', 'E']) && n.parse::<f64>().is_ok() {
            "Float"
        } else {
            return None;
        };
        self.rest = &s[end..];
        Some(format!("__Fixture::{kind}({n})"))
    }

    fn value(&mut self, json: bool, depth: usize) -> Option<String> {
        if depth > 64 {
            return None;
        }
        if (json && self.take("(")) || (!json && self.take("json!(")) {
            let inner = self.value(!json, depth + 1)?;
            return self.take(")").then_some(inner);
        }
        let (keyed, close) = if self.take(if json { "{" } else { "array![" }) {
            (true, if json { "}" } else { "]" })
        } else if self.take(if json { "[" } else { "list![" }) {
            (false, "]")
        } else {
            return self.scalar(json);
        };
        let mut out = String::from(if keyed {
            "__Fixture::Array(&["
        } else {
            "__Fixture::List(&["
        });
        while !self.take(close) {
            if keyed {
                // Keep exactly the key type chosen by the translator. In
                // particular, never parse a quoted numeric key as an integer.
                out.push('(');
                out += &self.scalar(json)?;
                if !self.take(if json { ":" } else { "=>" }) {
                    return None;
                }
                out.push(',');
            }
            out += &self.value(json, depth + 1)?;
            if keyed {
                out.push(')');
            }
            self.entries += 1;
            if !self.take(",") {
                if !self.take(close) {
                    return None;
                }
                break;
            }
            out.push(',');
        }
        out += "])";
        Some(out)
    }
}

fn fixture(code: &str, at: usize) -> Option<(usize, String)> {
    if code[..at].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | ':' | '#' | '.')) {
        return None;
    }
    let mut reader = Fixture {
        rest: &code[at..],
        entries: 0,
    };
    let mut text = reader.value(false, 0)?;
    // Even one entry saves the list iterator or a vec! expansion.
    if reader.entries == 0 {
        return None;
    }
    let end = code.len() - reader.rest.len();
    let lines = code[at..end].matches('\n').count() - text.matches('\n').count();
    text += ".value()";
    text.extend(std::iter::repeat_n('\n', lines));
    Some((end, text))
}

/// The test code as a batch compiles it. Each `?` becomes `.or_raise()`, which unwinds to the
/// case instead of returning: rustc checks a call in much less time than an early return.
/// A closure called in place whose result the code inspects (a PHP try, an exception
/// expectation) runs in `catching`, which turns the unwind back into that result.
/// Lines keep their numbers, which errors cite.
pub fn raising(code: &str) -> Result<String> {
    let bytes = code.as_bytes();
    // Where each parenthesis that opens a closure called in place closes.
    let mut closes = BTreeMap::new();
    let mut tries = Vec::new();
    let mut open = Vec::new();
    let mut at = 0;
    let mut fixtures = Vec::new();
    let lower = !code.contains("macro_rules!") && !code.contains("macro_rules !");
    // Do not change tokens consumed by other macros (e.g. stringify!).
    let mut opaque = None;
    while at < code.len() {
        if let Some(end) = skip(code, at)? {
            at = end;
            continue;
        }
        match bytes[at] {
            b'(' | b'[' | b'{' => {
                let before = code[..at].trim_end();
                if opaque.is_none()
                    && let Some(prefix) = before.strip_suffix('!')
                {
                    let name = prefix
                        .trim_end()
                        .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
                        .next()
                        .unwrap();
                    if !matches!(
                        name,
                        "php_array" | "php_list" | "args" | "create" | "list" | "array" | "json"
                    ) {
                        opaque = Some(open.len());
                    }
                }
                open.push(at);
            }
            b'l' | b'a' | b'j'
                if lower
                    && opaque.is_none()
                    && ["list![", "array![", "json!("]
                        .iter()
                        .any(|p| code[at..].starts_with(p)) =>
            {
                if let Some((end, text)) = fixture(code, at) {
                    fixtures.push((at, end - at, text));
                    at = end;
                    continue;
                }
            }
            b')' | b']' | b'}' => {
                let start = open.pop().context("Unbalanced brackets")?;
                if opaque == Some(open.len()) {
                    opaque = None;
                }
                ensure!(
                    matches!(
                        (bytes[start], bytes[at]),
                        (b'(', b')') | (b'[', b']') | (b'{', b'}')
                    ),
                    "Unbalanced brackets"
                );
                if bytes[at] == b')' {
                    closes.insert(start, at);
                }
            }
            // The try operator follows an expression.
            b'?' if at > 0
                && (bytes[at - 1] == b'_'
                    || bytes[at - 1].is_ascii_alphanumeric()
                    || matches!(bytes[at - 1], b')' | b']' | b'}')) =>
            {
                tries.push(at)
            }
            _ => {}
        }
        at += code[at..].chars().next().map_or(1, char::len_utf8);
    }
    ensure!(open.is_empty(), "Unbalanced brackets");
    // (position, bytes replaced, replacement)
    let mut edits: Vec<(usize, usize, &str)> =
        tries.into_iter().map(|at| (at, 1, ".or_raise()")).collect();
    for (&start, &end) in &closes {
        let inner = code[start + 1..end].trim_start();
        let inner = inner
            .strip_prefix("move")
            .filter(|rest| rest.starts_with(char::is_whitespace))
            .map_or(inner, str::trim_start);
        let Some(rest) = inner.strip_prefix("||") else {
            continue;
        };
        if !rest.trim_start().starts_with("->")
            || !code[end + 1..].starts_with("()")
            || code[end + 3..].starts_with('?')
        {
            continue;
        }
        edits.push((start, 1, "catching("));
        edits.push((end + 1, 2, ""));
    }
    edits.extend(
        fixtures
            .iter()
            .map(|(at, len, text)| (*at, *len, text.as_str())),
    );
    edits.sort_unstable_by_key(|edit| edit.0);
    let mut out = String::with_capacity(code.len() + edits.len() * 10);
    let mut from = 0;
    for (at, length, text) in edits {
        out.push_str(&code[from..at]);
        out.push_str(text);
        from = at + length;
    }
    out.push_str(&code[from..]);
    Ok(out)
}

/// A letter or a digit of a name of PHP, which takes any character that is not ASCII.
const fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii()
}

fn identifier(code: &str) -> &str {
    let end = code
        .char_indices()
        .find(|(i, c)| !is_name(*c) || *i == 0 && c.is_ascii_digit())
        .map_or(code.len(), |(i, _)| i);
    &code[..end]
}

/// The end of the string, character or comment that starts here.
fn skip(code: &str, at: usize) -> Result<Option<usize>> {
    let rest = &code[at..];
    let bytes = rest.as_bytes();
    if rest.starts_with("//") {
        return Ok(Some(at + rest.find('\n').unwrap_or(rest.len())));
    }
    if rest.starts_with("/*") {
        return Ok(Some(at + rest.find("*/").context("Unclosed comment")? + 2));
    }
    let word = |b: Option<u8>| b.is_some_and(|b| b == b'_' || b.is_ascii_alphanumeric());
    let previous = code[..at].bytes().last();
    // r"..." or br"...", not the end of a name.
    let raw = !word(previous) || (previous == Some(b'b') && !word(code[..at - 1].bytes().last()));
    if bytes[0] == b'r' && raw {
        let hashes = bytes[1..].iter().take_while(|b| **b == b'#').count();
        if bytes.get(1 + hashes) == Some(&b'"') {
            let close = format!("\"{}", "#".repeat(hashes));
            let start = 2 + hashes;
            return Ok(Some(
                at + start
                    + rest[start..].find(&close).context("Unclosed raw string")?
                    + close.len(),
            ));
        }
    }
    if bytes[0] == b'"' {
        let mut i = 1;
        while i < bytes.len() && bytes[i] != b'"' {
            i += if bytes[i] == b'\\' { 2 } else { 1 };
        }
        ensure!(i < bytes.len(), "Unclosed string");
        return Ok(Some(at + i + 1));
    }
    if bytes[0] == b'\'' {
        // A character literal; a lifetime has no closing quote right after one character.
        if bytes.get(1) == Some(&b'\\') {
            let close = 2 + rest[2..].chars().next().map_or(0, char::len_utf8);
            return Ok(Some(
                at + close + rest[close..].find('\'').context("Unclosed character")? + 1,
            ));
        }
        let length = rest[1..].chars().next().map_or(0, char::len_utf8);
        if bytes.get(1 + length) == Some(&b'\'') {
            return Ok(Some(at + length + 2));
        }
    }
    Ok(None)
}

/// The text of the PHP literal that starts here, and what follows it.
fn literal(code: &str) -> Result<(&str, &str)> {
    let code = code.trim_start();
    let end = skip(code, 0)?.context("Expected a string literal")?;
    let token = &code[..end];
    let text = if let Some(raw) = token.strip_prefix('r') {
        let hashes = raw.bytes().take_while(|b| *b == b'#').count();
        &raw[hashes + 1..raw.len() - hashes - 1]
    } else {
        let plain = token
            .strip_prefix('"')
            .and_then(|t| t.strip_suffix('"'))
            .context("Expected a string literal")?;
        ensure!(
            !plain.contains('\\'),
            "Write PHP with backslashes as a raw string: r#\"...\"#"
        );
        plain
    };
    Ok((text, &code[end..]))
}

/// The arguments of the macro whose body starts here.
fn arguments(code: &str) -> Result<Vec<&str>> {
    let (mut parts, mut from, mut depth, mut at) = (Vec::new(), 0, 0usize, 0);
    while at < code.len() {
        if let Some(end) = skip(code, at)? {
            at = end;
            continue;
        }
        let c = code[at..].chars().next().unwrap();
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => {
                if !code[from..at].trim().is_empty() {
                    parts.push(&code[from..at]);
                }
                return Ok(parts);
            }
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&code[from..at]);
                from = at + 1;
            }
            _ => {}
        }
        at += c.len_utf8();
    }
    bail!("Unclosed macro")
}

/// What a Rust file declares: its code without comments and without what its functions do. A body with an `impl` or a
/// macro of its own stays, as those hold outside it too.
pub fn declarations(code: &str) -> Result<String> {
    let is_word = |letter: char| letter == '_' || letter.is_alphanumeric();
    let mut out = String::new();
    // Where the body of the function that was named starts, in `out`, once it is open; and how deep the code is.
    let (mut named, mut body) = (false, None);
    let (mut depth, mut at) = (0usize, 0);
    while let Some(letter) = code[at..].chars().next() {
        if let Some(end) = skip(code, at)? {
            if !code[at..].starts_with("//") && !code[at..].starts_with("/*") {
                out.push_str(&code[at..end]);
            }
            at = end;
            continue;
        }
        if is_word(letter) {
            let word = &code[at..];
            let word = &word[..word.find(|c| !is_word(c)).unwrap_or(word.len())];
            at += word.len();
            out.push_str(word);
            // `fn(u8)` is a type.
            named |= body.is_none() && word == "fn" && code[at..].trim_start().starts_with(is_word);
            continue;
        }
        at += letter.len_utf8();
        out.push(letter);
        match letter {
            '{' if named && depth == 0 => {
                (named, body) = (false, Some(out.len()));
                depth = 1;
            }
            '(' | '[' | '{' if named || body.is_some() => depth += 1,
            ')' | ']' | '}' if named || body.is_some() => {
                depth = depth.checked_sub(1).context("Unbalanced code")?;
                if let Some(from) = body.filter(|_| depth == 0) {
                    let does = &out[from..];
                    if !does
                        .split(|c| !is_word(c))
                        .any(|word| ["impl", "macro_rules"].contains(&word))
                    {
                        out.truncate(from);
                        out.push('}');
                    }
                    body = None;
                }
            }
            ';' if depth == 0 => named = false,
            _ => {}
        }
    }
    ensure!(body.is_none(), "Unclosed function");
    Ok(out)
}

/// A `pub static` declaration and initializer of generated code.
pub struct Table<'a> {
    pub name: &'a str,
    pub kind: &'a str,
    pub value: &'a str,
    pub range: std::ops::Range<usize>,
}

/// The tables of generated code. One with a type of its own, or with functions, is not among them.
pub fn tables(code: &str) -> Result<Vec<Table<'_>>> {
    let mut found = statics(code)?;
    found.retain(|entry| {
        entry
            .kind
            .split(|c: char| "&[](), ".contains(c))
            .all(|word| ["", "str", "bool", "i64", "u64", "usize", "f64"].contains(&word))
    });
    Ok(found)
}

/// The public statics of a generated module, including ones whose values call for its Rust types.
pub fn statics(code: &str) -> Result<Vec<Table<'_>>> {
    const START: &str = "pub static ";
    let (mut found, mut at) = (Vec::new(), 0);
    while at < code.len() {
        if let Some(end) = skip(code, at)? {
            at = end;
            continue;
        }
        if !code[at..].starts_with(START) {
            at += code[at..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let head = &code[at + START.len()..];
        let (declared, _) = head.split_once(" = ").context("A static without a value")?;
        let (name, kind) = declared
            .split_once(": ")
            .context("A static without a type")?;
        let value = at + START.len() + declared.len() + " = ".len();
        let mut end = value;
        while !code[end..].starts_with(';') {
            let next = code[end..].chars().next().context("Unclosed static")?;
            end = skip(code, end)?.unwrap_or(end + next.len_utf8());
        }
        found.push(Table {
            name,
            kind,
            value: &code[value..end],
            range: at..end + 1,
        });
        at = end + 1;
    }
    Ok(found)
}

/// rustfmt does not know where the body of `php_class!` and `php_fn!` goes, nor formats a line that it
/// cannot make shorter. This gives each line the depth of its brackets.
pub fn indented(code: &str) -> Option<String> {
    let signed = signed(code);
    let code = signed.as_deref().unwrap_or(code);
    aligned(code).or(signed)
}

/// `rust_fn!((query) { ... })` from the block that rustfmt read, which has the signature in a comment.
fn signed(code: &str) -> Option<String> {
    let mut parts = code.split("rust_fn!({");
    let mut out = parts.next()?.to_owned();
    let mut found = false;
    for part in parts {
        out += "rust_fn!(";
        match part.trim_start().strip_prefix("//~ ") {
            Some(rest) => {
                let (signature, body) = rest.split_once('\n').unwrap_or((rest, ""));
                out += signature.trim_end();
                out += " {\n";
                out += body;
                found = true;
            }
            None => {
                out += "{";
                out += part;
            }
        }
    }
    found.then_some(out)
}

fn aligned(code: &str) -> Option<String> {
    let opens = |line: &str| {
        line.ends_with('{')
            && ["php_class!(", "php_fn!(", "rust_fn!("]
                .iter()
                .any(|name| line.contains(name))
    };
    if !code.lines().any(opens) {
        return None;
    }
    // For each line: whether a literal goes on in it, and the lines of the brackets that are open
    // before it and after it.
    let lines: Vec<&str> = code.lines().collect();
    let mut open: Vec<usize> = Vec::new();
    let mut state = vec![(false, Vec::new())];
    let (mut at, mut line) = (0, 0);
    while at < code.len() {
        if let Some(end) = skip(code, at).ok()? {
            for _ in 0..code[at..end].matches('\n').count() {
                line += 1;
                state.push((!code[at..].starts_with("//"), open.clone()));
            }
            at = end;
            continue;
        }
        let c = code[at..].chars().next()?;
        match c {
            '(' | '[' | '{' => open.push(line),
            ')' | ']' | '}' => {
                open.pop()?;
            }
            '\n' => {
                line += 1;
                state.push((false, open.clone()));
            }
            _ => {}
        }
        at += c.len_utf8();
    }
    let depth = |line: &str| line.len() - line.trim_start().len();
    let mut out: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
    for (first, text) in lines.iter().enumerate() {
        if !opens(text) {
            continue;
        }
        let inside = state[first + 1].1.len();
        let last = (first + 1..lines.len()).find(|line| {
            state
                .get(line + 1)
                .is_none_or(|(_, open)| open.len() < inside)
        })?;
        let start = depth(&out[first]);
        // rustfmt did it, or an outer one of these.
        if depth(&out[first + 1]) == start + 4
            && depth(&out[last]) == start
            && lines[last].trim_start().starts_with('}')
        {
            continue;
        }
        for line in first + 1..=last {
            let (literal, open) = &state[line];
            let text = lines[line].trim_start();
            if *literal || text.is_empty() {
                continue;
            }
            let closes = text.chars().take_while(|c| ")]}".contains(*c)).count();
            let mut open: Vec<usize> = open[..open.len() - closes]
                .iter()
                .copied()
                .filter(|line| *line >= first)
                .collect();
            open.dedup();
            let level = open.len() + usize::from(text.starts_with('.'));
            out[line] = format!("{}{text}", " ".repeat(start + 4 * level));
        }
    }
    Some(out.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn indexed_selection_matches_files_and_whole_folders() {
        let mut paths: Vec<_> = (0..20).map(|i| format!("tests/{i}Test.php")).collect();
        paths.extend(["tests/Feature".into(), "tests/Feature/One".into()]);
        for list in [&paths[..], &paths[..1], &[]] {
            let includes = super::selection(list);
            for file in [
                "tests/0Test.php",
                "tests/11Test.php",
                "tests/Feature/Two/Test.php",
                "tests/Features/One.php",
                "tests/Feature",
                "tests/1Test.php.bak",
                "tests",
            ] {
                assert_eq!(includes(file), super::selected(list, file), "{file}");
            }
        }
    }

    #[test]
    fn shared_helper_closures_keep_generated_locations() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for mode in 0..2 {
            let item = format!("function task{mode}_01234567() {{ return fn() => 1; }}");
            write_shared(root, mode, std::iter::once(&item))?;
        }
        let shared = read_shared(root)?;
        let mut functions = Default::default();
        add_shared("task0_01234567 task1_01234567", &shared, &mut functions);
        for (mode, file) in ["bindings.php", "strict.php"].iter().enumerate() {
            fs::write(
                root.join(file),
                bindings(mode, true, &[], &functions[mode], &BTreeSet::new())?,
            )?;
        }
        fs::write(
            root.join("adapter.php"),
            include_str!("../migration/unit/adapter.php"),
        )?;
        let status = std::process::Command::new("php")
            .current_dir(root)
            .args([
                "-r",
                r#"namespace PestRustUnit;
                $octaneStream = $reuseSession = true;
                require 'bindings.php';
                foreach ([task0_01234567(), task1_01234567()] as $task) {
                    if (!generatedClosure($task)) exit(1);
                }"#,
            ])
            .status()?;
        assert!(status.success());
        Ok(())
    }

    use super::*;

    #[test]
    fn a_class_has_the_depth_of_its_line() {
        let code = "fn a() {\n    let x = php_class!(() {\n    pub fn b(this) {\n        1\n    }\n}).now();\n    x\n}\n";
        let want = "fn a() {\n    let x = php_class!(() {\n        pub fn b(this) {\n            1\n        }\n    }).now();\n    x\n}\n";
        assert_eq!(super::indented(code).as_deref(), Some(want));
        assert_eq!(super::indented("fn a() {}\n"), None);
        let code = "    f(rust_fn!({\n        //~ (n) use (&total)\n        total += 1;\n    }));\n    g(rust_fn!({ //~ ()\n    }));\n  {\n  }\n";
        let want = "    f(rust_fn!((n) use (&total) {\n        total += 1;\n    }));\n    g(rust_fn!(() {\n    }));\n  {\n  }\n";
        assert_eq!(super::indented(code).as_deref(), Some(want));
    }

    #[test]
    fn a_title_that_continues_an_excluded_one_is_another_test() {
        let left_out = ["it loads".to_string()];
        assert!(excluded_case("it loads", &left_out));
        assert!(excluded_case("it loads with data set \"(1)\"", &left_out));
        assert!(!excluded_case("it loads with retries", &left_out));
    }

    // The names of the cases in the batches, and the Rust that runs them.
    fn generated(cases: &[(&str, &[&str])], excluded: &[(&str, &[&str])]) -> (Vec<String>, String) {
        let dir = tempfile::tempdir().unwrap();
        let tests = dir.path().join("tests");
        fs::create_dir(&tests).unwrap();
        for file in ["A", "B", "C"] {
            let code =
                "pub fn one() -> Result<()> { Ok(()) }\npub fn two() -> Result<()> { Ok(()) }\n";
            let flag = if file == "A" {
                "strict_types!();\n"
            } else {
                ""
            };
            fs::write(tests.join(format!("{file}.rs")), format!("{flag}{code}")).unwrap();
        }
        let row = json!({"cases": [["one", "it is one", "none"], ["two", "it is two", "none"]]});
        fs::write(
            tests.join("manifest.json"),
            json!({"tests/A.php": row, "tests/B.php": row, "tests/C.php": row}).to_string(),
        )
        .unwrap();
        let names =
            |names: &[&str]| -> Vec<String> { names.iter().map(|n| n.to_string()).collect() };
        let batches = generate(
            &tests,
            &dir.path().join("out"),
            &[],
            &cases
                .iter()
                .map(|(file, all)| (file.to_string(), names(all).into_iter().collect()))
                .collect(),
            &excluded
                .iter()
                .map(|(file, all)| (file.to_string(), names(all)))
                .collect(),
            &[],
            &[],
        )
        .unwrap();
        let (mut found, mut code) = (Vec::new(), String::new());
        for batch in batches {
            let report: Value =
                serde_json::from_slice(&fs::read(batch.join("report.json")).unwrap()).unwrap();
            for case in report["cases"].as_array().unwrap() {
                let file = &report["files"][case["file"].as_u64().unwrap() as usize]["path"];
                found.push(format!(
                    "{} {}",
                    file.as_str().unwrap(),
                    case["name"].as_str().unwrap()
                ));
            }
            code += &fs::read_to_string(batch.join("tests.rs")).unwrap();
        }
        found.sort();
        (found, code)
    }

    #[test]
    fn generates_only_the_chosen_cases_of_a_file() {
        let (cases, code) = generated(
            &[("tests/A.php", &["it is two"])],
            &[
                ("tests/B.php", &["it is one"]),
                ("tests/C.php", &["it is one", "it is two"]),
            ],
        );
        assert_eq!(cases, ["tests/A.php it is two", "tests/B.php it is two"]);
        assert!(code.contains(", true, f0::two),"));
        assert!(code.contains(", false, f1::two),"));
        // The binary runs what the report lists.
        assert_eq!(code.matches("::two),").count(), 2);
        assert_eq!(code.matches("::one),").count(), 0);
        assert_eq!(generated(&[], &[]).0.len(), 6);
    }

    #[test]
    fn the_rows_of_a_helper_are_a_step() {
        assert_eq!(
            factory_steps(
                "function a($b) {\n    $c = \\App\\C::factory()->for($b)->create(['d' => $b->id, 'e' => 'it\\'s'])->fresh();\n}",
                true
            ),
            "function a($b) {\n    $c = \\PestRustUnit\\rowsMade('\\\\App\\\\C::factory()->for(\u{1})->create([\\'d\\' => \u{1}->id, \\'e\\' => \\'it\\\\\\'s\\'])', [$b, $b], true, static fn () => \\App\\C::factory()->for($b)->create(['d' => $b->id, 'e' => 'it\\'s']))->fresh();\n}"
        );
        for alone in [
            "return \\App\\C::factory()->make();",
            "return \\App\\C::factory()->create(\"$a\");",
            "return \\App\\C::factory()->state(fn () => ['d' => $a])->create();",
            "return \\App\\C::factory()->create(['d' => $a = 1]);",
            "return $class::factory()->create();",
            "return '\\App\\C::factory()->create()';",
            "return \\App\\C::factory()->create(['d' => $a ?? 'one']);",
            "return \\App\\C::factory()->create(func_get_args()[0]);",
            "return \\App\\C::factory()->create(['d' => array_shift($a)]);",
            "return \\App\\C::factory()->create(['d' => array_shift($a['x'])]);",
            "return \\App\\C::factory()->create(['d' => array_shift(($a))]);",
            "return \\App\\C::factory()->create(['d' => Arr::pull($a, 'x')]);",
            "return \\App\\C::factory()->create(['d' => \\next_name($a)]);",
            "return \\App\\C::factory()->create(['d' => $f($a)]);",
        ] {
            assert_eq!(factory_steps(alone, true), alone);
        }
        for (code, step) in [
            (
                "\\App\\C::factory()->create(['d' => strtolower($a), 'e' => \\next_name([$b])])",
                "[$a, $b]",
            ),
            (
                "\\App\\C::factory()->create([$contraseña])",
                "[$contraseña]",
            ),
            (
                "\\App\\Année::factory()->create()",
                "App\\\\Année::factory()",
            ),
            (
                "\\App\\Équipe::factory()->create()",
                "App\\\\Équipe::factory()",
            ),
        ] {
            let made = factory_steps(code, true);
            assert!(made.starts_with("\\PestRustUnit\\rowsMade('"), "{made}");
            assert!(
                made.contains(step) && made.contains(&format!("fn () => {code})")),
                "{made}"
            );
        }
        assert!(
            factory_steps("return \\App\\C::factory()->state(fn () => ['d' => \\App\\D::factory()->create()])->create();", true)
                .contains("['d' => \\PestRustUnit\\rowsMade(")
        );
    }

    #[test]
    fn php_literals_keep_their_dollars() {
        let names = ["a"];
        assert_eq!(
            resolve("f('$this->x $a', $a, $this->y)", &names),
            "f('$this->x $a', $args[0], context()->y)"
        );
        assert_eq!(
            resolve(r#"f("it's $a", 'q\'$a', $a)"#, &names),
            r#"f("it's $args[0]", 'q\'$a', $args[0])"#
        );
        assert_eq!(
            resolve("f($año, $a)", &["a", "año"]),
            "f($args[1], $args[0])"
        );
        assert_eq!(
            resolve("f(/* it's $a */ $a) // $a", &names),
            "f(/* it's $a */ $args[0]) // $a"
        );
        assert_eq!(
            resolve("f(<<<'X'\n$a it's\nX, $a)", &names),
            "f(<<<'X'\n$a it's\nX, $args[0])"
        );
        assert_eq!(
            resolve("<<<X\nit's $a\nX", &names),
            "<<<X\nit's $args[0]\nX"
        );
    }

    #[test]
    fn collects_nested_steps_with_named_arguments() {
        let code = r##"
            // php!(app, "comment")
            let x = php!(app, "$user->update($data, $this->id, $user2)", user, data = array!["a" => php!(app, "now()")?])?;
            scalar_strict!(app, "count", r#"\count("$x")"#, x)?;
            php!(app, "implode('', $args)"; args)?;
        "##;
        let mut php = Php::default();
        collect(
            code,
            3,
            &mut php,
            &mut Default::default(),
            &mut Default::default(),
        )
        .unwrap();
        let found: BTreeSet<&str> = php.arms[0].values().map(String::as_str).collect();
        assert_eq!(
            found,
            BTreeSet::from([
                "$args[0]->update($args[1], context()->id, $user2)",
                "now()",
                "implode('', $args)"
            ])
        );
        assert_eq!(
            php.arms[1].values().collect::<Vec<_>>(),
            [r#"\count("$args[0]")"#]
        );
        assert!(php.arms[0].contains_key(&php_id(
            3,
            false,
            "$user->update($data, $this->id, $user2)\0user\0data"
        )));
    }

    #[test]
    fn only_constant_value_trees_are_lowered() -> Result<()> {
        for code in [
            r#"list![read(), 2]"#,
            r#"array![key => "x"]"#,
            r#"json!({ "x": variable })"#,
            r#"json!({ "x": (f()) })"#,
            r#"list![f64::INFINITY, -0.0]"#,
            r#"list![Text(vec![byte])]"#,
            r#"other_list![1, 2]"#,
            r#"other::list![1, 2]"#,
            r#"stringify!(list![1, 2])"#,
            r##"r#"list![1, 2]"# // list![3, 4]"##,
        ] {
            assert_eq!(raising(code)?, code);
        }
        let source = "let x = list![\n  1,\n  2,\n];\nf()?;";
        let lowered = raising(source)?;
        assert!(lowered.contains("__Fixture::List"));
        assert_eq!(source.lines().count(), lowered.lines().count());
        assert!(lowered.ends_with("f().or_raise();"));
        Ok(())
    }

    #[test]
    fn constant_trees_round_trip_through_rustc() -> Result<()> {
        // Use the ordinary macros as the oracle, including PHP keys already
        // normalized by the translator. Debug also distinguishes signed zeros.
        let mut seed = 42u32;
        let mut pick = |items: &[&str]| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            items[seed as usize % items.len()].to_owned()
        };
        let mut program = String::from(
            r#"
            #![allow(unused)]
            include!("runtime.rs");
            include!("testing.rs");
            fn same(a: Value, b: Value) {
                assert_eq!(a,b);
                assert_eq!(format!("{a:?}"), format!("{b:?}"));
            }
            fn main() {
        "#,
        );
        let mut check = |source: &str| -> Result<()> {
            let lowered = raising(source)?;
            assert!(lowered.contains("__Fixture::"), "{source}");
            writeln!(program, "same({source}, {lowered});")?;
            Ok(())
        };
        check(r#"json!({"entries": [true, false, null, {}, []], "nested": (list![1.0, -0.0])})"#)?;
        check(r#"array![1 => 1, "01" => 2, 1 => 3, "1" => 4, "bytes" => Text(vec![0,255,128])]"#)?;
        for _ in 0..48 {
            let mut items = Vec::new();
            for _ in 0..6 {
                let key = pick(&["1", "0", "-1", r#""01""#, r#""x""#]);
                let value = pick(&[
                    "true",
                    "false",
                    "Null",
                    "1.0",
                    "1",
                    "-0.0",
                    "5e-324",
                    "1.0000000000000002",
                    "Text(vec![255])",
                    r#""a\nb""#,
                    r#"list!["x", 1]"#,
                    "array![2 => false]",
                    "list![]",
                ]);
                items.push(format!("{key} => {value}"));
            }
            check(&format!("array![{}]", items.join(",")))?;
        }
        program.push('}');
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for file in ["runtime.rs", "testing.rs"] {
            fs::copy(Path::new("migration/unit").join(file), root.join(file))?;
        }
        fs::write(root.join("trees.rs"), program)?;
        let binary = root.join("trees");
        assert!(
            std::process::Command::new("rustc")
                .current_dir(root)
                .args(["--edition=2021", "trees.rs", "-o"])
                .arg(&binary)
                .status()?
                .success()
        );
        assert!(std::process::Command::new(binary).status()?.success());
        Ok(())
    }

    #[test]
    fn raises_step_errors_and_catches_inspected_closures() {
        let code = r##"// a?
let x = php!(app, "$a?->b ?? 'c?'", a = list![y.get(&Int(0))?])?;
assert!(x.check("toBe", &text("?"))?, "got {:?}", br"?");
let t = (|| -> Result<Value> { Ok(f()?) })()?;
let attempt = (|| -> Result<()> { php!(app, "x")?; Ok(()) })();
check_exception((move || -> Result<()> { g('?')?; Ok(()) })(), text("E"), None)?;
'outer: loop { break 'outer; }
"##;
        assert_eq!(
            raising(code).unwrap(),
            r##"// a?
let x = php!(app, "$a?->b ?? 'c?'", a = list![y.get(&Int(0)).or_raise()]).or_raise();
assert!(x.check("toBe", &text("?")).or_raise(), "got {:?}", br"?");
let t = (|| -> Result<Value> { Ok(f().or_raise()) })().or_raise();
let attempt = catching(|| -> Result<()> { php!(app, "x").or_raise(); Ok(()) });
check_exception(catching(move || -> Result<()> { g('?').or_raise(); Ok(()) }), text("E"), None).or_raise();
'outer: loop { break 'outer; }
"##
        );
    }

    #[test]
    fn tables_are_the_statics_of_plain_data() {
        let code = "// pub static A: &str = \"\";\npub static NAMES: &[(&str, bool)] = &[(\"it's; \\\"b\\\"\", true)];\npub static RUN: fn() = go;\npub static RAW: &str = r#\"a\"; b\"#;\npub const C: u8 = 1;\n";
        let found = tables(code).unwrap();
        let read: Vec<_> = found
            .iter()
            .map(|table| (table.name, table.kind, table.value))
            .collect();
        assert_eq!(
            read,
            [
                ("NAMES", "&[(&str, bool)]", "&[(\"it's; \\\"b\\\"\", true)]"),
                ("RAW", "&str", "r#\"a\"; b\"#"),
            ]
        );
        assert!(
            code[found[0].range.clone()].starts_with("pub static NAMES")
                && code[found[1].range.clone()].ends_with("b\"#;")
        );
        assert!(tables("pub static A: &str = \"\"").is_err());
    }

    #[test]
    fn declarations_are_what_is_outside_the_functions() {
        let of = |code: &str| super::declarations(code).unwrap();
        let code = "/// A.\n#[model(table = \"fn a() {\")]\npub struct A<'a> { pub call: fn(u8) -> [u8; 2], b: &'a str }\nimpl A {\n    pub const fn b<T, U>(&self, c: [u8; { 1 }]) -> u8 where T: Into<U> { if x { '}' } else { \"{\" } } // c\n    fn d();\n    const E: u8 = 1;\n}\n";
        let want = "\n#[model(table = \"fn a() {\")]\npub struct A<'a> { pub call: fn(u8) -> [u8; 2], b: &'a str }\nimpl A {\n    pub const fn b<T, U>(&self, c: [u8; { 1 }]) -> u8 where T: Into<U> {} \n    fn d();\n    const E: u8 = 1;\n}\n";
        assert_eq!(of(code), want);
        assert_eq!(of("fn a() { fn b() { 1 } 2 }"), "fn a() {}");
        // This one holds outside its function.
        let code = "fn a() { impl B for C { fn d() {} } }";
        assert_eq!(of(code), code);
        assert!(super::declarations("fn a() {").is_err());
        // What is no Rust may have a character of several bytes there.
        assert!(super::declarations("'\\\u{fffd}").is_err());
        // A picture of the application, read as text, and one that ends there.
        assert!(super::declarations("\u{1}'\\\u{fffd}\u{2}").is_err());
        assert!(super::declarations("'\\").is_err());
    }
}
