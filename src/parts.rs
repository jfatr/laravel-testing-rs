//! A browser suite of one file has hundreds of tests, which rustc compiles on one thread. `--suite`
//! puts itself in front of rustc for that file: it compiles the runtime once and the tests as some
//! libraries, at the same time, and then the program that calls them. The file stays as it is, and
//! without this it compiles whole, as with `cargo test`.
use crate::process::Start;
use crate::suite::{digest, hex, publish, reuse};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, io::Write};

/// The suites whose file is compiled in parts, with commas.
const SUITE: &str = "LARAVEL_TESTING_PARTS";
/// How many compilers run at once: each one takes about half a gigabyte.
const JOBS: &str = "LARAVEL_TESTING_JOBS";
/// The bytes of tests of a part: less has more to repeat, more waits for the longest one.
const PART: usize = 400_000;
const MOST: usize = 64;

/// Make `cargo` compile the file of `suite` in parts, when it is large enough.
pub fn cargo(command: &mut Command, suite: &str) -> Result<()> {
    let source = fs::read_to_string(format!("tests/{suite}.rs")).unwrap_or_default();
    if !has_wrapper() && cut(&source).is_some_and(|pieces| pieces.size() >= 2 * PART) {
        command
            .env("RUSTC_WORKSPACE_WRAPPER", env::current_exe()?)
            .env(SUITE, suite);
    }
    Ok(())
}

/// Whether the project has a wrapper of its own, which this one would replace.
fn has_wrapper() -> bool {
    let named = |name| env::var_os(name).is_some();
    let here = env::current_dir().unwrap_or_default();
    let home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".cargo")));
    named("RUSTC_WORKSPACE_WRAPPER")
        || named("CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER")
        || here
            .ancestors()
            .map(|folder| folder.join(".cargo"))
            .chain(home)
            .flat_map(|folder| [folder.join("config.toml"), folder.join("config")])
            .any(|file| {
                fs::read_to_string(file).is_ok_and(|text| text.contains("rustc-workspace-wrapper"))
            })
}

/// The exit code when cargo called this program as the wrapper of rustc.
pub fn rustc_wrapper(args: &[String]) -> Option<i32> {
    let suites = env::var(SUITE).ok()?;
    let (rustc, args) = args.split_first()?;
    let suite = value(args, "--crate-name").unwrap_or_default();
    if suites.split(',').any(|name| name == suite) && args.iter().any(|arg| arg == "--test") {
        match Program::of(rustc, args).and_then(|program| program.map_or(Ok(false), |p| p.build()))
        {
            Ok(true) => return Some(0),
            Ok(false) => {}
            // The whole file has the errors in their lines.
            Err(error) => eprintln!("{suite} compiles as one program: {error:#}"),
        }
    }
    let status = Command::new(rustc).args(args).finish();
    Some(status.ok().and_then(|status| status.code()).unwrap_or(1))
}

fn value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let at = args.iter().position(|arg| arg == name)?;
    args.get(at + 1).map(String::as_str)
}

/// The file of a suite, cut where the translator starts each part of it.
#[derive(Debug, PartialEq)]
struct Pieces {
    /// What the file starts with: the tests, each with a call to its case.
    head: String,
    runtimes: Vec<(String, String)>,
    cases: Vec<Cases>,
}

impl Pieces {
    fn size(&self) -> usize {
        self.cases.iter().map(|one| one.code.len()).sum()
    }
}

/// The cases of one test file.
#[derive(Debug, PartialEq)]
struct Cases {
    file: String,
    runtime: String,
    code: String,
}

const RUNTIME: &str = "\nmod pest_runtime_";
const CASES: &str = "\npub(crate) mod pest_cases_";
const OUTER: &str = "#[allow(unused_imports)]\nuse super::*;\n";

/// Where a file of the head takes its cases from: `use super::RUNTIME::CASES as NAME;`.
struct Use<'a> {
    file: &'a str,
    runtime: &'a str,
    module: &'a str,
    /// Its path, in the head.
    path: Range<usize>,
}

fn uses(head: &str) -> impl Iterator<Item = Use<'_>> {
    let (mut file, mut at) = (None, 0);
    head.split_inclusive('\n').filter_map(move |line| {
        let start = at + "use ".len();
        at += line.len();
        if line.starts_with("mod file_") {
            file = line["mod ".len()..].strip_suffix(" {\n");
        }
        let (path, _) = line.strip_prefix("use ")?.split_once(" as ")?;
        let (runtime, module) = path.strip_prefix("super::")?.split_once("::")?;
        Some(Use {
            file: file?,
            runtime,
            module,
            path: start..start + path.len(),
        })
    })
}

/// The head with its cases in other crates: the name of the one of each file and runtime.
fn headed<'a>(head: &'a str, mut parts: BTreeMap<(&'a str, &'a str), &str>) -> Result<String> {
    let mut text = String::with_capacity(head.len());
    let mut copied = 0;
    for one in uses(head) {
        if let Some(part) = parts.remove(&(one.file, one.runtime)) {
            text.push_str(&head[copied..one.path.start]);
            text.push_str(&format!("::{part}::{}", one.file));
            copied = one.path.end;
        }
    }
    ensure!(parts.is_empty(), "the cases of a file");
    text.push_str(&head[copied..]);
    Ok(text)
}

fn cut(source: &str) -> Option<Pieces> {
    let mut starts: Vec<usize> = source
        .match_indices(RUNTIME)
        .map(|(at, _)| at + 1)
        .collect();
    let head = source[..*starts.first()?].to_owned();
    let mut files = BTreeMap::new();
    for one in uses(&head) {
        files.entry((one.runtime, one.module)).or_insert(one.file);
    }
    starts.push(source.len());
    let (mut runtimes, mut cases) = (Vec::new(), Vec::new());
    for ends in starts.windows(2) {
        let block = source[ends[0]..ends[1]].trim_end();
        let (name, body) = block.strip_prefix("mod ")?.split_once(" {\n")?;
        let body = body.strip_suffix("\n}")?;
        let first = body.find(CASES)? + 1;
        runtimes.push((
            name.to_owned(),
            body[..first].strip_suffix(OUTER)?.to_owned(),
        ));
        let mut starts: Vec<usize> = body.match_indices(CASES).map(|(at, _)| at + 1).collect();
        starts.push(body.len());
        for ends in starts.windows(2) {
            let block = body[ends[0]..ends[1]].trim_end();
            let (module, code) = block.strip_prefix("pub(crate) mod ")?.split_once(" {\n")?;
            let code = code.strip_suffix("\n}")?.strip_prefix(OUTER)?;
            cases.push(Cases {
                // The test file that uses it.
                file: (*files.get(&(name, module))?).to_owned(),
                runtime: name.to_owned(),
                code: code.to_owned(),
            });
        }
    }
    Some(Pieces {
        head,
        runtimes,
        cases,
    })
}

/// Each line of the code, with how many brackets are open where it starts: none for one that
/// starts inside a text or a comment.
fn lines(code: &str) -> Vec<(Option<usize>, &str)> {
    let bytes = code.as_bytes();
    let (mut lines, mut start, mut opened) = (Vec::new(), 0, Some(0));
    let (mut at, mut depth) = (0, 0_usize);
    while at < bytes.len() {
        let rest = &bytes[at..];
        let in_word = at > 0 && (bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
        let hashes = rest[1..].iter().take_while(|b| **b == b'#').count();
        let raw = rest[0] == b'r'
            && rest.get(1 + hashes) == Some(&b'"')
            && (!in_word
                || matches!(bytes[at - 1], b'b' | b'c')
                    && !(at > 1
                        && (bytes[at - 2].is_ascii_alphanumeric() || bytes[at - 2] == b'_')));
        // The bytes that are not code from here.
        let skipped = if rest.starts_with(b"//") {
            rest.iter().take_while(|b| **b != b'\n').count()
        } else if rest.starts_with(b"/*") {
            let (mut end, mut open) = (2, 1);
            while open > 0 && end < rest.len() {
                match &rest[end..] {
                    [b'/', b'*', ..] => (open, end) = (open + 1, end + 2),
                    [b'*', b'/', ..] => (open, end) = (open - 1, end + 2),
                    _ => end += 1,
                }
            }
            end
        } else if raw {
            let close = format!("\"{}", "#".repeat(hashes));
            let from = hashes + 2;
            rest[from..]
                .windows(close.len())
                .position(|end| end == close.as_bytes())
                .map_or(rest.len(), |end| from + end + close.len())
        } else if rest[0] == b'"' {
            let mut end = 1;
            while end < rest.len() && rest[end] != b'"' {
                end += if rest[end] == b'\\' { 2 } else { 1 };
            }
            end + 1
        } else if rest.starts_with(b"'\\") {
            3 + rest[3.min(rest.len())..]
                .iter()
                .take_while(|b| **b != b'\'')
                .count()
                + 1
        } else if rest[0] == b'\'' {
            // A character, or the name of a lifetime.
            let one = code[at + 1..].chars().next().map_or(0, char::len_utf8);
            if rest.get(1 + one) == Some(&b'\'') {
                one + 2
            } else {
                1
            }
        } else {
            0
        };
        if skipped > 0 {
            let end = (at + skipped).min(bytes.len());
            for line in at..end {
                if bytes[line] == b'\n' {
                    lines.push((opened, &code[start..line]));
                    (start, opened) = (line + 1, None);
                }
            }
            at = end;
            continue;
        }
        match rest[0] {
            b'{' | b'(' | b'[' => depth += 1,
            b'}' | b')' | b']' => depth = depth.saturating_sub(1),
            b'\n' => {
                lines.push((opened, &code[start..at]));
                (start, opened) = (at + 1, Some(depth));
            }
            _ => {}
        }
        at += 1;
    }
    if start < code.len() {
        lines.push((opened, &code[start..]));
    }
    lines
}

/// The runtime as a library: what its cases reached from inside is public.
fn public(runtime: &str) -> String {
    #[derive(PartialEq)]
    enum Inside {
        Struct,
        Impl,
        // The items of a trait have its visibility.
        Other,
    }
    const ITEMS: [&str; 10] = [
        "async fn ",
        "fn ",
        "struct ",
        "enum ",
        "const ",
        "static ",
        "type ",
        "trait ",
        "mod ",
        "use ",
    ];
    let mut code = String::with_capacity(runtime.len() + 20_000);
    let mut inside = Inside::Other;
    // How many modules are open: their items are written as those of the runtime.
    let mut modules = 0;
    for (depth, whole) in lines(runtime) {
        let line = whole.trim_start();
        let space = &whole[..whole.len() - line.len()];
        let starts = |words: &[&str]| words.iter().any(|word| line.starts_with(word));
        let near = line
            .strip_prefix("pub(super) ")
            .or(line.strip_prefix("pub(crate) "));
        let mut written = whole.to_owned();
        if depth == Some(modules) {
            // The library has its own.
            if modules == 0 && starts(&["#!["]) {
                continue;
            }
            if !line.is_empty() && !line.starts_with(['}', ')', '{']) && !starts(&["where"]) {
                inside = if near
                    .unwrap_or(line)
                    .trim_start_matches("pub ")
                    .starts_with("struct ")
                {
                    Inside::Struct
                } else if starts(&["impl"]) && !line.contains(" for ") {
                    Inside::Impl
                } else {
                    Inside::Other
                };
            }
            if starts(&ITEMS) {
                written = format!("{space}pub {line}");
            } else if starts(&["macro_rules! "]) {
                written = format!("#[macro_export]\n{whole}");
            } else if let Some(rest) = near {
                written = format!("{space}pub {rest}");
            }
            if near
                .unwrap_or(line)
                .trim_start_matches("pub ")
                .starts_with("mod ")
                && line.ends_with('{')
            {
                modules += 1;
            } else if modules > 0 && line.starts_with('}') {
                modules -= 1;
            }
            // struct CaseDirectory(std::path::PathBuf);
            if inside == Inside::Struct
                && let Some(at) = written.find('(')
                && !written[at + 1..].starts_with("pub")
            {
                written.insert_str(at + 1, "pub ");
            }
        } else if depth == Some(modules + 1) && inside != Inside::Other {
            let field = line.split_once(": ").is_some_and(|(name, _)| {
                !name.is_empty()
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b"_0123456789".contains(&b))
            });
            if let Some(rest) = near {
                written = format!("{space}pub {rest}");
            } else if inside == Inside::Impl && starts(&["async fn ", "fn ", "const "])
                || inside == Inside::Struct && field
            {
                written = format!("{space}pub {line}");
            }
        }
        code.push_str(&written);
        code.push('\n');
    }
    code
}

/// The cases as the module of a library: their functions had the visibility of the program.
fn called(cases: &str) -> String {
    let mut code = String::with_capacity(cases.len() + 1000);
    for (depth, line) in lines(cases) {
        match line.strip_prefix("pub(crate) ") {
            Some(rest) if depth == Some(0) => code.push_str(&format!("pub {rest}")),
            _ => code.push_str(line),
        }
        code.push('\n');
    }
    code
}

/// What the compiler read for a library, from the list that it writes: the files and the variables.
fn inputs(list: &str) -> (Vec<String>, Vec<String>) {
    let files = list
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.strip_suffix(':'))
        .map(|file| file.replace("\\ ", " "))
        .collect();
    let variables = list
        .lines()
        .filter_map(|line| line.strip_prefix("# env-dep:"))
        .map(|one| one.split('=').next().unwrap_or(one).to_owned())
        .collect();
    (files, variables)
}

/// Each test file goes to the part that its name says, so a change of one leaves the other parts
/// as they were.
fn part_of(file: &str, parts: usize) -> usize {
    let sum = Sha256::digest(file.as_bytes());
    usize::from(sum[0]) % parts
}

struct Program<'a> {
    rustc: &'a str,
    args: &'a [String],
    source: PathBuf,
    pieces: Pieces,
    home: PathBuf,
    name: String,
}

/// A library to compile.
struct Library {
    name: String,
    code: String,
    externs: Vec<String>,
}

impl<'a> Program<'a> {
    fn of(rustc: &'a str, args: &'a [String]) -> Result<Option<Self>> {
        let Some(source) = args
            .iter()
            .find(|arg| arg.ends_with(".rs"))
            .map(PathBuf::from)
        else {
            return Ok(None);
        };
        let Some(pieces) = cut(&fs::read_to_string(&source)?) else {
            return Ok(None);
        };
        if pieces.size() < 2 * PART {
            return Ok(None);
        }
        let out = PathBuf::from(value(args, "--out-dir").context("--out-dir")?);
        let extra = args
            .iter()
            .find_map(|arg| arg.strip_prefix("extra-filename="))
            .unwrap_or_default();
        let name = format!(
            "{}{extra}",
            value(args, "--crate-name").context("--crate-name")?
        );
        let home = out.join(format!("{name}.parts"));
        Ok(Some(Self {
            rustc,
            args,
            source,
            pieces,
            home,
            name,
        }))
    }

    fn sources(&self) -> PathBuf {
        self.home.join("source")
    }

    /// The arguments that a library takes from those of the program.
    fn shared(&self) -> Vec<String> {
        let mut shared = Vec::new();
        let mut args = self.args.iter().peekable();
        while let Some(arg) = args.next() {
            let next = args.peek().map(|next| next.as_str()).unwrap_or_default();
            // Its cache has what an incremental compilation would keep, and the panics have
            // their line without the debug information.
            let is_own = matches!(arg.as_str(), "--crate-name" | "--out-dir")
                || arg == "-C"
                    && [
                        "metadata=",
                        "extra-filename=",
                        "incremental=",
                        "debuginfo=",
                        "strip=",
                    ]
                    .iter()
                    .any(|name| next.starts_with(name));
            if is_own {
                args.next();
            } else if arg != "--test" && !arg.starts_with("--emit") && Path::new(arg) != self.source
            {
                shared.push(arg.clone());
            }
        }
        // Cargo gives the folder of what a dependency depends on, and only the file of the
        // dependency. A part reaches them through the runtime.
        let folders: BTreeSet<_> = self
            .args
            .windows(2)
            .filter(|pair| pair[0] == "--extern")
            .filter_map(|pair| Path::new(pair[1].split_once('=')?.1).parent())
            .collect();
        for folder in folders {
            shared.push(format!("-Ldependency={}", folder.display()));
        }
        shared.push("-Cstrip=symbols".into());
        shared
    }

    fn build(&self) -> Result<bool> {
        let cache = self.home.join("cache");
        fs::create_dir_all(&cache)?;
        // Cargo has one build at a time in a folder: these are of one that was killed.
        for entry in fs::read_dir(&self.home)?.flatten() {
            if entry.file_name().to_string_lossy().starts_with("work-") {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        // They stay, for the lines that a panic names.
        let _ = fs::remove_dir_all(self.sources());
        fs::create_dir(self.sources())?;
        let work = tempfile::Builder::new()
            .prefix("work-")
            .tempdir_in(&self.home)?;
        let work = work.path();
        let shared = self.shared();
        let base = self.base(&shared)?;
        let pieces = &self.pieces;
        let count = (pieces.size() / PART).next_power_of_two().min(MOST);
        let runtimes: Vec<Library> = pieces
            .runtimes
            .iter()
            .map(|(name, code)| Library {
                name: name.clone(),
                code: format!(
                    "#![forbid(unsafe_code)]\n#![allow(warnings)]\npub use laravel_testing::{{TestApp, laravel_test}};\n{}",
                    public(code)
                ),
                externs: Vec::new(),
            })
            .collect();
        let mut parts: BTreeMap<usize, Library> = BTreeMap::new();
        let mut places = Vec::new();
        for one in &pieces.cases {
            let number = part_of(&one.file, count);
            let part = parts.entry(number).or_insert_with(|| Library {
                name: format!("pest_part_{number}"),
                code: "#![forbid(unsafe_code)]\n#![allow(warnings)]\n".into(),
                externs: Vec::new(),
            });
            let code = called(&one.code);
            part.code.push_str(&format!(
                "pub mod {} {{\n#[allow(unused_imports)]\nuse ::{}::*;\n{code}}}\n",
                one.file, one.runtime
            ));
            if !part.externs.contains(&one.runtime) {
                part.externs.push(one.runtime.clone());
            }
            places.push(((one.file.as_str(), one.runtime.as_str()), part.name.clone()));
        }
        let places = places.iter().map(|(place, part)| (*place, part.as_str()));
        let head = headed(&pieces.head, places.collect())?;
        let mut parts: Vec<Library> = parts.into_values().collect();
        parts.sort_by_key(|part| std::cmp::Reverse(part.code.len()));

        let keys = Mutex::new(BTreeSet::new());
        let compile = |libraries: &[Library]| -> Result<()> {
            let next = AtomicUsize::new(0);
            let jobs = jobs().min(libraries.len());
            std::thread::scope(|scope| {
                let workers: Vec<_> = (0..jobs)
                    .map(|_| {
                        scope.spawn(|| -> Result<()> {
                            while let Some(one) =
                                libraries.get(next.fetch_add(1, Ordering::Relaxed))
                            {
                                let done = self.library(one, work, &cache, &shared, &base);
                                if done.is_err() {
                                    next.store(libraries.len(), Ordering::Relaxed);
                                }
                                keys.lock().unwrap().extend(done?);
                            }
                            Ok(())
                        })
                    })
                    .collect();
                workers.into_iter().try_for_each(|worker| {
                    worker.join().unwrap_or_else(|_| bail!("a thread panicked"))
                })
            })
        };
        compile(&runtimes)?;
        compile(&parts)?;
        self.program(&head, &runtimes, &parts, work)?;
        // Only what this program is made of.
        let keys = keys.into_inner().unwrap();
        for entry in fs::read_dir(&cache)?.flatten() {
            if !keys.contains(entry.file_name().to_string_lossy().as_ref()) {
                let path = entry.path();
                let _ = fs::remove_dir_all(&path).or_else(|_| fs::remove_file(&path));
            }
        }
        Ok(true)
    }

    /// What every library depends on: the compiler, its arguments and the libraries it reads.
    fn base(&self, shared: &[String]) -> Result<Vec<u8>> {
        let version = Command::new(self.rustc).arg("-vV").answer()?;
        ensure!(version.status.success(), "{} has no version", self.rustc);
        let mut hash = Sha256::new();
        hash.update(&version.stdout);
        for arg in shared {
            hash.update(arg.as_bytes());
            hash.update([0]);
            // The name of a library doesn't change with what is in it.
            if let Some((_, path)) = arg.split_once('=')
                && let Ok(meta) = fs::metadata(path)
                && meta.is_file()
            {
                let at = meta.modified()?.duration_since(std::time::UNIX_EPOCH)?;
                hash.update(format!("{} {}\0", meta.len(), at.as_nanos()).as_bytes());
            }
        }
        for name in ["CARGO_MANIFEST_DIR", "RUSTC_BOOTSTRAP"] {
            hash.update(env::var_os(name).unwrap_or_default().as_encoded_bytes());
            hash.update([0]);
        }
        Ok(hash.finalize().to_vec())
    }

    /// Compile a library, or take it from the cache. The names that it has in the cache.
    fn library(
        &self,
        one: &Library,
        work: &Path,
        cache: &Path,
        shared: &[String],
        base: &[u8],
    ) -> Result<[String; 2]> {
        let source = self.sources().join(format!("{}.rs", one.name));
        fs::write(&source, &one.code)?;
        let library = work.join(format!("lib{}.rlib", one.name));
        let list = work.join(format!("{}.d", one.name));
        let mut hash = Sha256::new();
        hash.update(base);
        hash.update(one.code.as_bytes());
        for name in &one.externs {
            hash.update(digest(&work.join(format!("lib{name}.rlib")))?.as_bytes());
        }
        let code = hex(&hash.finalize());
        // What the compiler read for this code the last time: its files and variables can change alone.
        let known = cache.join(format!("{}.d", &code[..32]));
        let names = |key: &str| [key[..32].to_owned(), format!("{}.d", &code[..32])];
        if let Ok(read) = fs::read_to_string(&known) {
            let key = self.key(&code, &read);
            if reuse(&cache.join(&key[..32]), &key, &library).is_some() {
                fs::write(&list, read)?;
                return Ok(names(&key));
            }
        }
        let started = std::time::SystemTime::now();
        let mut command = Command::new(self.rustc);
        command
            .args(shared)
            .args(["--crate-type=rlib", "--crate-name", &one.name])
            .arg(format!("-Cmetadata={}", &code[..16]))
            .arg(format!(
                "--emit=dep-info={},link={}",
                list.display(),
                library.display()
            ));
        self.externs(&mut command, work, &one.externs);
        self.done(&command.arg(&source).answer()?, &one.name)?;
        let read = fs::read_to_string(&list)?;
        let key = self.key(&code, &read);
        // One that changed meanwhile may not be what the compiler read.
        let is_known = inputs(&read).0.iter().all(|file| {
            self.is_own(file)
                || fs::metadata(file)
                    .and_then(|meta| meta.modified())
                    .is_ok_and(|at| at < started)
        });
        if is_known {
            // Without its entry, only the next build compiles it again.
            let entry = cache.join(&key[..32]);
            let _ = publish(&library, &entry, &format!("{key} {}\n", digest(&library)?))
                .and_then(|()| Ok(fs::write(&known, &read)?));
        }
        Ok(names(&key))
    }

    /// Whether this wrote the file, from the one of the suite.
    fn is_own(&self, file: &str) -> bool {
        Path::new(file).starts_with(&self.home)
    }

    /// The key of a library, with what is now in all that the compiler read for it.
    fn key(&self, code: &str, list: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(code.as_bytes());
        let (files, variables) = inputs(list);
        for file in files.iter().filter(|file| !self.is_own(file)) {
            hash.update(format!(
                "{file}\0{}\0",
                digest(Path::new(file)).unwrap_or_default()
            ));
        }
        for name in &variables {
            let value = env::var_os(name).map(|value| value.into_encoded_bytes());
            hash.update(format!("{name}\0{value:?}\0"));
        }
        hex(&hash.finalize())
    }

    fn externs(&self, command: &mut Command, work: &Path, names: &[String]) {
        command.arg("-L").arg(work);
        for name in names {
            command.arg("--extern").arg(format!(
                "{name}={}",
                work.join(format!("lib{name}.rlib")).display()
            ));
        }
    }

    fn done(&self, output: &Output, name: &str) -> Result<()> {
        let errors = String::from_utf8_lossy(&output.stderr);
        let first = errors
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .find(|message| message["level"] == "error")
            .and_then(|message| message["message"].as_str().map(str::to_owned));
        ensure!(
            output.status.success(),
            "{name} does not compile alone: {}",
            first.unwrap_or_else(|| errors.chars().take(500).collect())
        );
        // The messages for cargo.
        std::io::stderr().write_all(&output.stderr)?;
        Ok(())
    }

    /// The program that cargo asked for, with the name that it gave it.
    fn program(
        &self,
        head: &str,
        runtimes: &[Library],
        parts: &[Library],
        work: &Path,
    ) -> Result<()> {
        let folder = self
            .source
            .parent()
            .context("the folder of the suite")?
            .canonicalize()?;
        let head: String = lines(head)
            .into_iter()
            .map(|(depth, line)| match line.strip_prefix("include!(\"") {
                Some(file) if depth == Some(0) => {
                    format!("include!(\"{}/{file}\n", folder.display())
                }
                _ => format!("{line}\n"),
            })
            .collect();
        let source = work.join("program.rs");
        fs::write(&source, head)?;
        let mut command = Command::new(self.rustc);
        let mut args = self.args.iter().peekable();
        while let Some(arg) = args.next() {
            let next = args.peek().map(|next| next.as_str()).unwrap_or_default();
            if arg == "-C"
                && ["incremental=", "debuginfo=", "strip="]
                    .iter()
                    .any(|name| next.starts_with(name))
            {
                args.next();
            } else if Path::new(arg) == self.source {
                command.arg(&source);
            } else {
                command.arg(arg);
            }
        }
        // Without its cases, a test file can have an import of no use.
        command.args(["-Cstrip=symbols", "-Aunused_imports"]);
        // Its lines are those of the file of the suite.
        command.arg(format!(
            "--remap-path-prefix={}={}",
            source.display(),
            self.source.display()
        ));
        let names: Vec<String> = runtimes
            .iter()
            .chain(parts)
            .map(|one| one.name.clone())
            .collect();
        self.externs(&mut command, work, &names);
        self.done(&command.answer()?, "the program")?;
        self.dependencies(work, &names)
    }

    /// Cargo reads which files the program was made of: the one of the suite instead of its parts.
    fn dependencies(&self, work: &Path, names: &[String]) -> Result<()> {
        let list = self.home.with_file_name(format!("{}.d", self.name));
        let Ok(program) = fs::read_to_string(&list) else {
            return Ok(());
        };
        let mut texts = vec![program.clone()];
        for name in names {
            texts.push(fs::read_to_string(work.join(format!("{name}.d")))?);
        }
        let (mut files, mut variables) = (BTreeSet::new(), BTreeSet::new());
        for line in texts.iter().flat_map(|text| text.lines()) {
            if line.starts_with("# env-dep:") {
                variables.insert(line.to_owned());
            } else if let Some(file) = line.strip_suffix(':')
                && !self.is_own(&file.replace("\\ ", " "))
            {
                files.insert(file.to_owned());
            }
        }
        files.insert(self.source.display().to_string().replace(' ', "\\ "));
        let all = files.iter().cloned().collect::<Vec<_>>().join(" ");
        let mut written = String::new();
        for line in program.lines() {
            if let Some((target, _)) = line.split_once(": ")
                && !line.starts_with('#')
            {
                written.push_str(&format!("{target}: {all}\n\n"));
            }
        }
        for line in files.iter().map(|file| format!("{file}:")).chain(variables) {
            written.push_str(&line);
            written.push('\n');
        }
        Ok(fs::write(list, written)?)
    }
}

fn jobs() -> usize {
    env::var(JOBS)
        .ok()
        .and_then(|jobs| jobs.parse().ok())
        .filter(|jobs| *jobs > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism().map_or(4, |cores| cores.get().min(8))
        })
}

#[cfg(test)]
mod tests {
    use super::{Cases, MOST, called, cut, headed, inputs, lines, part_of, public};

    const SUITE: &str = r#"include!("support/application.rs");
mod file_a1 {
use super::*;
use super::pest_runtime_01::pest_cases_f0_0 as pest_cases_f0;
#[laravel_test(only = "case")]
async fn pest_1(app: TestApp) {
    pest_cases_f0::pest_1(app).await.expect("Pest case");
}
}
mod file_b2 {
use super::*;
use super::pest_runtime_01::pest_cases_f0_1 as pest_cases_f0;
}
mod pest_runtime_01 {
#![forbid(unsafe_code)]
#![allow(dead_code)]

pub struct Page(u8);
#[allow(unused_imports)]
use super::*;
pub(crate) mod pest_cases_f0_0 {
#[allow(unused_imports)]
use super::*;
pub(crate) async fn pest_1(browser: TestApp) -> Result<()> {
    Ok(())
}

}
pub(crate) mod pest_cases_f0_1 {
#[allow(unused_imports)]
use super::*;
fn two() {}
}
}
"#;

    #[test]
    fn a_suite_is_cut_by_test_file() {
        let pieces = cut(SUITE).unwrap();
        assert!(pieces.head.ends_with("as pest_cases_f0;\n}\n"));
        assert_eq!(pieces.runtimes.len(), 1);
        assert_eq!(pieces.runtimes[0].0, "pest_runtime_01");
        assert!(pieces.runtimes[0].1.ends_with("pub struct Page(u8);\n"));
        let one = |file: &str, code: &str| Cases {
            file: file.into(),
            runtime: "pest_runtime_01".into(),
            code: code.into(),
        };
        let first = "pub(crate) async fn pest_1(browser: TestApp) -> Result<()> {\n    Ok(())\n}\n";
        assert_eq!(
            pieces.cases,
            [one("file_a1", first), one("file_b2", "fn two() {}")]
        );
        // One that the translator did not write that way compiles whole.
        assert_eq!(cut("fn main() {}\n"), None);
        assert_eq!(
            cut(&SUITE
                .replace("mod file_b2 {", "mod other {")
                .replace("mod file_a1 {", "mod more {")),
            None
        );
    }

    #[test]
    fn each_file_takes_its_cases_from_its_part() {
        let head = "mod file_a1 {\nuse super::*;\nuse super::pest_runtime_01::pest_cases_1 as one;\nuse super::pest_runtime_02::pest_cases_2 as two;\n}\nmod file_b2 {\nuse super::pest_runtime_01::pest_cases_3 as one;\n}\n";
        let parts = [
            (("file_a1", "pest_runtime_01"), "pest_part_0"),
            (("file_a1", "pest_runtime_02"), "pest_part_0"),
            (("file_b2", "pest_runtime_01"), "pest_part_1"),
        ];
        assert_eq!(
            headed(head, parts.into()).unwrap(),
            "mod file_a1 {\nuse super::*;\nuse ::pest_part_0::file_a1 as one;\nuse ::pest_part_0::file_a1 as two;\n}\nmod file_b2 {\nuse ::pest_part_1::file_b2 as one;\n}\n"
        );
        let absent = [(("file_b2", "pest_runtime_02"), "pest_part_1")];
        assert!(headed(head, absent.into()).is_err());
    }

    #[test]
    fn the_cases_reach_what_the_runtime_has_inside() {
        let written = public(
            "#![allow(dead_code)]\nstruct Dir(std::path::PathBuf);\npub struct Page {\n    name: String,\n}\nimpl Page {\n    fn name(\n        &self,\n    ) {\n        let name: u8 = 1;\n    }\n}\nimpl Drop for Page {\n    fn drop(&mut self) {}\n}\ntrait Seen {\n    fn seen(&self);\n}\npub async fn go(\n    name: &str,\n) {}\nmacro_rules! list { () => {} }\npub(super) fn near() {}\n",
        );
        assert_eq!(
            written,
            "pub struct Dir(pub std::path::PathBuf);\npub struct Page {\n    pub name: String,\n}\nimpl Page {\n    pub fn name(\n        &self,\n    ) {\n        let name: u8 = 1;\n    }\n}\nimpl Drop for Page {\n    fn drop(&mut self) {}\n}\npub trait Seen {\n    fn seen(&self);\n}\npub async fn go(\n    name: &str,\n) {}\n#[macro_export]\nmacro_rules! list { () => {} }\npub fn near() {}\n"
        );
    }

    #[test]
    fn a_text_stays_as_it_is() {
        let script = "() => {\n    const x = 1;\nuse this;\n#![x]\npub(crate) fn y\n}";
        let code = format!(
            "impl Page {{\n    fn go(&self) {{\n        let (a, b) = ('\"', '\\'');\n        run(r##\"{script}\"##);\n        run(\"\\\"{{\n    const x\");\n    }}\n    /* {{\n    fn no\n    */\n    fn last<'a>(&'a self) {{}}\n}}\nfn after() {{}}\n"
        );
        let expected = code
            .replace("    fn go", "    pub fn go")
            .replace("    fn last", "    pub fn last")
            .replace("\nfn after", "\npub fn after");
        assert_eq!(public(&code), expected);
        assert_eq!(lines(&code).last(), Some(&(Some(0), "fn after() {}")));
        let cases = format!("pub(crate) async fn pest_1() {{\n    run(r#\"{script}\"#);\n}}\n");
        assert_eq!(called(&cases), cases.replacen("pub(crate)", "pub", 1));
    }

    #[test]
    fn a_method_at_the_start_of_the_line_is_of_its_block() {
        assert_eq!(
            public(
                "impl Drop for Page {\nfn drop(&mut self) {\n}\n}\nimpl Page {\nfn a() {\n}\nfn b() {}\n}\n"
            ),
            "impl Drop for Page {\nfn drop(&mut self) {\n}\n}\nimpl Page {\npub fn a() {\n}\npub fn b() {}\n}\n"
        );
        assert_eq!(
            public(
                "mod direct {\nuse super::*;\npub(super) fn a() {\n}\nimpl Page {\n    fn b() {}\n}\n}\nfn c() {}\n"
            ),
            "pub mod direct {\npub use super::*;\npub fn a() {\n}\nimpl Page {\n    pub fn b() {}\n}\n}\npub fn c() {}\n"
        );
    }

    #[test]
    fn the_list_of_the_compiler_says_what_it_read() {
        let list = "a.d: src/a.rs with\\ space.rs\n\nsrc/a.rs:\nwith\\ space.rs:\n\n# env-dep:ONE=1\n# env-dep:NONE\n";
        let (files, variables) = inputs(list);
        assert_eq!(files, ["src/a.rs", "with space.rs"]);
        assert_eq!(variables, ["ONE", "NONE"]);
    }

    #[test]
    fn a_file_keeps_its_part() {
        assert_eq!(part_of("file_a1", 32), part_of("file_a1", 32));
        let used: std::collections::BTreeSet<_> = (0..1000)
            .map(|n| part_of(&format!("file_{n}"), MOST))
            .collect();
        assert_eq!(used.len(), MOST);
    }
}
