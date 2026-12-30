
// Drop the main future (and release its borrows) before running afterEach.
async fn catch_case<T>(
    future: impl std::future::Future<Output = Result<T>>,
) -> std::thread::Result<Result<T>> {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::task::Poll;
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|cx| match catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(cx))) {
        Ok(Poll::Pending) => Poll::Pending,
        Ok(Poll::Ready(result)) => Poll::Ready(Ok(result)),
        Err(error) => Poll::Ready(Err(error)),
    }).await
}

impl Application {
    fn browser(directory: CaseDirectory, fixture: &std::path::Path) -> Result<Self> {
        let bindings = directory.0.join("bindings.php");
        let mut command = Command::new("php");
        command.env("LARAVEL_TEST_EFFECTS", fixture.join("effects.jsonl"));
        let _alone = laravel_testing::starting();
        Self::spawn(Some(directory), bindings, command)
    }

    /// The PHP process of a case that serves its own application. Its bootstrap reads the test's file.
    fn served(directory: CaseDirectory, file: &str) -> Result<Self> {
        let bindings = directory.0.join("bindings.php");
        let mut command = Command::new("php");
        command.env("UNIT_TEST_FILE", file);
        SAYS_MESSAGES.set(true);
        let _alone = laravel_testing::starting();
        Self::spawn(Some(directory), bindings, command)
    }
}

fn role_inputs(email: &Value, modules: Value) -> Result<(Option<&str>, Vec<String>)> {
    let email = match email {
        Null => None,
        Text(bytes) => Some(std::str::from_utf8(bytes)?),
        _ => return Err("invalid role email".into()),
    };
    if !modules.is_list() {
        return Err("invalid role module list".into());
    }
    let Array(entries) = modules else { return Err("invalid role modules".into()); };
    let names = entries.into_iter().map(|(_, item)| {
        let Text(bytes) = item else { return Err("invalid role module".into()); };
        Ok(String::from_utf8(bytes)?)
    }).collect::<Result<_>>()?;
    Ok((email, names))
}
