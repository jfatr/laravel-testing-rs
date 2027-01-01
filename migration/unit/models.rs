// The data of a test, over the application's own models: `suite browser` and `suite rust` compile this inside
// backend.rs (`cfg(rust_data)`).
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
    /// The events whose listeners have no Rust form, and why.
    pub events: &'static [(&'static str, &'static str)],
    /// The column that the application in Rust finds its rows by, which may be another than PHP's key.
    pub key: fn() -> &'static str,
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

pub use super::Layer;

/// What the model or the factory of the application in Rust doesn't have: the evaluator may have it.
#[derive(Debug)]
struct Lacks(String);

impl std::fmt::Display for Lacks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Lacks {}

/// Whether the model of the application can't write a row that PHP writes: it lacks a column, or it asks for one that
/// the test leaves to the default of the table.
fn leaves_to_php(error: &Box<dyn std::error::Error>) -> bool {
    error.is::<Lacks>() || error.to_string().starts_with("can't create a `")
}

pub fn lacks(what: impl Into<String>) -> Box<dyn std::error::Error> {
    Box::new(Lacks(what.into()))
}

/// How a column of a model takes a value that the database decoded.
pub struct Setter<M: Typed> {
    name: &'static str,
    /// `Issue.user_id`, as the factory calls a column that it computes from others.
    given: &'static str,
    create: Create<M>,
    update: Update<M>,
    leave: Leave,
}

/// `left_to_states` for the type of a column. The models of the application itself have states of their own.
#[cfg(php_application)]
type Leave = fn(&'static str, &'static str, &Row, bool) -> laravel::Result<()>;
#[cfg(not(php_application))]
type Leave = ();

type Create<M> = fn(CreateBuilder<M>, &Row) -> laravel::Result<CreateBuilder<M>>;
type Update<M> = for<'a> fn(UpdateBuilder<'a, M>, &Row) -> laravel::Result<UpdateBuilder<'a, M>>;

fn setter<M: Typed>(model: &str, name: &'static str, create: Create<M>, update: Update<M>, leave: Leave) -> Setter<M> {
    Setter { name, given: Box::leak(format!("{model}.{name}").into_boxed_str()), create, update, leave }
}

#[cfg(php_application)]
fn leaves<M, T: laravel::db::Decode + Clone + Send + 'static>(_: Column<M, T>) -> Leave {
    left_to_states::<T>
}

#[cfg(not(php_application))]
fn leaves<M, T>(_: Column<M, T>) -> Leave {}

/// Compiled once for the columns of a model that have the same type, as `updated` is.
fn created<M: Typed, T: laravel::db::Decode + Send + 'static>(create: CreateBuilder<M>, column: Column<M, T>, row: &Row) -> laravel::Result<CreateBuilder<M>>
where
    Column<M, T>: laravel::model::ColumnsOf<M, Value = T>,
{
    Ok(create.set(column, row.try_get::<T>(column.name())?))
}

fn updated<'a, M: Typed, T: laravel::db::Decode + Send + 'static>(update: UpdateBuilder<'a, M>, column: Column<M, T>, row: &Row) -> laravel::Result<UpdateBuilder<'a, M>>
where
    Column<M, T>: laravel::model::ColumnsOf<M, Value = T>,
{
    Ok(update.set(column, row.try_get::<T>(column.name())?))
}

/// Tells the factory that a state gave that column, which it does not compute from others then. The models of
/// the application itself compute none.
fn given_to_row(column: &'static str) {
    #[cfg(php_application)]
    crate::php_models::fake::give(column);
}

/// Keeps what the test gave to a column for the states after it, which read it as the ones before leave theirs. One that
/// the column has in another way than the test wrote it, such as a hash, is PHP's to read.
#[cfg(php_application)]
fn left_to_states<T: laravel::db::Decode + Clone + Send + 'static>(name: &'static str, given: &'static str, row: &Row, is_same: bool) -> laravel::Result<()> {
    let value = if is_same { Ok(row.try_get::<T>(name)?) } else { Err(laravel::Error::msg(format!("needs PHP (a state reads {given}, which the row has in another way than the test gives it)"))) };
    crate::php_models::fake::leave(given, &crate::php_models::fake::row(std::future::ready(value)));
    Ok(())
}

/// Whether a state reads the same in the column as in what the test gave to it.
#[cfg(php_application)]
fn is_as_given(table: &str, column: &str, stored: &Value, given: &Value) -> Result<bool> {
    if *stored == Null || *given == Null {
        return Ok(stored == given);
    }
    let known = column_type(table, column)?;
    Ok(match (known.kind, given) {
        // Neither the key of a parent nor the value of a case is another one: only what it is written as.
        _ if model(given).is_some() => true,
        (Kind::Int, Int(_)) | (Kind::Bool, Bool(_)) | (Kind::Float, Float(_) | Int(_)) => stored == given,
        // A text of a fixed width gets spaces.
        (Kind::Text, Text(_)) => stored == given && !(known.declared.starts_with("character(") || known.declared.starts_with("bpchar") || known.declared.starts_with("char(")),
        _ => false,
    })
}

/// An argument of a factory's state, as the type that it declares.
pub fn argument<T: serde::de::DeserializeOwned>(arguments: &[Value], index: usize) -> Result<T> {
    let value = arguments.get(index).ok_or_else(|| format!("the state needs its argument {}", index + 1))?;
    serde_json::from_str(&json_text(value)?).map_err(|error| format!("needs PHP (the argument {} of a state: {error})", shown(value)).into())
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
        Some(list @ Array(_)) => items_of(list),
        _ => arguments.iter().skip(index).cloned().collect(),
    };
    given.iter().map(|model| find(&super::key(model)?)).collect()
}

/// The columns of `row` that the model has a setter for; one that it lacks fails the case.
pub fn columns_of<'a, M: Typed>(setters: &'a [Setter<M>], class: &str, row: &Array_) -> Result<Vec<&'a Setter<M>>> {
    let mut chosen = Vec::new();
    for (column, _) in row {
        let Some(setter) = setters.iter().find(|setter| setter.name == column) else { return Err(no_column(class, column)) };
        chosen.push(setter);
    }
    Ok(chosen)
}

fn no_column(class: &str, column: &str) -> Box<dyn std::error::Error> {
    lacks(format!("the model of {} in Rust has no column {column}", short(class)))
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
    lacks(format!("the model of {} in Rust doesn't take what the test gives to {column}: {error:#}", short(class)))
}

/// The key of a model that was written, as PHP reads it.
pub fn key_value<M: Typed>(model: &M) -> Result<Value> {
    let json = serde_json::to_string(M::META.key.get(model))?;
    parse_json(json.as_bytes()).ok_or_else(|| "a model without a key".into())
}

/// Waits for a future of a model. What the runtime does around it compiles once, and not again for each model.
fn wait_for<T>(work: impl Future<Output = T>) -> T {
    let mut done = None;
    let work: std::pin::Pin<Box<dyn Future<Output = ()> + '_>> = Box::pin(async { done = Some(work.await) });
    wait(work);
    done.expect("the work of a model ended")
}

/// The model of a key, on the columns that laravel-rust reads.
pub fn find<M: Typed>(key: &Value) -> Result<M> {
    let row = row_of(M::META.table, M::META.key.name(), key)?;
    match wait_for(row.select_one_as::<M>()) {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(no_row(M::META.name, key)),
        Err(error) => Err(database_error(error)),
    }
}

fn row_of(table: &str, column: &str, key: &Value) -> Result<laravel::db::Query<'static>> {
    let mut binds = Vec::new();
    let condition = condition(table, column, "=", key, &mut binds)?;
    query(&format!("SELECT * FROM {} AS t WHERE {condition}", quoted(table)?), binds)
}

fn no_row(model: &str, key: &Value) -> Box<dyn std::error::Error> {
    Box::new(Failed(format!("No query results for model [{model}] {}", shown(key))))
}

pub fn update<M: Typed>(setters: &'static [Setter<M>], class: &'static str, key: &Value, row: &Array_) -> Result<()> {
    let chosen = columns_of(setters, class, row)?;
    let decoded = decoded(M::META.table, row)?;
    let mut model = find::<M>(key)?;
    let mut update = UpdateBuilder::new(&mut model);
    for setter in chosen {
        update = (setter.update)(update, &decoded).map_err(|error| written(class, setter.name, &error))?;
    }
    wait_for(std::future::IntoFuture::into_future(update)).map_err(database_error)
}

macro_rules! typed_model {
    ($class:literal => $name:ident in $module:ident;
        gap: $gap:expr;
        events: [$($event:expr),*];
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
                SETTERS.get_or_init(|| {
                    vec![$(setter(
                        stringify!($name),
                        $name::$column.name(),
                        |create, row| created(create, $name::$column, row),
                        |update, row| updated(update, $name::$column, row),
                        leaves($name::$column),
                    )),*]
                })
            }

            fn columns() -> Vec<&'static str> {
                setters().iter().map(Setter::name).collect()
            }

            typed_model!(@create $made $name $class [$($state => |$factory, $arguments| $call,)*] [$($with => |$with_factory, $row| $with_call,)*]);

            fn create(layers: Vec<Layer>, factory: bool, given: &Array_) -> Result<Value> {
                let create = if factory {
                    // create([...]) is one more state.
                    wait_for(made([layers, vec![Layer::Columns(given.to_vec(), Vec::new())]].concat()))?
                } else {
                    state_of(setters(), $class, given)?(CreateBuilder::<$name>::new())
                };
                let model: $name = wait_for(std::future::IntoFuture::into_future(create)).map_err(database_error)?;
                key_value(&model)
            }

            fn change(key: &Value, row: &Array_) -> Result<()> {
                update::<$name>(setters(), $class, key, row)
            }

            fn delete(key: &Value) -> Result<()> {
                wait_for(find::<$name>(key)?.delete()).map_err(database_error)
            }

            typed_model!(@sign_in $signs_in $name);

            pub static MODEL: TypedModel = TypedModel {
                class: $class,
                gap: $gap,
                events: &[$($event),*],
                key: || <$name as Typed>::META.key.name(),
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
                    Layer::Columns(row, _) if row.is_empty() => factory,
                    Layer::Columns(row, given) => {
                        // The columns that the factory computes others from tell them their value, unless the
                        // test gives those too.
                        const WITHS: &[&str] = &[$($with),*];
                        let chosen = columns_of(setters(), $class, &row)?;
                        let named: Vec<&'static str> = chosen.iter().map(|setter| setter.given).collect();
                        // create([...]) is the last state: nothing reads what it gives.
                        #[cfg(php_application)]
                        let leaves = {
                            let table = <$name as laravel::model::Model>::META.table;
                            let values = decoded(table, &row)?;
                            let mut leaves = Vec::new();
                            for (setter, (column, stored)) in chosen.iter().zip(&row).filter(|_| !given.is_empty()) {
                                let is_same = given.iter().rev().find(|(name, _)| name == column).map_or(Ok(false), |(_, given)| is_as_given(table, column, stored, given))?;
                                leaves.push((setter.name, setter.given, setter.leave, is_same));
                            }
                            (values, leaves)
                        };
                        let (read, row): (Vec<_>, Vec<_>) = row.into_iter().partition(|(column, _)| WITHS.contains(&column.as_str()));
                        let state = state_of(setters(), $class, &row)?;
                        let mut factory = factory.state(move |create, _| {
                            named.iter().copied().for_each(given_to_row);
                            #[cfg(php_application)]
                            for (name, given, leave, is_same) in &leaves.1 {
                                leave(name, given, &leaves.0, *is_same).expect("the same row was decoded before");
                            }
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
                    Layer::Raw(_) => return Err(lacks("the columns of a row that is not written".to_owned())),
                    Layer::Function(..) => return Err(lacks("a state of a function".to_owned())),
                    Layer::State(name, given) => match name.as_str() {
                        $($state => { let $factory = factory; let $arguments = given; $call })*
                        other => return Err(lacks(format!("the factory of {} in Rust has no state {other}", short($class)))),
                    },
                };
            }
            Ok(factory.create().into())
        }
    };
    (@create no $name:ident $class:literal [$($rest:tt)*] [$($more:tt)*]) => {
        async fn made(_: Vec<Layer>) -> Result<CreateBuilder<$name>> {
            Err(lacks(format!("{} has no factory in Rust", short($class))))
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
    MODELS.iter().copied().find(|model| model.class == class).ok_or_else(|| format!("needs PHP ({} has no model in Rust, or the tests do not name it)", short(class)).into())
}

fn whole(gap: Option<&str>) -> Result<()> {
    match gap {
        Some(why) => Err(format!("needs PHP ({why})").into()),
        None => Ok(()),
    }
}

// The rows that have something that only PHP does, or that the application in Rust has no model, column or
// factory for, are made as `suite rust` makes them: from factories.rs, with the hooks of the helpers. The
// process of `suite test` leaves them to PHP, which is there.
thread_local! {
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether `Model::withoutEvents()` or `createQuietly()` runs now.
pub fn quiet() -> bool {
    QUIET.get()
}

pub fn quietly<T>(run: impl FnOnce() -> Result<T>) -> Result<T> {
    if !made_here()? {
        return Err("needs PHP (a write without events: the hooks of a model in Rust always run)".into());
    }
    let before = QUIET.replace(true);
    let done = run();
    QUIET.set(before);
    done
}

fn made_here() -> Result<bool> {
    Ok(!cfg!(rust_events) && driver()? == Driver::Postgres)
}

pub const EVENTS: [&str; 8] = ["creating", "created", "saving", "saved", "updating", "updated", "deleting", "deleted"];
const CREATES: &[&str] = &["creating", "created", "saving", "saved"];
const BEFORE: &[&str] = &["saving", "creating", "updating"];
const UPDATES: &[&str] = &["saving", "updating", "updated", "saved"];

/// The events of a write that the model leaves to the helpers of the project (`Issue::created`), which run after it.
/// None when the model can't write the row: something else of it has no Rust form, or a helper is for an event that
/// the model hears as well or that goes before the write. Such a row is made here, with all the helpers.
fn heard(info: &ModelInfo, typed: &TypedModel, gap: Option<&str>, write: &[&str]) -> Result<Option<Vec<&'static str>>> {
    let unheard: Vec<&(&'static str, &'static str)> = typed.events.iter().filter(|(event, _)| write.contains(event) || !EVENTS.contains(event) && write.contains(&"deleting")).collect();
    let is_hooked = |event: &str| helper(&format!("{}::{event}", short(info.class))).is_some();
    let after = |event: &str| matches!(event, "created" | "saved" | "updated" | "deleted");
    if gap.is_none() && unheard.iter().all(|(event, _)| after(event) && is_hooked(event)) && EVENTS.iter().filter(|event| is_hooked(event)).all(|event| typed.events.iter().any(|(name, _)| name == event)) {
        return Ok(Some(unheard.iter().map(|(event, _)| *event).collect()));
    }
    if made_here()? {
        return Ok(None);
    }
    whole(gap.or(unheard.first().map(|(_, why)| *why)))?;
    Err(format!("needs PHP (the helpers of {})", short(info.class)).into())
}

/// Whether the listeners of PHP hear this event of a write that the application's own model makes: it hears none
/// there. A model of the data process leaves its events to PHP itself.
fn is_left(info: &ModelInfo, event: &str, creates: bool) -> bool {
    #[cfg(php_application)]
    return false;
    #[cfg(not(php_application))]
    {
        let own = match event {
            "saving" | "creating" | "updating" => if creates { "creating" } else { "updating" },
            "created" | "updated" | "saved" => if creates { "created" } else { "updated" },
            "deleting" | "forceDeleting" => "deleting",
            _ => "deleted",
        };
        info.events.iter().any(|(name, _)| *name == event) && !HEARD.contains(&(info.class, own))
    }
}

/// Whether something hears one of these events here: the test, or the listeners of PHP that the model leaves.
fn is_listened(info: &ModelInfo, events: &[&str], creates: bool) -> bool {
    events::of_test_any(info, events) || !quiet() && events.iter().any(|event| is_left(info, event, creates))
}

/// The events before a write that were heard, for a write that goes on another way.
fn told(info: &ModelInfo, creates: bool) -> Vec<(&'static str, bool)> {
    BEFORE.iter().map(|event| (*event, is_left(info, event, creates))).collect()
}

// --- The three databases ---------------------------------------------------------

fn driver() -> Result<Driver> {
    Ok(connection()?.driver())
}

/// The connection of the step: the default one, or the one that `DB::connection('name')` gave.
pub fn connection() -> Result<laravel::db::Connection> {
    if STATE.with_borrow(|state| state.left) {
        return Err("needs PHP (a query of beforeApplicationDestroyed(), where the rows of the case are gone)".into());
    }
    #[cfg(not(php_application))]
    return super::connections::current();
    #[cfg(php_application)]
    laravel::db::default_connection().map_err(|error| error.to_string().into())
}

fn mysql() -> Result<bool> {
    Ok(matches!(driver()?, Driver::MySql | Driver::MariaDb))
}

fn quoted(name: &str) -> Result<String> {
    let quoted = quote(name)?;
    Ok(if mysql()? { quoted.replace('"', "`") } else { quoted })
}

fn query(sql: &str, binds: Vec<Value>) -> Result<laravel::db::Query<'static>> {
    let connection = connection()?;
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
    let used = "SELECT string_agg(format('SELECT setval(%L::regclass, COALESCE(MAX(%I), 0) + 1, false)::text FROM %s', s.oid::regclass, a.attname, d.refobjid::regclass), ' UNION ALL ') \
        FROM pg_class s JOIN pg_depend d ON d.objid = s.oid AND d.classid = 'pg_class'::regclass AND d.deptype IN ('a', 'i') \
        JOIN pg_attribute a ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid \
        WHERE CASE WHEN s.relkind = 'S' THEN pg_sequence_last_value(s.oid) END IS NOT NULL";
    for row in select(used, Vec::new())? {
        // None: no key was given yet.
        if let Some(all) = decoded_at::<Option<String>>(&row, 0)? {
            select(&all, Vec::new())?;
        }
    }
    Ok(())
}

fn select(sql: &str, binds: Vec<Value>) -> Result<Vec<Row>> {
    super::rust_backend::forget_token(sql)?;
    wait(query(sql, binds)?.select()).map_err(database_error)
}

/// `DB::statement()` with its values. What the server refuses is the QueryException of PHP.
pub fn run_statement(sql: &str, binds: Vec<Value>) -> Result<()> {
    wait(query(sql, binds)?.statement()).map(drop).map_err(refused_statement)
}

/// A column of a row by its place.
fn decoded_at<T: laravel::db::Decode>(row: &Row, index: usize) -> Result<T> {
    row.try_get(index).map_err(|error| error.to_string().into())
}

/// The rows of a query whose only column is JSON.
pub fn json_rows(sql: &str, binds: Vec<Value>) -> Result<Vec<Value>> {
    let mut values = Vec::new();
    for row in select(sql, binds)? {
        let json: Option<String> = decoded_at(&row, 0)?;
        values.push(json.and_then(|json| parse_json(json.as_bytes())).unwrap_or(Null));
    }
    Ok(values)
}

/// The type of a column that isn't NULL. Not every laravel-rust that an application has gives it (0.7 does), and all of them
/// name it when they refuse to read a boolean there.
fn type_at(row: &Row, at: usize) -> Result<Option<String>> {
    let error = match row.try_get::<Option<bool>>(at) {
        Ok(value) => return Ok(value.map(|_| "bool".to_owned())),
        Err(error) => format!("{error:#}"),
    };
    let named = error.split_once("PostgreSQL type `").and_then(|(_, rest)| rest.split_once('`'));
    named.map(|(name, _)| Some(name.to_ascii_lowercase())).ok_or_else(|| format!("the type of a column: {error}").into())
}

/// The rows of a query whose first column is JSON, each with the types of its other columns; none for that of a NULL.
pub fn typed_rows(sql: &str, binds: Vec<Value>) -> Result<Vec<(Value, Vec<Option<String>>)>> {
    let rows = select(sql, binds)?;
    let typed = rows.iter().map(|row| {
        let json: Option<String> = decoded_at(row, 0)?;
        let types = (1..row.len()).map(|at| type_at(row, at)).collect::<Result<_>>()?;
        Ok((json.and_then(|json| parse_json(json.as_bytes())).unwrap_or(Null), types))
    });
    typed.collect()
}

/// A constraint that a write breaks, or a lock that it waits for too long, is Laravel's QueryException, which a test may
/// expect.
pub fn database_error(error: laravel::Error) -> Box<dyn std::error::Error> {
    let message = format!("{error:#}");
    let unique = laravel::db::is_unique_violation(&error);
    let broken = unique || ["violates", "constraint failed", "constraint fails", "cannot be null", "doesn't have a default value", "Data too long", "Data truncated", "canceling statement due to lock timeout", "cannot affect row a second time"].iter().any(|text| message.contains(text));
    if !broken {
        return message.into();
    }
    let thrown = query_exception(&message, unique, sql_state(&error));
    REFUSED.set(Some(error));
    thrown
}

thread_local! {
    static REFUSED: std::cell::RefCell<Option<laravel::Error>> = const { std::cell::RefCell::new(None) };
}

/// For a helper that runs what the test gives it and gets a QueryException: the error of the database, as the application
/// gets it from its own queries.
pub fn with_refused<T>(read: impl FnOnce(&laravel::Error) -> T) -> Option<T> {
    REFUSED.with_borrow(|error| error.as_ref().map(read))
}

/// The code of the server, which is the one of PHP's exception.
fn sql_state(error: &laravel::Error) -> Option<&str> {
    match error.downcast_ref::<laravel::db::DatabaseError>()? {
        laravel::db::DatabaseError::Database(refused) => refused.code.as_deref(),
        _ => None,
    }
}

/// What the test's own SQL throws: the server says the same of it to PHP.
pub fn refused_statement(error: laravel::Error) -> Box<dyn std::error::Error> {
    let message = format!("{error:#}");
    // The rows of a case are in a transaction, which PHP may not have on that connection.
    if message.contains("cannot run inside a transaction block") {
        return format!("needs PHP ({message})").into();
    }
    match error.downcast_ref::<laravel::db::DatabaseError>() {
        Some(refused) if matches!(refused, laravel::db::DatabaseError::Database(_)) && !refused.is_lost_connection() => query_exception(&message, refused.is_unique_violation(), sql_state(&error)),
        _ => format!("needs PHP (DB::statement(): {message})").into(),
    }
}

const UNIQUE: &str = "Illuminate\\Database\\UniqueConstraintViolationException";

fn query_exception(message: &str, unique: bool, code: Option<&str>) -> Box<dyn std::error::Error> {
    let mut classes = vec!["Illuminate\\Database\\QueryException", "PDOException", "RuntimeException", "Exception", "Throwable"];
    if unique {
        classes.insert(0, UNIQUE);
    }
    // PDO begins with the code of the server.
    let message = &*code.map_or_else(|| message.to_owned(), |code| format!("SQLSTATE[{code}]: {message}"));
    // An error of a server with no code says nothing of it, so a test that asks needs PHP.
    let exception = code.map_or(Null, |code| object(classes[0], vec![("message".into(), text(message)), ("code".into(), text(code)), ("previous".into(), Null)]));
    let classes = make_list(classes.into_iter().map(text).collect());
    Box::new(ServiceException { binding: None, code: None, classes, message: text(message), exception })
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

/// Whether the database has the table now: a case may create or drop one.
pub fn has_table(table: &str) -> Result<bool> {
    let rows = match driver()? {
        Driver::Postgres => select("SELECT 1 FROM pg_class WHERE oid = to_regclass($1)", vec![text(&quoted(table)?)])?,
        Driver::Sqlite => select("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?", vec![text(table)])?,
        _ => select("SELECT 1 FROM information_schema.tables WHERE table_schema = database() AND table_name = ?", vec![text(table)])?,
    };
    Ok(!rows.is_empty())
}

/// The tables of `Schema::getTableListing()`, in its order: those of `schemas`, or without any those of every schema
/// that isn't of PostgreSQL itself. A table of an extension is not one of the application.
pub fn table_names(schemas: &[String], qualified: bool) -> Result<Vec<Value>> {
    if driver()? != Driver::Postgres {
        return Err("needs PHP (Schema::getTableListing() of a database besides PostgreSQL)".into());
    }
    let name = if qualified { "n.nspname || '.' || c.relname" } else { "c.relname" };
    let of = if schemas.is_empty() {
        r"n.nspname <> 'information_schema' AND n.nspname NOT LIKE 'pg\_%'".to_owned()
    } else {
        format!("n.nspname IN ({})", (1..=schemas.len()).map(|index| format!("${index}")).collect::<Vec<_>>().join(", "))
    };
    json_rows(
        &format!(
            "SELECT to_json(({name})::text)::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE c.relkind IN ('r', 'p') \
             AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.objid = c.oid AND d.deptype = 'e') AND {of} ORDER BY n.nspname, c.relname"
        ),
        schemas.iter().map(|schema| text(schema)).collect(),
    )
}

/// The names of the columns of a table: none without the table.
pub fn table_columns(table: &str) -> Result<Vec<String>> {
    Ok(columns(table)?.iter().map(|column| column.name.clone()).collect())
}

type Known<T> = std::sync::LazyLock<std::sync::Mutex<HashMap<String, T>>>;

/// The columns of a table, read once: every case has the same schema.
static KNOWN: Known<std::sync::Arc<Vec<ColumnType>>> = Known::new(Default::default);

fn locked<T>(known: &Known<T>) -> std::sync::MutexGuard<'_, HashMap<String, T>> {
    known.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

thread_local! {
    /// The tables that the case of this thread made, dropped or changed: only it has them like that, until it ends.
    static CHANGED: std::cell::RefCell<std::collections::HashSet<String>> = std::cell::RefCell::new(std::collections::HashSet::new());
    /// Whether the case ran SQL of its own that may have changed any table.
    static IS_SCHEMA_CHANGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// After a statement that the test wrote: which tables it changes isn't known.
pub fn schema_changed(sql: &str) {
    let changes = |word: &str| ["alter", "create", "drop", "rename"].iter().any(|known| word.eq_ignore_ascii_case(known));
    if sql.split(|letter: char| !letter.is_alphanumeric() && letter != '_').any(changes) {
        IS_SCHEMA_CHANGED.set(true);
    }
}

/// Whether a table may not be in this case as in the others, by the name that it is remembered with.
pub fn is_changed(named: &str) -> bool {
    IS_SCHEMA_CHANGED.get() || CHANGED.with_borrow(|changed| changed.contains(named))
}

/// The columns of a table that a test makes or drops are others from there on.
pub fn forget_columns(table: &str) {
    CHANGED.with_borrow_mut(|changed| changed.insert(known_table(table)));
}

fn columns(table: &str) -> Result<std::sync::Arc<Vec<ColumnType>>> {
    let named = known_table(table);
    let is_changed = is_changed(&named);
    if let Some(found) = locked(&KNOWN).get(&named).filter(|_| !is_changed) {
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
        let name: String = decoded_at(&row, 0)?;
        let declared: String = decoded_at(&row, 1)?;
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
    if !is_changed {
        locked(&KNOWN).insert(named, found.clone());
    }
    Ok(found)
}

fn column_type(table: &str, column: &str) -> Result<ColumnType> {
    // Never the column of another table, which has the name of this one's.
    let plain = match column.rsplit_once('.') {
        Some((of, plain)) if of == table => plain,
        Some(_) => return Err(format!("needs PHP (the column {column} in a query of {table})").into()),
        None => column,
    };
    columns(table)?.iter().find(|known| known.name == plain).cloned().ok_or_else(|| Box::new(Failed(format!("the table {table} has no column {plain}"))) as Box<dyn std::error::Error>)
}

/// SQLite keeps a date as the text that it is given: laravel-rust gives `2026-01-15T18:45:00+00:00`, with the
/// time of the application's timezone, and Eloquent `2026-01-15 18:45:00`.
fn day_and_time(column: &str) -> String {
    format!("CASE WHEN {column} LIKE '____-__-__T%' THEN replace(substr({column}, 1, 19), 'T', ' ') ELSE {column} END")
}

/// What the models in Rust write, for eloquent_dates().
#[cfg(php_application)]
#[derive(Default)]
struct Writes {
    /// How many typed writes are running: the evaluator's own statements are not of them.
    running: usize,
    /// The table of each statement, and None for one whose table its SQL doesn't say.
    tables: Vec<Option<String>>,
}

#[cfg(php_application)]
thread_local! {
    static WRITES: RefCell<std::sync::Arc<std::sync::Mutex<Writes>>> = RefCell::default();
}

/// From the start of a case.
#[cfg(php_application)]
pub fn watch_writes() {
    let writes = std::sync::Arc::new(std::sync::Mutex::new(Writes::default()));
    WRITES.set(writes.clone());
    laravel::db::manager().listen(move |query| {
        let mut writes = writes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if writes.running == 0 {
            return;
        }
        let sql = query.sql.trim_start();
        let first = sql.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
        if matches!(first.trim_end_matches(';'), "select" | "delete" | "begin" | "commit" | "rollback" | "savepoint" | "release" | "pragma") {
            return;
        }
        let of = ["insert into \"", "update \""].iter().find_map(|start| sql.get(..start.len()).filter(|head| head.eq_ignore_ascii_case(start)).map(|_| &sql[start.len()..]));
        // `"main"."posts"` is not a name of a table alone.
        let table = of.and_then(|rest| rest.split_once('"')).filter(|(_, rest)| !rest.starts_with('.')).map(|(table, _)| table.to_owned());
        writes.tables.push(table);
    });
}

/// A write through a model in Rust, from before it until it is done.
struct Writing;

impl Writing {
    fn begin() -> Self {
        #[cfg(php_application)]
        WRITES.with_borrow(|writes| {
            let mut writes = writes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if writes.running == 0 {
                writes.tables.clear();
            }
            writes.running += 1;
        });
        Self
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        #[cfg(php_application)]
        WRITES.with_borrow(|writes| writes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).running -= 1);
    }
}

/// The dates that a model in Rust wrote in SQLite as Eloquent writes them, for the application in PHP: in the row of this
/// model, and in the tables that the write reached besides it.
#[cfg(php_application)]
fn eloquent_dates(writing: Writing, own: Option<(&ModelInfo, &Value)>) -> Result<()> {
    drop(writing);
    let wrote = WRITES.with_borrow(|writes| std::mem::take(&mut writes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).tables));
    if driver()? != Driver::Sqlite {
        return Ok(());
    }
    let mut tables: Vec<String> = Vec::new();
    if wrote.contains(&None) {
        for model in MODELS {
            tables.push(info(model.class)?.table.to_owned());
        }
    }
    tables.extend(wrote.iter().flatten().cloned());
    tables.sort();
    tables.dedup();
    for table in tables {
        // The only row of its table that was written.
        let of_row = own.filter(|(info, _)| info.table == table && !wrote.contains(&None) && wrote.iter().flatten().filter(|one| **one == table).count() == 1);
        for column in columns(&table)?.iter().filter(|column| column.kind == Kind::Date) {
            let (mut binds, name) = (Vec::new(), quoted(&column.name)?);
            let row = of_row.map(|(info, key)| Ok::<_, Box<dyn std::error::Error>>(format!(" AND {}", condition(&table, key_name(info)?, "=", key, &mut binds)?))).transpose()?.unwrap_or_default();
            // Only the form that laravel-rust writes: a test may have another in a row of its own.
            let sql = format!("UPDATE {} AS t SET {name} = replace(substr(t.{name}, 1, 19), 'T', ' ') WHERE t.{name} LIKE '____-__-__T%+00:00'{row}", quoted(&table)?);
            execute(&sql, binds)?;
        }
    }
    Ok(())
}

#[cfg(not(php_application))]
fn eloquent_dates(_: Writing, _: Option<(&ModelInfo, &Value)>) -> Result<()> {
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
        Array(_) => text(&json_text(value)?),
        other => other.clone(),
    })
}

pub fn is_json(table: &str, column: &str) -> bool {
    column_type(table, column).is_ok_and(|known| known.kind == Kind::Json)
}

pub fn is_bool(table: &str, column: &str) -> bool {
    column_type(table, column).is_ok_and(|known| known.kind == Kind::Bool)
}

/// `$n`, as a value of the column.
fn bound(table: &str, column: &str, value: &Value, binds: &mut Vec<Value>) -> Result<String> {
    if let Some(sql) = super::language::sql_of(value)? {
        return raw_sql(table, &sql, &list![]);
    }
    let known = column_type(table, column)?;
    let value = plain(value)?;
    if driver()? != Driver::Postgres {
        binds.push(match (value, known.kind) {
            (Bool(value), _) => Int(i64::from(value)),
            (value, _) => value,
        });
        return placeholder(binds);
    }
    // PostgreSQL compares values of one type: the text of each one as the column's. Laravel binds a boolean as 1 or 0.
    binds.push(match &value {
        Null => Null,
        Bool(value) if known.kind == Kind::Bool => text(if *value { "true" } else { "false" }),
        Bool(value) => text(if *value { "1" } else { "0" }),
        value => text(&string(value)?),
    });
    Ok(format!("${}::text::{}", binds.len(), known.declared))
}

/// `$n` as a value of a column of this place. The SQL of a DB::raw() is of the query, and not of the table that has the column.
fn bound_at(own: &str, place: &Place, value: &Value, binds: &mut Vec<Value>) -> Result<String> {
    match super::language::sql_of(value)? {
        Some(sql) => raw_sql(own, &sql, &list![]),
        None => bound(&place.table, &place.column, value, binds),
    }
}

/// Where a query has a column: the name of its table in the SQL, the table, and the column with its path of JSON.
struct Place {
    alias: String,
    table: String,
    column: String,
}

thread_local! {
    /// The tables of the queries around the one that is written, the nearest last: one in a whereExists() reads them.
    static AROUND: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The table that a query means by `items.name`, or by a name alone: its own, one that it joins, or one of the query
/// around it, in the order of SQL.
fn place(table: &str, conditions: &[Value], column: &str) -> Result<Place> {
    let at = |alias: String, table: &str, column: &str| Place { alias, table: table.to_owned(), column: column.to_owned() };
    let around = || AROUND.with_borrow(|around| around.iter().rev().cloned().collect::<Vec<_>>());
    let (name, path) = column.split_once("->").map_or((column, ""), |(name, _)| (name, &column[name.len()..]));
    if let Some((of, plain)) = name.rsplit_once('.') {
        let column = format!("{plain}{path}");
        if of == called(table, conditions) {
            return Ok(at("t".into(), table, &column));
        }
        if joins(conditions)?.iter().any(|(joined, ..)| joined == of) || around().iter().any(|outer| outer == of) {
            return Ok(at(quoted(of)?, of, &column));
        }
        return Err(format!("needs PHP (the column {name} of a table that the query of {table} doesn't have)").into());
    }
    if let Some((other, _)) = joined_with(table, conditions, name)? {
        return Ok(at(quoted(&other)?, &other, column));
    }
    let around = around();
    if !around.is_empty() && !table_columns(table)?.iter().any(|known| known == name) {
        for outer in around {
            if table_columns(&outer)?.iter().any(|known| known == name) {
                return Ok(at(quoted(&outer)?, &outer, column));
            }
        }
    }
    Ok(at("t".into(), table, column))
}

fn condition(table: &str, column: &str, op: &str, value: &Value, binds: &mut Vec<Value>) -> Result<String> {
    condition_at(table, &place(table, &[], column)?, op, value, binds)
}

/// A condition of a query of the table `own` on a column of this place.
fn condition_at(own: &str, place: &Place, op: &str, value: &Value, binds: &mut Vec<Value>) -> Result<String> {
    let Place { alias, table, column } = place;
    // `data->user->id`: a value inside a JSON column, which the databases compare as text.
    if let Some((column, path)) = column.split_once("->") {
        let name = format!("{alias}.{}", quoted(column)?);
        let read = match driver()? {
            Driver::Postgres => json_sql(&name, path, true)?,
            Driver::Sqlite => format!("CAST(json_extract({}) AS TEXT)", json_sql(&name, path, false)?),
            _ => format!("json_unquote(json_extract({}))", json_sql(&name, path, false)?),
        };
        return Ok(match (op, value) {
            ("=" | "is", Null) => format!("{read} IS NULL"),
            ("!=" | "<>", Null) => format!("{read} IS NOT NULL"),
            ("=" | "!=" | "<>", value @ (Text(_) | Int(_) | Bool(_))) => {
                let sqlite = driver()? == Driver::Sqlite;
                binds.push(match value {
                    Bool(value) if sqlite => text(if *value { "1" } else { "0" }),
                    Bool(value) => text(if *value { "true" } else { "false" }),
                    value => text(&string(value)?),
                });
                format!("{read} {op} {}", placeholder(binds)?)
            }
            _ => return Err(format!("->where() with {op} {} inside a JSON column", shown(value)).into()),
        });
    }
    let mut name = format!("{alias}.{}", quoted(column)?);
    if cfg!(not(php_application)) && driver()? == Driver::Sqlite && column_type(table, column)?.kind == Kind::Date {
        name = day_and_time(&name);
    }
    let op = op.to_ascii_lowercase();
    Ok(match (op.as_str(), value) {
        ("=" | "is", Null) => format!("{name} IS NULL"),
        ("!=" | "<>", Null) => format!("{name} IS NOT NULL"),
        ("in" | "not in", query) if query.plain_entry(&text("__query")).is_some() => format!("{name} {} ({})", op.to_ascii_uppercase(), inner_sql(query, binds)?),
        ("in" | "not in", values) => {
            let mut list = Vec::new();
            for (_, item) in array_items(values.clone()) {
                list.push(bound_at(own, place, &item, binds)?);
            }
            match (list.is_empty(), op.as_str()) {
                (true, "in") => "1 = 0".to_owned(),
                (true, _) => "1 = 1".to_owned(),
                (false, _) => format!("{name} {} ({})", op.to_ascii_uppercase(), list.join(", ")),
            }
        }
        ("=" | "!=" | "<>" | "<" | "<=" | ">" | ">=", value) => format!("{name} {op} {}", bound_at(own, place, value, binds)?),
        ("ilike" | "not ilike", value) if driver()? == Driver::Postgres => {
            binds.push(text(&string(value)?));
            format!("{name}::text {} {}", op.to_ascii_uppercase(), placeholder(binds)?)
        }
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

/// A column of the query's own table in SQL, or what a path of the JSON in it has: as text, or as JSON for its functions.
fn json_place(table: &str, column: &str, as_text: bool) -> Result<String> {
    let column = column.strip_prefix(&format!("{table}.")).unwrap_or(column);
    // That of another table is of the query that has this one in its whereExists(), by the name of its table.
    let named = |column: &str| Ok::<_, Box<dyn std::error::Error>>(if column.contains('.') { quoted(column)? } else { format!("t.{}", quoted(column)?) });
    let Some((column, path)) = column.split_once("->") else { return named(column) };
    if as_text && driver()? != Driver::Postgres {
        return Err("needs PHP (a date inside JSON in a database that is not PostgreSQL)".into());
    }
    json_sql(&named(column)?, path, as_text)
}

/// A path of JSON as Laravel reads it, `week[0]->day`: each key with the places of a list after it.
fn json_keys(path: &str) -> Result<Vec<(&str, Vec<&str>)>> {
    let mut keys = Vec::new();
    for part in path.split("->") {
        let (key, places) = part.split_at(part.find('[').unwrap_or(part.len()));
        let places: Option<Vec<&str>> = match places.strip_prefix('[').map(|places| places.strip_suffix(']')) {
            None => Some(Vec::new()),
            Some(None) => None,
            Some(Some(places)) => Some(places.split("][").collect()),
        };
        // Only the first may be a place alone: Laravel's path for another is not one of JSON.
        let is_read = |places: &Vec<&str>| {
            !key.contains(['\'', '"', '\\', ']', '>']) && places.iter().all(|place| !place.is_empty() && place.bytes().all(|byte| byte.is_ascii_digit())) && (!key.is_empty() || keys.is_empty() && !places.is_empty())
        };
        let places = places.filter(is_read).ok_or_else(|| format!("needs PHP (the path {path} of JSON)"))?;
        keys.push((key, places));
    }
    Ok(keys)
}

/// What a column of JSON has at a path: in PostgreSQL its value, and in the others the arguments of their functions.
fn json_sql(name: &str, path: &str, as_text: bool) -> Result<String> {
    let keys = json_keys(path)?;
    if driver()? != Driver::Postgres {
        let path = keys.iter().map(|(key, places)| {
            let key = if key.is_empty() { String::new() } else { format!(".\"{key}\"") };
            key + &places.iter().map(|place| format!("[{place}]")).collect::<String>()
        });
        return Ok(format!("{name}, '${}'", path.collect::<String>()));
    }
    let parts: Vec<&str> = keys.into_iter().flat_map(|(key, places)| Some(key).filter(|key| !key.is_empty()).into_iter().chain(places)).collect();
    // `-> 0` is the first of a list, and `-> '0'` the key of an object.
    let read = |part: &str| if part.parse::<i64>().is_ok_and(|number| number.to_string() == part) { part.to_owned() } else { format!("'{part}'") };
    let last = parts.len() - 1;
    let sql = parts.iter().enumerate().fold(name.to_owned(), |sql, (at, part)| format!("{sql}{}{}", if as_text && at == last { "->>" } else { "->" }, read(part)));
    Ok(format!("({sql})"))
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
    let json: String = decoded_at(&row, 0)?;
    let Some(Array(mut columns)) = parse_json(json.as_bytes()) else { return Err("a row that is not an object".into()) };
    columns.sort_by_key(|(column, _)| known.iter().position(|known| text(&known.name) == *column));
    super::by_name(columns)
}

/// The rows of `table` as PHP's models hold them.
fn read(table: &str, tail: &str, binds: Vec<Value>) -> Result<Vec<Vec<(String, Value)>>> {
    read_from(table, &format!("{} AS t", quoted(table)?), tail, binds)
}

fn read_from(table: &str, from: &str, tail: &str, binds: Vec<Value>) -> Result<Vec<Vec<(String, Value)>>> {
    let sql = format!("SELECT {} FROM {from}{tail}", row_json(table)?);
    let order = columns(table)?;
    json_rows(&sql, binds)?
        .into_iter()
        .map(|row| {
            let Array(columns) = row else { return Err("a row that is not an object".into()) };
            let mut row = super::by_name(columns)?;
            // jsonb and MySQL sort the keys: the columns go in the order of the table.
            row.sort_by_key(|(column, _)| order.iter().position(|known| known.name == *column));
            Ok(row)
        })
        .collect()
}

pub fn read_key(info: &ModelInfo, key: &Value) -> Result<Option<Vec<(String, Value)>>> {
    let mut binds = Vec::new();
    let condition = condition(info.table, key_name(info)?, "=", key, &mut binds)?;
    read(info.table, &format!(" WHERE {condition}"), binds)?.into_iter().next().map(|row| super::tenancy::opened(info.class, row)).transpose()
}

/// Insert a row that has no model: a pivot, `DB::table('t')->insert()`.
fn insert_plain(table: &str, row: &[(Value, Value)]) -> Result<()> {
    insert_as("INSERT INTO", table, &[row], "").map(drop)
}

/// `insertOrIgnore()`, in the words of each database, as the grammars of Laravel have them.
fn insert_or_ignore(table: &str, rows: &[&[(Value, Value)]]) -> Result<i64> {
    let (verb, end) = match driver()? {
        Driver::Postgres => ("INSERT INTO", " ON CONFLICT DO NOTHING"),
        Driver::Sqlite => ("INSERT OR IGNORE INTO", ""),
        _ => ("INSERT IGNORE INTO", ""),
    };
    insert_as(verb, table, rows, end)
}

/// `insertUsing()`: the rows that another query finds go in, its columns in the order of these.
fn insert_using(table: &str, columns: &[(Value, Value)], from: &Value, ignores: bool) -> Result<i64> {
    let (_, source, conditions, orders, limit) = query_parts(from)?;
    #[cfg(not(php_application))]
    let source = super::connections::beside(&source).ok_or("needs PHP (->insertUsing() of a query of another connection)")?.to_owned();
    if !orders.is_empty() || limit != Null {
        return Err("needs PHP (->insertUsing() of a query with an order or a limit)".into());
    }
    let mut binds = Vec::new();
    let filter = where_sql(&source, &conditions, &mut binds)?;
    let names = columns.iter().map(|(_, column)| quoted(&string(column)?)).collect::<Result<Vec<_>>>()?;
    let sql = format!("INSERT INTO {} ({}) {}{filter}{}", quoted(table)?, names.join(", "), selection(&source, &conditions)?, if ignores { " ON CONFLICT DO NOTHING" } else { "" });
    execute(&sql, binds)
}

fn insert_as(verb: &str, table: &str, rows: &[&[(Value, Value)]], end: &str) -> Result<i64> {
    let mut binds = Vec::new();
    let sql = insert_sql(verb, table, rows, &mut binds)?;
    execute(&format!("{sql}{end}"), binds)
}

/// One statement for all the rows, as Laravel sends it: one that the database refuses leaves none of them.
fn insert_sql(verb: &str, table: &str, rows: &[&[(Value, Value)]], binds: &mut Vec<Value>) -> Result<String> {
    let columns: Vec<(&Value, String)> = rows.first().ok_or("an insert without rows")?.iter().map(|(column, _)| Ok((column, string(column)?))).collect::<Result<_>>()?;
    let mut lists = Vec::new();
    for row in rows {
        let mut marks = Vec::new();
        for (column, name) in &columns {
            let value = row.iter().find(|(known, _)| known == *column).filter(|_| row.len() == columns.len());
            let (_, value) = value.ok_or("needs PHP (an insert of rows with other columns)")?;
            marks.push(bound(table, name, value, binds)?);
        }
        lists.push(format!("({})", marks.join(", ")));
    }
    let names = columns.iter().map(|(_, name)| quoted(name)).collect::<Result<Vec<_>>>()?;
    Ok(format!("{verb} {} ({}) VALUES {}", quoted(table)?, names.join(", "), lists.join(", ")))
}

/// upsert(): the rows go in, and one that is there already by the unique columns gets the new values of the columns to
/// update, or of all of them. A model adds its key and its dates, but casts nothing.
fn upsert(table: &str, model: Option<&'static ModelInfo>, args: &[Value]) -> Result<Value> {
    let [Array(given), unique, rest @ ..] = args else { return Err("the arguments of upsert()".into()) };
    if given.is_empty() {
        return Ok(Int(0));
    }
    if !matches!(driver()?, Driver::Postgres | Driver::Sqlite) {
        return Err("needs PHP (->upsert() on this database)".into());
    }
    let many = matches!(given[0].1, Array(_));
    let mut rows: Vec<Vec<(Value, Value)>> = if many { given.iter().map(|(_, row)| array_items(row.clone())).collect() } else { vec![given.clone()] };
    let mut update = match rest.first() {
        None | Some(Null) => rows[0].iter().map(|(column, _)| (Int(0), column.clone())).collect(),
        Some(columns) => array_items(columns.clone()),
    };
    if let Some(info) = model {
        for row in &mut rows {
            let has = |row: &[(Value, Value)], wanted: &str| row.iter().any(|(column, _)| *column == text(wanted));
            if !has(row, info.key) {
                if let Some(key) = super::unique_id(info) {
                    row.push((text(info.key), text(&key)));
                }
            }
            for date in [info.created_at, info.updated_at].into_iter().flatten() {
                if !has(row, date) {
                    row.push((text(date), text(&now())));
                }
            }
        }
        if let Some(updated) = info.updated_at.map(text) {
            if !update.iter().any(|(key, column)| *key == updated || matches!(key, Int(_)) && *column == updated) {
                update.push((Int(0), updated));
            }
        }
    }
    let rows: Vec<&[(Value, Value)]> = rows.iter().map(Vec::as_slice).collect();
    if update.is_empty() {
        insert_as("INSERT INTO", table, &rows, "")?;
        return Ok(Int(1));
    }
    let unique: Vec<Value> = if let Array(columns) = unique { columns.iter().map(|(_, column)| column.clone()).collect() } else { vec![unique.clone()] };
    let conflict = unique.iter().map(|column| quoted(&string(column)?)).collect::<Result<Vec<_>>>()?.join(", ");
    let mut binds = Vec::new();
    let head = insert_sql("INSERT INTO", table, &rows, &mut binds)?;
    let mut sets = Vec::new();
    for (key, value) in &update {
        sets.push(if let Int(_) = key {
            let column = quoted(&string(value)?)?;
            format!("{column} = excluded.{column}")
        } else {
            let column = string(key)?;
            format!("{} = {}", quoted(&column)?, bound(table, &column, value, &mut binds)?)
        });
    }
    Ok(Int(execute(&format!("{head} ON CONFLICT ({conflict}) DO UPDATE SET {}", sets.join(", ")), binds)?))
}

/// Runs this in a transaction of the database of the case, which a failure undoes.
#[cfg(not(php_application))]
pub fn atomically<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    atomically_in(|work| wait(laravel::db::transaction(async |_| work())), work)
}

/// The same in a transaction that the application has a function for, which may undo more than rows: the `DB::within` of
/// the helpers.
#[cfg(not(php_application))]
pub fn atomically_in<T>(transaction: impl FnOnce(&mut dyn FnMut() -> laravel::Result<()>) -> laravel::Result<()>, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let (mut failed, mut given, mut work) = (None, None, Some(work));
    let done = transaction(&mut || {
        let work = work.take().ok_or_else(|| laravel::Error::msg("the work of a transaction runs once"))?;
        given = Some(catching(work).map_err(|error| {
            failed = Some(error);
            laravel::Error::msg("the work of the transaction failed")
        })?);
        Ok(())
    });
    let done = done.and_then(|()| given.ok_or_else(|| laravel::Error::msg("the transaction did nothing")));
    match failed {
        Some(error) => Err(error),
        None => done.map_err(database_error),
    }
}

/// The connection of the application in PHP has the transaction here, and undoes nothing by itself.
#[cfg(php_application)]
pub fn atomically<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    work()
}

pub fn execute(sql: &str, binds: Vec<Value>) -> Result<i64> {
    let done = wait(query(sql, binds)?.statement()).map_err(database_error)?;
    Ok(done.rows_affected() as i64)
}

/// The first row of a table with these columns.
pub fn one_row(table: &str, wanted: &[(Value, Value)]) -> Result<Option<Vec<(String, Value)>>> {
    let mut binds = Vec::new();
    let conditions = wanted.iter().map(|(column, value)| condition(table, &string(column)?, "=", value, &mut binds)).collect::<Result<Vec<_>>>()?;
    Ok(read(table, &format!(" WHERE {}", conditions.join(" AND ")), binds)?.into_iter().next())
}

/// Writes a row of a table by the columns that tell it apart: `updateOrInsert()`, with what only a new one gets.
pub fn put_row(table: &str, of: &[(Value, Value)], values: &[(Value, Value)], new: &[(Value, Value)]) -> Result<()> {
    if count_rows(table, of)? > 0 {
        let conditions = of.iter().map(|(column, value)| list![column.clone(), "=", value.clone()]).collect::<Vec<_>>();
        return update_rows(table, values, &conditions).map(drop);
    }
    insert_plain(table, &of.iter().chain(values).chain(new).cloned().collect::<Vec<_>>())
}

/// A statement that gives nothing back.
pub fn statement(sql: &str) -> Result<()> {
    execute(sql, Vec::new()).map(drop)
}

fn number(sql: &str, binds: Vec<Value>) -> Result<i64> {
    decoded_at(&select(sql, binds)?.into_iter().next().ok_or("expected a count")?, 0)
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
    // A tenant may have its own.
    if let Some(zone) = super::tenancy::zone() {
        return zone;
    }
    static ZONE: std::sync::OnceLock<laravel::time::tz::TimeZone> = std::sync::OnceLock::new();
    ZONE.get_or_init(|| laravel::time::tz::TimeZone::get(crate::app_facts::TIMEZONE).unwrap_or_else(|_| panic!("the timezone {} of the application", crate::app_facts::TIMEZONE))).clone()
}

/// The rows of a table by their class and name, found once in a run: a project may have thousands.
type Named = std::sync::LazyLock<HashMap<(&'static str, &'static str), &'static str>>;

static CASTS: Named = Named::new(|| by_name(crate::app_facts::CASTS));
static MODEL_METHODS: Named = Named::new(|| by_name(crate::factories::MODEL_METHODS));
static FACTORY_METHODS: Named = Named::new(|| by_name(crate::factories::FACTORY_METHODS));
static TEST_METHODS: Named = Named::new(|| by_name(crate::factories::TEST_METHODS));

/// The first row stays when two have the same class and name.
fn by_name(table: &'static [(&'static str, &'static str, &'static str)]) -> HashMap<(&'static str, &'static str), &'static str> {
    table.iter().rev().map(|(class, name, value)| ((*class, *name), *value)).collect()
}

/// The cast of a column. The timestamps are dates unless the model says something else of them.
fn cast_of(info: &ModelInfo, column: &str) -> Option<&'static str> {
    CASTS.get(&(info.class, column)).copied().or_else(|| is_timestamp(info, column).then_some("datetime"))
}

fn is_timestamp(info: &ModelInfo, column: &str) -> bool {
    [info.created_at, info.updated_at].contains(&Some(column))
}

/// A cast that a class of PHP does, whose helper or evaluated class has to give what the column stores.
fn is_of_class(info: &ModelInfo, column: &str) -> bool {
    cast_of(info, column).is_some_and(|cast| cast.contains('\\') && !cast.starts_with("enum:"))
}

/// The timestamps that the write of a model adds, when a cast of the project's own says how they are stored: Eloquent
/// sets them as any other column. The others are left to the model.
fn with_own_timestamps(info: &ModelInfo, row: &[(String, Value)], creates: bool) -> Result<Vec<(String, Value)>> {
    let mut row = row.to_vec();
    for column in info.created_at.filter(|_| creates).into_iter().chain(info.updated_at) {
        if is_of_class(info, column) && !row.iter().any(|(name, _)| name == column) {
            let stamp = super::cast_set(info, column, text(&now()), &row)?;
            row.push((column.to_owned(), stamp));
        }
    }
    Ok(row)
}

const DATES: [&str; 6] = ["date", "datetime", "immutable_date", "immutable_datetime", "custom_datetime", "timestamp"];

/// The cast of a column that holds dates and that no accessor answers for.
pub fn date_cast(info: &ModelInfo, column: &str) -> Option<&'static str> {
    if crate::app_facts::ACCESSORS.contains(&(info.class, column)) {
        return None;
    }
    let cast = cast_of(info, column)?;
    DATES[..5].contains(&cast.split(':').next()?).then_some(cast)
}

/// `fromDateTime()`: a moment in the format that the model stores its dates in.
pub fn stored_time(info: &ModelInfo, time: laravel::time::Timestamp) -> Result<String> {
    match crate::app_facts::DATE_FORMATS.iter().find(|(class, _)| *class == info.class) {
        Some((_, format)) => Ok(clock(time).strftime(&strftime_of(format)?).to_string()),
        None => Ok(format_time(time)),
    }
}

fn has_mutator(info: &ModelInfo, column: &str) -> bool {
    MODEL_METHODS.contains_key(&(info.class, format!("set:{column}").as_str()))
}

thread_local! {
    /// The columns that got an object since the last mutator began.
    static OBJECTS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Notes that a column gets a value, which Eloquent keeps beside the columns when it is the object of a cast.
pub fn gets(column: &str, value: &Value) {
    if plain_object(value).is_some() {
        OBJECTS.with_borrow_mut(|objects| objects.push(column.to_owned()));
    }
}

/// What a mutator of the application's model leaves in the columns that it writes, for a value given to one: PHP runs it
/// in place of the cast. `None` for a column without one.
pub fn mutated(info: &ModelInfo, of: Option<&Value>, column: &str, value: &Value, row: &[(String, Value)]) -> Result<Option<Vec<(String, Value)>>> {
    // The models of the application answer there, in PHP or in Rust.
    if cfg!(any(rust_events, php_application)) {
        return Ok(None);
    }
    let Some(source) = MODEL_METHODS.get(&(info.class, format!("set:{column}").as_str())).copied() else { return Ok(None) };
    if source.is_empty() {
        return Err(format!("needs PHP (->{column} = of {}: a mutator that has no Rust form)", short(info.class)).into());
    }
    let model = match of {
        // With what the columns before this one left, which the function may read.
        Some(model) => {
            if let Some(mut now) = super::model(model) {
                now.attributes = row.to_vec();
                super::replace(model, now);
            }
            model.clone()
        }
        None => remember(Model { class: info.class.to_owned(), attributes: row.to_vec(), exists: false, original: Vec::new() }),
    };
    let attributes = Array(row.iter().map(|(column, value)| (text(column), value.clone())).collect());
    OBJECTS.with_borrow_mut(Vec::clear);
    super::IS_WEAK.set(true);
    let left = run_source(info.class, column, source, vec![model.clone(), value.clone(), attributes]);
    super::IS_WEAK.set(false);
    let left = match left? {
        Array(left) => left,
        value => vec![(text(column), value)],
    };
    // What a method that the function calls wrote with `$this->column = `. Eloquent then puts back the columns of before
    // it, and only the object of a cast with a class of its own is kept beside them.
    let mut changed: Vec<(String, Value)> = super::model(&model).map(|now| now.attributes).unwrap_or_default();
    changed.retain(|written| !row.contains(written));
    if let Some((lost, _)) = changed.iter().find(|(written, _)| !is_of_class(info, written) || !OBJECTS.with_borrow(|objects| objects.contains(written))) {
        return Err(format!("needs PHP (->{column} = of {}, whose mutator writes {lost})", short(info.class)).into());
    }
    for (name, value) in left {
        let name = string(&name)?;
        if row.iter().any(|(known, before)| *known == name && *before == value) && !changed.iter().any(|(written, _)| *written == name) {
            continue;
        }
        let value = match super::language::date_of(&value) {
            Some(date) => text(&stored_time(info, parse_time(&string(&date)?)?)?),
            None => plain_model(value)?,
        };
        changed.push((name, value));
    }
    Ok(Some(changed))
}

/// What the column stores for a value that a test sets: `Model::setAttribute()`.
pub fn cast_set(info: &ModelInfo, column: &str, value: Value, row: &[(String, Value)]) -> Result<Value> {
    #[cfg(php_application)]
    if let Some((_, _, why)) = crate::app_facts::MUTATORS.iter().find(|(class, name, _)| *class == info.class && *name == column) {
        return Err(format!("needs PHP (the mutator of {}->{column} has no Rust form: {why})", short(info.class)).into());
    }
    if let Some(mut columns) = mutated(info, None, column, &value, row)? {
        return match columns.as_mut_slice() {
            [] => Ok(row.iter().find(|(name, _)| name == column).map_or(Null, |(_, before)| before.clone())),
            [(name, stored)] if name == column => Ok(std::mem::replace(stored, Null)),
            _ => Err(format!("needs PHP (->{column} = of {}, whose mutator writes other columns)", short(info.class)).into()),
        };
    }
    let value = plain_model(value)?;
    let Some(cast) = cast_of(info, column) else {
        return if matches!(value, Array(_)) && !super::tenancy::is_virtual(info.class, column) { plain(&value) } else { Ok(value) };
    };
    if value == Null {
        return Ok(Null);
    }
    if super::language::sql_of(&value)?.is_some() {
        return Err(format!("needs PHP (DB::raw() for {column}, which has a cast)").into());
    }
    let kind = cast.split(':').next().unwrap_or(cast);
    Ok(match kind.to_ascii_lowercase().as_str() {
        "encrypted" if cast == "encrypted" => text(&encrypt_string(&string(&value)?)?),
        "encrypted" => text(&encrypt_string(&json_text(&value)?)?),
        "array" | "json" | "object" | "collection" => text(&json_text(&value)?),
        "hashed" => {
            let plain = string(&value)?;
            if plain.starts_with("$2y$") || plain.starts_with("$argon2") { value } else { text(&hashed(&plain)?) }
        }
        kind if DATES.contains(&kind) => match &value {
            Int(seconds) => text(&stored_time(info, laravel::time::Timestamp::from_second(*seconds)?)?),
            // Eloquent leaves the text of a cast with a format of its own, such as `datetime:Y-m-d H:i:s.v`, as it is.
            Text(_) if cast.contains(':') && !is_timestamp(info, column) => value,
            // fromDateTime(): a day alone starts at midnight, and one of another timezone is written as its clocks tell it.
            Text(written) if super::rust_backend::told_with_offset(written) => text(&string(&value)?[..19]),
            Text(_) => text(&stored_time(info, parse_time(&string(&value)?)?)?),
            date if super::language::date_of(date).is_some() => return cast_set(info, column, super::language::date_of(date).unwrap_or(Null), row),
            other => return Err(format!("{} in the date {column}", shown(other)).into()),
        },
        // Eloquent makes the case of the value, and PHP throws when the enum has none.
        "enum" => {
            let cases = |wanted: fn(&Value) -> bool| crate::factories::ENUMS.iter().any(|(owner, _, case)| *owner == &cast[5..] && parse_json(case.as_bytes()).is_some_and(|case| wanted(&case)));
            // The files of the framework let a number pass for its text, and a text for its number.
            let value = match &value {
                Text(digits) if cases(|case| matches!(case, Int(_))) => std::str::from_utf8(digits).ok().and_then(|digits| digits.parse().ok()).map_or(value, Int),
                Int(number) if cases(|case| matches!(case, Text(_))) => text(&number.to_string()),
                _ => value,
            };
            own_static(&cast[5..], "from", &[value.clone()])?.unwrap_or(value)
        }
        "int" | "integer" | "bool" | "boolean" | "float" | "double" | "real" | "decimal" | "string" => value,
        _ => return super::cast_set(info, column, value, row),
    })
}

/// What `new Collection($value)` has, when each of its items is a case of the enum: a case is its value here.
pub fn cases_in(class: &str, value: Value) -> Result<Value> {
    let items = if let Array(items) = value { items } else { vec![(Int(0), value)] };
    for (_, item) in &items {
        if own_static(class, "from", std::slice::from_ref(item))?.is_none() {
            return Err(format!("needs PHP (the cases of {class}, which have no value)").into());
        }
    }
    Ok(Array(items))
}

/// Notes what a value that a cast gave is in PHP: a date, or a case of its enum.
pub fn read_as(info: &ModelInfo, column: &str, value: &Value) {
    objects::read(cast_of(info, column), value);
}

fn plain_model(value: Value) -> Result<Value> {
    Ok(if model(&value).is_some() { key(&value)? } else { value })
}

fn hashed(plain: &str) -> Result<String> {
    // Each hash costs a while: the same text has the same one in the whole run, as a factory's `static::$password`.
    static KNOWN: Known<String> = Known::new(Default::default);
    if let Some(hash) = locked(&KNOWN).get(plain) {
        return Ok(hash.clone());
    }
    let hash = wait(laravel::hash::make(plain)).map_err(|error| error.to_string())?.into_string();
    locked(&KNOWN).insert(plain.to_owned(), hash.clone());
    Ok(hash)
}

/// What `$model->column` reads of what the column stores: `Model::getAttribute()`.
pub fn cast_get(info: &ModelInfo, column: &str, value: Value, row: &[(String, Value)]) -> Result<Value> {
    let Some(cast) = cast_of(info, column) else { return Ok(value) };
    if value == Null && super::reads_null(cast) {
        return super::cast_get(info, column, value, row);
    }
    if value == Null {
        return Ok(super::laravel_data::read(cast, &value)?.unwrap_or(Null));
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
        "int" | "integer" => match &value {
            Text(digits) => std::str::from_utf8(digits).ok().and_then(|digits| digits.parse().ok()).map_or_else(|| int_of(&value).map(Int), |number| Ok(Int(number)))?,
            value => Int(int_of(value)?),
        },
        "float" | "double" | "real" => Float(string(&value)?.trim().parse()?),
        "decimal" => {
            let digits: usize = cast.split(':').nth(1).and_then(|digits| digits.parse().ok()).ok_or("a decimal cast without digits")?;
            text(&decimal(&string(&value)?, digits).ok_or_else(|| format!("needs PHP (the decimal {} of {column})", shown(&value)))?)
        }
        "timestamp" => Int(parse_time(&string(&value)?)?.as_second()),
        "date" | "immutable_date" => text(&format!("{} 00:00:00", &format_time(parse_time(&string(&value)?)?)[..10])),
        kind if DATES.contains(&kind) => text(&format_time(parse_time(&string(&value)?)?)),
        _ => return super::cast_get(info, column, value, row),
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
pub fn equivalent(info: &ModelInfo, column: &str, before: &Value, value: &Value, row: &[(String, Value)]) -> bool {
    if before == value {
        return true;
    }
    if *before == Null || *value == Null {
        return false;
    }
    let read = |value: &Value| cast_get(info, column, value.clone(), row);
    let read = |value: &Value| read(value).map(|read| super::laravel_data::to_array(&read).unwrap_or(read));
    match (read(before), read(value)) {
        (Ok(a), Ok(b)) if a == b => true,
        (Ok(a), Ok(b)) => a.numeric() && b.numeric() && string(&a).ok().is_some_and(|a| string(&b).ok().as_deref() == Some(a.as_str())),
        _ => false,
    }
}

// --- Rows ------------------------------------------------------------------------

/// A model as its row is in the database.
fn kept(class: &str, attributes: Vec<(String, Value)>) -> Model {
    Model { class: class.to_owned(), original: attributes.clone(), attributes, exists: true }
}

/// The model of a key that was just written or read.
fn fresh_model(info: &ModelInfo, key: &Value) -> Result<Value> {
    let attributes = read_key(info, key)?.ok_or_else(|| format!("the row {} of {} is not there after its insert", shown(key), info.table))?;
    Ok(remember(kept(info.class, attributes)))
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
        let value = if value.plain_entry(&text("__factory")).is_some() { key(&recycled_or_made(&value)?)? } else { value };
        let before = row.iter().find(|(name, _)| *name == column).map(|(_, value)| value);
        if let Some(translated) = super::packages::translated(info, &column, before, &value)? {
            match row.iter_mut().find(|(name, _)| *name == column) {
                Some(entry) => entry.1 = translated,
                None => row.push((column, translated)),
            }
            continue;
        }
        #[cfg(rust_events)]
        if crate::app_facts::SETTERS.contains(&(info.class, column.as_str())) || cast_of(info, &column).is_some_and(|cast| cast.contains('\\') && !cast.starts_with("enum:")) {
            for (column, value) in crate::data::stored(info.class, &column, value)? {
                super::language::set_entry(&mut row, column, value);
            }
            continue;
        }
        if let Some(columns) = mutated(info, None, &column, &value, &row)? {
            columns.into_iter().for_each(|(column, value)| super::language::set_entry(&mut row, column, value));
            continue;
        }
        let value = cast_set(info, &column, value, &row)?;
        super::language::set_entry(&mut row, column, value);
    }
    Ok(row)
}

/// The same of what a state gives, but for what waits for the whole row: a function of the others, and a factory, which
/// makes no row when a later state takes its place. The models of PHP in Rust take none of those.
fn stored_or_waiting(info: &ModelInfo, given: Vec<(String, Value)>) -> Result<Vec<(String, Value)>> {
    let (waiting, given): (Vec<_>, Vec<_>) = given.into_iter().partition(|(_, value)| !cfg!(php_application) && super::is_waiting(value));
    let mut row = stored(info, given.into_iter().map(|(column, value)| (text(&column), value)).collect())?;
    row.extend(waiting);
    Ok(row)
}

/// The columns of a state whose values waited, with the row of each factory made.
fn settled(info: &ModelInfo, layer: Layer) -> Result<Layer> {
    let Layer::Columns(row, given) = layer else { return Ok(layer) };
    if !row.iter().any(|(_, value)| super::is_waiting(value)) {
        return Ok(Layer::Columns(row, given));
    }
    let (waiting, mut row): (Vec<_>, Vec<_>) = row.into_iter().partition(|(_, value)| super::is_waiting(value));
    row.extend(stored(info, waiting.into_iter().map(|(column, value)| (text(&column), value)).collect())?);
    Ok(Layer::Columns(row, given))
}

thread_local! {
    static UNGUARDED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs this as `db:seed` runs its seeders: a mass assignment takes every column.
pub fn unguarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            UNGUARDED.set(self.0);
        }
    }
    let _back = Back(UNGUARDED.replace(true));
    work()
}

/// What a mass assignment leaves of these columns: Eloquent drops, without a word, those that the model doesn't take.
pub fn assignable(info: &ModelInfo, given: Vec<(Value, Value)>) -> Result<Vec<(Value, Value)>> {
    if UNGUARDED.get() {
        return Ok(given);
    }
    let Some((_, listed, guarded, strict)) = crate::app_facts::ASSIGNABLE.iter().find(|(class, ..)| *class == info.class) else { return Ok(given) };
    let mut taken = Vec::new();
    for (column, value) in given {
        let name = string(&column)?;
        let whole = name.split("->").next().unwrap_or(&name);
        let takes = if listed.is_empty() {
            if *guarded == ["*"] {
                return Err(format!("needs PHP (a mass assignment of {}, which guards everything)", short(info.class)).into());
            }
            let is_changed = crate::app_facts::SETTERS.contains(&(info.class, whole)) || crate::app_facts::MUTATORS.iter().any(|(class, column, _)| *class == info.class && *column == whole) || has_mutator(info, whole);
            !guarded.contains(&name.as_str()) && (is_changed || table_columns(info.table)?.iter().any(|known| known == whole))
        } else {
            listed.contains(&name.as_str())
        };
        if takes {
            taken.push((column, value));
        } else if *strict {
            return Err(format!("needs PHP (->{name} of {} can't be assigned)", short(info.class)).into());
        }
    }
    Ok(taken)
}

pub fn insert_model(class: &str, factory: bool, states: Vec<Layer>, mut attributes: Vec<(Value, Value)>) -> Result<Value> {
    let info = info(class)?;
    with_its_key(info, |key| {
        // The model of the application in Rust makes a version 7, which sorts before those that PHP makes for these.
        let key = key.or_else(|| super::unique_id(info).filter(|_| matches!(info.key_type, "ordered uuid" | "uuid4")).map(|key| text(&key)));
        if let Some(key) = key.filter(|_| !attributes.iter().any(|(column, _)| *column == text(info.key))) {
            attributes.push((text(info.key), key));
        }
        insert_new(info, class, factory, states, attributes)
    })
}

/// Makes a row, which gets the key that it had when the case ran before, if it did.
fn with_its_key(info: &ModelInfo, make: impl FnOnce(Option<Value>) -> Result<Value>) -> Result<Value> {
    let place = KEYS.with_borrow_mut(|keys| {
        keys.made += 1;
        keys.made - 1
    });
    let known = KEYS.with_borrow(|keys| keys.of_before.get(place).filter(|_| keys.again).cloned());
    let made = make(known.filter(|(of, _)| of == info.class).map(|(_, key)| key))?;
    if !info.key.is_empty() {
        let key = model(&made).and_then(|model| model.attributes.into_iter().find(|(column, _)| column == info.key)).map_or(Null, |(_, key)| key);
        KEYS.with_borrow_mut(|keys| keys.of_now.push((place, info.class.to_owned(), key)));
    }
    Ok(made)
}

/// The rows that the case made, in their order. One that starts again to give the application a setting with the key
/// of a row gives the row the same key: no other case has it, the database gave it to this one.
#[derive(Default)]
struct Keys {
    again: bool,
    made: usize,
    of_before: Vec<(String, Value)>,
    of_now: Vec<(usize, String, Value)>,
}

thread_local! {
    static KEYS: std::cell::RefCell<Keys> = std::cell::RefCell::new(Keys::default());
}

/// At the start of a run of the case: whether its rows are to have the keys of the run before it.
pub fn same_keys(again: bool) {
    KEYS.with_borrow_mut(|keys| {
        let mut now = std::mem::take(&mut keys.of_now);
        now.sort_by_key(|(place, ..)| *place);
        // A row whose write failed has no key, and stays in its place.
        let mut of_before = vec![(String::new(), Null); now.last().map_or(0, |(place, ..)| place + 1)];
        for (place, class, key) in now {
            of_before[place] = (class, key);
        }
        *keys = Keys { again, of_before, ..Keys::default() };
    });
}

fn insert_new(info: &ModelInfo, class: &str, factory: bool, states: Vec<Layer>, attributes: Vec<(Value, Value)>) -> Result<Value> {
    super::tenancy::fills(info.class, &attributes)?;
    // The columns that go in one of JSON are together once the row is whole.
    if super::tenancy::has_virtual(info.class) {
        let (row, _) = new_row(class, factory.then_some(states), attributes)?;
        let made = super::unsaved(info, row)?;
        save_as_its_own(&made, !quiet())?;
        super::tenancy::created(&made)?;
        return Ok(made);
    }
    if has_own(info, "save") {
        let (mut row, mut before) = new_row(class, factory.then_some(states), attributes)?;
        events::cast(info, &mut row, &mut before)?;
        let made = remember(Model { class: info.class.to_owned(), attributes: row, exists: false, original: Vec::new() });
        save_as_its_own(&made, !quiet())?;
        return Ok(made);
    }
    if quiet() {
        let (row, before) = new_row(class, factory.then_some(states), attributes)?;
        return insert_row(info, row, &before, false, None);
    }
    let here = made_here()?;
    // The listeners of the test go around the write, wherever it is made, and those of PHP that the model leaves.
    let listens = is_listened(info, CREATES, true);
    let (model, events) = match typed(info.class) {
        Ok(model) => match heard(info, model, model.gap, CREATES)? {
            Some(events) => (model, events),
            None => return make_row(class, factory.then_some(states), attributes),
        },
        Err(error) if !here => return Err(error),
        _ => return make_row(class, factory.then_some(states), attributes),
    };
    // The application in Rust has factories of its own, whose rows may be others: the test gets those of PHP's, and
    // the model of the application writes them.
    #[cfg(not(php_application))]
    if factory {
        match new_row(class, Some(states.clone()), attributes.clone()) {
            Ok((mut row, mut before)) => {
                events::cast(info, &mut row, &mut before)?;
                if listens {
                    if let Some(stopped) = told_before(info, &mut row, &["saving", "creating"])? {
                        return Ok(stopped);
                    }
                }
                return match create_with_defaults(info, model, Vec::new(), false, &row) {
                    Err(error) if here && leaves_to_php(&error) => events::told(&told(info, true), || insert_row(info, row.clone(), &row, true, None)),
                    made => {
                        let made = fresh_model(info, &made?)?;
                        told_after(info, &made, None, &["created", "saved"])?;
                        Ok(made)
                    }
                };
            }
            Err(error) if is_refusal(&error.to_string()) || error.to_string().contains("no Rust form") => {}
            Err(error) => return Err(error),
        }
    }
    // The model of the application takes only what its columns have.
    let states = states.into_iter().map(|layer| settled(info, layer)).collect::<Result<Vec<_>>>()?;
    let mut row = stored(info, attributes.clone())?;
    if listens {
        if let Some(stopped) = told_before(info, &mut row, &["saving", "creating"])? {
            return Ok(stopped);
        }
    }
    let writing = Writing::begin();
    let made = create_with_defaults(info, model, states.clone(), factory, &row);
    let key = match made {
        // What the listeners of the test changed is in the row.
        Err(error) if here && leaves_to_php(&error) && listens && !factory => return events::told(&told(info, true), || insert_row(info, row.clone(), &row, true, None)),
        Err(error) if here && leaves_to_php(&error) => return events::told(&if listens { told(info, true) } else { Vec::new() }, || make_row(class, factory.then_some(states), attributes)),
        made => made?,
    };
    eloquent_dates(writing, Some((info, &key)))?;
    let made = fresh_model(info, &key)?;
    for event in events {
        after_event(info, event, &made)?;
    }
    told_after(info, &made, None, &["created", "saved"])?;
    Ok(made)
}

/// The key of a row for PHP from the one that the model in Rust has of it, or the other way around.
fn other_key(info: &ModelInfo, model: &TypedModel, key: &Value, of_php: bool) -> Result<Value> {
    let own = (model.key)();
    if own == info.key {
        return Ok(key.clone());
    }
    let (has, wants) = if of_php { (info.key, own) } else { (own, info.key) };
    let mut binds = Vec::new();
    let filter = where_sql(info.table, &[list![has, "=", key.clone()]], &mut binds)?;
    let found = json_rows(&format!("SELECT to_json(t.{})::text FROM {} AS t{filter}", quoted(wants)?, quoted(info.table)?), binds)?;
    found.into_iter().next().ok_or_else(|| format!("the row {} of {} is not there", shown(key), info.table).into())
}

/// The model of the application asks for each column that can't be null. Eloquent has the value of PHP's `$attributes` for
/// those that nobody gave, and leaves out the others, where the database puts their default, or null.
fn create_with_defaults(info: &ModelInfo, model: &TypedModel, states: Vec<Layer>, factory: bool, row: &[(String, Value)]) -> Result<Value> {
    let row = &with_own_timestamps(info, row, true)?;
    let create = |row: &[(String, Value)]| (model.create)(states.clone(), factory, row).and_then(|key| other_key(info, model, &key, false));
    let made = create(row);
    let Err(error) = &made else { return made };
    let message = error.to_string();
    let Some((_, lacked)) = message.split_once("can't create a").and_then(|(_, rest)| rest.split_once(" without ")) else { return made };
    let mut row = row.to_vec();
    let before = row.len();
    for column in lacked.split('`').skip(1).step_by(2) {
        if row.iter().any(|(name, _)| name == column) {
            continue;
        }
        let of_model = info.defaults.iter().find(|(name, _)| *name == column);
        let value = match of_model {
            Some((_, json)) => Some(parse_json(json.as_bytes()).ok_or("the default of a column")?),
            None => database_default(info.table, column)?,
        };
        if let Some(value) = value {
            row.push((column.to_owned(), value));
        }
    }
    if row.len() == before { made } else { create(&row) }
}

fn database_default(table: &str, column: &str) -> Result<Option<Value>> {
    if !matches!(driver()?, Driver::Postgres) {
        return Ok(None);
    }
    let sql = "SELECT to_json(pg_get_expr(d.adbin, d.adrelid))::text FROM pg_attrdef d JOIN pg_attribute a ON a.attrelid = d.adrelid AND a.attnum = d.adnum \
        WHERE d.adrelid = to_regclass($1) AND a.attname = $2";
    let Some(default) = query_json(sql, vec![table.to_owned(), column.to_owned()])?.into_iter().next() else {
        // Without one, a column that takes null gets it.
        let nullable = "SELECT to_json(NOT attnotnull)::text FROM pg_attribute WHERE attrelid = to_regclass($1) AND attname = $2";
        let takes_null = query_json(nullable, vec![table.to_owned(), column.to_owned()])?.contains(&Bool(true));
        return Ok(takes_null.then_some(Null));
    };
    // What the schema of the application says, not a text of the test.
    Ok(query_json(&format!("SELECT to_json({})::text", string(&default)?), Vec::new())?.into_iter().next())
}

/// The listeners of the test before a write of the application's own model: the unsaved model when one stops it.
fn told_before(info: &ModelInfo, row: &mut Vec<(String, Value)>, events: &[&'static str]) -> Result<Option<Value>> {
    let value = remember(Model { class: info.class.to_owned(), attributes: row.clone(), exists: false, original: Vec::new() });
    for event in events {
        if *event == "creating" {
            let mut found = model(&value).ok_or("expected a model")?;
            identify(info, &mut found.attributes);
            replace(&value, found);
        }
        if !events::fire(info, event, &value, is_left(info, event, true))? {
            return Ok(Some(value));
        }
    }
    *row = model(&value).ok_or("expected a model")?.attributes;
    Ok(None)
}

/// What the model keeps of that write, and the listeners of the test after it.
fn told_after(info: &ModelInfo, value: &Value, before: Option<&Model>, events: &[&'static str]) -> Result<()> {
    let new = Model { class: String::new(), attributes: Vec::new(), exists: false, original: Vec::new() };
    let before = before.unwrap_or(&new);
    if let Some(mut written) = model(value).filter(|_| before.exists) {
        let is_written = |column: &str| before.attributes.iter().find(|(name, _)| name == column) != before.original.iter().find(|(name, _)| name == column);
        events::keep_place(before, &mut written.attributes, is_written);
        events::keep_place(before, &mut written.original, is_written);
        replace(value, written);
    }
    events::changed(value, before);
    if !is_listened(info, events, !before.exists) {
        return Ok(());
    }
    // Until save() ends, what it wrote is dirty.
    let written = model(value).ok_or("expected a model")?;
    replace(value, Model { original: before.original.clone(), ..written });
    for event in events {
        events::fire(info, event, value, is_left(info, event, !before.exists))?;
    }
    events::synced(value);
    Ok(())
}

/// `$model->save()`: what changed goes through the model, whose hooks are the observers.
pub fn save(value: &Value, events: bool) -> Result<bool> {
    super::tenancy::while_closed(value, || save_row(value, events))
}

fn save_row(value: &Value, events: bool) -> Result<bool> {
    let mut found = model(value).ok_or("expected a model")?;
    let info = info(&found.class)?;
    let here = made_here()?;
    if here && (quiet() || !events && !found.exists) {
        return write_row(value, false);
    }
    if here && !events::stamps(Some(value)) {
        return write_row(value, events);
    }
    let (typed, after) = match typed(info.class) {
        Ok(typed) => match heard(info, typed, if found.exists { None } else { typed.gap }, if found.exists { UPDATES } else { CREATES })? {
            Some(after) => (typed, after),
            None => return write_row(value, events),
        },
        Err(error) if !here => return Err(error),
        _ => return write_row(value, events),
    };
    let creates = !found.exists;
    if events && is_listened(info, if creates { CREATES } else { UPDATES }, creates) {
        let goes_on = |event: &'static str| events::fire(info, event, value, is_left(info, event, creates));
        if !goes_on("saving")? {
            return Ok(false);
        }
        found = model(value).ok_or("expected a model")?;
        if creates {
            identify(info, &mut found.attributes);
            replace(value, found.clone());
        }
        if (creates || !dirty(&found)?.is_empty()) && !goes_on(if creates { "creating" } else { "updating" })? {
            return Ok(false);
        }
        found = model(value).ok_or("expected a model")?;
    }
    let before = found.clone();
    if !found.exists {
        if !events {
            return Err("needs PHP (->saveQuietly() of a new model)".into());
        }
        let writing = Writing::begin();
        let key = match create_with_defaults(info, typed, Vec::new(), false, &found.attributes) {
            Err(error) if here && leaves_to_php(&error) => return events::told(&told(info, true), || write_row(value, events)),
            made => made?,
        };
        eloquent_dates(writing, Some((info, &key)))?;
        let attributes = read_key(info, &key)?.ok_or("the row that was saved is not there")?;
        replace(value, kept(&found.class, attributes));
        for event in after {
            after_event(info, event, value)?;
        }
        told_after(info, value, Some(&before), &["created", "saved"])?;
        return Ok(true);
    }
    let mut changed = dirty(&found)?;
    if changed.is_empty() {
        if events {
            events::fire(info, "saved", value, is_left(info, "saved", false))?;
        }
        return Ok(true);
    }
    let key = row_key(value)?;
    if events {
        let writing = Writing::begin();
        match (typed.update)(&other_key(info, typed, &key, true)?, &with_own_timestamps(info, &changed, false)?) {
            Err(error) if here && leaves_to_php(&error) => return events::told(&told(info, false), || write_row(value, events)),
            done => done?,
        }
        eloquent_dates(writing, Some((info, &key)).filter(|_| !changed.iter().any(|(name, _)| name == info.key)))?;
    } else {
        // Without its events nothing of the model runs: the columns, and updated_at.
        if let Some(updated) = info.updated_at.filter(|updated| !changed.iter().any(|(name, _)| name == updated)) {
            let stamp = super::cast_set(info, updated, text(&now()), &found.attributes)?;
            changed.push((updated.to_owned(), stamp));
        }
        let changes: Vec<(Value, Value)> = changed.iter().map(|(column, value)| (text(column), value.clone())).collect();
        update_rows(info.table, &changes, &[list![key_name(info)?, "=", key.clone()]])?;
    }
    let was = key.clone();
    let key = changed.iter().find(|(name, _)| name == info.key).map_or(key, |(_, key)| key.clone());
    let attributes = read_key(info, &key)?.ok_or("the row that was saved is not there")?;
    // They may write the row again, which the model doesn't see.
    super::steps::tell_update(info.table, (key_name(info)?, &was), &changed, info.updated_at)?;
    replace(value, kept(&found.class, attributes));
    for event in after.iter().filter(|_| events) {
        after_event(info, event, value)?;
    }
    told_after(info, value, Some(&before), if events { &["updated", "saved"] } else { &[] })?;
    Ok(true)
}

/// Laravel's exception of a model without its row, which a test may expect or catch.
fn no_model(class: &str, ids: Vec<Value>) -> Box<dyn std::error::Error> {
    let named: Vec<String> = ids.iter().map(|id| string(id).unwrap_or_default()).collect();
    let end = if named.is_empty() { ".".to_owned() } else { format!(" {}", named.join(", ")) };
    let message = text(&format!("No query results for model [{class}]{end}"));
    let properties = vec![("message".into(), message), ("code".into(), Int(0)), ("previous".into(), Null), ("model".into(), text(class)), ("ids".into(), make_list(ids))];
    super::language::thrown(&object(super::language::NOT_FOUND, properties)).unwrap_or_else(|error| error)
}

/// `$model->refresh()`: PHP throws ModelNotFoundException when the row is gone.
pub fn refresh(value: &Value) -> Result<Value> {
    let found = model(value).ok_or("expected a model")?;
    let info = info(&found.class)?;
    let Some(attributes) = read_key(info, &row_key(value)?)? else {
        return Err(no_model(info.class, Vec::new()));
    };
    replace(value, kept(&found.class, attributes));
    events::refreshed(value);
    for relation in events::relations(value) {
        read_now(value, &relation)?;
    }
    // PHP reads the row into another model.
    if events::of_test_any(info, &["retrieved"]) {
        let read = remember(model(value).ok_or("expected a model")?);
        events::retrieved(vec![read])?;
    }
    Ok(value.clone())
}

pub fn soft_deletes(info: &ModelInfo) -> bool {
    info.deleted_at.is_some()
}

/// The condition that the soft deletes of a model give to its queries. `whereNull()` of the test has another operator,
/// so that withTrashed() leaves it.
fn hides_trashed(info: &ModelInfo) -> Option<Value> {
    info.deleted_at.map(|column| list![column, "is", Null])
}

fn delete(value: &Value, force: bool) -> Result<Value> {
    if quiet() {
        return delete_row(value, force);
    }
    let found = model(value).ok_or("expected a model")?;
    let info = info(&found.class)?;
    let here = made_here()?;
    let (typed, after) = match typed(info.class) {
        Ok(typed) => match heard(info, typed, None, &["deleting", "deleted"])? {
            Some(after) => (typed, after),
            None => return delete_row(value, force),
        },
        Err(error) if !here => return Err(error),
        _ => return delete_row(value, force),
    };
    let told = |event: &'static str| events::fire(info, event, value, is_left(info, event, false));
    if force && !told("forceDeleting")? {
        return Ok(Bool(false));
    }
    let forcing = force.then(|| events::Forcing::of(value));
    if !told("deleting")? {
        return Ok(Bool(false));
    }
    let key = row_key(value)?;
    if read_key(info, &key)?.is_none() {
        return Ok(Bool(true));
    }
    if soft_deletes(info) && !force {
        update_rows(info.table, &soft_deleted(info), &[list![key_name(info)?, "=", key]])?;
        refresh(value)?;
        for event in after {
            after_event(info, event, value)?;
        }
        told("trashed")?;
        told("deleted")?;
        return Ok(Bool(true));
    }
    let writing = Writing::begin();
    (typed.delete)(&other_key(info, typed, &key, true)?)?;
    eloquent_dates(writing, None)?;
    replace(value, Model { exists: false, ..found });
    for event in after {
        after_event(info, event, value)?;
    }
    told("deleted")?;
    drop(forcing);
    if force {
        told("forceDeleted")?;
    }
    Ok(Bool(true))
}

fn where_sql(table: &str, conditions: &[Value], binds: &mut Vec<Value>) -> Result<String> {
    let filter = conditions_sql(table, conditions, " AND ", binds)?;
    Ok(if filter.is_empty() { String::new() } else { format!(" WHERE {filter}") })
}

/// `a OR b AND c` is `a OR (b AND c)`: what comes after an orWhere() is of its side, and not of both.
fn as_sql_reads(conditions: &[Value]) -> Vec<Value> {
    let mut read: Vec<Value> = Vec::new();
    let mut either: Option<usize> = None;
    for condition in conditions {
        let sides = match condition {
            Array(parts) => matches!(parts.as_slice(), [(_, Array(_)), (_, op), _] if *op == text(ANY)),
            _ => false,
        };
        if let (Some(at), false, false, None) = (either, sides, is_note(condition), scope_of(condition)) {
            let parts = items_of(&read[at]);
            let mut alternatives = items_of(&parts[0]);
            if let Some(last) = alternatives.pop() {
                alternatives.push(list![list![last, condition.clone()], ALL, Null]);
            }
            read[at] = list![make_list(alternatives), ANY, Null];
            continue;
        }
        if sides {
            either = Some(read.len());
        }
        read.push(condition.clone());
    }
    read
}

fn conditions_sql(table: &str, conditions: &[Value], between: &str, binds: &mut Vec<Value>) -> Result<String> {
    let mut parts = Vec::new();
    let read = if between == " AND " { as_sql_reads(conditions) } else { conditions.to_vec() };
    for part in &read {
        if let Some((scope, class)) = scope_of(part) {
            // What the scope of PHP does to a query, done to one without conditions.
            let info = info(&class)?;
            let empty = query_with(text(info.class), info.table, Vec::new(), Vec::new(), Null);
            let scoped = scoped(info, &scope, &empty, &[])?.ok_or_else(|| format!("needs PHP ({} has the global scope {scope})", short(&class)))?;
            let filter = conditions_sql(table, &query_parts(&scoped)?.2, " AND ", binds)?;
            if !filter.is_empty() {
                parts.push(format!("({filter})"));
            }
            continue;
        }
        let part = items_of(part);
        let [column, op, value] = part.as_slice() else { return Err("a condition".into()) };
        if *op == text(GROUP) || *op == text(HAVING) {
            return Err("needs PHP (->groupBy() of a query inside another)".into());
        }
        if NOTES.iter().any(|note| *op == text(note)) {
            continue;
        }
        if *op == text(RAW) {
            parts.push(format!("({})", raw_sql(&called(table, conditions), &string(column)?, value)?));
            continue;
        }
        if *op == text(EXISTS) || *op == text(NOT_EXISTS) {
            parts.push(exists_sql(&called(table, conditions), column, *op == text(NOT_EXISTS), binds)?);
            continue;
        }
        if *op == text(HAS) {
            let (info, keys) = keys_with(column)?;
            parts.push(condition(info.table, key_name(info)?, "in", &keys, binds)?);
            continue;
        }
        if *op == text(JOINED_ROWS) {
            parts.push(related_sql(column, binds)?);
            continue;
        }
        if let Array(inside) = column {
            // They call their table by the name that it has outside.
            let alias = conditions.iter().filter(|condition| note_of(condition, ALIAS).is_some());
            let inside: Vec<Value> = alias.chain(inside.iter().map(|(_, part)| part)).cloned().collect();
            let filter = conditions_sql(table, &inside, if *op == text(ANY) { " OR " } else { " AND " }, binds)?;
            if !filter.is_empty() {
                parts.push(if *op == text(NOT) { format!("NOT ({filter})") } else { format!("({filter})") });
            }
            continue;
        }
        let column = string(column)?;
        parts.push(condition_at(table, &place(table, conditions, &column)?, &string(op)?, value, binds)?);
    }
    Ok(parts.join(between))
}

/// The conditions, the order and the limit of a query.
fn tail_sql(table: &str, conditions: &[Value], grouped: &str, orders: &[Value], limit: &Value, binds: &mut Vec<Value>) -> Result<String> {
    let mut tail = where_sql(table, conditions, binds)?;
    tail.push_str(grouped);
    for (index, order) in orders.iter().enumerate() {
        let parts = items_of(order);
        let [column, direction] = parts.as_slice() else { return Err("an order".into()) };
        tail.push_str(if index == 0 { " ORDER BY " } else { ", " });
        // orderByRaw(): its SQL and its values.
        if matches!(direction, Array(_)) {
            tail.push_str(&raw_sql(&called(table, conditions), &string(column)?, direction)?);
            continue;
        }
        tail.push_str(&format!("{} {}", column_sql(table, conditions, &string(column)?)?, if string(direction)? == "desc" { "DESC" } else { "ASC" }));
    }
    if let Int(limit) = limit {
        tail.push_str(&format!(" LIMIT {limit}"));
    }
    if let Some(Int(offset)) = notes_of(conditions, OFFSET).last() {
        // SQLite and MySQL take none without a limit.
        if *limit == Null && driver()? != Driver::Postgres {
            return Err("needs PHP (->skip() without a limit)".into());
        }
        tail.push_str(&format!(" OFFSET {offset}"));
    }
    Ok(tail)
}

/// What the query groups its rows by, and which groups stay.
fn groups_sql(table: &str, conditions: &[Value], groups: &[Value]) -> Result<String> {
    let mut grouped = String::new();
    for (index, column) in notes_of(groups, GROUP).iter().enumerate() {
        grouped.push_str(if index == 0 { " GROUP BY " } else { ", " });
        grouped.push_str(&column_sql(table, conditions, &string(column)?)?);
    }
    let mut before = " HAVING ";
    for condition in groups {
        if let (Some(sql), Array(parts)) = (note_of(condition, HAVING), condition) {
            grouped.push_str(&format!("{before}{}", raw_sql(table, &string(&sql)?, &parts[2].1)?));
            before = " AND ";
        }
    }
    Ok(grouped)
}

/// The query that a whereIn() has: it reads no table but its own, which is `t` inside it too.
fn inner_sql(query: &Value, binds: &mut Vec<Value>) -> Result<String> {
    let (_, table, conditions, orders, limit) = query_parts(query)?;
    #[cfg(not(php_application))]
    let table = super::connections::beside(&table).ok_or("needs PHP (->whereIn() of a query of another connection)")?.to_owned();
    let columns = notes_of(&conditions, COLUMNS);
    let [column] = columns.as_slice() else { return Err("needs PHP (->whereIn() of a query that doesn't select one column)".into()) };
    if !notes_of(&conditions, SELECT).is_empty() || !notes_of(&conditions, COUNTS).is_empty() {
        return Err("needs PHP (->whereIn() of a query that selects more than a column)".into());
    }
    let column = string(column)?;
    let around = AROUND.take();
    let written = (|| -> Result<String> {
        let mut selected = selected_sql(&table, &conditions, &column)?;
        if cfg!(not(php_application)) && driver()? == Driver::Sqlite && !column.ends_with('*') {
            let place = place(&table, &conditions, &column)?;
            if column_type(&place.table, &place.column)?.kind == Kind::Date {
                selected = day_and_time(&selected);
            }
        }
        let distinct = if notes_of(&conditions, DISTINCT).is_empty() { "" } else { "DISTINCT " };
        let from = from_sql(&table, &conditions)?;
        Ok(format!("SELECT {distinct}{selected} FROM {from}{}", tail_sql(&table, &conditions, "", &orders, &limit, binds)?))
    })();
    AROUND.set(around);
    written
}

/// Whether another query finds a row for each one of this. Both call their own table `t`, so the row of this one has the
/// name of its table inside the other, as PHP writes it there.
fn exists_sql(table: &str, inside: &Value, none: bool, binds: &mut Vec<Value>) -> Result<String> {
    if driver()? != Driver::Postgres {
        return Err("needs PHP (->whereExists() of a database that is not PostgreSQL)".into());
    }
    let (_, inner, conditions, _, limit) = query_parts(inside)?;
    if limit != Null {
        return Err("needs PHP (->whereExists() of a query with a limit)".into());
    }
    if inner.is_empty() || !notes_of(&conditions, OFFSET).is_empty() {
        return Err(format!("needs PHP (->whereExists() of this query of {inner})").into());
    }
    AROUND.with_borrow_mut(|around| around.push(table.to_owned()));
    let filter = where_sql(&inner, &conditions, binds);
    AROUND.with_borrow_mut(Vec::pop);
    let filter = filter?;
    Ok(format!(
        "{}EXISTS (SELECT 1 FROM (SELECT t.*) AS {} WHERE EXISTS (SELECT 1 FROM {}{filter}))",
        if none { "NOT " } else { "" },
        quoted(table)?,
        from_sql(&inner, &conditions)?
    ))
}

/// The query after a scope of its model, whose PHP the evaluator runs; None for one without it.
fn scoped(info: &ModelInfo, scope: &str, query: &Value, args: &[Value]) -> Result<Option<Value>> {
    let Some((_, _, source)) = crate::factories::SCOPES.iter().find(|(class, name, _)| *class == info.class && *name == scope) else { return Ok(None) };
    let query = super::as_object(query.clone());
    let given = std::iter::once(query.clone()).chain(args.iter().cloned()).collect();
    // A helper `Task::scopeOpen` answers with the condition that the application in Rust has for it.
    if let Some(answer) = scope.strip_prefix("scope:").and_then(|name| helper(&format!("{}::scope{}{}", short(info.class), name[..1].to_ascii_uppercase(), &name[1..]))) {
        return answer(given).map(Some);
    }
    let made = code_of(source).and_then(|function| invoke(&function, given)).map_err(|error| -> Box<dyn std::error::Error> {
        if is_refusal(&error.to_string()) { error } else { format!("needs PHP (the scope {scope} of {}: {error})", short(info.class)).into() }
    })?;
    // A scope that gives nothing left its conditions in the query.
    Ok(Some(if made == Null { query } else { made }))
}

/// Whether Laravel reads a copy of the query, which has the scopes of its model.
pub fn has_scopes(query: &Value) -> Result<bool> {
    let (class, _, conditions, ..) = query_parts(query)?;
    let trashed = if class == Null { None } else { hides_trashed(info(&string(&class)?)?) };
    Ok(conditions.iter().any(|condition| scope_of(condition).is_some() || Some(condition) == trashed.as_ref()))
}

fn update_rows(table: &str, changes: &[(Value, Value)], conditions: &[Value]) -> Result<i64> {
    let mut binds = Vec::new();
    let mut assignments = Vec::new();
    for (column, value) in changes {
        let column = string(column)?;
        // `data->user->name`: a value inside a JSON column, as the grammar of Laravel writes it.
        if let Some((column, path)) = column.split_once("->") {
            if driver()? != Driver::Postgres || path.contains(['\'', '"', '\\', '[', ',', '{', '}']) {
                return Err(format!("needs PHP (an update of {column}->{path})").into());
            }
            let (column, path) = (quoted(column)?, path.split("->").map(|part| format!("\"{part}\"")).collect::<Vec<_>>().join(","));
            if super::language::sql_of(value)?.is_some() {
                return Err(format!("needs PHP (an update of {column}->{path} with a DB::raw())").into());
            }
            binds.push(text(&json_text(value)?));
            assignments.push(format!("{column} = jsonb_set({column}::jsonb, '{{{path}}}', ${}::text::jsonb)", binds.len()));
            continue;
        }
        assignments.push(format!("{} = {}", quoted(&column)?, bound(table, &column, value, &mut binds)?));
    }
    let filter = where_sql(table, conditions, &mut binds)?;
    execute(&format!("UPDATE {} AS t SET {}{filter}", quoted(table)?, assignments.join(", ")), binds)
}

/// The pivot of a relation of many to many: its rows as a model has them, then the column and the name of the model's
/// class in a polymorphic one, both empty in the others.
type Joined = (&'static (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str, bool), &'static str, &'static str);

pub fn joined(info: &ModelInfo, relation: &str) -> Option<Joined> {
    let known = crate::app_facts::JOINED.iter().find(|(class, pivot, ..)| *class == info.class && pivot.0 == relation).map(|(_, pivot, column, class)| (pivot, *column, *class));
    known.or_else(|| info.relations.iter().find(|entry| entry.0 == relation).map(|pivot| (pivot, "", "")))
}

/// The conditions of the rows that a pivot has for a model.
fn of_parent(joined: Joined, parent: &Value) -> Result<Vec<Value>> {
    let (&(_, _, foreign, _, parent_key, ..), column, class) = joined;
    let mut conditions = vec![list![foreign, "=", attribute(parent, parent_key)?]];
    if !column.is_empty() {
        conditions.push(list![column, "=", class]);
    }
    Ok(conditions)
}

/// A row of a pivot whose class is the application's, as its model writes it: with its casts and the key that it makes.
fn of_pivot_class(owner: &str, relation: &str, row: Vec<(Value, Value)>) -> Result<Vec<(Value, Value)>> {
    let class = crate::app_facts::PIVOTS.iter().find(|(class, name, ..)| *class == owner && *name == relation).map_or("", |entry| entry.4);
    let Ok(info) = info(class) else { return Ok(row) };
    let mut row = stored(info, row)?;
    identify(info, &mut row);
    Ok(row.into_iter().map(|(column, value)| (text(&column), value)).collect())
}

pub fn pivot(parent: &Value, relation: &str, operation: &str, args: &[Value]) -> Result<Value> {
    let found = model(parent).ok_or("expected a model")?;
    let info = info(&found.class)?;
    let Some(joined) = joined(info, relation) else {
        return Err(format!("->{relation}() of {} is not a belongsToMany relation", found.class).into());
    };
    let (&(_, table, foreign, related, parent_key, related_key, created, updated, timestamps), morph_column, morph_class) = joined;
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
    let own_rows = of_parent(joined, parent)?;
    let with = |condition: Value| own_rows.iter().cloned().chain([condition]).collect::<Vec<_>>();
    let own_columns = || {
        let mut columns = vec![(text(foreign), own.clone())];
        if !morph_column.is_empty() {
            columns.push((text(morph_column), text(morph_class)));
        }
        columns
    };
    // A pivot with a class of its own writes only what it changes.
    let has_class = crate::app_facts::PIVOTS.iter().any(|(class, name, .., own)| *class == info.class && *name == relation && !own.is_empty());
    let update = |id: &Value, mut columns: Vec<(Value, Value)>| -> Result<i64> {
        if has_class {
            if columns.iter().any(|(_, value)| matches!(value, Array(_))) {
                return Err(format!("needs PHP (a list in the pivot of ->{relation}(), which has a class)").into());
            }
            let as_given = own_columns().into_iter().chain([(text(related), id.clone())]).chain(columns.iter().cloned()).collect::<Vec<_>>();
            if count_rows(table, &as_given)? > 0 {
                return Ok(0);
            }
        }
        if timestamps {
            columns.retain(|(column, _)| *column != text(updated));
            columns.push((text(updated), text(&now())));
        }
        update_rows(table, &columns, &with(list![related, "=", id.clone()]))
    };
    let attach = |id: &Value, columns: &[(Value, Value)]| -> Result<()> {
        let mut row = own_columns();
        row.push((text(related), id.clone()));
        row.extend(columns.iter().cloned());
        let own_key = crate::app_facts::PIVOT_KEYS.iter().find(|(class, name, _)| *class == info.class && *name == relation);
        if let Some((.., column)) = own_key.filter(|(.., column)| !row.iter().any(|(given, _)| *given == text(column))) {
            row.push((text(column), text(&super::uuid7())));
        }
        if timestamps {
            for column in [created, updated] {
                row.push((text(column), text(&now())));
            }
        }
        insert_plain(table, &of_pivot_class(info.class, relation, row)?)
    };
    match operation {
        "attach" => {
            for (id, columns) in &wanted {
                attach(id, columns)?;
            }
        }
        "detach" => {
            let mut conditions = own_rows.clone();
            if args.first().is_some_and(|ids| *ids != Null) {
                conditions.push(list![related, "in", make_list(wanted.iter().map(|(id, _)| id.clone()).collect())]);
            }
            return Ok(Int(delete_rows(table, &conditions)?));
        }
        "updateExistingPivot" => {
            let mut count = 0;
            for (id, columns) in wanted {
                count += update(&id, columns)?;
            }
            return Ok(Int(count));
        }
        "sync" | "syncWithoutDetaching" => {
            // Each one once, in its first place and with its last columns, as the keys of an array.
            let mut once: Vec<(String, Value, Vec<(Value, Value)>)> = Vec::new();
            for (id, columns) in wanted {
                let named = string(&id)?;
                match once.iter_mut().find(|(known, ..)| *known == named) {
                    Some(entry) => entry.2 = columns,
                    None => once.push((named, id, columns)),
                }
            }
            let is_int = self::info(related_class(info, relation)?)?.key_type == "int";
            let cast = |id: &Value| if is_int { super::function("intval", vec![id.clone()]) } else { Ok(text(&string(id)?)) };
            let current = array_items(query_method(&query_with(Null, table, own_rows.clone(), Vec::new(), Null), "pluck", &[text(related)])?);
            let current = current.into_iter().map(|(at, id)| Ok((at, string(&id)?, id))).collect::<Result<Vec<_>>>()?;
            let (mut attached, mut changed) = (Vec::new(), Vec::new());
            // PHP leaves each of these under its place among the ones that were there.
            let mut detached = Vec::new();
            if operation == "sync" && args.get(1) != Some(&Bool(false)) {
                let gone: Vec<_> = current.iter().filter(|(_, named, _)| !once.iter().any(|(wanted, ..)| wanted == named)).collect();
                if !gone.is_empty() {
                    delete_rows(table, &with(list![related, "in", make_list(gone.iter().map(|(.., id)| id.clone()).collect())]))?;
                }
                detached = gone.into_iter().map(|(at, _, id)| Ok((at.clone(), cast(id)?))).collect::<Result<_>>()?;
            }
            for (named, id, columns) in once {
                if !current.iter().any(|(_, known, _)| *known == named) {
                    attach(&id, &columns)?;
                    attached.push(cast(&id)?);
                } else if !columns.is_empty() && update(&id, columns)? > 0 {
                    changed.push(cast(&id)?);
                }
            }
            return Ok(Array(vec![(text("attached"), make_list(attached)), (text("detached"), Array(detached)), (text("updated"), make_list(changed))]));
        }
        _ => return Err(format!("->{relation}()->{operation}()").into()),
    }
    Ok(Null)
}

pub fn delete_rows(table: &str, conditions: &[Value]) -> Result<i64> {
    let mut binds = Vec::new();
    let filter = where_sql(table, conditions, &mut binds)?;
    let name = quoted(table)?;
    execute(&if mysql()? { format!("DELETE t FROM {name} AS t{filter}") } else { format!("DELETE FROM {name} AS t{filter}") }, binds)
}

// --- Queries ----------------------------------------------------------------------

/// The operator of a condition that stands for a global scope of PHP.
const SCOPE: &str = "global scope";
/// Those of the conditions in the place of a column: any of them, or all.
const ANY: &str = "any";
const ALL: &str = "all";
const NOT: &str = "not";

/// A query of a model's rows, those that its soft deletes leave out apart.
fn query_of(info: &ModelInfo) -> Result<Value> {
    // A scope of the application has no Rust form: the query fails unless something takes the scope away.
    let scopes = info.scopes.iter().filter(|scope| !scope.ends_with("\\SoftDeletingScope")).map(|scope| list![text(scope), SCOPE, text(info.class)]);
    let conditions = scopes.into_iter().chain(hides_trashed(info)).collect();
    Ok(query_with(text(info.class), info.table, conditions, Vec::new(), Null))
}

/// The scope and the model that a condition stands for.
fn scope_of(condition: &Value) -> Option<(String, String)> {
    let Array(parts) = condition else { return None };
    match parts.as_slice() {
        [(_, scope), (_, op), (_, class)] if *op == text(SCOPE) => Some((string(scope).ok()?, string(class).ok()?)),
        _ => None,
    }
}

/// What a row has once it is soft deleted.
fn soft_deleted(info: &ModelInfo) -> Vec<(Value, Value)> {
    let now = text(&now());
    info.deleted_at.into_iter().chain(info.updated_at).map(|column| (text(column), now.clone())).collect()
}

/// `whereCode($code)`: a name with a column that isn't of the table is another method, which the evaluator doesn't know.
fn where_named(table: &str, name: &str, args: &[Value]) -> Result<Option<Vec<[Value; 2]>>> {
    let Some(columns) = super::language::columns_in_name(name) else { return Ok(None) };
    let known = table_columns(table)?;
    if args.len() != columns.len() || !columns.iter().all(|column| known.contains(column)) {
        return Ok(None);
    }
    Ok(Some(columns.iter().zip(args).map(|(column, value)| [text(column), value.clone()]).collect()))
}

pub fn query_method(query: &Value, name: &str, args: &[Value]) -> Result<Value> {
    let (class, table, mut conditions, mut orders, limit) = query_parts(query)?;
    #[cfg(not(php_application))]
    if let ("getConnection", []) = (name, args) {
        let named = super::connections::of(&table).map(|(name, _)| ("name".to_owned(), text(name)));
        return Ok(object(super::facades::CONNECTION, named.into_iter().collect()));
    }
    #[cfg(not(php_application))]
    if let Some((name_of_connection, plain)) = super::connections::of(&table) {
        let own = super::as_object(query_with(class, plain, conditions, orders, limit));
        let args = super::connections::given(name, args)?;
        return super::connections::on(name_of_connection, || query_method(&own, name, &args));
    }
    if !notes_of(&conditions, REPEATED).is_empty() && !reads_once(&class, name, args) {
        return Err(format!("needs PHP (->{name}() of a relation that has a row attached twice)").into());
    }
    if string(&class).is_ok_and(|class| super::packages::of_cached_query(&class, name, args)) {
        return Ok(query.clone());
    }
    // select() has each of its columns below.
    let raw = if matches!(name, "select" | "addSelect") { None } else { super::language::raw_method(name, args)? };
    if let Some((method, given)) = raw {
        if driver()? != Driver::Postgres {
            return Err(format!("needs PHP (->{name}() of a DB::raw() in a database that is not PostgreSQL)").into());
        }
        return query_method(query, method, &given);
    }
    // The same with each value as a whole number.
    if let ("whereIntegerInRaw" | "whereIntegerNotInRaw", [column, values]) = (name, args) {
        let values = if let Array(_) = values { array_items(values.clone()) } else { return Err(format!("needs PHP (->{name}() of what is not a list)").into()) };
        let whole = values.into_iter().map(|(_, value)| super::function("(int)", vec![value])).collect::<Result<Vec<_>>>()?;
        return query_method(query, if name == "whereIntegerInRaw" { "whereIn" } else { "whereNotIn" }, &[column.clone(), make_list(whole)]);
    }
    // The function of a `whereIn()` says of which table its rows are.
    if let ("whereIn" | "whereNotIn", [column, function @ Callback(_)]) = (name, args) {
        return query_method(query, name, &[column.clone(), invoke_on(function, without_table())?]);
    }
    let called = called(&table, &conditions);
    let alias: Vec<Value> = conditions.iter().filter(|condition| note_of(condition, ALIAS).is_some()).cloned().collect();
    if !notes_of(&conditions, OFFSET).is_empty() && matches!(name, "count" | "sum" | "avg" | "average" | "max" | "min" | "update" | "delete" | "forceDelete" | "increment" | "decrement" | "each" | "eachById" | "chunk" | "chunkById" | "lazyById") {
        return Err(format!("needs PHP (->skip()->{name}() of this query)").into());
    }
    // `customers.id` is the column id of customers. With a join another table may have one of that name.
    // The value that a condition compares stays as it is.
    let columns = if matches!(name, "pluck") { args.len() } else { args.len().min(1) };
    if notes_of(&conditions, JOIN).is_empty() && !called.is_empty() && args[..columns].iter().any(|arg| matches!(arg, Text(name) if name.starts_with(called.as_bytes()) && name.get(called.len()) == Some(&b'.')))
        && matches!(name, "where" | "whereNot" | "whereIn" | "whereNotIn" | "whereNull" | "whereNotNull" | "whereLike" | "orderBy" | "orderByDesc" | "latest" | "oldest" | "pluck" | "value" | "max" | "min" | "sum" | "avg" | "firstWhere")
    {
        let prefix = format!("{called}.");
        let args: Vec<Value> = args.iter().enumerate().map(|(index, arg)| match string(arg) {
            Ok(column) if index < columns && matches!(arg, Text(_)) => text(column.strip_prefix(&prefix).unwrap_or(&column)),
            _ => arg.clone(),
        }).collect();
        return if args.iter().take(columns).any(|arg| matches!(arg, Text(name) if name.starts_with(prefix.as_bytes()))) { Err("a column of a column".into()) } else { query_method(query, name, &args) };
    }
    let model_info = match &class {
        Null => None,
        class => Some(info(&string(class)?)?),
    };
    let selects = !notes_of(&conditions, SELECT).is_empty();
    if conditions.iter().any(groups) && (!KEEP_THE_GROUPS.contains(&name) || name == "pluck" && !selects) {
        return Err(format!("needs PHP (->{name}() of a query with groupBy())").into());
    }
    let keeps_a_join = KEEP_A_JOIN.contains(&name) || matches!(name, "selectRaw" | "groupBy" | "havingRaw") || name == "pluck" && selects;
    if !joins(&conditions)?.is_empty() && !keeps_a_join {
        return Err(format!("->{name}() of a query with a join").into());
    }
    let condition_of = |column: &Value, op: &str, value: Value| list![column.clone(), op, value];
    let rows = |conditions: &[Value], orders: &[Value], limit: &Value| -> Result<Vec<Value>> {
        let mut binds = Vec::new();
        let (groups, conditions): (Vec<Value>, Vec<Value>) = conditions.iter().cloned().partition(groups);
        let conditions = &conditions[..];
        let grouped = groups_sql(&table, conditions, &groups)?;
        let tail = tail_sql(&table, conditions, &grouped, orders, limit, &mut binds)?;
        let selects = !groups.is_empty() || !notes_of(conditions, SELECT).is_empty() || !notes_of(conditions, JOIN).is_empty();
        let found = if !notes_of(conditions, THROUGH).is_empty() && notes_of(conditions, SELECT).is_empty() && notes_of(conditions, COLUMNS).is_empty() {
            // Only its own columns, each as its type is.
            read_from(&table, &from_sql(&table, conditions)?, &tail, binds)?
        } else if !selects { read(&table, &tail, binds)? } else { selected(&table, conditions, &tail, binds)? };
        found.into_iter().map(|attributes| finished(model_info, attributes, conditions)).collect()
    };
    let read_column = |row: &Value, column: &str| -> Result<Value> {
        match row {
            // PHP asks the database for that column only, so its accessor finds no other.
            row @ Object(_) if model_info.is_some_and(|info| accessor(info, column).is_some()) => {
                let of = model(row).ok_or("a model")?;
                let only = of.attributes.iter().filter(|(name, _)| name == column).cloned().collect();
                model_property(&remember(kept(&of.class, only)), column)
            }
            row @ Object(_) => model_property(row, column),
            row => Ok(row.plain_entry(&text(column)).cloned().unwrap_or(Null)),
        }
    };
    let missing = |ids: Vec<Value>| -> Box<dyn std::error::Error> {
        match string(&class) {
            Ok(class) if class != "" => no_model(&class, ids),
            _ => Box::new(Failed(format!("No query results (no row of {table} matches)"))),
        }
    };
    let counted = |select: &str| -> Result<(String, Vec<Value>)> {
        let mut binds = Vec::new();
        let filter = where_sql(&table, &conditions, &mut binds)?;
        Ok((format!("SELECT {select} FROM {}{filter}", from_sql(&table, &conditions)?), binds))
    };
    if !notes_of(&conditions, DISTINCT).is_empty() {
        let is_chosen = !notes_of(&conditions, COLUMNS).is_empty() || !notes_of(&conditions, SELECT).is_empty();
        match (name, args) {
            // What a join gives is read below, from the rows of get().
            ("pluck", _) if limit == Null && !notes_of(&conditions, JOIN).is_empty() => {}
            ("pluck", [column @ Text(_)]) if limit == Null => {
                let column = string(column)?;
                let read = |row: Vec<(String, Value)>| -> Result<Value> {
                    let Some((_, value)) = row.iter().find(|(name, _)| *name == column) else {
                        return Err(format!("needs PHP (->distinct()->pluck() of {column}, which the query doesn't select)").into());
                    };
                    let Some(info) = model_info else { return Ok(value.clone()) };
                    read_column(&remember(kept(info.class, row)), &column)
                };
                let found = distinct_rows(&table, &conditions, std::slice::from_ref(&column), &orders)?;
                return Ok(make_list(found.into_iter().map(read).collect::<Result<_>>()?));
            }
            ("get", [] | [Text(_) | Array(_)]) if limit == Null && class == Null => {
                let given = match args {
                    [] => vec!["*".to_owned()],
                    [Array(columns)] => columns.iter().map(|(_, column)| string(column)).collect::<Result<_>>()?,
                    _ => vec![string(&args[0])?],
                };
                let own = if notes_of(&conditions, JOIN).is_empty() { format!("{table}.") } else { String::new() };
                let given: Vec<String> = given.iter().map(|column| column.strip_prefix(&own).unwrap_or(column).to_owned()).collect();
                let found = distinct_rows(&table, &conditions, &given, &orders)?;
                return Ok(make_list(found.into_iter().map(|row| Array(row.into_iter().map(|(column, value)| (text(&column), value)).collect())).collect()));
            }
            ("count", [column @ Text(_)]) if *column != text("*") => {
                let column = string(column)?;
                let mut read = column_sql(&table, &conditions, &column)?;
                if cfg!(not(php_application)) && driver()? == Driver::Sqlite && notes_of(&conditions, JOIN).is_empty() && column_type(&table, &column)?.kind == Kind::Date {
                    read = day_and_time(&read);
                }
                let (sql, binds) = counted(&format!("count(DISTINCT {read})"))?;
                let found = number(&sql, binds)?;
                return Ok(Int(if limit == Int(0) { 0 } else { found }));
            }
            // Laravel leaves distinct() out of count(*), and a first row is the same.
            ("count" | "exists" | "doesntExist", _) => {
                conditions.retain(|condition| note_of(condition, DISTINCT).is_none());
                return query_method(&query_with(class.clone(), &table, conditions, orders, limit), name, &[]);
            }
            ("pluck" | "get" | "soleValue" | "sum" | "avg" | "average" | "lazy" | "lazyById" | "cursor" | "each" | "eachById" | "chunk" | "chunkById" | "paginate" | "simplePaginate", _) => {
                return Err(format!("needs PHP (->distinct()->{name}() of this query)").into());
            }
            ("sole", _) if is_chosen || class == Null || !args.is_empty() => return Err("needs PHP (->distinct()->sole() of this query)".into()),
            _ => {}
        }
    }
    match (name, args) {
        ("where", [Array(pairs)]) if pairs.iter().all(|(key, _)| matches!(key, Text(_))) => {
            for (column, value) in pairs {
                conditions.push(condition_of(column, "=", value.clone()));
            }
        }
        ("where" | "whereNot", [function @ Callback(_)]) => {
            let inside = invoke_on(function, query_with(class.clone(), &table, alias, Vec::new(), Null))?;
            conditions.push(list![make_list(query_parts(&inside)?.2), if name == "where" { ALL } else { NOT }, Null]);
        }
        // Either what the query had or this: its global scopes and the rows that it hides stay apart.
        ("orWhere" | "orWhereNull" | "orWhereNotNull" | "orWhereIn" | "orWhereNotIn" | "orWhereNot" | "orWhereLike" | "orWhereRaw" | "orWhereHas" | "orWhereDoesntHave" | "orWhereRelation" | "orWhereColumn" | "orWhereBetween" | "orWhereDate" | "orWhereJsonLength"
            | "orWhereExists" | "orWhereNotExists" | "orWhereHasMorph" | "orWhereDoesntHaveMorph" | "orWhereMorphRelation" | "orWhereJsonContains" | "orWhereJsonDoesntContain", given) if !given.is_empty() => {
            let empty = query_with(class.clone(), &table, alias, Vec::new(), Null);
            let mut other = name[2..].to_owned();
            other[..1].make_ascii_lowercase();
            let mut other = query_parts(&query_method(&empty, &other, given)?)?.2;
            // The pairs of a list are joined as the list is: any of them.
            if let ("orWhere", [Array(pairs)]) = (name, given) {
                if !pairs.is_empty() {
                    other = vec![list![list![list![make_list(other), ANY, Null]], ALL, Null]];
                }
            }
            let trashed = model_info.and_then(hides_trashed);
            let (mut kept, before): (Vec<Value>, Vec<Value>) = as_sql_reads(&conditions).into_iter().partition(|condition| scope_of(condition).is_some() || is_note(condition) || Some(condition) == trashed.as_ref());
            if before.is_empty() {
                kept.extend(other);
            } else {
                kept.push(list![list![list![make_list(before), ALL, Null], list![make_list(other), ALL, Null]], ANY, Null]);
            }
            conditions = kept;
        }
        ("when" | "unless", [condition, function @ Callback(_), rest @ ..]) => {
            let query = super::as_object(query.clone());
            let condition = &super::asked(condition, &query)?;
            let chosen = if condition.truthy() == (name == "when") { Some(function) } else { rest.first() };
            let Some(chosen) = chosen.filter(|chosen| **chosen != Null) else { return Ok(query) };
            let made = invoke(chosen, vec![query.clone(), condition.clone()])?;
            return Ok(if made == Null { query } else { made });
        }
        ("where", [column @ Text(_), value]) => conditions.push(condition_of(column, "=", value.clone())),
        ("where", [column @ Text(_), op, value]) => conditions.push(condition_of(column, &string(op)?, value.clone())),
        ("whereNot", [column @ Text(_), value]) => conditions.push(condition_of(column, "!=", value.clone())),
        ("whereKeyNot", [value]) => conditions.push(condition_of(&text(key_column(model_info)?), if matches!(value, Array(_)) { "not in" } else { "!=" }, value.clone())),
        // Laravel's ignores case, unless the test says it: where the database does with LIKE, telling it apart is another operator.
        ("whereLike", [column, value, rest @ ..]) if matches!(rest, [] | [Bool(_)]) => {
            let op = match (driver()?, rest.first() == Some(&Bool(true))) {
                (Driver::Postgres, false) => "ilike",
                (Driver::Postgres, true) | (_, false) => "like",
                _ => return Err("needs PHP (->whereLike() that tells case apart in a database that is not PostgreSQL)".into()),
            };
            conditions.push(condition_of(column, op, value.clone()));
        }
        ("withTrashed" | "onlyTrashed" | "withoutTrashed", []) => {
            let Some((info, column)) = model_info.and_then(|info| Some((info, info.deleted_at?))) else {
                return Err(format!("->{name}() of a model that is not soft deleted").into());
            };
            let trashed = hides_trashed(info);
            conditions.retain(|condition| Some(condition) != trashed.as_ref());
            match name {
                "onlyTrashed" => conditions.push(list![column, "!=", Null]),
                "withoutTrashed" => conditions.push(list![column, "=", Null]),
                _ => {}
            }
        }
        ("inRandomOrder", []) => orders.push(list![if matches!(driver()?, Driver::Postgres | Driver::Sqlite) { "RANDOM()" } else { "RAND()" }, list![]]),
        ("reorder", [] | [Null, ..]) => orders.clear(),
        ("reorder", _) => return query_method(&query_with(class.clone(), &table, conditions, Vec::new(), limit), "orderBy", args),
        ("whereMorphedTo", [relation, other]) if model(other).is_some() => {
            let relation = string(relation)?;
            let other_class = model(other).ok_or("a model")?.class;
            let named = morph_name(&other_class)?;
            conditions.push(list![format!("{relation}_type"), "=", named]);
            conditions.push(list![format!("{relation}_id"), "=", key(other)?]);
        }
        ("insertGetId", [Array(row)]) if made_here()? => {
            let row: Vec<(String, Value)> = row.iter().map(|(column, value)| Ok((string(column)?, value.clone()))).collect::<Result<_>>()?;
            let made = insert(&table, &row)?;
            return Ok(made.into_iter().find(|(column, _)| column == "id").map_or(Null, |(_, id)| id));
        }
        // rennokki/laravel-eloquent-query-cache: whether an answer may be an earlier one. Here none is.
        ("dontCache" | "doNotCache", [] | [Bool(_)]) => {}
        ("withoutGlobalScopes", []) => {
            let trashed = model_info.and_then(hides_trashed);
            conditions.retain(|condition| scope_of(condition).is_none() && Some(condition) != trashed.as_ref());
        }
        ("withoutGlobalScopes", [Array(scopes)]) => {
            return scopes.iter().try_fold(query.clone(), |query, (_, scope)| query_method(&query, "withoutGlobalScope", std::slice::from_ref(scope)));
        }
        ("withoutGlobalScope", [scope]) => {
            let scope = string(scope)?;
            if scope.ends_with("\\SoftDeletingScope") {
                return query_method(query, "withTrashed", &[]);
            }
            conditions.retain(|condition| scope_of(condition).is_none_or(|(known, _)| known != scope));
        }
        // The rows, not their models.
        ("groupBy", columns) if !columns.is_empty() => {
            let columns = columns.iter().flat_map(|column| if let Array(several) = column { several.iter().map(|(_, column)| column.clone()).collect() } else { vec![column.clone()] });
            for column in columns {
                let Text(_) = column else { return Err("needs PHP (->groupBy() of SQL)".into()) };
                conditions.push(list![column, GROUP, Null]);
            }
        }
        ("havingRaw", [sql @ Text(_), rest @ ..]) if rest.len() <= 1 => conditions.push(list![sql.clone(), HAVING, rest.first().cloned().unwrap_or(list![])]),
        ("distinct", []) => conditions.push(list![Null, DISTINCT, Null]),
        // The rows that have something there.
        ("count", [column @ Text(_)]) if limit != Int(0) && *column != text("*") => {
            let (sql, binds) = counted(&format!("count({})", column_sql(&table, &conditions, &string(column)?)?))?;
            return Ok(Int(number(&sql, binds)?));
        }
        ("count", []) => {
            let (sql, binds) = counted("count(*)")?;
            let found = number(&sql, binds)?;
            // The limit is of the rows that the count gives: one.
            return Ok(Int(if limit == Int(0) { 0 } else { found }));
        }
        ("exists" | "doesntExist", []) => {
            // Nobody sees the relations of the row.
            conditions.retain(|condition| note_of(condition, LOADS).is_none());
            let none = limit == Int(0) || rows(&conditions, &[], &Int(1))?.is_empty();
            return Ok(Bool(none == (name == "doesntExist")));
        }
        // $user->latestPost()->is($post): whether the relation finds that model.
        ("is" | "isNot", [other]) if model(other).is_some() => {
            let found = rows(&conditions, &orders, &Int(1))?.into_iter().next().unwrap_or(Null);
            let of_table = model(other).map(|other| info(&other.class).map(|info| info.table == table)).transpose()?.unwrap_or(false);
            let same = found != Null && of_table && key(&found)? == key(other)?;
            let related = || query_method(&query_method(query, "whereKey", &[key(other)?])?, "exists", &[]);
            // Eloquent looks at the key that joins them, which several rows of a relation may have.
            if !same && of_table && limit == Null && related()? == Bool(true) {
                return Err(format!("->{name}() of a query that finds several models").into());
            }
            return Ok(Bool(same == (name == "is")));
        }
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
            let (column, driver) = (string(column)?, driver()?);
            let read = format!("{name}(t.{})", quoted(&column)?);
            let (sql, binds) = counted(&match driver {
                Driver::Postgres => format!("CAST({read} AS TEXT)"),
                Driver::Sqlite => format!("json_array({read})"),
                _ => format!("CAST({read} AS CHAR)"),
            })?;
            let found: Option<String> = if limit == Int(0) { None } else { select_one(&sql, binds)? };
            let known = column_type(&table, &column)?;
            // The type is that of what the database gives, which isn't always that of the column.
            let found = match found {
                None => Null,
                Some(value) if driver == Driver::Sqlite => items_of(&parse_json(value.as_bytes()).ok_or("a number of SQLite")?).into_iter().next().unwrap_or(Null),
                Some(value) if known.kind == Kind::Float => Float(value.parse()?),
                Some(value) if driver == Driver::Postgres && name == "sum" && known.kind == Kind::Int && known.declared != "bigint" => Int(value.parse()?),
                Some(value) => text(&value),
            };
            return Ok(if name == "sum" && !found.truthy() { Int(0) } else { found });
        }
        ("valueOrFail" | "soleValue", [column]) => {
            let row = query_method(query, if name == "soleValue" { "sole" } else { "firstOrFail" }, &[])?;
            let column = string(column)?;
            let read = read_column(&row, &column)?;
            objects::read(model_info.and_then(|info| cast_of(info, &column)), &read);
            return Ok(read);
        }
        ("value", [column]) => {
            let row = rows(&conditions, &orders, &Int(1))?.into_iter().next();
            events::retrieved(row.iter().cloned().collect())?;
            let Some(row) = row else { return Ok(Null) };
            let column = string(column)?;
            // A column of the pivot, by its table: of the row that relates this one.
            if let Some((_, own)) = column.split_once('.').filter(|(of, _)| *of != table && pivot_relation(&conditions).is_some()) {
                let (pivot, own_key, related, rows) = pivot_of(&conditions)?;
                if column == format!("{pivot}.{own}") {
                    let related = query_method(&rows, "where", &[text(related), read_column(&row, own_key)?])?;
                    return query_method(&related, "value", &[text(own)]);
                }
            }
            let read = read_column(&row, &column)?;
            // As the attribute of a model: a case of an enum is an object there.
            objects::read(model_info.and_then(|info| cast_of(info, &column)), &read);
            return Ok(read);
        }
        ("pluck", [column, key @ ..]) if key.len() <= 1 && !joins(&conditions)?.is_empty() => {
            let columns = std::iter::once(column).chain(key).map(string).collect::<Result<Vec<_>>>()?;
            // The row has each column without its table.
            let short = |column: &str| text(column.rsplit('.').next().unwrap_or(column));
            if let [column, key] = columns.as_slice() {
                if column != key && short(column) == short(key) {
                    return Err(format!("needs PHP (->pluck() of {column} by {key})").into());
                }
            }
            // The columns of a select() stay over these.
            let chosen = conditions.iter().any(|condition| note_of(condition, COLUMNS).is_some() || note_of(condition, SELECT).is_some());
            let mut base = query_with(Null, &table, conditions, orders, limit);
            if !chosen {
                base = query_method(&base, "select", &columns.iter().map(|column| text(column)).collect::<Vec<_>>())?;
            }
            // A column of the model's own table is read as its attribute, and one of another as the database has it.
            let own = columns[0].strip_prefix(&format!("{table}.")).unwrap_or(&columns[0]).to_owned();
            let info = model_info.filter(|info| cast_of(info, &own).is_some() || accessor(info, &own).is_some());
            let mut found = Vec::new();
            for (_, row) in array_items(query_method(&base, "get", &[])?) {
                let of = |column: &str| row.plain_entry(&short(column)).cloned().ok_or_else(|| format!("needs PHP (->pluck() of {column}, which the query doesn't select)"));
                let value = of(&columns[0])?;
                let value = if let Some(info) = info { model_property(&remember(kept(info.class, vec![(own.clone(), value)])), &own)? } else { value };
                found.push((columns.get(1).map(|key| of(key)).transpose()?.unwrap_or(Null), value));
            }
            return if columns.len() == 2 { super::keyed(found) } else { Ok(make_list(found.into_iter().map(|(_, value)| value).collect())) };
        }
        ("pluck", [column]) => {
            let column = string(column)?;
            return Ok(make_list(rows(&conditions, &orders, &limit)?.iter().map(|row| read_column(row, &column)).collect::<Result<_>>()?));
        }
        ("pluck", [column, key]) => {
            let (column, key) = (string(column)?, string(key)?);
            return super::keyed(rows(&conditions, &orders, &limit)?.iter().map(|row| Ok((read_column(row, &key)?, read_column(row, &column)?))).collect::<Result<_>>()?);
        }
        // Each as a whole number, in the SQL itself.
        ("whereIntegerInRaw" | "whereIntegerNotInRaw", [column, Array(values)]) => {
            let values = values.iter().map(|(_, value)| super::function("intval", vec![value.clone()])).collect::<Result<Vec<_>>>()?;
            return query_method(query, if name == "whereIntegerInRaw" { "whereIn" } else { "whereNotIn" }, &[column.clone(), make_list(values)]);
        }
        // The model that the query is of: one that has no row.
        ("getModel", []) if model_info.is_some() => return super::unsaved(model_info.ok_or("a model")?, Vec::new()),
        // The test has one connection, for reading and for writing.
        // Of a relation it is the query of its models, and of a query of models one that knows neither them nor their
        // scopes. Only some relations say that they are one.
        ("getQuery", []) if model_info.is_none() || gives_a_place(&conditions) => {}
        ("getQuery", []) => return Err("needs PHP (->getQuery() of a query of models, which may be of a relation)".into()),
        // Of the query builder, newQuery() has not even the table.
        ("newQuery", []) if model_info.is_some() => {}
        ("clone" | "lockForUpdate" | "sharedLock" | "withoutEagerLoads" | "query" | "useWritePdo", []) => {}
        // In parts: what the function writes while it reads one changes the next, so only a part that has them all.
        ("each" | "eachById" | "chunk" | "chunkById", given @ [.., Callback(_)] | given @ [Callback(_), Int(_)]) if given.len() <= 2 => {
            let (function, size) = match given {
                [function @ Callback(_), rest @ ..] => (function, rest.first().map_or(Ok(1000), int_of)?),
                [size, function] => (function, int_of(size)?),
                _ => return Err(format!("->{name}() with these arguments").into()),
            };
            let found = query_method(query, "get", &[])?;
            let count = array_items(found.clone()).len();
            if count as i64 > size {
                return Err(format!("needs PHP (->{name}() of {count} rows, in parts of {size})").into());
            }
            if name.starts_with("chunk") {
                return Ok(Bool(count == 0 || invoke(function, vec![found, Int(1)])? != Bool(false)));
            }
            for (key, row) in array_items(found) {
                if invoke(function, vec![row, key])? == Bool(false) {
                    return Ok(Bool(false));
                }
            }
            return Ok(Bool(true));
        }
        ("whereRaw", [sql, rest @ ..]) if rest.len() <= 1 => conditions.push(list![sql.clone(), RAW, rest.first().cloned().unwrap_or(list![])]),
        ("whereDate" | "whereTime" | "whereDay" | "whereMonth" | "whereYear", [column, rest @ ..]) if matches!(rest.len(), 1 | 2) => {
            let op = if rest.len() == 2 { string(&rest[0])? } else { "=".to_owned() };
            if !matches!(op.as_str(), "=" | "!=" | "<>" | "<" | ">" | "<=" | ">=") {
                return Err(format!("->{name}() with {op}").into());
            }
            if driver()? != Driver::Postgres {
                return Err(format!("needs PHP (->{name}() of a database that is not PostgreSQL)").into());
            }
            let value = &rest[rest.len() - 1];
            if *value == Null {
                return Err(format!("needs PHP (->{name}() of null)").into());
            }
            let column = json_place(&table, &string(column)?, true)?;
            let part = match name {
                "whereDate" => format!("{column}::date"),
                "whereTime" => format!("{column}::time"),
                _ => format!("extract({} from {column})", name["where".len()..].to_ascii_lowercase()),
            };
            conditions.push(list![format!("{part} {op} ?"), RAW, list![value.clone()]]);
        }
        // `->whereJsonLength('data->tries', '>=', 3)`: how many a list in the JSON of a column has.
        ("whereJsonLength", [column, rest @ ..]) if matches!(rest.len(), 1 | 2) => {
            let op = if rest.len() == 2 { string(&rest[0])? } else { "=".to_owned() };
            let count = match &rest[rest.len() - 1] {
                Int(count) if matches!(op.as_str(), "=" | "!=" | "<>" | "<" | ">" | "<=" | ">=") => count,
                other => return Err(format!("needs PHP (->whereJsonLength() with {op} {})", shown(other)).into()),
            };
            let place = json_place(&table, &string(column)?, false)?;
            let length = match driver()? {
                Driver::Postgres => format!("jsonb_array_length(({place})::jsonb)"),
                Driver::Sqlite => format!("json_array_length({place})"),
                _ => format!("json_length({place})"),
            };
            conditions.push(list![format!("{length} {op} {count}"), RAW, list![]]);
        }
        ("whereJsonContains" | "whereJsonDoesntContain", [column, value]) => {
            if driver()? != Driver::Postgres {
                return Err(format!("needs PHP (->{name}() of a database that is not PostgreSQL)").into());
            }
            let place = json_place(&called, &string(column)?, false)?;
            let not = if name == "whereJsonContains" { "" } else { "not " };
            conditions.push(list![format!("{not}({place})::jsonb @> ?::jsonb"), RAW, list![json_text(value)?]]);
        }
        ("from", [Text(_)]) if joins(&conditions)?.is_empty() => {
            let given = string(&args[0])?;
            let words: Vec<&str> = given.split_whitespace().collect();
            let (named, as_name) = match words.as_slice() {
                [named] => (*named, None),
                [named, word, as_name] if word.eq_ignore_ascii_case("as") => (*named, Some(*as_name)),
                _ => return Err(format!("needs PHP (->from() of {given})").into()),
            };
            if !table.is_empty() && table != named {
                return Err(format!("needs PHP (->from({given}) of a query of {table})").into());
            }
            conditions.retain(|condition| note_of(condition, ALIAS).is_none());
            conditions.extend(as_name.map(|name| list![name, ALIAS, Null]));
            // Those that select() named before.
            for condition in &mut conditions {
                if let Some(column) = note_of(condition, COLUMNS) {
                    let column = string(&column)?;
                    let own = column.strip_prefix(&format!("{}.", as_name.unwrap_or(named))).unwrap_or(&column);
                    if own != "*" && !table_columns(named)?.iter().any(|known| known == own) {
                        return Err(format!("->select() of {column}").into());
                    }
                    *condition = list![own, COLUMNS, Null];
                }
            }
            return Ok(query_with(class, named, conditions, orders, limit));
        }
        ("skip" | "offset", [count]) => {
            let count = int_of(count)?.max(0);
            conditions.retain(|condition| note_of(condition, OFFSET).is_none());
            conditions.extend((count > 0).then(|| list![count, OFFSET, Null]));
        }
        ("forPage", [page, rest @ ..]) if rest.len() <= 1 => {
            let (page, size) = (int_of(page)?, rest.first().map_or(Ok(15), int_of)?);
            return query_method(&query_method(query, "skip", &[Int((page - 1) * size)])?, "take", &[Int(size)]);
        }
        ("qualifyColumn", [column]) if model_info.is_some() => return qualified(&table, column),
        ("findMany", [ids @ Array(_), columns @ ..]) if columns.len() <= 1 => {
            return query_method(query, "find", &[std::slice::from_ref(ids), columns].concat());
        }
        ("createQuietly" | "forceCreateQuietly", [Array(_)]) => {
            return quietly(|| query_method(query, name.strip_suffix("Quietly").unwrap_or(name), args));
        }
        ("truncate", []) => {
            if driver()? != Driver::Postgres {
                return Err("needs PHP (->truncate() of a database that is not PostgreSQL)".into());
            }
            execute(&format!("TRUNCATE {} RESTART IDENTITY CASCADE", quoted(&table)?), Vec::new())?;
            return Ok(Null);
        }
        ("orderByRaw", [sql, rest @ ..]) if rest.len() <= 1 => orders.push(list![sql.clone(), rest.first().cloned().unwrap_or(list![])]),
        ("selectRaw", [sql, rest @ ..]) if rest.len() <= 1 => conditions.push(list![sql.clone(), SELECT, rest.first().cloned().unwrap_or(list![])]),
        ("whereColumn", [a, rest @ ..]) if matches!(rest.len(), 1 | 2) => {
            let op = if rest.len() == 2 { string(&rest[0])? } else { "=".to_owned() };
            if !matches!(op.as_str(), "=" | "!=" | "<>" | "<" | ">" | "<=" | ">=") {
                return Err(format!("->whereColumn() with {op}").into());
            }
            let name = |column: &Value| -> Result<String> {
                let column = string(column)?;
                // That of another table is a column of the query that has this one in its whereExists().
                let column = column.strip_prefix(&format!("{called}.")).unwrap_or(&column);
                Ok(if column.contains('.') { quoted(column)? } else { format!("t.{}", quoted(column)?) })
            };
            conditions.push(list![format!("{} {op} {}", name(a)?, name(&rest[rest.len() - 1])?), RAW, list![]]);
        }
        ("whereExists" | "whereNotExists", [function @ Callback(_)]) => {
            return query_method(query, name, &[invoke_on(function, without_table())?]);
        }
        ("hasMorph" | "whereHasMorph" | "doesntHaveMorph" | "whereDoesntHaveMorph" | "whereMorphRelation", [relation, types, rest @ ..]) if model_info.is_some() && *types != text("*") => {
            let types = if let Array(types) = types { types.iter().map(|(_, of)| of.clone()).collect() } else { vec![types.clone()] };
            let inside = match rest {
                _ if name == "whereMorphRelation" && !rest.is_empty() => rest,
                [] | [Null] => &[],
                [Callback(_)] if name.starts_with("where") => rest,
                _ => return Err(format!("needs PHP (->{name}() with these arguments)").into()),
            };
            conditions.push(of_types(model_info.ok_or("a model")?, &string(relation)?, &types, inside, if name.contains("oesntHave") { "<" } else { ">=" })?);
        }
        ("whereExists" | "whereNotExists", [inside]) if query_parts(inside).is_ok() => {
            // Laravel keeps the query itself, or a copy with the scopes of its model.
            let inside = if has_scopes(inside)? { super::copied_query(inside)? } else { inside.clone() };
            conditions.push(list![inside, if name == "whereExists" { EXISTS } else { NOT_EXISTS }, Null]);
        }
        ("whereBetween", [column, Array(ends)]) if ends.len() == 2 => {
            conditions.push(condition_of(column, ">=", ends[0].1.clone()));
            conditions.push(condition_of(column, "<=", ends[1].1.clone()));
        }
        ("has" | "whereHas" | "doesntHave" | "whereDoesntHave" | "whereRelation", [relation, rest @ ..]) if model_info.is_some() => {
            let none = name.contains("oesntHave");
            let (inside, op, count) = match rest {
                _ if name == "whereRelation" => (make_list(rest.to_vec()), text(">="), Int(1)),
                _ if none => (make_list(rest.iter().take(1).filter(|given| **given != Null).cloned().collect()), text("<"), Int(1)),
                [] => (list![], text(">="), Int(1)),
                [function @ (Callback(_) | Null)] => (make_list(vec![function.clone()]), text(">="), Int(1)),
                [op, count] if name == "has" => (list![], op.clone(), count.clone()),
                [function @ (Callback(_) | Null), op, count] => (make_list(vec![function.clone()]), op.clone(), count.clone()),
                _ => return Err(format!("->{name}() with these arguments").into()),
            };
            let info = model_info.ok_or("a query without its model")?;
            conditions.push(has_rows(info, &table, &string(relation)?, &items_of(&inside), &string(&op)?, int_of(&count)?)?);
        }
        ("withCount" | "withExists", given) if model_info.is_some() && !given.is_empty() => {
            let info = model_info.ok_or("a query without its model")?;
            for (relation, function) in relations_named(given) {
                let named = string(&relation)?;
                let path = named.split_once(" as ").map_or(named.as_str(), |(path, _)| path);
                let (first, rest) = path.split_once('.').map_or((path, None), |(first, rest)| (first, Some(rest)));
                let inside: Vec<Value> = Some(function).filter(|function| *function != Null).into_iter().collect();
                let asked = match without_parent(info, first)? {
                    Some(every) => asked_of(&every, rest, &inside, &[])?,
                    None => list![rest.map_or(Null, text), make_list(inside), list![]],
                };
                conditions.push(list![list![name, relation, asked], COUNTS, Null]);
            }
        }
        ("with", given) => {
            for (relation, function) in relations_named(given) {
                let relation = string(&relation)?;
                if matches!(function, Callback(_)) {
                    conditions.push(list![list![relation, function], LOADS, Null]);
                    continue;
                }
                conditions.push(list![relation.as_str(), LOADS, Null]);
            }
        }
        // Of a relation that with() loads by this name or by that of another one below it, only PHP knows which it was.
        ("without", given @ [_, ..]) => {
            for (relation, _) in relations_named(given) {
                let relation = string(&relation)?;
                let named = |loads: &Value| match loads {
                    Array(parts) => parts.first().is_some_and(|(_, name)| *name == text(&relation)),
                    name => *name == text(&relation),
                };
                if relation.contains(['.', ':']) || notes_of(&conditions, LOADS).iter().any(named) {
                    return Err(format!("needs PHP (->without({relation:?}) of a query that loads it)").into());
                }
            }
        }
        // The pivot of the relation that the query comes from.
        ("wherePivot" | "wherePivotIn" | "wherePivotNotIn" | "wherePivotNull" | "wherePivotNotNull", given) => {
            let (_, own, related_key, rows) = pivot_of(&conditions)?;
            let rows = query_method(&rows, &name.replace("Pivot", ""), given)?;
            let ids = query_method(&rows, "select", &[text(related_key)])?;
            #[cfg(not(php_application))]
            let ids = super::connections::named(&ids)?;
            conditions.push(condition_of(&text(own), "in", ids));
            conditions.push(list![name, PIVOT_ASKED, Null]);
        }
        ("join" | "leftJoin", [other, first, middle @ .., second]) if middle.len() <= 1 && middle.iter().all(|op| *op == text("=")) && matches!((other, first, second), (Text(_), Text(_), Text(_))) => {
            conditions.push(list![list![other.clone(), first.clone(), second.clone(), name], JOIN, Null]);
            // Each side is a column of the tables joined so far.
            from_sql(&table, &conditions)?;
        }
        ("select" | "addSelect", given) => {
            let columns: Vec<Value> = given.iter().flat_map(|given| if let Array(items) = given { items.iter().map(|(_, item)| item.clone()).collect() } else { vec![given.clone()] }).collect();
            if name == "select" {
                conditions.retain(|condition| note_of(condition, COLUMNS).is_none() && note_of(condition, SELECT).is_none());
            }
            for column in columns {
                if let Some(sql) = super::language::sql_of(&column)? {
                    conditions.push(list![sql, SELECT, list![]]);
                    continue;
                }
                let mut column = string(&column)?;
                if notes_of(&conditions, JOIN).is_empty() && !called.is_empty() {
                    column = column.strip_prefix(&format!("{called}.")).unwrap_or(&column).to_owned();
                }
                if table.is_empty() {
                    // from() says of which table it is.
                } else if notes_of(&conditions, JOIN).is_empty() {
                    if column != "*" && !table_columns(&table)?.contains(&column) {
                        return Err(format!("->{name}() of {column}").into());
                    }
                } else {
                    selected_sql(&table, &conditions, &column)?;
                }
                conditions.push(list![column, COLUMNS, Null]);
            }
        }
        ("get" | "first" | "firstOrFail" | "sole", [columns @ (Text(_) | Array(_))]) => {
            // The columns of a select() stay over these.
            let chosen = conditions.iter().any(|condition| note_of(condition, COLUMNS).is_some() || note_of(condition, SELECT).is_some());
            let query = query_with(class.clone(), &table, conditions, orders, limit);
            let query = if chosen { query } else { query_method(&query, "select", std::slice::from_ref(columns))? };
            return query_method(&query, name, &[]);
        }
        ("find" | "findOrFail", [id, columns @ Array(_)]) => {
            return query_method(&query_method(query, "select", std::slice::from_ref(columns))?, name, std::slice::from_ref(id));
        }
        ("get" | "all", []) => return Ok(make_list(events::retrieved(rows(&conditions, &orders, &limit)?)?)),
        ("first" | "firstOrFail" | "sole", []) => {
            let found = events::retrieved(rows(&conditions, &orders, &Int(if name == "sole" { 2 } else { 1 }))?)?;
            if found.len() > 1 {
                return Err(Box::new(Failed(format!("MultipleRecordsFoundException: 2 or more rows of {table} match sole()"))));
            }
            return match found.into_iter().next() {
                Some(row) => Ok(row),
                None if name == "first" => Ok(Null),
                None => Err(missing(Vec::new())),
            };
        }
        ("firstWhere", [_, _, ..]) => {
            let query = query_with(class.clone(), &table, conditions, orders, limit);
            return query_method(&query_method(&query, "where", args)?, "first", &[]);
        }
        ("find" | "findOrFail", [Array(ids)]) => {
            conditions.push(condition_of(&text(key_column(model_info)?), "in", Array(ids.clone())));
            let found = events::retrieved(rows(&conditions, &orders, &limit)?)?;
            let wanted = ids.iter().map(|(_, id)| string(&plain(id)?)).collect::<Result<std::collections::BTreeSet<_>>>()?;
            if name == "findOrFail" && found.len() < wanted.len() {
                let info = model_info.ok_or("the key of a table")?;
                let has = found.iter().map(|row| string(&attribute(row, key_name(info)?)?)).collect::<Result<Vec<_>>>()?;
                let missed = ids.iter().filter(|(_, id)| !string(&plain(id).unwrap_or(Null)).is_ok_and(|id| has.contains(&id)));
                return Err(missing(missed.map(|(_, id)| id.clone()).collect()));
            }
            return Ok(make_list(found));
        }
        ("find" | "findOrFail", [id]) => {
            conditions.push(condition_of(&text(key_column(model_info)?), "=", id.clone()));
            return match events::retrieved(rows(&conditions, &orders, &Int(1))?)?.into_iter().next() {
                Some(row) => Ok(row),
                None if name == "find" => Ok(Null),
                None => Err(missing(vec![id.clone()])),
            };
        }
        ("update", [Array(changes)]) => {
            if limit != Null {
                return Err("needs PHP (an update of a query with a limit)".into());
            }
            let mut changes = changes.clone();
            if let Some((info, updated)) = model_info.and_then(|info| Some((info, info.updated_at?))).filter(|(_, updated)| !changes.iter().any(|(column, _)| *column == text(updated))) {
                changes.push((text(updated), super::cast_set(info, updated, text(&now()), &[])?));
            }
            return Ok(Int(update_rows(&table, &changes, &conditions)?));
        }
        ("increment" | "decrement", [column @ Text(_), rest @ ..]) if matches!(rest, [] | [Int(_) | Float(_)] | [Int(_) | Float(_), Array(_)]) => {
            let by = string(rest.first().unwrap_or(&Int(1)))?;
            let sql = format!("{} {} {by}", quoted(&string(column)?)?, if name == "increment" { "+" } else { "-" });
            let mut changes = vec![(column.clone(), super::object(super::language::EXPRESSION, vec![("value".into(), text(&sql))]))];
            changes.extend(array_items(rest.get(1).cloned().unwrap_or(list![])));
            return query_method(query, "update", &[Array(changes)]);
        }
        // The first row that has these columns, or a new one with all of them.
        ("updateOrInsert", [Array(attributes), rest @ ..]) if matches!(rest, [] | [Array(_)]) => {
            let query = query_method(query, "where", &args[..1])?;
            let values = array_items(rest.first().cloned().unwrap_or(list![]));
            return match query_method(&query, "count", &[])? {
                Int(0) => {
                    let mut row = attributes.clone();
                    for (column, value) in values {
                        match row.iter_mut().find(|(known, _)| *known == column) {
                            Some(entry) => entry.1 = value,
                            None => row.push((column, value)),
                        }
                    }
                    query_method(&query, "insert", &[Array(row)])
                }
                _ if values.is_empty() => Ok(Bool(true)),
                Int(1) => Ok(Bool(query_method(&query, "update", &[Array(values)])? != Int(0))),
                _ => Err("needs PHP (->updateOrInsert() with more than one row to update: it changes any of them)".into()),
            };
        }
        ("delete" | "forceDelete", []) => {
            if limit != Null {
                return Err("needs PHP (a delete of a query with a limit)".into());
            }
            if let Some(info) = model_info.filter(|info| name == "delete" && soft_deletes(info)) {
                return Ok(Int(update_rows(&table, &soft_deleted(info), &conditions)?));
            }
            return Ok(Int(delete_rows(&table, &conditions)?));
        }
        ("insert", [Array(given)]) if !given.is_empty() => {
            let many = given.iter().all(|(_, row)| matches!(row, Array(_)));
            let several: Vec<Vec<(Value, Value)>> = if many { given.iter().map(|(_, row)| array_items(row.clone())).collect() } else { vec![given.clone()] };
            insert_as("INSERT INTO", &table, &several.iter().map(Vec::as_slice).collect::<Vec<_>>(), "")?;
            return Ok(Bool(true));
        }
        // How many rows went in: those that a unique index refuses are left out without a word.
        ("insertOrIgnore", [Array(given)]) if given.is_empty() => return Ok(Int(0)),
        ("insertOrIgnore", [Array(given)]) => {
            let many = given.iter().all(|(_, row)| matches!(row, Array(_)));
            let several: Vec<Vec<(Value, Value)>> = if many { given.iter().map(|(_, row)| array_items(row.clone())).collect() } else { vec![given.clone()] };
            return Ok(Int(insert_or_ignore(&table, &several.iter().map(Vec::as_slice).collect::<Vec<_>>())?));
        }
        ("insertUsing" | "insertOrIgnoreUsing", [Array(columns), from]) => return Ok(Int(insert_using(&table, columns, from, name == "insertOrIgnoreUsing")?)),
        ("upsert", [Array(_), _] | [Array(_), _, Array(_) | Null]) if made_here()? && !gives_a_place(&conditions) => return upsert(&table, model_info, args),
        ("firstOr", [columns @ .., otherwise @ Callback(_)]) if columns.len() <= 1 => {
            let found = query_method(query, "first", columns)?;
            return if found == Null { invoke(otherwise, Vec::new()) } else { Ok(found) };
        }
        // Through a relation: the columns of its owner, its row, and the one of the pivot of many to many.
        ("save" | "saveQuietly", [child, rest @ ..]) if gives_a_place(&conditions) && model(child).is_some() => {
            super::fill(child, &owned(&conditions))?;
            let written = save_as_its_own(child, name == "save")?;
            if let Some((parent, relation)) = pivot_relation(&conditions) {
                pivot(&parent, &relation, "attach", &[std::slice::from_ref(child), rest].concat())?;
            } else if !written {
                return Ok(Bool(false));
            }
            return Ok(child.clone());
        }
        ("saveMany" | "saveManyQuietly", [children @ Array(_), rest @ ..]) if gives_a_place(&conditions) => {
            let more = array_items(rest.first().cloned().unwrap_or(Null));
            for (at, child) in array_items(children.clone()) {
                let own = more.iter().find(|(key, _)| *key == at).map(|(_, own)| own.clone());
                let given: Vec<Value> = std::iter::once(child).chain(own).collect();
                query_method(query, if name == "saveMany" { "save" } else { "saveQuietly" }, &given)?;
            }
            return Ok(children.clone());
        }
        ("createMany", [records @ Array(_)]) if gives_a_place(&conditions) => {
            let made = array_items(records.clone()).into_iter().map(|(_, record)| query_method(query, "create", &[record]));
            return Ok(make_list(made.collect::<Result<Vec<_>>>()?));
        }
        ("create" | "forceCreate", [Array(attributes)]) if model_info.is_some() => {
            let given = if name == "create" { assignable(info(&string(&class)?)?, attributes.clone())? } else { attributes.clone() };
            let row = [given, owned(&conditions)].concat();
            let made = insert_model(&string(&class)?, false, Vec::new(), row)?;
            // Through a relation of many to many, its row of the pivot too.
            if let Some((parent, relation)) = pivot_relation(&conditions) {
                pivot(&parent, &relation, "attach", std::slice::from_ref(&made))?;
            }
            return Ok(made);
        }
        ("make" | "newModelInstance", given @ ([] | [Array(_)])) if model_info.is_some() => {
            let given = assignable(info(&string(&class)?)?, given.first().map(|given| array_items(given.clone())).unwrap_or_default())?;
            let row = [given, owned(&conditions)].concat().iter().map(|(column, value)| Ok((string(column)?, value.clone()))).collect::<Result<_>>()?;
            return super::unsaved(model_info.ok_or("a query without its model")?, row);
        }
        // A row, or the one that is there already when a unique index refuses it.
        ("createOrFirst", [Array(attributes), rest @ ..]) if model_info.is_some() && rest.len() <= 1 && made_here()? => {
            let given = [attributes.clone(), array_items(rest.first().cloned().unwrap_or(Null))].concat();
            let row = [assignable(info(&string(&class)?)?, given)?, owned(&conditions)].concat();
            let error = match atomically(|| insert_model(&string(&class)?, false, Vec::new(), row)) {
                Err(error) if error.downcast_ref::<ServiceException>().and_then(super::thrown_class).as_deref() == Some(UNIQUE) => error,
                made => return made,
            };
            for (column, value) in attributes {
                conditions.push(condition_of(column, "=", value.clone()));
            }
            return rows(&conditions, &orders, &Int(1))?.into_iter().next().ok_or(error);
        }
        ("firstOrCreate" | "updateOrCreate" | "firstOrNew", [Array(attributes), rest @ ..]) if model_info.is_some() && rest.len() <= 1 => {
            for (column, value) in attributes {
                conditions.push(condition_of(column, "=", value.clone()));
            }
            let values = array_items(rest.first().cloned().unwrap_or(Null));
            if let Some(found) = events::retrieved(rows(&conditions, &orders, &Int(1))?)?.into_iter().next() {
                if name == "updateOrCreate" {
                    super::fill(&found, &values)?;
                    save_as_its_own(&found, true)?;
                }
                return Ok(found);
            }
            let given = assignable(info(&string(&class)?)?, [attributes.clone(), values].concat())?;
            let row = [given, owned(&conditions)].concat();
            if name == "firstOrNew" {
                let row = row.iter().map(|(column, value)| Ok((string(column)?, value.clone()))).collect::<Result<_>>()?;
                return super::unsaved(model_info.ok_or("a query without its model")?, row);
            }
            return insert_model(&string(&class)?, false, Vec::new(), row);
        }
        // Read one by one, or in parts: the rows are those of get() as long as one part has them all.
        ("lazy" | "lazyById" | "cursor", given) if given.len() <= 1 => {
            let query = if name == "lazyById" { query_method(query, "orderBy", &[text(model_info.map_or("id", |info| info.key))])? } else { query.clone() };
            let found = query_method(&query, "get", &[])?;
            let (count, size) = (array_items(found.clone()).len() as i64, given.first().map_or(Ok(1000), int_of)?);
            if name != "cursor" && count > size {
                return Err(format!("needs PHP (->{name}() of {count} rows, in parts of {size})").into());
            }
            return Ok(found);
        }
        // Conditions and orders that the evaluator above keeps in the query.
        ("whereKey" | "whereNull" | "whereNotNull" | "whereIn" | "whereNotIn" | "orderBy" | "orderByDesc" | "latest" | "oldest" | "limit" | "take" | "toBase", _) => {
            return super::query_method(query, name, args);
        }
        // Relations are read when the test asks for them.
        ("load", given) if relations_named(given).iter().all(|(_, function)| *function == Null) => {}
        ("tap", [function @ Callback(_)]) => return invoke_on(function, query.clone()),
        _ => {
            if let Some(info) = model_info {
                let scope = format!("scope:{name}");
                if let Some(made) = scoped(info, &scope, query, args)? {
                    let sides = |conditions: &[Value]| conditions.iter().filter(|condition| note_of(condition, ANY).is_some()).count();
                    // Laravel groups what a scope with an orWhere() asks for.
                    if sides(&query_parts(&made)?.2) > sides(&conditions) && !conditions.is_empty() {
                        let alone = query_with(class.clone(), &table, Vec::new(), orders, limit);
                        let (_, _, inside, orders, limit) = query_parts(&scoped(info, &scope, &alone, args)?.ok_or("a scope")?)?;
                        let (notes, inside): (Vec<Value>, Vec<Value>) = inside.into_iter().partition(is_note);
                        conditions.push(list![make_list(inside), ALL, Null]);
                        conditions.extend(notes);
                        return Ok(query_with(class, &table, conditions, orders, limit));
                    }
                    return Ok(made);
                }
            }
            if let Some(asked) = where_named(&table, name, args)? {
                return asked.iter().try_fold(query.clone(), |query, pair| super::query_method(&query, "where", pair));
            }
            // PHP finds a method whatever the case of its letters is.
            if name.starts_with(|letter: char| letter.is_ascii_uppercase()) {
                return query_method(query, &format!("{}{}", name[..1].to_ascii_lowercase(), &name[1..]), args);
            }
            return Err(format!("->{name}() of a query").into());
        }
    }
    Ok(query_with(class, &table, conditions, orders, limit))
}

// --- What a query keeps besides its conditions, in their place ------------------------

/// SQL of the test or of a relation, with its values.
const RAW: &str = "raw sql";
/// The rows that have so many of a relation.
const HAS: &str = "has rows";
/// The same, by the columns that join both tables.
const JOINED_ROWS: &str = "has joined rows";
/// The relation of many to many that a query comes from.
const PIVOT: &str = "through a pivot";
/// `wherePivot()`: which rows of the pivot detach() and sync() change too.
const PIVOT_ASKED: &str = "asks the pivot";
/// Another query that finds, or not, a row for each one of this.
const EXISTS: &str = "exists";
const NOT_EXISTS: &str = "doesn't exist";
const COUNTS: &str = "counts a relation";
const COLUMNS: &str = "reads the column";
const SELECT: &str = "selects sql";
const LOADS: &str = "loads the relation";
/// A column that a relation gives to the rows made through it, with its value.
const OWNED: &str = "gives the column";
/// Another table, by the equal columns of a join().
const JOIN: &str = "joins the table";
/// `distinct()`: each row that it finds once.
const DISTINCT: &str = "distinct";
/// `hasManyThrough()`: the key of the parent, which Laravel gives to each row beside its own columns.
const THROUGH: &str = "comes through a table from";
/// A column of `groupBy()`, and the SQL of a `havingRaw()` with its values. They are none of `NOTES`, whose readers leave
/// them out.
const GROUP: &str = "groups by the column";
const HAVING: &str = "keeps the groups";

/// Whether it says which rows are one, or which of those stay.
fn groups(condition: &Value) -> bool {
    note_of(condition, GROUP).is_some() || note_of(condition, HAVING).is_some()
}

/// What a query of groups does here as Laravel does. Its count() is that of its first group, and an update takes every row.
const KEEP_THE_GROUPS: [&str; 27] = [
    "groupBy", "havingRaw", "selectRaw", "select", "addSelect", "where", "whereIn", "whereNotIn", "whereNull", "whereNotNull", "whereRaw", "orderBy", "orderByDesc",
    "orderByRaw", "join", "leftJoin", "when", "unless", "tap", "get", "pluck", "toBase", "whereDate", "whereBetween", "limit", "take", "first",
];
/// `from('readings as others')`: the name that the query gives to its own table.
const ALIAS: &str = "calls its table";
/// How many of the first rows it leaves out.
const OFFSET: &str = "leaves out the first";
/// A relation of many to many with a row attached twice, which its keys find once.
const REPEATED: &str = "has a row attached twice";
/// Those that say nothing of which rows.
const NOTES: [&str; 13] = [PIVOT, PIVOT_ASKED, COUNTS, COLUMNS, SELECT, LOADS, OWNED, JOIN, DISTINCT, THROUGH, ALIAS, OFFSET, REPEATED];

/// The name of a query's own table inside it.
fn called(table: &str, conditions: &[Value]) -> String {
    notes_of(conditions, ALIAS).last().and_then(|name| string(name).ok()).unwrap_or_else(|| table.to_owned())
}

/// The query that Laravel gives to the function of a `whereIn()` or a `whereExists()`: it has no table yet.
fn without_table() -> Value {
    query_with(Null, "", Vec::new(), Vec::new(), Null)
}

/// The condition of `whereHasMorph()`, which says the types, each with the rows that its model finds.
fn of_types(own: &ModelInfo, relation: &str, types: &[Value], inside: &[Value], op: &str) -> Result<Value> {
    if morph_to(own, relation).is_none() {
        return Err(format!("needs PHP (a condition on the relation {relation} of {}, which is no morphTo())", short(own.class)).into());
    }
    let mut owners = Vec::new();
    for of in types {
        let related = string(of).and_then(|of| info(&of)).ok().filter(|related| beside(related.table).is_some());
        let related = related.ok_or_else(|| format!("needs PHP (a condition on the relation {relation} with the type {})", shown(of)))?;
        owners.push((morph_name(related.class)?.to_owned(), related));
    }
    if owners.is_empty() {
        return Err(format!("needs PHP (a condition on the relation {relation} without a type)").into());
    }
    Ok(any_of(of_owners(own, relation, owners, None, inside, &[], (op, 1))?))
}

/// In a group of its own: a condition after it is of all of them.
fn any_of(sides: Vec<Value>) -> Value {
    list![list![list![make_list(sides), ANY, Null]], ALL, Null]
}

/// What is the same of a relation with a row attached twice as of its keys: one row, or none of them.
fn reads_once(class: &Value, name: &str, args: &[Value]) -> bool {
    match name {
        "find" | "findOrFail" => !matches!(args.first(), Some(Array(_))),
        "exists" | "doesntExist" | "first" | "firstOrFail" | "firstWhere" | "firstOr" | "firstOrCreate" | "firstOrNew" | "updateOrCreate" | "createOrFirst" | "value" | "valueOrFail" | "max" | "min" => true,
        "create" | "forceCreate" | "createMany" | "make" | "newModelInstance" | "save" | "saveQuietly" | "saveMany" | "saveManyQuietly" | "update" | "increment" | "decrement" | "delete" | "forceDelete" => true,
        "has" | "doesntHave" | "with" | "withCount" | "withExists" | "load" | "select" | "addSelect" | "selectRaw" | "distinct" | "limit" | "take" | "orderBy" | "orderByDesc" | "orderByRaw" | "latest" | "oldest" | "reorder" | "inRandomOrder" => true,
        "withTrashed" | "onlyTrashed" | "withoutTrashed" | "withoutGlobalScope" | "withoutGlobalScopes" | "withoutEagerLoads" | "lockForUpdate" | "sharedLock" | "useWritePdo" | "dontCache" | "doNotCache" => true,
        "when" | "unless" | "tap" | "clone" | "newQuery" | "query" | "getQuery" | "toBase" | "getModel" => true,
        _ => name.starts_with("where") || name.starts_with("orWhere") || crate::factories::SCOPES.iter().any(|(of, scope, _)| text(of) == *class && scope.strip_prefix("scope:") == Some(name)),
    }
}

/// What a query does with its joined tables as Laravel does. An update or a delete would leave them out.
const KEEP_A_JOIN: [&str; 23] = [
    "join", "leftJoin", "where", "whereIn", "whereNotIn", "whereNull", "whereNotNull", "whereKey", "orderBy", "orderByDesc", "limit", "take", "select",
    "addSelect", "when", "unless", "tap", "get", "first", "firstOrFail", "sole", "count", "pluck",
];

/// The joined table that a condition is of, and its column there. None: it is of the query's own table.
fn joined_with(table: &str, conditions: &[Value], column: &str) -> Result<Option<(String, String)>> {
    let joined: Vec<String> = joins(conditions)?.into_iter().map(|(table, ..)| table).collect();
    if joined.is_empty() {
        return Ok(None);
    }
    if let Some((of, column)) = column.rsplit_once('.') {
        return Ok(joined.into_iter().find(|known| known == of).map(|of| (of, column.to_owned())));
    }
    if table_columns(table)?.iter().any(|name| name == column) {
        return Ok(None);
    }
    let mut owners = Vec::new();
    for known in joined {
        if table_columns(&known)?.iter().any(|name| name == column) {
            owners.push(known);
        }
    }
    match owners.len() {
        0 => Ok(None),
        1 => Ok(owners.pop().map(|of| (of, column.to_owned()))),
        _ => Err(Box::new(Failed(format!("column reference \"{column}\" is ambiguous")))),
    }
}

/// The joins of a query: the table, both columns, and whether the rows without one stay. A condition of a query with a
/// join is of its own table or of one of these.
fn joins(conditions: &[Value]) -> Result<Vec<(String, String, String, bool)>> {
    let mut joins = Vec::new();
    for join in notes_of(conditions, JOIN) {
        let parts = items_of(&join).iter().map(string).collect::<Result<Vec<_>>>()?;
        let [table, first, second, kind] = parts.as_slice() else { return Err("a join".into()) };
        joins.push((table.clone(), first.clone(), second.clone(), kind == "leftJoin"));
    }
    if !joins.is_empty() {
        for condition in conditions.iter().filter(|condition| !is_note(condition)) {
            let Some(Text(column)) = items_of(condition).first().cloned() else { return Err("a query with a join and a condition of several".into()) };
            let column = String::from_utf8_lossy(&column).into_owned();
            let column = column.rsplit_once('.').map_or(column.as_str(), |(_, column)| column);
            if scope_of(condition).is_some() || column.contains(|letter: char| !letter.is_alphanumeric() && letter != '_') {
                return Err(format!("the condition {column} of a query with a join").into());
            }
        }
    }
    Ok(joins)
}

/// A column as the query names it, in the SQL where its own table is `t`: without a table, of the only one that has it.
fn column_sql(table: &str, conditions: &[Value], column: &str) -> Result<String> {
    let joined: Vec<String> = joins(conditions)?.into_iter().map(|(table, ..)| table).collect();
    if joined.is_empty() {
        // It may be named with its table, which is `t` here.
        let own = column.strip_prefix(table).and_then(|rest| rest.strip_prefix('.')).unwrap_or(column);
        return Ok(format!("t.{}", quoted(own)?));
    }
    let named = |of: &str, column: &str| Ok(format!("{}.{}", if of == table { "t".to_owned() } else { quoted(of)? }, quoted(column)?));
    let tables = || std::iter::once(table).chain(joined.iter().map(String::as_str));
    if let Some((of, column)) = column.rsplit_once('.') {
        return if tables().any(|known| known == of) { named(of, column) } else { Err(format!("the column {of}.{column} of a table that the query doesn't join").into()) };
    }
    let mut owners = Vec::new();
    for known in tables() {
        if table_columns(known)?.iter().any(|name| name == column) {
            owners.push(known);
        }
    }
    match owners.as_slice() {
        [owner] => named(owner, column),
        [] => Err(Box::new(Failed(format!("no table of the query has the column {column}")))),
        _ => Err(Box::new(Failed(format!("column reference \"{column}\" is ambiguous")))),
    }
}

/// What a query reads from: its table as `t`, and those it joins by their names.
fn from_sql(table: &str, conditions: &[Value]) -> Result<String> {
    let mut sql = format!("{} AS t", quoted(table)?);
    for (other, first, second, stays) in joins(conditions)? {
        if other == table || other.contains(' ') {
            return Err(format!("needs PHP (->join() of {other})").into());
        }
        sql.push_str(&format!(
            " {} {} ON {} = {}",
            if stays { "LEFT JOIN" } else { "INNER JOIN" },
            quoted(&other)?,
            column_sql(table, conditions, &first)?,
            column_sql(table, conditions, &second)?
        ));
    }
    Ok(sql)
}

/// The first part of a condition of this kind.
fn note_of(condition: &Value, kind: &str) -> Option<Value> {
    let Array(parts) = condition else { return None };
    match parts.as_slice() {
        [(_, first), (_, op), _] if *op == text(kind) => Some(first.clone()),
        _ => None,
    }
}

fn notes_of(conditions: &[Value], kind: &str) -> Vec<Value> {
    conditions.iter().filter_map(|condition| note_of(condition, kind)).collect()
}

fn is_note(condition: &Value) -> bool {
    NOTES.iter().any(|note| note_of(condition, note).is_some())
}

/// `'members'`, `['members', 'labels']` or `['members' => fn ($query) => ...]`: each relation and its function.
fn relations_named(given: &[Value]) -> Vec<(Value, Value)> {
    given
        .iter()
        .flat_map(|given| match given {
            Array(items) => items.iter().map(|(key, item)| if matches!(key, Text(_)) { (key.clone(), item.clone()) } else { (item.clone(), Null) }).collect(),
            Callback(_) => Vec::new(),
            one => vec![(one.clone(), Null)],
        })
        .collect()
}

/// `->load(['posts' => fn ($query) => $query->where(...)])`: the relation has only what the function leaves.
fn load_only(value: &Value, relation: &str, function: &Value) -> Result<()> {
    let class = model(value).ok_or("expected a model")?.class;
    let known = || format!("needs PHP (the relation {relation} of {}, loaded with a function)", short(&class));
    if relation.contains(['.', ':', ' ']) {
        return Err(known().into());
    }
    let query = invoke_on(function, relation_query(value, relation)?.ok_or_else(known)?)?;
    read_relation(value, relation, &query).map(drop)
}

/// What the query of a relation finds, which the model keeps: the next read is the same, whatever was written meanwhile.
fn read_relation(value: &Value, relation: &str, query: &Value) -> Result<Value> {
    let one = relation_is_one(&model(value).ok_or("expected a model")?.class, relation);
    let mut read = query_method(query, if one { "first" } else { "get" }, &[])?;
    if read == Null {
        read = fallback(value, relation)?;
    }
    events::relate(value, relation, read.clone(), !one);
    Ok(read)
}

/// `issue.product`, `issue:id,title`: the relation of this model, unless it has it, and then the one of each that it finds.
/// A relation that can't be read here is only noted: who reads it gets why.
fn read_now(value: &Value, path: &str) -> Result<()> {
    let (first, rest) = path.split_once('.').map_or((path, None), |(first, rest)| (first, Some(rest)));
    let first = first.split(':').next().unwrap_or(first);
    let found = match events::relation(value, first) {
        Some(known) => known,
        None => {
            let is_unowned = is_unowned(&model(value).ok_or("expected a model")?, first);
            let read = relation_query(value, first).ok().flatten().filter(|_| !is_unowned).map(|query| read_relation(value, first, &query));
            let Some(Ok(read)) = read else {
                events::load(value, first);
                return Ok(());
            };
            read
        }
    };
    let Some(rest) = rest else { return Ok(()) };
    let models = if let Array(_) = found { items_of(&found) } else { vec![found] };
    models.iter().filter(|one| model(one).is_some()).try_for_each(|one| read_now(one, rest))
}

/// What a relation of one is when it finds no model: null, or the one that its `withDefault()` makes, which is not saved.
fn fallback(owner: &Value, relation: &str) -> Result<Value> {
    let class = model(owner).ok_or("expected a model")?.class;
    let Some((_, _, foreign, local, json)) = crate::app_facts::FALLBACKS.iter().find(|(own, name, ..)| *own == class && *name == relation) else { return Ok(Null) };
    let Some(Array(given)) = parse_json(json.as_bytes()).filter(|_| !json.is_empty()) else {
        return Err(format!("needs PHP (the default of the relation {relation} of {})", short(&class)).into());
    };
    let mut attributes = Vec::new();
    if !foreign.is_empty() {
        attributes.push(((*foreign).to_owned(), attribute(owner, local)?));
    }
    if let Some((_, _, _, kind, named, ..)) = morph(&class, relation) {
        attributes.push(((*kind).to_owned(), text(named)));
    }
    for (column, value) in given {
        attributes.push((string(&column)?, value));
    }
    super::unsaved(info(related_class(info(&class)?, relation)?)?, attributes)
}

/// A value inside SQL. The database reads a text there as whatever it is compared with, as it does for PHP's PDO.
fn literal(value: &Value) -> Result<String> {
    Ok(match plain(value)? {
        Null => "NULL".to_owned(),
        // Without a type on PostgreSQL, as PDO's: it is good for a boolean, for a text and for a number.
        Bool(value) => if driver()? == Driver::Postgres { format!("'{}'", i32::from(value)) } else { i32::from(value).to_string() },
        Int(value) => value.to_string(),
        value => {
            let value = string(&value)?.replace('\'', "''");
            format!("'{}'", if mysql()? { value.replace('\\', "\\\\") } else { value })
        }
    })
}

/// SQL of PHP with its values, for the table that the evaluator calls `t`.
fn raw_sql(table: &str, sql: &str, values: &Value) -> Result<String> {
    let mut values = if let Array(items) = values { items.iter().map(|(_, item)| item.clone()).collect::<Vec<_>>() } else { vec![values.clone()] }.into_iter();
    // The query of a relation names its own tables.
    let nested = sql.starts_with("t.");
    let mut out = String::new();
    let mut rest = sql;
    while let Some(letter) = rest.chars().next() {
        let word = |letter: char| letter.is_alphanumeric() || letter == '_';
        let before = out.chars().last();
        if !nested && !before.is_some_and(|letter| word(letter) || letter == '.') {
            let own = [format!("{table}."), format!("\"{table}\"."), format!("`{table}`.")].into_iter().find(|own| rest.starts_with(own.as_str()));
            if let Some(own) = own {
                out.push_str("t.");
                rest = &rest[own.len()..];
                continue;
            }
        }
        match letter {
            '\'' | '"' | '`' => {
                let end = rest[1..].find(letter).map(|end| end + 2).ok_or("SQL with an unclosed quote")?;
                out.push_str(&if letter == '"' && nested && mysql()? { rest[..end].replace('"', "`") } else { rest[..end].to_owned() });
                rest = &rest[end..];
            }
            // `??` is the operator `?` of PostgreSQL.
            '?' if rest.starts_with("??") => {
                out.push('?');
                rest = &rest[2..];
            }
            '?' => {
                out.push_str(&literal(&values.next().ok_or("SQL with more marks than values")?)?);
                rest = &rest[1..];
            }
            letter => {
                out.push(letter);
                rest = &rest[letter.len_utf8()..];
            }
        }
    }
    Ok(out)
}

/// The rows that distinct() leaves, which the database tells apart: with the columns that the query selects, or else these.
fn distinct_rows(table: &str, conditions: &[Value], usual: &[String], orders: &[Value]) -> Result<Vec<Vec<(String, Value)>>> {
    let mut conditions = conditions.to_vec();
    let is_raw = !notes_of(&conditions, SELECT).is_empty();
    if !is_raw && notes_of(&conditions, COLUMNS).is_empty() {
        conditions.extend(usual.iter().map(|column| list![column.as_str(), COLUMNS, Null]));
    }
    let names = notes_of(&conditions, COLUMNS).iter().map(string).collect::<Result<Vec<_>>>()?;
    let has_all = names.iter().any(|name| name == "*");
    let mut binds = Vec::new();
    let filter = where_sql(table, &conditions, &mut binds)?;
    let mut order = String::new();
    for (index, asked) in orders.iter().enumerate() {
        let parts = items_of(asked);
        let (column, direction) = match parts.as_slice() {
            [column, direction @ Text(_)] => (string(column)?, string(direction)?),
            _ => return Err("needs PHP (->distinct() with an order of SQL)".into()),
        };
        if !has_all && !names.contains(&column) {
            return Err(format!("needs PHP (->distinct() with an order by {column}, which the query doesn't select)").into());
        }
        order.push_str(&format!("{}{} {}", if index == 0 { " ORDER BY " } else { ", " }, column_sql(table, &conditions, &column)?, if direction == "desc" { "DESC" } else { "ASC" }));
    }
    if is_raw || !notes_of(&conditions, JOIN).is_empty() {
        return selected(table, &conditions, &format!("{filter}{order}"), binds);
    }
    let every = columns(table)?;
    let mut read: Vec<&ColumnType> = Vec::new();
    for name in &names {
        if name == "*" {
            read = every.iter().collect();
            break;
        }
        let known = every.iter().find(|known| known.name == *name).ok_or_else(|| format!("needs PHP (->distinct() of {name}, which is no column of {table})"))?;
        if !read.iter().any(|column| column.name == *name) {
            read.push(known);
        }
    }
    let mut inside = Vec::new();
    for column in &read {
        let name = quoted(&column.name)?;
        let is_date = cfg!(not(php_application)) && driver()? == Driver::Sqlite && column.kind == Kind::Date;
        inside.push(if is_date { format!("{} AS {name}", day_and_time(&format!("t.{name}"))) } else { format!("t.{name}") });
    }
    let sql = format!("SELECT {} FROM (SELECT DISTINCT {} FROM {} AS t{filter}) AS t{order}", json_object(read.iter().copied())?, inside.join(", "), quoted(table)?);
    json_rows(&sql, binds)?
        .into_iter()
        .map(|row| {
            let Array(found) = row else { return Err("a row that is not an object".into()) };
            let mut row = super::by_name(found)?;
            row.sort_by_key(|(column, _)| read.iter().position(|known| known.name == *column));
            Ok(row)
        })
        .collect()
}

/// A column of select(): `*` is those of every table.
fn selected_sql(table: &str, conditions: &[Value], column: &str) -> Result<String> {
    match column.strip_suffix('*') {
        Some("") => Ok(if notes_of(conditions, JOIN).is_empty() { "t.*" } else { "*" }.to_owned()),
        Some(of) if of.strip_suffix('.') == Some(called(table, conditions).as_str()) => Ok("t.*".to_owned()),
        Some(of) => Ok(format!("{}.*", quoted(of.trim_end_matches('.'))?)),
        None => column_sql(table, conditions, column),
    }
}

/// The SQL of a query until its conditions, with the columns that it names.
fn selection(table: &str, conditions: &[Value]) -> Result<String> {
    if driver()? != Driver::Postgres {
        return Err("->selectRaw() of this database".into());
    }
    let mut columns: Vec<String> = Vec::new();
    for condition in conditions {
        if let Some(column) = note_of(condition, COLUMNS) {
            let column = string(&column)?;
            columns.push(selected_sql(table, conditions, &column)?);
        }
        if let (Some(sql), Array(parts)) = (note_of(condition, SELECT), condition) {
            let (mut sql, name) = (string(&sql)?, called(table, conditions));
            // `row_to_json(r)`: the whole row, unless a column has that name or it may be within a text.
            if name != table && !sql.contains(['\'', '"']) && !table_columns(table)?.contains(&name) {
                sql = sql.replace(&format!("({name},"), "(t,").replace(&format!("({name})"), "(t)");
            }
            columns.push(raw_sql(&name, &sql, &parts[2].1)?);
        }
    }
    if columns.is_empty() {
        // Every column of every table, where a later one of the same name wins.
        return Err("->join() of a query that doesn't select its columns".into());
    }
    let distinct = if notes_of(conditions, DISTINCT).is_empty() { "" } else { "DISTINCT " };
    Ok(format!("SELECT {distinct}{} FROM {}", columns.join(", "), from_sql(table, conditions)?))
}

/// The columns of these rows, each with whether it is a `numeric` of PostgreSQL. None when no column is.
fn decimals(source: &str, rows: &[Value], binds: &[Value]) -> Result<Vec<(String, bool)>> {
    let is_number = |row: &Value| array_items(row.clone()).iter().any(|(_, value)| matches!(value, Int(_) | Float(_)));
    let Some(first) = rows.first().filter(|_| rows.iter().any(is_number)) else { return Ok(Vec::new()) };
    if mysql()? {
        return Ok(Vec::new());
    }
    let names = array_items(first.clone()).iter().map(|(name, _)| string(name)).collect::<Result<Vec<_>>>()?;
    // Two of one name, as those of two tables, can't be asked for by it.
    let count = json_rows(&format!("SELECT count(*)::text FROM (SELECT json_object_keys(row_to_json(found)) FROM (SELECT * FROM ({source}) AS every LIMIT 1) AS found) AS names"), binds.to_vec())?;
    if count != [Int(names.len() as i64)] {
        return Ok(Vec::new());
    }
    let types = names.iter().map(|name| Ok(format!("pg_typeof(found.{0}) = 'numeric'::regtype AS {0}", quoted(name)?))).collect::<Result<Vec<_>>>()?;
    let found = json_rows(&format!("SELECT row_to_json(types)::text FROM (SELECT {} FROM ({source}) AS found LIMIT 1) AS types", types.join(", ")), binds.to_vec())?;
    let columns: Vec<(String, bool)> = found.first().map(|row| array_items(row.clone())).unwrap_or_default().into_iter().map(|(name, is)| Ok((string(&name)?, is.truthy()))).collect::<Result<_>>()?;
    Ok(if columns.iter().any(|(_, is_decimal)| *is_decimal) { columns } else { Vec::new() })
}

/// The rows of the SQL that selectRaw() gives, by the names of its columns.
fn selected(table: &str, conditions: &[Value], tail: &str, binds: Vec<Value>) -> Result<Vec<Vec<(String, Value)>>> {
    let inside = format!("{}{tail}", selection(table, conditions)?);
    // JSON's `2026-01-15T18:45:00+00:00` is PostgreSQL's `2026-01-15 18:45:00+00`, in a column that is a date: a text that
    // looks like one stays as it is.
    let mut kinds: Vec<(String, String)> = Vec::new();
    let mut kind_of = |name: &str| -> Result<String> {
        if let Some((_, kind)) = kinds.iter().find(|(known, _)| known == name) {
            return Ok(kind.clone());
        }
        let read = format!("SELECT to_json(pg_typeof(found.\"{}\")::text)::text FROM ({inside}) AS found LIMIT 1", name.replace('"', "\"\""));
        let kind = string(json_rows(&read, binds.clone())?.first().ok_or("the type of a column")?)?;
        kinds.push((name.to_owned(), kind.clone()));
        Ok(kind)
    };
    let mut rows = Vec::new();
    let mut read = json_rows(&format!("SELECT row_to_json(found)::text FROM ({inside}) AS found"), binds.clone())?;
    // PHP has the digits of a `numeric` as text, such as the sum of a column of big integers, which JSON doesn't say.
    let columns = decimals(&inside, &read, &binds)?;
    if !columns.is_empty() {
        let all = columns.iter().map(|(name, is_decimal)| Ok(format!("found.{}{}", quoted(name)?, if *is_decimal { "::text" } else { "" }))).collect::<Result<Vec<_>>>()?;
        read = json_rows(&format!("SELECT row_to_json(read)::text FROM (SELECT {} FROM ({inside}) AS found) AS read", all.join(", ")), binds.clone())?;
    }
    for row in read {
        let mut found: Vec<(String, Value)> = Vec::new();
        for (name, value) in array_items(row) {
            let name = string(&name)?;
            let value = match value {
                Float(_) | Array(_) => return Err("a column of SQL that is a decimal number or JSON".into()),
                Text(mut date) if date.len() >= 19 && date[10] == b'T' && date[..4].iter().all(u8::is_ascii_digit) && date[4] == b'-' && date[13] == b':' => {
                    let kind = kind_of(&name)?;
                    if kind.starts_with("timestamp") {
                        date[10] = b' ';
                        if kind == "timestamp with time zone" && date.ends_with(b":00") {
                            date.truncate(date.len() - 3);
                        }
                    }
                    Text(date)
                }
                value => value,
            };
            // Of two columns with one name PHP has the last, in the place of the first.
            match found.iter_mut().find(|(known, _)| *known == name) {
                Some(entry) => entry.1 = value,
                None => found.push((name, value)),
            }
        }
        rows.push(found);
    }
    Ok(rows)
}

/// A row as the query gives it: with the relations that it counts and its pivot, and only the columns that it reads.
fn finished(info: Option<&'static ModelInfo>, mut attributes: Vec<(String, Value)>, conditions: &[Value]) -> Result<Value> {
    let mut counts = Vec::new();
    if let Some(info) = info {
        attributes = super::tenancy::opened(info.class, attributes)?;
        for count in notes_of(conditions, COUNTS) {
            let count = items_of(&count);
            let [kind, relation, asked] = count.as_slice() else { return Err("a relation to count".into()) };
            let relation = string(relation)?;
            let (relation, alias) = relation.split_once(" as ").map_or((relation.as_str(), None), |(relation, alias)| (relation, Some(alias.to_owned())));
            let whole = remember(kept(info.class, attributes.clone()));
            let exists = *kind == text("withExists");
            let found = related_count(&whole, relation.split('.').next().unwrap_or(relation), asked, exists)?;
            let alias = alias.unwrap_or_else(|| format!("{}_{}", snake(relation), if exists { "exists" } else { "count" }));
            counts.push((alias, if exists { Bool(found > 0) } else { Int(found) }));
        }
    }
    let mut columns = notes_of(conditions, COLUMNS).iter().map(string).collect::<Result<Vec<_>>>()?;
    if !notes_of(conditions, JOIN).is_empty() {
        // `invoices.number` is the attribute `number`.
        columns = columns.iter().map(|column| column.rsplit('.').next().unwrap_or(column).to_owned()).collect();
    }
    let pivot = match (pivot_relation(conditions), info) {
        (Some((parent, relation)), Some(_)) => pivot_row(&parent, &relation, &attributes)?,
        _ => None,
    };
    if !columns.is_empty() && !columns.iter().any(|column| column == "*") && notes_of(conditions, SELECT).is_empty() {
        attributes.retain(|(column, _)| columns.contains(column));
        attributes.sort_by_key(|(column, _)| columns.iter().position(|known| known == column));
    }
    attributes.extend(counts);
    attributes.extend(notes_of(conditions, THROUGH).into_iter().map(|key| ("laravel_through_key".to_owned(), key)));
    let Some(info) = info else { return Ok(Array(attributes.into_iter().map(|(column, value)| (text(&column), value)).collect())) };
    let made = remember(kept(info.class, attributes));
    if let Some((accessor, pivot)) = pivot {
        STATE.with_borrow_mut(|state| state.pivots.push((made.clone(), accessor, pivot)));
    }
    for relation in notes_of(conditions, LOADS) {
        match &relation {
            Array(parts) => load_only(&made, &string(&parts[0].1)?, &parts[1].1)?,
            relation => read_now(&made, &string(relation)?)?,
        }
    }
    Ok(made)
}

/// `latestMessage` as `latest_message`.
pub(super) fn snake(name: &str) -> String {
    let mut out = String::new();
    for letter in name.chars() {
        if letter.is_ascii_uppercase() && !out.is_empty() {
            out.push('_');
        }
        out.push(letter.to_ascii_lowercase());
    }
    out
}

fn pivot_parts(through: &Value) -> Option<(Value, String)> {
    let Array(parts) = through else { return None };
    let [(_, parent), (_, relation)] = parts.as_slice() else { return None };
    Some((parent.clone(), string(relation).ok()?))
}

/// The pivot's name for a model that a relation gives, and the columns that the relation reads of its row.
fn pivot_row(parent: &Value, relation: &str, attributes: &[(String, Value)]) -> Result<Option<(String, Value)>> {
    let own = info(&model(parent).ok_or("expected a model")?.class)?;
    let Some(joined) = joined(own, relation) else { return Ok(None) };
    let &(_, table, _, related, _, related_key, ..) = joined.0;
    let Some((_, _, accessor, columns, class)) = crate::app_facts::PIVOTS.iter().find(|(owner, name, ..)| *owner == own.class && *name == relation) else { return Ok(None) };
    let Some((_, key)) = attributes.iter().find(|(column, _)| column == related_key) else { return Ok(None) };
    let conditions = of_parent(joined, parent)?.into_iter().chain([list![related, "=", key.clone()]]).collect();
    let query = query_with(Null, table, conditions, Vec::new(), Null);
    let Array(row) = query_method(&query, "first", &[])? else { return Ok(None) };
    let row: Vec<(String, Value)> = super::by_name(row)?.into_iter().filter(|(column, _)| columns.contains(&column.as_str())).collect();
    let pivot = if class.is_empty() {
        object("Illuminate\\Database\\Eloquent\\Relations\\Pivot", row)
    } else {
        remember(kept(class, row))
    };
    Ok(Some(((*accessor).to_owned(), pivot)))
}

/// The table of the pivot that a query comes through, the key of its own rows, their column there and its rows.
fn pivot_of(conditions: &[Value]) -> Result<(&'static str, &'static str, &'static str, Value)> {
    let (parent, relation) = pivot_relation(conditions).ok_or("needs PHP (a condition of a pivot on a query without one)")?;
    let own = info(&model(&parent).ok_or("expected a model")?.class)?;
    let joined = joined(own, &relation).ok_or("a condition of a pivot that is not known")?;
    let &(_, table, _, related, _, related_key, ..) = joined.0;
    Ok((table, related_key, related, query_with(Null, table, of_parent(joined, &parent)?, Vec::new(), Null)))
}

/// The rows of a relation before a parent or the test says which. None for one that only a parent can say.
fn without_parent(own: &ModelInfo, relation: &str) -> Result<Option<Value>> {
    if crate::app_facts::CONSTRAINED.contains(&(own.class, relation)) || morph_to(own, relation).is_some() {
        return Ok(None);
    }
    let Ok(related) = related_class(own, relation).and_then(info) else { return Ok(None) };
    unscoped(own.class, relation, query_of(related)?).map(Some)
}

/// What a function or a condition of the test leaves of a relation, or of the one behind it: `last` is how many that one
/// must have, as an operator and a number, or nothing. What has an orWhere() stays together, as in Laravel. No later
/// change of the query that the function got is of it.
fn asked_of(query: &Value, rest: Option<&str>, inside: &[Value], last: &[Value]) -> Result<Value> {
    let query = match (rest, inside) {
        (Some(rest), [] | [Callback(_)]) => {
            let function = inside.first().cloned().or_else(|| (!last.is_empty()).then_some(Null));
            query_method(query, "whereHas", &std::iter::once(text(rest)).chain(function).chain(last.iter().cloned()).collect::<Vec<_>>())?
        }
        (Some(rest), _) => query_method(query, "whereRelation", &std::iter::once(text(rest)).chain(inside.iter().cloned()).collect::<Vec<_>>())?,
        (None, []) => query.clone(),
        (None, [function @ Callback(_)]) => invoke_on(function, query.clone())?,
        (None, given) => query_method(query, "where", given)?,
    };
    together(query)
}

fn together(query: Value) -> Result<Value> {
    let (class, table, conditions, orders, limit) = query_parts(&query)?;
    if !conditions.iter().any(|condition| note_of(condition, ANY).is_some()) {
        return Ok(query_with(class, &table, conditions, orders, limit));
    }
    let (mut kept, asked): (Vec<Value>, Vec<Value>) = conditions.into_iter().partition(|condition| is_note(condition) || scope_of(condition).is_some());
    kept.push(list![make_list(asked), ALL, Null]);
    Ok(query_with(class, &table, kept, orders, limit))
}

/// The rows of one parent, with what the test asked of those of any: `every` is the relation before it asked.
fn narrowed(query: &Value, every: &Value, asked: &Value) -> Result<Value> {
    let (class, table, conditions, orders, limit) = query_parts(query)?;
    let every = query_parts(every)?.2;
    let (_, _, asked, _, cut) = query_parts(asked)?;
    let mut kept: Vec<Value> = conditions.into_iter().filter(|condition| !every.contains(condition) || asked.contains(condition)).collect();
    kept.extend(asked.into_iter().filter(|condition| !every.contains(condition)));
    Ok(query_with(class, &table, kept, orders, if cut == Null { limit } else { cut }))
}

/// Whether so many are enough.
fn is_enough(found: i64, op: &str, count: i64) -> Result<bool> {
    Ok(match op {
        ">=" => found >= count,
        ">" => found > count,
        "=" => found == count,
        "!=" | "<>" => found != count,
        "<" => found < count,
        "<=" => found <= count,
        other => return Err(format!("->has() with {other}").into()),
    })
}

/// The condition of has() and of those like it. The function of the test runs here once, as in Laravel, and not when the
/// query is read.
fn has_rows(own: &ModelInfo, table: &str, relation: &str, inside: &[Value], op: &str, count: i64) -> Result<Value> {
    let inside: &[Value] = if *inside == [Null] { &[] } else { inside };
    is_enough(0, op, count)?;
    let (first, rest) = relation.split_once('.').map_or((relation, None), |(first, rest)| (first, Some(rest)));
    // The number is of the last relation, and each one before it has any. None at all is of the first.
    let (op, count, last) = if rest.is_some() && (op, count) != ("<", 1) { (">=", 1, vec![text(op), Int(count)]) } else { (op, count, Vec::new()) };
    if let Some(condition) = has_owner(own, table, first, rest, inside, &last, (op, count))? {
        return Ok(condition);
    }
    let asked = match without_parent(own, first)? {
        Some(every) => {
            let asked = asked_of(&every, rest, inside, &last)?;
            if let Some(columns) = joining(own, first, &asked)? {
                return Ok(list![list![columns, shaped(own.class, first, asked, false)?, op, count], JOINED_ROWS, Null]);
            }
            asked
        }
        None => list![rest.map_or(Null, text), make_list(inside.to_vec()), make_list(last)],
    };
    Ok(list![list![own.class, first, asked, op, count], HAS, Null])
}

/// A table as the query around it names it, when one connection has both.
fn beside(table: &str) -> Option<String> {
    #[cfg(not(php_application))]
    return super::connections::beside(table).map(str::to_owned);
    #[cfg(php_application)]
    Some(table.to_owned())
}

/// The columns that join a relation with its model: that of the model, and that of the relation with its own conditions;
/// or those of the pivot. None when its SQL needs the parent, or when its tables are of two connections.
fn joining(own: &ModelInfo, relation: &str, asked: &Value) -> Result<Option<Value>> {
    let needs_parent = crate::app_facts::NESTED.iter().any(|(class, name, ..)| *class == own.class && *name == relation) || crate::app_facts::JSON_KEYS.iter().any(|(class, name, ..)| *class == own.class && *name == relation);
    if needs_parent || beside(&query_parts(asked)?.1).is_none() {
        return Ok(None);
    }
    if let Some((_, _, foreign, local)) = own.children.iter().find(|entry| entry.0 == relation) {
        return Ok(Some(list![*local, *foreign, "", ""]));
    }
    if let Some((_, _, foreign, owner)) = own.parents.iter().find(|entry| entry.0 == relation) {
        return Ok(Some(list![*foreign, *owner, "", ""]));
    }
    if let Some((_, _, _, kind, class, foreign, local)) = morph(own.class, relation) {
        return Ok(Some(list![*local, *foreign, *kind, *class]));
    }
    Ok(joined(own, relation).and_then(|(&(_, table, foreign, related, parent_key, related_key, ..), kind, class)| {
        let table = beside(table)?;
        Some(list![parent_key, foreign, kind, class, table, related, related_key])
    }))
}

/// The condition of has() of a `morphTo()`: Laravel asks it of each class that the table names, and gives its name to the
/// function. None for another relation, and when a class has no model here or is of another connection.
fn has_owner(own: &ModelInfo, table: &str, relation: &str, rest: Option<&str>, inside: &[Value], last: &[Value], (op, count): (&str, i64)) -> Result<Option<Value>> {
    let Some((kind, _)) = morph_to(own, relation) else { return Ok(None) };
    let names = query_method(&query_with(Null, table, vec![list![Null, DISTINCT, Null]], Vec::new(), Null), "pluck", &[text(kind)])?;
    let mut owners = Vec::new();
    for (_, named) in array_items(names).into_iter().filter(|(_, named)| named.truthy()) {
        let named = string(&named)?;
        let class = crate::app_facts::MORPH_CLASSES.iter().find(|(_, morph)| *morph == named).map_or(named.as_str(), |(class, _)| *class);
        let Some(related) = info(class).ok().filter(|related| beside(related.table).is_some()) else { return Ok(None) };
        owners.push((named, related));
    }
    if owners.is_empty() {
        return Ok(Some(list![if is_enough(0, op, count)? { "1 = 1" } else { "1 = 0" }, RAW, list![]]));
    }
    let mut each = of_owners(own, relation, owners, rest, inside, last, (op, count))?;
    if matches!(op, "<" | "!=") && count >= 1 || op == "<=" && count >= 0 || op == "=" && count == 0 {
        each.push(list![kind, "=", Null]);
    }
    Ok(Some(any_of(each)))
}

/// What is asked of a `morphTo()` for each class, by the name that its column has for it. The function of the test gets
/// the class too.
fn of_owners(own: &ModelInfo, relation: &str, owners: Vec<(String, &'static ModelInfo)>, rest: Option<&str>, inside: &[Value], last: &[Value], (op, count): (&str, i64)) -> Result<Vec<Value>> {
    let (kind, id) = morph_to(own, relation).ok_or("a morphTo()")?;
    let mut each = Vec::new();
    for (named, related) in owners {
        let every = unscoped(own.class, relation, query_of(related)?)?;
        let asked = match (rest, inside) {
            (None, [function @ Callback(_)]) => {
                let rows = super::as_object(every);
                invoke(function, vec![rows.clone(), text(related.class)])?;
                together(rows)?
            }
            _ => asked_of(&every, rest, inside, last)?,
        };
        let owner = crate::app_facts::MORPH_OWNERS.iter().find(|(class, name, target, _)| *class == own.class && *name == relation && *target == related.class);
        let columns = list![id, owner.map_or(related.key, |(.., column)| *column), "", ""];
        each.push(list![list![list![kind, "=", named], list![list![columns, shaped(own.class, relation, asked, false)?, op, count], JOINED_ROWS, Null]], ALL, Null]);
    }
    Ok(each)
}

/// The SQL of a has() by the columns that join both tables. Each query calls its own table `t`.
fn related_sql(wanted: &Value, binds: &mut Vec<Value>) -> Result<String> {
    let wanted = items_of(wanted);
    let [columns, asked, op, count] = wanted.as_slice() else { return Err("a relation to have".into()) };
    let (op, count) = (string(op)?, int_of(count)?);
    let (_, table, conditions, _, limit) = query_parts(asked)?;
    // No row comes, not even the one of the count: only asking for none at all is asking for no row.
    if limit == Int(0) {
        return Ok(if op == "<" && count == 1 { "1 = 1" } else { "1 = 0" }.to_owned());
    }
    if !notes_of(&conditions, OFFSET).is_empty() {
        return Err("needs PHP (->skip() in the query of a relation to have)".into());
    }
    let table = beside(&table).ok_or("a relation of another connection")?;
    let columns = items_of(columns).iter().map(string).collect::<Result<Vec<_>>>()?;
    let [local, foreign, kind, class, pivot @ ..] = columns.as_slice() else { return Err("a relation to have".into()) };
    let (local, foreign) = (format!("t.{}", quoted(local)?), format!("t.{}", quoted(foreign)?));
    let is_kind = if kind.is_empty() { String::new() } else { format!(" AND t.{} = {}", quoted(kind)?, literal(&text(class))?) };
    let filter = where_sql(&table, &conditions, binds)?;
    let from = from_sql(&table, &conditions)?;
    let rows = match pivot {
        [pivot, related, key] => format!("{} AS t WHERE {foreign} IS NOT NULL{is_kind} AND t.{} IN (SELECT t.{} FROM {from}{filter})", quoted(pivot)?, quoted(related)?, quoted(key)?),
        _ => format!("{from}{}{foreign} IS NOT NULL{is_kind}", if filter.is_empty() { " WHERE ".to_owned() } else { format!("{filter} AND ") }),
    };
    // A row without any has no key among them.
    let none = is_enough(0, &op, count)?;
    let is_any = if none { matches!((op.as_str(), count), ("<", 1) | ("<=" | "=", 0)) } else { matches!((op.as_str(), count), (">=", 1) | (">" | "!=" | "<>", 0)) };
    let many = if is_any { String::new() } else { format!(" GROUP BY {foreign} HAVING {}(count(*) {op} {count})", if none { "NOT " } else { "" }) };
    Ok(if none { format!("({local} IS NULL OR {local} NOT IN (SELECT {foreign} FROM {rows}{many}))") } else { format!("({local} IS NOT NULL AND {local} IN (SELECT {foreign} FROM {rows}{many}))") })
}

/// How many a model has of a relation that has_rows() or withCount() asked for, or only whether it has `any`.
fn related_count(value: &Value, relation: &str, asked: &Value, any: bool) -> Result<i64> {
    let class = model(value).ok_or("expected a model")?.class;
    // One of many of these can be read, and has() asks in another way.
    if crate::app_facts::CONSTRAINED.contains(&(class.as_str(), relation)) {
        return Err(format!("needs PHP (has() of the relation {relation} of {})", short(&class)).into());
    }
    let query = relation_query(value, relation)?.ok_or_else(|| format!("the relation {relation} of {}", short(&class)))?;
    let query = if asked.plain_entry(&text("__query")).is_some() {
        narrowed(&query, &without_parent(info(&class)?, relation)?.ok_or("a relation without its parent")?, asked)?
    } else {
        let asked = items_of(asked);
        let [rest, inside, last] = asked.as_slice() else { return Err("a relation to have".into()) };
        let rest = if *rest == Null { None } else { Some(string(rest)?) };
        asked_of(&query, rest.as_deref(), &items_of(inside), &items_of(last))?
    };
    if any { Ok(i64::from(query_method(&query, "exists", &[])? == Bool(true))) } else { int_of(&query_method(&query, "count", &[])?) }
}

/// The keys of the rows of a model that have so many of a relation.
fn keys_with(wanted: &Value) -> Result<(&'static ModelInfo, Value)> {
    let wanted = items_of(wanted);
    let [class, relation, asked, op, count] = wanted.as_slice() else { return Err("a relation to have".into()) };
    let (info, relation, op, count) = (info(&string(class)?)?, string(relation)?, string(op)?, int_of(count)?);
    let any = matches!((op.as_str(), count), (">=" | "<", 1));
    let mut keys = Vec::new();
    for attributes in read(info.table, "", Vec::new())? {
        let row = remember(kept(info.class, attributes));
        if is_enough(related_count(&row, &relation, asked, any)?, &op, count)? {
            keys.push((Int(keys.len() as i64), key(&row)?));
        }
    }
    Ok((info, Array(keys)))
}

/// `$model->toArray()`: its columns with their casts, what it appends and the relations that it has read.
pub fn to_array(value: &Value) -> Result<Value> {
    array_with(value, true)
}

/// `toArray()`, or `attributesToArray()`, which is the same without the relations.
fn array_with(value: &Value, with_relations: bool) -> Result<Value> {
    let Some(found) = model(value) else { return Ok(value.clone()) };
    let info = info(&found.class)?;
    let &(_, hidden, visible, appended) = crate::app_facts::SERIALIZED.iter().find(|(class, ..)| *class == info.class).ok_or_else(|| format!("{} writes its arrays in its own way", short(info.class)))?;
    if STATE.with_borrow(|state| state.pivots.iter().any(|(model, ..)| model == value)) {
        return Err("->toArray() of a model with its pivot".into());
    }
    let shown = |name: &str| if visible.is_empty() { !hidden.contains(&name) } else { visible.contains(&name) && !hidden.contains(&name) };
    let mut out = Vec::new();
    for (column, _) in found.attributes.iter().filter(|(column, _)| shown(column)) {
        // An accessor over a column is of the array too.
        if accessor(info, column).is_some() || crate::app_facts::ACCESSORS.contains(&(info.class, column.as_str())) {
            return Err(format!("->toArray() of a model whose {column} has an accessor").into());
        }
        // The texts of every language.
        let own_timestamp = is_timestamp(info, column) && is_of_class(info, column);
        let read = objects::aside(|| {
            if super::packages::translatable(info, column).is_some() {
                attribute(value, column).and_then(|stored| cast_get(info, column, stored, &found.attributes))
            } else if own_timestamp {
                // Eloquent writes the timestamps as dates of an array first, and gives that text to their cast.
                match attribute(value, column)? {
                    Null => Ok(Null),
                    stored => {
                        let written = parse_time(&string(&stored)?)?.strftime("%Y-%m-%dT%H:%M:%S%.6fZ").to_string();
                        super::cast_get(info, column, text(&written), &found.attributes)
                    }
                }
            } else {
                model_property(value, column)
            }
        })?;
        let cast = cast_of(info, column).unwrap_or_default();
        let (kind, format) = cast.split_once(':').unwrap_or((cast, ""));
        let dated = DATES.contains(&kind) || Some(column.as_str()) == info.created_at || Some(column.as_str()) == info.updated_at;
        let read = match read {
            Text(time) if dated && kind != "timestamp" => {
                let time = parse_time(&String::from_utf8_lossy(&time))?;
                if format.is_empty() || own_timestamp {
                    text(&time.strftime("%Y-%m-%dT%H:%M:%S%.6fZ").to_string())
                } else if is_timestamp(info, column) {
                    // By then they are a text in UTC.
                    text(&time.strftime(&strftime_of(format)?).to_string())
                } else { text(&clock(time).strftime(&strftime_of(format)?).to_string()) }
            }
            // What is Arrayable gives its own array, as a data class of a cast is.
            read if plain_object(&read).is_some_and(|(class, _)| super::laravel_data::class_of(&class).is_some()) => super::laravel_data::to_array(&read)?,
            read => super::laravel_data::items_to_array(read)?,
        };
        out.push((text(column), read));
    }
    for name in appended.iter().filter(|name| shown(name)) {
        out.push((text(name), objects::aside(|| model_property(value, name))?));
    }
    let mut relations: Vec<String> = Vec::new();
    for name in events::relations(value) {
        if with_relations && !relations.contains(&name) {
            relations.push(name);
        }
    }
    let eager = crate::factories::EAGER.iter().find(|(class, name)| with_relations && *class == info.class && shown(name) && events::is_eager(info, value, name) && !relations.iter().any(|known| known == name));
    if let Some((_, name)) = eager {
        return Err(events::unknown_eager(info, name));
    }
    for name in relations.iter().filter(|name| shown(name)) {
        let read = objects::aside(|| model_property(value, name))?;
        let read = match read {
            Array(items) => Array(items.iter().map(|(key, item)| Ok((key.clone(), to_array(item)?))).collect::<Result<_>>()?),
            one => to_array(&one)?,
        };
        out.push((text(&snake(name)), read));
    }
    Ok(Array(out))
}

pub fn has_own(info: &ModelInfo, name: &str) -> bool {
    MODEL_METHODS.contains_key(&(info.class, name))
}

/// The kind of relation that `$model->relation()` is, as its class is called.
pub fn relation_kind_of(value: &Value) -> Option<&'static str> {
    let (parent, relation) = relation_parts(value)?;
    let own = info(&model(&parent)?.class).ok()?;
    let one = relation_is_one(own.class, &relation);
    if own.parents.iter().any(|entry| entry.0 == relation) {
        return Some("BelongsTo");
    }
    if let Some((_, column, _)) = joined(own, &relation) {
        return Some(if column.is_empty() { "BelongsToMany" } else { "MorphToMany" });
    }
    if own.children.iter().any(|entry| entry.0 == relation) {
        return Some(if one { "HasOne" } else { "HasMany" });
    }
    morph(own.class, &relation).map(|_| if one { "MorphOne" } else { "MorphMany" })
}

/// What `$model->relation()` says of itself: the model that it gives, and the columns that join both.
pub fn relation_says(info: &ModelInfo, relation: &str, name: &str) -> Result<Option<Value>> {
    Ok(Some(match (name, relation_kind(info, relation)) {
        ("getRelated", _) => unsaved(super::info(related_class(info, relation)?)?, Vec::new())?,
        ("getForeignKeyName", Some(Relation::Parent(foreign, _) | Relation::Children(foreign, _))) => text(foreign),
        ("getForeignKeyName", None) => match morph(info.class, relation).map(|entry| entry.5).or_else(|| morph_to(info, relation).map(|(_, id)| id)) {
            Some(id) => text(id),
            None => return Ok(None),
        },
        ("getOwnerKeyName", Some(Relation::Parent(_, owner))) => text(owner),
        ("getLocalKeyName", Some(Relation::Children(_, local))) => text(local),
        ("getRelationName", Some(Relation::Parent(..))) => text(relation),
        _ => return Ok(None),
    }))
}

/// The items of a list, without their places.
fn items_of(list: &Value) -> Vec<Value> {
    if let Array(items) = list { items.iter().map(|(_, item)| item.clone()).collect() } else { Vec::new() }
}

/// Whether a relation, or a query, is one of this class. None when the value is neither.
pub fn is_relation(value: &Value, class: &str) -> Result<Option<bool>> {
    const RELATIONS: [&str; 12] =
        ["Relation", "HasOneOrMany", "MorphOneOrMany", "HasOne", "HasMany", "MorphOne", "MorphMany", "BelongsTo", "BelongsToMany", "MorphToMany", "MorphTo", "HasManyThrough"];
    let asked = short(class);
    if let Some(kind) = relation_kind_of(value) {
        return Ok(Some(match asked {
            "Relation" => true,
            "HasOneOrMany" => matches!(kind, "HasOne" | "HasMany" | "MorphOne" | "MorphMany"),
            "MorphOneOrMany" => matches!(kind, "MorphOne" | "MorphMany"),
            "BelongsToMany" => matches!(kind, "BelongsToMany" | "MorphToMany"),
            asked => asked == kind,
        }));
    }
    if value.plain_entry(&text("__relation")).is_none() && value.plain_entry(&text("__query")).is_none() {
        return Ok(None);
    }
    // The builder that rennokki/laravel-eloquent-query-cache gives to the models that use it.
    if class.trim_start_matches('\\').starts_with("Rennokki\\QueryCache\\") && asked == "Builder" {
        let (of, ..) = query_parts(value)?;
        return Ok(Some(matches!(&of, Text(_)) && crate::app_facts::CACHED.contains(&string(&of)?.as_str())));
    }
    // The evaluator has a query of a relation and any other as the same value.
    if RELATIONS.contains(&asked) || asked == "Builder" {
        return Err(format!("needs PHP (whether a query is a {asked})").into());
    }
    Ok(Some(false))
}

/// The query that a function of `where()` leaves: the one it gets, with its conditions.
fn invoke_on(function: &Value, query: Value) -> Result<Value> {
    invoke_changing(function, query)
}

fn select_one(sql: &str, binds: Vec<Value>) -> Result<Option<String>> {
    decoded_at(&select(sql, binds)?.into_iter().next().ok_or("expected a value")?, 0)
}

fn key_column(info: Option<&'static ModelInfo>) -> Result<&'static str> {
    info.map_or(Ok("id"), key_name)
}

/// The model and the relation of many to many that a query comes from.
fn pivot_relation(conditions: &[Value]) -> Option<(Value, String)> {
    conditions.iter().find_map(|condition| note_of(condition, PIVOT)).as_ref().and_then(pivot_parts)
}

pub fn asks_pivot(query: &Value) -> Result<bool> {
    Ok(!notes_of(&query_parts(query)?.2, PIVOT_ASKED).is_empty())
}

/// Whether the query is of a relation that says whose a row is.
fn gives_a_place(conditions: &[Value]) -> bool {
    !owned(conditions).is_empty() || pivot_relation(conditions).is_some()
}

/// The columns that a new row has from the relation that it is made through. A plain `where()` gives it none.
fn owned(conditions: &[Value]) -> Vec<(Value, Value)> {
    notes_of(conditions, OWNED).into_iter().flat_map(array_items).collect()
}

/// `$owner->relation()` of a model that keeps its owner in these columns.
fn owned_query(related: &ModelInfo, columns: Vec<(Value, Value)>) -> Result<Value> {
    let mut query = query_of(related)?;
    for (column, value) in &columns {
        query = query_method(&query, "where", &[column.clone(), value.clone()])?;
    }
    let (class, table, mut conditions, orders, limit) = query_parts(&query)?;
    conditions.push(list![Array(columns), OWNED, Null]);
    Ok(query_with(class, &table, conditions, orders, limit))
}

/// `save()`, `update()` and `delete()` of a model that writes them in its own way, as one whose rows nobody may change.
pub fn overridden(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    // Eloquent writes each quiet one as the other without its events, and updateQuietly() as fill() and save().
    if let Some(loud @ ("save" | "update" | "delete" | "forceDelete")) = name.strip_suffix("Quietly") {
        let Some(found) = model(target) else { return Ok(None) };
        let own = if matches!(loud, "save" | "update") { "save" } else { "delete" };
        if !has_own(info(&found.class)?, own) || loud == "update" && !found.exists {
            return Ok(None);
        }
        return quietly(|| overridden(target, if loud == "update" { "parent_update" } else { loud }, args));
    }
    // The forceDelete() of Eloquent calls delete().
    let own = if name == "forceDelete" { "delete" } else { name };
    let of_parent = name.strip_prefix("parent_");
    if !matches!(of_parent.unwrap_or(own), "save" | "update" | "delete") {
        return Ok(None);
    }
    let Some(found) = model(target) else { return Ok(None) };
    // `parent::save($options)`: no option of save() changes what is written but `touch`, which nobody gives.
    match (of_parent, args) {
        (Some("save"), [] | [Array(_)]) if args.iter().all(|options| *options == Array(vec![])) => return Ok(Some(Bool(save(target, true)?))),
        (Some("delete"), []) => return delete(target, false).map(Some),
        (Some("update"), [Array(changes)]) | (Some("update"), [Array(changes), Array(_)]) => {
            fill(target, &assignable(info(&found.class)?, changes.clone())?)?;
            return Ok(Some(match overridden(target, "save", &[])? {
                Some(saved) => saved,
                None => Bool(save(target, true)?),
            }));
        }
        (Some(other), _) => return Err(format!("parent::{other}() with these arguments").into()),
        _ => {}
    }
    let class = info(&found.class)?.class;
    let Some(source) = MODEL_METHODS.get(&(class, own)) else {
        // Eloquent's update() calls save().
        return if name == "update" && MODEL_METHODS.contains_key(&(class, "save")) && found.exists { overridden(target, "parent_update", args) } else { Ok(None) };
    };
    if source.is_empty() {
        return Err(format!("needs PHP (->{own}() of {}, which is its own)", short(class)).into());
    }
    if name == "forceDelete" && source.contains("->parent_delete(") {
        return Err(format!("needs PHP (->forceDelete() of {}, which has a delete() of its own)", short(class)).into());
    }
    run_source(class, own, source, std::iter::once(target.clone()).chain(args.iter().cloned()).collect()).map(Some)
}

/// `$model->save()` where Eloquent calls it and the test doesn't name it: that of its class, when it has one.
fn save_as_its_own(target: &Value, events: bool) -> Result<bool> {
    match overridden(target, if events { "save" } else { "saveQuietly" }, &[])? {
        Some(saved) => Ok(saved.truthy()),
        None => save(target, events),
    }
}

/// A method that the application wrote for its model, whose PHP the evaluator runs on the model of the test.
pub fn own_method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if let Some(value) = events::method(target, name, args)? {
        return Ok(Some(value));
    }
    let Some(found) = model(target) else { return Ok(None) };
    let column = |column: &Value| Ok((column.clone(), model_property(target, &string(column)?)?));
    match (name, args) {
        ("only", [Array(columns)]) => return objects::parts(columns.iter().map(|(_, name)| column(name))).map(|columns| Some(Array(columns))),
        ("only", [_, ..]) => return objects::parts(args.iter().map(column)).map(|columns| Some(Array(columns))),
        ("newUniqueId", []) => {
            if let Some(key) = super::unique_id(info(&found.class)?) {
                return Ok(Some(text(&key)));
            }
        }
        ("getTable", []) => return Ok(Some(text(info(&found.class)?.table))),
        // One that no query gave: the connection that its class names, and null for the default one.
        #[cfg(not(php_application))]
        ("getConnectionName", []) if !found.exists && !has_own(info(&found.class)?, name) => {
            return Ok(Some(super::connections::of(info(&found.class)?.table).map_or(Null, |(name, _)| text(name))));
        }
        #[cfg(not(php_application))]
        ("getConnection", []) => {
            let named = super::connections::of(info(&found.class)?.table).map(|(name, _)| ("name".to_owned(), text(name)));
            return Ok(Some(object(super::facades::CONNECTION, named.into_iter().collect())));
        }
        ("getCasts", []) if !has_own(info(&found.class)?, name) => {
            let class = info(&found.class)?.class;
            let casts = crate::app_facts::CASTS.iter().filter(|(owner, ..)| *owner == class);
            return Ok(Some(Array(casts.map(|(_, column, cast)| (text(column), text(cast.strip_prefix("enum:").unwrap_or(cast)))).collect())));
        }
        ("getKeyName", []) => return Ok(Some(text(info(&found.class)?.key))),
        ("getQualifiedKeyName", []) => return qualified(info(&found.class)?.table, &text(info(&found.class)?.key)).map(Some),
        ("qualifyColumn", [column]) => return qualified(info(&found.class)?.table, column).map(Some),
        ("getRelation", [relation]) if !has_own(info(&found.class)?, name) => {
            let relation = string(relation)?;
            if events::method(target, "relationLoaded", &[text(&relation)])? != Some(Bool(true)) {
                return Err(format!("needs PHP (->getRelation({relation}) of {}, which hasn't loaded it)", short(&found.class)).into());
            }
            return model_property(target, &relation).map(Some);
        }
        ("usesTimestamps" | "getCreatedAtColumn" | "getUpdatedAtColumn", []) if !has_own(info(&found.class)?, name) => {
            let info = info(&found.class)?;
            let is_stamped = info.created_at.is_some() || info.updated_at.is_some();
            return match name {
                // Without columns for them, or with dates that its constructor turned off.
                "usesTimestamps" if !is_stamped && super::events::property(target, "timestamps")? != Some(Bool(false)) => {
                    Err(format!("needs PHP (->{name}() of {}, which names no column for its dates)", short(info.class)).into())
                }
                "usesTimestamps" => Ok(Some(Bool(is_stamped && super::events::stamps(Some(target))))),
                _ if !is_stamped => Err(format!("needs PHP (->{name}() of a model without its dates)").into()),
                "getCreatedAtColumn" => Ok(Some(info.created_at.map_or(Null, text))),
                _ => Ok(Some(info.updated_at.map_or(Null, text))),
            };
        }
        ("hasManyThrough", _) => return has_many_through(target, args).map(Some),
        ("getKeyType", []) => return Ok(Some(text(if info(&found.class)?.key_type == "int" { "int" } else { "string" }))),
        ("getMorphClass", []) => return Ok(Some(text(morph_name(&found.class)?))),
        _ => {}
    }
    let info = info(&found.class)?;
    let Some(source) = MODEL_METHODS.get(&(info.class, name)) else { return role_method(target, name, args) };
    run_source(info.class, name, source, std::iter::once(target.clone()).chain(args.iter().cloned()).collect()).map(Some)
}

/// `$model->qualifyColumn('id')`: a column with the name of the table, which another connection has too.
fn qualified(table: &str, column: &Value) -> Result<Value> {
    #[cfg(not(php_application))]
    let table = super::connections::of(table).map_or(table, |(_, table)| table);
    let column = string(column)?;
    Ok(text(&if column.contains('.') { column } else { format!("{table}.{column}") }))
}

/// What HasRoles of spatie/laravel-permission asks of the roles of a model: by their names, any of them or all.
fn role_method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let guard = if name == "hasRole" || name == "hasAllRoles" { args.get(1) } else { None };
    if !matches!(name, "hasRole" | "hasAnyRole" | "hasAllRoles" | "getRoleNames") || guard.is_some_and(|guard| *guard != Null) {
        return Ok(None);
    }
    let Ok(roles) = model_property(target, "roles") else { return Ok(None) };
    let has = array_items(roles).iter().map(|(_, role)| attribute(role, "name")).collect::<Result<Vec<_>>>()?;
    if name == "getRoleNames" {
        return Ok(Some(make_list(has)));
    }
    fn named(value: &Value, all: &mut Vec<Value>) -> Result<()> {
        match value {
            Array(items) => items.iter().try_for_each(|(_, item)| named(item, all)),
            // 'admin|editor': one of the two.
            Text(names) => {
                let names = String::from_utf8_lossy(names).into_owned();
                // A UUID is the key of a role, not its name.
                if names.len() == 36 && names.matches('-').count() == 4 {
                    return Err("a role by its key".into());
                }
                all.extend(names.split('|').map(text));
                Ok(())
            }
            other => Err(format!("a role that is {}", shown(other)).into()),
        }
    }
    let mut wanted = Vec::new();
    let given = if name == "hasAnyRole" { args } else { &args[..args.len().min(1)] };
    given.iter().try_for_each(|value| named(value, &mut wanted))?;
    Ok(Some(Bool(if name == "hasAllRoles" { wanted.iter().all(|role| has.contains(role)) } else { wanted.iter().any(|role| has.contains(role)) })))
}

/// The enum that a step names by its last segment: the one that its file imports, or the only one called so.
fn enum_owner(class: &str) -> &str {
    if class.contains('\\') {
        return class;
    }
    let uses = STATE.with_borrow(|state| state.uses);
    let mut named: Vec<&'static str> = crate::factories::ENUMS.iter().map(|(owner, ..)| *owner).filter(|owner| short(owner) == class).collect();
    named.dedup();
    match named.as_slice() {
        [] => class,
        [only] => only,
        several => several.iter().find(|owner| uses.contains(owner)).unwrap_or(&class),
    }
}

/// A static method that the application writes in a model or in an enum, run from its PHP.
pub fn own_static(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let class = enum_owner(class.trim_start_matches('\\'));
    let of_enum = || crate::factories::ENUMS.iter().filter(|(owner, ..)| *owner == class && !crate::factories::CONSTANTS.contains(owner));
    if let ("from" | "tryFrom", [value]) = (name, args) {
        if of_enum().next().is_some() {
            return match of_enum().find(|(.., case)| parse_json(case.as_bytes()).as_ref() == Some(value)) {
                Some((owner, ..)) => {
                    objects::case(owner, value);
                    Ok(Some(value.clone()))
                }
                None if name == "tryFrom" => Ok(Some(Null)),
                None => Err(Box::new(ServiceException {
                    binding: None,
                    code: None,
                    classes: super::language::parents_of("ValueError"),
                    message: text(&format!("{} is not a valid backing value for enum {class}", shown(value))),
                    exception: Null,
                })),
            };
        }
    }
    if let ("cases", [], true) = (name, args, of_enum().next().is_some()) {
        let cases = of_enum().filter_map(|(.., case)| parse_json(case.as_bytes())).enumerate();
        return Ok(Some(Array(cases.map(|(index, case)| (Int(index as i64), case)).collect())));
    }
    if args.is_empty() && of_enum().next().is_some() {
        if let Some(answer) = enum_method(&Null, &format!("::{name}"), Some(class))? {
            return Ok(Some(answer));
        }
    }
    let written = crate::factories::MODEL_METHODS.iter().chain(crate::factories::TEST_METHODS).chain(crate::factories::OBSERVER_METHODS).chain(crate::factories::EXCEPTION_METHODS).find(|(owner, method, _)| *owner == class && method.strip_prefix("::") == Some(name));
    if let Some((_, _, source)) = written {
        return run_source(class, name, source, args.to_vec()).map(Some);
    }
    // One that the application writes in a factory: what it calls of its own class is asked of a new factory.
    let Some((model, source)) = factory_static(class, name) else { return Ok(None) };
    let own = factory_object(info(model)?)?;
    run_source(class, name, source, std::iter::once(own).chain(args.iter().cloned()).collect()).map(Some)
}

/// The model of a factory and the PHP of its method, whose first parameter is the factory.
fn factory_static(class: &str, name: &str) -> Option<(&'static str, &'static str)> {
    let class = class.trim_start_matches('\\');
    let named = |factory: &str| factory == class || !class.contains('\\') && short(factory) == class;
    let (_, model) = crate::factories::FACTORY_CLASSES.iter().find(|(factory, _)| named(factory))?;
    FACTORY_METHODS.get(&(*model, name)).map(|source| (*model, *source)).filter(|(_, source)| !name.starts_with('$') && !source.is_empty())
}

/// The parameters of that method, for its named arguments.
pub fn factory_static_parameters(class: &str, name: &str) -> Result<Option<Closure>> {
    factory_static(class, name).map_or(Ok(None), |(_, source)| Ok(without_first(&code_of(source)?)))
}

/// The parameters of that method, for its named arguments: the first of its PHP is the case.
pub fn enum_parameters(case: &Value, name: &str, class: Option<&str>) -> Result<Option<Closure>> {
    let Some((_, source)) = enum_source(case, name, class)? else { return Ok(None) };
    Ok(without_first(&code_of(source)?))
}

/// A method of an enum on one of its cases, run from its PHP: of the enum that the expression names or, as a case is
/// its value here, of the only one that has the case and the method.
pub fn enum_written(case: &Value, name: &str, class: Option<&str>, args: &[Value]) -> Result<Option<Value>> {
    let Some((owner, source)) = enum_source(case, name, class)? else { return Ok(None) };
    run_source(owner, name, source, std::iter::once(case.clone()).chain(args.iter().cloned()).collect()).map(Some)
}

fn enum_source(case: &Value, name: &str, class: Option<&str>) -> Result<Option<(&'static str, &'static str)>> {
    let has = |owner: &str| crate::factories::ENUMS.iter().any(|(of, _, value)| *of == owner && parse_json(value.as_bytes()).as_ref() == Some(case)) && !crate::factories::CONSTANTS.contains(&owner);
    let mut written = crate::factories::MODEL_METHODS.iter().filter(|(owner, method, _)| *method == name && class.is_none_or(|class| *owner == class) && has(owner));
    let Some((owner, _, source)) = written.next() else { return Ok(None) };
    if written.next().is_some() {
        return Err(format!("needs PHP (->{name}() of two enums that have the case {})", shown(case)).into());
    }
    Ok(Some((owner, source)))
}

/// The function that the application or the tests write in this PHP, made anew for each call and read only once in a
/// run. One with a `new class` is read each time: it has the place of that class among those of its case.
fn code_of(source: &'static str) -> Result<Value> {
    static READ: std::sync::LazyLock<std::sync::Mutex<HashMap<(usize, usize), Closure>>> = std::sync::LazyLock::new(Default::default);
    let read = || READ.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // By its place: the texts of the tables never move, and some are long.
    let place = (source.as_ptr() as usize, source.len());
    let known = read().get(&place).cloned();
    if let Some(function) = known {
        return Ok(super::language::kept(function));
    }
    let classes = super::language::classes();
    let function = php(source, Vec::new())?;
    if let Some(closure) = closure_of(&function).filter(|_| super::language::classes() == classes) {
        read().insert(place, closure);
    }
    Ok(function)
}

pub(super) fn closure_of(function: &Value) -> Option<Closure> {
    let Callback(id) = function else { return None };
    STATE.with_borrow(|state| state.closures.get(id.checked_sub(CLOSURES)?).cloned())
}

/// The function without its first parameter: the object that it is a method of.
fn without_first(function: &Value) -> Option<Closure> {
    closure_of(function).map(|mut function| {
        function.params.remove(0);
        function
    })
}

fn run_source(class: &str, name: &str, source: &'static str, args: Vec<Value>) -> Result<Value> {
    run_written(source, args, || format!("{}::{name}()", short(class)))
}

/// Runs a function that the application or the tests wrote. An error that isn't of the case says which function it is.
fn run_written(source: &'static str, args: Vec<Value>, named: impl FnOnce() -> String) -> Result<Value> {
    code_of(source).and_then(|function| invoke(&function, args)).map_err(|error| {
        if speaks_for_itself(&*error) { error } else { format!("needs PHP ({}: {error})", named()).into() }
    })
}

/// `class_exists()`, `is_subclass_of()` and `is_a(…, true)` of a name, which a method of a model asks of its casts and a
/// test of its exceptions: the name and those above it, empty for the name of no class.
pub fn class_line(name: &str) -> Option<Vec<String>> {
    let name = name.trim_start_matches('\\');
    if let Some((class, above)) = crate::app_facts::CAST_KINDS.iter().find(|(class, _)| class.eq_ignore_ascii_case(name)) {
        return Some(std::iter::once(class).chain(above.iter()).map(|class| (*class).to_owned()).collect());
    }
    if crate::app_facts::CASTS.iter().any(|(.., cast)| *cast == name) {
        return Some(Vec::new());
    }
    language::known_parents(name)
}

/// Whether the application writes a method of the model. One that it doesn't may still be of Eloquent.
pub fn class_has_method(class: &str, name: &str) -> bool {
    crate::factories::MODEL_METHODS.iter().any(|(owner, method, _)| *owner == class && method.trim_start_matches("::").eq_ignore_ascii_case(name))
}

/// Whether the test case writes a method of its own.
pub fn case_has(name: &str) -> bool {
    crate::factories::TEST_METHODS.iter().any(|(_, method, _)| *method == name)
}

/// `$this->name()`: a method that the test case, or a trait of the tests, has. Two that say another thing need PHP.
pub fn case_method(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, source, is_static)) = case_source(name)? else { return Ok(None) };
    let case = (!is_static).then_some(Object(u64::MAX));
    run_source(class, name, source, case.into_iter().chain(args.iter().cloned()).collect()).map(Some)
}

/// The parameters of that method, for its named arguments: the first of its PHP is the test case, but for a static one.
pub fn case_parameters(name: &str) -> Result<Option<Closure>> {
    let Some((_, source, is_static)) = case_source(name)? else { return Ok(None) };
    let function = code_of(source)?;
    Ok(if is_static { closure_of(&function) } else { without_first(&function) })
}

/// The parameters of a method that a factory writes, for a call that names one.
pub fn factory_parameters(factory: &Value, name: &str) -> Result<Option<Closure>> {
    let Some(parts) = factory.plain_entry(&text("__factory")).map(items_of) else { return Ok(None) };
    let class = string(parts.first().ok_or("expected a factory")?)?;
    let Some((_, _, source)) = crate::factories::FACTORY_METHODS.iter().find(|(owner, method, _)| *owner == class && *method == name) else { return Ok(None) };
    // The first one is the factory itself.
    Ok(without_first(&php(source, Vec::new())?))
}

/// The class that has it, its PHP and whether it is static, which `$this->name()` calls too.
fn case_source(name: &str) -> Result<Option<(&'static str, &'static str, bool)>> {
    let uses = STATE.with_borrow(|state| state.uses);
    let mut written = crate::factories::TEST_METHODS.iter().filter(|(_, method, _)| method.strip_prefix("::").unwrap_or(method) == name);
    // The trait that the file of the test imports comes first.
    let own = lineage().iter().find_map(|class| written.clone().find(|(owner, ..)| owner == class));
    let Some((class, method, source)) = written.clone().find(|(class, ..)| uses.contains(class)).or(own).or_else(|| written.next()) else { return Ok(None) };
    if !uses.contains(class) && own.is_none() && written.any(|(_, _, other)| other != source) {
        return Err(format!("needs PHP ($this->{name}(): several classes of the tests have one)").into());
    }
    Ok(Some((class, source, method.starts_with("::"))))
}

/// How the uses of a file name the class of its test case and the traits that Pest.php gives it.
const TEST_CASE: &str = "$this ";

type TestCase = (&'static str, &'static [&'static str], &'static [(&'static str, &'static str)]);

/// The class of the test case, then the traits that Pest.php gives it.
fn test_case() -> impl Iterator<Item = &'static TestCase> {
    let uses = STATE.with_borrow(|state| state.uses);
    let given = uses.iter().filter_map(|class| class.strip_prefix(TEST_CASE));
    given.filter_map(|class| crate::factories::TEST_CASES.iter().find(|(known, ..)| *known == class))
}

/// The traits that Pest.php gives, the class of the test case, its traits and its parents, as PHP looks for a method.
fn lineage() -> Vec<&'static str> {
    let mut given: Vec<_> = test_case().map(|(_, classes, _)| *classes).collect();
    // Pest writes a class with the traits that extends the test case.
    if !given.is_empty() {
        given.rotate_left(1);
    }
    given.concat()
}

/// `protected $tenant = 'acme';` of the test case and of the traits that the file gives it, before anything of the case.
pub fn give_properties() -> Result<()> {
    let uses = STATE.with_borrow(|state| state.uses);
    let traits = crate::factories::TEST_CASES.iter().filter(|(class, ..)| uses.contains(class));
    for (name, json) in test_case().chain(traits).flat_map(|(.., properties)| *properties) {
        let value = parse_json(json.as_bytes()).ok_or("a property of the test case")?;
        STATE.with_borrow_mut(|state| {
            state.this.retain(|(known, _)| known != name);
            state.this.push(((*name).to_owned(), value));
        });
    }
    Ok(())
}

/// The helper of the project for a method of the test case: by its class, by one of its parents or by `TestCase`.
pub fn case_helper(method: &str) -> Option<impl Fn(Vec<Value>) -> Result<Value> + Copy + use<>> {
    lineage().iter().map(|class| short(class)).chain(["TestCase"]).find_map(|class| helper(&format!("{class}::{method}")))
}

/// setUp() of the test case as its PHP says it, from the parent to the class, when the project has no helper for it.
pub fn set_up() -> Result<()> {
    for class in lineage().iter().rev() {
        let Some(source) = TEST_METHODS.get(&(*class, "setUp")) else { continue };
        match run_source(class, "setUp", source, vec![Object(u64::MAX)]) {
            Err(error) if error.is::<Restart>() => return Err(error),
            // Most cases ask nothing of what it left undone: one that fails says so.
            Err(error) => skip(format!("{}::setUp(): {error}", short(class))),
            Ok(_) => {}
        }
    }
    Ok(())
}

/// The `setUpName()` of the traits that the file of the test imports or its test case has, which Laravel calls before each case.
pub fn set_up_traits() -> Result<()> {
    let uses = STATE.with_borrow(|state| state.uses);
    let inherited: Vec<_> = lineage().into_iter().filter(|class| !uses.contains(class)).collect();
    for (class, own) in uses.iter().map(|class| (class, true)).chain(inherited.iter().map(|class| (class, false))) {
        let method = format!("setUp{}", short(class));
        if let Some(set_up) = helper(&format!("{}::{method}", short(class))) {
            set_up(Vec::new())?;
        } else if let Some(source) = TEST_METHODS.get(&(*class, method.as_str())) {
            match run_source(class, &method, source, vec![Object(u64::MAX)]) {
                Ok(_) => {}
                // Every case has the traits of its test case, whatever it asks of them.
                Err(error) if !own && !error.is::<Restart>() => skip(format!("{}::{method}(): {error}", short(class))),
                Err(error) => return Err(error),
            }
        }
    }
    Ok(())
}

/// How the uses of a file say which one it is.
const TEST_FILE: &str = "$file ";

/// What `uses()->beforeEach()->in()` of Pest.php gives to the folder of the file, which runs before its own.
pub fn folder_hooks() -> Result<()> {
    let Some(file) = STATE.with_borrow(|state| state.uses.iter().find_map(|class| class.strip_prefix(TEST_FILE))) else { return Ok(()) };
    // A PHPUnit class has none of them: it is its own test case.
    let own = file.trim_end_matches(".php").rsplit('/').next().unwrap_or_default();
    if test_case().any(|(class, ..)| short(class) == own) {
        return Ok(());
    }
    let is_in = |target: &str| file == target || file.strip_prefix(target).is_some_and(|rest| rest.starts_with('/'));
    for (targets, statements, line) in crate::factories::FOLDER_HOOKS {
        if !targets.iter().any(|target| is_in(target)) {
            continue;
        }
        for source in *statements {
            let done = if source.is_empty() { Err("its PHP is not read".into()) } else { run_source("Pest", "beforeEach", source, vec![Object(u64::MAX)]) };
            match done {
                Err(error) if error.is::<Restart>() || error.is::<Skipped>() => return Err(error),
                // As in setUp(): most cases ask nothing of what it left undone, and one that fails says so.
                Err(error) => skip(format!("beforeEach() of {line}: {error}")),
                Ok(_) => {}
            }
        }
    }
    Ok(())
}

/// The query of `$project->tasks()`.
pub fn relation_query(value: &Value, name: &str) -> Result<Option<Value>> {
    let Some(query) = keyed_query(value, name)? else { return Ok(None) };
    let class = model(value).ok_or("expected a model")?.class;
    let query = unscoped(&class, name, shaped(&class, name, query, true)?)?;
    Ok(Some(through_pivot(value, name, query)?))
}

/// A query with the conditions that a relation has of its own, and with its orders or without them.
fn shaped(class: &str, name: &str, mut query: Value, in_order: bool) -> Result<Value> {
    if let Some((_, _, conditions, orders)) = crate::app_facts::SHAPED.iter().find(|(owner, relation, ..)| *owner == class && *relation == name) {
        for (column, op, json) in *conditions {
            query = query_method(&query, "where", &[text(column), text(op), parse_json(json.as_bytes()).ok_or("the value of a condition")?])?;
        }
        for (column, direction) in orders.iter().filter(|_| in_order) {
            query = query_method(&query, "orderBy", &[text(column), text(direction)])?;
        }
    }
    Ok(query)
}

/// A query without the global scopes that a relation takes away.
fn unscoped(class: &str, name: &str, mut query: Value) -> Result<Value> {
    if let Some((_, _, scopes)) = crate::app_facts::UNSCOPED.iter().find(|(owner, relation, _)| *owner == class && *relation == name) {
        let is_deleted = info(&string(&query_parts(&query)?.0)?).is_ok_and(soft_deletes);
        for scope in scopes.iter().filter(|scope| is_deleted || !scope.ends_with("\\SoftDeletingScope")) {
            query = query_method(&query, "withoutGlobalScope", &[text(scope)])?;
        }
    }
    Ok(query)
}

/// A relation's query, which remembers the pivot that its models come through when it has one.
pub fn through_pivot(value: &Value, name: &str, query: Value) -> Result<Value> {
    let class = model(value).ok_or("expected a model")?.class;
    if !crate::app_facts::PIVOTS.iter().any(|(owner, relation, ..)| *owner == class && *relation == name) {
        return Ok(query);
    }
    let (of, table, mut conditions, orders, limit) = query_parts(&query)?;
    conditions.push(list![list![value.clone(), name], PIVOT, Null]);
    Ok(query_with(of, &table, conditions, orders, limit))
}

/// What a polymorphic column has for a model. One that the application's morph map lacks fails in PHP.
pub fn morph_name(class: &str) -> Result<&'static str> {
    let found = crate::app_facts::MORPH_CLASSES.iter().find(|(known, _)| *known == class);
    Ok(found.ok_or_else(|| format!("needs PHP ({class} is not in the morph map of the application)"))?.1)
}

fn morph(class: &str, name: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str)> {
    crate::app_facts::MORPHS.iter().find(|entry| entry.0 == class && entry.1 == name)
}

fn keyed_query(value: &Value, name: &str) -> Result<Option<Value>> {
    let found = model(value).ok_or("expected a model")?;
    let own = info(&found.class)?;
    if let Some((_, _, key, sql, values, orders, limit)) = crate::app_facts::NESTED.iter().find(|(owner, relation, ..)| *owner == own.class && *relation == name) {
        let related = info(related_class(own, name)?)?;
        let parent = attribute(value, key)?;
        // PDO sends a number without its type, and the database gives it that of the column, which may be a text.
        let untyped = |value: Value| if matches!(value, Int(_) | Float(_)) { string(&value).map(|value| text(&value)) } else { Ok(value) };
        let values = values.iter().map(|json| if *json == "parent" { untyped(parent.clone()) } else if *json == "now" { Ok(text(&now())) } else { untyped(parse_json(json.as_bytes()).ok_or("a value of a relation")?) }).collect::<std::result::Result<Vec<_>, _>>()?;
        let sql = format!("t.{} IN ({sql})", quote(key_name(related)?)?);
        let (of, table, mut conditions, ..) = query_parts(&query_of(related)?)?;
        conditions.push(list![sql, RAW, make_list(values)]);
        let orders = orders.iter().map(|(column, direction)| list![*column, *direction]).collect();
        return Ok(Some(query_with(of, &table, conditions, orders, limit.map_or(Null, Int))));
    }
    if let Some((.., path, owner)) = crate::app_facts::JSON_KEYS.iter().find(|(class, relation, ..)| *class == own.class && *relation == name) {
        return query_method(&query_of(info(related_class(own, name)?)?)?, "whereIn", &[text(owner), keys_in_json(value, path)?]).map(Some);
    }
    if crate::app_facts::CONSTRAINED.contains(&(own.class, name)) {
        return Err(format!("needs PHP (the relation {name} of {} has conditions or an order)", short(own.class)).into());
    }
    if let Some(&(_, related, foreign, local)) = own.children.iter().find(|entry| entry.0 == name) {
        return owned_query(info(related)?, vec![(text(foreign), attribute(value, local)?)]).map(Some);
    }
    if let Some(&(_, related, foreign, owner)) = own.parents.iter().find(|entry| entry.0 == name) {
        let key = attribute(value, foreign)?;
        let query = query_of(info(related)?)?;
        // Eloquent asks for no row at all when the key is null.
        return Ok(Some(if key == Null { query_method(&query, "whereIn", &[text(owner), list![]])? } else { query_method(&query, "where", &[text(owner), key])? }));
    }
    if let Some(&(_, _, related, kind, class, foreign, local)) = morph(own.class, name) {
        return owned_query(info(related)?, vec![(text(kind), text(class)), (text(foreign), attribute(value, local)?)]).map(Some);
    }
    if let Some(joined) = joined(own, name) {
        let &(_, table, _, related, _, related_key, ..) = joined.0;
        let pivot = query_with(Null, table, of_parent(joined, value)?, Vec::new(), Null);
        let ids = query_method(&pivot, "pluck", &[text(related)])?;
        let mut known = std::collections::HashSet::new();
        let is_repeated = array_items(ids.clone()).iter().map(|(_, id)| string(id)).collect::<Result<Vec<_>>>()?.into_iter().any(|id| !known.insert(id));
        let ids = query_method(&pivot, "select", &[text(related)])?;
        let query = query_method(&query_of(info(related_class(own, name)?)?)?, "whereIn", &[text(related_key), ids])?;
        if !is_repeated {
            return Ok(Some(query));
        }
        let (class, table, mut conditions, orders, limit) = query_parts(&query)?;
        conditions.push(list![Null, REPEATED, Null]);
        return Ok(Some(query_with(class, &table, conditions, orders, limit)));
    }
    morph_query(&found, name)
}

/// The keys that a `belongsToJson()` finds in a column: `filters->users[]`, or `filters->user` for one alone.
fn keys_in_json(value: &Value, path: &str) -> Result<Value> {
    let (column, path) = path.split_once("->").unwrap_or((path, ""));
    let (column, path) = match column.strip_suffix("[]") {
        Some(column) => (column, format!("*.{path}")),
        None => (column, path.to_owned()),
    };
    let found = attribute(value, column)?;
    let keys = if path.is_empty() { found } else { super::function("data_get", vec![found, text(&path.replace("->", ".").replace("[]", ".*"))])? };
    let keys = match keys {
        Array(keys) => keys.into_iter().map(|(_, key)| key).collect(),
        key => vec![key],
    };
    Ok(make_list(keys.into_iter().filter(|key| *key != Null).collect()))
}

/// `$model->hasManyThrough(...)`, as the application writes it in a method with arguments: the rows of `related` whose
/// key is in the rows of `through` that are of the model.
fn has_many_through(value: &Value, args: &[Value]) -> Result<Value> {
    let found = model(value).ok_or("expected a model")?;
    let [Text(_), Text(_), rest @ ..] = args else { return Err("needs PHP (->hasManyThrough() of these arguments)".into()) };
    let (own, related, through) = (info(&found.class)?, info(&string(&args[0])?)?, info(&string(&args[1])?)?);
    let given = |at: usize, usual: String| match rest.get(at) {
        None | Some(Null) => Ok(usual),
        Some(column) => string(column),
    };
    let foreign = |info: &ModelInfo| Ok::<_, Box<dyn std::error::Error>>(format!("{}_{}", snake(short(info.class)), key_name(info)?));
    let (first, second) = (given(0, foreign(own)?)?, given(1, foreign(through)?)?);
    let (local, between) = (given(2, key_name(own)?.to_owned())?, given(3, key_name(through)?.to_owned())?);
    let of_through = |column: &str| text(&format!("{}.{column}", through.table));
    let key = attribute(value, &local)?;
    let query = query_method(&query_of(related)?, "join", &[text(through.table), of_through(&between), text(&format!("{}.{second}", related.table))])?;
    let mut query = query_method(&query, "where", &[of_through(&first), key.clone()])?;
    if let Some(column) = through.deleted_at {
        query = query_method(&query, "whereNull", &[of_through(column)])?;
    }
    let (class, table, mut conditions, orders, limit) = query_parts(&query)?;
    conditions.push(list![key, THROUGH, Null]);
    Ok(query_with(class, &table, conditions, orders, limit))
}

/// The columns of a `morphTo()`: that of the class and that of the key.
fn morph_to(info: &ModelInfo, name: &str) -> Option<(&'static str, &'static str)> {
    crate::app_facts::MORPH_TO.iter().find(|(class, relation, ..)| *class == info.class && *relation == name).map(|(.., kind, id)| (*kind, *id))
}

/// Whether a relation is a `morphTo()`.
pub fn is_morph_to(info: &ModelInfo, name: &str) -> bool {
    morph_to(info, name).is_some()
}

/// What `->associate($owner)` of a `morphTo()` gives the columns of the class and of the key.
pub fn associated(info: &ModelInfo, name: &str, owner: &Value) -> Result<Option<Vec<(Value, Value)>>> {
    let Some((kind, id)) = morph_to(info, name) else { return Ok(None) };
    if *owner == Null {
        return Ok(Some(vec![(text(id), Null), (text(kind), Null)]));
    }
    let class = model(owner).ok_or_else(|| format!("->associate() of {}, which is not a model", shown(owner)))?.class;
    let named = crate::app_facts::MORPH_OWNERS.iter().find(|(of, relation, target, _)| *of == info.class && *relation == name && *target == class);
    // The relation's column where the model has a value in it.
    let key = match named {
        Some((.., column)) => match attribute(owner, column)? {
            value if value.truthy() => value,
            _ => key(owner)?,
        },
        None => key(owner)?,
    };
    Ok(Some(vec![(text(id), key), (text(kind), text(morph_name(&class)?))]))
}

/// Whether nothing is behind a `morphTo()`, whose property is null then.
fn is_unowned(found: &Model, name: &str) -> bool {
    let of = |end: &str| {
        let column = format!("{}_{end}", snake(name));
        found.attributes.iter().find(|(known, _)| *known == column).map(|(_, stored)| *stored == Null)
    };
    matches!((of("type"), of("id")), (Some(true), Some(_)) | (Some(_), Some(true)))
}

/// The query of a `morphTo()`, whose columns say the class and the key.
fn morph_query(found: &Model, name: &str) -> Result<Option<Value>> {
    let of = |end: &str| {
        let column = format!("{}_{end}", snake(name));
        found.attributes.iter().find(|(known, _)| *known == column).map(|(_, stored)| stored.clone())
    };
    let (Some(class), Some(id)) = (of("type"), of("id")) else { return Ok(None) };
    if class == Null || id == Null {
        return Err(format!("needs PHP (->{name}() of {}, which has none)", short(&found.class)).into());
    }
    let named = string(&class)?;
    let class = crate::app_facts::MORPH_CLASSES.iter().find(|(_, morph)| *morph == named).map_or(named.as_str(), |(class, _)| *class);
    let related = info(class).map_err(|_| format!("needs PHP (->{name} of {}: no model is a {named})", short(&found.class)))?;
    let owner = crate::app_facts::MORPH_OWNERS.iter().find(|(owner, relation, target, _)| *owner == found.class && *relation == name && *target == related.class);
    let column = owner.map_or(related.key, |(.., column)| *column);
    query_method(&query_of(related)?, "where", &[text(column), id]).map(Some)
}

/// Whether a relation gives one model or a list.
fn relation_is_one(class: &str, name: &str) -> bool {
    crate::app_facts::ONE.iter().any(|(owner, relation)| *owner == class && *relation == name)
}

/// What the model's class reads instead of a column, or of nothing, in PHP. It is empty when that has no Rust form.
fn accessor(info: &ModelInfo, name: &str) -> Option<&'static str> {
    MODEL_METHODS.get(&(info.class, format!("get:{name}").as_str())).copied()
}

pub fn has_accessor(info: &ModelInfo, name: &str) -> bool {
    accessor(info, name).is_some()
}

fn read_by(info: &ModelInfo, name: &str, source: &'static str, value: &Value, found: &Model, stored: Value) -> Result<Value> {
    if source.is_empty() {
        return Err(format!("needs PHP (->{name} of {}: an accessor that has no Rust form)", short(info.class)).into());
    }
    let attributes = Array(found.attributes.iter().map(|(column, value)| (text(column), value.clone())).collect());
    let read = run_source(info.class, name, source, vec![value.clone(), stored, attributes])?;
    let of = crate::factories::RETURNS.iter().find(|(class, method, _)| *class == info.class && method.strip_prefix("get:") == Some(name));
    objects::read(of.map(|(.., of)| format!("enum:{of}")).as_deref(), &read);
    Ok(read)
}

pub fn model_property(value: &Value, name: &str) -> Result<Value> {
    if *value == Null {
        return Err(super::read_of_null(name));
    }
    let found = model(value).ok_or_else(|| format!("->{name} of {} needs PHP", shown(value)))?;
    let info = info(&found.class)?;
    if let Some((_, stored)) = found.attributes.iter().find(|(column, _)| column == name) {
        if let Some(source) = accessor(info, name) {
            return read_by(info, name, source, value, &found, stored.clone());
        }
        if let Some(read) = super::packages::translation(info, name, stored)? {
            return Ok(read);
        }
        let read = cast_get(info, name, stored.clone(), &found.attributes)?;
        objects::read(cast_of(info, name), &read);
        return Ok(read);
    }
    // The cast reads a column that the model doesn't have too.
    if info.php_casts.iter().any(|(column, cast)| *column == name && super::reads_null(cast)) {
        return cast_get(info, name, Null, &found.attributes);
    }
    events::has_read(value, name)?;
    if let Some(known) = events::relation(value, name) {
        if events::is_collection(value, name) {
            objects::read(Some("collection"), &known);
        }
        return Ok(known);
    }
    if let Some(value) = events::property(value, name)? {
        return Ok(value);
    }
    if let Some(pivot) = STATE.with_borrow(|state| state.pivots.iter().rev().find(|(model, accessor, _)| model == value && accessor == name).map(|(_, _, pivot)| pivot.clone())) {
        return Ok(pivot);
    }
    if is_unowned(&found, name) {
        return fallback(value, name);
    }
    if let Some(query) = relation_query(value, name)? {
        let one = relation_is_one(info.class, name);
        let read = read_relation(value, name, &query)?;
        objects::read((!one).then_some("collection"), &read);
        return Ok(read);
    }
    if name == "exists" {
        return Ok(Bool(found.exists));
    }
    // `$user->fullName` and `$user->full_name` are one accessor for Laravel.
    let snaked = snake(name);
    let is_accessor = || [name, &snaked].iter().any(|own| crate::app_facts::ACCESSORS.contains(&(info.class, *own)));
    for own in [name, &snaked] {
        if let Some(source) = accessor(info, own).filter(|source| !source.is_empty()) {
            return read_by(info, own, source, value, &found, Null);
        }
    }
    // `morphTo()`: the columns say the class and the key, unless the class is one that no model has.
    let of = |end: &str| {
        let column = format!("{}_{end}", snake(name));
        found.attributes.iter().find(|(known, _)| *known == column).map(|(_, stored)| stored.clone())
    };
    if let (Some(class), Some(id)) = (of("type"), of("id")) {
        if class == Null || id == Null {
            return Ok(Null);
        }
        let named = string(&class)?;
        let class = crate::app_facts::MORPH_CLASSES.iter().find(|(_, morph)| *morph == named).map_or(named.as_str(), |(class, _)| *class);
        let related = self::info(class).map_err(|_| format!("needs PHP (->{name} of {}: no model is a {named})", short(&found.class)))?;
        events::load(value, name);
        let owner = crate::app_facts::MORPH_OWNERS.iter().find(|(owner, relation, target, _)| *owner == info.class && *relation == name && *target == related.class);
        return match owner {
            Some((.., column)) => php(&format!("\\{}::query()->where($column, $id)->first()", related.class), vec![text(column), id]),
            None => php(&format!("\\{}::query()->find($id)", related.class), vec![id]),
        };
    }
    // A column that nobody gave the model yet, or that its query didn't select.
    if !is_accessor() && table_columns(info.table).is_ok_and(|columns| columns.iter().any(|column| column == name)) {
        return Ok(Null);
    }
    // Of a model that keeps its other columns in one of JSON, which hasn't this one.
    if super::tenancy::is_virtual(info.class, name) && !is_accessor() && !class_has_method(info.class, name) {
        return Ok(Null);
    }
    // Neither the table nor the class has it: PHP reads null. What a query adds has names of its own.
    let is_added = ["pivot_", "laravel_", "_count", "_exists", "_sum_", "_avg_", "_min_", "_max_"].iter().any(|part| name.contains(part));
    let is_joined = name.contains('_') || name.contains(|letter: char| letter.is_ascii_uppercase());
    let is_relation = crate::app_facts::RELATED.iter().any(|(class, relation, _)| *class == info.class && *relation == name);
    if is_joined && !is_added && !is_accessor() && !is_relation && !class_has_method(info.class, name) && table_columns(info.table).is_ok() {
        return Ok(Null);
    }
    Err(format!("needs PHP (->{name} of {}: an accessor, or a relation of a kind that has no Rust form)", short(&found.class)).into())
}

// --- Factories --------------------------------------------------------------------

/// What a method of the application's factory has before the name of its parent's, as factories.rs writes it.
const PARENT: &str = "parent_";

/// A method that the application writes in a factory.
fn written_method(factory: &Value, own: &ModelInfo, method: &str, given: &[Value]) -> Result<Value> {
    let source = FACTORY_METHODS.get(&(own.class, method)).ok_or("a method")?;
    let given = std::iter::once(factory.clone()).chain(given.iter().cloned()).collect();
    run_written(source, given, || format!("the factory of {}, ->{method}()", short(own.class)))
}

/// `$this` in what the factory of a model writes: its own properties, and its methods.
pub const FACTORY_OF: &str = "the factory of ";

pub fn factory_object(info: &ModelInfo) -> Result<Value> {
    let mut properties = Vec::new();
    for (_, name, source) in crate::factories::FACTORY_METHODS.iter().filter(|(class, name, _)| *class == info.class && name.starts_with('$')) {
        properties.push((name[1..].to_owned(), invoke(&code_of(source)?, vec![Null])?));
    }
    Ok(super::object(&format!("{FACTORY_OF}{}", info.class), properties))
}

/// A method that the factory calls on itself while it makes a row.
fn of_factory(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, _)) = super::plain_object(target) else { return Ok(None) };
    let Some(class) = class.strip_prefix(FACTORY_OF) else { return Ok(None) };
    if let ("getRandomRecycledModel", [class]) = (name, args) {
        return Ok(Some(recycled(&string(class)?).unwrap_or(Null)));
    }
    let Some(source) = FACTORY_METHODS.get(&(class, name)) else {
        return factory_method(&array!["__factory" => list![class, list![], list![], Null]], name, args).map(Some);
    };
    code_of(source).and_then(|function| invoke(&function, std::iter::once(target.clone()).chain(args.iter().cloned()).collect())).map(Some)
}

thread_local! {
    /// The models that `->recycle()` gave to the factory whose rows are being made.
    static RECYCLED: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Runs what makes the rows of a factory. Each factory has the models of its own `->recycle()`, and what it had before
/// is there again after it.
pub fn recycling<T>(models: Vec<Value>, make: impl FnOnce() -> T) -> T {
    let _before = Restored(RECYCLED.replace(models));
    make()
}

struct Restored(Vec<Value>);

impl Drop for Restored {
    fn drop(&mut self) {
        RECYCLED.set(std::mem::take(&mut self.0));
    }
}

/// `$factory->getRandomRecycledModel($class)`: one of those of that very class.
fn recycled(class: &str) -> Option<Value> {
    let of_class: Vec<Value> = RECYCLED.with_borrow(|models| models.iter().filter(|one| model(one).is_some_and(|found| found.class == class.trim_start_matches('\\'))).cloned().collect());
    let one = super::next_random() as usize % of_class.len().max(1);
    of_class.into_iter().nth(one)
}

/// The model that a factory given as a parent stands for: one of `->recycle()`, or a new one whose own parents may be.
pub fn recycled_or_made(factory: &Value) -> Result<Value> {
    let parts = items_of(factory.plain_entry(&text("__factory")).ok_or("expected a factory")?);
    if let Some(found) = recycled(&string(&parts[0])?) {
        return Ok(found);
    }
    factory_method(&with_recycled(factory)?, "create", &[])
}

/// The same for the parent of a row by its class.
pub fn recycled_or_new(class: &str) -> Result<Value> {
    if RECYCLED.with_borrow(Vec::is_empty) && !is_configured(class)? {
        return create(class, &[], Vec::new());
    }
    recycled_or_made(&super::new_factory(class)?)
}

/// A factory with the models that the one that asks for it has.
fn with_recycled(factory: &Value) -> Result<Value> {
    match RECYCLED.with_borrow(Clone::clone) {
        models if models.is_empty() => Ok(factory.clone()),
        models => factory_method(factory, "recycle", &[make_list(models)]),
    }
}

/// `Model::factory()`: `["__factory" => [class, states, relations, count]]`. A state is
/// `["state", name, arguments]`, `["columns", [...]]` or `["sequence", [[...], ...], number]`; a relation,
/// `["for", name, parent]` or `["has", name, factory, pivot]`.
pub fn factory_method(factory: &Value, name: &str, args: &[Value]) -> Result<Value> {
    let parts = items_of(factory.plain_entry(&text("__factory")).ok_or("expected a factory")?);
    let [class, states, relations, count] = parts.as_slice() else { return Err("expected a factory".into()) };
    let class = string(class)?;
    let own = info(&class)?;
    let (mut states, mut relations, mut count) = (states.clone(), relations.clone(), count.clone());
    // A factory with a create() of its own, whose `parent::create()` is Laravel's.
    let (name, from_own) = name.strip_prefix(PARENT).map_or((name, false), |name| (name, true));
    if !from_own && has_method(own, "create") {
        if name == "create" {
            return written_method(factory, own, name, args);
        }
        if name == "createOne" {
            return written_method(&array!["__factory" => list![class.as_str(), states, relations, Null]], own, "create", args);
        }
    }
    // Its second argument is the model that a factory with for() or has() makes it of.
    let args = match args {
        [attributes, Null] if name == "create" => std::slice::from_ref(attributes),
        args => args,
    };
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
        if relation_kind(own, relation).is_none() && morph_to(own, relation).is_none() {
            return Err(Box::new(Failed(format!("Call to undefined method {class}::{relation}()"))));
        }
        Ok(())
    };
    match (name, args) {
        ("count" | "times", [number]) => count = Int(int_of(number)?),
        ("state" | "set", [Text(column), value]) if name == "set" => states.push_item(list!["columns", Array(vec![(Text(column.clone()), value.clone())])])?,
        ("state", [sequence]) if plain_object(sequence).is_some_and(|(class, _)| class == steps::ROWS) => {
            let rows = plain_object(sequence).and_then(|(_, properties)| properties.into_iter().find(|(name, _)| name == "rows")).ok_or("the rows of a sequence")?.1;
            states.push_item(list!["sequence", rows, new_sequence()])?;
        }
        ("state", [Array(columns)]) => states.push_item(list!["columns", Array(columns.clone())])?,
        ("state", [function @ Callback(_)]) => states.push_item(list!["function", function.clone()])?,
        // A factory in Rust makes the parents of its row itself.
        ("recycle", [first, ..]) if made_here()? => {
            let given = if model(first).is_some() { args.to_vec() } else { vec![first.clone()] };
            let mut models = Vec::new();
            for one in &given {
                match one {
                    Array(items) if model(one).is_none() => models.extend(items.iter().map(|(_, one)| one.clone())),
                    one => models.push(one.clone()),
                }
            }
            if let Some(other) = models.iter().find(|one| model(one).is_none()) {
                return Err(format!("needs PHP (->recycle() of {})", shown(other)).into());
            }
            states.push_item(list!["recycle", make_list(models)])?;
        }
        ("recycle", _) => return Err("needs PHP (->recycle() of a factory)".into()),
        ("afterCreating", [function @ Callback(_)]) => states.push_item(list!["after", function.clone()])?,
        ("afterMaking", [function @ Callback(_)]) if made_here()? => states.push_item(list!["making", function.clone()])?,
        ("afterMaking", [_]) => return Err("needs PHP (->afterMaking() of a factory)".into()),
        ("when" | "unless", [condition, function @ Callback(_), rest @ ..]) => {
            let condition = &super::asked(condition, factory)?;
            let chosen = if condition.truthy() == (name == "when") { Some(function) } else { rest.first() };
            let Some(chosen) = chosen else { return Ok(factory.clone()) };
            let made = invoke(chosen, vec![factory.clone(), condition.clone()])?;
            return Ok(if made == Null { factory.clone() } else { made });
        }
        // The factory has a create() in place of Laravel's, which it calls by the other name.
        ("create", given) if given.len() <= 1 && has_method(own, "create") => {
            let source = FACTORY_METHODS.get(&(own.class, "create")).ok_or("a method")?;
            if source.is_empty() {
                return Err(format!("needs PHP (the factory of {} has a create() of its own)", short(own.class)).into());
            }
            let given = vec![factory.clone(), given.first().cloned().unwrap_or(list![]), Null];
            return code_of(source).and_then(|function| invoke(&function, given)).map_err(|error| {
                if is_refusal(&error.to_string()) || error.is::<Failed>() { error } else { format!("needs PHP (the factory of {}, ->create(): {error})", short(own.class)).into() }
            });
        }
        ("createOne", _) if has_method(own, "create") => {
            return factory_method(&array!["__factory" => list![class.as_str(), states, relations, Null]], "create", args);
        }
        ("createRows", [given, _]) => return create_all(own, &states, &relations, &count, array_items(given.clone())),
        ("newModel", []) => return unsaved(own, Vec::new()),
        ("getRawAttributes", [_]) => return all_of(own, &states, &relations, &Null, Vec::new(), Made::Columns),
        ("callAfterCreating", [models, parent]) => {
            let functions = functions_of(&states_of(&states)?, "after");
            items_of(models).iter().try_for_each(|made| after_creating(&functions, made, parent))?;
            return Ok(Null);
        }
        // `self::new()` in a method of the factory: another one, without what this one has.
        ("new", given) if given.len() <= 1 => return static_call(&class, "factory", given)?.ok_or_else(|| "a factory".into()),
        // The columns as they are, with the keys of the parents that they make.
        ("raw", given) if given.len() <= 1 => {
            let given = array_items(given.first().cloned().unwrap_or(Null));
            return all_of(own, &states, &relations, &count, given, Made::Columns);
        }
        ("make" | "makeOne", given) if given.len() <= 1 => {
            if name == "makeOne" {
                count = Null;
            }
            return make_all(own, &states, &relations, &count, array_items(given.first().cloned().unwrap_or(Null)));
        }
        ("sequence" | "forEachSequence", rows) if !rows.is_empty() && rows.iter().all(|row| matches!(row, Array(_) | Callback(_))) => {
            if name == "forEachSequence" {
                count = Int(rows.len() as i64);
            }
            states.push_item(list!["sequence", make_list(rows.to_vec()), new_sequence()])?;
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
        ("trashed", given) if given.len() <= 1 && own.deleted_at.is_some() => {
            let time = match given.first() {
                None | Some(Null) => super::time_method(&now(), "subDay", &[])?,
                Some(time) => time.clone(),
            };
            states.push_item(list!["columns", array![own.deleted_at.unwrap_or_default() => time]])?;
        }
        (state, given) if !(has_method(own, state) && (cfg!(not(php_application)) || made_here()?)) && (own.states.iter().any(|(name, _)| *name == state) || crate::app_facts::STATES.contains(&(own.class, state))) => {
            // Before any row is made, and any event runs.
            if !made_here()? && !typed(own.class)?.states.contains(&state) {
                return Err(format!("the factory of {} in Rust has no state {state}", short(own.class)).into());
            }
            states.push_item(list!["state", state, make_list(given.to_vec())])?;
        }
        ("create" | "createOne" | "createQuietly" | "createMany", given) if given.len() <= 1 => {
            if name == "createQuietly" {
                return quietly(|| factory_method(factory, "create", args));
            }
            let given = given.first().cloned().unwrap_or(Null);
            if name == "createMany" {
                let rows = match &given {
                    Int(count) => (0..*count).map(|_| list![]).collect(),
                    Array(rows) => rows.iter().map(|(_, row)| row.clone()).collect::<Vec<_>>(),
                    _ => return Err("createMany() without its rows".into()),
                };
                let one = array!["__factory" => list![class.as_str(), states, relations, Null]];
                return Ok(make_list(rows.into_iter().map(|row| factory_method(&one, "create", &[row])).collect::<Result<_>>()?));
            }
            if name == "createOne" {
                count = Null;
            }
            return create_all(own, &states, &relations, &count, array_items(given));
        }
        (method, given) if !from_own && has_method(own, method) => return written_method(factory, own, method, given),
        // What the methods of the application ask of Laravel's factory.
        ("getRawAttributes", given) if given.len() <= 1 => {
            let made = make_all(own, &states, &relations, &Null, Vec::new())?;
            let columns = model(&made).ok_or("expected a model")?.attributes;
            return Ok(Array(columns.iter().map(|(column, _)| Ok((text(column), model_property(&made, column)?))).collect::<Result<_>>()?));
        }
        ("callAfterCreating", [models, ..]) => {
            let functions = functions_of(&states_of(&states)?, "after");
            items_of(models).iter().try_for_each(|made| after_creating(&functions, made, &Null))?;
            return Ok(Null);
        }
        (magic, given) if (magic.starts_with("has") || magic.starts_with("for")) && magic.len() > 3 => {
            let mut letters = magic[3..].chars();
            let relation: String = letters.next().map(|first| first.to_lowercase().chain(letters).collect()).unwrap_or_default();
            need(&relation)?;
            let related = related_class(own, &relation)?;
            let mut children = super::new_factory(related)?;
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

/// A factory whose rows are of that model: its functions get it after the attributes, or after the row.
fn made_for(factory: &Value, parent: &Value) -> Result<Value> {
    let mut parts = items_of(factory.plain_entry(&text("__factory")).ok_or("expected a factory")?);
    parts[1].push_item(list!["parent", parent.clone()])?;
    Ok(array!["__factory" => make_list(parts)])
}

thread_local! {
    /// How many rows took something from each sequence. A factory and those made from it have one Sequence in PHP.
    static SEQUENCES: std::cell::RefCell<std::collections::HashMap<i64, usize>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// The number of a sequence that no other one has.
fn new_sequence() -> Value {
    static LAST: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    Int(LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// How many rows a sequence had before this one.
fn next_of(sequence: &Value) -> Result<usize> {
    let number = int_of(sequence)?;
    Ok(SEQUENCES.with_borrow_mut(|taken| {
        let taken = taken.entry(number).or_default();
        *taken += 1;
        *taken - 1
    }))
}

/// Calls the functions of `->afterCreating()` with a row that the factory made.
fn after_creating(functions: &[&Value], made: &Value, parent: &Value) -> Result<()> {
    functions.iter().try_for_each(|function| invoke(function, vec![made.clone(), parent.clone()]).map(drop))
}

/// The states of a factory, each with its kind, as they are: a sequence of a thousand rows is not copied for each of them.
fn states_of(states: &Value) -> Result<Vec<(String, Vec<&Value>)>> {
    fn parts(list: &Value) -> Vec<&Value> {
        if let Array(items) = list { items.iter().map(|(_, item)| item).collect() } else { Vec::new() }
    }
    parts(states).into_iter().map(parts).map(|state| Ok((string(state.first().ok_or("a state without its kind")?)?, state))).collect()
}

/// The functions that a factory keeps in its states of this kind.
fn functions_of<'a>(states: &[(String, Vec<&'a Value>)], kind: &str) -> Vec<&'a Value> {
    states.iter().filter(|(known, state)| known == kind && state.len() > 1).map(|(_, state)| state[1]).collect()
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
    joined(info, name).map(|_| Relation::Pivot)
}

fn related_class(info: &ModelInfo, name: &str) -> Result<&'static str> {
    crate::app_facts::RELATED.iter().find(|(class, relation, _)| *class == info.class && *relation == name).map(|(_, _, related)| *related).ok_or_else(|| format!("{} has no relation {name}", short(info.class)).into())
}

/// Whether each new factory of the model runs a `configure()` here.
pub fn is_configured(class: &str) -> Result<bool> {
    Ok(made_here()? && has_method(info(class)?, "configure"))
}

/// Whether the factory of a model has this method, other than its states.
fn has_method(info: &ModelInfo, name: &str) -> bool {
    FACTORY_METHODS.contains_key(&(info.class, name))
}

/// What a factory gives: rows, models without theirs, or only the columns.
#[derive(Clone, Copy)]
enum Made {
    Rows,
    Models,
    Columns,
}

fn create_all(info: &'static ModelInfo, states: &Value, relations: &Value, count: &Value, given: Vec<(Value, Value)>) -> Result<Value> {
    all_of(info, states, relations, count, given, Made::Rows)
}

/// `->make()`: the models without their rows. Their parents have theirs, and what `has()` gives waits for a row.
fn make_all(info: &'static ModelInfo, states: &Value, relations: &Value, count: &Value, given: Vec<(Value, Value)>) -> Result<Value> {
    all_of(info, states, relations, count, given, Made::Models)
}

fn all_of(info: &'static ModelInfo, states: &Value, relations: &Value, count: &Value, given: Vec<(Value, Value)>, made_as: Made) -> Result<Value> {
    let models = items_of(states).iter().map(items_of).filter(|state| state[0] == text("recycle")).flat_map(|state| items_of(&state[1])).collect();
    recycling(models, || all_with(info, states, relations, count, given, made_as))
}

fn all_with(info: &'static ModelInfo, states: &Value, relations: &Value, count: &Value, given: Vec<(Value, Value)>, made_as: Made) -> Result<Value> {
    // The model that `->has()` of another factory makes these rows for.
    let parent = items_of(states).iter().map(items_of).rfind(|state| state[0] == text("parent")).map_or(Null, |state| state[1].clone());
    let is_factory = |value: &Value| value.plain_entry(&text("__factory")).is_some();
    let relations: Vec<Vec<Value>> = items_of(relations).iter().map(items_of).collect();
    // The parents first: one for all the rows, and any state may still replace its key.
    let mut parents = Vec::new();
    for relation in relations.iter().filter(|relation| relation[0] == text("for")) {
        let name = string(&relation[1])?;
        if let Some((kind, id)) = morph_to(info, &name) {
            let parent = if is_factory(&relation[2]) { recycled_or_made(&relation[2])? } else { relation[2].clone() };
            let class = model(&parent).ok_or("a parent that is not a model")?.class;
            parents.push((text(kind), text(morph_name(&class)?)));
            parents.push((text(id), key(&parent)?));
            continue;
        }
        let Some(Relation::Parent(foreign, owner)) = relation_kind(info, &name) else {
            return Err(format!("needs PHP (->for() through {} of {})", shown(&relation[1]), short(info.class)).into());
        };
        let parent = if is_factory(&relation[2]) { recycled_or_made(&relation[2])? } else { relation[2].clone() };
        parents.push((text(foreign), attribute(&parent, owner)?));
    }
    let states = states_of(states)?;
    let (making, after) = (functions_of(&states, "making"), functions_of(&states, "after"));
    let one = |index: i64| -> Result<Value> {
        let mut layers = Vec::new();
        if !parents.is_empty() {
            layers.push(Layer::Raw(super::by_name(parents.clone())?));
        }
        for (kind, state) in &states {
            if matches!(kind.as_str(), "after" | "making" | "recycle" | "parent") {
                continue;
            }
            layers.push(match kind.as_str() {
                "function" => Layer::Function(state[1].clone(), Vec::new(), parent.clone()),
                "state" => Layer::State(string(state[1])?, items_of(state[2])),
                "sequence" => {
                    let Array(rows) = state[1] else { return Err("a sequence without its rows".into()) };
                    let index = next_of(state[2])?;
                    match &rows[index % rows.len()].1 {
                        function @ Callback(_) => {
                            let sequence = object("Illuminate\\Database\\Eloquent\\Factories\\Sequence", vec![("index".into(), Int(index as i64)), ("count".into(), Int(rows.len() as i64))]);
                            // One that reads the attributes waits for them, as a state does.
                            if closure_of(function).is_some_and(|function| function.params.len() > 1 || function.params.iter().any(|param| param.variadic)) {
                                Layer::Function(function.clone(), vec![sequence], parent.clone())
                            } else {
                                Layer::Raw(super::by_name(array_items(invoke(function, vec![sequence])?))?)
                            }
                        }
                        row => Layer::Raw(super::by_name(array_items(row.clone()))?),
                    }
                }
                _ => Layer::Raw(super::by_name(array_items(state[1].clone()))?),
            });
        }
        // PHP merges the states before any of their values reaches the database: one that the next takes the place
        // of may not even be of the type of its column.
        let mut later = given.iter().map(|(column, _)| string(column)).collect::<Result<Vec<String>>>()?;
        for layer in layers.iter_mut().rev() {
            match layer {
                Layer::Columns(row, _) | Layer::Raw(row) => {
                    row.retain(|(column, _)| !later.contains(column));
                    later.extend(row.iter().map(|(column, _)| column.clone()));
                }
                // What a state gives may come from the columns before it.
                Layer::State(..) | Layer::Function(..) => later.clear(),
            }
        }
        // What raw() gives is as it was given. A row takes it as the casts of its model leave it.
        if !matches!(made_as, Made::Columns) {
            let last = layers.iter().rposition(|layer| matches!(layer, Layer::State(..) | Layer::Function(..))).unwrap_or(0);
            for (at, layer) in layers.iter_mut().enumerate() {
                if let Layer::Raw(row) = layer {
                    let given = std::mem::take(row);
                    let row = stored_or_waiting(info, given.clone())?;
                    // The models of PHP in Rust read it in their states alone.
                    *layer = Layer::Columns(row, if at < last || !cfg!(php_application) { given } else { Vec::new() });
                }
            }
        }
        let unsaved = |layers: Vec<Layer>| -> Result<Value> {
            let (mut row, mut before) = new_row(info.class, Some(layers), given.clone())?;
            if let Made::Columns = made_as {
                // Without the model's own defaults, which its new() gives.
                row.retain(|(column, value)| !info.defaults.iter().any(|(name, _)| name == column) || !before.iter().any(|(name, default)| name == column && default == value));
                return Ok(Array(row.into_iter().map(|(column, value)| (text(&column), value)).collect()));
            }
            events::cast(info, &mut row, &mut before)?;
            let made = remember(Model { class: info.class.to_owned(), attributes: row, exists: false, original: Vec::new() });
            for function in &making {
                invoke(function, vec![made.clone()])?;
            }
            Ok(made)
        };
        if let Made::Models | Made::Columns = made_as {
            return unsaved(layers);
        }
        // What `afterMaking()` does is done to the model before its row is written.
        let made = if making.is_empty() {
            insert_model(info.class, true, layers, given.clone())?
        } else {
            // The model itself is saved: its columns are as the row stores them, and a cast would encode them again.
            with_its_key(info, |key| {
                let made = unsaved(layers)?;
                if let Some(key) = key {
                    let mut found = model(&made).ok_or("expected a model")?;
                    if !found.attributes.iter().any(|(column, _)| column == info.key) {
                        found.attributes.push((info.key.to_owned(), key));
                        replace(&made, found);
                    }
                }
                save_as_its_own(&made, !quiet())?;
                Ok(made)
            })?
        };
        for relation in relations.iter().filter(|relation| relation[0] == text("has")) {
            let name = string(&relation[1])?;
            match relation_kind(info, &name) {
                Some(Relation::Children(foreign, local)) => {
                    let children = factory_method(&made_for(&with_recycled(&relation[2])?, &made)?, "state", &[array![foreign => attribute(&made, local)?]])?;
                    factory_method(&children, "create", &[])?;
                }
                Some(Relation::Pivot) => {
                    let children = if is_factory(&relation[2]) { factory_method(&made_for(&with_recycled(&relation[2])?, &made)?, "create", &[])? } else { relation[2].clone() };
                    let children = if let Array(_) = children { children } else { list![children] };
                    pivot(&made, &name, "attach", &[children, relation[3].clone()])?;
                }
                _ => return Err(format!("needs PHP (->has() through {name} of {})", short(info.class)).into()),
            }
        }
        after_creating(&after, &made, &parent)?;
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
    match (facade(class), name, args) {
        ("Date" | "Carbon" | "CarbonImmutable", "setTestNow", [] | [Null]) => return crate::browser_data::clock(None).map(|()| Some(Null)),
        ("Date" | "Carbon" | "CarbonImmutable", "setTestNow", [time]) => return crate::browser_data::clock(Some(parse_time(&string(time)?)?)).map(|()| Some(Null)),
        _ => {}
    }
    if matches!(facade(class), "Mail" | "Queue" | "Bus" | "Notification" | "Http" | "Event" | "Storage" | "Sanctum" | "Schema") {
        // The application in Rust is in this process, with its fakes; the server of the one in PHP is told of them.
        if !cfg!(php_application) || !cfg!(rust_events) && facade(class) != "Sanctum" {
            return Ok(None);
        }
        return Err(format!("needs PHP ({}::{name}(): the page is served by another process)", short(class)).into());
    }
    // `UserFactory::new()` is `User::factory()`.
    if name == "new" && args.len() <= 1 {
        let class = class.trim_start_matches('\\');
        if let Some((_, model)) = crate::factories::FACTORY_CLASSES.iter().find(|(factory, _)| *factory == class || !class.contains('\\') && short(factory) == class) {
            return static_call(model, "factory", args);
        }
    }
    // A static method that the factory writes, for the tests as well as for itself.
    let factory = crate::factories::FACTORY_CLASSES.iter().find(|(factory, _)| *factory == class.trim_start_matches('\\'));
    if let Some((_, model)) = factory {
        if let Some(source) = FACTORY_METHODS.get(&(*model, name)) {
            return invoke(&code_of(source)?, std::iter::once(factory_object(info(model)?)?).chain(args.iter().cloned()).collect()).map(Some);
        }
    }
    // A model that a test adds a scope to needs PHP, so each one has those of its class when it starts again.
    if name == "clearBootedModels" && args.is_empty() && (info(class).is_ok() || class.trim_start_matches('\\') == "Illuminate\\Database\\Eloquent\\Model") {
        return Ok(Some(Null));
    }
    let Ok(info) = info(class) else { return Ok(None) };
    if let ("hasGlobalScope", [scope]) = (name, args) {
        let scope = match super::plain_object(scope) {
            Some((class, _)) => class,
            None => string(scope)?,
        };
        // Another one may be there in PHP, where the application adds it while it runs.
        if !info.scopes.contains(&scope.trim_start_matches('\\')) {
            return Err(format!("needs PHP (whether {} has the global scope {scope})", short(info.class)).into());
        }
        return Ok(Some(Bool(true)));
    }
    if let Some((_, _, source)) = crate::factories::MODEL_METHODS.iter().find(|(class, method, _)| *class == info.class && method.strip_prefix("::") == Some(name)) {
        return run_source(info.class, name, source, args.to_vec()).map(Some);
    }
    if let ("withoutEvents", [function @ Callback(_)]) = (name, args) {
        return quietly(|| invoke(function, Vec::new())).map(Some);
    }
    // Eloquent writes no dates of this model meanwhile: only what the function gives.
    if let ("withoutTimestamps", [function @ Callback(_)]) = (name, args) {
        return events::undated(info.class, || invoke(function, Vec::new())).map(Some);
    }
    if name == "factory" {
        let (count, state) = match args {
            [] => (Null, None),
            [count @ Int(_)] => (count.clone(), None),
            [state @ Array(_)] | [Null, state @ Array(_)] => (Null, Some(state)),
            [count @ Int(_), state @ Array(_)] => (count.clone(), Some(state)),
            _ => return Err(format!("{}::factory() with these arguments", short(class)).into()),
        };
        let mut factory = array!["__factory" => list![info.class, list![], list![], count]];
        // configure(), as Factory::new() calls it, unless the model writes the factory's rows with it.
        if is_configured(info.class)? {
            factory = factory_method(&factory, "configure", &[])?;
        }
        return Ok(Some(match state {
            Some(state) => factory_method(&factory, "state", std::slice::from_ref(state))?,
            None => factory,
        }));
    }
    match (name, args) {
        ("create", [Array(attributes)]) => return insert_model(info.class, false, Vec::new(), assignable(info, attributes.clone())?).map(Some),
        ("forceCreate", [Array(attributes)]) => return insert_model(info.class, false, Vec::new(), attributes.clone()).map(Some),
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
        ("url", [path]) => text(format!("{}/{}", crate::browser_data::origin(), string(path)?.trim_matches('/')).trim_end_matches('/')),
        ("context", []) => Object(u64::MAX),
        // The class that the adapter gives the test in PHP, which the step here names itself.
        ("requireContext", [_]) => Null,
        ("today", []) => text(&format!("{} 00:00:00", &now()[..10])),
        ("lang_path", rest @ ([] | [_])) => {
            let folder = if std::path::Path::new(crate::app_facts::ROOT).join("resources/lang").is_dir() { "resources/lang" } else { "lang" };
            let below = rest.first().filter(|path| path.truthy()).map(|path| Ok::<_, Box<dyn std::error::Error>>(format!("/{}", string(path)?.trim_start_matches('/')))).transpose()?;
            text(&format!("{}/{folder}{}", crate::app_facts::ROOT, below.unwrap_or_default()))
        }
        ("base_path" | "app_path" | "database_path" | "resource_path" | "public_path" | "config_path", rest @ ([] | [_])) => {
            let folder = match name { "base_path" => "", "app_path" => "/app", "database_path" => "/database", "resource_path" => "/resources", "public_path" => "/public", _ => "/config" };
            let path = rest.first().map(string).transpose()?.unwrap_or_default();
            let path = path.trim_start_matches('/');
            text(&format!("{}{folder}{}{path}", crate::app_facts::ROOT, if path.is_empty() { "" } else { "/" }))
        }
        // A test runs from the folder of its project.
        ("getcwd", []) => text(crate::app_facts::ROOT),
        ("realpath", [path]) => match std::fs::canonicalize(string(path)?) {
            Ok(found) => text(found.to_str().ok_or("a path that is no text")?),
            Err(_) => Bool(false),
        },
        ("file_exists", [path]) => Bool(std::path::Path::new(&string(path)?).exists()),
        ("touch", [path, time]) => {
            let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(u64::try_from(int_of(time)?)?);
            let file = std::fs::OpenOptions::new().create(true).append(true).open(string(path)?);
            Bool(file.and_then(|file| file.set_modified(time)).is_ok())
        }
        ("is_file", [path]) => Bool(std::path::Path::new(&string(path)?).is_file()),
        ("is_dir", [path]) => Bool(std::path::Path::new(&string(path)?).is_dir()),
        ("is_readable", [path]) => {
            let path = std::path::PathBuf::from(string(path)?);
            Bool(if path.is_dir() { std::fs::read_dir(&path).is_ok() } else { std::fs::File::open(&path).is_ok() })
        }
        ("databaseSoftState", [subject, columns, Null, column, wanted @ ..]) => {
            let mut conditions = Vec::new();
            // A model, or its class, that is soft deleted says its column.
            let mut own = None;
            let table = if let Some(found) = model(subject) {
                let info = info(&found.class)?;
                own = info.deleted_at;
                conditions.push((text(key_name(info)?), key(subject)?));
                info.table.to_owned()
            } else {
                if let Text(class) = subject {
                    own = info(&String::from_utf8_lossy(class)).ok().and_then(|info| info.deleted_at);
                }
                super::table_of(subject)?
            };
            let column = own.map_or_else(|| column.clone(), text);
            conditions.extend(array_items(columns.clone()));
            let mut parts: Vec<Value> = conditions.into_iter().map(|(column, value)| list![column, "=", value]).collect();
            // assertSoftDeleted(), or assertNotSoftDeleted() with false.
            let deleted = wanted.first().is_none_or(Value::truthy);
            parts.push(list![column, if deleted { "!=" } else { "=" }, Null]);
            let mut binds = Vec::new();
            let filter = where_sql(&table, &parts, &mut binds)?;
            Bool(number(&format!("SELECT count(*) FROM {} AS t{filter}", quoted(&table)?), binds)? > 0)
        }
        _ => return Ok(None),
    }))
}

pub fn application_path(url: &str) -> Result<Value> {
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
    let route_key = |value: &Value, field: Option<&str>| -> Result<Value> {
        let Some(found) = model(value) else { return Ok(value.clone()) };
        attribute(value, field.or(info(&found.class)?.route_key).ok_or_else(|| format!("needs PHP (getRouteKey() of {})", short(&found.class)))?)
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
                let value = route_key(&given.remove(at).1, fields.iter().find(|(name, _)| *name == parameter).map(|(_, field)| *field))?;
                path.push_str(&url_encode(&string(&value)?, false));
            }
            None if optional => {}
            None => return Err(Box::new(Failed(format!("Missing required parameter for [Route: {name}] [URI: {uri}] [Missing parameter: {parameter}].")))),
        }
        rest = &rest[close + 1..];
    }
    path.push_str(rest);
    let mut path = if path.len() > 1 { path.trim_end_matches('/').to_owned() } else { path };
    // What is left goes after the path: the named ones as Arr::query() writes them, and then the others alone.
    let (mut named, mut alone) = (Vec::new(), Vec::new());
    for (key, value) in &given {
        let value = route_key(value, None)?;
        if let Text(_) = key {
            super::query_pairs(&string(key)?, &value, &mut named)?;
        } else {
            alone.push(url_encode(&string(&value)?, false));
        }
    }
    let query = named.iter().map(|(key, value)| format!("{}={}", url_encode(key, false), url_encode(value, false))).chain(alone).collect::<Vec<_>>().join("&");
    if !query.trim_matches('&').is_empty() {
        path.push_str(&format!("?{}", query.trim_matches('&')));
    }
    let relative = matches!(args.get(1), Some(Bool(false)));
    Ok(text(&if relative { path } else { format!("{}{}", crate::browser_data::origin(), if path == "/" { "" } else { &path }) }))
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if let Some(value) = of_factory(target, name, args)? {
        return Ok(Some(value));
    }
    if let Some(value) = overridden(target, name, args)? {
        return Ok(Some(value));
    }
    if *target == Object(u64::MAX) {
        if !crate::browser_data::PAGE {
            return Ok(None);
        }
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
            #[cfg(not(php_application))]
            _ => return Ok(None),
            #[cfg(php_application)]
            ("travel", _) => return Err("needs PHP ($this->travel(): give $this->travelTo() the date)".into()),
            // What changes the application of the test, or asks it something without the page.
            #[cfg(php_application)]
            _ if cfg!(rust_events) || name.starts_with("with") || matches!(name, "get" | "post" | "put" | "patch" | "delete" | "options" | "call" | "json" | "getJson" | "postJson" | "putJson" | "patchJson" | "deleteJson" | "artisan" | "seed" | "mock" | "spy" | "partialMock" | "swap" | "instance") => {
                return Err(format!("needs PHP ($this->{name}(): the page is served by another process)").into());
            }
            #[cfg(php_application)]
            _ => return Ok(None),
        }));
    }
    let Some(found) = model(target) else { return Ok(None) };
    let info = info(&found.class)?;
    Ok(Some(match (name, args) {
        ("delete", []) => delete(target, false)?,
        ("forceDelete", []) => delete(target, true)?,
        ("trashed", []) if soft_deletes(info) => Bool(attribute(target, info.deleted_at.unwrap_or_default())? != Null),
        ("restore", []) if soft_deletes(info) => {
            if !events::after(info, "restoring", target)? {
                return Ok(Some(Bool(false)));
            }
            fill(target, &[(text(info.deleted_at.unwrap_or_default()), Null)])?;
            let saved = save_as_its_own(target, true)?;
            if saved {
                events::after(info, "restored", target)?;
            }
            Bool(saved)
        }
        ("fresh", _) if !found.exists => Null,
        // With these relations, read again.
        ("fresh", [first, ..]) => {
            let relations = if let Array(_) = first { first.clone() } else { make_list(args.to_vec()) };
            let row = super::rust_backend::call_method(target, "fresh", Vec::new())?;
            if row != Null {
                super::rust_backend::call_method(&row, "load", vec![relations])?;
            }
            row
        }
        ("fresh", []) => match read_key(info, &row_key(target)?)? {
            Some(attributes) => events::retrieved(vec![remember(kept(&found.class, attributes))])?.remove(0),
            None => Null,
        },
        // `fresh(['quote'])`, `fresh('lines', 'tax')`: the row again with these relations.
        ("fresh", _) => {
            let again = method(target, "fresh", &[])?.unwrap_or(Null);
            if again != Null {
                method(&again, "load", args)?;
            }
            again
        }
        ("updateQuietly", [Array(changes)]) => {
            if !found.exists {
                return Ok(Some(Bool(false)));
            }
            fill(target, &assignable(info, changes.clone())?)?;
            Bool(save(target, false)?)
        }
        // Without a row it is of the whole table, as in PHP.
        ("increment" | "decrement", [_, ..]) if !found.exists => query_method(&query_of(info)?, name, args)?,
        ("increment" | "decrement", [column, rest @ ..]) if rest.len() <= 1 => {
            let by = rest.first().map_or(Ok(1), int_of)?;
            let by = if name == "increment" { by } else { -by };
            let named = string(column)?;
            let mine = Int(int_of(&attribute(target, &named)?)? + by);
            // The row gets the number over its own, and nothing else of what this model has.
            let written = match read_key(info, &row_key(target)?)? {
                None => None,
                Some(row) => {
                    let stored = row.iter().find(|(name, _)| *name == named).map_or(Ok(0), |(_, stored)| int_of(stored))?;
                    replace(target, kept(&found.class, row.clone()));
                    let written = fill(target, &[(column.clone(), Int(stored + by))]).and_then(|_| events::without(&["saving", "saved"], || save(target, true)));
                    let told = model(target).ok_or("expected a model")?.attributes;
                    replace(target, found);
                    let written = written?;
                    // PHP keeps in the model what a listener gives to it, and writes only the number.
                    if events::of_test_any(info, &["updating", "updated"]) || info.events.iter().any(|(event, _)| matches!(*event, "updating" | "updated")) {
                        let is_changed = |(name, value): &(String, Value)| match name {
                            name if *name == named => written && int_of(value).ok() != Some(stored + by),
                            name if Some(name.as_str()) == info.updated_at => false,
                            name => row.iter().find(|(known, _)| known == name).map(|(_, known)| known) != Some(value),
                        };
                        if told.iter().any(is_changed) || read_key(info, &row_key(target)?)?.is_some_and(|row| row.iter().any(is_changed)) {
                            return Err(format!("needs PHP (->{name}() of {}, whose listener changes the model)", short(info.class)).into());
                        }
                    }
                    Some(written)
                }
            };
            fill(target, &[(column.clone(), mine)])?;
            if written != Some(false) {
                events::method(target, "syncOriginalAttribute", std::slice::from_ref(column))?;
            }
            match written {
                None => Int(0),
                Some(true) => Int(1),
                Some(false) => Bool(false),
            }
        }
        ("getAttribute", [column]) => model_property(target, &string(column)?)?,
        ("setAttribute", [column, value]) => {
            fill(target, &[(column.clone(), value.clone())])?;
            target.clone()
        }
        ("newQuery" | "newModelQuery", []) if !has_own(info, name) => query_of(info)?,
        ("getRawOriginal", [column]) => found.original.iter().find(|(name, _)| text(name) == *column).map_or(Null, |(_, value)| value.clone()),
        ("deleteQuietly", []) => quietly(|| delete(target, false))?,
        ("forceDeleteQuietly", []) => quietly(|| delete(target, true))?,
        ("restoreQuietly", []) => quietly(|| method(target, "restore", &[]))?.ok_or("a model that is not soft deleted")?,
        ("touch", []) => match info.updated_at.filter(|_| events::stamps(Some(target))) {
            Some(updated) => {
                fill(target, &[(text(updated), text(&now()))])?;
                Bool(save_as_its_own(target, true)?)
            }
            None => Bool(false),
        },
        ("load" | "loadMissing", relations) => {
            let relations = relations_named(relations);
            if name == "load" {
                // Each one is read again, once for all the paths that begin with it.
                for (relation, _) in relations.iter().filter(|(relation, function)| matches!(relation, Text(_)) && !matches!(function, Callback(_))) {
                    events::forget(target, string(relation)?.split(['.', ':']).next().unwrap_or_default());
                }
            }
            for (relation, function) in relations {
                if matches!(function, Callback(_)) {
                    let relation = string(&relation)?;
                    if name == "load" || events::relation(target, &relation).is_none() {
                        load_only(target, &relation, &function)?;
                    }
                    continue;
                }
                if let Text(_) = relation {
                    read_now(target, &string(&relation)?)?;
                }
            }
            target.clone()
        }
        ("toArray" | "attributesToArray", []) if !has_own(info, name) => array_with(target, name == "toArray")?,
        ("unreadNotifications", []) if morph(info.class, "notifications").is_some() => query_method(&relation_query(target, "notifications")?.ok_or("a relation")?, "whereNull", &[text("read_at")])?,
        ("getMorphClass", []) => text(morph_name(info.class)?),
        (relation, []) if relation_kind(info, relation).is_some() || morph(info.class, relation).is_some() => array!["__relation" => list![target.clone(), relation]],
        // A method of a query on a model asks the whole table, and not its row: `$model->first()` is the first of all.
        (
            "first" | "firstOrFail" | "find" | "findOrFail" | "where" | "whereIn" | "whereNotIn" | "whereNull" | "whereNotNull" | "whereKey" | "whereHas" | "orderBy" | "orderByDesc" | "latest" | "oldest"
            | "get" | "pluck" | "count" | "exists" | "doesntExist" | "firstWhere",
            _,
        ) if !has_own(info, name) => query_method(&query_of(info)?, name, args)?,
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
        /// Whether a method changes a date among them, and those that one may have, by their place.
        static KNOWN: std::cell::RefCell<Vec<(u64, Option<bool>)>> = const { std::cell::RefCell::new(Vec::new()) };
        static CHANGED: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
        static LAST: std::cell::RefCell<Kind> = const { std::cell::RefCell::new(Kind::Plain) };
        /// The dates and the cases that the step read, as the evaluator has them.
        static SEEN: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
        /// The objects that the step got, each beside its value.
        static GIVEN: std::cell::RefCell<Vec<(Value, Held)>> = const { std::cell::RefCell::new(Vec::new()) };
        /// The days that the test wrote as a text, `'2026-11-16'`: a date that PHP makes always has its hour here.
        static DAYS: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
        /// The collections among them, by their place.
        static COLLECTIONS: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
        /// The cases among them, and those that the PHP names or makes, with their enum.
        static CASES: std::cell::RefCell<Vec<(String, Value)>> = const { std::cell::RefCell::new(Vec::new()) };
        /// The lists that helpers of the project gave for a method in this step: PHP's arrays, and no collections.
        static LISTS: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
        /// The dates and the cases in the collections that the step got: how they are written here, and what the test has.
        static ITEMS: std::cell::RefCell<Vec<(Value, Value)>> = const { std::cell::RefCell::new(Vec::new()) };
        /// What a function called by the step gave last, with its kind.
        static ANSWERED: std::cell::RefCell<Option<(Value, Option<Kind>)>> = const { std::cell::RefCell::new(None) };
        /// What a method of a class of the tests, read from its PHP, gave last, with the kind that it declares.
        static DECLARED: std::cell::RefCell<Option<(String, Value, Kind)>> = const { std::cell::RefCell::new(None) };
        /// The case that the last argument of a method is, for the method of a service that a listener calls.
        static HANDED: std::cell::RefCell<Option<(String, Value)>> = const { std::cell::RefCell::new(None) };
        /// The columns that `$model->only()` read last, with what each one is.
        static PARTS: std::cell::RefCell<Vec<(Value, Value, Kind)>> = const { std::cell::RefCell::new(Vec::new()) };
        /// What the step read from the cache that may be an object of PHP, and all that is in it: each value beside what
        /// the test has for it. None: the application wrote it, and doesn't say.
        static READ: std::cell::RefCell<Vec<(Value, Option<Value>)>> = const { std::cell::RefCell::new(Vec::new()) };
        /// The variables of the step that no part of it writes, as the test has them.
        static NAMES: std::cell::RefCell<Vec<(String, Value)>> = const { std::cell::RefCell::new(Vec::new()) };
        /// The parameters of the function that runs whose call says what they are, as the test would have them.
        static PARAMS: std::cell::RefCell<Vec<(String, Value)>> = const { std::cell::RefCell::new(Vec::new()) };
        /// The variables that the function that runs, or one that it calls, wrote.
        static WRITTEN_TO: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
        /// What the arguments of the next call are, as far as their expressions say it.
        static PASSED: std::cell::RefCell<Vec<Option<Value>>> = const { std::cell::RefCell::new(Vec::new()) };
        /// What the test gave to the `from()` of a data class.
        static WRITTEN: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
    }

    /// Notes what the arguments of a call are, for the function of the tests that gets them: a text that is written there
    /// and no case of an enum, or the case. What a column or a helper gave stays unknown.
    pub(in crate::rust_backend) fn passing(sources: &[super::super::Expr], args: &[Value], is_text: impl Fn(&super::super::Expr) -> bool) {
        use super::super::Expr;
        let known = |(source, value): (&Expr, &Value)| match source {
            _ if !matches!(value, Text(_) | Int(_)) => None,
            Expr::Literal(_) => Some(value.clone()),
            Expr::Variable(name) => parameter(name, value).or_else(|| is_text(source).then(|| value.clone())).or_else(|| variable(name, value).filter(|was| held(was).is_some())),
            Expr::Constant(..) | Expr::Static(..) => match kind_of(source, value) {
                Some(Kind::Case(class)) => Some(hold(Held::Case(class, value.clone()))),
                _ => None,
            },
            _ => is_text(source).then(|| value.clone()),
        };
        PASSED.set(if sources.len() == args.len() { sources.iter().zip(args).map(known).collect() } else { Vec::new() });
    }

    pub fn passed() -> Vec<Option<Value>> {
        PASSED.take()
    }

    fn parameter(name: &str, value: &Value) -> Option<Value> {
        PARAMS.with_borrow(|params| params.iter().find(|(known, arg)| known == name && opened(arg) == *value).map(|(_, arg)| arg.clone()))
    }

    /// What a variable of the step, a parameter or one of their entries got, as the test has it. None for any other value.
    fn got(expression: &super::super::Expr, value: &Value) -> Option<Value> {
        use super::super::Expr;
        let found = match expression {
            Expr::Variable(name) => parameter(name, value).or_else(|| {
                let written = WRITTEN_TO.with_borrow(|written| written.contains(name));
                NAMES.with_borrow(|names| names.iter().find(|(known, _)| known == name && !written).map(|(_, arg)| arg.clone()))
            })?,
            Expr::Index(of, key) => {
                let Expr::Literal(key) = &**key else { return None };
                let all = match &**of {
                    Expr::Variable(name) => PARAMS.with_borrow(|params| params.iter().find(|(known, _)| known == name).map(|(_, arg)| arg.clone()))?,
                    _ => return None,
                };
                all.plain_entry(key)?.clone()
            }
            _ => return None,
        };
        Some(found).filter(|found| opened(found) == *value)
    }

    /// Whether the test itself wrote the value, which is then no object. The next `passing_written` tells it to a function.
    pub fn is_written(expression: &super::super::Expr, value: &Value) -> bool {
        WRITTEN.set(got(expression, value).filter(|got| held(got).is_none()));
        WRITTEN.with_borrow(Option::is_some)
    }

    pub fn passing_written(value: &Value) {
        PASSED.set(WRITTEN.take().filter(|written| opened(written) == *value).map(Some).into_iter().collect());
    }

    /// Whether the step got a collection with these items.
    pub fn is_given_collection(items: &Value) -> bool {
        GIVEN.with_borrow(|given| given.iter().any(|(open, held)| matches!(held, Held::Collection(_)) && open == items))
    }

    /// Notes that a function wrote one of its variables, which is no more what its call gave.
    pub fn wrote(name: &str) {
        PARAMS.with_borrow_mut(|params| params.retain(|(known, _)| known != name));
        WRITTEN_TO.with_borrow_mut(|written| if !written.iter().any(|known| known == name) { written.push(name.to_owned()) });
    }

    /// The columns that `$model->only()` gives, as it reads them, keeping what each one is.
    pub fn parts(columns: impl Iterator<Item = Result<(Value, Value)>>) -> Result<Vec<(Value, Value)>> {
        let mut found = Vec::new();
        for column in columns {
            // A method or a property of the model reads no cast.
            let (name, value) = column?;
            let kind = if SEEN.with_borrow(|seen| seen.last() == Some(&value)) { LAST.with_borrow(Clone::clone) } else { Kind::Plain };
            LAST.set(Kind::Plain);
            found.push((name, value, kind));
        }
        PARTS.set(found.clone());
        Ok(found.into_iter().map(|(name, value, _)| (name, value)).collect())
    }

    /// Notes that the value is a case of this enum.
    pub fn case(class: &str, value: &Value) {
        let case = (class.trim_start_matches('\\').to_owned(), value.clone());
        CASES.with_borrow_mut(|cases| {
            if !cases.contains(&case) {
                cases.push(case);
            }
        });
    }

    /// Notes the cases that a constant has, which pass for their texts as those of a column do.
    pub fn cases(class: &str, all: &Value) {
        let Array(items) = all else { return };
        for (_, value) in items {
            case(class, value);
            SEEN.with_borrow_mut(|seen| seen.push(value.clone()));
        }
        LAST.set(Kind::Plain);
    }

    /// Notes the case that a method gets as its last argument. What the others are, the last column that was read doesn't
    /// tell: their cases stay unknown there.
    pub fn hand(sources: &[super::super::Expr], args: &[Value]) {
        HANDED.set(match (sources.last(), args.last()) {
            (Some(source), Some(value)) if sources.len() == args.len() => enum_of(source, value).map(|class| (class, value.clone())),
            _ => None,
        });
    }

    pub fn handed() -> Option<(String, Value)> {
        HANDED.take()
    }

    /// The only enum that has this case among those that the step read.
    fn only_case(value: &Value) -> Option<String> {
        CASES.with_borrow(|cases| {
            let mut owners = cases.iter().filter(|(_, case)| case == value).map(|(owner, _)| owner);
            let first = owners.next()?;
            owners.all(|owner| owner == first).then(|| first.clone())
        })
    }

    pub fn begin() {
        LAST.set(Kind::Plain);
        SEEN.take();
        CASES.take();
        ANSWERED.take();
        DECLARED.take();
        LISTS.take();
        PARTS.take();
        READ.take();
        PARAMS.take();
        PASSED.take();
        WRITTEN_TO.take();
    }

    /// The PHP of a helper, which leaves what the step read as it was.
    pub fn aside<T>(work: impl FnOnce() -> T) -> T {
        let (last, seen, cases, parts, names) = (LAST.replace(Kind::Plain), SEEN.take(), CASES.take(), PARTS.take(), NAMES.take());
        let done = work();
        NAMES.set(names);
        LAST.set(last);
        SEEN.set(seen);
        CASES.set(cases);
        PARTS.set(parts);
        done
    }

    pub fn read(cast: Option<&str>, value: &Value) {
        let cast = cast.unwrap_or_default();
        if let (Some(class), Array(items)) = (super::super::enums_of(cast), value) {
            items.iter().for_each(|(_, item)| case(class, item));
            LAST.set(if cast.contains("AsEnumCollection") { Kind::Collection } else { Kind::Plain });
            return;
        }
        let (kind, rest) = cast.split_once(':').unwrap_or((cast, ""));
        let lower = kind.to_ascii_lowercase();
        let kind = match lower.as_str() {
            _ if *value == Null => Kind::Plain,
            "enum" => Kind::Case(rest.trim_start_matches('\\').to_owned()),
            "timestamp" => Kind::Plain,
            name if DATES.contains(&name) => Kind::Date,
            _ if crate::app_facts::CAST_DATES.contains(&kind.trim_start_matches('\\')) => Kind::Date,
            "collection" => Kind::Collection,
            _ if kind.trim_start_matches('\\') == super::super::laravel_data::COLLECTION => Kind::Collection,
            _ => Kind::Plain,
        };
        if matches!(kind, Kind::Date | Kind::Case(_)) {
            SEEN.with_borrow_mut(|seen| seen.push(value.clone()));
        }
        if let Kind::Case(class) = &kind {
            case(class, value);
        }
        LAST.set(kind);
    }

    /// Whether a value has a case of an enum in it, which is its value here and PHP writes as `\\Status::Open`.
    pub fn has_case(expression: &super::super::Expr, value: &Value) -> bool {
        fn within(value: &Value, cases: &[(String, Value)]) -> bool {
            matches!(value, Array(items) if items.iter().any(|(_, item)| within(item, cases))) || cases.iter().any(|(_, case)| case == value)
        }
        matches!(kind_of(expression, value), Some(Kind::Case(_))) || CASES.with_borrow(|cases| within(value, cases))
    }

    /// The enum of the case that `$model->name` read last.
    pub fn last_enum() -> Option<String> {
        LAST.with_borrow(|last| if let Kind::Case(class) = last { Some(class.clone()) } else { None })
    }

    /// The enum of the case that an expression gave.
    pub fn enum_of(expression: &super::super::Expr, case: &Value) -> Option<String> {
        if let Some(Kind::Case(class)) = kind_of(expression, case) {
            return Some(class);
        }
        if !matches!(expression, super::super::Expr::Variable(_)) {
            return None;
        }
        // A case that the test gave to the step, unless it gave another object with the same value.
        GIVEN.with_borrow(|given| {
            let mut owners = given.iter().filter(|(open, _)| open == case).map(|(_, found)| if let Held::Case(class, _) = found { Some(class) } else { None });
            let first = owners.next()??;
            owners.all(|other| other == Some(first)).then(|| first.clone())
        })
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

    /// A case of an enum as the test has it, for what a helper of the project gives.
    pub fn enum_object(class: &str, value: Value) -> Value {
        hold(Held::Case(class.trim_start_matches('\\').to_owned(), value))
    }

    fn held(value: &Value) -> Option<Held> {
        let Object(id) = value else { return None };
        if *id == u64::MAX {
            return None;
        }
        HELD.with_borrow(|held| held.get(usize::try_from(id.checked_sub(HANDLES)?).ok()?).cloned())
    }

    /// What a failed assertion says of the object.
    pub fn told(value: &Value) -> Option<String> {
        Some(match held(value)? {
            Held::Case(class, case) => format!("the case {} of {}", shown(&case), short(&class)),
            Held::Date(date) => format!("the date {date}"),
            Held::Collection(items) => format!("the collection {}", shown(&items)),
        })
    }

    fn is_day(value: &Value) -> bool {
        matches!(value, Text(day) if day.len() == 10 && day.iter().enumerate().all(|(at, byte)| if matches!(at, 4 | 7) { *byte == b'-' } else { byte.is_ascii_digit() }))
    }

    pub fn given(args: &[Value]) {
        // An expression comes with its values in a list.
        let values = args.iter().flat_map(|arg| match arg {
            Array(items) => items.iter().map(|(_, item)| item).collect(),
            arg => vec![arg],
        });
        fn within(value: &Value, found: &mut Vec<(Value, Held)>, items: &mut Vec<(Value, Value)>) {
            if let Some(one) = held(value) {
                if let (Held::Collection(_), Object(id)) = (&one, value) {
                    COLLECTIONS.with_borrow_mut(|collections| if !collections.contains(id) { collections.push(*id) });
                }
                if let Held::Collection(Array(inside)) = &one {
                    items.extend(inside.iter().filter(|(_, item)| held(item).is_some()).map(|(_, item)| (opened(item), item.clone())));
                }
                found.push((opened(value), one));
            } else if let Array(parts) = value {
                parts.iter().for_each(|(_, item)| within(item, found, items));
            }
        }
        fn days(value: &Value) {
            match value {
                Array(items) => items.iter().for_each(|(_, item)| days(item)),
                value if is_day(value) => DAYS.with_borrow_mut(|known| known.push(value.clone())),
                _ => {}
            }
        }
        DAYS.take();
        args.iter().for_each(days);
        COLLECTIONS.take();
        let (mut found, mut items) = (Vec::new(), Vec::new());
        values.for_each(|value| within(value, &mut found, &mut items));
        GIVEN.set(found);
        ITEMS.set(items);
    }

    /// Calls a function of the test in Rust, whose steps have what they get, with the items of a collection as it has them.
    pub fn handing<T>(args: Vec<Value>, call: impl FnOnce(Vec<Value>) -> T) -> T {
        let (given, items, read, names) = (GIVEN.take(), ITEMS.take(), READ.take(), NAMES.take());
        let args = args.into_iter().map(|arg| items.iter().find(|(open, _)| *open == arg).map_or(arg, |(_, item)| item.clone())).collect();
        let done = call(args);
        GIVEN.set(given);
        ITEMS.set(items);
        READ.set(read);
        NAMES.set(names);
        done
    }

    /// `$value instanceof Class` of what the evaluator has as a text, a number or a list. None: it isn't one of these.
    pub(in crate::rust_backend) fn instance(expression: &super::super::Expr, value: &Value, class: &str) -> Result<Option<bool>> {
        if !matches!(value, Text(_) | Int(_) | Array(_)) {
            return Ok(None);
        }
        let class = class.trim_start_matches('\\');
        if may_be_read(expression) {
            match status_of(expression, value) {
                Some(Some(Array(_))) => return Ok(Some(false)),
                Some(Some(was)) => if let Some(found) = held(&was) {
                    return Ok(Some(of(&found, class)));
                },
                Some(None) => return Err(Box::new(Unsure(format!("needs PHP (whether what the application wrote in the cache is a {})", short(class))))),
                None => {}
            }
        }
        if let super::super::Expr::Variable(name) = expression {
            if let Some(was) = parameter(name, value) {
                return Ok(held(&was).map(|found| of(&found, class)).or(Some(false).filter(|_| is_a_kind(class))));
            }
        }
        if let (super::super::Expr::Literal(_), true) = (expression, is_a_kind(class)) {
            return Ok(Some(false));
        }
        if let Some(found) = GIVEN.with_borrow(|given| given.iter().find(|(open, _)| open == value).map(|(_, found)| found.clone())) {
            return Ok(Some(of(&found, class)));
        }
        // The item of a collection that the step got, in the function that `map()` or `every()` calls with it.
        if let Some(found) = ITEMS.with_borrow(|items| items.iter().find(|(open, _)| open == value).and_then(|(_, item)| held(item))) {
            return Ok(Some(of(&found, class)));
        }
        let found = match kind_of(expression, value) {
            Some(Kind::Case(own)) => Some(Held::Case(own, value.clone())),
            Some(Kind::Date) => Some(Held::Date(String::new())),
            Some(Kind::Collection) => Some(Held::Collection(Null)),
            Some(Kind::Plain) | None => None,
        };
        if let Some(found) = found {
            return Ok(Some(of(&found, class)));
        }
        if CASES.with_borrow(|known| known.iter().any(|(owner, case)| owner == class && case == value)) {
            return Ok(Some(true));
        }
        // A column with a cast reads as its day too, and is a date in PHP.
        let is_date = matches!(short(class), "Carbon" | "CarbonImmutable" | "CarbonInterface" | "DateTimeInterface");
        if is_date && is_day(value) && DAYS.with_borrow(|days| days.contains(value)) && !SEEN.with_borrow(|seen| seen.contains(value)) {
            return Ok(Some(false));
        }
        let own = matches!(value, Array(items) if matches!(items.as_slice(), [(Text(key), _)] if key.starts_with(b"__")));
        let could = match value {
            Array(_) => !own && matches!(short(class), "Collection" | "Enumerable" | "Arrayable"),
            // A value that no case has is no case.
            _ => is_date || (is_enum(class) || matches!(short(class), "BackedEnum" | "UnitEnum")) && is_value_of_a_case(value),
        };
        if !could && is_a_kind(class) && !is_date && !matches!(value, Array(_)) {
            return Ok(Some(false));
        }
        if could { Err(Box::new(Unsure(format!("needs PHP (whether {} is a {})", shown(value), short(class))))) } else { Ok(None) }
    }

    /// Whether the class is an enum or what every enum is: a text and a number are none.
    fn is_a_kind(class: &str) -> bool {
        is_enum(class) || matches!(class, "BackedEnum" | "UnitEnum")
    }

    fn is_value_of_a_case(value: &Value) -> bool {
        crate::factories::ENUMS.iter().any(|(owner, _, case)| !crate::factories::CONSTANTS.contains(owner) && parse_json(case.as_bytes()).as_ref() == Some(value))
    }

    /// A value that is the same in the evaluator whether PHP has the object or what is in it.
    #[derive(Debug)]
    pub struct Unsure(String);

    impl std::fmt::Display for Unsure {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.0)
        }
    }

    impl std::error::Error for Unsure {}

    fn of(held: &Held, kind: &str) -> bool {
        match held {
            Held::Case(class, _) => kind == class || matches!(kind, "BackedEnum" | "UnitEnum"),
            Held::Date(_) => matches!(short(kind), "Carbon" | "CarbonImmutable" | "CarbonInterface" | "DateTimeInterface"),
            Held::Collection(_) => matches!(short(kind), "Collection" | "Enumerable"),
        }
    }

    /// What `$date->endOfDay()` has after the second, which its text here leaves out.
    const LAST_MOMENT: &str = ".999999";

    /// Which object the test gave for this text or array.
    pub(in crate::rust_backend) fn made(value: &Value) -> Option<super::super::Made> {
        use super::super::Made;
        fn has(value: &Value, given: &[(Value, Held)]) -> bool {
            match value {
                Array(items) => items.iter().any(|(_, item)| has(item, given)),
                value => given.iter().any(|(open, found)| matches!(found, Held::Date(_)) && open == value),
            }
        }
        GIVEN.with_borrow(|given| {
            if matches!(value, Array(_)) && !given.iter().any(|(open, _)| open == value) && has(value, given) {
                return Some(Made::Dates);
            }
            given.iter().find(|(open, _)| open == value).and_then(|(_, found)| match found {
                Held::Date(date) if date.ends_with(LAST_MOMENT) => Some(Made::End),
                Held::Date(_) => Some(Made::Date),
                Held::Collection(_) => Some(Made::Collection),
                Held::Case(..) => None,
            })
        })
    }

    /// Notes whether a method changes a date of the test, as one of Carbon, or makes another one. None: nothing says.
    pub fn noted(value: &Value, changes: Option<bool>) {
        if let (Object(id), Some(_)) = (value, date(value)) {
            KNOWN.with_borrow_mut(|known| known.push((*id, changes)));
        }
    }

    pub fn changes(value: &Value) -> Option<bool> {
        let Object(id) = value else { return None };
        KNOWN.with_borrow(|known| known.iter().rev().find(|(one, _)| one == id).and_then(|(_, changes)| *changes))
    }

    /// Whether the date of the test stops at the last moment of its second.
    pub fn is_end(value: &Value) -> bool {
        matches!(held(value), Some(Held::Date(date)) if date.ends_with(LAST_MOMENT))
    }

    /// A method of a step changed the date that the test holds.
    pub fn moved(handle: u64, date: &[u8], end: bool) {
        let mut date = String::from_utf8_lossy(date).into_owned();
        if end && date.len() == 19 {
            date.push_str(LAST_MOMENT);
        }
        HELD.with_borrow_mut(|held| {
            if let Some(one) = held.get_mut(handle.wrapping_sub(HANDLES) as usize) {
                *one = Held::Date(date.clone());
            }
        });
        GIVEN.with_borrow_mut(|given| given.push((opened(&Object(handle)), Held::Date(date))));
    }

    /// Notes that a method may have changed a date that the test holds with this text.
    pub fn changed(before: &Value) {
        let of_test = HELD.with_borrow(|held| {
            let same = |one: &Held| matches!(one, Held::Date(date) if text(date.strip_suffix(LAST_MOMENT).unwrap_or(date)) == *before);
            held.iter().enumerate().filter(|(_, one)| same(one)).map(|(index, _)| HANDLES + index as u64).collect::<Vec<_>>()
        });
        CHANGED.with_borrow_mut(|changed| changed.extend(of_test.into_iter().filter(|id| super::objects::changes(&Object(*id)) != Some(false))));
    }

    /// The collections that the step got, by their place. A function of the test that it calls has steps of its own.
    pub fn collections() -> Vec<u64> {
        COLLECTIONS.take()
    }

    /// The step changed the collection with these items: the test's has those that it has now, if the step knows them.
    pub fn changed_collection(given: &[u64], before: &Value, after: Option<&Value>) {
        let mut same = given.to_vec();
        same.retain(|id| opened(&Object(*id)) == *before);
        if same.is_empty() {
            // A function from a step before changed it: any of the test's with these items.
            same = (HANDLES..HANDLES + HELD.with_borrow(Vec::len) as u64).filter(|id| collection(&Object(*id)).is_some() && opened(&Object(*id)) == *before).collect();
            return CHANGED.with_borrow_mut(|changed| changed.extend(same));
        }
        let plain = |id: &u64| collection(&Object(*id)).is_some_and(|items| items == *before);
        match (same.as_slice(), after) {
            ([id], Some(after)) if plain(id) => HELD.with_borrow_mut(|held| {
                if let Some(one) = held.get_mut((*id - HANDLES) as usize) {
                    *one = Held::Collection(after.clone());
                }
            }),
            _ => CHANGED.with_borrow_mut(|changed| changed.extend(same)),
        }
    }

    /// A date or a collection that a step before changed, as this step can't tell, needs PHP.
    pub fn unchanged(args: &[Value]) -> Result<()> {
        fn is_changed(value: &Value, changed: &[u64]) -> bool {
            match value {
                Object(id) => changed.contains(id),
                Array(items) => items.iter().any(|(_, item)| is_changed(item, changed)),
                _ => false,
            }
        }
        let found = CHANGED.with_borrow(|changed| !changed.is_empty() && args.iter().any(|arg| is_changed(arg, changed)));
        if found { Err("needs PHP (a step before may have changed this date or collection)".into()) } else { Ok(()) }
    }

    pub fn date(value: &Value) -> Option<String> {
        if let Some(Held::Date(date)) = held(value) { Some(date.strip_suffix(LAST_MOMENT).unwrap_or(&date).to_owned()) } else { None }
    }

    pub fn collection(value: &Value) -> Option<Value> {
        if let Some(Held::Collection(items)) = held(value) { Some(items) } else { None }
    }

    pub fn is_case(value: &Value) -> bool {
        matches!(held(value), Some(Held::Case(..)))
    }

    /// The case that a parameter `?Status $status` got, whose value alone doesn't say that it is one.
    pub fn case_of_parameter(value: &Value, kind: &str) -> Option<Value> {
        let class = kind.strip_prefix('?').filter(|class| is_enum(class))?;
        matches!(value, Text(_) | Int(_)).then(|| enum_object(class, value.clone()))
    }

    /// Whether two arrays differ only where one has a case and the other its value: the evaluator has a case within an
    /// array as its value, unless what wrote it says that it is one, so it can't tell whether they are the same.
    pub fn may_be_cases(one: &Value, other: &Value) -> bool {
        fn alike(one: &Value, other: &Value) -> bool {
            let is = |case: &Value, value: &Value| matches!(held(case), Some(Held::Case(_, of)) if of == *value);
            match (one, other) {
                (Array(one), Array(other)) => one.len() == other.len() && one.iter().zip(other).all(|((key, one), (name, other))| key == name && alike(one, other)),
                _ => one == other || is(one, other) || is(other, one),
            }
        }
        matches!((one, other), (Array(_), Array(_))) && one != other && alike(one, other)
    }

    /// Whether the object is of a type that a parameter has: an enum, a date or a collection.
    pub fn is_of(value: &Value, kind: &str) -> bool {
        fn has_objects(value: &Value) -> bool {
            matches!(value, Array(items) if items.iter().any(|(_, item)| held(item).is_some() || has_objects(item)))
        }
        let Some(held) = held(value) else { return kind.trim_start_matches('?') == "array" && has_objects(value) };
        kind.trim_start_matches('?').split('|').any(|kind| of(&held, kind.trim_start_matches('\\')))
    }

    /// The value as the evaluator has it.
    pub fn opened(value: &Value) -> Value {
        match (value, held(value)) {
            (_, Some(Held::Date(date))) => text(date.strip_suffix(LAST_MOMENT).unwrap_or(&date)),
            (_, Some(Held::Case(_, case))) => case,
            (_, Some(Held::Collection(items))) => items,
            (Array(items), _) => Array(items.iter().map(|(key, item)| (key.clone(), opened(item))).collect()),
            _ => value.clone(),
        }
    }

    /// The same for the body of a request in JSON, where a date has the text that its toJSON() gives.
    pub fn in_json(value: &Value) -> Result<Value> {
        Ok(match (value, held(value)) {
            (_, Some(Held::Date(date))) => super::super::method(&text(&date), &super::super::Expr::Literal(Null), "toJSON", Vec::new())?,
            (_, Some(Held::Collection(items))) => in_json(&items)?,
            (Array(items), None) => Array(items.iter().map(|(key, item)| Ok((key.clone(), in_json(item)?))).collect::<Result<_>>()?),
            _ => opened(value),
        })
    }

    /// The dates of an array that a step writes, as the test holds a date.
    fn with_dates(expression: &super::super::Expr, value: &mut Value) {
        use super::super::{Expr, Made, Scope};
        if let (Some(written), Array(items)) = (written_list(expression), &mut *value) {
            if written.len() == items.len() {
                for ((_, item, _), (_, value)) in written.iter().zip(items) {
                    with_dates(item, value);
                }
            }
            return;
        }
        let known = match expression {
            Expr::Variable(_) => made(value),
            _ => Scope { locals: Vec::new() }.made(expression),
        };
        if let (Some(Made::Date | Made::End), Text(date)) = (known, &*value) {
            *value = hold(Held::Date(String::from_utf8_lossy(date).into_owned()));
        }
    }

    /// The cases within the rows that `->map(fn (Task $task) => ['kind' => $task->kind])->all()` writes, or
    /// `mapWithKeys()`, or a function of the test that gives that: the cast of the column says which are.
    fn with_cases(expression: &super::super::Expr, rows: &mut [(Value, Value)]) {
        use super::super::{Expr, Stmt};
        // They order the rows, or leave some out, and change none.
        const KEEP: [&str; 12] = ["all", "values", "sortKeys", "sortKeysDesc", "sortBy", "sortByDesc", "reverse", "filter", "reject", "take", "skip", "keyBy"];
        if let Some(class) = cases_in(expression) {
            for (_, item) in rows.iter_mut().filter(|(_, item)| matches!(item, Text(_) | Int(_))) {
                *item = enum_object(&class, item.clone());
            }
            return;
        }
        match expression {
            Expr::Method(list, name, ..) if KEEP.contains(&name.as_str()) => with_cases(list, rows),
            Expr::Method(_, name, args, _) if matches!(name.as_str(), "map" | "mapWithKeys") => {
                let [Expr::Lambda(params, body)] = args.as_slice() else { return };
                let Some(param) = params.first() else { return };
                let row = match (name.as_str(), &**body) {
                    ("map", row) => row,
                    (_, Expr::Array(entry)) => match entry.as_slice() {
                        [(_, row, false)] => row,
                        _ => return,
                    },
                    _ => return,
                };
                let Some(written) = written_list(row) else { return };
                let class = param.kind.trim_start_matches(['?', '\\']);
                let cast = |column: &str| crate::app_facts::CASTS.iter().find(|(owner, name, _)| *owner == class && *name == column)?.2.strip_prefix("enum:");
                for (_, row) in rows {
                    let Array(parts) = row else { continue };
                    if parts.len() != written.len() {
                        continue;
                    }
                    for ((_, item, _), (_, value)) in written.iter().zip(parts) {
                        let Expr::Property(of, column, _) = item else { continue };
                        if let (Expr::Variable(of), Text(_) | Int(_), Some(class)) = (&**of, &*value, cast(column)) {
                            if *of == param.name {
                                *value = enum_object(class, value.clone());
                            }
                        }
                    }
                }
            }
            Expr::Call(name, _) => {
                if let Ok(Some(function)) = super::super::php_function(name) {
                    if let Expr::Block(statements) = &function.body {
                        if let [Stmt::Return(Some(given))] = statements.as_slice() {
                            with_cases(given, rows);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// The enum whose cases are all the items of a list: `Status::cases()` with some left out, or what a function gives
    /// for each item, `fn (Status $status) => $status` or `fn ($value) => Status::from($value)`.
    fn cases_in(expression: &super::super::Expr) -> Option<String> {
        use super::super::Expr;
        const KEEP: [&str; 9] = ["all", "values", "toArray", "filter", "reject", "reverse", "take", "skip", "unique"];
        const KEPT_BY: [&str; 5] = ["array_filter", "array_values", "array_reverse", "array_slice", "collect"];
        let given = |function: &Expr| {
            let Expr::Lambda(params, body) = function else { return None };
            match (&**body, params.first()) {
                (Expr::Variable(name), Some(param)) if *name == param.name && is_enum(&param.kind) => Some(param.kind.trim_start_matches(['?', '\\']).to_owned()),
                (Expr::Static(class, from, _), _) if matches!(from.as_str(), "from" | "tryFrom") && is_enum(class) => Some(class.trim_start_matches('\\').to_owned()),
                _ => None,
            }
        };
        match expression {
            Expr::Static(class, name, args) if name == "cases" && args.is_empty() && is_enum(class) => Some(class.trim_start_matches('\\').to_owned()),
            Expr::Variable(name) => {
                let known = NAMES.with_borrow(|names| names.iter().find(|(known, _)| known == name).map(|(_, value)| value.clone()))?;
                let Array(items) = known else { return None };
                let mut classes = items.iter().map(|(_, item)| match held(item) {
                    Some(Held::Case(class, _)) => Some(class),
                    _ => None,
                });
                let first = classes.next()??;
                classes.all(|class| class.as_ref() == Some(&first)).then_some(first)
            }
            Expr::Call(name, args) => match (name.trim_start_matches('\\'), args.as_slice()) {
                ("array_map", [function, _]) => given(function),
                (name, [list, ..]) if KEPT_BY.contains(&name) => cases_in(list),
                _ => None,
            },
            Expr::Method(_, name, args, _) if name == "map" => given(args.first()?),
            Expr::Method(list, name, ..) if KEEP.contains(&name.as_str()) => cases_in(list),
            _ => None,
        }
    }

    fn enum_case(class: &str, case: &str) -> Option<String> {
        let class = class.trim_start_matches('\\');
        // A name alone is that of the only enum that is called so.
        let owner = enum_owner(class);
        crate::factories::ENUMS.iter().find(|(known, name, _)| *name == case && *known == owner).map(|(owner, ..)| (*owner).to_owned()).filter(|owner| !crate::factories::CONSTANTS.contains(&owner.as_str()))
    }

    pub fn is_enum(class: &str) -> bool {
        let class = class.trim_start_matches(['?', '\\']);
        crate::factories::ENUMS.iter().any(|(owner, ..)| *owner == class) && !crate::factories::CONSTANTS.contains(&class)
    }

    /// The enum whose case a static method gives: `Status::from('open')`, and a method of the application that says so.
    fn case_of(class: &str, method: &str) -> Option<String> {
        let class = class.trim_start_matches('\\');
        if matches!(method, "from" | "tryFrom") && is_enum(class) {
            return Some(class.to_owned());
        }
        let says = crate::factories::RETURNS.iter().find(|(owner, name, _)| *owner == class && name.strip_prefix("::") == Some(method)).map(|(.., of)| *of);
        let of_class = || crate::factories::CLASS_TYPES.iter().find(|(known, _)| known.strip_prefix(class).and_then(|rest| rest.strip_prefix("::")) == Some(method)).map(|(_, of)| *of);
        says.or_else(of_class).filter(|of| !matches!(*of, "array" | "collection")).map(str::to_owned)
    }

    /// What every model that has a method of this name says that it gives.
    fn given_by(method: &str) -> Option<&'static str> {
        let mut says = crate::factories::RETURNS.iter().filter(|(_, name, _)| *name == method).map(|(.., of)| *of);
        let first = says.next()?;
        says.all(|other| other == first).then_some(first)
    }

    /// The enum whose case it gives, of the methods of this name that several classes have: the only one with that case.
    fn case_given_by(method: &str, value: &Value) -> Option<String> {
        let has = |owner: &str| crate::factories::ENUMS.iter().any(|(of, _, case)| *of == owner && parse_json(case.as_bytes()).as_ref() == Some(value));
        let mut says = crate::factories::RETURNS.iter().filter(|(_, name, of)| *name == method && has(of)).map(|(.., of)| *of);
        let first = says.next()?;
        says.all(|other| other == first).then(|| first.to_owned())
    }

    /// What the method of a service says that it gives. The name alone tells of a call without its class, when all agree.
    fn of_service(class: Option<&str>, method: &str) -> Option<Kind> {
        let mut says = crate::factories::SERVICE_RETURNS.iter().filter(|(owner, name, _)| match class {
            Some(class) => *owner == class.trim_start_matches('\\') && name.strip_prefix("::") == Some(method),
            None => *name == method,
        });
        let (.., first) = says.next()?;
        if !says.all(|(.., other)| other == first) {
            return None;
        }
        Some(match *first {
            "array" => Kind::Plain,
            "collection" => Kind::Collection,
            "date" => Kind::Date,
            of => Kind::Case(of.to_owned()),
        })
    }

    /// The list that an expression writes: `[...]`, or what `(fn () => [...])()` gives.
    fn written_list(expression: &super::super::Expr) -> Option<&[(Option<super::super::Expr>, super::super::Expr, bool)]> {
        use super::super::Expr;
        match expression {
            Expr::Array(entries) => entries.iter().all(|(.., spread)| !spread).then_some(entries),
            Expr::Assign(_, value) => written_list(value),
            Expr::Invoke(function, _) => match &**function {
                Expr::Lambda(_, body) => written_list(body),
                _ => None,
            },
            _ => None,
        }
    }

    // What answers a text or an array of PHP's own.
    const TEXTS: &[&str] = &[
        "format", "isoFormat", "translatedFormat", "toDateString", "toDateTimeString", "toTimeString", "toIso8601String", "toISOString", "toIsoString", "toJSON", "toString", "diffForHumans", "getTimestamp", "timestamp", "value",
        "name", "implode", "join", "getKey", "getRouteKey",
    ];
    const ARRAYS: &[&str] = &["input", "raw", "getBindings", "files", "allFiles", "directories", "allDirectories", "first", "firstWhere", "last", "sole", "all", "toArray", "getAttributes", "getOriginal", "getChanges", "getDirty", "modelKeys", "json", "attributesToArray", "validated", "getTo", "getCc", "getArrayCopy", "errors", "getTranslations", "getMessages"];

    fn returned(class: &str, name: &str) -> Option<Kind> {
        let method = format!("{}::{name}", class.trim_start_matches('\\'));
        crate::factories::LIST_TYPES.iter().chain(crate::factories::CLASS_TYPES).find(|(known, kind)| *known == method && matches!(*kind, "array" | "collection")).map(|(_, kind)| if *kind == "array" { Kind::Plain } else { Kind::Collection })
    }

    /// What every class with a method of that name declares, for a call that doesn't say its class.
    fn declared(name: &str) -> Option<Kind> {
        // The models and the tests first: their methods are the ones that a step calls most.
        [crate::factories::LIST_TYPES, crate::factories::CLASS_TYPES].into_iter().find_map(|types| {
            let mut kinds = types.iter().filter(|(known, _)| known.rsplit_once("::").is_some_and(|(_, method)| method == name)).map(|(_, kind)| *kind).filter(|kind| matches!(*kind, "array" | "collection"));
            let first = kinds.next()?;
            kinds.all(|kind| kind == first).then_some(if first == "array" { Kind::Plain } else { Kind::Collection })
        })
    }

    fn reads_a_column(expression: &super::super::Expr) -> bool {
        use super::super::Expr;
        match expression {
            Expr::Property(..) | Expr::DynamicProperty(..) => true,
            Expr::Ternary(condition, then, other) => then.as_deref().is_some_and(reads_a_column) || then.is_none() && reads_a_column(condition) || reads_a_column(other),
            Expr::Binary("??", left, right) => reads_a_column(left) || reads_a_column(right),
            _ => false,
        }
    }

    /// Notes a list that a helper of the project gave for a method.
    pub fn listed_by_helper(value: &Value) {
        if matches!(value, Array(_)) {
            LISTS.with_borrow_mut(|answered| answered.push(value.clone()));
        }
    }

    /// Whether the items of a list are texts whatever they were read from: `->map->value->all()`,
    /// `->map(fn ($row) => $row->created_at->format('H:i'))->all()`, `->map(fn (Kind $kind) => $kind->value)`, or a function
    /// of the test that gives that.
    fn gives_texts(expression: &super::super::Expr) -> bool {
        use super::super::{Expr, Stmt};
        let text_of = |name: &str| TEXTS.contains(&name);
        match expression {
            Expr::Method(list, name, args, _) if args.is_empty() && matches!(name.as_str(), "all" | "values" | "toArray" | "filter" | "unique" | "sort" | "sortDesc" | "reverse") => gives_texts(list),
            Expr::Method(_, name, args, _) if name == "map" => match args.as_slice() {
                [Expr::Lambda(_, body)] => match &**body {
                    Expr::Method(_, read, ..) => text_of(read),
                    // Of a case, unless a model has a column of that name with a cast.
                    Expr::Property(_, read, _) => read == "value" && !crate::app_facts::CASTS.iter().any(|(_, column, _)| *column == "value"),
                    _ => false,
                },
                _ => false,
            },
            Expr::Property(proxy, name, false) if matches!(name.as_str(), "value" | "name") => matches!(&**proxy, Expr::Property(_, map, false) if map == "map"),
            Expr::Call(name, _) => match super::super::php_function(name) {
                Ok(Some(function)) => match &function.body {
                    Expr::Block(statements) => matches!(statements.as_slice(), [Stmt::Return(Some(given))] if gives_texts(given)),
                    _ => false,
                },
                _ => false,
            },
            _ => false,
        }
    }

    fn kind_of(expression: &super::super::Expr, value: &Value) -> Option<Kind> {
        use super::super::Expr;
        let last = || LAST.with_borrow(Clone::clone);
        let date = |name: &str| ["add", "sub", "startOf", "endOf", "set"].iter().any(|start| name.strip_prefix(start).is_some_and(|rest| rest.starts_with(|letter: char| letter.is_ascii_uppercase()))) || matches!(name, "copy" | "clone" | "toImmutable" | "toMutable" | "utc" | "modify" | "next" | "previous");
        let is_array = matches!(value, Array(_));
        // An array or a collection is a list here, and a date or a case a text or a number.
        let fits = |kind: Option<Kind>| kind.is_some_and(|kind| *value != Null && is_array == matches!(kind, Kind::Plain | Kind::Collection));
        Some(match expression {
            Expr::Constant(class, case) => enum_case(class, case).map_or(Kind::Plain, Kind::Case),
            // `Payment::ENGINES['card']`
            Expr::Index(all, _) if !is_array && *value != Null && constant_cases(all).is_some() => Kind::Case(constant_cases(all)?.to_owned()),
            // The arguments of a row of a data set, whose cases are in it as the test has them.
            Expr::Static(class, name, _) if name == "row" && class.trim_start_matches('\\') == "PestRustUnit\\Suite" => Kind::Plain,
            Expr::Static(class, name, _) if *value != Null && case_of(class, name).is_some() => Kind::Case(case_of(class, name)?),
            Expr::Static(class, name, _) if fits(of_service(Some(class), name)) => of_service(Some(class), name)?,
            Expr::Property(_, name, _) if matches!(name.as_str(), "value" | "name" | "timestamp") && last() != Kind::Plain && !is_array => Kind::Plain,
            Expr::Property(..) | Expr::DynamicProperty(..) => last(),
            // `(fn () => $this->type)->call($notification)`: what the closure reads.
            Expr::Method(function, name, ..) if name == "call" && matches!(&**function, Expr::Lambda(..)) => match &**function {
                Expr::Lambda(_, body) => return kind_of(body, value),
                _ => return None,
            },
            Expr::Method(_, name, ..) | Expr::Static(_, name, _) if of_declared(name, value).is_some() => of_declared(name, value)?,
            // The column, as `->name` reads it.
            Expr::Method(_, name, args, _) if matches!(name.as_str(), "getAttribute" | "getAttributeValue" | "getOriginal") && args.len() == 1 => last(),
            Expr::Method(_, name, ..) if is_array && given_by(name) == Some("array") => Kind::Plain,
            // What changed in the pivot, and not rows.
            Expr::Method(_, name, ..) if matches!(name.as_str(), "sync" | "syncWithoutDetaching" | "syncWithPivotValues" | "toggle") && ["attached", "detached"].iter().all(|key| value.plain_entry(&text(key)).is_some()) => Kind::Plain,
            Expr::Method(_, name, ..) if !is_array && *value != Null && given_by(name).is_some_and(|given| given != "array") => Kind::Case(given_by(name)?.to_owned()),
            Expr::Method(_, name, ..) if !is_array && *value != Null && case_given_by(name, value).is_some() => Kind::Case(case_given_by(name, value)?),
            Expr::Method(..) | Expr::Static(..) if is_array && LISTS.with_borrow(|answered| answered.contains(value)) => Kind::Plain,
            // `->pluck('tags', 'name')->get('one')`: the column as each item has it.
            Expr::Method(items, name, args, _) if is_array && name == "get" && args.len() == 1 && matches!(&**items, Expr::Method(_, pluck, ..) if pluck == "pluck") => Kind::Plain,
            // The entry of a collection, and not the rows of a query: those are a list.
            Expr::Method(_, name, args, _) if is_array && name == "get" && args.first().is_some_and(|key| !matches!(key, Expr::Array(_))) && !value.is_list() => Kind::Plain,
            // `->errors()->get('name')`: the messages of a field.
            Expr::Method(bag, name, args, _) if is_array && name == "get" && args.len() == 1 && matches!(&**bag, Expr::Method(_, errors, none, _) if none.is_empty() && matches!(errors.as_str(), "errors" | "getMessageBag")) => Kind::Plain,
            Expr::Method(_, name, ..) if is_array => {
                if let Some(kind) = declared(name) {
                    kind
                } else if fits(of_service(None, name)) {
                    of_service(None, name)?
                } else if name == "value" {
                    // `$query->value('settings')`: the column as its cast gives it.
                    if last() == Kind::Collection { Kind::Collection } else { Kind::Plain }
                } else if ARRAYS.contains(&name.as_str()) {
                    Kind::Plain
                } else if matches!(name.as_str(), "only" | "except") {
                    return None;
                } else {
                    Kind::Collection
                }
            }
            // An item of a column that keeps cases: `$plan->perks->first()`.
            Expr::Method(items, name, ..) if !is_array && *value != Null && matches!(name.as_str(), "first" | "last" | "get" | "sole" | "random" | "firstWhere") && matches!(&**items, Expr::Property(..) | Expr::DynamicProperty(..)) && last() == Kind::Collection && only_case(value).is_some() => Kind::Case(only_case(value)?),
            Expr::Method(_, name, args, _) if name == "value" && args.len() == 1 && SEEN.with_borrow(|seen| seen.last() == Some(value)) => last(),
            Expr::Method(_, name, ..) if fits(of_service(None, name)) => of_service(None, name)?,
            Expr::Method(_, name, ..) if TEXTS.contains(&name.as_str()) => Kind::Plain,
            Expr::Method(_, name, ..) if date(name) => Kind::Date,
            Expr::Static(class, name, _) if matches!(short(class), "Carbon" | "CarbonImmutable" | "Date") && matches!(name.as_str(), "parse" | "now" | "today" | "create" | "createFromDate" | "createFromFormat" | "createFromTimestamp") => Kind::Date,
            Expr::Static(class, name, _) if short(class) == "Collection" && matches!(name.as_str(), "times" | "make" | "range" | "wrap" | "empty") => Kind::Collection,
            // What a fake recorded.
            Expr::Static(class, name, _) if is_array && matches!(short(class), "Notification" | "Mail" | "Queue" | "Bus" | "Event") && matches!(name.as_str(), "sent" | "queued" | "pushed" | "dispatched" | "dispatchedSync" | "dispatchedAfterResponse") => Kind::Collection,
            Expr::Static(class, name, _) if is_array && matches!((short(class), name.as_str()), ("Bus", "batched") | ("Http", "recorded")) => Kind::Collection,
            // `flag(): Choice`: a function of the tests says what it gives, as a method does.
            Expr::Call(name, _) if of_declared(name, value).is_some_and(|kind| kind != Kind::Plain) => of_declared(name, value)?,
            // What PHP's functions of keys answer to a step.
            Expr::Static(class, ..) if is_array && short(class) == "FixtureCertificates" => Kind::Plain,
            Expr::Static(class, name, _) if is_array && returned(class, name).is_some() => returned(class, name)?,
            // `is_array($row) ? $row['status'] : $row->status`: a column, when what it read last is the value.
            Expr::Ternary(..) | Expr::Binary("??", ..) if !is_array && last() != Kind::Plain && SEEN.with_borrow(|seen| seen.last() == Some(value)) && reads_a_column(expression) => last(),
            // The rows of a query of the test's own SQL.
            Expr::Static(class, name, _) if is_array && short(class) == "DB" && name == "select" => Kind::Plain,
            Expr::Method(connection, name, ..) if is_array && name == "select" && matches!(&**connection, Expr::Static(class, name, _) if short(class) == "DB" && name == "connection") => Kind::Plain,
            Expr::Static(_, name, _) if is_array && matches!(name.as_str(), "all" | "get" | "pluck" | "find" | "findOrFail" | "findMany" | "create" | "createMany") => Kind::Collection,
            Expr::Call(name, _) if matches!(name.trim_start_matches('\\'), "now" | "today") => Kind::Date,
            Expr::Call(name, _) if name.trim_start_matches('\\') == "collect" => Kind::Collection,
            Expr::New(class, _) if short(class) == "Collection" || crate::factories::COLLECTIONS.contains(&class.trim_start_matches('\\')) => Kind::Collection,
            Expr::Assign(_, value_of) => return kind_of(value_of, value),
            // `(function (...) { ...; return [$first, $second]; })(...)`: a list that the function writes.
            Expr::Invoke(function, _) if is_array && matches!(&**function, Expr::Lambda(_, body) if writes_list(body)) => Kind::Plain,
            // `(static fn(array $v) => $v)($value)`: the type that the test gives to its value.
            Expr::Invoke(function, given) => {
                let (Expr::Lambda(params, body), [given]) = (&**function, given.as_slice()) else {
                    return ANSWERED.take().filter(|(answer, _)| answer == value)?.1;
                };
                let ([param], Expr::Variable(named)) = (params.as_slice(), &**body) else { return None };
                if param.name != *named {
                    return None;
                }
                match kind_of(given, value) {
                    Some(kind) if kind != Kind::Plain => kind,
                    // PHP would refuse anything but a case of the enum that the parameter is of.
                    _ if *value != Null && is_enum(&param.kind) => Kind::Case(param.kind.trim_start_matches(['?', '\\']).to_owned()),
                    Some(kind) => kind,
                    None if param.kind.trim_start_matches('?') == "array" => Kind::Plain,
                    None => return None,
                }
            }
            // An array that is written in the test, or that a function of PHP gives.
            Expr::Array(_) | Expr::Call(..) | Expr::Literal(_) | Expr::Variable(_) if is_array => Kind::Plain,
            _ => return None,
        })
    }

    /// Whether the body of a function ends by returning an array that it writes, and returns nowhere else.
    fn writes_list(body: &super::super::Expr) -> bool {
        use super::super::{Expr, Stmt};
        fn returns(statements: &[Stmt]) -> bool {
            statements.iter().any(|statement| match statement {
                Stmt::Expr(_) | Stmt::Break(_) | Stmt::Continue(_) | Stmt::Echo(_) | Stmt::Static(..) => false,
                Stmt::Return(_) => true,
                Stmt::Foreach(.., body) | Stmt::For(.., body) => returns(body),
                Stmt::If(branches, other) => branches.iter().any(|(_, body)| returns(body)) || returns(other),
                Stmt::Switch(_, cases) => cases.iter().any(|(_, body)| returns(body)),
                Stmt::Try(body, catches, last) => returns(body) || catches.iter().any(|(.., body)| returns(body)) || returns(last),
            })
        }
        match body {
            Expr::Array(_) => true,
            Expr::Block(statements) => matches!(statements.split_last(), Some((Stmt::Return(Some(Expr::Array(_))), before)) if !returns(before)),
            _ => false,
        }
    }

    /// Notes the class that a method declares to give: `scope(): OperationScope` gives a case, which is its value here.
    pub fn declares(method: &str, class: &str, value: &Value) {
        let kind = match value {
            Text(_) | Int(_) if is_enum(class) => Some(Kind::Case(class.to_owned())),
            Text(_) if matches!(short(class), "Carbon" | "CarbonImmutable" | "CarbonInterface") => Some(Kind::Date),
            Array(_) if short(class) == "Collection" => Some(Kind::Collection),
            Text(_) | Int(_) | Array(_) if matches!(class, "string" | "int" | "array") => Some(Kind::Plain),
            _ => None,
        };
        DECLARED.set(kind.map(|kind| (method.to_owned(), value.clone(), kind)));
    }

    fn of_declared(method: &str, value: &Value) -> Option<Kind> {
        DECLARED.with_borrow(|last| last.as_ref().filter(|(name, given, _)| name == method && given == value).map(|(.., kind)| kind.clone()))
    }

    /// What a function of the test gave last. One in Rust (without its body here) gives what the test holds, where a
    /// collection, a date or a case is an object of its own already.
    pub fn answered(body: Option<&super::super::Expr>, value: &Value) {
        let kind = match body {
            Some(body) => kind_of(body, value),
            None => matches!(value, Array(_)).then_some(Kind::Plain),
        };
        ANSWERED.set(Some((value.clone(), kind)));
    }

    /// A collection, for what a helper of the project gives where PHP has one and not an array.
    pub fn collection_of(items: Value) -> Value {
        hold(Held::Collection(items))
    }

    /// The case of an enum that a helper of the project gives, for a method whose name doesn't tell which enum it is of.
    pub fn case_of_enum(class: &str, value: Value) -> Value {
        hold(Held::Case(class.trim_start_matches('\\').to_owned(), value))
    }

    /// The enum of the cases that a constant of the application has.
    fn constant_cases(expression: &super::super::Expr) -> Option<&'static str> {
        let super::super::Expr::Constant(class, name) = expression else { return None };
        super::super::case_constant(class, name).map(|(class, _)| class)
    }

    // --- What the cache keeps --------------------------------------------------------------

    /// Notes the variables of a step, without those that its code writes: they may have another object with the same value.
    pub fn named(code: &str, args: &[Value]) {
        let mut parts = code.split('\0');
        let code = parts.next().unwrap_or_default();
        let names: Vec<&str> = parts.collect();
        let writes = |name: &str| {
            let variable = format!("${name}");
            code.contains(" as ") || code.contains("] =") || code.match_indices(&variable).any(|(at, _)| {
                let rest = code[at + variable.len()..].trim_start();
                code[..at].ends_with('&') || rest.starts_with('=') && !rest.starts_with("==") && !rest.starts_with("=>") || rest.starts_with("??=")
            })
        };
        NAMES.set(if names.len() == args.len() { names.iter().zip(args).filter(|(name, _)| !writes(name)).map(|(name, arg)| ((*name).to_owned(), arg.clone())).collect() } else { Vec::new() });
    }

    /// Runs the body of a function, which has only the variables that it takes from around it.
    pub fn in_function<T>(has: impl Fn(&str) -> bool, params: Vec<(String, Value)>, work: impl FnOnce() -> T) -> T {
        let (names, outside) = (NAMES.take(), PARAMS.take());
        NAMES.set(names.iter().filter(|(name, _)| has(name)).cloned().collect());
        PARAMS.set(outside.iter().filter(|(name, _)| has(name)).cloned().chain(params).collect());
        let done = work();
        NAMES.set(names);
        WRITTEN_TO.with_borrow(|written| PARAMS.set(outside.into_iter().filter(|(name, _)| !written.contains(name)).collect()));
        done
    }

    fn variable(name: &str, value: &Value) -> Option<Value> {
        NAMES.with_borrow(|names| names.iter().find(|(known, arg)| known == name && opened(arg) == *value).map(|(_, arg)| arg.clone()))
    }

    /// Whether PHP could have an object where the evaluator has this text or number: a date, or a case of an enum.
    fn could_be_object(value: &Value) -> bool {
        let is_moment = matches!(value, Text(date) if date.len() >= 16 && is_day(&Text(date[..10].to_vec())) && matches!(date[10], b' ' | b'T'));
        is_moment || matches!(value, Text(_) | Int(_)) && is_value_of_a_case(value)
    }

    fn unsaid(what: &Value) -> Box<dyn std::error::Error> {
        let what = if matches!(what, Array(_)) { "an array or a collection" } else { "a text, a date or a case of an enum" };
        format!("needs PHP ({what} that goes to the cache: the expression doesn't say)").into()
    }

    /// What the test has for a value that an expression gives, to keep it in the cache: an error where it doesn't say it.
    pub(in crate::rust_backend) fn as_test_has(expression: &super::super::Expr, value: &Value) -> Result<Value> {
        use super::super::{Expr, Made, Scope};
        if !matches!(value, Text(_) | Int(_) | Array(_)) {
            return Ok(value.clone());
        }
        if let (Some(written), Array(items)) = (written_list(expression), value) {
            if written.len() != items.len() {
                return Err(unsaid(value));
            }
            return Ok(Array(written.iter().zip(items).map(|((_, item, _), (key, value))| Ok((key.clone(), as_test_has(item, value)?))).collect::<Result<_>>()?));
        }
        // An array without anything in it that could be an object too.
        let is_plain = |value: &Value| matches!(value, Array(items) if items.iter().all(|(_, item)| !matches!(item, Array(_)) && !could_be_object(item)));
        let sure = |value: &Value| if matches!(value, Array(_)) && !is_plain(value) { Err(unsaid(value)) } else { Ok(value.clone()) };
        match expression {
            Expr::Literal(_) => return Ok(value.clone()),
            Expr::Assign(_, given) => return as_test_has(given, value),
            Expr::Variable(name) => match variable(name, value) {
                Some(found) => return Ok(found),
                None if matches!(value, Array(_)) || could_be_object(value) => return Err(unsaid(value)),
                None => return Ok(value.clone()),
            },
            Expr::Call(name, given) if name.trim_start_matches('\\') == "collect" => return collection_as_test_has(given, value),
            Expr::Static(class, name, given) if short(class) == "Collection" && name == "make" => return collection_as_test_has(given, value),
            Expr::Call(name, _) if name.trim_start_matches('\\') == "json_decode" => return Ok(value.clone()),
            _ => {}
        }
        if !matches!(value, Array(_)) {
            return match kind_of(expression, value) {
                // A property that is no column: of an object that the test made.
                Some(Kind::Plain) if matches!(expression, Expr::Property(..) | Expr::DynamicProperty(..)) && could_be_object(value) => Err(unsaid(value)),
                None if could_be_object(value) => Err(unsaid(value)),
                _ => sealed(expression, value.clone()),
            };
        }
        if Scope::without_locals().made(expression) == Some(Made::Collection) {
            return Ok(hold(Held::Collection(sure(value)?)));
        }
        match expression {
            Expr::Method(_, name, ..) if matches!(name.as_str(), "all" | "toArray") => sure(value),
            Expr::Call(name, _) if matches!(super::super::php_function(name), Ok(None)) && super::super::helper(name).is_none() => sure(value),
            _ => Err(unsaid(value)),
        }
    }

    fn collection_as_test_has(given: &[super::super::Expr], value: &Value) -> Result<Value> {
        let items = match given {
            [] => value.clone(),
            [given] => {
                let items = as_test_has(given, value)?;
                collection(&items).unwrap_or(items)
            }
            _ => return Err(unsaid(value)),
        };
        Ok(hold(Held::Collection(items)))
    }

    /// The same for what a function gave: one in Rust gives what the test has.
    pub(in crate::rust_backend) fn given_by_function(function: &Value, value: &Value) -> Result<Value> {
        use super::super::{Expr, Stmt};
        let Some(closure) = super::closure_of(function) else { return Ok(value.clone()) };
        let has = |name: &str| closure.captured.iter().any(|(known, _)| known == name);
        let body = match &closure.body {
            Expr::Block(statements) => match statements.split_last() {
                Some((Stmt::Return(Some(given)), before)) if before.iter().all(|statement| matches!(statement, Stmt::Expr(_))) => given,
                _ if matches!(value, Array(_)) || could_be_object(value) => return Err(unsaid(value)),
                _ => return Ok(value.clone()),
            },
            body => body,
        };
        in_function(has, Vec::new(), || as_test_has(body, value))
    }

    /// The same value with objects of its own, as what goes to the cache and comes back from it.
    pub fn copied(value: &Value) -> Value {
        match (value, held(value)) {
            (_, Some(Held::Collection(items))) => hold(Held::Collection(copied(&items))),
            (Array(items), None) => Array(items.iter().map(|(key, item)| (key.clone(), copied(item))).collect()),
            _ => value.clone(),
        }
    }

    /// Whether there is a date in it. The one that comes back has another precision, and the application may not read it.
    pub fn has_date(value: &Value) -> bool {
        match (value, held(value)) {
            (_, Some(Held::Date(_))) => true,
            (_, Some(Held::Collection(items))) => has_date(&items),
            (Array(items), None) => items.iter().any(|(_, item)| has_date(item)),
            _ => false,
        }
    }

    /// Notes what the test wrote in the cache and the step reads from it, as the test had it.
    pub fn read_as(value: &Value) {
        let open = opened(value);
        if let Some(Held::Case(class, case_of)) = held(value) {
            case(&class, &case_of);
        }
        if matches!(open, Array(_)) || held(value).is_some() || could_be_object(&open) {
            READ.with_borrow_mut(|read| read.push((open, Some(value.clone()))));
        }
        if let Array(items) = collection(value).unwrap_or_else(|| value.clone()) {
            items.iter().for_each(|(_, item)| read_as(item));
        }
    }

    /// Notes what the application wrote in the cache: JSON has an array for a collection, and a text for a date or a case.
    pub fn read_of_application(value: &Value) {
        if matches!(value, Array(_)) || could_be_object(value) {
            READ.with_borrow_mut(|read| read.push((value.clone(), None)));
        }
        if let Array(items) = value {
            items.iter().for_each(|(_, item)| read_of_application(item));
        }
    }

    fn alike(one: &Value, other: &Value) -> bool {
        match (held(one), held(other)) {
            (Some(Held::Collection(one)), Some(Held::Collection(other))) => alike(&one, &other),
            (Some(one), Some(other)) => one == other,
            (None, None) => match (one, other) {
                (Array(one), Array(other)) => one.len() == other.len() && one.iter().zip(other).all(|((key, one), (name, other))| key == name && alike(one, other)),
                _ => one == other,
            },
            _ => false,
        }
    }

    /// What the test has for a value that the step read from the cache. Some(None): it can't be known.
    fn status(value: &Value) -> Option<Option<Value>> {
        READ.with_borrow(|read| {
            let mut all = read.iter().filter(|(open, _)| open == value).map(|(_, was)| was.as_ref());
            let first = all.next()?;
            let same = all.all(|other| matches!((first, other), (Some(one), Some(other)) if alike(one, other)));
            Some(first.filter(|_| same).cloned())
        })
    }

    /// Whether the value may be an object that the evaluator has as its text, its number or its items.
    fn is_object_or_unsure(value: &Value) -> bool {
        status(value).is_some_and(|was| was.is_none_or(|was| held(&was).is_some()))
    }

    fn holds_objects(value: &Value) -> bool {
        matches!(value, Array(items) if items.iter().any(|(_, item)| is_object_or_unsure(item) || holds_objects(item)))
    }

    /// Whether the expression may give what the cache had, and not something else with the same value.
    fn may_be_read(expression: &super::super::Expr) -> bool {
        use super::super::Expr;
        const READS: [&str; 15] = ["get", "pull", "remember", "rememberForever", "sear", "first", "firstOrFail", "firstWhere", "last", "sole", "pop", "shift", "random", "offsetGet", "find"];
        match expression {
            Expr::Method(_, name, ..) | Expr::Static(_, name, _) => READS.contains(&name.as_str()),
            Expr::Variable(name) => NAMES.with_borrow(|names| !names.iter().any(|(known, _)| known == name)),
            Expr::Index(of, _) => may_be_read(of),
            Expr::Assign(_, given) => may_be_read(given),
            Expr::Call(name, _) => !matches!(name.trim_start_matches('\\'), "collect"),
            Expr::Binary("??", ..) | Expr::Ternary(..) | Expr::Match(..) | Expr::Invoke(..) => true,
            _ => false,
        }
    }

    /// The same for what an expression gives: an entry is the one of its key, whatever else has the same value.
    fn status_of(expression: &super::super::Expr, value: &Value) -> Option<Option<Value>> {
        use super::super::Expr;
        let Expr::Index(_, key) = expression else { return status(value) };
        let key = match &**key {
            Expr::Literal(key) => key.clone(),
            Expr::Variable(name) => match NAMES.with_borrow(|names| names.iter().find(|(known, _)| known == name).map(|(_, arg)| opened(arg))) {
                Some(key) => key,
                None => return status(value),
            },
            _ => return status(value),
        };
        let entries: Vec<Option<Value>> = READ.with_borrow(|read| {
            read.iter()
                .filter_map(|(open, was)| {
                    let at = array_items(open.clone()).iter().position(|(name, item)| *name == key && item == value)?;
                    let Some(was) = was else { return Some(None) };
                    let items = collection(was).unwrap_or_else(|| was.clone());
                    Some(array_items(items).into_iter().nth(at).map(|(_, item)| item))
                })
                .collect()
        });
        match entries.split_first() {
            // The application wrote it.
            Some((None, _)) => status(value),
            Some((Some(first), rest)) => Some(rest.iter().all(|other| other.as_ref().is_some_and(|other| alike(first, other))).then(|| first.clone())),
            None => status(value),
        }
    }

    /// What the step gives to the test of what it read from the cache. None: it is something else.
    fn of_the_cache(expression: &super::super::Expr, value: &Value) -> Result<Option<Value>> {
        if READ.with_borrow(Vec::is_empty) {
            return Ok(None);
        }
        if may_be_read(expression) {
            match status_of(expression, value) {
                Some(Some(was)) => return Ok(Some(copied(&was))),
                Some(None) if matches!(value, Array(_)) => return Err("needs PHP (an array or a collection that the application wrote in the cache)".into()),
                Some(None) => return Err("needs PHP (a text, a date or a case of an enum that the application wrote in the cache)".into()),
                None => {}
            }
        }
        if !holds_objects(value) {
            return Ok(None);
        }
        if let (Some(written), Array(items)) = (written_list(expression), value) {
            if written.len() == items.len() {
                return written.iter().zip(items).map(|((_, item, _), (key, value))| Ok((key.clone(), sealed(item, value.clone())?))).collect::<Result<_>>().map(|items| Some(Array(items)));
            }
        }
        Err("needs PHP (an array with objects that were in the cache)".into())
    }

    /// For what tells an object from its text or its items: an operator, a function or a matcher.
    pub fn told_apart(what: &str, value: &Value) -> Result<()> {
        if is_object_or_unsure(value) || holds_objects(value) { Err(format!("needs PHP ({what} of what was in the cache, which may be an object)").into()) } else { Ok(()) }
    }

    /// `$row[2]['plan']` of an array that the test gave to the step: the objects in it are the ones of the test.
    fn of_an_array(expression: &super::super::Expr) -> Option<Value> {
        use super::super::Expr;
        let given = |name: &str| NAMES.with_borrow(|names| names.iter().find(|(known, _)| known == name).map(|(_, arg)| arg.clone()));
        match expression {
            Expr::Variable(name) => given(name).filter(|arg| matches!(arg, Array(_))),
            Expr::Index(of, key) => {
                let key = match &**key {
                    Expr::Literal(key) => key.clone(),
                    Expr::Variable(name) => given(name)?,
                    _ => return None,
                };
                of_an_array(of)?.plain_entry(&key).cloned()
            }
            _ => None,
        }
    }

    /// What the step gives to the test. Where a date or a case could pass for its text, it needs PHP.
    pub fn sealed(expression: &super::super::Expr, value: Value) -> Result<Value> {
        // The evaluator's own: a query, a factory, a response.
        let own = matches!(&value, Array(items) if matches!(items.as_slice(), [(Text(key), _)] if key.starts_with(b"__")));
        if own || !matches!(value, Text(_) | Int(_) | Array(_)) {
            return Ok(value);
        }
        if let Some(found) = of_the_cache(expression, &value)? {
            return Ok(found);
        }
        if let Some(found) = of_an_array(expression).filter(|found| matches!(expression, super::super::Expr::Index(..)) && *found != value && opened(found) == value) {
            return Ok(found);
        }
        let seen = |value: &Value| SEEN.with_borrow(|seen| seen.contains(value));
        let kind = kind_of(expression, &value);
        Ok(match (kind, value) {
            (Some(Kind::Date), Text(date)) => hold(Held::Date(String::from_utf8(date)?)),
            (Some(Kind::Case(class)), case) => hold(Held::Case(class, case)),
            (kind, Array(mut items)) => {
                // `Status::cases()`: each one is a case, that a test compares with another.
                if let super::super::Expr::Static(class, name, _) = expression {
                    if name == "cases" && is_enum(class) {
                        for (_, item) in items.iter_mut().filter(|(_, item)| matches!(item, Text(_) | Int(_))) {
                            *item = hold(Held::Case(class.trim_start_matches('\\').to_owned(), item.clone()));
                        }
                        return Ok(Array(items));
                    }
                }
                if let Some(class) = constant_cases(expression) {
                    items.iter_mut().for_each(|(_, item)| *item = hold(Held::Case(class.to_owned(), item.clone())));
                    return Ok(Array(items));
                }
                if kind == Some(Kind::Plain) {
                    with_cases(expression, &mut items);
                }
                // The cases that a list is written with, as those of a dataset.
                if let Some(written) = written_list(expression).filter(|written| written.len() == items.len()) {
                    for ((_, item, _), (_, value)) in written.iter().zip(items.iter_mut()) {
                        if matches!(item, super::super::Expr::Constant(..)) && kind_of(item, value).is_some_and(|kind| matches!(kind, Kind::Case(_))) {
                            *value = sealed(item, value.clone())?;
                        }
                    }
                }
                let parts = PARTS.with_borrow(Clone::clone);
                let is_only = matches!(expression, super::super::Expr::Method(_, name, ..) if name == "only");
                if is_only && parts.len() == items.len() && parts.iter().zip(&items).all(|((name, value, _), item)| (name, value) == (&item.0, &item.1)) {
                    for ((.., kind), (_, value)) in parts.into_iter().zip(items.iter_mut()) {
                        match (kind, value.clone()) {
                            (Kind::Date, Text(date)) => *value = hold(Held::Date(String::from_utf8(date)?)),
                            (Kind::Case(class), case) => *value = hold(Held::Case(class, case)),
                            _ => {}
                        }
                    }
                    return Ok(Array(items));
                }
                // `$query->pluck('status', 'id')`: the column of each row as its cast gives it.
                let plucks = matches!(expression, super::super::Expr::Method(_, name, ..) | super::super::Expr::Static(_, name, _) if name == "pluck");
                let read = LAST.with_borrow(Clone::clone);
                if plucks && matches!(read, Kind::Date | Kind::Case(_)) && items.iter().all(|(_, item)| *item == Null || seen(item)) {
                    for (_, item) in &mut items {
                        *item = match (&read, item.clone()) {
                            (Kind::Date, Text(date)) => hold(Held::Date(String::from_utf8(date)?)),
                            (Kind::Case(class), case) if case != Null => hold(Held::Case(class.clone(), case)),
                            (_, item) => item,
                        };
                    }
                    return Ok(hold(Held::Collection(Array(items))));
                }
                // `['kind' => $order->kind->value]`: the text of the case, unless a model has a column of that name.
                let plain = |at: usize| {
                    let read = |item: &super::super::Expr| matches!(item, super::super::Expr::Property(of, name, false) if name == "value" && matches!(**of, super::super::Expr::Property(..)));
                    let column = || crate::app_facts::CASTS.iter().any(|(_, column, _)| *column == "value");
                    written_list(expression).filter(|written| written.len() == items.len()).is_some_and(|written| read(&written[at].1)) && !column()
                };
                if !gives_texts(expression) && items.iter().enumerate().any(|(at, (_, item))| seen(item) && !plain(at)) {
                    return Err("needs PHP (an array of dates or of cases of an enum)".into());
                }
                match kind {
                    Some(Kind::Collection) => hold(Held::Collection(Array(items))),
                    Some(_) => {
                        let mut array = Array(items);
                        with_dates(expression, &mut array);
                        array
                    }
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
                    (Held::Date(_), "DateTimeInterface" | "Carbon\\CarbonInterface" | "Carbon\\CarbonImmutable") => true,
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
