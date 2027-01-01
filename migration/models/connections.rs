//! The connections of the application's models.
//!
//! A model whose `#[model]` says `connection = "..."` always goes to that one. The others go to the
//! default connection, or to the one that `db::using_connection` gives while something runs, as
//! Eloquent's go to `database.default`.
//!
//! The application defines each connection of [`NAMED`] in its configuration, with [`config`]. A
//! test, or a process of one tenant, chooses the tenant of a named connection with [`choose`], and
//! the tenant of the models that name none with [`within`]. Each test application has connections of
//! its own, so tests that run at once may choose different tenants.
//!
//! Requests of several tenants in one application are not supported for models that name a connection
//! that changes with the tenant: `.connection(name)` moves that query and the writes of its rows, but
//! their relations to models that name one, their hooks and their methods still go to the shared name.
/*TENANTS*/
use std::hash::{DefaultHasher, Hash, Hasher};

use laravel::config::database::ConnectionConfig;
use laravel::db::{self, AssertSqlSafe, Builder};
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

/// From now on, the models of the connection `name` go to `schemas` of `url`: those of a tenant. It
/// is so for the whole application: in a middleware, a request would read the tenant of another.
pub fn choose(name: &str, url: &str, schemas: &[&str]) {
    db::manager().add_connection(name, config(url, schemas));
}

/// Runs `work` with the models that name no connection in `schemas` of `url`: those of a tenant.
/// Its connection stays for the next time. Its name begins with `tenant` and says `url` and `schemas`
/// too, so it is never another connection of that name: `db::connection(tenant)` does not find it.
pub async fn within<F: Future>(tenant: &str, url: &str, schemas: &[&str], work: F) -> F::Output {
    let mut place = DefaultHasher::new();
    (url, schemas).hash(&mut place);
    let name = format!("{tenant}#{:016x}", place.finish());
    if !db::manager().connection_names().contains(&name) {
        choose(&name, url, schemas);
    }
    db::using_connection(name, work).await
}

/// `query`, of what a row relates to, on the connection `on` of that row, as Eloquent does when the
/// related model names none. A row of the default connection has none to say.
pub fn beside<T>(query: Builder<T>, on: Option<&str>) -> Builder<T> {
    match on {
        Some(on) => query.connection(on),
        None => query,
    }
}
