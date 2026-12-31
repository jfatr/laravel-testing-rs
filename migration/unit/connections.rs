// The connections of the database besides the default one: `DB::connection('legacy')`, `Schema::connection('legacy')`,
// and one that the test describes with `config(['database.connections.legacy' => ...])`. The application in Rust has
// them by the same name, so what the test writes in one the application reads there.

use super::facades::CONNECTION;

const BUILDER: &str = "Illuminate\\Database\\Schema\\Builder";
const PDO: &str = "PDO";
const SETTING: &str = "database.connections.";

thread_local! {
    /// The connection that a step works on, when it isn't the default one.
    static CURRENT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The connection that the evaluator queries now.
pub fn current() -> Result<laravel::db::Connection> {
    match CURRENT.with_borrow(Clone::clone) {
        Some(name) => laravel::db::connection(&name),
        None => laravel::db::default_connection(),
    }
    .map_err(|error| error.to_string().into())
}

/// The name of a table for what is remembered of it: another connection has a table of its own by the same name.
pub fn known(table: &str) -> String {
    CURRENT.with_borrow(|name| name.as_ref().map_or_else(|| table.to_owned(), |name| marked(name, table)))
}

fn marked(name: &str, table: &str) -> String {
    format!("@{name}:{table}")
}

/// The connection and the table of a query that isn't of the default one.
pub fn of(table: &str) -> Option<(&str, &str)> {
    table.strip_prefix('@')?.split_once(':')
}

/// Does the work on a connection. A query that it gives goes on there.
pub fn on(name: &str, work: impl FnOnce() -> Result<Value>) -> Result<Value> {
    struct Back(Option<String>);
    impl Drop for Back {
        fn drop(&mut self) {
            CURRENT.set(self.0.take());
        }
    }
    let _back = Back(CURRENT.replace(Some(name.to_owned())));
    let value = work()?;
    if value.plain_entry(&text("__query")).is_none() {
        return Ok(value);
    }
    let (class, table, conditions, orders, limit) = query_parts(&value)?;
    Ok(if of(&table).is_some() { value } else { query_with(class, &marked(name, &table), conditions, orders, limit) })
}

/// `config(['database.connections.legacy' => [...]])`: the default connection with another path of schemas, which is
/// what a test can say of a database of its own. Whether it was one of these.
pub fn configure(key: &str, value: &Value) -> Result<bool> {
    let Some(name) = key.strip_prefix(SETTING).filter(|name| !name.contains('.')) else { return Ok(false) };
    let Array(settings) = value else { return Ok(false) };
    let base = read_config(&format!("{SETTING}pgsql"), None)?;
    let mut path = Vec::new();
    for (setting, value) in settings {
        if *setting == text("search_path") {
            path = match value {
                Array(names) => names.iter().map(|(_, name)| string(name)).collect::<Result<_>>()?,
                names => string(names)?.split(',').map(|name| name.trim().trim_matches('"').to_owned()).collect(),
            };
        } else if base.plain_entry(setting) != Some(value) {
            return Err(format!("needs PHP (config('{key}') of another server or with another {})", string(setting)?).into());
        }
    }
    let path: Vec<String> = path.iter().map(|schema| format!("\"{}\"", schema.replace('"', "\"\""))).collect();
    let mut connection = own()?;
    if !path.is_empty() {
        connection = connection.initialize(laravel::db::AssertSqlSafe(format!("set search_path to {}", path.join(", "))));
    }
    laravel::db::manager().add_connection(name, connection);
    Ok(true)
}

/// The connection of the case, whose database is one of its own and not the one that the configuration names.
fn own() -> Result<laravel::config::database::ConnectionConfig> {
    let connection = laravel::db::default_connection().map_err(|error| error.to_string())?;
    let mut config = connection.configuration().clone();
    if let laravel::config::database::Source::Url(url) = &mut config.source {
        let name = string(&scalar("SELECT current_database()", &[])?)?;
        let (address, options) = url.split_once('?').map_or((url.as_str(), None), |(address, options)| (address, Some(options)));
        let server = address.rsplit_once('/').map_or(address, |(server, _)| server);
        *url = format!("{server}/{name}{}", options.map_or(String::new(), |options| format!("?{options}")));
    }
    Ok(config)
}

fn is_default(name: &str) -> bool {
    laravel::db::manager().default_connection_name() == name || read_config("database.default", None).is_ok_and(|default| default == text(name))
}

pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (facade(class), name, args) {
        ("DB", "raw", [sql @ (Text(_) | Int(_) | Float(_))]) => object(super::language::EXPRESSION, vec![("value".into(), sql.clone())]),
        ("DB", "connection", [Null]) => object(CONNECTION, Vec::new()),
        ("DB" | "Schema", "connection", [name @ Text(_)]) => {
            let kind = if facade(class) == "DB" { CONNECTION } else { BUILDER };
            object(kind, if is_default(&string(name)?) { Vec::new() } else { vec![("name".into(), name.clone())] })
        }
        ("DB", "purge", [name @ Text(_)]) if !is_default(&string(name)?) => {
            laravel::db::manager().purge(&string(name)?);
            Null
        }
        // The one of the case has the transaction with its rows, which would be lost.
        ("DB", "disconnect", []) if CURRENT.with_borrow(Option::is_some) => {
            current()?.disconnect();
            Null
        }
        ("DB", "disconnect", [name @ Text(_)]) if !is_default(&string(name)?) => {
            laravel::db::manager().disconnect(&string(name)?);
            Null
        }
        ("DB", "select", [sql]) => super::steps::list_of(selected(&string(sql)?, &[])?),
        ("DB", "select", [sql, Array(bindings)]) => super::steps::list_of(selected(&string(sql)?, bindings)?),
        ("DB", "update" | "delete" | "affectingStatement", [sql, rest @ ..]) if matches!(rest, [] | [Array(_)]) => {
            let bindings = array_items(rest.first().cloned().unwrap_or(Null));
            let written = numbered(&string(sql)?, &bindings)?;
            Int(super::data::execute(&written, bindings.into_iter().map(|(_, value)| value).collect())?)
        }
        ("DB", "scalar", [sql]) => scalar(&string(sql)?, &[])?,
        ("DB", "scalar", [sql, Array(bindings)]) => scalar(&string(sql)?, bindings)?,
        _ => return Ok(None),
    }))
}

/// The one column of the one row, with the type that PDO gives it.
fn scalar(sql: &str, bindings: &[(Value, Value)]) -> Result<Value> {
    let row = rows(sql, bindings)?.into_iter().next().and_then(|row| plain_object(&row));
    Ok(row.and_then(|(_, columns)| columns.into_iter().next()).map_or(Null, |(_, value)| value))
}

/// The rows of `DB::select()`. JSON writes a date and a decimal in another way than PDO.
fn selected(sql: &str, bindings: &[(Value, Value)]) -> Result<Vec<Value>> {
    let rows = rows(sql, bindings)?;
    let is_other = |value: &Value| match value {
        Float(_) => true,
        Text(bytes) => bytes.len() >= 19 && bytes[4] == b'-' && bytes[10] == b'T' && bytes[13] == b':',
        _ => false,
    };
    if rows.iter().filter_map(plain_object).any(|(_, columns)| columns.iter().any(|(_, value)| is_other(value))) {
        return Err("needs PHP (DB::select() of a date or a decimal)".into());
    }
    Ok(rows)
}

/// The rows of a query, as objects.
fn numbered(sql: &str, bindings: &[(Value, Value)]) -> Result<String> {
    if sql.matches('?').count() != bindings.len() {
        return Err("needs PHP (a query whose marks aren't its values)".into());
    }
    let mut parts = sql.split('?');
    let mut written = parts.next().unwrap_or_default().to_owned();
    for (index, part) in parts.enumerate() {
        written += &format!("${}{part}", index + 1);
    }
    Ok(written)
}

fn rows(sql: &str, bindings: &[(Value, Value)]) -> Result<Vec<Value>> {
    let written = numbered(sql, bindings)?;
    let bindings = bindings.iter().map(|(_, value)| string(value)).collect::<Result<_>>()?;
    let rows = query_json(&format!("SELECT to_json(row_to_json(rows_of_the_test))::text FROM ({written}) AS rows_of_the_test"), bindings)?;
    rows.into_iter()
        .map(|row| Ok(object("stdClass", array_items(row).into_iter().map(|(name, value)| Ok((string(&name)?, value))).collect::<Result<_>>()?)))
        .collect()
}

/// The PDO of a connection, for a statement that a test runs under Laravel: it goes where the queries of the
/// connection go, in the transaction that is open there.
fn pdo(class: &str, properties: Vec<(String, Value)>, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if class == CONNECTION {
        // One that a function of `DB::beforeExecuting()` got tells its name in another way.
        let named = properties.into_iter().find(|(name, _)| matches!(name.as_str(), "name" | "getName()"));
        return Ok(Some(object(PDO, named.map(|(_, name)| ("name".into(), name)).into_iter().collect())));
    }
    let ("exec", [sql @ Text(_)]) = (name, args) else { return Err(format!("needs PHP ({class}->{name}())").into()) };
    let run = || {
        let done = wait(current()?.query(laravel::db::AssertSqlSafe(string(sql)?)).unprepared()).map_err(|error| format!("needs PHP (PDO->exec(): {error:#})"))?;
        Ok(Int(i64::try_from(done.rows_affected())?))
    };
    match properties.first().map(|(_, name)| string(name)).transpose()?.filter(|name| !is_default(name)) {
        Some(name) => on(&name, run),
        None => run(),
    }
    .map(Some)
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    if cfg!(not(php_application)) && (class == PDO || class == CONNECTION && matches!((name, args), ("getPdo", []))) {
        return pdo(&class, properties, name, args);
    }
    let owner = match class.as_str() {
        CONNECTION => "DB",
        BUILDER => "Schema",
        _ => return Ok(None),
    };
    // The name of a connection that a listener got is not one to work on.
    if properties.iter().any(|(name, _)| name != "name") {
        return Ok(None);
    }
    let work = || super::static_call(&format!("Illuminate\\Support\\Facades\\{owner}"), name, args.to_vec());
    match properties.first() {
        Some((_, connection)) if owner == "DB" && name == "disconnect" && args.is_empty() => static_call("DB", name, std::slice::from_ref(connection)),
        Some((_, connection)) => on(&string(connection)?, work).map(Some),
        None if matches!(name, "getDriverName" | "beforeExecuting") => Ok(None),
        None => work().map(Some),
    }
}
