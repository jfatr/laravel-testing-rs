use laravel_browser::{Browse, Page};

/// What Pest runs before each document: its `console.log` calls and its errors, where a test of the project can
/// also read them or take one out. They never leave the page.
pub(crate) const SIGNALS: &str = r#"(() => {
    window.__pestBrowser = {jsErrors: [], consoleLogs: []};
    const log = console.log;
    console.log = (...args) => {
        window.__pestBrowser.consoleLogs.push({timestamp: Date.now(), message: args.map(String).join(" ")});
        return log.apply(console, args);
    };
    window.addEventListener("error", ({message, filename, lineno, colno}) =>
        window.__pestBrowser.jsErrors.push({message, filename, lineno, colno}));
})()"#;

/// The same for the first document of a test, which is open already: what it said before is only in the browser.
pub(crate) const FIRST: &str = r#"(() => {
    if (window.__pestBrowser) return null;
    SIGNALS;
    window.__pestBrowser.began = true;
    return null;
})()"#;

impl crate::TestApp {
    /// Per-test directory shared with the isolated PHP HTTP server.
    ///
    /// # Errors
    /// Returns an error for pooled, native or external servers.
    pub fn fixture_directory(&self) -> std::io::Result<&std::path::Path> {
        self.fixture_dir
            .as_deref()
            .ok_or_else(|| std::io::Error::other("Laravel browser services require isolated PHP"))
    }

    /// Match Pest's desktop profile on a newly visited Chromium tab.
    ///
    /// # Errors
    /// Returns the Playwright error when Chromium cannot apply the timezone or viewport.
    pub async fn pest_desktop(
        &self,
        page: &Page,
    ) -> laravel_browser::playwright_rs::Result<laravel_browser::playwright_rs::protocol::CDPSession>
    {
        let tab = page.playwright().clone();
        let session = laravel_browser::run(async move {
            tab.add_init_script(SIGNALS).await?;
            // A document that goes to another one at once has nothing to say.
            let _ = tab
                .evaluate::<(), serde_json::Value>(&FIRST.replace("SIGNALS", SIGNALS), None)
                .await;
            let session = tab.context()?.new_cdp_session(&tab).await?;
            session
                .send(
                    "Emulation.setTimezoneOverride",
                    Some(serde_json::json!({"timezoneId": "UTC"})),
                )
                .await?;
            Ok::<_, laravel_browser::playwright_rs::Error>(session)
        })
        .await?;
        self.pest_resize(page, &session, 1728, 1117).await?;
        Ok(session)
    }

    /// Keep the desktop scale factor and existing timezone when resizing a Pest tab.
    ///
    /// # Errors
    /// Returns the Playwright error if the viewport or scale cannot be applied.
    pub async fn pest_resize(
        &self,
        page: &Page,
        desktop: &laravel_browser::playwright_rs::protocol::CDPSession,
        width: u32,
        height: u32,
    ) -> laravel_browser::playwright_rs::Result<()> {
        use laravel_browser::playwright_rs::protocol::Viewport;

        let tab = page.playwright().clone();
        let session = desktop.clone();
        laravel_browser::run(async move {
            // Keep Playwright's own viewport in sync for locator actions and captures.
            tab.set_viewport_size(Viewport { width, height }).await?;
            session
                .send(
                    "Emulation.setDeviceMetricsOverride",
                    Some(serde_json::json!({
                        "width": width, "height": height, "deviceScaleFactor": 2, "mobile": false,
                        "screenWidth": width, "screenHeight": height
                    })),
                )
                .await?;
            Ok(())
        })
        .await
    }

    /// The origin of the frontend, for a test that begins there at `path`.
    pub(crate) fn frontend_origin(&self, path: &str) -> String {
        assert!(
            self.case_id.is_none(),
            "frontend requires an isolated server"
        );
        assert!(path.starts_with('/') && !path.starts_with("//") && !path.contains('\\'));
        let base = std::env::var("PEST_FRONTEND_URL").expect("set PEST_FRONTEND_URL");
        let base = Browse::normalize_url(&base);
        let host = base
            .split_once("://")
            .expect("expected an HTTP(S) origin")
            .1;
        assert!(
            !host.contains('/'),
            "expected a frontend origin without a path"
        );
        base
    }

    /// Select the frontend as the first origin. Never send a preliminary
    /// request to the Laravel root or bypass a case-bound proxy.
    pub async fn visit_frontend(&self, path: &str) -> Page {
        let base = self.frontend_origin(path);
        let browser = self
            .browser
            .get_or_init(|| async { Browse::connect(&base).await })
            .await;
        assert_eq!(
            browser.url(),
            base,
            "cannot change the initial browser origin"
        );
        browser.visit(path).await
    }

    /// The PHP adapter reads the plan on each request. Only a fresh,
    /// process-local fixture directory may receive it.
    pub fn browser_fakes(&self, mail: bool, http: bool, disks: &[&str]) {
        self.browser_fake_plan(mail, http, disks, &[], false);
    }

    /// Configure selective bus interception and explicit queue fakes before visiting.
    pub fn browser_fake_plan(
        &self,
        mail: bool,
        http: bool,
        disks: &[&str],
        jobs: &[&str],
        queue: bool,
    ) {
        assert!(
            !self.browser.initialized() && self.http.get().is_none(),
            "late browser fakes"
        );
        let dir = self
            .fixture_dir
            .as_ref()
            .expect("browser fakes require isolated PHP");
        assert!(disks.iter().all(|d| {
            !d.is_empty()
                && d.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        }));
        let plan =
            serde_json::json!({"mail":mail,"http":http,"storage":disks,"bus":jobs,"queue":queue});
        let file =
            std::fs::File::create_new(dir.join("browser.json")).expect("duplicate fake plan");
        serde_json::to_writer(file, &plan).expect("writing browser fake plan");
    }
}
