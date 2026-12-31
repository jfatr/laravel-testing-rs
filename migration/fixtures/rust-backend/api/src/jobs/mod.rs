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
