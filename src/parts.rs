//! A browser suite of one file has hundreds of tests, which rustc compiles on one thread. `--suite`
//! puts itself in front of rustc for that file: it compiles the runtime once and the tests as some
//! libraries, at the same time, and then the program that calls them. The file stays as it is, and
//! without this it compiles whole, as with `cargo test`.
use crate::suite::{digest, publish, reuse};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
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
    if env::var_os("RUSTC_WORKSPACE_WRAPPER").is_none()
        && cut(&source).is_some_and(|pieces| pieces.size() >= 2 * PART)
    {
        command
            .env("RUSTC_WORKSPACE_WRAPPER", env::current_exe()?)
            .env(SUITE, suite);
    }
    Ok(())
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
    let status = Command::new(rustc).args(args).status();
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

fn cut(source: &str) -> Option<Pieces> {
    let mut starts: Vec<usize> = source
        .match_indices(RUNTIME)
        .map(|(at, _)| at + 1)
        .collect();
    let head = source[..*starts.first()?].to_owned();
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
            // The test file that uses it.
            let used = format!("use super::{name}::{module} as ");
            let before = &head[..head.find(&used)?];
            let file = &before[before.rfind("\nmod file_")? + 5..];
            cases.push(Cases {
                file: file.split_once(" {\n")?.0.to_owned(),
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

/// The runtime as a library: what its cases reached from inside is public.
fn public(runtime: &str) -> String {
    let mut code = String::with_capacity(runtime.len() + 20_000);
    let (mut fixed, mut fields) = (false, false);
    for line in runtime.lines() {
        // The library has its own.
        if line.starts_with("#![") {
            continue;
        }
        let starts = |words: &[&str]| words.iter().any(|word| line.starts_with(word));
        if !line.is_empty() && !line.starts_with([' ', '}', ')']) {
            // The items of a trait have its visibility.
            fixed = line.starts_with("impl") && line.contains(" for ")
                || starts(&["trait ", "pub trait "]);
            fields = starts(&["struct ", "pub struct ", "pub(super) struct "]);
        }
        let item = [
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
        let method = ["    async fn ", "    fn ", "    const "];
        let field = || {
            line.strip_prefix("    ")
                .and_then(|line| line.split_once(": "))
                .is_some_and(|(name, _)| {
                    !name.is_empty()
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b"_0123456789".contains(&b))
                })
        };
        let mut line = if starts(&item) {
            format!("pub {line}")
        } else if starts(&["macro_rules! "]) {
            format!("#[macro_export]\n{line}")
        } else if let Some(rest) = line
            .strip_prefix("pub(super) ")
            .or(line.strip_prefix("pub(crate) "))
        {
            format!("pub {rest}")
        } else if starts(&method) && !fixed || fields && field() {
            format!("    pub {}", &line[4..])
        } else {
            line.to_owned()
        };
        // struct CaseDirectory(std::path::PathBuf);
        if line.starts_with("pub struct ")
            && let Some(at) = line.find('(')
            && !line[at + 1..].starts_with("pub")
        {
            line.insert_str(at + 1, "pub ");
        }
        code.push_str(&line);
        code.push('\n');
    }
    code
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
        let mut head = pieces.head.clone();
        for one in &pieces.cases {
            let number = part_of(&one.file, count);
            let part = parts.entry(number).or_insert_with(|| Library {
                name: format!("pest_part_{number}"),
                code: "#![forbid(unsafe_code)]\n#![allow(warnings)]\n".into(),
                externs: Vec::new(),
            });
            // Its functions have the visibility of the program.
            let code =
                format!("\n{}", one.code).replace("\npub(crate) async fn ", "\npub async fn ");
            part.code.push_str(&format!(
                "pub mod {} {{\n#[allow(unused_imports)]\nuse ::{}::*;{code}\n}}\n",
                one.file, one.runtime
            ));
            if !part.externs.contains(&one.runtime) {
                part.externs.push(one.runtime.clone());
            }
            let place = format!("\nmod {} {{\n", one.file);
            let at = head.find(&place).context("the tests of a file")? + place.len();
            let used = format!("use super::{}::", one.runtime);
            let from = at + head[at..].find(&used).context("the cases of a file")?;
            let to = from + head[from..].find(" as ").context("the name of the cases")?;
            head.replace_range(from..to, &format!("use ::{}::{}", part.name, one.file));
        }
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
                                keys.lock().unwrap().insert(done?);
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
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        Ok(true)
    }

    /// What every library depends on: the compiler, its arguments and the libraries it reads.
    fn base(&self, shared: &[String]) -> Result<Vec<u8>> {
        let version = Command::new(self.rustc).arg("-vV").output()?;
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

    /// Compile a library, or take it from the cache. Its key.
    fn library(
        &self,
        one: &Library,
        work: &Path,
        cache: &Path,
        shared: &[String],
        base: &[u8],
    ) -> Result<String> {
        let source = self.sources().join(format!("{}.rs", one.name));
        fs::write(&source, &one.code)?;
        let library = work.join(format!("lib{}.rlib", one.name));
        let mut hash = Sha256::new();
        hash.update(base);
        hash.update(one.code.as_bytes());
        for name in &one.externs {
            hash.update(digest(&work.join(format!("lib{name}.rlib")))?.as_bytes());
        }
        let key: String = hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let entry = cache.join(&key[..32]);
        // What a file of the project gives to it can change alone.
        let is_kept = !one.code.contains("include!(");
        if is_kept && reuse(&entry, &key, &library).is_some() {
            return Ok(key[..32].to_owned());
        }
        let mut command = Command::new(self.rustc);
        command
            .args(shared)
            .args(["--crate-type=rlib", "--crate-name", &one.name])
            .arg(format!("-Cmetadata={}", &key[..16]))
            .arg(format!(
                "--emit=dep-info={},link={}",
                work.join(format!("{}.d", one.name)).display(),
                library.display()
            ));
        self.externs(&mut command, work, &one.externs);
        self.done(&command.arg(&source).output()?, &one.name)?;
        if is_kept {
            // Without its entry, only the next build compiles it again.
            let _ = publish(&library, &entry, &format!("{key} {}\n", digest(&library)?));
        }
        Ok(key[..32].to_owned())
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
        let head = head.replace("include!(\"", &format!("include!(\"{}/", folder.display()));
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
        self.done(&command.output()?, "the program")?;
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
            // One that came from the cache has no list: it is made only of the suite.
            texts.extend(fs::read_to_string(work.join(format!("{name}.d"))).ok());
        }
        let (mut files, mut variables) = (BTreeSet::new(), BTreeSet::new());
        for line in texts.iter().flat_map(|text| text.lines()) {
            if line.starts_with("# env-dep:") {
                variables.insert(line.to_owned());
            } else if let Some(file) = line.strip_suffix(':')
                && !Path::new(&file.replace("\\ ", " ")).starts_with(&self.home)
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
    use super::{Cases, MOST, cut, part_of, public};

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
    fn a_file_keeps_its_part() {
        assert_eq!(part_of("file_a1", 32), part_of("file_a1", 32));
        let used: std::collections::BTreeSet<_> = (0..1000)
            .map(|n| part_of(&format!("file_{n}"), MOST))
            .collect();
        assert_eq!(used.len(), MOST);
    }
}
