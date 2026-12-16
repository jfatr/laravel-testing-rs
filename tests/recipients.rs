include!("support/application.rs");
#[laravel_test(only = "php")]
async fn recipient_counts(app: TestApp) {
    let r = app
        .request(reqwest::Method::POST, "/api/issue")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    r.bytes().await.unwrap();
    for queued in [true, false] {
        assert_eq!(app.php_mail_total(queued), 1);
        assert_eq!(
            app.php_mail_recipient_count("Receipt", "demo@example.org", queued),
            1
        );
        app.assert_php_recipient("Receipt", "demo@example.org", queued, 1);
        app.assert_php_recipient("Receipt", "absent@example.org", queued, 0);
    }
}
