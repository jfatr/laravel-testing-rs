//! The jobs that a test runs itself: `suite rust` lists the ones of this folder.
use crate::User;
use laravel::model::update;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

#[derive(Queueable)]
pub struct RenameAccount {
    pub id: i64,
    pub name: String,
}

#[job]
impl RenameAccount {
    async fn handle(self) -> laravel::Result<()> {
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
