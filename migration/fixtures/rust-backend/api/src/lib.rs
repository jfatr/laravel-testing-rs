//! The port of the PHP application beside it.
pub mod testing;

use laravel::foundation::ApplicationBuilder;
use laravel::http::{StatusCode, client};
use laravel::mail::{self, Address, Mailable, Message};
use laravel::model::{create, model};
use laravel::notification;
use laravel::notification::ReceivesMail;
use laravel::prelude::*;
use laravel::queue::{JobId, Queueable, job};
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

pub struct Welcome;

impl Mailable for Welcome {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject("Welcome").text("Hello"))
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
            route.get("/rate", rate);
        });
    })
}
