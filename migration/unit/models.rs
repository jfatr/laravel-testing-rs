// The data of a browser test, over the application's own models: `cargo laravel-test browser` compiles this
// inside backend.rs (`cfg(rust_data)`), and `suite rust` leaves it out.
//
// A row that a factory, `create()` or `update()` writes goes through a model of laravel-rust: the
// application's own (`app::models::Task`) when the page is served by the application in Rust, and the one
// that `cargo laravel-test models` writes from the PHP when it is served by the application in PHP. Its
// hooks are the observers. The evaluator above keeps each row as PHP's model has it: the text of each
// column, which casts turn into what `$task->due_at` reads.
use laravel::db::{AssertSqlSafe, Driver, Row};
use laravel::model::{Column, CreateBuilder, Model as Typed, UpdateBuilder};

/// A model of laravel-rust under its PHP class.
pub struct TypedModel {
    pub class: &'static str,
    /// Why its rows need PHP: something that happens when one is made has no Rust form.
    pub gap: Option<&'static str>,
    /// Why changing or deleting its rows needs PHP.
    pub updates: Option<&'static str>,
    pub columns: fn() -> Vec<&'static str>,
    pub create: fn(Vec<Layer>, bool, &Array_) -> Result<Value>,
    pub update: fn(&Value, &Array_) -> Result<()>,
    pub delete: fn(&Value) -> Result<()>,
    /// The states that its factory has in Rust.
    pub states: &'static [&'static str],
    pub sign_in: Option<fn(&Value) -> Result<()>>,
    /// Hears the application sign its users in and out by itself, which ends `actingAs()`.
    #[cfg(not(php_application))]
    pub signed: Option<fn(&mut laravel::event::Dispatcher, crate::browser_data::Signed)>,
}

/// The columns of a row and what each one stores.
pub type Array_ = [(String, Value)];

/// A state of a factory: one of its methods with its arguments, or columns.
#[derive(Clone)]
pub enum Layer {
    State(String, Vec<Value>),
    Columns(Vec<(String, Value)>),
}

/// How a column of a model takes a value that the database decoded.
pub struct Setter<M: Typed> {
    name: &'static str,
    /// `Issue.user_id`, as the factory calls a column that it computes from others.
    given: &'static str,
    create: Box<dyn Fn(CreateBuilder<M>, &Row) -> laravel::Result<CreateBuilder<M>> + Send + Sync>,
    update: Box<dyn for<'a> Fn(UpdateBuilder<'a, M>, &Row) -> laravel::Result<UpdateBuilder<'a, M>> + Send + Sync>,
}

pub fn setter<M: Typed, T: laravel::db::Decode + Send + 'static>(model: &str, column: Column<M, T>) -> Setter<M>
where
    Column<M, T>: laravel::model::ColumnsOf<M, Value = T>,
{
    let name = column.name();
    Setter {
        name,
        given: Box::leak(format!("{model}.{name}").into_boxed_str()),
        create: Box::new(move |create, row| Ok(create.set(column, row.try_get::<T>(name)?))),
        update: Box::new(move |update, row| Ok(update.set(column, row.try_get::<T>(name)?))),
    }
}

/// Tells the factory that a state gave that column, which it does not compute from others then. The models of
/// the application itself compute none.
fn given_to_row(column: &'static str) {
    #[cfg(php_application)]
    app::fake::give(column);
}

/// An argument of a factory's state, as the type that it declares.
pub fn argument<T: serde::de::DeserializeOwned>(arguments: &[Value], index: usize) -> Result<T> {
    let value = arguments.get(index).ok_or_else(|| format!("the state needs its argument {}", index + 1))?;
    let mut json = String::new();
    encode_json(value, &mut json)?;
    serde_json::from_str(&json).map_err(|error| format!("needs PHP (the argument {} of a state: {error})", shown(value)).into())
}

/// A model that a factory's state takes, by the key of the one that the test gives.
pub fn parent<M: Typed>(arguments: &[Value], index: usize) -> Result<M> {
    let value = arguments.get(index).ok_or_else(|| format!("the state needs its argument {}", index + 1))?;
    find(&super::key(value)?)
}

/// The arguments of a state with the defaults, as JSON, of the last ones that the test leaves out.
pub fn defaults(mut arguments: Vec<Value>, known: &[Option<&str>]) -> Result<Vec<Value>> {
    for default in known.iter().skip(arguments.len()) {
        let Some(value) = default.and_then(|json| parse_json(json.as_bytes())) else { break };
        arguments.push(value);
    }
    Ok(arguments)
}

/// An argument that may not be there, or be null.
pub fn optional<T>(arguments: &[Value], index: usize, read: fn(&[Value], usize) -> Result<T>) -> Result<Option<T>> {
    match arguments.get(index) {
        None | Some(Null) => Ok(None),
        Some(_) => read(arguments, index).map(Some),
    }
}

/// The models of a list, or of the arguments of a variadic parameter.
pub fn parents<M: Typed>(arguments: &[Value], index: usize) -> Result<Vec<M>> {
    let given: Vec<Value> = match arguments.get(index) {
        Some(list @ Array(_)) => array_items(list.clone()).into_iter().map(|(_, item)| item).collect(),
        _ => arguments.iter().skip(index).cloned().collect(),
    };
    given.iter().map(|model| find(&super::key(model)?)).collect()
}

/// The columns of `row` that the model has a setter for; one that it lacks fails the case.
pub fn columns_of<'a, M: Typed>(setters: &'a [Setter<M>], class: &str, row: &Array_) -> Result<Vec<&'a Setter<M>>> {
    row.iter()
        .map(|(column, _)| {
            setters
                .iter()
                .find(|setter| setter.name == column)
                .ok_or_else(|| format!("the model of {} in Rust has no column {column}", short(class)).into())
        })
        .collect()
}

/// Sets decoded columns on a create, checked before on another one.
pub fn state_of<M: Typed>(setters: &'static [Setter<M>], class: &'static str, row: &Array_) -> Result<impl Fn(CreateBuilder<M>) -> CreateBuilder<M> + Send + Sync + 'static> {
    let chosen = columns_of(setters, class, row)?;
    let decoded = std::sync::Arc::new(decoded(M::META.table, row)?);
    let mut scratch = CreateBuilder::<M>::new();
    for setter in &chosen {
        scratch = (setter.create)(scratch, &decoded).map_err(|error| written(class, setter.name, &error))?;
    }
    drop(scratch);
    Ok(move |mut create: CreateBuilder<M>| {
        for setter in &chosen {
            create = (setter.create)(create, &decoded).expect("the same row was decoded before");
        }
        create
    })
}

fn written(class: &str, column: &str, error: &laravel::Error) -> Box<dyn std::error::Error> {
    format!("the model of {} in Rust doesn't take what the test gives to {column}: {error:#}", short(class)).into()
}

/// The key of a model that was written, as PHP reads it.
pub fn key_value<M: Typed>(model: &M) -> Result<Value> {
    let json = serde_json::to_string(M::META.key.get(model))?;
    parse_json(json.as_bytes()).ok_or_else(|| "a model without a key".into())
}

/// The model of a key, on the columns that laravel-rust reads.
pub fn find<M: Typed>(key: &Value) -> Result<M> {
    let table = M::META.table;
    let mut binds = Vec::new();
    let condition = condition(table, M::META.key.name(), "=", key, &mut binds)?;
    let sql = format!("SELECT * FROM {} AS t WHERE {condition}", quoted(table)?);
    let found = wait(query(&sql, binds)?.select_one_as::<M>()).map_err(database_error)?;
    found.ok_or_else(|| Box::new(Failed(format!("No query results for model [{}] {}", M::META.name, shown(key)))) as Box<dyn std::error::Error>)
}

pub fn update<M: Typed>(setters: &'static [Setter<M>], class: &'static str, key: &Value, row: &Array_) -> Result<()> {
    let chosen = columns_of(setters, class, row)?;
    let decoded = decoded(M::META.table, row)?;
    let mut model = find::<M>(key)?;
    let mut update = UpdateBuilder::new(&mut model);
    for setter in chosen {
        update = (setter.update)(update, &decoded).map_err(|error| written(class, setter.name, &error))?;
    }
    wait(std::future::IntoFuture::into_future(update)).map_err(database_error)
}

macro_rules! typed_model {
    ($class:literal => $name:ident in $module:ident;
        gap: $gap:expr;
        updates: $updates:expr;
        columns: [$($column:ident,)*];
        states: [$($state:literal => |$factory:ident, $arguments:ident| $call:block,)*];
        withs: [$($with:literal => |$with_factory:ident, $row:ident| $with_call:block,)*];
        factory: $made:ident;
        signs_in: $signs_in:ident;) => {
        #[allow(unused_variables, unreachable_code, non_upper_case_globals)]
        pub mod $module {
            use super::*;
            use crate::models::$name;
            use laravel::model::CreateBuilder;

            fn setters() -> &'static [Setter<$name>] {
                static SETTERS: std::sync::OnceLock<Vec<Setter<$name>>> = std::sync::OnceLock::new();
                SETTERS.get_or_init(|| vec![$(setter(stringify!($name), $name::$column)),*])
            }

            fn columns() -> Vec<&'static str> {
                setters().iter().map(Setter::name).collect()
            }

            typed_model!(@create $made $name $class [$($state => |$factory, $arguments| $call,)*] [$($with => |$with_factory, $row| $with_call,)*]);

            fn create(layers: Vec<Layer>, factory: bool, given: &Array_) -> Result<Value> {
                let create = if factory {
                    // create([...]) is one more state.
                    wait(made([layers, vec![Layer::Columns(given.to_vec())]].concat()))?
                } else {
                    state_of(setters(), $class, given)?(CreateBuilder::<$name>::new())
                };
                let model: $name = wait(std::future::IntoFuture::into_future(create)).map_err(database_error)?;
                key_value(&model)
            }

            fn change(key: &Value, row: &Array_) -> Result<()> {
                update::<$name>(setters(), $class, key, row)
            }

            fn delete(key: &Value) -> Result<()> {
                wait(find::<$name>(key)?.delete()).map_err(database_error)
            }

            typed_model!(@sign_in $signs_in $name);

            pub static MODEL: TypedModel = TypedModel {
                class: $class,
                gap: $gap,
                updates: $updates,
                columns,
                create,
                update: change,
                delete,
                states: &[$($state),*],
                sign_in: SIGN_IN,
                #[cfg(not(php_application))]
                signed: SIGNED,
            };
        }
    };
    (@create yes $name:ident $class:literal [$($state:literal => |$factory:ident, $arguments:ident| $call:block,)*] [$($with:literal => |$with_factory:ident, $row:ident| $with_call:block,)*]) => {
        async fn made(layers: Vec<Layer>) -> Result<CreateBuilder<$name>> {
            let mut factory = $name::factory();
            for layer in layers {
                factory = match layer {
                    Layer::Columns(row) if row.is_empty() => factory,
                    Layer::Columns(row) => {
                        // The columns that the factory computes others from tell them their value, unless the
                        // test gives those too.
                        const WITHS: &[&str] = &[$($with),*];
                        let named: Vec<&'static str> = columns_of(setters(), $class, &row)?.into_iter().map(|setter| setter.given).collect();
                        let (read, row): (Vec<_>, Vec<_>) = row.into_iter().partition(|(column, _)| WITHS.contains(&column.as_str()));
                        let state = state_of(setters(), $class, &row)?;
                        let mut factory = factory.state(move |create, _| {
                            named.iter().copied().for_each(given_to_row);
                            create
                        });
                        for (column, value) in read {
                            let values = decoded(<$name as laravel::model::Model>::META.table, &[(column.clone(), value)])?;
                            let said = |error: laravel::Error| written($class, &column, &error);
                            factory = match column.as_str() {
                                $($with => { let $with_factory = factory; let $row = |name: &str| -> Result<_> { values.try_get(name).map_err(|error| said(error.into())) }; $with_call })*
                                _ => factory,
                            };
                        }
                        factory.state(move |create, _| state(create.into()).into())
                    }
                    Layer::State(name, given) => match name.as_str() {
                        $($state => { let $factory = factory; let $arguments = given; $call })*
                        other => return Err(format!("the factory of {} in Rust has no state {other}", short($class)).into()),
                    },
                };
            }
            Ok(factory.create().into())
        }
    };
    (@create no $name:ident $class:literal [$($rest:tt)*] [$($more:tt)*]) => {
        async fn made(_: Vec<Layer>) -> Result<CreateBuilder<$name>> {
            Err(format!("{} has no factory in Rust", short($class)).into())
        }
    };
    (@sign_in no $name:ident) => {
        const SIGN_IN: Option<fn(&Value) -> Result<()>> = None;
        #[cfg(not(php_application))]
        const SIGNED: Option<fn(&mut laravel::event::Dispatcher, crate::browser_data::Signed)> = None;
    };
    (@sign_in yes $name:ident) => {
        // The generated models have no guard: the application in PHP signs its own users in.
        #[cfg(php_application)]
        const SIGN_IN: Option<fn(&Value) -> Result<()>> = None;
        #[cfg(not(php_application))]
        const SIGN_IN: Option<fn(&Value) -> Result<()>> = Some(|key| {
            let user = find::<$name>(key)?;
            crate::browser_data::sign_in(std::sync::Arc::new(move |extensions| laravel_http::auth::RequestUser::acting_as(extensions, user.clone())))
        });
        #[cfg(not(php_application))]
        const SIGNED: Option<fn(&mut laravel::event::Dispatcher, crate::browser_data::Signed)> = Some(|events, signed| {
            use laravel::auth::events::{CurrentDeviceLoggedOut, LoggedIn, LoggedOut};
            let forget = |signed: &crate::browser_data::Signed| {
                let signed = signed.clone();
                move || std::future::ready(drop(signed.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()))
            };
            let (left, went, came) = (forget(&signed), forget(&signed), forget(&signed));
            events.listen_at_dispatch(move |_: laravel::event::Event<LoggedOut<$name>>| left());
            events.listen_at_dispatch(move |_: laravel::event::Event<CurrentDeviceLoggedOut<$name>>| went());
            events.listen_at_dispatch(move |_: laravel::event::Event<LoggedIn<$name>>| came());
        });
    };
}

impl<M: Typed> Setter<M> {
    pub fn name(&self) -> &'static str {
        self.name
    }
}

include!("typed.rs");

fn typed(class: &str) -> Result<&'static TypedModel> {
    MODELS.iter().copied().find(|model| model.class == class).ok_or_else(|| format!("needs PHP ({} has no model in Rust)", short(class)).into())
}

fn whole(gap: Option<&str>) -> Result<()> {
    match gap {
        Some(why) => Err(format!("needs PHP ({why})").into()),
        None => Ok(()),
    }
}

// --- The three databases ---------------------------------------------------------

fn driver() -> Result<Driver> {
    Ok(laravel::db::default_connection().map_err(|error| error.to_string())?.driver())
}

fn mysql() -> Result<bool> {
    Ok(matches!(driver()?, Driver::MySql | Driver::MariaDb))
}

fn quoted(name: &str) -> Result<String> {
    let quoted = quote(name)?;
    Ok(if mysql()? { quoted.replace('"', "`") } else { quoted })
}

fn query(sql: &str, binds: Vec<Value>) -> Result<laravel::db::Query<'static>> {
    let connection = laravel::db::default_connection().map_err(|error| error.to_string())?;
    let mut query = connection.query(AssertSqlSafe(sql.to_owned()));
    for bind in binds {
        query = match bind {
            Null => query.bind(None::<String>),
            Bool(value) => query.bind(value),
            Int(value) => query.bind(value),
            Float(value) => query.bind(value),
            Text(bytes) => query.bind(String::from_utf8(bytes)?),
            other => return Err(format!("{} in a query", shown(&other)).into()),
        };
    }
    Ok(query)
}

/// The keys start again in each case, as in the copy of the template that a case has with the application
/// in PHP. The transaction gives back the rows and not what PostgreSQL counted.
#[cfg(not(php_application))]
pub fn restart_sequences() -> Result<()> {
    if driver()? != Driver::Postgres {
        return Ok(());
    }
    let used = "SELECT format('SELECT setval(%L::regclass, COALESCE(MAX(%I), 0) + 1, false)::text FROM %s', s.oid::regclass, a.attname, d.refobjid::regclass) \
        FROM pg_class s JOIN pg_depend d ON d.objid = s.oid AND d.classid = 'pg_class'::regclass AND d.deptype IN ('a', 'i') \
        JOIN pg_attribute a ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid \
        WHERE CASE WHEN s.relkind = 'S' THEN pg_sequence_last_value(s.oid) END IS NOT NULL";
    for row in select(used, Vec::new())? {
        let restart: String = row.try_get(0).map_err(|error| error.to_string())?;
        select(&restart, Vec::new())?;
    }
    Ok(())
}

fn select(sql: &str, binds: Vec<Value>) -> Result<Vec<Row>> {
    wait(query(sql, binds)?.select()).map_err(database_error)
}

/// The rows of a query whose only column is JSON.
fn json_rows(sql: &str, binds: Vec<Value>) -> Result<Vec<Value>> {
    let mut values = Vec::new();
    for row in select(sql, binds)? {
        let json: Option<String> = row.try_get(0).map_err(|error| error.to_string())?;
        values.push(json.and_then(|json| parse_json(json.as_bytes())).unwrap_or(Null));
    }
    Ok(values)
}

/// A constraint that a write breaks is Laravel's QueryException, which a test may expect.
pub fn database_error(error: laravel::Error) -> Box<dyn std::error::Error> {
    let message = format!("{error:#}");
    let unique = ["unique constraint", "UNIQUE constraint", "Duplicate entry"].iter().any(|text| message.contains(text));
    let broken = unique || ["violates", "constraint failed", "constraint fails", "cannot be null", "doesn't have a default value", "Data too long", "Data truncated"].iter().any(|text| message.contains(text));
    if !broken {
        return message.into();
    }
    let mut classes = vec!["Illuminate\\Database\\QueryException", "PDOException", "RuntimeException", "Exception", "Throwable"];
    if unique {
        classes.insert(0, "Illuminate\\Database\\UniqueConstraintViolationException");
    }
    let classes = Array(classes.into_iter().enumerate().map(|(index, class)| (Int(index as i64), text(class))).collect());
    Box::new(ServiceException { binding: None, code: None, classes, message: text(&message), exception: Null })
}

/// What a column of the database holds: how to read it, and how to give it a value of a test.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Bool,
    Int,
    Float,
    Decimal,
    /// A date, with a time or not, as text.
    Date,
    Json,
    Text,
}

#[derive(Clone)]
struct ColumnType {
    name: String,
    /// The type as the database writes it, for a cast.
    declared: String,
    kind: Kind,
}

/// The columns of a table, read once: every case has the same schema.
fn columns(table: &str) -> Result<std::sync::Arc<Vec<ColumnType>>> {
    static KNOWN: std::sync::Mutex<Option<HashMap<String, std::sync::Arc<Vec<ColumnType>>>>> = std::sync::Mutex::new(None);
    if let Some(found) = KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_with(HashMap::new).get(table) {
        return Ok(found.clone());
    }
    let rows = match driver()? {
        Driver::Postgres => select(
            "SELECT a.attname::text, CASE a.atttypid WHEN 'bpchar'::regtype THEN 'bpchar' WHEN 'bit'::regtype THEN 'varbit' ELSE format_type(a.atttypid, NULL) END::text FROM pg_attribute a WHERE a.attrelid = to_regclass($1) AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum",
            vec![text(&quoted(table)?)],
        )?,
        Driver::Sqlite => select("SELECT name, lower(type) FROM pragma_table_info(?)", vec![text(table)])?,
        _ => select(
            "SELECT CAST(column_name AS CHAR), CAST(lower(column_type) AS CHAR) FROM information_schema.columns WHERE table_schema = database() AND table_name = ? ORDER BY ordinal_position",
            vec![text(table)],
        )?,
    };
    if rows.is_empty() {
        return Err(format!("the table {table} isn't in the database of the case").into());
    }
    let mut found = Vec::new();
    for row in rows {
        let name: String = row.try_get(0).map_err(|error| error.to_string())?;
        let declared: String = row.try_get(1).map_err(|error| error.to_string())?;
        let base = declared.split(['(', ' ']).next().unwrap_or_default();
        let kind = match base {
            "boolean" | "bool" => Kind::Bool,
            "tinyint" if declared.starts_with("tinyint(1)") => Kind::Bool,
            "smallint" | "integer" | "bigint" | "int" | "tinyint" | "mediumint" | "int2" | "int4" | "int8" => Kind::Int,
            "real" | "double" | "float" | "float4" | "float8" => Kind::Float,
            "numeric" | "decimal" => Kind::Decimal,
            "date" | "datetime" | "timestamp" | "time" => Kind::Date,
            "json" | "jsonb" => Kind::Json,
            _ => Kind::Text,
        };
        found.push(ColumnType { name, declared, kind });
    }
    let found = std::sync::Arc::new(found);
    KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_with(HashMap::new).insert(table.to_owned(), found.clone());
    Ok(found)
}

fn column_type(table: &str, column: &str) -> Result<ColumnType> {
    let plain = column.rsplit('.').next().unwrap_or(column);
    columns(table)?.iter().find(|known| known.name == plain).cloned().ok_or_else(|| Box::new(Failed(format!("the table {table} has no column {plain}"))) as Box<dyn std::error::Error>)
}

/// SQLite keeps a date as the text that it is given: laravel-rust gives `2026-01-15T18:45:00+00:00`, with the
/// time of the application's timezone, and Eloquent `2026-01-15 18:45:00`.
fn day_and_time(column: &str) -> String {
    format!("CASE WHEN {column} LIKE '____-__-__T%' THEN replace(substr({column}, 1, 19), 'T', ' ') ELSE {column} END")
}

/// The dates that a model in Rust wrote in SQLite as Eloquent writes them, for the application in PHP.
#[cfg(php_application)]
fn eloquent_dates() -> Result<()> {
    if driver()? != Driver::Sqlite {
        return Ok(());
    }
    for model in MODELS {
        let table = info(model.class)?.table;
        for column in columns(table)?.iter().filter(|column| column.kind == Kind::Date) {
            let (table, name) = (quoted(table)?, quoted(&column.name)?);
            execute(&format!("UPDATE {table} SET {name} = replace(substr({name}, 1, 19), 'T', ' ') WHERE {name} LIKE '____-__-__T%'"), Vec::new())?;
        }
    }
    Ok(())
}

#[cfg(not(php_application))]
fn eloquent_dates() -> Result<()> {
    Ok(())
}

/// An expression with a row of `t` as JSON, each column as PDO gives it to PHP: numbers of a decimal
/// column, dates and JSON are text.
fn row_json(table: &str) -> Result<String> {
    json_object(columns(table)?.iter())
}

fn json_object<'a>(columns: impl Iterator<Item = &'a ColumnType>) -> Result<String> {
    let driver = driver()?;
    let mut parts = Vec::new();
    for column in columns {
        let name = quoted(&column.name)?;
        let read = match (driver, column.kind) {
            (Driver::Postgres, Kind::Bool | Kind::Int | Kind::Float) => format!("t.{name}"),
            (Driver::Postgres, _) => format!("t.{name}::text"),
            (Driver::Sqlite, Kind::Decimal) => format!("CAST(t.{name} AS TEXT)"),
            (Driver::Sqlite, Kind::Date) => day_and_time(&format!("t.{name}")),
            (Driver::Sqlite, _) => format!("t.{name}"),
            (_, Kind::Bool | Kind::Int | Kind::Float) => format!("t.{name}"),
            (_, _) => format!("CAST(t.{name} AS CHAR)"),
        };
        parts.push(format!("'{}', {read}", column.name));
    }
    Ok(match driver {
        // A function takes a hundred arguments: a wide table is several objects.
        Driver::Postgres => format!("({})::text", parts.chunks(40).map(|chunk| format!("jsonb_build_object({})", chunk.join(", "))).collect::<Vec<_>>().join(" || ")),
        Driver::Sqlite => format!("json_object({})", parts.join(", ")),
        _ => format!("CAST(JSON_OBJECT({}) AS CHAR)", parts.join(", ")),
    })
}

fn placeholder(binds: &[Value]) -> Result<String> {
    Ok(if driver()? == Driver::Postgres { format!("${}", binds.len()) } else { "?".to_owned() })
}

/// What a column stores for a value of a test: a model is its key and a list is its JSON.
fn plain(value: &Value) -> Result<Value> {
    Ok(match value {
        object @ Object(_) if model(object).is_some() => key(object)?,
        Array(_) => {
            let mut json = String::new();
            encode_json(value, &mut json)?;
            text(&json)
        }
        other => other.clone(),
    })
}

/// `$n`, as a value of the column.
fn bound(table: &str, column: &str, value: &Value, binds: &mut Vec<Value>) -> Result<String> {
    let known = column_type(table, column)?;
    let value = plain(value)?;
    if driver()? != Driver::Postgres {
        binds.push(match (value, known.kind) {
            (Bool(value), _) => Int(i64::from(value)),
            (value, _) => value,
        });
        return placeholder(binds);
    }
    // PostgreSQL compares values of one type: the text of each one as the column's.
    binds.push(match &value {
        Null => Null,
        Bool(value) => text(if *value { "true" } else { "false" }),
        value => text(&string(value)?),
    });
    Ok(format!("${}::text::{}", binds.len(), known.declared))
}

fn condition(table: &str, column: &str, op: &str, value: &Value, binds: &mut Vec<Value>) -> Result<String> {
    let mut name = format!("t.{}", quoted(column.rsplit('.').next().unwrap_or(column))?);
    if cfg!(not(php_application)) && driver()? == Driver::Sqlite && column_type(table, column)?.kind == Kind::Date {
        name = day_and_time(&name);
    }
    let op = op.to_ascii_lowercase();
    Ok(match (op.as_str(), value) {
        ("=" | "is", Null) => format!("{name} IS NULL"),
        ("!=" | "<>", Null) => format!("{name} IS NOT NULL"),
        ("in" | "not in", values) => {
            let mut list = Vec::new();
            for (_, item) in array_items(values.clone()) {
                list.push(bound(table, column, &item, binds)?);
            }
            match (list.is_empty(), op.as_str()) {
                (true, "in") => "1 = 0".to_owned(),
                (true, _) => "1 = 1".to_owned(),
                (false, _) => format!("{name} {} ({})", op.to_ascii_uppercase(), list.join(", ")),
            }
        }
        ("=" | "!=" | "<>" | "<" | "<=" | ">" | ">=", value) => format!("{name} {op} {}", bound(table, column, value, binds)?),
        ("like" | "not like", value) => {
            binds.push(text(&string(value)?));
            let mark = placeholder(binds)?;
            let read = if driver()? == Driver::Postgres { format!("{name}::text") } else { name };
            // Laravel's `like` on PostgreSQL tells letters apart, and on the others it doesn't.
            format!("{read} {} {mark}", op.to_ascii_uppercase())
        }
        (other, _) => return Err(format!("->where() with {other}").into()),
    })
}

/// A row with these columns, each decoded by the database as its own type.
pub fn decoded(table: &str, row: &Array_) -> Result<Row> {
    let mut binds = Vec::new();
    let mut parts = Vec::new();
    for (column, value) in row {
        let known = column_type(table, column)?;
        let name = quoted(column)?;
        parts.push(match driver()? {
            Driver::Postgres => format!("{} AS {name}", bound(table, column, value, &mut binds)?),
            Driver::Sqlite => {
                let given = bound(table, column, value, &mut binds)?;
                // Eloquent writes a day with a time in SQLite. The application's own model keeps the day alone.
                let day = cfg!(not(php_application)) && column_type(table, column)?.declared == "date";
                if day { format!("substr({given}, 1, 10) AS {name}") } else { format!("{given} AS {name}") }
            }
            driver => {
                let mark = bound(table, column, value, &mut binds)?;
                let base = known.declared.split(' ').next().unwrap_or_default();
                let cast = match known.kind {
                    Kind::Bool | Kind::Int => if known.declared.contains("unsigned") { "UNSIGNED".to_owned() } else { "SIGNED".to_owned() },
                    Kind::Float => "DOUBLE".to_owned(),
                    Kind::Decimal => base.replace("numeric", "decimal"),
                    Kind::Date => base.replace("timestamp", "datetime"),
                    Kind::Json if driver == Driver::MySql => "JSON".to_owned(),
                    Kind::Json | Kind::Text => "CHAR".to_owned(),
                };
                format!("CAST({mark} AS {cast}) AS {name}")
            }
        });
    }
    if parts.is_empty() {
        parts.push("1 AS no_column".to_owned());
    }
    select(&format!("SELECT {}", parts.join(", ")), binds)?.into_iter().next().ok_or_else(|| "a row of values".into())
}

/// Typed values of columns, each bound by its function, as PHP's model holds them: what a cast of laravel-rust
/// stores, the database reads.
#[cfg(rust_events)]
pub fn encoded(table: &str, given: Vec<(&'static str, Box<dyn FnOnce(laravel::db::Query<'static>) -> laravel::db::Query<'static> + Send>)>) -> Result<Vec<(String, Value)>> {
    let mut parts = Vec::new();
    let mut known = Vec::new();
    for (index, (column, _)) in given.iter().enumerate() {
        let column = column_type(table, column)?;
        parts.push(format!("${}::{} AS {}", index + 1, column.declared, quoted(&column.name)?));
        known.push(column);
    }
    if parts.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!("SELECT {} FROM (SELECT {}) t", json_object(known.iter())?, parts.join(", "));
    let query = given.into_iter().fold(query(&sql, Vec::new())?, |query, (_, bind)| bind(query));
    let row = wait(query.select()).map_err(database_error)?.into_iter().next().ok_or("a row of values")?;
    let json: String = row.try_get(0).map_err(|error| error.to_string())?;
    let Some(Array(mut columns)) = parse_json(json.as_bytes()) else { return Err("a row that is not an object".into()) };
    columns.sort_by_key(|(column, _)| known.iter().position(|known| text(&known.name) == *column));
    columns.into_iter().map(|(column, value)| Ok((string(&column)?, value))).collect()
}

/// The rows of `table` as PHP's models hold them.
fn read(table: &str, tail: &str, binds: Vec<Value>) -> Result<Vec<Vec<(String, Value)>>> {
    let sql = format!("SELECT {} FROM {} AS t{tail}", row_json(table)?, quoted(table)?);
    let order = columns(table)?;
    json_rows(&sql, binds)?
        .into_iter()
        .map(|row| {
            let Array(columns) = row else { return Err("a row that is not an object".into()) };
            let mut row = columns.into_iter().map(|(column, value)| Ok((string(&column)?, value))).collect::<Result<Vec<_>>>()?;
            // jsonb and MySQL sort the keys: the columns go in the order of the table.
            row.sort_by_key(|(column, _)| order.iter().position(|known| known.name == *column));
            Ok(row)
        })
        .collect()
}

pub fn read_key(info: &ModelInfo, key: &Value) -> Result<Option<Vec<(String, Value)>>> {
    let mut binds = Vec::new();
    let condition = condition(info.table, key_name(info)?, "=", key, &mut binds)?;
    Ok(read(info.table, &format!(" WHERE {condition}"), binds)?.into_iter().next())
}

/// Insert a row that has no model: a pivot, `DB::table('t')->insert()`.
fn insert_plain(table: &str, row: &[(Value, Value)]) -> Result<()> {
    let mut binds = Vec::new();
    let mut names = Vec::new();
    let mut marks = Vec::new();
    for (column, value) in row {
        let column = string(column)?;
        names.push(quoted(&column)?);
        marks.push(bound(table, &column, value, &mut binds)?);
    }
    execute(&format!("INSERT INTO {} ({}) VALUES ({})", quoted(table)?, names.join(", "), marks.join(", ")), binds)?;
    Ok(())
}

fn execute(sql: &str, binds: Vec<Value>) -> Result<i64> {
    let done = wait(query(sql, binds)?.statement()).map_err(database_error)?;
    Ok(done.rows_affected() as i64)
}

fn number(sql: &str, binds: Vec<Value>) -> Result<i64> {
    let row = select(sql, binds)?.into_iter().next().ok_or("expected a count")?;
    row.try_get::<i64>(0).map_err(|error| error.to_string().into())
}

pub fn count_rows(table: &str, wanted: &[(Value, Value)]) -> Result<i64> {
    let mut binds = Vec::new();
    let mut conditions = Vec::new();
    for (column, value) in wanted {
        conditions.push(condition(table, &string(column)?, "=", value, &mut binds)?);
    }
    let filter = if conditions.is_empty() { String::new() } else { format!(" WHERE {}", conditions.join(" AND ")) };
    number(&format!("SELECT count(*) FROM {} AS t{filter}", quoted(table)?), binds)
}

// --- Casts, as Eloquent's -------------------------------------------------------

pub fn zone() -> laravel::time::tz::TimeZone {
    static ZONE: std::sync::OnceLock<laravel::time::tz::TimeZone> = std::sync::OnceLock::new();
    ZONE.get_or_init(|| laravel::time::tz::TimeZone::get(crate::app_facts::TIMEZONE).unwrap_or_else(|_| panic!("the timezone {} of the application", crate::app_facts::TIMEZONE))).clone()
}

fn cast_of(info: &ModelInfo, column: &str) -> Option<&'static str> {
    if [info.created_at, info.updated_at].contains(&Some(column)) {
        return Some("datetime");
    }
    crate::app_facts::CASTS.iter().find(|(class, name, _)| *class == info.class && *name == column).map(|(_, _, cast)| *cast)
}

const DATES: [&str; 6] = ["date", "datetime", "immutable_date", "immutable_datetime", "custom_datetime", "timestamp"];

/// What the column stores for a value that a test sets: `Model::setAttribute()`.
pub fn cast_set(info: &ModelInfo, column: &str, value: Value) -> Result<Value> {
    let value = plain_model(value)?;
    let Some(cast) = cast_of(info, column) else { return if let Array(_) = value { plain(&value) } else { Ok(value) } };
    if value == Null {
        return Ok(Null);
    }
    let kind = cast.split(':').next().unwrap_or(cast);
    Ok(match kind.to_ascii_lowercase().as_str() {
        "encrypted" if cast == "encrypted" => text(&encrypt_string(&string(&value)?)?),
        "encrypted" => {
            let mut json = String::new();
            encode_json(&value, &mut json)?;
            text(&encrypt_string(&json)?)
        }
        "array" | "json" | "object" | "collection" => {
            let mut json = String::new();
            encode_json(&value, &mut json)?;
            text(&json)
        }
        "hashed" => {
            let plain = string(&value)?;
            if plain.starts_with("$2y$") || plain.starts_with("$argon2") { value } else { text(&hashed(&plain)?) }
        }
        kind if DATES.contains(&kind) => match &value {
            Int(seconds) => text(&format_time(laravel::time::Timestamp::from_second(*seconds)?)),
            // Eloquent leaves the text of a cast with a format of its own, such as `datetime:Y-m-d H:i:s.v`, as it is.
            Text(_) if cast.contains(':') => value,
            // fromDateTime(): a day alone starts at midnight.
            Text(_) => text(&format_time(parse_time(&string(&value)?)?)),
            other => return Err(format!("{} in the date {column}", shown(other)).into()),
        },
        "enum" | "int" | "integer" | "bool" | "boolean" | "float" | "double" | "real" | "decimal" | "string" => value,
        _ => return super::cast_set(info, column, value),
    })
}

fn plain_model(value: Value) -> Result<Value> {
    Ok(if model(&value).is_some() { key(&value)? } else { value })
}

fn hashed(plain: &str) -> Result<String> {
    // Each hash costs a while: the same text has the same one in the whole run, as a factory's `static::$password`.
    static KNOWN: std::sync::Mutex<Option<HashMap<String, String>>> = std::sync::Mutex::new(None);
    if let Some(hash) = KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_with(HashMap::new).get(plain) {
        return Ok(hash.clone());
    }
    let hash = wait(laravel::hash::make(plain)).map_err(|error| error.to_string())?.into_string();
    KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_with(HashMap::new).insert(plain.to_owned(), hash.clone());
    Ok(hash)
}

/// What `$model->column` reads of what the column stores: `Model::getAttribute()`.
pub fn cast_get(info: &ModelInfo, column: &str, value: Value) -> Result<Value> {
    let Some(cast) = cast_of(info, column) else { return Ok(value) };
    if value == Null {
        return Ok(Null);
    }
    let kind = cast.split(':').next().unwrap_or(cast);
    Ok(match kind.to_ascii_lowercase().as_str() {
        "encrypted" if cast == "encrypted" => text(&decrypt_string(&string(&value)?)?),
        "encrypted" => parse_json(decrypt_string(&string(&value)?)?.as_bytes()).ok_or_else(|| format!("{column} holds no JSON"))?,
        "array" | "json" | "collection" => match &value {
            Text(json) => parse_json(json).unwrap_or(Null),
            _ => value,
        },
        "enum" | "hashed" => value,
        "string" => text(&string(&value)?),
        "bool" | "boolean" => Bool(value.truthy() && value != text("0") && value != text("false")),
        "int" | "integer" => Int(int_of(&value)?),
        "float" | "double" | "real" => Float(string(&value)?.trim().parse()?),
        "decimal" => {
            let digits: usize = cast.split(':').nth(1).and_then(|digits| digits.parse().ok()).ok_or("a decimal cast without digits")?;
            text(&decimal(&string(&value)?, digits).ok_or_else(|| format!("needs PHP (the decimal {} of {column})", shown(&value)))?)
        }
        "timestamp" => Int(parse_time(&string(&value)?)?.as_second()),
        "date" | "immutable_date" => text(&format!("{} 00:00:00", &format_time(parse_time(&string(&value)?)?)[..10])),
        kind if DATES.contains(&kind) => text(&format_time(parse_time(&string(&value)?)?)),
        _ => return super::cast_get(info, column, value),
    })
}

/// A decimal with this many digits after its point; one with more would be rounded by PHP.
fn decimal(value: &str, digits: usize) -> Option<String> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let shape = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if !shape(whole.strip_prefix('-').unwrap_or(whole)) || !shape(fraction) {
        return None;
    }
    let (kept, rest) = fraction.split_at(digits.min(fraction.len()));
    if rest.bytes().any(|byte| byte != b'0') {
        return None;
    }
    Some(if digits == 0 { whole.to_owned() } else { format!("{whole}.{kept:0<digits$}") })
}

/// Whether two stored values are the same to Eloquent (`originalIsEquivalent()`).
pub fn equivalent(info: &ModelInfo, column: &str, before: &Value, value: &Value) -> bool {
    if before == value {
        return true;
    }
    if *before == Null || *value == Null {
        return false;
    }
    let read = |value: &Value| cast_get(info, column, value.clone());
    match (read(before), read(value)) {
        (Ok(a), Ok(b)) if a == b => true,
        (Ok(a), Ok(b)) => a.numeric() && b.numeric() && string(&a).ok().is_some_and(|a| string(&b).ok().as_deref() == Some(a.as_str())),
        _ => false,
    }
}

// --- Rows ------------------------------------------------------------------------

/// The model of a key that was just written or read.
fn fresh_model(info: &ModelInfo, key: &Value) -> Result<Value> {
    let attributes = read_key(info, key)?.ok_or_else(|| format!("the row {} of {} is not there after its insert", shown(key), info.table))?;
    Ok(remember(Model { class: info.class.to_owned(), original: attributes.clone(), attributes, exists: true }))
}

/// The columns of `[...]`, as the model stores them.
fn stored(info: &ModelInfo, attributes: Vec<(Value, Value)>) -> Result<Vec<(String, Value)>> {
    let mut row: Vec<(String, Value)> = Vec::new();
    for (column, value) in attributes {
        let column = string(&column)?;
        if let Callback(_) = value {
            return Err(format!("needs PHP (the function given to {column})").into());
        }
        // A factory as a parent: its row goes in first.
        let value = if value.plain_entry(&text("__factory")).is_some() { key(&factory_method(&value, "create", &[])?)? } else { value };
        #[cfg(rust_events)]
        if crate::app_facts::SETTERS.contains(&(info.class, column.as_str())) || cast_of(info, &column).is_some_and(|cast| cast.contains('\\') && !cast.starts_with("enum:")) {
            for (column, value) in crate::data::stored(info.class, &column, value)? {
                match row.iter_mut().find(|(name, _)| *name == column) {
                    Some(entry) => entry.1 = value,
                    None => row.push((column, value)),
                }
            }
            continue;
        }
        let value = cast_set(info, &column, value)?;
        match row.iter_mut().find(|(name, _)| *name == column) {
            Some(entry) => entry.1 = value,
            None => row.push((column, value)),
        }
    }
    Ok(row)
}

pub fn insert_model(class: &str, factory: bool, states: Vec<Layer>, attributes: Vec<(Value, Value)>) -> Result<Value> {
    let info = info(class)?;
    let model = typed(info.class)?;
    whole(model.gap)?;
    let row = stored(info, attributes)?;
    let key = (model.create)(states, factory, &row)?;
    eloquent_dates()?;
    fresh_model(info, &key)
}

/// `$model->save()`: what changed goes through the model, whose hooks are the observers.
pub fn save(value: &Value, events: bool) -> Result<()> {
    let found = model(value).ok_or("expected a model")?;
    let info = info(&found.class)?;
    let typed = typed(info.class)?;
    if !found.exists {
        if !events {
            return Err("needs PHP (->saveQuietly() of a new model)".into());
        }
        whole(typed.gap)?;
        let key = (typed.create)(Vec::new(), false, &found.attributes)?;
        eloquent_dates()?;
        let attributes = read_key(info, &key)?.ok_or("the row that was saved is not there")?;
        replace(value, Model { class: found.class, original: attributes.clone(), attributes, exists: true });
        return Ok(());
    }
    let mut changed = dirty(&found)?;
    if changed.is_empty() {
        return Ok(());
    }
    let key = row_key(value)?;
    if events {
        whole(typed.updates)?;
        (typed.update)(&key, &changed)?;
        eloquent_dates()?;
    } else {
        // Without its events nothing of the model runs: the columns, and updated_at.
        if let Some(updated) = info.updated_at.filter(|updated| !changed.iter().any(|(name, _)| name == updated)) {
            changed.push((updated.to_owned(), text(&now())));
        }
        let changes: Vec<(Value, Value)> = changed.iter().map(|(column, value)| (text(column), value.clone())).collect();
        update_rows(info.table, &changes, &[list![key_name(info)?, "=", key.clone()]])?;
    }
    let key = changed.iter().find(|(name, _)| name == info.key).map_or(key, |(_, key)| key.clone());
    let attributes = read_key(info, &key)?.ok_or("the row that was saved is not there")?;
    replace(value, Model { class: found.class, original: attributes.clone(), attributes, exists: true });
    Ok(())
}

/// `$model->refresh()`: PHP throws ModelNotFoundException when the row is gone.
pub fn refresh(value: &Value) -> Result<Value> {
    let found = model(value).ok_or("expected a model")?;
    let info = info(&found.class)?;
    let Some(attributes) = read_key(info, &row_key(value)?)? else {
        return Err(Box::new(Failed(format!("No query results for model [{}] {}", info.class, string(&row_key(value)?)?))));
    };
    replace(value, Model { class: found.class, original: attributes.clone(), attributes, exists: true });
    Ok(value.clone())
}

fn soft_deletes(info: &ModelInfo) -> bool {
    info.scopes.iter().any(|scope| scope.ends_with("\\SoftDeletingScope"))
}

fn delete(value: &Value, force: bool) -> Result<Value> {
    let found = model(value).ok_or("expected a model")?;
    let info = info(&found.class)?;
    let typed = typed(info.class)?;
    whole(typed.updates)?;
    let key = row_key(value)?;
    if read_key(info, &key)?.is_none() {
        return Ok(Bool(true));
    }
    if soft_deletes(info) && !force {
        let now = text(&now());
        let mut changes = vec![(text("deleted_at"), now.clone())];
        if let Some(updated) = info.updated_at {
            changes.push((text(updated), now));
        }
        update_rows(info.table, &changes, &[list![key_name(info)?, "=", key]])?;
        refresh(value)?;
        return Ok(Bool(true));
    }
    (typed.delete)(&key)?;
    eloquent_dates()?;
    replace(value, Model { exists: false, ..found });
    Ok(Bool(true))
}

fn where_sql(table: &str, conditions: &[Value], binds: &mut Vec<Value>) -> Result<String> {
    if let Some((scope, class)) = conditions.iter().find_map(scope_of) {
        return Err(format!("needs PHP ({} has the global scope {scope})", short(&class)).into());
    }
    let mut parts = Vec::new();
    for part in conditions {
        let part: Vec<Value> = array_items(part.clone()).into_iter().map(|(_, part)| part).collect();
        let [column, op, value] = part.as_slice() else { return Err("a condition".into()) };
        parts.push(condition(table, &string(column)?, &string(op)?, value, binds)?);
    }
    Ok(if parts.is_empty() { String::new() } else { format!(" WHERE {}", parts.join(" AND ")) })
}

fn update_rows(table: &str, changes: &[(Value, Value)], conditions: &[Value]) -> Result<i64> {
    let mut binds = Vec::new();
    let mut assignments = Vec::new();
    for (column, value) in changes {
        let column = string(column)?;
        assignments.push(format!("{} = {}", quoted(&column)?, bound(table, &column, value, &mut binds)?));
    }
    let filter = where_sql(table, conditions, &mut binds)?;
    execute(&format!("UPDATE {} AS t SET {}{filter}", quoted(table)?, assignments.join(", ")), binds)
}

pub fn pivot(parent: &Value, relation: &str, operation: &str, args: &[Value]) -> Result<Value> {
    let found = model(parent).ok_or("expected a model")?;
    let info = info(&found.class)?;
    let Some(&(_, table, foreign, related, parent_key, related_key, created, updated, timestamps)) = info.relations.iter().find(|entry| entry.0 == relation) else {
        return Err(format!("->{relation}() of {} is not a belongsToMany relation", found.class).into());
    };
    let own = attribute(parent, parent_key)?;
    let id = |value: &Value| if model(value).is_some() { attribute(value, related_key) } else { Ok(value.clone()) };
    // attach($id, [...]), attach([$a, $b]), attach([$id => [...]]).
    let mut wanted: Vec<(Value, Vec<(Value, Value)>)> = Vec::new();
    let extra = args.get(1).cloned().map(array_items).unwrap_or_default();
    match args.first() {
        None | Some(Null) => {}
        Some(Array(items)) => {
            for (key, item) in items {
                match item {
                    Array(columns) => wanted.push((key.clone(), columns.iter().cloned().chain(extra.iter().cloned()).collect())),
                    item => wanted.push((id(item)?, extra.clone())),
                }
            }
        }
        Some(one) => wanted.push((id(one)?, extra.clone())),
    }
    let own_rows = list![foreign, "=", own.clone()];
    let has = |id: &Value| -> Result<bool> { Ok(count_rows(table, &[(text(foreign), own.clone()), (text(related), id.clone())])? > 0) };
    let attach = |id: &Value, columns: &[(Value, Value)]| -> Result<()> {
        let mut row = vec![(text(foreign), own.clone()), (text(related), id.clone())];
        row.extend(columns.iter().cloned());
        if timestamps {
            for column in [created, updated] {
                row.push((text(column), text(&now())));
            }
        }
        insert_plain(table, &row)
    };
    match operation {
        "attach" => {
            for (id, columns) in &wanted {
                attach(id, columns)?;
            }
        }
        "detach" => {
            let mut conditions = vec![own_rows];
            if !args.is_empty() {
                conditions.push(list![related, "in", Array(wanted.iter().enumerate().map(|(index, (id, _))| (Int(index as i64), id.clone())).collect())]);
            }
            return Ok(Int(delete_rows(table, &conditions)?));
        }
        "sync" | "syncWithoutDetaching" => {
            if operation == "sync" {
                let kept = Array(wanted.iter().enumerate().map(|(index, (id, _))| (Int(index as i64), id.clone())).collect());
                delete_rows(table, &[own_rows, list![related, "not in", kept]])?;
            }
            for (id, columns) in &wanted {
                if !has(id)? {
                    attach(id, columns)?;
                } else if !columns.is_empty() {
                    update_rows(table, columns, &[list![foreign, "=", own.clone()], list![related, "=", id.clone()]])?;
                }
            }
        }
        _ => return Err(format!("->{relation}()->{operation}()").into()),
    }
    Ok(Null)
}

fn delete_rows(table: &str, conditions: &[Value]) -> Result<i64> {
    let mut binds = Vec::new();
    let filter = where_sql(table, conditions, &mut binds)?;
    let name = quoted(table)?;
    execute(&if mysql()? { format!("DELETE t FROM {name} AS t{filter}") } else { format!("DELETE FROM {name} AS t{filter}") }, binds)
}

// --- Queries ----------------------------------------------------------------------

/// The operator of a condition that stands for a global scope of PHP.
const SCOPE: &str = "global scope";

/// A query of a model's rows, those that its soft deletes leave out apart.
fn query_of(info: &ModelInfo) -> Result<Value> {
    // A scope of the application has no Rust form: the query fails unless something takes the scope away.
    let scopes = info.scopes.iter().filter(|scope| !scope.ends_with("\\SoftDeletingScope")).map(|scope| list![text(scope), SCOPE, text(info.class)]).collect();
    let query = query_with(text(info.class), info.table, scopes, Vec::new(), Null);
    if soft_deletes(info) { query_method(&query, "whereNull", &[text("deleted_at")]) } else { Ok(query) }
}

/// The scope and the model that a condition stands for.
fn scope_of(condition: &Value) -> Option<(String, String)> {
    let Array(parts) = condition else { return None };
    match parts.as_slice() {
        [(_, scope), (_, op), (_, class)] if *op == text(SCOPE) => Some((string(scope).ok()?, string(class).ok()?)),
        _ => None,
    }
}

pub fn query_method(query: &Value, name: &str, args: &[Value]) -> Result<Value> {
    let (class, table, mut conditions, mut orders, limit) = query_parts(query)?;
    let model_info = match &class {
        Null => None,
        class => Some(info(&string(class)?)?),
    };
    let condition_of = |column: &Value, op: &str, value: Value| list![column.clone(), op, value];
    let rows = |conditions: &[Value], orders: &[Value], limit: &Value| -> Result<Vec<Value>> {
        let mut binds = Vec::new();
        let mut tail = where_sql(&table, conditions, &mut binds)?;
        for (index, order) in orders.iter().enumerate() {
            let parts: Vec<Value> = array_items(order.clone()).into_iter().map(|(_, part)| part).collect();
            let [column, direction] = parts.as_slice() else { return Err("an order".into()) };
            tail.push_str(if index == 0 { " ORDER BY " } else { ", " });
            tail.push_str(&format!("t.{} {}", quoted(&string(column)?)?, if string(direction)? == "desc" { "DESC" } else { "ASC" }));
        }
        if let Int(limit) = limit {
            tail.push_str(&format!(" LIMIT {limit}"));
        }
        Ok(read(&table, &tail, binds)?
            .into_iter()
            .map(|attributes| match model_info {
                Some(info) => remember(Model { class: info.class.to_owned(), original: attributes.clone(), attributes, exists: true }),
                None => Array(attributes.into_iter().map(|(column, value)| (text(&column), value)).collect()),
            })
            .collect())
    };
    let listed = |items: Vec<Value>| Array(items.into_iter().enumerate().map(|(index, item)| (Int(index as i64), item)).collect());
    let read_column = |row: &Value, column: &str| -> Result<Value> {
        match row {
            row @ Object(_) => model_property(row, column),
            row => Ok(row.plain_entry(&text(column)).cloned().unwrap_or(Null)),
        }
    };
    let missing = || Box::new(Failed(format!("No query results for model [{}] (no row of {table} matches)", string(&class).unwrap_or_default())));
    let counted = |select: &str| -> Result<(String, Vec<Value>)> {
        let mut binds = Vec::new();
        let filter = where_sql(&table, &conditions, &mut binds)?;
        Ok((format!("SELECT {select} FROM {} AS t{filter}", quoted(&table)?), binds))
    };
    match (name, args) {
        ("where", [Array(pairs)]) if pairs.iter().all(|(key, _)| matches!(key, Text(_))) => {
            for (column, value) in pairs {
                conditions.push(condition_of(column, "=", value.clone()));
            }
        }
        ("where", [column @ Text(_), value]) => conditions.push(condition_of(column, "=", value.clone())),
        ("where", [column @ Text(_), op, value]) => conditions.push(condition_of(column, &string(op)?, value.clone())),
        ("whereNot", [column @ Text(_), value]) => conditions.push(condition_of(column, "!=", value.clone())),
        ("whereKeyNot", [value]) => conditions.push(condition_of(&text(key_column(model_info)?), if matches!(value, Array(_)) { "not in" } else { "!=" }, value.clone())),
        ("whereLike", [column, value]) => conditions.push(condition_of(column, "like", value.clone())),
        ("withTrashed" | "onlyTrashed" | "withoutTrashed", []) => {
            if !model_info.is_some_and(soft_deletes) {
                return Err(format!("->{name}() of a model that is not soft deleted").into());
            }
            let trashed = list!["deleted_at", "=", Null];
            conditions.retain(|condition| *condition != trashed);
            match name {
                "onlyTrashed" => conditions.push(list!["deleted_at", "!=", Null]),
                "withoutTrashed" => conditions.push(trashed),
                _ => {}
            }
        }
        ("withoutGlobalScopes", []) => {
            let trashed = list!["deleted_at", "=", Null];
            let soft = model_info.is_some_and(soft_deletes);
            conditions.retain(|condition| scope_of(condition).is_none() && !(soft && *condition == trashed));
        }
        ("withoutGlobalScope", [scope]) => {
            let scope = string(scope)?;
            if scope.ends_with("\\SoftDeletingScope") {
                return query_method(query, "withTrashed", &[]);
            }
            conditions.retain(|condition| scope_of(condition).is_none_or(|(known, _)| known != scope));
        }
        // The rows, not their models.
        ("count", []) => {
            let (sql, binds) = counted("count(*)")?;
            let found = number(&sql, binds)?;
            return Ok(Int(if let Int(limit) = limit { found.min(limit) } else { found }));
        }
        ("exists", []) => return Ok(Bool(!rows(&conditions, &[], &Int(1))?.is_empty())),
        ("doesntExist", []) => return Ok(Bool(rows(&conditions, &[], &Int(1))?.is_empty())),
        ("max" | "min", [column]) => {
            let descending = name == "max";
            conditions.push(condition_of(column, "!=", Null));
            let order = list![column.clone(), if descending { "desc" } else { "asc" }];
            let row = rows(&conditions, &[order], &Int(1))?.into_iter().next();
            // The database's value, without the casts of the model.
            return row.map_or(Ok(Null), |row| match &row {
                row @ Object(_) => attribute(row, &string(column)?),
                row => Ok(row.plain_entry(column).cloned().unwrap_or(Null)),
            });
        }
        ("sum" | "avg", [column]) => {
            let read = format!("t.{}", quoted(&string(column)?)?);
            let select = match driver()? {
                Driver::Postgres | Driver::Sqlite => format!("CAST({name}({read}) AS TEXT)"),
                _ => format!("CAST({name}({read}) AS CHAR)"),
            };
            let (sql, binds) = counted(&select)?;
            let found: Option<String> = select_one(&sql, binds)?;
            return Ok(match (found, column_type(&table, &string(column)?)?.kind) {
                (None, _) if name == "sum" => Int(0),
                (None, _) => Null,
                (Some(value), Kind::Int) if name == "sum" => Int(value.parse()?),
                (Some(value), Kind::Float) => Float(value.parse()?),
                (Some(value), _) => text(&value),
            });
        }
        ("value", [column]) => {
            let row = rows(&conditions, &orders, &Int(1))?.into_iter().next();
            return row.map_or(Ok(Null), |row| read_column(&row, &string(column)?));
        }
        ("pluck", [column]) => {
            let column = string(column)?;
            return Ok(listed(rows(&conditions, &orders, &limit)?.iter().map(|row| read_column(row, &column)).collect::<Result<_>>()?));
        }
        ("pluck", [column, key]) => {
            let (column, key) = (string(column)?, string(key)?);
            return Ok(Array(rows(&conditions, &orders, &limit)?.iter().map(|row| Ok((read_column(row, &key)?, read_column(row, &column)?))).collect::<Result<_>>()?));
        }
        ("get" | "all", []) => return Ok(listed(rows(&conditions, &orders, &limit)?)),
        ("first" | "firstOrFail" | "sole", []) => {
            let found = rows(&conditions, &orders, &Int(if name == "sole" { 2 } else { 1 }))?;
            if found.len() > 1 {
                return Err(Box::new(Failed(format!("MultipleRecordsFoundException: 2 or more rows of {table} match sole()"))));
            }
            return match found.into_iter().next() {
                Some(row) => Ok(row),
                None if name == "first" => Ok(Null),
                None => Err(missing()),
            };
        }
        ("firstWhere", [_, _, ..]) => {
            let query = query_with(class.clone(), &table, conditions, orders, limit);
            return query_method(&query_method(&query, "where", args)?, "first", &[]);
        }
        ("find" | "findOrFail", [Array(ids)]) => {
            conditions.push(condition_of(&text(key_column(model_info)?), "in", Array(ids.clone())));
            return Ok(listed(rows(&conditions, &orders, &limit)?));
        }
        ("find" | "findOrFail", [id]) => {
            conditions.push(condition_of(&text(key_column(model_info)?), "=", id.clone()));
            return match rows(&conditions, &orders, &Int(1))?.into_iter().next() {
                Some(row) => Ok(row),
                None if name == "find" => Ok(Null),
                None => Err(missing()),
            };
        }
        ("update", [Array(changes)]) => {
            if limit != Null || !orders.is_empty() {
                return Err("an update of a query with an order or a limit".into());
            }
            let mut changes = changes.clone();
            if let Some(updated) = model_info.and_then(|info| info.updated_at).filter(|updated| !changes.iter().any(|(column, _)| *column == text(updated))) {
                changes.push((text(updated), text(&now())));
            }
            return Ok(Int(update_rows(&table, &changes, &conditions)?));
        }
        ("delete" | "forceDelete", []) => {
            if limit != Null || !orders.is_empty() {
                return Err("a delete of a query with an order or a limit".into());
            }
            if name == "delete" && model_info.is_some_and(soft_deletes) {
                let now = text(&now());
                let mut changes = vec![(text("deleted_at"), now.clone())];
                if let Some(updated) = model_info.and_then(|info| info.updated_at) {
                    changes.push((text(updated), now));
                }
                return Ok(Int(update_rows(&table, &changes, &conditions)?));
            }
            return Ok(Int(delete_rows(&table, &conditions)?));
        }
        ("insert", [Array(given)]) if !given.is_empty() => {
            let many = given.iter().all(|(_, row)| matches!(row, Array(_)));
            let several = if many { given.iter().map(|(_, row)| array_items(row.clone())).collect() } else { vec![given.clone()] };
            for row in several {
                insert_plain(&table, &row)?;
            }
            return Ok(Bool(true));
        }
        ("create" | "forceCreate", [Array(attributes)]) if model_info.is_some() => {
            let mut row: Vec<(Value, Value)> = equal_pairs(&conditions);
            row.extend(attributes.iter().cloned());
            return insert_model(&string(&class)?, false, Vec::new(), row);
        }
        ("firstOrCreate" | "updateOrCreate", [Array(attributes), rest @ ..]) if model_info.is_some() && rest.len() <= 1 => {
            for (column, value) in attributes {
                conditions.push(condition_of(column, "=", value.clone()));
            }
            let values = array_items(rest.first().cloned().unwrap_or(Null));
            if let Some(found) = rows(&conditions, &orders, &Int(1))?.into_iter().next() {
                if name == "updateOrCreate" {
                    super::update(&found, &values)?;
                }
                return Ok(found);
            }
            let mut row = attributes.clone();
            row.extend(values);
            return insert_model(&string(&class)?, false, Vec::new(), row);
        }
        // Conditions and orders that the evaluator above keeps in the query.
        ("whereKey" | "whereNull" | "whereNotNull" | "whereIn" | "whereNotIn" | "orderBy" | "orderByDesc" | "latest" | "oldest" | "limit" | "take" | "toBase", _) => {
            return super::query_method(query, name, args);
        }
        // Relations are read when the test asks for them.
        ("with" | "load", _) => {}
        _ => return Err(format!("->{name}() of a query").into()),
    }
    Ok(query_with(class, &table, conditions, orders, limit))
}

fn select_one(sql: &str, binds: Vec<Value>) -> Result<Option<String>> {
    let row = select(sql, binds)?.into_iter().next().ok_or("expected a value")?;
    row.try_get(0).map_err(|error| error.to_string().into())
}

fn key_column(info: Option<&'static ModelInfo>) -> Result<&'static str> {
    info.map_or(Ok("id"), key_name)
}

fn equal_pairs(conditions: &[Value]) -> Vec<(Value, Value)> {
    conditions
        .iter()
        .filter_map(|condition| match array_items(condition.clone()).into_iter().map(|(_, part)| part).collect::<Vec<_>>().as_slice() {
            [column, op, value] if *op == text("=") && *value != Null => Some((column.clone(), value.clone())),
            _ => None,
        })
        .collect()
}

/// The query of `$project->tasks()`.
fn relation_query(value: &Value, name: &str) -> Result<Option<Value>> {
    let found = model(value).ok_or("expected a model")?;
    let own = info(&found.class)?;
    if crate::app_facts::CONSTRAINED.contains(&(own.class, name)) {
        return Err(format!("needs PHP (the relation {name} of {} has conditions, an order or columns of its pivot)", short(own.class)).into());
    }
    if let Some(&(_, related, foreign, local)) = own.children.iter().find(|entry| entry.0 == name) {
        let query = query_of(info(related)?)?;
        return Ok(Some(query_method(&query, "where", &[text(foreign), attribute(value, local)?])?));
    }
    if let Some(&(_, related, foreign, owner)) = own.parents.iter().find(|entry| entry.0 == name) {
        let key = attribute(value, foreign)?;
        let query = query_of(info(related)?)?;
        // Eloquent asks for no row at all when the key is null.
        return Ok(Some(if key == Null { query_method(&query, "whereIn", &[text(owner), list![]])? } else { query_method(&query, "where", &[text(owner), key])? }));
    }
    if let Some(&(_, table, foreign, related, parent_key, related_key, ..)) = own.relations.iter().find(|entry| entry.0 == name) {
        let class = crate::app_facts::RELATED.iter().find(|(class, relation, _)| *class == own.class && *relation == name).map(|(_, _, related)| *related).ok_or("a relation without its model")?;
        let pivot = query_with(Null, table, vec![list![foreign, "=", attribute(value, parent_key)?]], Vec::new(), Null);
        let ids = query_method(&pivot, "pluck", &[text(related)])?;
        return Ok(Some(query_method(&query_of(info(class)?)?, "whereIn", &[text(related_key), ids])?));
    }
    Ok(None)
}

/// Whether a relation gives one model or a list.
fn relation_is_one(class: &str, name: &str) -> bool {
    crate::app_facts::ONE.iter().any(|(owner, relation)| *owner == class && *relation == name)
}

pub fn model_property(value: &Value, name: &str) -> Result<Value> {
    let found = model(value).ok_or_else(|| format!("->{name} of {} needs PHP", shown(value)))?;
    let info = info(&found.class)?;
    if let Some((_, stored)) = found.attributes.iter().find(|(column, _)| column == name) {
        let read = cast_get(info, name, stored.clone())?;
        objects::read(cast_of(info, name), &read);
        return Ok(read);
    }
    if let Some(query) = relation_query(value, name)? {
        let one = relation_is_one(info.class, name);
        let read = query_method(&query, if one { "first" } else { "get" }, &[])?;
        objects::read((!one).then_some("collection"), &read);
        return Ok(read);
    }
    if name == "exists" {
        return Ok(Bool(found.exists));
    }
    Err(format!("needs PHP (->{name} of {}: an accessor, or a relation of a kind that has no Rust form)", short(&found.class)).into())
}

// --- Factories --------------------------------------------------------------------

/// `Model::factory()`: `["__factory" => [class, states, relations, count]]`. A state is
/// `["state", name, arguments]`, `["columns", [...]]` or `["sequence", [[...], ...]]`; a relation,
/// `["for", name, parent]` or `["has", name, factory, pivot]`.
pub fn factory_method(factory: &Value, name: &str, args: &[Value]) -> Result<Value> {
    let Some(Array(parts)) = factory.plain_entry(&text("__factory")) else { return Err("expected a factory".into()) };
    let parts: Vec<Value> = parts.iter().map(|(_, part)| part.clone()).collect();
    let [class, states, relations, count] = parts.as_slice() else { return Err("expected a factory".into()) };
    let class = string(class)?;
    let own = info(&class)?;
    let (mut states, mut relations, mut count) = (states.clone(), relations.clone(), count.clone());
    let is_factory = |value: &Value| value.plain_entry(&text("__factory")).is_some();
    let class_of = |value: &Value| -> Result<String> {
        if let Some(found) = model(value) {
            return Ok(found.class);
        }
        let Some(Array(parts)) = value.plain_entry(&text("__factory")) else { return Err(format!("{} as a relation of a factory", shown(value)).into()) };
        string(&parts[0].1)
    };
    // What Laravel calls the relation when the test doesn't say it.
    let guess = |value: &Value, many: bool| -> Result<String> {
        let class = class_of(value)?;
        let &(_, plural, singular) = crate::app_facts::NAMES.iter().find(|(name, ..)| *name == class).ok_or("a model without a name")?;
        let exists = |name: &str| relation_kind(own, name).is_some();
        Ok(if many && exists(plural) { plural } else { singular }.to_owned())
    };
    let need = |relation: &str| -> Result<()> {
        if relation_kind(own, relation).is_none() {
            return Err(Box::new(Failed(format!("Call to undefined method {class}::{relation}()"))));
        }
        Ok(())
    };
    match (name, args) {
        ("count" | "times", [number]) => count = Int(int_of(number)?),
        ("state" | "set", [Text(column), value]) if name == "set" => states.push_item(list!["columns", Array(vec![(Text(column.clone()), value.clone())])])?,
        ("state", [Array(columns)]) => states.push_item(list!["columns", Array(columns.clone())])?,
        ("sequence" | "forEachSequence", rows) if !rows.is_empty() && rows.iter().all(|row| matches!(row, Array(_))) => {
            if name == "forEachSequence" {
                count = Int(rows.len() as i64);
            }
            states.push_item(list!["sequence", Array(rows.iter().cloned().enumerate().map(|(index, row)| (Int(index as i64), row)).collect())])?;
        }
        ("for", [parent, rest @ ..]) if rest.len() <= 1 => {
            let relation = match rest.first() {
                Some(relation) => string(relation)?,
                None => guess(parent, false)?,
            };
            need(&relation)?;
            relations.push_item(list!["for", relation.as_str(), parent.clone()])?;
        }
        ("has", [children, rest @ ..]) if rest.len() <= 1 && is_factory(children) => {
            let relation = match rest.first() {
                Some(relation) => string(relation)?,
                None => guess(children, true)?,
            };
            need(&relation)?;
            relations.push_item(list!["has", relation.as_str(), children.clone(), list![]])?;
        }
        ("hasAttached", [children, rest @ ..]) if rest.len() <= 2 => {
            let relation = match rest.get(1) {
                Some(relation) => string(relation)?,
                None => guess(match children { Array(items) if !is_factory(children) => &items.first().ok_or("hasAttached() of nothing")?.1, other => other }, true)?,
            };
            need(&relation)?;
            relations.push_item(list!["has", relation.as_str(), children.clone(), rest.first().cloned().unwrap_or(list![])])?;
        }
        ("trashed", []) => states.push_item(list!["columns", array!["deleted_at" => text(&now())]])?,
        (state, given) if own.states.iter().any(|(name, _)| *name == state) || crate::app_facts::STATES.contains(&(own.class, state)) => {
            // Before any row is made, and any event runs.
            if MODELS.iter().any(|model| model.class == own.class && !model.states.contains(&state)) {
                return Err(format!("the factory of {} in Rust has no state {state}", short(own.class)).into());
            }
            states.push_item(list!["state", state, Array(given.iter().cloned().enumerate().map(|(index, value)| (Int(index as i64), value)).collect())])?;
        }
        ("create" | "createOne" | "createQuietly" | "createMany", given) if given.len() <= 1 => {
            if name == "createQuietly" {
                return Err("needs PHP (->createQuietly(): the hooks of a model in Rust always run)".into());
            }
            let given = given.first().cloned().unwrap_or(Null);
            if name == "createMany" {
                let rows = match &given {
                    Int(count) => (0..*count).map(|_| list![]).collect(),
                    Array(rows) => rows.iter().map(|(_, row)| row.clone()).collect::<Vec<_>>(),
                    _ => return Err("createMany() without its rows".into()),
                };
                let one = array!["__factory" => list![class.as_str(), states, relations, Null]];
                let made = rows.into_iter().enumerate().map(|(index, row)| Ok((Int(index as i64), factory_method(&one, "create", &[row])?))).collect::<Result<_>>()?;
                return Ok(Array(made));
            }
            if name == "createOne" {
                count = Null;
            }
            return create_all(own, &states, &relations, &count, array_items(given));
        }
        (magic, given) if (magic.starts_with("has") || magic.starts_with("for")) && magic.len() > 3 => {
            let mut letters = magic[3..].chars();
            let relation: String = letters.next().map(|first| first.to_lowercase().chain(letters).collect()).unwrap_or_default();
            need(&relation)?;
            let related = related_class(own, &relation)?;
            let mut children = array!["__factory" => list![related, list![], list![], Null]];
            for value in given {
                children = match value {
                    count @ Int(_) => factory_method(&children, "count", std::slice::from_ref(count))?,
                    columns @ Array(_) => factory_method(&children, "state", std::slice::from_ref(columns))?,
                    other => return Err(format!("->{magic}({})", shown(other)).into()),
                };
            }
            relations.push_item(if magic.starts_with("has") { list!["has", relation.as_str(), children, list![]] } else { list!["for", relation.as_str(), children] })?;
        }
        _ => return Err(format!("{}::factory()->{name}()", short(&class)).into()),
    }
    Ok(array!["__factory" => list![class.as_str(), states, relations, count]])
}

enum Relation {
    Parent(&'static str, &'static str),
    Children(&'static str, &'static str),
    Pivot,
}

fn relation_kind(info: &ModelInfo, name: &str) -> Option<Relation> {
    if let Some(&(_, _, foreign, owner)) = info.parents.iter().find(|entry| entry.0 == name) {
        return Some(Relation::Parent(foreign, owner));
    }
    if let Some(&(_, _, foreign, local)) = info.children.iter().find(|entry| entry.0 == name) {
        return Some(Relation::Children(foreign, local));
    }
    info.relations.iter().any(|entry| entry.0 == name).then_some(Relation::Pivot)
}

fn related_class(info: &ModelInfo, name: &str) -> Result<&'static str> {
    crate::app_facts::RELATED.iter().find(|(class, relation, _)| *class == info.class && *relation == name).map(|(_, _, related)| *related).ok_or_else(|| format!("{} has no relation {name}", short(info.class)).into())
}

fn create_all(info: &'static ModelInfo, states: &Value, relations: &Value, count: &Value, given: Vec<(Value, Value)>) -> Result<Value> {
    let part = |value: &Value| -> Vec<Value> { array_items(value.clone()).into_iter().map(|(_, part)| part).collect() };
    let is_factory = |value: &Value| value.plain_entry(&text("__factory")).is_some();
    let relations: Vec<Vec<Value>> = part(relations).iter().map(part).collect();
    // The parents first: one for all the rows, and any state may still replace its key.
    let mut parents = Vec::new();
    for relation in relations.iter().filter(|relation| relation[0] == text("for")) {
        let Some(Relation::Parent(foreign, owner)) = relation_kind(info, &string(&relation[1])?) else {
            return Err(format!("needs PHP (->for() through {} of {})", shown(&relation[1]), short(info.class)).into());
        };
        let parent = if is_factory(&relation[2]) { factory_method(&relation[2], "create", &[])? } else { relation[2].clone() };
        parents.push((text(foreign), attribute(&parent, owner)?));
    }
    let one = |index: i64| -> Result<Value> {
        let mut layers = Vec::new();
        if !parents.is_empty() {
            layers.push(Layer::Columns(stored(info, parents.clone())?));
        }
        for state in part(states) {
            let state = part(&state);
            layers.push(match string(&state[0])?.as_str() {
                "state" => Layer::State(string(&state[1])?, part(&state[2])),
                "sequence" => {
                    let rows = part(&state[1]);
                    Layer::Columns(stored(info, array_items(rows[index as usize % rows.len()].clone()))?)
                }
                _ => Layer::Columns(stored(info, array_items(state[1].clone()))?),
            });
        }
        // PHP merges the states before any of their values reaches the database: one that the next takes the place
        // of may not even be of the type of its column.
        let mut later = given.iter().map(|(column, _)| string(column)).collect::<Result<Vec<String>>>()?;
        for layer in layers.iter_mut().rev() {
            match layer {
                Layer::Columns(row) => {
                    row.retain(|(column, _)| !later.contains(column));
                    later.extend(row.iter().map(|(column, _)| column.clone()));
                }
                // What a state gives may come from the columns before it.
                Layer::State(..) => later.clear(),
            }
        }
        let made = insert_model(info.class, true, layers, given.clone())?;
        for relation in relations.iter().filter(|relation| relation[0] == text("has")) {
            let name = string(&relation[1])?;
            match relation_kind(info, &name) {
                Some(Relation::Children(foreign, local)) => {
                    let children = factory_method(&relation[2], "state", &[array![foreign => attribute(&made, local)?]])?;
                    factory_method(&children, "create", &[])?;
                }
                Some(Relation::Pivot) => {
                    let children = if is_factory(&relation[2]) { factory_method(&relation[2], "create", &[])? } else { relation[2].clone() };
                    let children = if let Array(_) = children { children } else { list![children] };
                    pivot(&made, &name, "attach", &[children, relation[3].clone()])?;
                }
                _ => return Err(format!("needs PHP (->has() through {name} of {})", short(info.class)).into()),
            }
        }
        Ok(made)
    };
    Ok(match count {
        Int(count) => Array((0..*count).map(|index| Ok((Int(index), one(index)?))).collect::<Result<_>>()?),
        _ => one(0)?,
    })
}

// --- Steps ------------------------------------------------------------------------

/// `Project::withTrashed()`, `Project::query()`...: None leaves the call to the evaluator above.
pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if short(class) == "DB" && name == "getDriverName" {
        return Ok(Some(text(match driver()? {
            Driver::Postgres => "pgsql",
            Driver::Sqlite => "sqlite",
            Driver::MySql => "mysql",
            _ => "mariadb",
        })));
    }
    match (short(class), name, args) {
        ("Date" | "Carbon" | "CarbonImmutable", "setTestNow", [] | [Null]) => return crate::browser_data::clock(None).map(|()| Some(Null)),
        ("Date" | "Carbon" | "CarbonImmutable", "setTestNow", [time]) => return crate::browser_data::clock(Some(parse_time(&string(time)?)?)).map(|()| Some(Null)),
        _ => {}
    }
    if matches!(short(class), "Mail" | "Queue" | "Bus" | "Notification" | "Http" | "Event" | "Storage" | "Sanctum" | "Schema") {
        return Err(format!("needs PHP ({}::{name}(): the page is served by another process)", short(class)).into());
    }
    let Ok(info) = info(class) else { return Ok(None) };
    if name == "factory" {
        let (count, state) = match args {
            [] => (Null, None),
            [count @ Int(_)] => (count.clone(), None),
            [state @ Array(_)] | [Null, state @ Array(_)] => (Null, Some(state)),
            [count @ Int(_), state @ Array(_)] => (count.clone(), Some(state)),
            _ => return Err(format!("{}::factory() with these arguments", short(class)).into()),
        };
        let factory = array!["__factory" => list![info.class, list![], list![], count]];
        return Ok(Some(match state {
            Some(state) => factory_method(&factory, "state", std::slice::from_ref(state))?,
            None => factory,
        }));
    }
    match (name, args) {
        ("create" | "forceCreate", [Array(attributes)]) => return insert_model(info.class, false, Vec::new(), attributes.clone()).map(Some),
        ("query" | "newQuery", []) => return query_of(info).map(Some),
        _ => {}
    }
    query_method(&query_of(info)?, name, args).map(Some)
}

pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (name, args) {
        ("route", [route, rest @ ..]) => route_url(&string(route)?, rest)?,
        // The adapter gives the browser the path of a URL of the application.
        ("applicationPath", [url]) => application_path(&string(url)?)?,
        ("url", [path]) => text(&format!("{}/{}", crate::browser_data::origin(), string(path)?.trim_start_matches('/'))),
        ("context", []) => Object(u64::MAX),
        ("today", []) => text(&format!("{} 00:00:00", &now()[..10])),
        ("databaseSoftState", [subject, columns, Null, column, wanted @ ..]) => {
            let mut conditions = Vec::new();
            let table = if let Some(found) = model(subject) {
                let info = info(&found.class)?;
                conditions.push((text(key_name(info)?), key(subject)?));
                info.table.to_owned()
            } else {
                super::table_of(subject)?
            };
            conditions.extend(array_items(columns.clone()));
            let mut parts: Vec<Value> = conditions.into_iter().map(|(column, value)| list![column, "=", value]).collect();
            // assertSoftDeleted(), or assertNotSoftDeleted() with false.
            let deleted = wanted.first().is_none_or(Value::truthy);
            parts.push(list![column.clone(), if deleted { "!=" } else { "=" }, Null]);
            let mut binds = Vec::new();
            let filter = where_sql(&table, &parts, &mut binds)?;
            Bool(number(&format!("SELECT count(*) FROM {} AS t{filter}", quoted(&table)?), binds)? > 0)
        }
        ("config", _) => return Err("needs PHP (config() of the application in PHP)".into()),
        _ => return Ok(None),
    }))
}

fn application_path(url: &str) -> Result<Value> {
    let origin = crate::browser_data::origin();
    let path = url.strip_prefix(origin.as_str()).unwrap_or(url);
    if path.is_empty() {
        return Ok(text("/"));
    }
    if !path.starts_with('/') || path.starts_with("//") {
        return Err(Box::new(Failed(format!("Expected a URL of the application: {url}"))));
    }
    Ok(text(path))
}

/// `route('projects.show', $project)`, with the routes of the application in PHP: a test asks for the same
/// address wherever it runs.
fn route_url(name: &str, args: &[Value]) -> Result<Value> {
    let &(_, uri, fields) = crate::app_facts::ROUTES.iter().find(|(route, ..)| *route == name).ok_or_else(|| Box::new(Failed(format!("Route [{name}] not defined."))) as Box<dyn std::error::Error>)?;
    if uri.starts_with("//") {
        return Err(format!("needs PHP (the route {name} has its own domain)").into());
    }
    let mut given = match args.first() {
        None | Some(Null) => Vec::new(),
        Some(Array(items)) => items.clone(),
        Some(one) => vec![(Int(0), one.clone())],
    };
    let mut path = String::new();
    let mut rest = uri;
    while let Some(open) = rest.find('{') {
        path.push_str(&rest[..open]);
        let close = rest[open..].find('}').ok_or("a route without }")? + open;
        let parameter = &rest[open + 1..close];
        let (parameter, optional) = parameter.strip_suffix('?').map_or((parameter, false), |name| (name, true));
        let at = given.iter().position(|(key, _)| *key == text(parameter)).or_else(|| given.iter().position(|(key, _)| matches!(key, Int(_))));
        match at {
            Some(at) => {
                let value = given.remove(at).1;
                let value = match model(&value) {
                    Some(found) => {
                        let info = info(&found.class)?;
                        let field = fields.iter().find(|(name, _)| *name == parameter).map(|(_, field)| *field);
                        attribute(&value, field.or(info.route_key).ok_or_else(|| format!("needs PHP (getRouteKey() of {})", short(&found.class)))?)?
                    }
                    None => value,
                };
                path.push_str(&url_encode(&string(&value)?, false));
            }
            None if optional => {}
            None => return Err(Box::new(Failed(format!("Missing required parameter for [Route: {name}] [URI: {uri}] [Missing parameter: {parameter}].")))),
        }
        rest = &rest[close + 1..];
    }
    path.push_str(rest);
    let mut path = if path.len() > 1 { path.trim_end_matches('/').to_owned() } else { path };
    let query: Vec<(String, String)> = given.iter().map(|(key, value)| Ok((string(key)?, string(&plain(value)?)?))).collect::<Result<_>>()?;
    append_query(&mut path, &query);
    let relative = matches!(args.get(1), Some(Bool(false)));
    Ok(text(&if relative { path } else { format!("{}{}", crate::browser_data::origin(), if path == "/" { "" } else { &path }) }))
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if *target == Object(u64::MAX) {
        return Ok(Some(match (name, args) {
            ("actingAs" | "be", [user, rest @ ..]) => {
                if rest.first().is_some_and(|guard| !matches!(guard, Null) && *guard != text("web")) {
                    return Err(format!("needs PHP (actingAs() of the guard {})", shown(&rest[0])).into());
                }
                let found = model(user).ok_or("acting as a value that is not a model")?;
                crate::browser_data::acting_as(user, typed(&found.class)?)?;
                target.clone()
            }
            ("travelTo", [time]) => {
                crate::browser_data::clock(Some(parse_time(&string(time)?)?))?;
                Null
            }
            ("freezeTime" | "freezeSecond", []) => {
                let now = laravel::now().timestamp();
                let now = laravel::time::Timestamp::from_second(now.as_second())?;
                crate::browser_data::clock(Some(now))?;
                text(&format_time(now))
            }
            ("travelBack", []) => {
                crate::browser_data::clock(None)?;
                Null
            }
            ("travel", _) => return Err("needs PHP ($this->travel(): give $this->travelTo() the date)".into()),
            _ => return Err(format!("needs PHP ($this->{name}(): the page is served by another process)").into()),
        }));
    }
    let Some(found) = model(target) else { return Ok(None) };
    let info = info(&found.class)?;
    Ok(Some(match (name, args) {
        ("delete", []) => delete(target, false)?,
        ("forceDelete", []) => delete(target, true)?,
        ("trashed", []) if soft_deletes(info) => Bool(attribute(target, "deleted_at")? != Null),
        ("restore", []) if soft_deletes(info) => {
            fill(target, &[(text("deleted_at"), Null)])?;
            save(target, true)?;
            Bool(true)
        }
        ("fresh", []) => match read_key(info, &row_key(target)?)? {
            Some(attributes) => remember(Model { class: found.class, original: attributes.clone(), attributes, exists: true }),
            None => Null,
        },
        ("updateQuietly", [Array(changes)]) => {
            fill(target, changes)?;
            save(target, false)?;
            Bool(true)
        }
        ("increment" | "decrement", [column, rest @ ..]) if rest.len() <= 1 => {
            let by = rest.first().map_or(Ok(1), int_of)?;
            let now = int_of(&attribute(target, &string(column)?)?)?;
            fill(target, &[(column.clone(), Int(if name == "increment" { now + by } else { now - by }))])?;
            save(target, true)?;
            Int(1)
        }
        ("getAttribute", [column]) => model_property(target, &string(column)?)?,
        ("getRawOriginal", [column]) => found.original.iter().find(|(name, _)| text(name) == *column).map_or(Null, |(_, value)| value.clone()),
        ("load" | "loadMissing", _) => target.clone(),
        (relation, []) if relation_kind(info, relation).is_some() => relation_query(target, relation)?.ok_or("a relation")?,
        _ => return Ok(None),
    }))
}

/// What PHP has as an object and the evaluator as its text or its rows: a date, a case of an enum and a
/// collection. The test gets a handle, so that `expect($task->due_at)->toBe('2026-01-15 18:45:00')` and
/// `expect($project->status)->toBe('draft')` fail as they do in Pest, and its steps give the handle back.
pub mod objects {
    use super::*;

    const HANDLES: u64 = 1 << 50;

    #[derive(Clone, Debug, PartialEq)]
    enum Held {
        Date(String),
        Case(String, Value),
        Collection(Value),
    }

    /// The kind of what `$model->name` read last.
    #[derive(Clone, PartialEq)]
    enum Kind {
        Plain,
        Date,
        Case(String),
        Collection,
    }

    thread_local! {
        static HELD: std::cell::RefCell<Vec<Held>> = const { std::cell::RefCell::new(Vec::new()) };
        static LAST: std::cell::RefCell<Kind> = const { std::cell::RefCell::new(Kind::Plain) };
        /// The dates and the cases that the step read, as the evaluator has them.
        static SEEN: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    pub fn begin() {
        LAST.set(Kind::Plain);
        SEEN.take();
    }

    pub fn read(cast: Option<&str>, value: &Value) {
        let cast = cast.unwrap_or_default();
        let (kind, rest) = cast.split_once(':').unwrap_or((cast, ""));
        let lower = kind.to_ascii_lowercase();
        let kind = match lower.as_str() {
            _ if *value == Null => Kind::Plain,
            "enum" => Kind::Case(rest.trim_start_matches('\\').to_owned()),
            "timestamp" => Kind::Plain,
            name if DATES.contains(&name) => Kind::Date,
            "collection" => Kind::Collection,
            _ => Kind::Plain,
        };
        if matches!(kind, Kind::Date | Kind::Case(_)) {
            SEEN.with_borrow_mut(|seen| seen.push(value.clone()));
        }
        LAST.set(kind);
    }

    fn hold(object: Held) -> Value {
        HELD.with_borrow_mut(|held| {
            // An enum has one object for each case; two dates and two collections are never the same one.
            let known = matches!(object, Held::Case(..)).then(|| held.iter().position(|one| *one == object)).flatten();
            let index = known.unwrap_or_else(|| {
                held.push(object);
                held.len() - 1
            });
            Object(HANDLES + index as u64)
        })
    }

    fn held(value: &Value) -> Option<Held> {
        let Object(id) = value else { return None };
        if *id == u64::MAX {
            return None;
        }
        HELD.with_borrow(|held| held.get(usize::try_from(id.checked_sub(HANDLES)?).ok()?).cloned())
    }

    pub fn date(value: &Value) -> Option<String> {
        if let Some(Held::Date(date)) = held(value) { Some(date) } else { None }
    }

    pub fn collection(value: &Value) -> Option<Value> {
        if let Some(Held::Collection(items)) = held(value) { Some(items) } else { None }
    }

    /// The value as the evaluator has it.
    pub fn opened(value: &Value) -> Value {
        match (value, held(value)) {
            (_, Some(Held::Date(date))) => text(&date),
            (_, Some(Held::Case(_, case))) => case,
            (_, Some(Held::Collection(items))) => items,
            (Array(items), _) => Array(items.iter().map(|(key, item)| (key.clone(), opened(item))).collect()),
            _ => value.clone(),
        }
    }

    fn enum_case(class: &str, case: &str) -> Option<String> {
        let class = class.trim_start_matches('\\');
        let named = |exact: bool| crate::factories::ENUMS.iter().find(move |(owner, name, _)| *name == case && if exact { *owner == class } else { short(owner) == short(class) });
        named(true).or_else(|| named(false)).map(|(owner, ..)| (*owner).to_owned())
    }

    // What answers a text or an array of PHP's own.
    const TEXTS: &[&str] = &[
        "format", "isoFormat", "translatedFormat", "toDateString", "toDateTimeString", "toTimeString", "toIso8601String", "toISOString", "toJSON", "toString", "diffForHumans", "getTimestamp", "timestamp", "value",
        "name", "implode", "join", "getKey", "getRouteKey",
    ];
    const ARRAYS: &[&str] = &["all", "toArray", "getAttributes", "getOriginal", "getChanges", "getDirty", "modelKeys", "json", "attributesToArray", "validated"];

    fn kind_of(expression: &super::super::Expr, value: &Value) -> Option<Kind> {
        use super::super::Expr;
        let last = || LAST.with_borrow(Clone::clone);
        let date = |name: &str| ["add", "sub", "startOf", "endOf", "set"].iter().any(|start| name.strip_prefix(start).is_some_and(|rest| rest.starts_with(|letter: char| letter.is_ascii_uppercase()))) || matches!(name, "copy" | "clone" | "toImmutable" | "toMutable" | "utc");
        let is_array = matches!(value, Array(_));
        Some(match expression {
            Expr::Constant(class, case) => enum_case(class, case).map_or(Kind::Plain, Kind::Case),
            Expr::Property(_, name, _) if matches!(name.as_str(), "value" | "name" | "timestamp") && last() != Kind::Plain && !is_array => Kind::Plain,
            Expr::Property(..) => last(),
            Expr::Method(_, name, ..) if is_array => {
                if ARRAYS.contains(&name.as_str()) {
                    Kind::Plain
                } else if matches!(name.as_str(), "only" | "except") {
                    return None;
                } else {
                    Kind::Collection
                }
            }
            Expr::Method(_, name, ..) if TEXTS.contains(&name.as_str()) => Kind::Plain,
            Expr::Method(_, name, ..) if date(name) => Kind::Date,
            Expr::Static(class, name, _) if matches!(short(class), "Carbon" | "CarbonImmutable" | "Date") && matches!(name.as_str(), "parse" | "now" | "today" | "createFromTimestamp") => Kind::Date,
            Expr::Static(_, name, _) if is_array && matches!(name.as_str(), "all" | "get" | "pluck" | "find" | "findMany" | "create" | "createMany") => Kind::Collection,
            Expr::Call(name, _) if matches!(name.trim_start_matches('\\'), "now" | "today") => Kind::Date,
            Expr::Call(name, _) if name.trim_start_matches('\\') == "collect" => Kind::Collection,
            Expr::Assign(_, value_of) => return kind_of(value_of, value),
            // An array that is written in the test, or that a function of PHP gives.
            Expr::Array(_) | Expr::Call(..) | Expr::Literal(_) | Expr::Variable(_) if is_array => Kind::Plain,
            _ => return None,
        })
    }

    /// What the step gives to the test. Where a date or a case could pass for its text, it needs PHP.
    pub fn sealed(expression: &super::super::Expr, value: Value) -> Result<Value> {
        // The evaluator's own: a query, a factory, a response.
        let own = matches!(&value, Array(items) if matches!(items.as_slice(), [(Text(key), _)] if key.starts_with(b"__")));
        if own || !matches!(value, Text(_) | Int(_) | Array(_)) {
            return Ok(value);
        }
        let seen = |value: &Value| SEEN.with_borrow(|seen| seen.contains(value));
        let kind = kind_of(expression, &value);
        Ok(match (kind, value) {
            (Some(Kind::Date), Text(date)) => hold(Held::Date(String::from_utf8(date)?)),
            (Some(Kind::Case(class)), case) => hold(Held::Case(class, case)),
            (kind, Array(items)) => {
                if items.iter().any(|(_, item)| seen(item)) {
                    return Err("needs PHP (an array of dates or of cases of an enum)".into());
                }
                match kind {
                    Some(Kind::Collection) => hold(Held::Collection(Array(items))),
                    Some(_) => Array(items),
                    None if items.iter().any(|(_, item)| matches!(item, Object(_))) => return Err("needs PHP (an array or a collection: the expression doesn't say)".into()),
                    None => Array(items),
                }
            }
            (None | Some(Kind::Collection), value) if seen(&value) => return Err("needs PHP (a date or a case of an enum: the expression doesn't say)".into()),
            (Some(Kind::Plain), value) if !matches!(expression, super::super::Expr::Property(..)) && seen(&value) && !matches!(expression, super::super::Expr::Method(..)) => {
                return Err("needs PHP (a date or a case of an enum: the expression doesn't say)".into());
            }
            (_, value) => value,
        })
    }

    /// The matchers of Pest for these objects. None: the evaluator answers with their values.
    pub fn expectation(args: &[Value]) -> Result<Option<bool>> {
        let [subject, matcher, want] = args else { return Ok(None) };
        let matcher = string(matcher)?;
        let (one, other) = (held(subject), held(want));
        if one.is_none() && other.is_none() {
            return Ok(None);
        }
        Ok(match (matcher.as_str(), one, other) {
            ("toEqual", Some(Held::Date(date)), None) if matches!(want, Text(_)) => Some(text(&date) == *want),
            ("toEqual", None, Some(Held::Date(date))) if matches!(subject, Text(_)) => Some(text(&date) == *subject),
            ("toEqual", Some(one), Some(other)) => match (one, other) {
                (Held::Collection(_), Held::Collection(_)) => None,
                (one, other) => Some(one == other),
            },
            ("toEqual", ..) => Some(false),
            ("toBeInstanceOf", Some(one), _) => {
                let class = string(want)?;
                let class = class.trim_start_matches('\\');
                Some(match (one, class) {
                    (Held::Date(_), "DateTimeInterface" | "Carbon\\CarbonInterface") => true,
                    (Held::Case(..), "UnitEnum" | "BackedEnum") => true,
                    (Held::Case(own, _), class) => own == class,
                    (Held::Collection(_), "Illuminate\\Support\\Collection" | "Illuminate\\Contracts\\Support\\Arrayable") => true,
                    _ => return Err(format!("needs PHP (toBeInstanceOf {class})").into()),
                })
            }
            ("toContain" | "toHaveCount" | "toBeEmpty" | "toBeIterable", Some(Held::Collection(_)), _) => None,
            ("toBeGreaterThan" | "toBeLessThan" | "toBeGreaterThanOrEqual" | "toBeLessThanOrEqual", Some(Held::Date(_)), Some(Held::Date(_))) => None,
            (matcher, ..) => return Err(format!("needs PHP ({matcher} of a date, of a case of an enum or of a collection)").into()),
        })
    }
}
