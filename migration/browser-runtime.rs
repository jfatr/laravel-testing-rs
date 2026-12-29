
type Tried = std::thread::Result<Result<Option<Value>>>;

/// A part of a try that holds the page: `Some` is what its return gives.
async fn try_page(future: impl std::future::Future<Output = Result<Option<Value>>>) -> Tried {
    catch_case(future).await
}

/// Splits what a page or a check said from the exceptions that PHP has already. What neither of them says is no
/// exception of PHP, and no catch may take it.
fn page_failure(tried: Tried) -> Result<(Tried, Option<Value>)> {
    let tried = tried.or_else(|payload| raised(payload).map(Err));
    let message = match &tried {
        Ok(Err(error)) if error.is::<ServiceException>() => return Ok((tried, None)),
        Ok(Err(error)) => {
            let is_of_page = error.is::<laravel_testing::direct::Error>()
                || error.is::<laravel_testing::laravel_browser::playwright_rs::Error>();
            is_of_page.then(|| error.to_string())
        }
        Err(payload) => payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|text| (*text).to_owned()))
            // A step that the engine cannot run fails the test, whatever encloses it.
            .filter(|message| !message.contains("the direct engine d") && !message.contains("the direct engine l")),
        Ok(Ok(_)) => return Ok((tried, None)),
    };
    match message {
        Some(message) => Ok((Ok(Ok(None)), Some(text(&message)))),
        None => match tried {
            Ok(result) => Err(result.err().unwrap_or_else(|| "a try without a result".into())),
            Err(panic) => std::panic::resume_unwind(panic),
        },
    }
}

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
        Self::spawn(Some(directory), bindings, command)
    }

    /// The PHP process of a case that serves its own application. Its bootstrap reads the test's file.
    fn served(directory: CaseDirectory, file: &str) -> Result<Self> {
        let bindings = directory.0.join("bindings.php");
        let mut command = Command::new("php");
        command.env("UNIT_TEST_FILE", file);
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
