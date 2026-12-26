// `suite watch`: `suite test` again each time a file changes. While it waits, what the next run needs
// besides the change is ready: PHP with the application booted and the databases prepared, the
// translator with its code read, and the compiler chosen.
use super::*;
use std::time::{Duration, SystemTime};

/// An application can keep the time at which it booted, such as `now()` in its configuration.
const FRESH: Duration = Duration::from_secs(10 * 60);
const PAUSE: Duration = Duration::from_millis(10);
static STOPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The files of the application that people write, each with what a change to it changes.
type Files = BTreeMap<PathBuf, (Option<SystemTime>, u64)>;

pub fn main(o: Options) -> Result<()> {
    ensure!(
        !o.failed && !o.tia_record && o.changed.is_none() && o.shard.is_none() && o.retries == 0,
        "watch goes with test files and folders, --config, --workers, --jobs, --timeout, --tia and --tia-map"
    );
    // The first run is the whole selection. Without one, it waits for a change.
    let mut last = Suite::load(&o.config_path)?.select(&o.only)?;
    let mut seen = Files::new();
    // Ctrl-C ends the processes that wait, and with them their folders.
    std::thread::spawn(|| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        if runtime.is_ok_and(|runtime| runtime.block_on(tokio::signal::ctrl_c()).is_ok()) {
            STOPPED.store(true, Ordering::SeqCst);
        }
    });
    if !last.is_empty() {
        let suite = load(&o)?;
        seen = files(&suite, &o.config_path)?;
        run(suite, options(&o, last.clone(), None));
    }
    while !STOPPED.load(Ordering::SeqCst) {
        // Before anything boots: a later change can be missing in what boots now.
        let suite = load(&o)?;
        let before = files(&suite, &o.config_path)?;
        if seen.is_empty() {
            seen.clone_from(&before);
        }
        // The person is probably still working on the same tests.
        let mut likely: Vec<String> = last.iter().filter(|path| is_test(path)).cloned().collect();
        likely.truncate(3);
        let booted = Instant::now();
        boot(&suite, &o, usize::MAX, SHORT_MILLIS - 1, usize::MAX)?;
        *suite.translator.lock().unwrap() = Translator::start(&suite, &likely).ok();
        println!("Waiting for changes");
        let (changed, run_files) = loop {
            let Some(changed) = wait(&suite, &o.config_path, &likely, &mut seen)? else {
                return Ok(());
            };
            let mut files = to_run(&changed, &o, &last);
            // A deleted test has nothing to run.
            files.retain(|path| o.tia || suite.root.join(path).exists());
            if !files.is_empty() {
                break (changed, files);
            }
            println!(
                "Changed {}: select the tests to run with it, or use --tia",
                changed.join(", ")
            );
        };
        println!("Changed {}", changed.join(", "));
        // A change to something else than a test can be in what has already booted.
        let tests_only = differences(&suite, &before, &seen)
            .iter()
            .all(|path| is_test(path));
        if !tests_only || booted.elapsed() > FRESH {
            drop(suite.booted.lock().unwrap().take());
            drop(suite.translator.lock().unwrap().take());
        }
        let list = o.tia.then(|| suite.generated.path().join("changed"));
        if let Some(list) = &list {
            fs::write(list, changed.join("\n"))?;
        } else {
            last.clone_from(&run_files);
        }
        let run_files = if o.tia { o.only.clone() } else { run_files };
        run(suite, options(&o, run_files, list));
    }
    Ok(())
}

fn load(o: &Options) -> Result<Suite> {
    let mut suite = Suite::load(&o.config_path)?;
    let folder = suite.base.join(".laravel-test/classes");
    fs::create_dir_all(&folder)?;
    suite.classes = Some(folder);
    Ok(suite)
}

fn options(o: &Options, only: Vec<String>, changed: Option<PathBuf>) -> Options {
    Options {
        phase: "test".into(),
        only,
        tia: changed.is_some(),
        changed,
        ..o.clone()
    }
}

// What a run says of a mistake is for the person who is changing the files, and does not end the watch.
fn run(mut suite: Suite, o: Options) {
    if let Err(error) = phase(&mut suite, o) {
        eprintln!("Error: {error:?}");
    }
}

// The test files to run after a change. One in tests runs those tests. Another one, the selected
// tests or, without any, those of the last run. With --tia, the runner looks for them.
fn to_run(changed: &[String], o: &Options, last: &[String]) -> Vec<String> {
    if o.tia {
        return changed.to_vec();
    }
    if changed.iter().all(|path| is_test(path)) {
        return changed
            .iter()
            .filter(|path| source::selected(&o.only, path))
            .cloned()
            .collect();
    }
    if o.only.is_empty() { last } else { &o.only }.to_vec()
}

// The files that change, relative to the application, once they stop changing. None: it has to end.
fn wait(
    suite: &Suite,
    config: &Path,
    likely: &[String],
    seen: &mut Files,
) -> Result<Option<Vec<String>>> {
    let likely: Vec<PathBuf> = likely.iter().map(|path| suite.root.join(path)).collect();
    // A large application takes a while to look at: this is at most an eighth of a core. The likely files
    // are looked at more often.
    let mut whole = Instant::now();
    while !STOPPED.load(Ordering::SeqCst) {
        let one = likely
            .iter()
            .any(|path| state(path) != seen.get(path).copied());
        if !one && whole > Instant::now() {
            std::thread::sleep(PAUSE);
            continue;
        }
        let started = Instant::now();
        let mut now = files(suite, config)?;
        whole = Instant::now() + started.elapsed() * 8;
        if *seen == now {
            continue;
        }
        // An editor can write several files, or one in two steps.
        loop {
            std::thread::sleep(PAUSE);
            let next = files(suite, config)?;
            if next == now {
                break;
            }
            now = next;
        }
        let mut changed = differences(suite, seen, &now);
        *seen = now;
        // What the application and its tests write.
        if !changed.iter().all(|path| is_test(path)) {
            let ignored = ignored(&suite.root, &changed);
            changed.retain(|path| !ignored.contains(path));
        }
        if !changed.is_empty() {
            return Ok(Some(changed));
        }
    }
    Ok(None)
}

// None when there is no such file.
fn state(path: &Path) -> Option<(Option<SystemTime>, u64)> {
    let meta = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
    Some((meta.modified().ok(), meta.len()))
}

fn differences(suite: &Suite, old: &Files, new: &Files) -> Vec<String> {
    let mut paths: BTreeSet<&PathBuf> = old
        .iter()
        .filter(|(path, state)| new.get(*path) != Some(state))
        .map(|(path, _)| path)
        .collect();
    paths.extend(new.keys().filter(|path| !old.contains_key(*path)));
    paths
        .into_iter()
        .map(|path| {
            let path = path.strip_prefix(&suite.root).unwrap_or(path);
            path.to_string_lossy().into_owned()
        })
        .collect()
}

// Those that git ignores: what the application and its tests write. Not .env, which it ignores too.
fn ignored(root: &Path, paths: &[String]) -> BTreeSet<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", "core.quotePath=false", "check-ignore", "--"])
        .args(paths)
        .stderr(Stdio::null())
        .output();
    let output = output.map(|output| output.stdout).unwrap_or_default();
    String::from_utf8_lossy(&output)
        .lines()
        .filter(|path| !path.starts_with(".env"))
        .map(str::to_string)
        .collect()
}

fn files(suite: &Suite, config: &Path) -> Result<Files> {
    // What the runner itself writes, when it is inside the application.
    let mut own = vec![suite.tests.clone(), suite.base.join(".laravel-test")];
    if let Some(map) = suite.map() {
        own.extend([Answers::path(&map), map.with_file_name(EXCLUDED), map]);
    }
    let mut files = Files::new();
    let mut folders = vec![suite.root.clone()];
    while let Some(folder) = folders.pop() {
        // It can go away meanwhile.
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let top = folder == suite.root;
            if own.contains(&path)
                || name.starts_with('.') && !(top && name.starts_with(".env"))
                || name.ends_with('~')
                || top && matches!(&*name, "vendor" | "node_modules" | "storage" | "public")
                || name == "cache" && folder.ends_with("bootstrap")
            {
                continue;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(path),
                Ok(_) => {
                    if let Some(state) = state(&path) {
                        files.insert(path, state);
                    }
                }
                Err(_) => {}
            }
        }
    }
    let hooks = suite.config.hooks.as_ref().map(|path| suite.resolve(path));
    for path in hooks.into_iter().chain([config.to_path_buf()]) {
        if let Some(state) = state(&path) {
            files.insert(path.canonicalize()?, state);
        }
    }
    Ok(files)
}
