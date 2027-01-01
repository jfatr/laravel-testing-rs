//! The jobs that a test runs itself: `suite rust` lists the ones of this folder.
use crate::User;
use laravel::model::update;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

/// What `App\Exceptions\NotEnoughSeats` is in PHP.
#[derive(Debug)]
pub struct NotEnoughSeats;

impl std::fmt::Display for NotEnoughSeats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Nobody is called so.")
    }
}

impl std::error::Error for NotEnoughSeats {}

#[derive(Queueable)]
pub struct RenameAccount {
    pub id: i64,
    pub name: String,
}

#[job]
impl RenameAccount {
    async fn handle(self) -> laravel::Result<()> {
        if self.name.is_empty() {
            return Err(NotEnoughSeats.into());
        }
        let mut user = User::find_or_fail(self.id).await?;
        update!(user { name: self.name }).await?;
        Ok(())
    }
}

#[derive(Queueable)]
pub struct TidyAccount {
    pub id: i64,
}

#[job(unique_for = 60.seconds())]
impl TidyAccount {
    fn unique_id(&self) -> i64 {
        self.id
    }

    async fn handle(self) {}
}

/// Who queues it in the application takes its lock, which the job doesn't declare.
#[derive(Queueable)]
pub struct CheckAccount {
    pub id: i64,
}

#[job]
impl CheckAccount {
    async fn handle(self) {}
}

/// Another one whose lock is of who queues it, for which the tests have a helper that says its `uniqueId()`.
#[derive(Queueable)]
pub struct RefreshAccount {
    pub id: i64,
    pub reason: String,
}

#[job]
impl RefreshAccount {
    async fn handle(self) {}
}

/// `WarnAccount`, and `WarnAccountAgain` when it is not the first time.
#[derive(Queueable)]
pub struct WarnAccount {
    pub id: i64,
    pub again: bool,
}

#[job]
impl WarnAccount {
    async fn handle(self) -> laravel::Result<()> {
        let mut user = User::find_or_fail(self.id).await?;
        let name = if self.again { "warned again" } else { "warned" };
        update!(user { name: name }).await?;
        Ok(())
    }
}

#[derive(Queueable)]
pub struct GreetAccount {
    pub user_id: i64,
    pub greeting: String,
}

#[job]
impl GreetAccount {
    async fn handle(self) -> laravel::Result<()> {
        let mut user = User::find_or_fail(self.user_id).await?;
        let name = format!("{} {}", self.greeting, user.name);
        update!(user { name: name }).await?;
        Ok(())
    }
}

#[derive(Queueable)]
pub struct MergeAccounts {
    pub user_id: i64,
}

#[job]
impl MergeAccounts {
    async fn handle(self) {}
}

#[derive(Queueable)]
pub struct SignAccount {
    pub id: i64,
    pub sign: String,
}

#[job]
impl SignAccount {
    async fn handle(self) -> laravel::Result<()> {
        let mut user = User::find_or_fail(self.id).await?;
        let name = format!("{}{}", user.name, self.sign);
        update!(user { name: name }).await?;
        Ok(())
    }
}

#[derive(Queueable)]
pub struct WatchAccount {
    pub id: i64,
}

#[job]
impl WatchAccount {
    async fn handle(self) {}
}
