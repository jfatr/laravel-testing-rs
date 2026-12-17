use anyhow::{Result, anyhow};
use std::time::Instant;

pub fn timed<T>(start: impl FnOnce() -> Result<T>) -> Result<(T, f64)> {
    let now = Instant::now();
    Ok((start()?, now.elapsed().as_secs_f64()))
}

// Join both starters even when one fails. A successful resource is dropped
// before returning an error, so no child outlives a failed startup.
pub fn together<B: Send, P>(
    browser: impl FnOnce() -> Result<B> + Send,
    pool: impl FnOnce() -> Result<P>,
) -> Result<(B, P)> {
    std::thread::scope(|scope| {
        let handle = std::thread::Builder::new()
            .name("browser-start".into())
            .spawn_scoped(scope, browser)?;
        let pool = pool();
        let browser = handle
            .join()
            .map_err(|_| anyhow!("browser startup panicked"))?;
        match (browser, pool) {
            (Err(b), Err(p)) => Err(anyhow!("browser startup: {b:#}, pool startup: {p:#}")),
            (b, p) => Ok((b?, p?)),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    };
    use std::time::Duration;

    #[test]
    fn both_starters_make_progress_before_either_returns() {
        let (ready, wait) = mpsc::channel();
        let (ack, receive) = mpsc::channel();
        let (b, p) = together(
            move || {
                ready.send(())?;
                receive.recv_timeout(Duration::from_secs(3))?;
                Ok("browser")
            },
            || {
                wait.recv_timeout(Duration::from_secs(3))?;
                ack.send(())?;
                Ok("pool")
            },
        )
        .unwrap();
        assert_eq!((b, p), ("browser", "pool"));
    }

    struct Resource<'a>(&'a AtomicUsize);
    impl Drop for Resource<'_> {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn startup_errors_release_the_other_resource() {
        let drops = AtomicUsize::new(0);
        let ok = || Ok(Resource(&drops));
        let fail = || Err::<(), _>(anyhow!("failed"));
        assert!(together(fail, ok).is_err());
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        assert!(together(ok, fail).is_err());
        assert_eq!(drops.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn both_errors_reach_the_caller() {
        let error = together::<(), ()>(
            || Err(anyhow!("launch failed")),
            || Err(anyhow!("pool failed")),
        )
        .unwrap_err();
        assert!(error.to_string().contains("launch failed"));
        assert!(error.to_string().contains("pool failed"));
    }
}
