//! The PHP server of one case keeps OPcache, without the optimizer that a few requests do not pay for.
use std::fs;

#[tokio::test]
async fn the_server_of_a_case_caches_code_without_optimizing_it() {
    let dir = tempfile::tempdir().unwrap();
    let router = r"<?php echo json_encode([
        // A PHP before 8.5 can come without OPcache.
        'enabled' => !function_exists('opcache_get_status') || opcache_get_status(false)['opcache_enabled'],
        'level' => (int) ini_get('opcache.optimization_level'),
    ]);";
    fs::write(dir.path().join("router.php"), router).unwrap();
    let config = dir.path().join("laravel-test.toml");
    // A TOML literal string, for the backslashes of a Windows path.
    let text = format!(
        "[php]\npath = '{}'\nrouter = 'router.php'\n",
        dir.path().display()
    );
    fs::write(&config, text).unwrap();
    // SAFETY: the only test of this process, on its only thread.
    unsafe { std::env::set_var("LARAVEL_TEST_CONFIG", &config) };
    laravel_testing::run_php(async |app: laravel_testing::TestApp| {
        let answer = app.request(reqwest::Method::GET, "/").send().await.unwrap();
        let answer = answer.text().await.unwrap();
        assert_eq!(answer, r#"{"enabled":true,"level":0}"#);
    })
    .await;
}
