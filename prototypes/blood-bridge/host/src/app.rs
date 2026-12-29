//! An invented application: the accounts of migration/fixtures/Database.php and the pages of tests/support.
use laravel::Application;
use laravel::auth::{Authenticatable, Authenticate, Authenticated, RememberToken};
use laravel::config::database::ConnectionConfig;
use laravel::hash::PasswordHash;
use laravel::http::Json;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::routing::Router;
use laravel_browser::BrowserServiceProvider;

#[model]
#[derive(Authenticatable)]
pub struct Account {
    pub id: i64,
    #[auth(username)]
    pub name: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
}

#[factory(Account)]
pub struct AccountFactory;

impl AccountFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Account> {
        create!(Account {
            name: "Default",
            password: "secret-password"
        })
    }
}

async fn me(user: Authenticated<Account>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "id": user.id, "name": user.name }))
}

async fn broken() -> &'static str {
    panic!("a handler that panics")
}

thread_local! {
    // The application of the case that this thread runs.
    static CURRENT: std::cell::RefCell<Option<Application>> = const { std::cell::RefCell::new(None) };
}

pub fn current() -> Application {
    CURRENT
        .with_borrow(|app| app.clone())
        .expect("a case runs on this thread")
}

pub fn application() -> Application {
    let app = configure();
    CURRENT.set(Some(app.clone()));
    app
}

pub async fn migrate() -> laravel::Result<()> {
    laravel::db::default_connection()?
        .schema()
        .create("accounts", |table| {
            table.id();
            table.string("name");
            table.string("password");
            table.remember_token();
        })
        .await?;
    Ok(())
}

fn configure() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(|config, _| {
            let mut connection = ConnectionConfig::new("sqlite::memory:");
            connection.max_connections = 1;
            config.database.default = "app".into();
            config.database.add_connection("app", connection);
        })
        .refresh_database()
        .with_providers(|providers| {
            providers.add(BrowserServiceProvider);
        })
        .with_auth(|auth, _| {
            auth.session::<laravel::model::Users<Account>>();
        })
        .with_routing(|routing, _| {
            routing.web(|route: &mut Router| {
                route.get("/", || async {
                    axum::response::Html(
                        r#"<button onclick="document.getElementById('result').textContent='Button Pressed'">Submit</button>
                        <div id="result"></div><a href="/about">About Us</a>"#,
                    )
                });
                route.get("/about", || async { axum::response::Html("About Page") });
                route.get("/broken", broken);
                route.middleware(Authenticate).group(|route| {
                    route.get("/me", me);
                });
            });
        })
        .create()
}

/// The error of the framework is not a `std::error::Error`.
pub fn said<T>(result: laravel::Result<T>) -> Result<T, String> {
    result.map_err(|error| error.to_string())
}
