//! The models that the cases write through the application itself.
use laravel::model::model;

/// A user whose timestamps are kept in the time of another place: who writes them says how.
#[model(table = "users")]
pub struct Traveller {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<laravel::time::Timestamp>,
    pub password: String,
    pub remember_token: Option<String>,
    pub created_at: laravel::time::Timestamp,
    pub updated_at: laravel::time::Timestamp,
}
