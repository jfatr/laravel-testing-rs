use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Result, bail};

use crate::tia::cargo::{self, Artifact, Workspace};
use crate::tia::git;
use crate::tia::js::{self, Resolver, SourceCache};
use crate::tia::libtest;
use crate::tia::llvm::{self, Tools};
use crate::tia::map::{self, Binary, Function, Map, Span, Test, Unit};

const JS_SOURCES: &str = "js-sources";

pub struct Options {
    pub cargo_args: Vec<String>,
    pub output: Option<PathBuf>,
    pub map_dir: PathBuf,
    pub jobs: usize,
    pub include_ignored: bool,
    pub allow_dirty: bool,
    pub timeout: Duration,
    pub target_dir: Option<PathBuf>,
}

struct Job {
    binary: usize,
    test: Option<String>,
}

struct Interner {
    repo: PathBuf,
    files: Vec<String>,
    ids: HashMap<String, u32>,
}

impl Interner {
    fn relative(&self, path: &Path) -> Option<String> {
        let path = path.strip_prefix(&self.repo).ok()?;
        Some(path.to_string_lossy().replace('\\', "/"))
    }

    fn intern(&mut self, path: &Path) -> Option<u32> {
        let relative = self.relative(path)?;
        if let Some(&id) = self.ids.get(&relative) {
            return Some(id);
        }
        let id = self.files.len() as u32;
        self.files.push(relative.clone());
        self.ids.insert(relative, id);
        Some(id)
    }
}

/// Builds the suite with coverage, runs each test in its own process and writes the map.
pub fn record(workspace: &Workspace, options: &Options) -> Result<PathBuf> {
    let repo = git::toplevel(&workspace.root)?;
    if !options.allow_dirty && git::is_dirty(&repo)? {
        bail!(
            "the working tree has changes: a map must describe a commit (pass --allow-dirty to record anyway)"
        );
    }
    let commit = git::git(&repo, &["rev-parse", "HEAD"])?;
    let tools = llvm::find_tools()?;
    let target_dir = std::path::absolute(
        options
            .target_dir
            .clone()
            .unwrap_or_else(|| workspace.target_dir.join("laravel-tia").join("target")),
    )?;
    let started = Instant::now();
    eprintln!(
        "tia: building tests with coverage into {}",
        target_dir.display()
    );
    let artifacts = cargo::build_tests(workspace, &options.cargo_args, Some(&target_dir), true)?;
    let build_time = started.elapsed();

    let test_binaries: Vec<(&Artifact, PathBuf)> = artifacts
        .iter()
        .filter(|a| a.is_test)
        .filter_map(|a| a.executable.clone().map(|exe| (a, exe)))
        .collect();
    let mut binaries = Vec::new();
    let mut jobs = Vec::new();
    let mut ignored = Vec::new();
    for (index, (artifact, executable)) in test_binaries.iter().enumerate() {
        let listing = libtest::list(artifact, executable);
        binaries.push(Binary {
            id: artifact.binary_id(),
            package: artifact.package.clone(),
            kind: artifact.kind(),
            packages: workspace.closure(&artifact.package),
            opaque: listing.is_none(),
        });
        match listing {
            Some(listing) => {
                let names = if options.include_ignored {
                    listing.tests.into_iter().chain(listing.ignored).collect()
                } else {
                    ignored.extend(listing.ignored.into_iter().map(|name| (index as u32, name)));
                    listing.tests
                };
                jobs.extend(names.into_iter().map(|test| Job {
                    binary: index,
                    test: Some(test),
                }));
            }
            None => {
                eprintln!(
                    "tia: {} cannot list its tests; it is recorded as one test",
                    artifact.binary_id()
                );
                jobs.push(Job {
                    binary: index,
                    test: None,
                });
            }
        }
    }

    let existing_strays: HashSet<PathBuf> = stray_profiles(&repo).into_iter().collect();
    let profiles = target_dir.join("laravel-tia-profiles").join(format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    std::fs::create_dir_all(&profiles)?;
    eprintln!("tia: running {} tests in {} jobs", jobs.len(), options.jobs);
    let run_started = Instant::now();
    let serial = serial_binaries(&workspace.config)?;
    let (serial_jobs, parallel_jobs): (Vec<usize>, Vec<usize>) = (0..jobs.len())
        .partition(|&index| serial.is_match(test_binaries[jobs[index].binary].0.binary_id()));
    let outcomes = Mutex::new(vec![(false, 0u64); jobs.len()]);
    let done = AtomicUsize::new(0);
    let runner = Runner {
        jobs: &jobs,
        binaries: &test_binaries,
        profiles: &profiles,
        options,
        outcomes: &outcomes,
        done: &done,
    };
    runner.run(&parallel_jobs, options.jobs)?;
    if !serial_jobs.is_empty() {
        eprintln!(
            "tia: running {} tests of serial binaries one at a time",
            serial_jobs.len()
        );
        runner.run(&serial_jobs, 1)?;
    }
    let outcomes = outcomes.into_inner().unwrap();
    let run_time = run_started.elapsed();

    let mut interner = Interner {
        repo: repo.clone(),
        files: Vec::new(),
        ids: HashMap::new(),
    };
    let mut functions: Vec<Function> = Vec::new();
    let mut function_ids: HashMap<String, u32> = HashMap::new();
    for (index, (_, executable)) in test_binaries.iter().enumerate() {
        let raw: Vec<PathBuf> = jobs
            .iter()
            .enumerate()
            .filter(|(_, job)| job.binary == index)
            .flat_map(|(job_index, _)| profraws(&profiles.join(job_index.to_string())))
            .collect();
        if raw.is_empty() {
            continue;
        }
        let merged = profiles.join(format!("binary-{index}.profdata"));
        tools.merge(&raw, &merged)?;
        for exported in tools.export_functions(std::slice::from_ref(executable), &merged)? {
            if function_ids.contains_key(&exported.name) {
                continue;
            }
            let spans: Vec<Span> = exported
                .line_spans()
                .into_iter()
                .filter_map(|(file, start, end)| {
                    let id = interner.intern(Path::new(exported.filenames.get(file)?))?;
                    Some(Span {
                        file: id,
                        start,
                        end,
                    })
                })
                .collect();
            if spans.is_empty() {
                continue;
            }
            function_ids.insert(exported.name.clone(), functions.len() as u32);
            functions.push(Function {
                name: format!("{:#}", rustc_demangle::demangle(&exported.name)),
                spans,
            });
        }
    }

    let mut covered = covered_per_job(&tools, &jobs, &profiles, &function_ids, options.jobs)?;
    let mut gaps = vec![Vec::new(); jobs.len()];
    let js_functions = record_js(
        &repo,
        &profiles,
        &mut interner,
        &mut functions,
        &mut covered,
        &mut gaps,
    )?;
    if js_functions > 0 {
        eprintln!("tia: mapped {js_functions} JavaScript functions from browser coverage");
    }
    let tests: Vec<Test> = jobs
        .iter()
        .zip(outcomes)
        .zip(covered)
        .zip(gaps)
        .map(|(((job, (passed, millis)), functions), js_gaps)| Test {
            binary: job.binary as u32,
            name: job
                .test
                .clone()
                .unwrap_or_else(|| map::OPAQUE_BINARY_TEST.to_string()),
            functions,
            passed,
            millis,
            js_gaps,
            reads: Vec::new(),
        })
        .collect();
    let incomplete: Vec<&Test> = tests.iter().filter(|t| !t.js_gaps.is_empty()).collect();
    if !incomplete.is_empty() {
        eprintln!(
            "tia: {} tests have incomplete JavaScript coverage; they run on every non-Rust change:",
            incomplete.len()
        );
        for test in incomplete {
            eprintln!(
                "  {} {}: {}",
                test_binaries[test.binary as usize].0.binary_id(),
                test.name,
                test.js_gaps.join("; ")
            );
        }
    }

    let mut units = Vec::new();
    for artifact in &artifacts {
        let Some(dep_info) = &artifact.dep_info else {
            continue;
        };
        let files: Vec<u32> = cargo::read_dep_info(dep_info, &workspace.root)
            .iter()
            .filter_map(|file| interner.intern(file))
            .collect();
        let binary = test_binaries.iter().position(|(a, _)| {
            a.is_test && artifact.is_test && a.binary_id() == artifact.binary_id()
        });
        units.push(Unit {
            package: artifact.package.clone(),
            kind: artifact.kind(),
            binary: binary.map(|b| b as u32),
            files,
        });
    }

    let failed = tests.iter().filter(|t| !t.passed).count();
    let map = Map {
        format: map::FORMAT,
        commit: commit.clone(),
        created_at: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        rustc: llvm::rustc_field("release").unwrap_or_default(),
        cargo_args: options.cargo_args.clone(),
        files: interner.files,
        functions,
        binaries,
        units,
        tests,
        ignored,
        reads: None,
        boot: Vec::new(),
    };
    let output = options
        .output
        .clone()
        .unwrap_or_else(|| map::path_for(&options.map_dir, &commit));
    map.save(&output)?;
    let _ = std::fs::remove_dir_all(&profiles);
    let strays: Vec<PathBuf> = stray_profiles(&repo)
        .into_iter()
        .filter(|stray| !existing_strays.contains(stray))
        .collect();
    if !strays.is_empty() {
        eprintln!(
            "tia: {} profiles appeared outside the per-test directories while recording (a subprocess that cleared LLVM_PROFILE_FILE, or another instrumented process); their coverage is not attributed and they were left in place:",
            strays.len()
        );
        for stray in &strays {
            eprintln!("  {}", stray.display());
        }
    }
    eprintln!(
        "tia: recorded {} tests ({} failed) over {} functions in {} files; build {:.1}s, tests {:.1}s, total {:.1}s",
        map.tests.len(),
        failed,
        map.functions.len(),
        map.files.len(),
        build_time.as_secs_f64(),
        run_time.as_secs_f64(),
        started.elapsed().as_secs_f64()
    );
    eprintln!("tia: map written to {}", output.display());
    Ok(output)
}

fn js_dir(profiles: &Path, job: usize) -> PathBuf {
    profiles.join(job.to_string()).join("js")
}

/// Adds the JavaScript functions the browser tests reported to the map and to each test's coverage.
fn record_js(
    repo: &Path,
    profiles: &Path,
    interner: &mut Interner,
    functions: &mut Vec<Function>,
    covered: &mut [Vec<u32>],
    gaps: &mut [Vec<String>],
) -> Result<usize> {
    let sources = profiles.join(JS_SOURCES);
    let dirs: Vec<(usize, PathBuf)> = (0..covered.len())
        .map(|job| (job, js_dir(profiles, job)))
        .filter(|(_, dir)| dir.is_dir())
        .collect();
    if dirs.is_empty() {
        return Ok(0);
    }
    let tracked = git::git(repo, &["ls-files", "-z"])?
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect();
    let mut resolver = Resolver::new(repo, tracked);
    let mut cache = SourceCache::default();
    let mut ids: HashMap<String, u32> = HashMap::new();
    for (job, dir) in dirs {
        let coverage = js::read_test_coverage(&dir, &sources, &mut resolver, &mut cache);
        gaps[job] = coverage.gaps;
        for function in coverage.functions {
            let id = match ids.get(&function.key) {
                Some(&id) => id,
                None => {
                    let Some(file) = interner.intern(&repo.join(&function.file)) else {
                        continue;
                    };
                    let id = functions.len() as u32;
                    functions.push(Function {
                        name: function.name.clone(),
                        spans: vec![Span {
                            file,
                            start: function.start,
                            end: function.end,
                        }],
                    });
                    ids.insert(function.key.clone(), id);
                    id
                }
            };
            if function.executed {
                covered[job].push(id);
            }
        }
        covered[job].sort_unstable();
        covered[job].dedup();
    }
    Ok(ids.len())
}

struct Runner<'a> {
    jobs: &'a [Job],
    binaries: &'a [(&'a Artifact, PathBuf)],
    profiles: &'a Path,
    options: &'a Options,
    outcomes: &'a Mutex<Vec<(bool, u64)>>,
    done: &'a AtomicUsize,
}

impl Runner<'_> {
    /// Runs the given jobs on `workers` threads, each test in its own process.
    fn run(&self, order: &[usize], workers: usize) -> Result<()> {
        let next = AtomicUsize::new(0);
        let errors = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..workers.max(1) {
                scope.spawn(|| {
                    while let Some(&index) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
                        if let Err(error) = self.run_one(index) {
                            errors.lock().unwrap().push(error);
                        }
                    }
                });
            }
        });
        match errors.into_inner().unwrap().pop() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn run_one(&self, index: usize) -> Result<()> {
        let job = &self.jobs[index];
        let (artifact, executable) = &self.binaries[job.binary];
        let pattern = self.profiles.join(index.to_string()).join("%p-%m.profraw");
        let js_coverage = js_dir(self.profiles, index);
        let js_sources = self.profiles.join(JS_SOURCES);
        let outcome = libtest::run_one(
            artifact,
            executable,
            job.test.as_deref(),
            self.options.include_ignored,
            Some(&pattern),
            &[
                (js::COVERAGE_DIR_ENV, &js_coverage),
                (js::SOURCES_DIR_ENV, &js_sources),
            ],
            self.options.timeout,
        )?;
        if !outcome.passed {
            eprintln!(
                "tia: FAILED {} {}\n{}",
                artifact.binary_id(),
                job.test.as_deref().unwrap_or(map::OPAQUE_BINARY_TEST),
                tail(&outcome.output, 20)
            );
        }
        self.outcomes.lock().unwrap()[index] = (outcome.passed, outcome.elapsed.as_millis() as u64);
        let finished = self.done.fetch_add(1, Ordering::Relaxed) + 1;
        if finished.is_multiple_of(250) || finished == self.jobs.len() {
            eprintln!("tia: {finished}/{} tests", self.jobs.len());
        }
        Ok(())
    }
}

fn serial_binaries(config: &serde_json::Value) -> Result<globset::GlobSet> {
    let mut builder = globset::GlobSetBuilder::new();
    for pattern in config["serial"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
    {
        builder.add(globset::Glob::new(pattern)?);
    }
    Ok(builder.build()?)
}

fn covered_per_job(
    tools: &Tools,
    jobs: &[Job],
    profiles: &Path,
    function_ids: &HashMap<String, u32>,
    workers: usize,
) -> Result<Vec<Vec<u32>>> {
    let next = AtomicUsize::new(0);
    let results = Mutex::new(vec![Vec::new(); jobs.len()]);
    let errors = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers.max(1) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= jobs.len() {
                        break;
                    }
                    let dir = profiles.join(index.to_string());
                    match covered_in(tools, &dir, function_ids) {
                        Ok(ids) => results.lock().unwrap()[index] = ids,
                        Err(error) => errors.lock().unwrap().push(error),
                    }
                }
            });
        }
    });
    if let Some(error) = errors.into_inner().unwrap().pop() {
        return Err(error);
    }
    Ok(results.into_inner().unwrap())
}

fn covered_in(tools: &Tools, dir: &Path, function_ids: &HashMap<String, u32>) -> Result<Vec<u32>> {
    let raw = profraws(dir);
    let profile = match raw.as_slice() {
        [] => return Ok(Vec::new()),
        [single] => single.clone(),
        many => {
            let merged = dir.join("merged.profdata");
            tools.merge(many, &merged)?;
            merged
        }
    };
    let mut ids: Vec<u32> = tools
        .covered_functions(&profile)?
        .iter()
        .filter_map(|name| function_ids.get(name).copied())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

fn profraws(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|path| path.extension().is_some_and(|ext| ext == "profraw"))
                .collect()
        })
        .unwrap_or_default()
}

fn stray_profiles(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                if !matches!(name.as_ref(), "target" | ".git" | "node_modules") {
                    stack.push(path);
                }
            } else if name.starts_with("default") && name.ends_with(".profraw") {
                found.push(path);
            }
        }
    }
    found
}

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}
