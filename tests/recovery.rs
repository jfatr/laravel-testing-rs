mod recovery {
    use laravel_testing::{TestApp, run_php};
    async fn write(app: TestApp) {
        app.observe("/lab/A/exercise")
            .await
            .assert_database_count(1)
            .assert_storage_exists(true);
        panic!("deliberate interruption");
    }
    async fn verify(app: TestApp) {
        let state = app.observe("/lab/A/inspect").await;
        state
            .assert_database_count(0)
            .assert_storage_exists(false)
            .assert_user(None)
            .assert_field("session", serde_json::Value::Null)
            .assert_field("cache", serde_json::Value::Null)
            .assert_clock(None)
            .assert_notifications(0)
            .assert_http_sent(0);
        if std::env::var_os("CHECK_REDIS").is_some() {
            state.assert_field("redis", serde_json::Value::Null);
        }
    }
    #[tokio::test]
    async fn php() {
        let error = tokio::spawn(async { run_php(write).await })
            .await
            .expect_err("panic expected");
        assert_eq!(
            error.into_panic().downcast_ref::<&str>(),
            Some(&"deliberate interruption")
        );
        run_php(verify).await;
    }
}
