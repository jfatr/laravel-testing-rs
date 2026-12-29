//! The run chooses the engine of a page, and the test is the same on both.
use axum::{Router, response::Html, routing::get};
use futures_util::FutureExt;
use laravel_testing::TestApp;
use std::panic::AssertUnwindSafe;

const FORM: &str = r##"<title>Invoices</title><h1>New invoice</h1>
<label>Customer <input id=customer placeholder="Who pays"></label>
<label>Customer group <input id=group></label>
<label>Tax <select id=tax><option>None<option>Reduced</select></label>
<label><input type=checkbox id=paid> Paid</label>
<label>Logo <input type=file id=logo multiple></label>
<button onclick="state.textContent = `${customer.value}, ${tax.value}, ${paid.checked}, ${logo.files.length}`">Issue</button>
<button disabled>Issue later</button>
<button data-testid=twice ondblclick="this.textContent = 'Opened'">Open</button>
<a href="#top" onmouseover="this.title = 'Over'">Help "now" \\ here</a>
<a download="..%2Freport.csv" href="data:text/csv,a%2Cb">Export</a>
<ul><li>One</li><li>Two</li><li hidden>Three</li></ul>
<p role=status id=state></p>"##;

async fn serve(name: &'static str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new()
        .route("/form", get(|| async { Html(FORM) }))
        .route(
            "/reports",
            get(move || async move {
                Html(format!(
                    "<h1>{name}</h1><button onclick=\"this.textContent = 'Sent'\">Send</button>"
                ))
            }),
        );
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

/// Steps that `on` runs with the variables of an engine.
#[tokio::test]
#[ignore = "the tests below run it"]
async fn steps() {
    let url = serve("Laravel").await;
    laravel_testing::run_at(&url, async |app: TestApp| {
        let page = app.visit("/reports").await;
        page.assert_see("Laravel").await.press("Send").await;
        page.assert_see("Sent").await;
        assert!(app.browser_started());
    })
    .await;
    laravel_testing::run_at(&url, async |app: TestApp| {
        let page = app.visit_frontend("/reports").await;
        page.assert_see("Frontend").await.press("Send").await;
        page.assert_see("Sent").await;
        page.assert_path("/reports").await;
        assert!(!page.url().starts_with(&url));
    })
    .await;
}

#[tokio::test]
#[ignore = "the tests below run it"]
async fn elements() {
    laravel_testing::run_at(&serve("Laravel").await, async |app: TestApp| {
        let page = app.visit("/form").await;
        assert_eq!(page.title().await, "Invoices");
        page.get_by_role("heading")
            .named("invoice")
            .assert_visible()
            .await;
        let customer = page.get_by_label("Customer").first();
        customer
            .fill("Acm")
            .await
            .type_text("e")
            .await
            .assert_value("Acme")
            .await;
        assert_eq!(page.get_by_placeholder("who pays").value().await, "Acme");
        // Without the whole text it would be two fields.
        page.get_by_label("Customer").assert_count(2).await;
        page.get_by_label("Customer group")
            .exact()
            .fill("Retail")
            .await;
        assert_eq!(page.locator("#group").value().await, "Retail");
        page.locator("#group")
            .press_key("Backspace")
            .await
            .assert_value("Retai")
            .await;
        page.get_by_label("Tax").select("Reduced").await;
        let paid = page.get_by_role("checkbox").named("Paid");
        paid.assert_unchecked()
            .await
            .check()
            .await
            .assert_checked()
            .await;
        page.get_by_label("Logo")
            .set_files(&["Cargo.toml", "README.md"])
            .await;
        page.get_by_role("button")
            .named("Issue later")
            .assert_disabled()
            .await;
        let issue = page.get_by_role("button").named("Issue").exact();
        issue.assert_enabled().await.focus().await.click().await;
        page.get_by_role("status")
            .assert_text("Acme, Reduced, true, 2")
            .await;
        page.get_by_label("Logo").set_files(&[] as &[&str]).await;
        paid.uncheck().await.assert_unchecked().await;
        issue.click().await;
        page.get_by_role("status")
            .assert_text("Acme, Reduced, false, 0")
            .await;
        page.get_by_test_id("twice")
            .double_click()
            .await
            .assert_text("Opened")
            .await;
        page.get_by_role("link")
            .named(r#"Help "now" \\"#)
            .hover()
            .await;
        page.locator("a[title=Over]").assert_visible().await;
        let items = page.locator("ul").locator("li");
        assert_eq!(
            (items.count().await, items.last().is_visible().await),
            (3, false)
        );
        assert_eq!(items.nth(1).text().await, "Two");
        assert_eq!(items.texts().await[..2], ["One", "Two"]);
        items.last().assert_hidden().await;
        page.locator("#nothing").assert_hidden().await;
        assert_eq!(
            page.locator("#customer").attribute("id").await.unwrap(),
            "customer"
        );
        assert_eq!(page.locator("#customer").attribute("name").await, None);
        assert_eq!(page.evaluate::<u8>("() => Promise.resolve(1 + 1)").await, 2);
        let report = page.get_by_role("link").named("Export").download().await;
        assert_eq!(report.content, b"a,b");
        assert!(report.name.ends_with("report.csv"), "{}", report.name);
        page.reload().await;
        customer.assert_value("").await;
        page.visit("/reports")
            .await
            .back()
            .await
            .assert_path("/form")
            .await;
        page.forward().await.assert_path("/reports").await;
        page.back().await;

        // Each of these has to fail, and says where and on what.
        let fails = async |step: std::pin::Pin<Box<dyn Future<Output = ()> + '_>>| {
            let error = AssertUnwindSafe(step).catch_unwind().await.unwrap_err();
            let text = error.downcast_ref::<String>().unwrap();
            assert!(
                text.contains("failed on http://") && text.contains("/form"),
                "{text}"
            );
        };
        let (two, status) = (page.get_by_label("Customer"), page.get_by_role("status"));
        tokio::join!(
            fails(Box::pin(async {
                two.fill("a").await;
            })),
            fails(Box::pin(async {
                status.assert_text("Issued").await;
            })),
            fails(Box::pin(async {
                paid.assert_checked().await;
            })),
            fails(Box::pin(async {
                items.assert_count(2).await;
            })),
            fails(Box::pin(async {
                customer.assert_hidden().await;
            })),
            fails(Box::pin(async {
                customer.assert_value("Acme").await;
            })),
            fails(Box::pin(async {
                page.evaluate::<u8>("() => missing").await;
            })),
        );
    })
    .await;
}

async fn on(engine: &str) {
    let frontend = serve("Frontend").await;
    let output = tokio::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "steps", "elements", "--ignored"])
        .env("LARAVEL_TEST_BROWSER_ENGINE", engine)
        .env("PEST_FRONTEND_URL", frontend)
        .output()
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    let passed = output.status.success() && text.contains("2 passed");
    assert!(passed, "{text}{}", String::from_utf8_lossy(&output.stderr));
}

#[tokio::test]
async fn a_page_opens_on_playwright() {
    on("playwright").await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_page_opens_on_the_direct_engine() {
    on("direct").await;
}
