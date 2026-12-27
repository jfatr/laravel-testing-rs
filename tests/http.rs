// Repeated assertions must never mix requests or backends.
include!("support/application.rs");
#[laravel_test]
async fn api_receipt(app: TestApp) {
    for n in 1..=3 {
        let r = app
            .request(reqwest::Method::POST, "/api/issue")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(r.text().await.unwrap(), "Issued");
        app.assert_sent::<Message>("Receipt", n);
        app.assert_queued::<Message>("Receipt", n);
        app.assert_pushed::<GeneratePdf>("GeneratePdf", n);
    }
    assert!(!app.browser_started());
}
