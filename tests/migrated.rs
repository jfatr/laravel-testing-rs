include!("support/application.rs");
#[laravel_test]
async fn pest_1_press_button(app: TestApp) {
    pest_cases_25b0e9a11190::pest_1_press_button(app)
        .await
        .expect("Pest case");
}
#[laravel_test]
async fn pest_2_click_link(app: TestApp) {
    pest_cases_25b0e9a11190::pest_2_click_link(app)
        .await
        .expect("Pest case");
}
#[laravel_test]
async fn pest_3_issue_receipt(app: TestApp) {
    pest_cases_25b0e9a11190::pest_3_issue_receipt(app)
        .await
        .expect("Pest case");
}
mod pest_cases_25b0e9a11190 {
    #![forbid(unsafe_code)]
    #![allow(dead_code)]

    include!("../migration/unit/runtime.rs");
    include!("../migration/browser-runtime.rs");
    include!("../migration/browser-ops.rs");

    #[allow(unused_imports)]
    use super::*;
    pub(super) async fn pest_1_press_button(browser: TestApp) -> Result<()> {
        let _ = &browser;
        let _checks = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let _setup_checks = body_starts(&_checks);
        let page = browser.visit("/").await;
        let _pest_desktop = browser.pest_desktop(&page).await?;
        let actual_0 = {
            let tab = page.playwright().clone();
            laravel_browser::run(async move { tab.locator("#result").text_content().await }).await?
        }
        .map_or(Null, |v| text(&v));
        _checks.set(_checks.get() + 1);
        assert!(actual_0.check("toBe", &text(""))?, "toBe at PHP line 25");
        browser_click(&page, "Submit").await?;
        let actual_1 = {
            let tab = page.playwright().clone();
            laravel_browser::run(async move { tab.locator("#result").text_content().await }).await?
        }
        .map_or(Null, |v| text(&v));
        _checks.set(_checks.get() + 1);
        assert!(
            actual_1.check("toBe", &text("Button Pressed"))?,
            "toBe at PHP line 27"
        );
        if _checks.get() == _setup_checks {
            without_checks()?;
        }
        if std::env::var_os("UNIT_REPORT_CHECKS").is_some() {
            eprintln!("case_0: {} checks", _checks.get() + ASSERTED.get());
        }
        Ok(())
    }
    pub(super) async fn pest_2_click_link(browser: TestApp) -> Result<()> {
        let _ = &browser;
        let _checks = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let _setup_checks = body_starts(&_checks);
        let page = browser.visit("/").await;
        let _pest_desktop = browser.pest_desktop(&page).await?;
        {
            let predicate = format!(
                "() => location.origin === {} && {}",
                serde_json::to_string(browser.url())?,
                "new RegExp(\"^$\").test(location.pathname.replace(/\\/+$/, \"\"))"
            );
            {
                let tab = page.playwright().clone();
                laravel_browser::run(async move {
                    tab.wait_for_function(
                        &predicate,
                        laravel_browser::playwright_rs::protocol::WaitForFunctionOptions::default()
                            .timeout(5000.0),
                    )
                    .await
                })
                .await?
            };
        }
        _checks.set(_checks.get() + 1);
        browser_click(&page, "About Us").await?;
        page.assert_path("/about").await;
        {
            let predicate = format!(
                "() => location.origin === {} && {}",
                serde_json::to_string(browser.url())?,
                "new RegExp(\"^\\/about$\").test(location.pathname.replace(/\\/+$/, \"\"))"
            );
            {
                let tab = page.playwright().clone();
                laravel_browser::run(async move {
                    tab.wait_for_function(
                        &predicate,
                        laravel_browser::playwright_rs::protocol::WaitForFunctionOptions::default()
                            .timeout(5000.0),
                    )
                    .await
                })
                .await?
            };
        }
        let _needle = "About Page".to_owned();
        {
            let tab = page.playwright().clone();
            laravel_browser::run(async move {
                laravel_browser::playwright_rs::expect(
                    tab.get_by_text(&_needle, false).visible().first(),
                )
                .with_poll_interval(std::time::Duration::from_millis(10))
                .to_be_visible()
                .await
            })
            .await?
        };
        _checks.set(_checks.get() + 3);
        if _checks.get() == _setup_checks {
            without_checks()?;
        }
        if std::env::var_os("UNIT_REPORT_CHECKS").is_some() {
            eprintln!("case_1: {} checks", _checks.get() + ASSERTED.get());
        }
        Ok(())
    }
    pub(super) async fn pest_3_issue_receipt(browser: TestApp) -> Result<()> {
        let _ = &browser;
        let _checks = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let _setup_checks = body_starts(&_checks);
        let page = browser.visit("/").await;
        let _pest_desktop = browser.pest_desktop(&page).await?;
        let _needle = "Issue".to_owned();
        {
            let tab = page.playwright().clone();
            laravel_browser::run(async move {
                laravel_browser::playwright_rs::expect(
                    tab.get_by_text(&_needle, false).visible().first(),
                )
                .with_poll_interval(std::time::Duration::from_millis(10))
                .to_be_visible()
                .await
            })
            .await?
        };
        _checks.set(_checks.get() + 1);
        browser.assert_sent::<Message>("Receipt", 0);
        browser.assert_queued::<Message>("Receipt", 0);
        browser.assert_pushed::<GeneratePdf>("GeneratePdf", 0);
        _checks.set(_checks.get() + 3);
        browser_click(&page, "Issue").await?;
        let _needle = "Issued".to_owned();
        {
            let tab = page.playwright().clone();
            laravel_browser::run(async move {
                laravel_browser::playwright_rs::expect(
                    tab.get_by_text(&_needle, false).visible().first(),
                )
                .with_poll_interval(std::time::Duration::from_millis(10))
                .to_be_visible()
                .await
            })
            .await?
        };
        _checks.set(_checks.get() + 1);
        browser.assert_sent::<Message>("Receipt", 1);
        browser.assert_queued::<Message>("Receipt", 1);
        browser.assert_pushed::<GeneratePdf>("GeneratePdf", 1);
        _checks.set(_checks.get() + 3);
        if _checks.get() == _setup_checks {
            without_checks()?;
        }
        if std::env::var_os("UNIT_REPORT_CHECKS").is_some() {
            eprintln!("case_2: {} checks", _checks.get() + ASSERTED.get());
        }
        Ok(())
    }
}
