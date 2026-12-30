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

/// `expect(fn () => $this->signIn($page))->toThrow(SignInFailed::class, $message)`: what a method of the test threw.
fn browser_thrown(tried: std::thread::Result<Result<()>>, class: &str, message: Option<String>) -> Result<()> {
    let tried = tried.or_else(|payload| raised(payload).map(Err));
    let error = match tried {
        Ok(Ok(())) => return Err(format!("expected {class} to be thrown").into()),
        Ok(Err(error)) => error.downcast::<ServiceException>()?,
        Err(panic) => std::panic::resume_unwind(panic),
    };
    if !error.classes.check("toContain", &text(class))? {
        return Err(format!("expected {class} to be thrown, not {error}").into());
    }
    match message {
        Some(message) if !error.message.check("toContain", &text(&message))? => {
            Err(format!("expected an exception that says {message:?}, not {error}").into())
        }
        _ => Ok(()),
    }
}
