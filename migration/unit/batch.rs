// A fixed number of threads consume independent cases. Each case constructs
// its own Application; only acknowledged Octane channels survive a case.
#[cfg(not(test))]
fn run_batch(cases: &[(&str, fn() -> Result<()>)]) -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut threads = 1;
    let mut list = false;
    for arg in std::env::args().skip(1) {
        if let Some(value) = arg.strip_prefix("--test-threads=") {
            threads = value.parse::<usize>()?;
        } else if arg == "--list" {
            list = true;
        } else {
            return Err(
                format!("unsupported option {arg}; use rustc --test for libtest options").into(),
            );
        }
    }
    if list {
        for (name, _) in cases {
            println!("{name}: test");
        }
        return Ok(());
    }
    if threads == 0 || cases.is_empty() {
        return Err("expected at least one worker and one case".into());
    }
    let started = std::time::Instant::now();
    let next = AtomicUsize::new(0);
    let failures = AtomicUsize::new(0);
    let skips = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads.min(cases.len()) {
            scope.spawn(|| {
                while let Some(&(name, test)) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match std::panic::catch_unwind(test) {
                        Ok(Ok(())) => continue,
                        Ok(Err(err)) if err.is::<Skipped>() => {
                            eprintln!("{name}: {err}");
                            skips.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                        Ok(Err(err)) => eprintln!("{name}: {err}"),
                        Err(_) => eprintln!("{name}: assertion panicked"),
                    }
                    failures.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    let failed = failures.into_inner();
    let skipped = skips.into_inner();
    let ignored = if skipped == 0 {
        String::new()
    } else {
        format!(" {skipped} skipped;")
    };
    let status = if failed == 0 { "ok" } else { "FAILED" };
    println!(
        "test result: {status}. {} passed; {failed} failed;{ignored} finished in {:.4}s",
        cases.len() - failed - skipped,
        started.elapsed().as_secs_f64()
    );
    if failed != 0 {
        return Err("batch failed".into());
    }
    Ok(())
}
