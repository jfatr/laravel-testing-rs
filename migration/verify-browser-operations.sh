#!/usr/bin/env bash
# Exercise generated Pest actions and reads against both real browser backends.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
suite="browser_operations_$$"
test ! -e "tests/$suite.rs" && test ! -e "tests/$suite.rs.json"
trap 'rm -rf -- "$dest"; rm -f -- "tests/$suite.rs" "tests/$suite.rs.json"' EXIT
ln -s "$(command -v node)" "$dest/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/package"
export PLAYWRIGHT_DRIVER_PATH="$dest" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1
export LARAVEL_TEST_PAGES="$PWD/migration/fixtures/BrowserPanel.php"
export PEST_SCREENSHOTS_DIR="$dest/images"
php migration/browser/migrate.php migration/fixtures/BrowserOperations.php "tests/$suite.rs"
# Compile the same pure probe classifier outside the generated private module.
sed -n '/^fn browser_text_probe</,/^}/p' migration/browser/browser-ops.rs >> "tests/$suite.rs"
cat >> "tests/$suite.rs" <<'RUST'
#[test]
fn navigation_retries_only_the_transient_text_probe() {
    assert_eq!(browser_text_probe(Err("ProtocolError: Execution context was destroyed, most likely because of a navigation")), Ok(false));
    assert_eq!(browser_text_probe(Err("Page closed")), Err("Page closed"));
    assert_eq!(browser_text_probe::<&str>(Ok(true)), Ok(true));
}

#[laravel_test]
async fn browser_download(app: TestApp) {
    let page = app.visit("/").await;
    let tab = page.playwright().clone();
    laravel_browser::run(async move {
        tab.set_content(r#"<a id="download" href="data:text/plain,report" download="test.txt">Export</a>"#,None).await.unwrap();
    }).await;
    let (name, bytes) = app.download(&page, "#download").await.unwrap();
    assert_eq!(name, "test.txt");
    assert_eq!(bytes, b"report");
}
RUST
export LARAVEL_TEST_BROWSER_HELPERS="$PWD/migration/fixtures/BrowserHelpers.php"
php migration/browser/migrate.php migration/fixtures/BrowserEnumTest.php "$dest/enum.rs"
tail -n +2 "$dest/enum.rs" >> "tests/$suite.rs"
UNIT_BOOTSTRAP="$PWD/migration/fixtures/browser-enum.php" cargo test --locked --test "$suite"
test -s "$PEST_SCREENSHOTS_DIR/browser-operations.png"
test -s "$PEST_SCREENSHOTS_DIR/box.png"
