impl crate::TestApp {
    /// [`Locator::download`](crate::Locator::download) of a page of Playwright.
    /// Subscribe before clicking so even an immediate blob download is observed.
    /// The suggested filename is metadata and is never used as a local path.
    ///
    /// # Errors
    /// Returns an error if the click, download or local artifact read fails.
    #[doc(hidden)]
    pub async fn download(
        &self,
        page: &laravel_browser::Page,
        selector: &str,
    ) -> std::io::Result<(String, Vec<u8>)> {
        download(page, selector).await
    }
}

pub(crate) async fn download(
    page: &laravel_browser::Page,
    selector: &str,
) -> std::io::Result<(String, Vec<u8>)> {
    let tab = page.playwright().clone();
    let selector = selector.to_owned();
    let (name, path) = laravel_browser::run(async move {
        let waiting = tab.expect_download(Some(30_000.0)).await?;
        tab.locator(selector).click(None).await?;
        let download = waiting.wait().await?;
        Ok::<_, laravel_browser::playwright_rs::Error>((
            download.suggested_filename().to_owned(),
            download.path().await?,
        ))
    })
    .await
    .map_err(std::io::Error::other)?;
    let path = path.ok_or_else(|| std::io::Error::other("download produced no artifact"))?;
    Ok((name, std::fs::read(path)?))
}
