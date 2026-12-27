#[cfg(not(test))]
thread_local! {
    // The place and the message of the case's failed assertion.
    static FAILED_AT: std::cell::Cell<Option<String>> = const { std::cell::Cell::new(None) };
    static ASSERTION: std::cell::Cell<Option<String>> = const { std::cell::Cell::new(None) };
}

// A fixed number of threads consume independent cases. Each case constructs
// its own Application; only acknowledged Octane channels survive a case.
#[cfg(not(test))]
pub fn run_batch(cases: &[(&'static str, fn() -> Result<()>)], inactive: &[&str]) -> Result<()> {
    let cases: Vec<_> = cases.iter().map(|&(name, test)| (name, false, test)).collect();
    run_batch_with(&cases, inactive, |error| error.to_string())
}

// A strict file needs the flag set for each case, even after a previous case panics.
#[cfg(not(test))]
pub fn run_suite_batch(cases: &[(&'static str, bool, fn() -> Result<()>)], inactive: &[&str]) -> Result<()> {
    if std::env::var("UNIT_SUITE_DETAILS").as_deref() == Ok("1") {
        run_batch_with(cases, inactive, suite_failure)
    } else {
        run_batch_with(cases, inactive, |error| error.to_string())
    }
}

#[cfg(not(test))]
fn run_batch_with(
    cases: &[(&'static str, bool, fn() -> Result<()>)],
    inactive: &[&str],
    describe: fn(&(dyn std::error::Error + 'static)) -> String,
) -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut threads = 1;
    let mut list = false;
    let mut exact = false;
    let mut selected = std::collections::BTreeSet::new();
    for arg in std::env::args().skip(1) {
        if let Some(value) = arg.strip_prefix("--test-threads=") {
            threads = value.parse::<usize>()?;
        } else if arg == "--exact" && !exact {
            exact = true;
        } else if exact && arg.starts_with("case_") {
            if !selected.insert(arg) {
                return Err("duplicate case selection".into());
            }
        } else if arg == "--list" {
            list = true;
        } else {
            return Err(
                format!("unsupported option {arg}; use rustc --test for libtest options").into(),
            );
        }
    }
    // A Feature group can share a binary with Unit or isolated PHP cases.
    // Reject stale names before starting any application.
    let subset;
    let (cases, inactive) = if exact {
        subset = cases
            .iter()
            .copied()
            .filter(|(name, _, _)| selected.contains(*name))
            .collect::<Vec<_>>();
        if list || subset.is_empty() || subset.len() != selected.len() {
            return Err("expected a nonempty selection of known active cases".into());
        }
        (subset.as_slice(), &[][..])
    } else {
        (cases, inactive)
    };
    if list {
        for name in inactive {
            println!("{name}: test");
        }
        for (name, _, _) in cases {
            println!("{name}: test");
        }
        return Ok(());
    }
    for name in inactive {
        println!("test {name} ... ignored");
    }
    if threads == 0 || (cases.is_empty() && inactive.is_empty()) {
        return Err("expected at least one worker and one case".into());
    }
    // Durations can change priority only. Always derive a full permutation
    // locally, keeping declaration order for equal durations.
    let mut order: Vec<_> = (0..cases.len()).collect();
    if let Some(path) = std::env::var_os("UNIT_CASE_ORDER") {
        // Exactly these cases, one per line, in this order.
        let places: std::collections::HashMap<_, _> =
            cases.iter().enumerate().map(|(index, (name, _, _))| (*name, index)).collect();
        let mut left: std::collections::HashSet<_> = order.drain(..).collect();
        for name in std::fs::read_to_string(path)?.lines() {
            let index = *places.get(name).ok_or_else(|| format!("unknown case {name} in the order"))?;
            if !left.remove(&index) {
                return Err(format!("{name} is twice in the order").into());
            }
            order.push(index);
        }
    } else if let Ok(raw) = std::env::var("UNIT_CASE_MILLIS") {
        let millis = raw
            .split(',')
            .map(str::parse::<u64>)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if millis.len() != cases.len() {
            return Err("expected one duration for every active case".into());
        }
        order.sort_by_key(|&index| std::cmp::Reverse(millis[index]));
    }
    let report = std::env::var_os("UNIT_REPORT_CASES").is_some();
    // A suite's queue is fresh for each run. Only this binary writes its batch's
    // verdicts. The human log also contains arbitrary PHP and assertion text.
    let results = if let (true, Some(queue)) = (report, std::env::var_os("UNIT_SUITE_QUEUE")) {
        let batch: usize = std::env::var("UNIT_OCTANE_SUITE")?.parse()?;
        let path = std::path::PathBuf::from(queue).join(format!("{batch}.results"));
        Some(std::sync::Mutex::new(std::fs::File::create_new(path)?))
    } else {
        None
    };
    if report {
        // The report of a case has its failed assertion: do not print it apart as well.
        let print = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if CASE.get().is_empty() {
                return print(info);
            }
            let at = THROWN_AT.get().or_else(|| info.location());
            FAILED_AT.set(at.map(|at| format!("{}:{}", at.file(), at.line())));
            let payload = info.payload();
            let message = payload.downcast_ref::<String>().map(String::as_str);
            let message = message.or_else(|| payload.downcast_ref::<&str>().copied());
            ASSERTION.set(Some(message.unwrap_or("assertion panicked").to_string()));
        }));
    }
    #[cfg(unix)]
    if let Some(pool) = std::env::var("UNIT_OCTANE_POOL").ok().and_then(|pool| pool.parse::<u32>().ok()) {
        // This process has the sockets of its pool too: without it, a case would wait on them for ever.
        std::thread::spawn(move || {
            while std::os::unix::process::parent_id() == pool {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            eprintln!("The pool of this batch has ended");
            std::process::exit(1);
        });
    }
    let started = std::time::Instant::now();
    let next = AtomicUsize::new(0);
    let skipped = AtomicUsize::new(inactive.len());
    let failures = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads.min(order.len()) {
            scope.spawn(|| {
                while let Some(&index) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (name, strict, test) = cases[index];
                    CASE.set(name);
                    ASSERTED.set(0);
                    STRICT.set(strict);
                    RESPONSES.with_borrow_mut(std::collections::HashMap::clear);
                    SOURCE_TOKENS.with_borrow_mut(std::collections::HashMap::clear);
                    WAITED.set(std::time::Duration::ZERO);
                    PLACE.set(None);
                    FAILED_AT.set(None);
                    ASSERTION.set(None);
                    let start = std::time::Instant::now();
                    // A raised step error is the case's error, as a returned one.
                    let outcome = std::panic::catch_unwind(test).or_else(|payload| raised(payload).map(Err));
                    let outcome = match outcome {
                        Ok(Err(err)) if err.is::<Skipped>() => std::panic::catch_unwind(end_skipped)
                            .or_else(|payload| raised(payload).map(Err))
                            .map(|end| end.and(Err(err))),
                        outcome => {
                            SKIPPED.take();
                            outcome
                        }
                    };
                    if report {
                        let status = match &outcome {
                            Ok(Ok(())) => "PASS",
                            Ok(Err(err)) if err.is::<Skipped>() => "SKIP",
                            _ => "FAIL",
                        };
                        // PHP workers also write profiles to stderr. Emit one complete line.
                        let mut line =
                            format!("{status} {name} {:.6}\n", start.elapsed().saturating_sub(WAITED.get()).as_secs_f64());
                        let verdict = line.len();
                        let mut location = None;
                        // Where and why, in the same write: the cases of other threads end meanwhile.
                        if status == "FAIL" {
                            let (at, message) = match &outcome {
                                Ok(Err(err)) => (PLACE.get().map(|at| format!("{}:{}", at.file(), at.line())), describe(err.as_ref())),
                                _ => (FAILED_AT.take(), ASSERTION.take().unwrap_or_else(|| "assertion panicked".into())),
                            };
                            if let Some(at) = at {
                                if !at.contains(['\n', '\r']) {
                                    location = Some(format!("{}\tAT {at}\n", line.trim_end()));
                                }
                                line.push_str(&format!("AT {at}\n"));
                            }
                            line.push_str(&format!("{name}: {message}\n"));
                        }
                        if let Some(file) = &results {
                            let record = location.as_deref().unwrap_or(&line[..verdict]);
                            file.lock().unwrap().write_all(record.as_bytes()).expect("Cannot record case result");
                        }
                        eprint!("{line}");
                    }
                    match outcome {
                        Ok(Ok(())) => continue,
                        Ok(Err(err)) if err.is::<Skipped>() => {
                            skipped.fetch_add(1, Ordering::Relaxed);
                            println!("test {name} ... {err}");
                            continue;
                        }
                        _ if report => {}
                        Ok(Err(err)) => {
                            // One write: PHP and the browser share this descriptor.
                            let line = format!("{name}: {err}\n");
                            eprint!("{line}");
                        }
                        Err(_) => eprintln!("{name}: assertion panicked"),
                    }
                    failures.fetch_add(1, Ordering::Relaxed);
                }
                retire_worker();
            });
        }
    });
    let ignored = skipped.into_inner();
    let failed = failures.into_inner();
    let status = if failed == 0 { "ok" } else { "FAILED" };
    if ignored > 0 {
        println!("{ignored} ignored");
    }
    println!(
        "test result: {status}. {} passed; {failed} failed; finished in {:.4}s",
        order.len() + inactive.len() - failed - ignored,
        started.elapsed().as_secs_f64()
    );
    if failed != 0 {
        return Err("batch failed".into());
    }
    Ok(())
}
