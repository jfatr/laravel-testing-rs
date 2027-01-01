//! The application in Rust: what `cargo laravel-test models` wrote, and its connections.
pub mod connections;
pub mod dates;
pub mod enums;
pub mod fake;
pub mod models;
pub mod testing;

use laravel::db::AssertSqlSafe;
use laravel::foundation::ApplicationBuilder;

/// The central connection, and the one of the first tenant.
pub fn configure() -> ApplicationBuilder {
    laravel::Application::configure()
        .with_events(|events, _| {
            events.discover(env!("CARGO_CRATE_NAME"));
        })
        .with_config(|config, env| {
            let url: String = env.require("DATABASE_URL");
            let tenant: String = env.require("TENANT_URL");
            let postgres = url.starts_with("postgres");
            let mut central = connections::config(&url, if postgres { &["public"] } else { &[] });
            if let Some(file) = env.get::<String>("DB_BILLING") {
                let file = file.replace('\'', "''");
                central = central.initialize(AssertSqlSafe(format!("attach database '{file}' as billing")));
            }
            config.database.add_connection("central", central);
            config.database.add_connection(
                "tenant",
                connections::config(&tenant, if postgres { &["tenant_a"] } else { &[] }),
            );
            config.database.default = "central".into();
        })
}
