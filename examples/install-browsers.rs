//! Install Chromium for the Playwright version selected by this workspace's lockfile.
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    laravel_browser::playwright_rs::install_browsers(Some(&["chromium"])).await?;
    Ok(())
}
