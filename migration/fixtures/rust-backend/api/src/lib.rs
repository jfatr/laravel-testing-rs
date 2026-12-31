//! The port of the PHP application beside it.
pub mod jobs;
pub mod models;
pub mod testing;

use laravel::event::{Event, listener};
use laravel::foundation::ApplicationBuilder;
use laravel::http::{StatusCode, client};
use laravel::mail::{self, Address, Mailable, Message};
use laravel::model::{create, model};
use laravel::notification;
use laravel::notification::ReceivesMail;
use laravel::prelude::*;
use laravel::queue::{self, JobId, Queueable, job};
use laravel::routing::Router;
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

#[job]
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

async fn sync(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    queue::chain(queue::batch([SyncAccount { id }]))
        .then(ExportAccount { id })
        .await?;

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

async fn rate() -> laravel::Result<Json<Value>> {
    Ok(Json(client::get("https://rates.test/today").await?.json()?))
}

pub fn configure() -> ApplicationBuilder {
    Application::configure().with_routing(|routing, _| {
        routing.api(|route: &mut Router| {
            route.get("/accounts", index);
            route.post("/accounts", store);
            route.post("/accounts/{user}/notify", notify);
            route.post("/accounts/{user}/welcome", welcome);
            route.post("/accounts/sync", sync_all);
            route.post("/accounts/count", count_all);
            route.post("/accounts/{user}/sync", sync);
            route.post("/accounts/{user}/synced", synced);
            route.post("/accounts/{user}/audit", audit);
            route.post("/accounts/{user}/export", export);
            route.post("/accounts/{user}/close", close);
            route.get("/rate", rate);
        });
    })
}
