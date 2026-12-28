//! The connections of the application's models.
//!
//! A model whose `#[model]` says `connection = "..."` always goes to that one. The others go to the
//! default connection, or to the one that `db::using_connection` gives while something runs, as
//! Eloquent's go to `database.default`.
//!
//! The application defines each connection of [`NAMED`] in its configuration, with [`config`]. A
//! test, or a middleware, chooses the tenant of a named connection with [`choose`], and the tenant of
//! the models that name none with [`within`]. Each test application has connections of its own, so
//! tests that run at once may choose different tenants.
/*TENANTS*/
use laravel::config::database::ConnectionConfig;
use laravel::db::{self, AssertSqlSafe};
/*CONNECTIONS*/

/// A connection to `url` that keeps dates to the second, as Eloquent does. On PostgreSQL, a table
/// without a schema is looked for in `schemas`, in order: pass none for the server's `search_path`,
/// and none for the other databases, where a tenant has a database or a file of its own.
pub fn config(url: &str, schemas: &[&str]) -> ConnectionConfig {
    let config = ConnectionConfig::new(url).time_precision(0);
    if schemas.is_empty() {
        return config;
    }
    let path: Vec<String> = schemas.iter().map(|schema| format!("\"{}\"", schema.replace('"', "\"\""))).collect();
    config.initialize(AssertSqlSafe(format!("set search_path to {}", path.join(", "))))
}

/// From now on, the models of the connection `name` go to `schemas` of `url`: those of a tenant.
pub fn choose(name: &str, url: &str, schemas: &[&str]) {
    db::manager().add_connection(name, config(url, schemas));
}

/// Runs `work` with the models that name no connection in `schemas` of `url`: those of a tenant.
/// `tenant` names its connection, which stays for the next time.
pub async fn within<F: Future>(tenant: &str, url: &str, schemas: &[&str], work: F) -> F::Output {
    if !db::manager().connection_names().iter().any(|name| name == tenant) {
        choose(tenant, url, schemas);
    }
    db::using_connection(tenant, work).await
}
