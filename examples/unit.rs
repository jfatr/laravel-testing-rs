//! Run with cargo test --example unit and a disposable Laravel test bootstrap.
#[cfg(test)]
mod tests {
    use laravel_testing::{
        laravel_test,
        unit::{Model, Result, TestApp},
    };

    struct User;

    impl Model for User {
        const CLASS: &'static str = r"App\Models\User";
    }

    #[laravel_test(unit)]
    async fn creates_a_user(app: TestApp) -> Result<()> {
        let user = app.factory::<User>().create().await?;
        assert!(user.exists());
        assert!(!user.key().is_empty());
        Ok(())
    }

    #[laravel_test(unit)]
    async fn creates_distinct_users(app: TestApp) -> Result<()> {
        let first = app.factory::<User>().create().await?;
        let second = app.factory::<User>().create().await?;
        assert!(first.exists() && second.exists());
        assert_ne!(first.key(), second.key());
        Ok(())
    }
}

fn main() {}
