// By hand from here: laravel-rust signs these users in.
use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Changes, Draft, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

/// `App\Models\User`
#[model(table = "users", morph = "App\\Models\\User", hooks)]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl Hooks for User {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        if draft.get(User::created_at).is_none() {
            draft.set(User::created_at, Some(crate::dates::now_as_stored()));
        }
        if draft.get(User::updated_at).is_none() {
            draft.set(User::updated_at, Some(crate::dates::now_as_stored()));
        }
        Ok(())
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        if !changes.has(User::updated_at) {
            self.updated_at = Some(crate::dates::now_as_stored());
        }
        Ok(())
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        let _ = &fake;

        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: crate::dates::stored(&crate::dates::now()),
            password: "password",
        })
    }

    pub fn unverified(self) -> Self {
        self.state(|row, fake| {
            let _ = &fake;

            row.email_verified_at(None::<Timestamp>)
        })
    }
}
