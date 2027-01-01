//! `suite rust --check`: of each case, whether each of its steps is one that the evaluator answers, without running
//! any. It reads the PHP of the cases with the parser of the evaluator, what the evaluator answers from its own code,
//! and what the application in Rust has from its source. A run stops at the first thing that is missing; this goes on.
use anyhow::{Context, Result};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

mod facts;
mod files;
mod reads;
mod tables;
mod walk;

pub use facts::under;
use walk::{Reasons, When, Whose};

pub struct Case {
    pub function: String,
    pub name: String,
    /// The test of the crate that runs it.
    pub test: String,
}

pub struct Input {
    /// The project, and the folder with the tests in Rust.
    pub root: PathBuf,
    pub tests: PathBuf,
    pub krate: PathBuf,
    pub helpers: Option<PathBuf>,
    /// Helpers to count as if the project had them.
    pub assumed: Vec<String>,
    /// The folder with factories.rs and app.rs.
    pub facts: PathBuf,
    /// The source of the packages in Rust that may bring commands.
    pub packages: Vec<PathBuf>,
    pub jobs: String,
    /// The evaluator: each module of migration/unit with its code, and testing.rs and runtime.rs.
    pub evaluator: Vec<(String, String)>,
    pub natives: Vec<String>,
    /// migration/unit/project-methods.php, which takes out of the tests what Rust has none of.
    pub translation: String,
    /// compiler.php, which writes the body of each case.
    pub compiler: String,
    /// The class of the test case of each file and the traits that Pest.php gives it.
    pub bases: BTreeMap<String, Vec<String>>,
    /// The files in PHP that all the tests share.
    pub shared: Vec<PathBuf>,
    pub cases: Vec<(String, Vec<Case>)>,
}

/// What the check says of a case.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Verdict {
    Ready,
    /// It lacks only classes of the application that the project has to register.
    Class,
    Port,
    Translator,
    Php,
    Unknown,
}

pub struct Checked {
    pub file: String,
    pub test: String,
    pub name: String,
    pub reasons: Reasons,
    /// The helpers of the project that do a part of the case.
    pub asked: BTreeSet<String>,
}

impl Checked {
    pub fn verdict(&self) -> Verdict {
        let sure = |whose: Whose| {
            self.reasons
                .iter()
                .any(|((of, _), when)| *of == whose && *when == When::Sure)
        };
        if sure(Whose::Php) {
            Verdict::Php
        } else if sure(Whose::Translator) {
            Verdict::Translator
        } else if self
            .held()
            .any(|((of, _), when)| *when == When::Perhaps || *of == Whose::Unknown)
        {
            Verdict::Unknown
        } else if self.held().next().is_none() {
            Verdict::Ready
        } else if self.held().all(|((of, _), _)| *of == Whose::Class) {
            Verdict::Class
        } else {
            Verdict::Port
        }
    }

    /// What a run may stop at.
    pub fn held(&self) -> impl Iterator<Item = (&(Whose, String), &When)> {
        self.reasons
            .iter()
            .filter(|(_, when)| **when != When::Aside)
    }

    /// Whether a helper of the project has to connect something of the application.
    pub fn needs_helper(&self) -> bool {
        self.held()
            .any(|((whose, _), _)| matches!(whose, Whose::Helper | Whose::Class))
    }
}

pub fn check(input: &Input) -> Result<Vec<Checked>> {
    let tables = tables::read(&input.evaluator)?;
    let natives: Vec<&str> = input.natives.iter().map(String::as_str).collect();
    let natives = facts::natives(&natives)?;
    let removed = tables::removed(&input.translation);
    let written = tables::written(&input.compiler);
    let mut facts = facts::Facts::read(&facts::Places {
        facts: &input.facts,
        helpers: input.helpers.as_deref(),
        root: &input.root,
        krate: &input.krate,
        packages: &input.packages,
        jobs: &input.jobs,
    })?;
    facts.helpers.extend(input.assumed.iter().cloned());
    reads::set_constants(facts.php_constants.clone());
    let methods = facts.methods(&input.root)?;
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(8);
    let mut found: Vec<(usize, Vec<Checked>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..workers)
            .map(|_| {
                // What a worker reads it keeps to itself: the values of the evaluator are of one thread.
                std::thread::Builder::new()
                    .stack_size(64 << 20)
                    .spawn_scoped(scope, || -> Result<Vec<(usize, Vec<Checked>)>> {
                        let reader = Shared::read(input, &facts);
                        let known = walk::Known::new(
                            &facts,
                            &tables,
                            &natives,
                            &reader.file,
                            &methods,
                            &removed,
                            &written,
                        );
                        let mut found = Vec::new();
                        loop {
                            let at = next.fetch_add(1, Ordering::Relaxed);
                            let Some((path, cases)) = input.cases.get(at) else {
                                return Ok(found);
                            };
                            found.push((
                                at,
                                whatever(path, cases, || of_file(input, &known, path, cases)),
                            ));
                        }
                    })
            })
            .collect();
        let mut all = Vec::new();
        for worker in workers {
            all.extend(
                worker?
                    .join()
                    .map_err(|_| anyhow::anyhow!("the check of a file stopped"))??,
            );
        }
        anyhow::Ok(all)
    })?;
    found.sort_by_key(|(at, _)| *at);
    Ok(found.into_iter().flat_map(|(_, cases)| cases).collect())
}

fn known_classes(facts: &facts::Facts) -> impl Fn(&str) -> bool + '_ {
    |class| {
        facts.test_classes.contains_key(class)
            || facts.models.contains_key(class)
            || facts.test_cases.contains_key(class)
            || facts.enums.contains_key(class)
    }
}

struct Shared {
    file: files::File,
}

impl Shared {
    /// Pest.php and the files that it loads.
    fn read(input: &Input, facts: &facts::Facts) -> Self {
        let known = known_classes(facts);
        let reader = files::Reader::new(&known);
        let mut all = files::File::default();
        for path in &input.shared {
            let Ok(code) = fs::read_to_string(path) else {
                continue;
            };
            let Ok(file) = reader.read(&code, path, &BTreeSet::new(), &all.constants) else {
                continue;
            };
            all.functions.extend(file.functions);
            all.unread_functions.extend(file.unread_functions);
            all.classes.extend(file.classes);
            all.datasets.extend(file.datasets);
            all.given.extend(file.given);
            all.expectations.extend(file.expectations);
            all.constants.extend(file.constants);
        }
        Self { file: all }
    }
}

/// What a file of tests in Rust says of one of its functions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    /// The line of its test in PHP.
    Line(usize),
    /// The translation has no form for it.
    Left(Whose, &'static str),
}

/// What the translation writes in a case that it has no form for, or that isn't one of the application.
const LEFT: &[(&str, Whose, &str)] = &[
    (
        "\"WholeTest::run(",
        Whose::Translator,
        "a case that the translation leaves whole to PHP",
    ),
    (
        "Err(\"Untranslated: ",
        Whose::Translator,
        "a case that the translation has without its data",
    ),
    ("check_architecture(", Whose::Php, "arch()"),
];

/// The place of each function of a file of tests in Rust. The rows of a dataset come one after another below the line of
/// their test, and a case that the translation leaves comes with no line at all, so its body tells it from a row.
fn places_of(code: &str) -> HashMap<String, Place> {
    let mut found = HashMap::new();
    let mut last = None;
    let mut function = None;
    for line in code.lines() {
        if let Some(comment) = line.strip_prefix("// ") {
            let place = comment
                .rsplit_once(" (")
                .and_then(|(_, place)| place.strip_suffix(')'));
            if let Some((_, line)) = place.and_then(|place| place.rsplit_once(".php:"))
                && let Ok(line) = line.parse::<usize>()
            {
                last = Some(line);
            }
        } else if let Some(rest) = line
            .strip_prefix("pub fn ")
            .or_else(|| line.strip_prefix("fn "))
            .or_else(|| line.strip_prefix("pub async fn "))
        {
            function = rest.find('(').map(|end| &rest[..end]);
            if let (Some(name), Some(line)) = (function, last) {
                found.insert(name.to_owned(), Place::Line(line));
            }
        } else if let Some(name) = function
            && let Some((_, whose, why)) = LEFT.iter().find(|(mark, ..)| line.contains(mark))
        {
            found.insert(name.to_owned(), Place::Left(*whose, why));
        }
    }
    found
}

const UNPLACED: (Whose, &str) = (Whose::Unknown, "a case that isn't found in its file");

/// The reasons of a case, and the helpers that it asks.
type Found = (Reasons, BTreeSet<String>);

/// What a file gives, or why the check stopped at it: one file never leaves the others without an answer.
fn whatever(
    path: &str,
    cases: &[Case],
    check: impl FnOnce() -> Result<Vec<Checked>>,
) -> Vec<Checked> {
    let why = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(check)) {
        Ok(Ok(found)) => return found,
        Ok(Err(error)) => format!("{error:#}"),
        Err(said) => said
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| said.downcast_ref::<&str>().map(|said| (*said).to_owned()))
            .unwrap_or_default(),
    };
    eprintln!("The check stopped at {path}: {why}");
    let why = (
        Whose::Unknown,
        "a file at which the check stopped".to_owned(),
    );
    cases
        .iter()
        .map(|case| Checked {
            file: path.to_owned(),
            test: case.test.clone(),
            name: case.name.clone(),
            reasons: Reasons::from([(why.clone(), When::Sure)]),
            asked: BTreeSet::new(),
        })
        .collect()
}

fn of_file(input: &Input, known: &walk::Known, path: &str, cases: &[Case]) -> Result<Vec<Checked>> {
    let checked = |case: &Case, (reasons, asked): Found| Checked {
        file: path.to_owned(),
        test: case.test.clone(),
        name: case.name.clone(),
        reasons,
        asked,
    };
    let alone = |whose: Whose, why: &str| {
        (
            Reasons::from([((whose, why.to_owned()), When::Sure)]),
            BTreeSet::new(),
        )
    };
    let rust = input
        .tests
        .join(
            Path::new(path)
                .strip_prefix("tests")
                .unwrap_or(Path::new(path)),
        )
        .with_extension("rs");
    let places = fs::read_to_string(&rust)
        .map(|code| places_of(&code))
        .unwrap_or_default();
    let code = fs::read_to_string(input.root.join(path)).with_context(|| format!("read {path}"))?;
    let lines: BTreeSet<usize> = places
        .values()
        .filter_map(|place| match place {
            Place::Line(line) => Some(*line),
            Place::Left(..) => None,
        })
        .collect();
    let is_known = known_classes(known.facts);
    let reader = files::Reader::new(&is_known);
    let file = match reader.read(
        &code,
        &input.root.join(path),
        &lines,
        &known.shared.constants,
    ) {
        Ok(file) => file,
        Err(error) => {
            return Ok(cases
                .iter()
                .map(|case| {
                    checked(
                        case,
                        alone(Whose::Unknown, &format!("a file that isn't read: {error}")),
                    )
                })
                .collect());
        }
    };
    // Pest gives the traits of the file and those of Pest.php to a class that extends the one of the test case.
    let given = input.bases.get(path).cloned().unwrap_or_default();
    let mut lineage: Vec<String> = Vec::new();
    for class in file
        .uses
        .iter()
        .chain(given.iter().skip(1))
        .chain(given.first())
    {
        let all = known
            .facts
            .test_cases
            .get(class)
            .cloned()
            .unwrap_or_else(|| vec![class.clone()]);
        lineage.extend(all);
    }
    let traits: Vec<String> = file
        .classes
        .values()
        .flat_map(|class| class.traits.iter().chain(&class.parents))
        .cloned()
        .collect();
    for class in traits {
        let all = known
            .facts
            .test_cases
            .get(&class)
            .cloned()
            .unwrap_or_else(|| vec![class.clone()]);
        lineage.extend(all.into_iter().filter(|class| !given.contains(class)));
    }
    let mut seen = HashSet::new();
    lineage.retain(|class| seen.insert(class.clone()));
    let relative = path.strip_prefix("tests/").unwrap_or(path);
    let before: Vec<Rc<reads::Closure>> = known
        .shared
        .given
        .iter()
        .filter(|(folders, ..)| folders.iter().any(|folder| is_in(relative, folder)))
        .flat_map(|(_, before, _)| before.iter().cloned())
        .collect();
    let source: Vec<&str> = code.lines().collect();
    let method = Regex::new(r"function\s+(\w+)\s*\(")?;
    let mut done: HashMap<usize, Found> = HashMap::new();
    let mut all = Vec::with_capacity(cases.len());
    for case in cases {
        let line = match places.get(&case.function) {
            Some(Place::Line(line)) => line,
            left => {
                let (whose, why) = match left {
                    Some(Place::Left(whose, why)) => (*whose, *why),
                    _ => UNPLACED,
                };
                all.push(checked(case, alone(whose, why)));
                continue;
            }
        };
        let reasons = done.entry(*line).or_insert_with(|| {
            let mut walk = walk::Walk::new(known, &file, lineage.clone());
            if let Some(test) = file.tests.get(line) {
                let mut test = test.clone();
                test.before.splice(0..0, before.iter().cloned());
                walk.case(&test, !given.is_empty());
                return (walk.reasons, walk.asked);
            }
            // From the attributes of a method to its name.
            let named = source
                .iter()
                .skip(line.saturating_sub(1))
                .take(12)
                .find_map(|line| method.captures(line));
            let named = named.map(|found| found[1].to_owned());
            let class = named.as_ref().and_then(|name| {
                file.classes
                    .values()
                    .find(|class| class.methods.iter().any(|(own, ..)| own == name))
            });
            match (class, named) {
                (Some(class), Some(name)) => {
                    walk.method_case(class, &name, true);
                    (walk.reasons, walk.asked)
                }
                _ => alone(Whose::Unknown, "a case that isn't found in its file"),
            }
        });
        all.push(checked(case, reasons.clone()));
    }
    Ok(all)
}

/// Whether a file is in one of the folders of `->in('Feature', '*/Orders')`.
fn is_in(path: &str, folder: &str) -> bool {
    let folder = folder.trim_matches('/');
    if folder.is_empty() || folder == "." {
        return true;
    }
    let mut parts = path.split('/');
    folder.split('/').all(|wanted| {
        parts
            .next()
            .is_some_and(|part| match wanted.split_once('*') {
                Some((start, end)) => part.starts_with(start) && part.ends_with(end),
                None => part == wanted,
            })
    })
}

/// The totals, and what alone keeps most cases from being ready.
pub fn report(checked: &[Checked], shown: usize) -> String {
    let mut out = String::new();
    let count = |verdict: Verdict| {
        checked
            .iter()
            .filter(|case| case.verdict() == verdict)
            .count()
    };
    let part = |count: usize| {
        format!(
            "{count:>7}  {:>5.1} %",
            count as f64 * 100.0 / checked.len().max(1) as f64
        )
    };
    let helped = checked
        .iter()
        .filter(|case| case.verdict() == Verdict::Port && case.needs_helper())
        .count();
    let _ = writeln!(out, "{} cases", checked.len());
    let _ = writeln!(
        out,
        "{}  ready: the evaluator has every step",
        part(count(Verdict::Ready))
    );
    let aside = checked
        .iter()
        .filter(|case| case.verdict() == Verdict::Ready && !case.reasons.is_empty())
        .count();
    let _ = writeln!(
        out,
        "                   {aside} of them leave undone a part of a listener, of setUp() or of a double"
    );
    let asking = checked
        .iter()
        .filter(|case| case.verdict() == Verdict::Ready && !case.asked.is_empty())
        .count();
    let _ = writeln!(
        out,
        "                   {asking} of them ask a helper of the project, which may refuse a value"
    );
    let _ = writeln!(
        out,
        "{}  lack only a class of the application in Rust: register it in the project's helpers",
        part(count(Verdict::Class))
    );
    let _ = writeln!(
        out,
        "{}  wait for the application in Rust, {helped} of them for a helper of the project too",
        part(count(Verdict::Port))
    );
    let _ = writeln!(
        out,
        "{}  have a form that the evaluator lacks",
        part(count(Verdict::Translator))
    );
    let _ = writeln!(
        out,
        "{}  are about the source in PHP",
        part(count(Verdict::Php))
    );
    let _ = writeln!(
        out,
        "{}  unknown: only a run tells",
        part(count(Verdict::Unknown))
    );
    let _ = writeln!(
        out,
        "\nReady: {} cases, and {} with those that lack only a class",
        count(Verdict::Ready),
        count(Verdict::Ready) + count(Verdict::Class)
    );
    let mut reasons: HashMap<&(Whose, String), (usize, usize)> = HashMap::new();
    for case in checked {
        let alone = case.held().count() == 1;
        for (reason, _) in case.held() {
            let counted = reasons.entry(reason).or_default();
            counted.0 += usize::from(alone);
            counted.1 += 1;
        }
    }
    let mut reasons: Vec<_> = reasons.into_iter().collect();
    reasons.sort_by(|(one, a), (other, b)| b.cmp(a).then(one.cmp(other)));
    let _ = writeln!(out, "\nWhat holds cases back: alone, and with others");
    for ((whose, what), (alone, with)) in reasons.into_iter().take(shown) {
        let _ = writeln!(out, "{alone:>7} {with:>7}  {}: {what}", name(*whose));
    }
    out
}

fn name(whose: Whose) -> &'static str {
    match whose {
        Whose::Port => "port",
        Whose::Helper => "port and helper",
        Whose::Class => "class",
        Whose::Translator => "translator",
        Whose::Php => "only PHP",
        Whose::Unknown => "unknown",
    }
}

/// Each case with all its reasons, one by line: the file, the test, the verdict and the reasons as JSON.
pub fn rows(checked: &[Checked]) -> String {
    let mut out = String::new();
    for case in checked {
        let reasons: Vec<_> = case.reasons.iter().map(|((whose, what), when)| serde_json::json!({"of": name(*whose), "what": what, "when": format!("{when:?}").to_lowercase()})).collect();
        let verdict = format!("{:?}", case.verdict()).to_lowercase();
        let row = serde_json::json!({"file": case.file, "case": case.name, "test": case.test, "verdict": verdict, "reasons": reasons, "helpers": case.asked});
        let _ = writeln!(out, "{row}");
    }
    out
}
