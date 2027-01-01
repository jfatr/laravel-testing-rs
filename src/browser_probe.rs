// Playwright 1.65 maps interrupted isVisible and queryCount calls to false
// and zero. evalOnSelectorAll propagates the error to the caller.
use super::browser::wait_limit;
use laravel_browser::playwright_rs::{
    Error, Result,
    protocol::{Locator, Page, WaitForOptions, WaitForState},
};
use std::time::Duration;
use tokio::time::Instant;

const INTERVAL: Duration = Duration::from_millis(10);
const COUNT: &str = "els => els.length";

// A single attempt never owns a retry budget. Pending reads have no truth
// value: the surrounding predicate decides whether to retry or try another arm.
fn sample<T>(
    read: impl Future<Output = Result<Option<T>>>,
) -> impl Future<Output = Result<Option<T>>> {
    // A selector probe can contain multiple protocol futures. Keep those
    // out of the stack frame of each step in a long generated test.
    let read = Box::pin(read);
    async move {
        match tokio::time::timeout(wait_limit(), read).await {
            Err(_) => Err(Error::Timeout(format!(
                "browser read exceeded {} ms",
                wait_limit().as_millis()
            ))),
            Ok(Err(error))
                if error
                    .to_string()
                    .contains("Execution context was destroyed") =>
            {
                Ok(None)
            }
            Ok(result) => result,
        }
    }
}

// The PHP clock gates the next iteration, never an in-flight browser read.
async fn retry_after(deadline: Instant, delay: Duration) -> bool {
    if Instant::now() >= deadline {
        return false;
    }
    tokio::time::sleep(delay.min(deadline.saturating_duration_since(Instant::now()))).await;
    Instant::now() < deadline
}

async fn poll_samples<F: Future<Output = Result<Option<bool>>>>(
    visible: bool,
    limit: Duration,
    delay: Duration,
    read: impl Fn() -> F,
) -> Result<bool> {
    let deadline = Instant::now() + limit;
    loop {
        let current = sample(read()).await?;
        if current == Some(visible) || !retry_after(deadline, delay).await {
            if let Some(value) = current {
                return Ok(value);
            }
            // Navigation interrupted the last sample. Resolve that read,
            // without extending the wait for the requested state.
            return tokio::time::timeout(wait_limit(), async {
                loop {
                    if let Some(value) = sample(read()).await? {
                        return Ok(value);
                    }
                    tokio::time::sleep(INTERVAL).await;
                }
            })
            .await
            .map_err(|_| {
                Error::Timeout("navigation interrupted visibility reads for the whole limit".into())
            })?;
        }
    }
}

async fn confirmed<T, F: Future<Output = Result<Option<T>>>>(
    locator: &Locator,
    limit: Duration,
    read: impl Fn() -> F,
) -> Result<T> {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(value) = sample(read()).await? {
            return Ok(value);
        }
        if !retry_after(deadline, INTERVAL).await {
            return Err(Error::AssertionTimeout(format!(
                "navigation interrupted the read of {} within {limit:?}",
                locator.selector()
            )));
        }
    }
}

// evalOnSelectorAll can build an empty array in a replacement document.
// Capture the document before selection and compare in the callback. For
// frame selectors an empty array is evaluated in the parent, so bracket
// the read with the target frame's root instead.
fn frame_root(locator: &Locator) -> Result<Option<Locator>> {
    let Some((path, tail)) = locator
        .selector()
        .rsplit_once("internal:control=enter-frame")
    else {
        return Ok(None);
    };
    if !path.trim_end().ends_with(">>") || !tail.trim_start().starts_with(">>") {
        return Ok(None);
    }
    Ok(Some(locator.page()?.locator(format!(
        "{path}internal:control=enter-frame >> css=:root"
    ))))
}

async fn frame_document(root: &Locator) -> Result<String> {
    root.evaluate_all("() => String(performance.timeOrigin)", None::<()>)
        .await
}

async fn measure(locator: &Locator, expression: &str) -> Result<Option<usize>> {
    if let Some(root) = frame_root(locator)? {
        let before = frame_document(&root).await?;
        let value = locator.evaluate_all::<usize, ()>(expression, None).await?;
        let after = frame_document(&root).await?;
        return Ok((before == after).then_some(value));
    }
    let before = locator
        .evaluate_all::<String, ()>("() => String(performance.timeOrigin)", None)
        .await?;
    measured_in(locator, expression, &before).await
}

async fn measured_in(locator: &Locator, expression: &str, before: &str) -> Result<Option<usize>> {
    let script =
        format!("async els => [await ({expression})(els), String(performance.timeOrigin)]");
    let (value, after) = locator
        .evaluate_all::<(usize, String), ()>(&script, None)
        .await?;
    Ok((before == after).then_some(value))
}

/// Whether an entry of a list of the driver is so. It drops the first 20 when it passes 200, so a list from
/// which some are gone has 181 or more: none is then not known. None for what is no list.
fn any_entry(
    list: &serde_json::Value,
    is_so: impl Fn(&serde_json::Value) -> bool,
) -> Option<Option<bool>> {
    let list = list.as_array()?;
    Some(if list.iter().any(is_so) {
        Some(true)
    } else {
        (list.len() <= 180).then_some(false)
    })
}

async fn read_count(locator: &Locator, expression: &str, limit: Duration) -> Result<usize> {
    confirmed(locator, limit, || measure(locator, expression)).await
}

impl crate::TestApp {
    /// Count a generated locator on the browser executor, including genuine zeroes.
    #[doc(hidden)]
    pub async fn locator_count(locator: &Locator) -> Result<usize> {
        read_count(locator, COUNT, wait_limit()).await
    }

    /// Whether the page called `console.log`, and whether an error of it went uncaught. None for what the
    /// driver cannot know any more.
    ///
    /// The lists of playwright-rs can miss the latest events: it handles each in a task of its own.
    /// The driver writes them down itself, before it answers the navigation or script they came with.
    #[doc(hidden)]
    pub async fn first_document_signals(tab: &Page) -> Result<(Option<bool>, Option<bool>)> {
        use laravel_browser::playwright_rs::server::channel_owner::ChannelOwner;
        let all = serde_json::json!({"filter": "all"});
        let messages: serde_json::Value = tab.channel().send("consoleMessages", &all).await?;
        let errors: serde_json::Value = tab.channel().send("pageErrors", &all).await?;
        let lacks = |key: &str| Error::ProtocolError(format!("the driver sent no {key}"));
        Ok((
            any_entry(&messages["messages"], |entry| entry["type"] == "log")
                .ok_or_else(|| lacks("messages"))?,
            any_entry(&errors["errors"], |_| true).ok_or_else(|| lacks("errors"))?,
        ))
    }

    /// Whether one of the matches has the focus, also inside a shadow root.
    #[doc(hidden)]
    pub async fn locator_focused(locator: &Locator) -> Result<bool> {
        let some =
            "elements => elements.some(element => element.getRootNode().activeElement === element)";
        locator.evaluate_all::<bool, ()>(some, None).await
    }

    #[doc(hidden)]
    pub async fn locator_indeterminate(locator: &Locator) -> Result<bool> {
        let read = "el => el.indeterminate === true && !el.checked";
        locator.evaluate::<bool, ()>(read, None).await
    }

    /// Resolve id before name in one snapshot. An absent id alone must
    /// never delay a name or exact text match during loading.
    #[doc(hidden)]
    pub async fn field_locator(tab: &Page, name: &str) -> Result<Locator> {
        let literal = serde_json::Value::String(name.into());
        let fields = tab.locator(format!("[id={literal}], [name={literal}]"));
        let text = tab.get_by_text(name, true);
        let choose = format!(
            r#"els => {{
            const key = {literal};
            if (els.some(el => el.getAttribute('id') === key)) return 1;
            if (els.some(el => el.getAttribute('name') === key)) return 2;
            return els.length ? 3 : 0;
        }}"#
        );
        Ok(
            match read_count(&fields.or_(&text), &choose, wait_limit()).await? {
                1 => tab.locator(format!("[id={literal}]")),
                2 => tab.locator(format!("[name={literal}]")),
                _ => text,
            },
        )
    }

    /// Keep strict matching except where the caller already selected one match.
    #[doc(hidden)]
    pub async fn locator_visible(locator: &Locator) -> Result<bool> {
        confirmed(locator, wait_limit(), || Self::visibility_once(locator)).await
    }

    async fn visibility_once(locator: &Locator) -> Result<Option<bool>> {
        let selector = locator.selector();
        if let Some(root) = frame_root(locator)? {
            // The filter omits enclosing frame visibility. Confirm false
            // with a frame-aware hidden wait in the same document.
            let before = frame_document(&root).await?;
            let visible = if locator.is_visible().await? {
                true
            } else {
                match locator
                    .wait_for(
                        WaitForOptions::builder()
                            .state(WaitForState::Hidden)
                            .timeout(250.0)
                            .build(),
                    )
                    .await
                {
                    Ok(()) => false,
                    Err(Error::Timeout(_)) => true,
                    Err(error) => return Err(error),
                }
            };
            let after = frame_document(&root).await?;
            return Ok((before == after).then_some(visible));
        }
        let (before, count) = locator
            .evaluate_all::<(String, usize), ()>(
                "els => [String(performance.timeOrigin), els.length]",
                None,
            )
            .await?;
        let first = selector.ends_with(" >> nth=0");
        if !first && count > 1 {
            return Err(Error::ProtocolError(format!(
                "strict mode violation: {selector} resolved to {count} elements"
            )));
        }
        Ok(measured_in(&locator.visible(), COUNT, &before)
            .await?
            .map(|n| n != 0))
    }

    /// Once started, a read has its own five seconds even on the last iteration.
    #[doc(hidden)]
    pub async fn sample_visible(
        &self,
        page: &laravel_browser::Page,
        selector: &str,
    ) -> Result<Option<bool>> {
        let first = page.playwright().locator(selector).first();
        laravel_browser::run(async move { sample(Self::visibility_once(&first)).await }).await
    }

    #[doc(hidden)]
    pub async fn sample_count(
        &self,
        page: &laravel_browser::Page,
        selector: &str,
    ) -> Result<Option<i64>> {
        let locator = page.playwright().locator(selector);
        laravel_browser::run(async move {
            Ok(sample(measure(&locator, COUNT))
                .await?
                .map(|n| n.min(100) as i64))
        })
        .await
    }

    #[doc(hidden)]
    pub async fn sample_enabled(
        &self,
        page: &laravel_browser::Page,
        selector: &str,
    ) -> Result<Option<bool>> {
        let first = page.playwright().locator(selector).first();
        laravel_browser::run(
            async move { sample(async { first.is_enabled().await.map(Some) }).await },
        )
        .await
    }

    /// An interrupted final read cannot establish either visibility or absence.
    #[doc(hidden)]
    pub async fn optional_visibility(
        &self,
        page: &laravel_browser::Page,
        selector: &str,
        timeout_ms: u64,
        interval_ms: u64,
    ) -> Result<bool> {
        let first = page.playwright().locator(selector).first();
        laravel_browser::run(async move {
            poll_samples(
                true,
                Duration::from_millis(timeout_ms),
                Duration::from_millis(interval_ms),
                || Self::visibility_once(&first),
            )
            .await
        })
        .await
    }

    pub(crate) async fn poll_first(
        locator: &Locator,
        visible: bool,
        limit: Duration,
        delay: Duration,
    ) -> bool {
        let first = locator.first();
        poll_samples(visible, limit, delay, || Self::visibility_once(&first))
            .await
            .expect("checking first match")
            == visible
    }

    /// Pest makes one final locator read with its full timeout. A present
    /// control in the wrong state fails that read immediately.
    #[doc(hidden)]
    pub async fn expect_enabled(locator: &Locator, enabled: bool) -> Result<()> {
        let deadline = Instant::now() + wait_limit();
        let mut last = None;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let final_attempt = remaining.is_zero();
            let budget = if final_attempt {
                wait_limit()
            } else {
                remaining
            };
            match tokio::time::timeout(budget, locator.is_enabled()).await {
                Ok(Ok(actual)) if actual == enabled => return Ok(()),
                Ok(Ok(_)) => {
                    last = Some(Error::AssertionTimeout(format!(
                        "expected enabled={enabled} for {}",
                        locator.selector()
                    )))
                }
                Ok(Err(Error::Timeout(_))) if last.is_some() => {}
                Ok(Err(error)) => last = Some(error),
                Err(_) => {}
            }
            if final_attempt {
                return Err(last.unwrap_or_else(|| {
                    Error::Timeout(format!(
                        "enabled state read exceeded {} ms",
                        wait_limit().as_millis()
                    ))
                }));
            }
            tokio::time::sleep(INTERVAL.min(deadline.saturating_duration_since(Instant::now())))
                .await;
        }
    }

    /// Wait for a strict locator to disappear or become hidden.
    #[doc(hidden)]
    pub async fn expect_hidden(locator: &Locator) -> Result<()> {
        let mut last = String::from("still visible or navigation interrupted the read");
        let deadline = Instant::now() + wait_limit();
        loop {
            match sample(Self::visibility_once(locator)).await {
                Ok(Some(false)) => return Ok(()),
                Ok(_) => {}
                Err(error) if error.to_string().contains("strict mode violation") => {
                    last = error.to_string();
                }
                Err(error) => return Err(error),
            }
            if !retry_after(deadline, INTERVAL).await {
                return Err(Error::AssertionTimeout(format!(
                    "expected {} to be hidden within {:?}: {last}",
                    locator.selector(),
                    wait_limit()
                )));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestApp;
    use axum::{Router, response::Html, routing::get};

    #[tokio::test(start_paused = true)]
    async fn interrupted_last_probe_resolves_one_read_without_waiting_for_visibility() {
        let calls = std::cell::Cell::new(0);
        let visible = poll_samples(true, Duration::ZERO, INTERVAL, || async {
            calls.set(calls.get() + 1);
            Ok(match calls.get() {
                1 => None,
                2 => Some(false),
                _ => panic!("a completed hidden read must end the expired poll"),
            })
        })
        .await
        .unwrap();
        assert!(!visible);
        assert_eq!(calls.get(), 2);

        let start = Instant::now();
        let result = poll_samples(true, Duration::ZERO, INTERVAL, || async { Ok(None) }).await;
        assert!(matches!(result, Err(Error::Timeout(_))));
        assert_eq!(start.elapsed(), wait_limit());
    }

    #[tokio::test(start_paused = true)]
    async fn a_frozen_read_is_an_error_even_when_the_poll_has_expired() {
        let stalled = std::future::pending::<Result<Option<bool>>>;
        assert!(matches!(
            poll_samples(true, Duration::ZERO, INTERVAL, stalled).await,
            Err(Error::Timeout(_))
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn the_last_read_decides_even_when_it_outlives_the_poll() {
        let calls = std::cell::Cell::new(0);
        let result = poll_samples(true, Duration::from_millis(50), Duration::ZERO, || async {
            calls.set(calls.get() + 1);
            if calls.get() == 1 {
                return Ok(Some(false));
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
            Ok(Some(true))
        })
        .await
        .unwrap();
        assert!(result);
        assert_eq!(calls.get(), 2);
        for state in [false, true] {
            assert_eq!(
                poll_samples(true, Duration::ZERO, INTERVAL, || async { Ok(Some(state)) })
                    .await
                    .unwrap(),
                state
            );
        }
    }

    #[tokio::test]
    #[ignore = "200 repetitions at each read latency"]
    async fn short_probes_with_delayed_reads() {
        for ms in [0, 30, 150] {
            for _ in 0..200 {
                let probe = |visible| {
                    poll_samples(
                        true,
                        Duration::from_millis(100),
                        Duration::from_millis(20),
                        move || async move {
                            if ms > 0 {
                                tokio::time::sleep(Duration::from_millis(ms)).await;
                            }
                            Ok(Some(visible))
                        },
                    )
                };
                let (hidden, toast) = tokio::join!(probe(false), probe(true));
                assert!(!hidden.unwrap());
                assert!(toast.unwrap());
            }
        }
    }

    #[tokio::test]
    async fn a_pending_image_does_not_delay_completed_negative_reads() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new()
            .route("/", get(|| async { Html("<p>Start</p>") }))
            .route("/slow", get(|| async {
                Html(r#"<p id="done">Done</p><img src="/image"><input name="done"><p hidden class="row">A</p><p class="row">B</p>"#)
            }))
            .route(
                "/image",
                get(|| async {
                    tokio::time::sleep(Duration::from_secs(12)).await;
                    "slow"
                }),
            );
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let browser = laravel_browser::Browse::connect(&url).await;
        let page = browser.visit("/").await;
        laravel_browser::run(async move {
            let tab = page.playwright();
            use laravel_browser::playwright_rs::protocol::{GotoOptions, WaitUntil};
            tab.goto(
                &format!("{url}/slow"),
                Some(GotoOptions::new().wait_until(WaitUntil::DomContentLoaded)),
            )
            .await
            .unwrap();
            assert_eq!(
                tab.evaluate::<(), String>("document.readyState", None)
                    .await
                    .unwrap(),
                "interactive"
            );
            let limit = Duration::from_millis(100);
            let delay = Duration::from_secs(3);
            tokio::time::timeout(Duration::from_secs(2), async {
                let field = TestApp::field_locator(tab, "done").await.unwrap();
                assert_eq!(field.inner_text().await.unwrap(), "Done");
                assert!(TestApp::poll_first(&field, true, Duration::from_secs(1), delay).await);
                // A later visible sibling must not substitute for the first.
                assert!(!TestApp::poll_first(&tab.locator(".row"), true, limit, delay).await);
                let missing = tab.locator("#missing");
                assert!(!TestApp::poll_first(&missing, true, limit, delay).await);
                assert!(TestApp::poll_first(&missing, false, limit, delay).await);
                assert_eq!(TestApp::locator_count(&missing).await.unwrap(), 0);
                assert!(!TestApp::locator_visible(&missing).await.unwrap());
                TestApp::expect_hidden(&missing).await.unwrap();
                assert!(!TestApp::poll_first(&field, false, limit, delay).await);
            })
            .await
            .expect("a five-second read or a full sleep overran the poll budget");
        })
        .await;
        browser.close().await;
    }

    #[tokio::test]
    async fn interrupted_counts_cannot_satisfy_absence() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().route("/", get(|| async { Html("<p>Payment failed</p>") }));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let browser = laravel_browser::Browse::connect(&url).await;
        let page = browser.visit("/").await;
        laravel_browser::run(async move {
            let tab = page.playwright();
            let matches = tab.get_by_text("Payment failed", false).visible().first();
            // The first query never resolves. Reloading destroys its context
            // and the replacement page still contains the forbidden text.
            let interrupted = r#"async els => {
                if (!sessionStorage.started) {
                    sessionStorage.started = 'yes';
                    location.reload();
                    await new Promise(() => {});
                }
                return els.length;
            }"#;
            assert_eq!(
                read_count(&matches, interrupted, wait_limit())
                    .await
                    .unwrap(),
                1
            );
            let result =
                tokio::time::timeout(Duration::from_millis(250), TestApp::expect_hidden(&matches))
                    .await;
            assert!(result.is_err(), "accepted a visible match: {result:?}");
            let missing = tab.locator("#missing");
            assert_eq!(TestApp::locator_count(&missing).await.unwrap(), 0);
            let origin = tab
                .evaluate::<(), String>("String(performance.timeOrigin)", None)
                .await
                .unwrap();
            tab.reload(None).await.unwrap();
            assert!(
                measured_in(&missing, COUNT, &origin)
                    .await
                    .unwrap()
                    .is_none()
            );
            let failed = read_count(
                &missing,
                "() => {throw Error('real failure')}",
                wait_limit(),
            )
            .await
            .unwrap_err();
            assert!(failed.to_string().contains("real failure"));
        })
        .await;
        browser.close().await;
    }

    #[test]
    fn a_list_that_the_driver_cut_does_not_say_none() {
        let is_log = |entry: &serde_json::Value| entry["type"] == "log";
        let found = |others: usize, log: bool| {
            let mut list = vec![serde_json::json!({"type": "debug"}); others];
            list.extend(log.then(|| serde_json::json!({"type": "log"})));
            any_entry(&list.into(), is_log).unwrap()
        };
        assert_eq!(found(0, false), Some(false));
        assert_eq!(found(180, false), Some(false));
        assert_eq!(found(181, false), None);
        assert_eq!(found(200, false), None);
        assert_eq!(found(199, true), Some(true));
        assert!(any_entry(&serde_json::Value::Null, is_log).is_none());
    }

    // With 4 pages at a time, the lists of playwright-rs missed one of these in one run of eight.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn the_signals_of_the_first_document_are_complete_once_it_has_loaded() {
        let runs: usize = std::env::var("SIGNAL_RUNS").map_or(40, |runs| runs.parse().unwrap());
        let page = "<script>addEventListener('load', () => { console.log('last'); throw new Error('last') })</script>";
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().route("/", get(move || async move { Html(page) }));
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let workers: Vec<_> = (0..4)
            .map(|_| {
                let url = url.clone();
                tokio::spawn(async move {
                    let mut wrong = 0;
                    for _ in 0..runs.div_ceil(4) {
                        let browser = laravel_browser::Browse::connect(&url).await;
                        let tab = browser.visit("/").await.playwright().clone();
                        let seen = laravel_browser::run(async move {
                            TestApp::first_document_signals(&tab).await.unwrap()
                        });
                        wrong += usize::from(seen.await != (Some(true), Some(true)));
                        browser.close().await;
                    }
                    wrong
                })
            })
            .collect();
        let mut wrong = 0;
        for worker in workers {
            wrong += worker.await.unwrap();
        }
        assert_eq!(wrong, 0, "of {runs} runs");
    }
}
