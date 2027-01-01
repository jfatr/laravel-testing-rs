// The connections of the database besides the default one: `DB::connection('legacy')`, `Schema::connection('legacy')`,
// and one that the test describes with `config(['database.connections.legacy' => ...])`. The application in Rust has
// them by the same name, so what the test writes in one the application reads there.

use super::facades::CONNECTION;

const BUILDER: &str = "Illuminate\\Database\\Schema\\Builder";
const PDO: &str = "PDO";
const SETTING: &str = "database.connections.";
/// The setting that makes `DB::transaction()` of the test a savepoint, which the whole application is in.
#[cfg(not(php_application))]
pub const SHARED: &str = "laravel-test.shared-transactions";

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

/// The table of a query within the one that runs, when both are of the same connection.
pub fn beside(table: &str) -> Option<&str> {
    match of(table) {
        Some((name, table)) => (current_name() == name).then_some(table),
        None => CURRENT.with_borrow(Option::is_none).then_some(table),
    }
}

/// A query with the name of the connection that the evaluator queries now, for another to have it inside.
pub fn named(query: &Value) -> Result<Value> {
    let (class, table, conditions, orders, limit) = query_parts(query)?;
    Ok(match CURRENT.with_borrow(Clone::clone) {
        Some(name) if of(&table).is_none() => query_with(class, &marked(&name, &table), conditions, orders, limit),
        // Laravel writes its SQL here: a later change of the query is not of the one that has it inside.
        _ => query_with(class, &table, conditions, orders, limit),
    })
}

/// What a method of a query of another connection takes: a query there is keeps the connection that it has.
pub fn given(name: &str, args: &[Value]) -> Result<Vec<Value>> {
    let taken = |arg: &Value| {
        if !name.ends_with("In") || arg.plain_entry(&text("__query")).is_none() {
            return Ok(arg.clone());
        }
        let query = named(arg)?;
        if of(&query_parts(&query)?.1).is_none() {
            return Err(format!("needs PHP (->{name}() of a query of another connection)").into());
        }
        Ok(query)
    };
    args.iter().map(taken).collect()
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

/// What a connection of PostgreSQL has in Laravel when nobody says another thing.
const USUAL: [(&str, &str); 5] = [("charset", "\"utf8\""), ("prefix", "\"\""), ("prefix_indexes", "true"), ("sslmode", "\"prefer\""), ("url", "null")];

/// `config(['database.connections.legacy' => [...]])`: the default connection with another path of schemas, or of another
/// server, user or database, which is what a test can say of a database of its own. Whether it was one of these.
pub fn configure(key: &str, value: &Value) -> Result<bool> {
    let Some(name) = key.strip_prefix(SETTING).filter(|name| !name.contains('.')) else { return Ok(false) };
    let Array(settings) = value else { return Ok(false) };
    let base = read_config(&format!("{SETTING}pgsql"), None)?;
    let driver = value.plain_entry(&text("driver")).unwrap_or(&Null);
    if *driver != text("pgsql") {
        return Err(format!("needs PHP (config('{key}') with the driver {}, which the connection of the application in Rust doesn't have)", shown(driver)).into());
    }
    let mut path = Vec::new();
    let mut moves = Vec::new();
    for (setting, value) in settings {
        if *setting == text("search_path") {
            path = match value {
                Array(names) => names.iter().map(|(_, name)| string(name)).collect::<Result<_>>()?,
                names => string(names)?.split(',').map(|name| name.trim().trim_matches('"').to_owned()).collect(),
            };
        } else if base.plain_entry(setting) != Some(value) {
            let setting = string(setting)?;
            let is_usual = base.plain_entry(&text(&setting)).is_none() && USUAL.iter().any(|(name, json)| *name == setting && parse_json(json.as_bytes()).as_ref() == Some(value));
            match setting.as_str() {
                "host" | "port" | "username" | "password" | "database" => moves.push((setting, string(value)?)),
                _ if is_usual => {}
                _ => return Err(format!("needs PHP (config('{key}') with another {setting} than the connection of the tests, which laravel-rust has no place for)").into()),
            }
        }
    }
    let path: Vec<String> = path.iter().map(|schema| format!("\"{}\"", schema.replace('"', "\"\""))).collect();
    let mut connection = own()?;
    for (field, given) in moves {
        let laravel::config::database::Source::Url(url) = &mut connection.source else {
            return Err(format!("needs PHP (config('{key}') of another {field}, when the application in Rust has no address of its connection)").into());
        };
        *url = settings::moved(url, &field, &given).ok_or("the address of a connection")?;
    }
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
        let name = string(&scalar("SELECT current_database()", &Null)?)?;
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
        ("DB", "select", [sql]) => super::steps::list_of(rows(&string(sql)?, &Null)?),
        ("DB", "select", [sql, bindings @ Array(_)]) => super::steps::list_of(rows(&string(sql)?, bindings)?),
        ("DB", "update" | "delete" | "affectingStatement", [sql, rest @ ..]) if matches!(rest, [] | [Array(_)]) => {
            let (written, values) = marked_query(&string(sql)?, rest.first().unwrap_or(&Null))?;
            let count = super::data::execute(&written, values)?;
            super::data::schema_changed(&written);
            Int(count)
        }
        ("DB", "statement" | "insert", [sql, rest @ ..]) if matches!(rest, [] | [Array(_)]) => {
            let (written, values) = marked_query(&string(sql)?, rest.first().unwrap_or(&Null))?;
            super::data::run_statement(&written, values)?;
            super::data::schema_changed(&written);
            Bool(true)
        }
        // PDO sends it as it is, so it may be of several statements.
        ("DB", "unprepared", [sql]) => {
            wait(current()?.query(laravel::db::AssertSqlSafe(string(sql)?)).unprepared()).map_err(super::data::refused_statement)?;
            super::data::schema_changed(&string(sql)?);
            Bool(true)
        }
        ("DB", "selectOne", [sql, rest @ ..]) if matches!(rest, [] | [Array(_)]) => rows(&string(sql)?, rest.first().unwrap_or(&Null))?.into_iter().next().unwrap_or(Null),
        ("DB", "scalar", [sql]) => scalar(&string(sql)?, &Null)?,
        ("DB", "scalar", [sql, bindings @ Array(_)]) => scalar(&string(sql)?, bindings)?,
        ("DB", "beginTransaction", []) => {
            save(&["SAVEPOINT"], super::events::begin(current_name()))?;
            Null
        }
        ("DB", "commit", []) => {
            let level = super::events::level(&current_name()).ok_or("needs PHP (DB::commit() of a transaction that the test didn't begin)")?;
            save(&["RELEASE SAVEPOINT"], level)?;
            super::events::end(true)?;
            Null
        }
        ("DB", "rollBack", []) => {
            let level = super::events::level(&current_name()).ok_or("needs PHP (DB::rollBack() of a transaction that the test didn't begin)")?;
            save(&["ROLLBACK TO SAVEPOINT", "RELEASE SAVEPOINT"], level)?;
            super::events::end(false)?;
            Null
        }
        _ => return Ok(None),
    }))
}

#[cfg(not(php_application))]
pub fn is_shared() -> bool {
    STATE.with_borrow(|state| state.config.iter().any(|(key, _)| key == SHARED))
}

/// `DB::transaction()` as its two halves. What the application leaves for after a commit doesn't wait for this one.
#[cfg(not(php_application))]
pub fn shared_transaction(callback: &Value) -> Result<Value> {
    static_call("DB", "beginTransaction", &[])?;
    let done = catching(|| invoke(callback, Vec::new()));
    static_call("DB", if done.is_ok() { "commit" } else { "rollBack" }, &[])?;
    done
}

fn current_name() -> String {
    CURRENT.with_borrow(|name| name.clone().unwrap_or_default())
}

/// A transaction that the test begins is a savepoint in that of its case, as Laravel has it under RefreshDatabase. A
/// connection without one of the case would need the statements of a transaction of its own.
///
/// On PostgreSQL laravel-rust releases its own savepoint, `laravel_checkout`, before each query of a test, and with it
/// all those that came later. That of the test goes under it.
fn save(commands: &[&str], level: usize) -> Result<()> {
    let connection = current()?;
    let mut statements: Vec<String> = commands.iter().map(|command| format!("{command} {}{level}", super::facades::SAVEPOINT)).collect();
    if connection.driver() == laravel::db::Driver::Postgres {
        if commands == ["SAVEPOINT"] {
            statements.insert(0, "RELEASE SAVEPOINT laravel_checkout".to_owned());
        }
        statements.push("SAVEPOINT laravel_checkout".to_owned());
    }
    let sql = statements.join("; ");
    wait(connection.query(laravel::db::AssertSqlSafe(sql.clone())).unprepared()).map_err(|error| format!("needs PHP ({sql}: {error:#})"))?;
    Ok(())
}

/// The one column of the one row, with the type that PDO gives it.
fn scalar(sql: &str, bindings: &Value) -> Result<Value> {
    let Some((_, mut columns)) = rows(sql, bindings)?.first().and_then(plain_object) else { return Ok(Null) };
    if columns.len() > 1 {
        return Err("needs PHP (DB::scalar() of several columns)".into());
    }
    Ok(columns.pop().map_or(Null, |(_, value)| value))
}

fn marked_query(sql: &str, bindings: &Value) -> Result<(String, Vec<Value>)> {
    super::language::with_marks(sql, bindings)?.ok_or_else(|| "needs PHP (a query whose marks aren't its values)".into())
}

/// The rows of a query, as objects, with the values that PDO gives.
fn rows(sql: &str, bindings: &Value) -> Result<Vec<Value>> {
    let (written, values) = marked_query(sql.trim().trim_end_matches(';'), bindings)?;
    // One that writes and gives rows can't be part of another query.
    let first = written.trim_start_matches(['(', ' ', '\n']).split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    if !matches!(first.as_str(), "select" | "with" | "values" | "table") {
        return Err(format!("needs PHP (the rows of a query that begins with {first})").into());
    }
    // By their place: two columns may have one name.
    let values_of = "(SELECT json_agg(json_build_array(key, value)) FROM json_each(row_to_json(rows_of_the_test)))";
    let texts = "(SELECT json_agg(value) FROM json_each_text(row_to_json(rows_of_the_test)))";
    let rows = super::data::typed_rows(&format!("SELECT json_build_array({values_of}, {texts})::text, rows_of_the_test.* FROM ({written}\n) AS rows_of_the_test"), values)?;
    rows.into_iter()
        .map(|(row, types)| {
            let mut parts = array_items(row).into_iter().map(|(_, part)| part);
            let given = array_items(parts.next().unwrap_or(Null));
            let texts = array_items(parts.next().unwrap_or(Null));
            if given.len() != types.len() || texts.len() != types.len() {
                return Err("the columns of a row".into());
            }
            let mut columns = Vec::new();
            for (((_, pair), (_, text)), of) in given.into_iter().zip(texts).zip(types) {
                let pair: Vec<Value> = array_items(pair).into_iter().map(|(_, part)| part).collect();
                let [name, value] = pair.as_slice() else { return Err("a column of a row".into()) };
                // PDO keeps the last value of a name, in the place of the first.
                super::events::put(&mut columns, &string(name)?, of.map_or(Ok(Null), |of| as_pdo(&of, value.clone(), text))?);
            }
            Ok(object("stdClass", columns))
        })
        .collect()
}

/// The value of a column as PDO gives it: a number that is whole, a boolean, and else the text of PostgreSQL, which JSON
/// writes in the same way but for a date with its time.
fn as_pdo(of: &str, value: Value, written: Value) -> Result<Value> {
    match of {
        "int2" | "int4" | "int8" | "bool" => Ok(value),
        "numeric" | "json" | "jsonb" => Ok(written),
        "timestamp" => Ok(text(&string(&written)?.replacen('T', " ", 1))),
        "float4" | "float8" | "bytea" | "timestamptz" => Err(format!("needs PHP (a value of the type {of} as PDO gives it)").into()),
        _ if matches!(value, Text(_)) => Ok(value),
        _ => Err(format!("needs PHP (a value of the type {of} as PDO gives it)").into()),
    }
}

/// Does the work in the transaction that the test has open: a query of the application on that connection joins it, as
/// on the one connection that PHP has by each name. What waits inside the work is in it already.
#[cfg(not(php_application))]
pub fn inside(transaction: laravel::db::Transaction<'static>, work: std::pin::Pin<Box<dyn Future<Output = ()> + '_>>) {
    /// Gives it back also when the work panics.
    struct Back(Option<laravel::db::Transaction<'static>>);
    impl Drop for Back {
        fn drop(&mut self) {
            let transaction = self.0.take();
            super::rust_backend::open(|open| {
                if let Some((_, held)) = open {
                    *held = transaction;
                }
            });
        }
    }
    let mut held = Back(Some(transaction));
    let Some(transaction) = held.0.as_mut() else { return };
    let ran = super::rust_backend::wait_alone(transaction.scope(async move |_| {
        work.await;
        Ok(())
    }));
    ran.expect("a transaction runs what it is given");
}

/// `DB::connection('stats')->beginTransaction()`, `->commit()` and `->rollBack()`.
#[cfg(not(php_application))]
fn transaction(connection: &str, name: &str) -> Result<Value> {
    use super::rust_backend::open;
    let failed = |error: laravel::Error| -> Box<dyn std::error::Error> { format!("->{name}() of the connection {connection}: {error:#}").into() };
    let is_open = match open(|open| open.as_ref().map(|(one, held)| one == connection && held.is_some())) {
        // Of another connection, or from what runs in it.
        Some(false) => return Err(format!("needs PHP (->{name}() of the connection {connection}, with a transaction open)").into()),
        found => found.is_some(),
    };
    match name {
        "transactionLevel" => return Ok(Int(is_open.into())),
        "beginTransaction" => {
            // Over the session of the test, the server has one transaction for all: this would be none of its own.
            let session = || scalar("SELECT pg_backend_pid()", &Null);
            if is_open || session()? == on(connection, session)? {
                return Err(format!("needs PHP (->{name}() of the connection {connection} inside a transaction)").into());
            }
            let begun = wait(laravel::db::connection(connection).map_err(failed)?.begin()).map_err(failed)?;
            open(|open| *open = Some((connection.to_owned(), Some(begun))));
            // The cases that run at once share that database, where the rows of an open transaction would hold up those of
            // the others, or be held up by them. They take turns until each one ends its own.
            on(connection, || scalar("SELECT pg_advisory_xact_lock(6005193184)::text", &Null))?;
        }
        _ => match open(Option::take) {
            Some((_, Some(begun))) if name == "commit" => wait(begun.commit()).map_err(failed)?,
            Some((_, Some(begun))) => wait(begun.rollback()).map_err(failed)?,
            _ if name == "rollBack" => {}
            _ => return Err(format!("needs PHP (->commit() of the connection {connection} without a transaction)").into()),
        },
    }
    Ok(Null)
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
        super::data::schema_changed(&string(sql)?);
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
    if class == CONNECTION && name == "getName" && args.is_empty() {
        return properties.into_iter().next().map_or_else(|| read_config("database.default", None), |(_, name)| Ok(name)).map(Some);
    }
    #[cfg(not(php_application))]
    if let ("DB", "beginTransaction" | "rollBack" | "commit" | "transactionLevel", [], Some((_, connection))) = (owner, name, args, properties.first()) {
        return transaction(&string(connection)?, name).map(Some);
    }
    let work = || super::static_call(&format!("Illuminate\\Support\\Facades\\{owner}"), name, args.to_vec());
    match properties.first() {
        Some((_, connection)) if owner == "DB" && name == "disconnect" && args.is_empty() => static_call("DB", name, std::slice::from_ref(connection)),
        Some(_) if name == "setEventDispatcher" => work().map(|_| Some(target.clone())),
        Some((_, connection)) => on(&string(connection)?, work).map(Some),
        None if matches!(name, "getDriverName" | "beforeExecuting") => Ok(None),
        None => work().map(Some),
    }
}
