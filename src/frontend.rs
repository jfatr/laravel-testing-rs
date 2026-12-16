use laravel_browser::{Browse, Page};

impl crate::TestApp {
    /// Select the frontend as the first origin. Never send a preliminary
    /// request to the Laravel root or bypass a case-bound proxy.
    pub async fn visit_frontend(&self, path: &str) -> Page {
        assert!(self.case_id.is_none(), "frontend requires an isolated server");
        assert!(path.starts_with('/') && !path.starts_with("//") && !path.contains('\\'));
        let base = std::env::var("PEST_FRONTEND_URL").expect("set PEST_FRONTEND_URL");
        let base = Browse::normalize_url(&base);
        let host = base.split_once("://").expect("expected an HTTP(S) origin").1;
        assert!(!host.contains('/'), "expected a frontend origin without a path");
        let browser = self.browser.get_or_init(|| async { Browse::connect(&base).await }).await;
        assert_eq!(browser.url(), base, "cannot change the initial browser origin");
        browser.visit(path).await
    }

    /// The PHP adapter reads the plan on each request. Only a fresh,
    /// process-local fixture directory may receive it.
    pub fn browser_fakes(&self, mail: bool, http: bool, disks: &[&str]) {
        assert!(!self.browser.initialized() && self.http.get().is_none(), "late browser fakes");
        let dir = self.fixture_dir.as_ref().expect("browser fakes require isolated PHP");
        assert!(disks.iter().all(|d| !d.is_empty() && d.bytes().all(|b|
            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))));
        let plan = serde_json::json!({"mail":mail,"http":http,"storage":disks});
        let file = std::fs::File::create_new(dir.join("browser.json")).expect("duplicate fake plan");
        serde_json::to_writer(file, &plan).expect("writing browser fake plan");
    }
}
