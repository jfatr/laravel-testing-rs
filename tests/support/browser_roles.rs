pub async fn sign_in(_: &crate::TestApp, page: &crate::laravel_browser::Page, role: &str,
    email: Option<&str>, modules: &[&str]) -> Result<(), String> {
    assert_eq!(role, "browsingAsCompanyUser");
    assert_eq!(email, Some("owner@example.test"));
    assert!(matches!(modules, ["reports"] | ["reports", "exports"]));
    page.click("#choose-owner").await;
    assert_eq!(page.text("#status").await, "owner reports");
    Ok(())
}
