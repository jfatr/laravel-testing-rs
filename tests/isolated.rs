#![allow(dead_code)]
include!("support/application.rs");
use serde_json::Value;
async fn flow(app: TestApp) {
    for tenant in ["A", "B"] {
        let state = app.observe(&format!("/lab/{tenant}/inspect")).await;
        state
            .assert_tenant(tenant)
            .assert_field("seeded", true)
            .assert_field("setup_once", true)
            .assert_database_count(0)
            .assert_storage_exists(false)
            .assert_clock(None)
            .assert_user(None)
            .assert_http_sent(0)
            .assert_notifications(0)
            .assert_field("cache", Value::Null)
            .assert_field("session", Value::Null);
        if std::env::var_os("CHECK_REDIS").is_some() {
            state.assert_field("redis", Value::Null);
        }
        let write = app.observe(&format!("/lab/{tenant}/exercise")).await;
        write
            .assert_database_count(1)
            .assert_storage_exists(true)
            .assert_user(Some(17))
            .assert_notifications(1)
            .assert_http_sent(1)
            .assert_clock(Some("2030-01-02T12:00:00+00:00"))
            .assert_field("session", 17)
            .assert_field("cache", "issued");
        if std::env::var_os("CHECK_REDIS").is_some() {
            write.assert_field("redis", "issued");
        }
    }
    app.observe("/lab/A/inspect")
        .await
        .assert_user(Some(17))
        .assert_field("setup_once", true)
        .assert_database_count(1)
        .assert_clock(None)
        .assert_notifications(0)
        .assert_http_sent(0)
        .assert_storage_exists(true);
    app.assert_sent::<Message>("Receipt", 2);
    app.assert_queued::<Message>("Receipt", 2);
    app.assert_pushed::<GeneratePdf>("GeneratePdf", 2);
    app.assert_php_dispatched("ReceiptIssued", 2);
}
macro_rules! repeat_flow {($($name:ident),*)=>{$(
    #[laravel_test(only="php")] async fn $name(app:TestApp){flow(app).await}
)*}}
repeat_flow!(a, b, c, d, e, f, g, h, i, j, k, l);
#[laravel_test(only = "php")]
async fn rollback(app: TestApp) {
    let res = app
        .request(reqwest::Method::POST, "/lab/B/fail")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 422);
    app.observe("/lab/B/inspect").await.assert_database_count(0);
    app.assert_php_dispatched("ReceiptIssued", 0);
}
#[laravel_test(only = "php")]
async fn browser_case(app: TestApp) {
    let page = app.visit("/lab/A/form").await;
    page.press("Issue").await;
    page.assert_see("A:1").await;
    app.observe("/lab/A/inspect").await.assert_database_count(1);
    app.observe("/lab/B/inspect").await.assert_database_count(0);
}
