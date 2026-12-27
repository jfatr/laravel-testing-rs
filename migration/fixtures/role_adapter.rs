// The functions a role adapter defines. A project writes its own in tests/support/browser_roles.rs.
pub async fn sign_in(
    _app: &crate::TestApp,
    _page: &laravel_browser::Page,
    _helper: &str,
    _email: Option<&str>,
    _modules: &[&str],
) -> Result<(), String> {
    Err("this adapter is only for translation checks".into())
}

pub async fn observe_entity(
    _app: &crate::TestApp,
    _page: &laravel_browser::Page,
    _observation: &str,
) -> Result<serde_json::Value, String> {
    Err("this adapter is only for translation checks".into())
}

pub async fn prepare_panel_admin(_app: &crate::TestApp, _email: &str) -> Result<(), String> {
    Err("this adapter is only for translation checks".into())
}
