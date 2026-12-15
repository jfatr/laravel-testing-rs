// Shared assertions, backed by Laravel services on both sides.
use laravel::{Application, db, event, http::client, mail, notification, routing::Router, storage};
use laravel_browser::BrowserServiceProvider;
use laravel_testing::{TestApp, laravel_test};
struct User;
impl notification::ReceivesMail for User {
    fn mail_address(&self) -> Option<mail::Address> {
        Some(mail::Address::new("user@example.org"))
    }
}
struct Notice;
#[notification]
impl Notice {
    fn mail(&self, _user: &User) -> impl mail::Mailable {
        mail::Message::new().subject("Receipt").text("Issued")
    }
}
struct ReceiptIssued;
async fn issue() -> laravel::Result<axum::Json<serde_json::Value>> {
    let notifications = notification::fake();
    let events = event::fake().only::<ReceiptIssued>();
    let http = client::fake();
    let disk = storage::fake("local")?;
    db::query!("CREATE TABLE receipts (id INTEGER PRIMARY KEY)")
        .statement()
        .await?;
    db::query!("INSERT INTO receipts (id) VALUES (1)")
        .insert()
        .await?;
    event::dispatch(ReceiptIssued).await?;
    notification::to(&User).send(Notice).await?;
    storage::disk("local")?
        .put("receipt-A.txt", "issued")
        .await?;
    client::post("https://billing.test/issue")
        .json(serde_json::json!({}))
        .await?;
    let rows = db::query!("SELECT COUNT(*) FROM receipts")
        .scalar::<i64>()
        .await?
        .unwrap();
    let file = storage::disk("local")?.exists("receipt-A.txt").await?;
    drop(disk);
    Ok(axum::Json(serde_json::json!({
        "rows":rows,"file":file,"notification":notifications.sent::<Notice>().len(),
        "http":http.sent().len(),"events":events.dispatched::<ReceiptIssued>().len()
    })))
}
fn application() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("DB_CONNECTION", "sqlite")
        .with_env("DATABASE_URL", "sqlite::memory:")
        .with_providers(|providers| {
            providers.add(BrowserServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.api(|route: &mut Router| {
                route.post("/contract", issue);
            });
        })
        .create()
}
#[laravel_test]
async fn receipt_contract(app: TestApp) {
    app.observe("/api/contract")
        .await
        .assert_database_count(1)
        .assert_storage_exists(true)
        .assert_notifications(1)
        .assert_http_sent(1)
        .assert_field("events", 1);
}
