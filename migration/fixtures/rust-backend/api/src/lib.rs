//! The port of the PHP application beside it.
pub mod jobs;
pub mod models;
pub mod testing;

use laravel::console::command;
use laravel::db;
use laravel::axum::body::Bytes;
use laravel::axum::http::Uri;
use laravel::cache;
use laravel::event::{Event, listener};
use laravel::feature::{self, HasFeatures, ScopeKey, flag};
use laravel::foundation::ApplicationBuilder;
use laravel::http::{HeaderMap, StatusCode, client};
use laravel::mail::{self, Address, Mailable, Message};
use laravel::model::{create, model, update};
use laravel::notification;
use laravel::notification::ReceivesMail;
use laravel::prelude::*;
use laravel::queue::{self, JobId, Queueable, job};
use laravel::routing::Router;
use laravel::storage;
use serde_json::{Value, json};

#[model(table = "users")]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub password: String,
    pub created_at: laravel::time::Timestamp,
    pub updated_at: laravel::time::Timestamp,
}

impl HasFeatures for User {
    fn feature_key(&self) -> ScopeKey {
        ScopeKey::new("User", self.id)
    }
}

/// The flag of `App\\Features\\NewDashboard`.
#[flag]
pub fn new_dashboard(user: &User) -> bool {
    user.email.starts_with("staff")
}

#[flag]
pub fn beta_search(_user: Option<&User>) -> bool {
    false
}

#[flag(name = "plan-color")]
pub fn plan_color(_user: &User) -> Option<String> {
    Some("blue".into())
}

async fn features_of(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let user = User::find_or_fail(id).await?;
    let features = user.features();
    Ok(Json(json!({
        "dashboard": features.active(new_dashboard).await?,
        "search": features.active(beta_search).await?,
        "color": features.value(plan_color).await?,
    })))
}

async fn change_features(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let user = User::find_or_fail(id).await?;
    user.features().activate(beta_search).await?;
    user.features().deactivate(new_dashboard).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn features_of_nobody() -> laravel::Result<Json<Value>> {
    Ok(Json(json!({ "search": feature::guest::<User>().active(beta_search).await? })))
}

#[model(table = "stamps")]
pub struct Stamp {
    pub id: i64,
    pub name: String,
    pub plan: String,
    pub color: String,
    pub created_at: laravel::time::Timestamp,
    pub updated_at: laravel::time::Timestamp,
}

impl ReceivesMail for User {
    fn mail_address(&self) -> Option<Address> {
        Some(Address::new(&self.email).with_name(&self.name))
    }
}

#[derive(Queueable)]
pub struct SyncAccount {
    pub id: i64,
}

#[job(unique)]
impl SyncAccount {
    fn unique_id(&self) -> i64 {
        self.id
    }

    async fn handle(self) {}
}

#[derive(Queueable)]
pub struct AuditAccount {
    pub id: i64,
}

#[job]
impl AuditAccount {
    async fn handle(self) {}
}

#[derive(Queueable)]
pub struct ExportAccount {
    pub id: i64,
}

#[job(name = "laravel.accounts.export")]
impl ExportAccount {
    async fn handle(self) {}
}

#[derive(Queueable)]
pub struct CloseAccount {
    pub id: i64,
}

#[job]
impl CloseAccount {
    async fn handle(self) {}
}

#[derive(Queueable)]
pub struct CountAccount {
    pub id: i64,
}

#[job(retry_for = 30.minutes())]
impl CountAccount {
    async fn handle(self) {}
}

#[derive(Queueable)]
pub struct CloseCount {}

#[job]
impl CloseCount {
    async fn handle(self) {}
}

#[derive(laravel::event::Event, Queueable)]
pub struct AccountSynced {
    pub id: i64,
}

#[listener(queued)]
pub async fn record_sync(_event: Event<AccountSynced>) {}

pub struct Welcome;

impl Mailable for Welcome {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject("Welcome").text("Hello"))
    }
}

pub struct Goodbye;

impl Mailable for Goodbye {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject("Goodbye").text("Bye"))
    }
}

/// `SeatFreedMail`: another name than the class it comes from.
pub struct Freed;

impl Mailable for Freed {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject("Seat").text("Free"))
    }
}

/// Nothing says which class it comes from.
pub struct Left;

impl Mailable for Left {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject("Seat").text("Left"))
    }
}

/// `AccountOpened::toMail`: the mail of a notification.
pub struct OpenedLetter;

impl Mailable for OpenedLetter {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new()
            .subject("Opened")
            .text("Your account is open."))
    }
}

/// `SeatTaken::toMail`, which is a mailable in PHP.
pub struct TakenLetter;

impl Mailable for TakenLetter {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject("Seat").text("Free"))
    }
}

pub struct AccountClosed;

#[notification]
impl AccountClosed {
    fn mail(&self, _user: &User) -> impl Mailable {
        Message::new()
            .subject("Closed")
            .text("Your account is closed.")
    }
}

pub struct AccountOpened;

#[notification]
impl AccountOpened {
    fn mail(&self, _user: &User) -> impl Mailable {
        Message::new()
            .subject("Opened")
            .text("Your account is open.")
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct NewAccount {
    #[validate(required)]
    name: String,
    #[validate(required, email)]
    email: String,
}

async fn index() -> laravel::Result<Json<Value>> {
    Ok(Json(json!({ "count": User::query().count().await? })))
}

async fn store(Valid(input): Valid<NewAccount>) -> laravel::Result<(StatusCode, Json<Value>)> {
    let NewAccount { name, email } = input;
    let password = String::from("secret");
    let user = create!(User {
        name,
        email,
        password
    })
    .await?;
    // The second one is skipped while the first waits, and says so since laravel-rust 0.5.
    let _first: Option<JobId> = SyncAccount { id: user.id }.dispatch().await?;
    let _second: Option<JobId> = SyncAccount { id: user.id }.dispatch().await?;
    mail::to(&user.email).send(Welcome).await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": user.id, "name": user.name })),
    ))
}

#[laravel::input]
#[validate(anyone)]
pub struct NewName {
    #[validate(required)]
    name: String,
}

async fn rename(
    Params(id): Params<i64>,
    Valid(input): Valid<NewName>,
) -> laravel::Result<Json<Value>> {
    let mut user = User::find_or_fail(id).await?;
    db::transaction(async |_| update!(user { name: input.name }).await).await?;

    Ok(Json(json!({ "ok": true })))
}

async fn notify(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let user = User::find_or_fail(id).await?;
    notification::to(&user).send(AccountOpened).await?;

    Ok(Json(json!({ "ok": true })))
}

async fn welcome(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let user = User::find_or_fail(id).await?;
    mail::to(&user.email).queue(Welcome).await?;

    Ok(Json(json!({ "ok": true })))
}

/// A mail with no type of its own, which says nothing of its class in PHP.
async fn note(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let user = User::find_or_fail(id).await?;
    mail::queue(Message::new().to(user.email.as_str()).subject("Note").text("A note")).await?;

    Ok(Json(json!({ "ok": true })))
}

async fn sync_all() -> laravel::Result<Json<Value>> {
    let users = User::query().get().await?;
    let jobs: Vec<SyncAccount> = users
        .iter()
        .map(|user| SyncAccount { id: user.id })
        .collect();
    queue::batch(jobs).await?;

    Ok(Json(json!({ "ok": true })))
}

/// Without a batch, which PHP has for them.
async fn count_all() -> laravel::Result<Json<Value>> {
    for user in User::query().get().await? {
        CountAccount { id: user.id }.dispatch().await?;
    }
    CloseCount {}.dispatch().await?;

    Ok(Json(json!({ "ok": true })))
}

/// Asks another connection, with one query.
async fn archive() -> laravel::Result<Json<Value>> {
    let count: Option<i64> = laravel::db::connection("archive")?.query("select count(*) from pg_database where datname = 'archived_accounts'").scalar().await?;

    Ok(Json(json!({ "count": count })))
}

/// Stores one in a transaction, and then counts them.
async fn invite() -> laravel::Result<Json<Value>> {
    laravel::db::transaction(async |_| {
        create!(User { name: "Ada", email: "ada@example.org", password: "secret" }).await?;
        Ok(())
    })
    .await?;

    Ok(Json(json!({ "count": User::query().count().await? })))
}

async fn sync(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    queue::chain(queue::batch([SyncAccount { id }]))
        .then(ExportAccount { id })
        .await?;

    Ok(Json(json!({ "ok": true })))
}

async fn warn(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    tracing::warn!(id, "The account is late.");
    tracing::info!("Told.");

    Ok(Json(json!({ "ok": true })))
}

async fn synced(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    AccountSynced { id }.dispatch().await?;

    Ok(Json(json!({ "ok": true })))
}

async fn audit(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    AuditAccount { id }.dispatch().await?;

    Ok(Json(json!({ "ok": true })))
}

async fn export(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    ExportAccount { id }.dispatch().await?;

    Ok(Json(json!({ "ok": true })))
}

async fn close(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let user = User::find_or_fail(id).await?;
    CloseAccount { id }.dispatch().await?;
    mail::to(&user.email).send(Goodbye).await?;
    notification::to(&user).send(AccountClosed).await?;

    Ok(Json(json!({ "ok": true })))
}

async fn ip(request: Request) -> laravel::Result<Json<Value>> {
    Ok(Json(json!({ "ip": request.ip().to_string() })))
}

async fn bytes(body: laravel::axum::body::Bytes) -> laravel::Result<Json<Value>> {
    let hex: String = body.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(Json(json!({ "length": body.len(), "hex": hex })))
}

async fn trace(request: Request) -> laravel::Result<Json<Value>> {
    Ok(Json(json!({ "trace": request.header("X-Trace") })))
}

async fn said() -> laravel::Result<Json<Value>> {
    let result = laravel::process::run(["echo", "real"]).await?;
    Ok(Json(json!({ "said": result.output() })))
}

async fn surroundings() -> laravel::Result<Json<Value>> {
    let shown = "echo \"$APP_ENV ${DB_DATABASE%_test_*}\"";
    let result = laravel::process::Process::shell(shown).run().await?;
    Ok(Json(json!({ "said": result.output() })))
}

async fn free(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let user = User::find_or_fail(id).await?;
    mail::to(&user.email).send(Freed).await?;

    Ok(Json(json!({ "ok": true })))
}

async fn leave(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let user = User::find_or_fail(id).await?;
    mail::to(&user.email).send(Left).await?;

    Ok(Json(json!({ "ok": true })))
}

async fn open(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let user = User::find_or_fail(id).await?;
    mail::to(&user.email).send(OpenedLetter).await?;

    Ok(Json(json!({ "ok": true })))
}

async fn take(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let user = User::find_or_fail(id).await?;
    mail::to(&user.email).send(TakenLetter).await?;

    Ok(Json(json!({ "ok": true })))
}

async fn rates() -> laravel::Result<Json<Value>> {
    let mut known = Vec::new();
    for day in ["yesterday", "today"] {
        known.push(
            client::get(format!("https://rates.test/{day}"))
                .await
                .is_ok(),
        );
    }
    Ok(Json(json!(known)))
}

async fn rate() -> laravel::Result<Json<Value>> {
    Ok(Json(client::get("https://rates.test/today").await?.json()?))
}

async fn rename_later(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    jobs::RenameAccount { id, name: "renamed".into() }.dispatch().await?;
    Ok(Json(json!({ "ok": true })))
}

async fn upload_link() -> laravel::Result<Json<Value>> {
    let link = storage::temporary_upload_url_with_type("notes/one two.txt", 1.hour(), "text/plain").await?;
    let content_type = link.headers.get("content-type").and_then(|value| value.to_str().ok());
    Ok(Json(json!({ "url": link.url, "headers": { "Content-Type": content_type } })))
}

async fn download_link() -> laravel::Result<Json<Value>> {
    Ok(Json(json!({ "url": storage::temporary_url("notes/one two.txt", 1.hour()).await? })))
}

#[command("accounts:rename")]
async fn rename_account(id: i64, name: String) -> laravel::Result<()> {
    let mut user = User::find_or_fail(id).await?;
    update!(user { name }).await?;

    Ok(())
}

/// Writes in the cache what the PHP has as a collection and as a case of an enum.
async fn plates() -> laravel::Result<Json<Value>> {
    let minute = laravel::time::SignedDuration::from_secs(60);
    cache::put("plates", json!({ "one": "A1", "two": "B2" }), minute).await?;
    cache::put("mood", "good", minute).await?;

    Ok(Json(json!({ "ok": true })))
}

async fn name() -> Json<Value> {
    let config = laravel::config();
    let minutes = std::time::Duration::from(config.session.lifetime).as_secs() / 60;
    Json(json!({ "name": config.app.name, "minutes": minutes }))
}

async fn open_team(uri: Uri) -> Json<Value> {
    let team = uri.query().and_then(|query| query.strip_prefix("team="));
    Json(json!({ "team": team.map(|team| team.replace("%20", " ").trim().to_owned()) }))
}

/// Nobody can sign in here.
async fn open_me() -> (StatusCode, Json<Value>) {
    let message = json!({ "message": "Unauthenticated." });
    (StatusCode::UNAUTHORIZED, Json(message))
}

async fn open_ok() -> Json<Value> {
    Json(json!({ "ok": true }))
}

async fn open_account(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let user = User::find_or_fail(id).await?;
    Ok(Json(json!({ "name": user.name })))
}

/// The team that the request says.
async fn team(headers: HeaderMap) -> Json<Value> {
    let team = headers.get("x-team").and_then(|team| team.to_str().ok());
    Json(json!({ "team": team }))
}

/// What a request asks for, as it came.
async fn echo(uri: Uri, headers: HeaderMap, body: Bytes) -> Json<Value> {
    let query = percent_decoded(uri.query().unwrap_or_default());
    let header = headers.get("x-said").and_then(|value| value.to_str().ok());
    let token = headers.get("authorization").and_then(|value| value.to_str().ok());
    Json(json!({ "query": query, "body": serde_json::from_slice::<Value>(&body).ok(), "header": header, "token": token }))
}

/// As PHP's `rawurldecode()`.
fn percent_decoded(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        let code = after.get(..2).filter(|_| *first == b'%').and_then(|code| std::str::from_utf8(code).ok());
        match code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
            Some(byte) => (bytes.push(byte), rest = &after[2..]),
            None => (bytes.push(*first), rest = after),
        };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn configure() -> ApplicationBuilder {
    let application = Application::configure().with_commands(|commands, _| {
        commands.add::<rename_account>();
    });
    application.with_routing(|routing, _| {
        routing.api(|route: &mut Router| {
            route.get("/open/team", open_team);
            route.get("/open/me", open_me);
            route.get("/open/limited", open_ok);
            route.get("/open/counted", open_ok);
            route.get("/open/night", open_ok);
            route.get("/open/accounts/{user}", open_account);
            route.get("/accounts", index);
            route.post("/accounts", store);
            route.put("/accounts/{user}", rename);
            route.post("/accounts/{user}/notify", notify);
            route.post("/accounts/{user}/welcome", welcome);
            route.post("/accounts/{user}/note", note);
            route.post("/accounts/sync", sync_all);
            route.post("/accounts/count", count_all);
            route.post("/accounts/archive", archive);
            route.post("/accounts/invite", invite);
            route.post("/accounts/{user}/sync", sync);
            route.post("/accounts/{user}/synced", synced);
            route.post("/accounts/{user}/warn", warn);
            route.post("/accounts/{user}/audit", audit);
            route.post("/accounts/{user}/export", export);
            route.post("/accounts/{user}/close", close);
            route.post("/accounts/{user}/rename", rename_later);
            route.post("/links/upload", upload_link);
            route.post("/links/download", download_link);
            route.get("/said", said);
            route.get("/surroundings", surroundings);
            route.post("/accounts/{user}/free", free);
            route.post("/accounts/{user}/leave", leave);
            route.get("/echo", echo);
            route.post("/echo", echo);
            route.post("/accounts/{user}/open", open);
            route.post("/accounts/{user}/take", take);
            route.get("/rate", rate);
            route.get("/rates", rates);
            route.get("/trace", trace);
            route.get("/ip", ip);
            route.post("/bytes", bytes);
            route.get("/team", team);
            route.get("/name", name);
            route.get("/features", features_of_nobody);
            route.get("/accounts/{user}/features", features_of);
            route.post("/accounts/{user}/features", change_features);
            route.post("/plates", plates);
        });
    })
}
