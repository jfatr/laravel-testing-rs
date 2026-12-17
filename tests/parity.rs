include!("support/application.rs");
#[laravel_test]
async fn press_button(app: TestApp) {
    let page = app.visit("/").await;
    assert_eq!(page.text("#result").await, "");
    page.press("Submit").await;
    assert_eq!(page.text("#result").await, "Button Pressed");
}
#[laravel_test]
async fn click_link(app: TestApp) {
    let page = app.visit("/").await;
    assert_eq!(page.url(), format!("{}/", app.url()));
    page.click("text=About Us").await;
    page.assert_path("/about").await;
    assert_eq!(page.url(), format!("{}/about", app.url()));
    page.assert_see("About Page").await;
}
#[laravel_test]
async fn issue_receipt(app: TestApp) {
    let page = app.visit("/").await;
    page.assert_see("Issue").await;
    app.assert_sent::<Message>("Receipt", 0);
    app.assert_queued::<Message>("Receipt", 0);
    app.assert_pushed::<GeneratePdf>("GeneratePdf", 0);
    page.press("Issue").await;
    page.assert_see("Issued").await;
    app.assert_sent::<Message>("Receipt", 1);
    app.assert_queued::<Message>("Receipt", 1);
    app.assert_pushed::<GeneratePdf>("GeneratePdf", 1);
}
