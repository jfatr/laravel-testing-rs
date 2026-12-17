//! Typed assertions on observations exposed by a testing-only route.
use serde_json::Value;
pub struct Observations(Value);
impl super::TestApp {
    pub async fn observe(&self, path: &str) -> Observations {
        let response = self
            .request(reqwest::Method::POST, path)
            .send()
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.bytes().await.unwrap();
        assert_eq!(
            status,
            200,
            "{path} {}",
            String::from_utf8_lossy(&bytes[..bytes.len().min(160)])
        );
        Observations(serde_json::from_slice(&bytes).expect("missing observations"))
    }
}
impl Observations {
    pub fn assert_field(&self, name: &str, expected: impl Into<Value>) -> &Self {
        let actual = self
            .0
            .get(name)
            .unwrap_or_else(|| panic!("missing observation: {name}"));
        assert_eq!(*actual, expected.into(), "{name}");
        self
    }
    pub fn assert_database_count(&self, n: usize) -> &Self {
        self.assert_field("rows", n)
    }
    pub fn assert_tenant(&self, name: &str) -> &Self {
        self.assert_field("tenant", name)
    }
    pub fn assert_storage_exists(&self, present: bool) -> &Self {
        self.assert_field("file", present)
    }
    pub fn assert_notifications(&self, n: usize) -> &Self {
        self.assert_field("notification", n)
    }
    pub fn assert_http_sent(&self, n: usize) -> &Self {
        self.assert_field("http", n)
    }
    pub fn assert_user(&self, id: Option<u64>) -> &Self {
        self.assert_field("auth", id)
    }
    pub fn assert_clock(&self, time: Option<&str>) -> &Self {
        self.assert_field("clock", time)
    }
}
