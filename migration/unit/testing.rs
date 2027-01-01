// Laravel Rust's testing API (laravel::testing), answered by the PHP application.
// A test that only uses this API can later run against the application in Rust.

/// Run a future whose steps finish at once, as those of this bridge do.
pub fn run<T>(future: impl std::future::Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match future.as_mut().poll(&mut context) {
        std::task::Poll::Ready(value) => value,
        std::task::Poll::Pending => panic!("a test may only await requests, models and the database"),
    }
}

/// Finish at once a request, a model or a database check, as a test that could await it would.
pub trait Now {
    type Output;
    #[track_caller]
    fn now(self) -> Self::Output;
}

impl<F: std::future::IntoFuture> Now for F {
    type Output = F::Output;
    fn now(self) -> F::Output {
        run(self.into_future())
    }
}

pub const STEP: usize = 1 << 62;

impl Application {
    // Another handle of the application of this case: a request keeps its own.
    pub fn same(&self) -> Self {
        Self { helper_locals: Default::default(), shared: self.shared.clone() }
    }

    pub fn step(&self, step: usize, name: &'static str, args: Vec<Value>) -> Result<Value> {
        #[cfg(rust_backend)]
        return rust_backend::step(step, args);
        #[cfg(not(rust_backend))]
        self.same().php(STEP + step, name, args)
    }
}

pub fn null(value: Option<Value>) -> Value {
    value.unwrap_or(Null)
}

// --- Values ----------------------------------------------------------------

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Float(value)
    }
}
impl From<String> for Value {
    fn from(value: String) -> Self {
        Text(value.into_bytes())
    }
}

/// A constant tree in the compiler input. Rust reads the original literal tokens,
/// including float bits and string escapes. Only the owned, mutable value is new.
#[doc(hidden)]
pub enum __Fixture {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(&'static str),
    Bytes(&'static [u8]),
    List(&'static [Self]),
    Array(&'static [(Self, Self)]),
}
impl __Fixture {
    pub fn value(&self) -> Value {
        match self {
            Self::Null => Null,
            Self::Bool(b) => Bool(*b),
            Self::Int(n) => Int(*n),
            Self::Float(n) => Float(*n),
            Self::Text(s) => text(s),
            Self::Bytes(b) => Text(b.to_vec()),
            Self::List(items) => make_list(items.iter().map(Self::value).collect()),
            Self::Array(items) => Array(items.iter().map(|(k, v)| (k.value(), v.value())).collect()),
        }
    }
}

/// `json!({ "title": "X", "tags": ["a", "b"], "owner": null })`
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! json {
    (null) => { Null };
    ([ $($item:tt),* $(,)? ]) => { list![$(json!($item)),*] };
    ({ $($key:literal : $value:tt),* $(,)? }) => { array![$($key => json!($value)),*] };
    ($value:literal) => { Value::from($value) };
    ($value:ident) => { Value::from(&$value) };
    ($value:expr) => { Value::from($value) };
}

// --- Requests --------------------------------------------------------------

impl Application {
    pub fn get(&self, uri: impl Into<Value>) -> TestRequest {
        TestRequest::new(self.same(), "GET", uri.into())
    }
    pub fn post(&self, uri: impl Into<Value>) -> TestRequest {
        TestRequest::new(self.same(), "POST", uri.into())
    }
    pub fn put(&self, uri: impl Into<Value>) -> TestRequest {
        TestRequest::new(self.same(), "PUT", uri.into())
    }
    pub fn patch(&self, uri: impl Into<Value>) -> TestRequest {
        TestRequest::new(self.same(), "PATCH", uri.into())
    }
    pub fn delete(&self, uri: impl Into<Value>) -> TestRequest {
        TestRequest::new(self.same(), "DELETE", uri.into())
    }
}

pub struct TestRequest {
    pub app: Application,
    pub method: &'static str,
    pub uri: Value,
    pub json: bool,
    pub body: Value,
    pub headers: Value,
    pub user: Value,
    pub guard: Value,
}

impl TestRequest {
    pub fn new(app: Application, method: &'static str, uri: Value) -> Self {
        let empty = || Array(Vec::new());
        Self { app, method, uri, json: false, body: empty(), headers: empty(), user: Null, guard: Null }
    }

    /// Send a JSON body, and ask for a JSON response.
    pub fn json(mut self, body: impl Into<Value>) -> Self {
        self.json = true;
        self.body = body.into();
        self
    }

    pub fn form(mut self, body: impl Into<Value>) -> Self {
        self.body = body.into();
        self
    }

    pub fn header(mut self, name: &str, value: impl Into<Value>) -> Self {
        // Laravel's getJson() is a request that accepts JSON.
        if name == "accept" && self.method == "GET" {
            self.json = true;
        } else if let Array(headers) = &mut self.headers {
            headers.push((text(name), value.into()));
        }
        self
    }

    /// Send the request as this user. PHP's tests stay logged in for the requests after it.
    pub fn acting_as(mut self, user: &Value) -> Self {
        self.user = user.clone();
        self
    }

    /// The guard of [`acting_as`](Self::acting_as), when the test names one.
    pub fn guard(mut self, name: impl Into<Value>) -> Self {
        self.guard = name.into();
        self
    }

    /// Send the request where a test can't await it, such as in a callback.
    pub fn wait(self) -> Result<Value> {
        let kind = text(if self.json { "json" } else { "" });
        let args = vec![text(self.method), self.uri, kind, self.body, self.headers, self.user, self.guard];
        self.app.step(0, "the request", args)
    }
}

impl std::future::IntoFuture for TestRequest {
    type Output = Value;
    type IntoFuture = std::future::Ready<Value>;

    #[track_caller]
    fn into_future(self) -> Self::IntoFuture {
        let name = format!("{} {}", self.method, shown(&self.uri));
        match self.wait() {
            Ok(response) => std::future::ready(response),
            Err(error) => panic!("{name} threw: {error}"),
        }
    }
}

// --- JSON:API --------------------------------------------------------------

/// `["author", "tags"]` where a list of values goes.
impl<const N: usize> From<[&str; N]> for Value {
    fn from(items: [&str; N]) -> Self {
        make_list(items.into_iter().map(text).collect())
    }
}

impl Application {
    /// `app.json_api("tags").include_paths(["author"]).get("/api/v1/tags").now()`: a JSON:API
    /// request that expects this resource type, or any with null. The backend sends it: the
    /// application in PHP with laravel-json-api's test builder, the one in Rust by itself.
    pub fn json_api(&self, resource: impl Into<Value>) -> JsonApi {
        JsonApi { app: self.same(), resource: resource.into(), steps: Vec::new(), user: Null, guard: Null }
    }
}

pub struct JsonApi {
    pub app: Application,
    pub resource: Value,
    // What the request has: laravel-json-api's name of each part, and its arguments.
    pub steps: Vec<Value>,
    pub user: Value,
    pub guard: Value,
}

impl JsonApi {
    pub fn with(mut self, name: &str, args: Value) -> Self {
        self.steps.push(list![name, args]);
        self
    }

    pub fn include_paths(self, paths: impl Into<Value>) -> Self {
        self.with("includePaths", paths.into())
    }
    pub fn sort(self, fields: impl Into<Value>) -> Self {
        self.with("sort", fields.into())
    }
    pub fn sparse_fields(self, resource: impl Into<Value>, fields: impl Into<Value>) -> Self {
        self.with("sparseFields", list![resource.into(), fields.into()])
    }
    pub fn filter(self, filter: impl Into<Value>) -> Self {
        self.with("filter", list![filter.into()])
    }
    pub fn page(self, page: impl Into<Value>) -> Self {
        self.with("page", list![page.into()])
    }
    pub fn query(self, query: impl Into<Value>) -> Self {
        self.with("query", list![query.into()])
    }
    /// The `data` member of the document.
    pub fn data(self, data: impl Into<Value>) -> Self {
        self.with("withData", list![data.into()])
    }
    /// The whole document.
    pub fn json(self, document: impl Into<Value>) -> Self {
        self.with("withJson", list![document.into()])
    }
    /// The body of a request that is not JSON:API.
    pub fn payload(self, payload: impl Into<Value>) -> Self {
        self.with("withPayload", list![payload.into()])
    }
    pub fn header(self, name: impl Into<Value>, value: impl Into<Value>) -> Self {
        self.with("withHeader", list![name.into(), value.into()])
    }
    pub fn headers(self, headers: impl Into<Value>) -> Self {
        self.with("withHeaders", list![headers.into()])
    }
    pub fn accept(self, media: impl Into<Value>) -> Self {
        self.with("accept", list![media.into()])
    }
    pub fn content_type(self, media: impl Into<Value>) -> Self {
        self.with("contentType", list![media.into()])
    }

    /// Send the request as this user. PHP's tests stay logged in for the requests after it.
    pub fn acting_as(mut self, user: &Value) -> Self {
        self.user = user.clone();
        self
    }
    pub fn guard(mut self, name: impl Into<Value>) -> Self {
        self.guard = name.into();
        self
    }

    pub fn get(self, uri: impl Into<Value>) -> JsonApiRequest {
        JsonApiRequest { request: self, method: "GET", uri: uri.into() }
    }
    pub fn post(self, uri: impl Into<Value>) -> JsonApiRequest {
        JsonApiRequest { request: self, method: "POST", uri: uri.into() }
    }
    pub fn put(self, uri: impl Into<Value>) -> JsonApiRequest {
        JsonApiRequest { request: self, method: "PUT", uri: uri.into() }
    }
    pub fn patch(self, uri: impl Into<Value>) -> JsonApiRequest {
        JsonApiRequest { request: self, method: "PATCH", uri: uri.into() }
    }
    pub fn delete(self, uri: impl Into<Value>) -> JsonApiRequest {
        JsonApiRequest { request: self, method: "DELETE", uri: uri.into() }
    }
}

pub struct JsonApiRequest {
    pub request: JsonApi,
    pub method: &'static str,
    pub uri: Value,
}

impl JsonApiRequest {
    pub fn wait(self) -> Result<Value> {
        let JsonApi { app, resource, steps, user, guard } = self.request;
        app.step(6, "the JSON:API request", vec![resource, make_list(steps), text(self.method), self.uri, user, guard])
    }
}

impl std::future::IntoFuture for JsonApiRequest {
    type Output = Value;
    type IntoFuture = std::future::Ready<Value>;

    #[track_caller]
    fn into_future(self) -> Self::IntoFuture {
        let name = format!("{} {}", self.method, shown(&self.uri));
        match self.wait() {
            Ok(response) => std::future::ready(response),
            Err(error) => panic!("{name} threw: {error}"),
        }
    }
}

#[cfg_attr(unit_runtime, macro_export)]
macro_rules! assert_documents {
    ($($name:ident $method:literal $status:literal ($($arg:ident),*);)*) => {
        $(#[track_caller]
        pub fn $name(&self, $($arg: impl Into<Value>),*) -> &Self {
            self.assert_document($method, $status, vec![$($arg.into()),*])
        })*
    };
}

// The JSON:API assertions compare whole documents and know the application's models, so the
// backend makes them: laravel-json-api in PHP.
impl Value {
    #[track_caller]
    pub fn assert_document(&self, method: &str, status: i64, args: Vec<Value>) -> &Self {
        let response = self.response();
        let checked = Application::current().and_then(|mut app| app.step(7, "the JSON:API assertion", vec![self.clone(), text(method), make_list(args)]));
        if let Err(error) = checked {
            panic!("{method}: {error}\n\n{}", response.excerpt());
        }
        assert!(status == 0 || response.status == status, "{method}: expected the status {status}\n\n{}", response.excerpt());
        self
    }

    assert_documents! {
        assert_fetched_one "assertFetchedOne" 200 (expected);
        assert_fetched_one_exact "assertFetchedOneExact" 200 (expected);
        assert_fetched_many "assertFetchedMany" 200 (expected);
        assert_fetched_many_exact "assertFetchedManyExact" 200 (expected);
        assert_fetched_many_in_order "assertFetchedManyInOrder" 200 (expected);
        assert_fetched_none "assertFetchedNone" 200 ();
        assert_fetched_null "assertFetchedNull" 200 ();
        assert_fetched_to_one "assertFetchedToOne" 200 (expected);
        assert_fetched_to_many "assertFetchedToMany" 200 (expected);
        assert_fetched_to_many_in_order "assertFetchedToManyInOrder" 200 (expected);
        assert_created_with_server_id "assertCreatedWithServerId" 201 (location, expected);
        assert_created_with_client_id "assertCreatedWithClientId" 201 (location, expected);
        assert_error "assertError" 0 (status, error);
        assert_has_error "assertHasError" 0 (status, error);
        assert_error_status "assertErrorStatus" 0 (error);
        assert_is_included "assertIsIncluded" 0 (resource, expected);
        assert_included "assertIncluded" 0 (expected);
        assert_doesnt_have_included "assertDoesntHaveIncluded" 0 ();
        assert_meta "assertMeta" 0 (expected);
        assert_exact_meta "assertExactMeta" 0 (expected);
        assert_doesnt_have_meta "assertDoesntHaveMeta" 0 ();
    }
}

// --- Expressions -----------------------------------------------------------

/// What the application evaluates, written in Rust: `Tag::factory().with_company(&company).create()`.
/// The backend of the run evaluates the whole expression in one step, when `now()` or an
/// assertion asks for its value.
#[derive(Clone)]
#[must_use = "an expression does nothing until now()"]
pub struct Php {
    /// The expression in PHP. VALUE is each of the arguments in turn, and THIS is the test.
    pub code: String,
    pub args: Vec<Value>,
    // Whether PHP runs it with strict types, when that is not what the file of the case declares.
    pub strict: Option<bool>,
}

pub const VALUE: char = '\u{1}';
pub const THIS: char = '\u{2}';
// The values of the step, in what a function takes from outside.
pub const USED: char = '\u{3}';

impl Php {
    pub fn new(code: impl Into<String>, args: Vec<Value>) -> Self {
        Php { code: code.into(), args, strict: None }
    }

    fn _add(&mut self, code: &str, other: Php) {
        self.code.push_str(code);
        self.code.push_str(&other.code);
        self.args.extend(other.args);
    }

    fn _then(mut self, code: &str) -> Php {
        self.code.push_str(code);
        self
    }

    // PHP does not write in `(new Company())->name`, but it does in what a function returns.
    fn _writable(mut self) -> Php {
        if self.code.starts_with("(new ") {
            self.code.insert_str(0, "(static fn($on) => $on)");
        }
        self
    }

    fn _operator_of(mut self, value: Php, end: &str) -> Php {
        self._add("", value);
        self._then(end)
    }

    // (left operator right)
    fn _operator(self, operator: &str, right: Php) -> Php {
        let mut php = Php::new("(", Vec::new());
        php._add("", self);
        php._add(operator, right);
        php._then(")")
    }

    // Build the most common positional argument lists once, outside the generic
    // methods. The caller still converts each value in source order.
    #[doc(hidden)]
    pub fn one_argument(value: Php) -> Vec<(&'static str, Php)> {
        vec![("", value)]
    }

    #[doc(hidden)]
    pub fn two_arguments(first: Php, second: Php) -> Vec<(&'static str, Php)> {
        vec![("", first), ("", second)]
    }

    // The arguments of a call: a name before a value is PHP's named argument.
    fn _arguments(mut self, args: Vec<(&str, Php)>) -> Php {
        self.code.push('(');
        for (index, (name, value)) in args.into_iter().enumerate() {
            let comma = if index > 0 { ", " } else { "" };
            let name = match name {
                "" | "..." => name.to_owned(),
                name => format!("{name}: "),
            };
            self._add(&format!("{comma}{name}"), value);
        }
        self._then(")")
    }

    /// Its value now. An error of PHP ends the case, unless the test expects it.
    #[track_caller]
    pub fn now(self) -> Value {
        self.result().or_raise()
    }

    pub fn result(self) -> Result<Value> {
        evaluate(self)
    }

    /// Without the strict types that the file of the case declares, or with the ones that it doesn't.
    pub fn weak_types(self) -> Php {
        Php { strict: Some(false), ..self }
    }
    pub fn strict_types(self) -> Php {
        Php { strict: Some(true), ..self }
    }

    pub fn _method(self, name: &str, args: Vec<(&str, Php)>) -> Php {
        self._then("->")._then(name)._arguments(args)
    }

    pub fn function(name: &str, args: Vec<(&str, Php)>) -> Php {
        Php::new(name, Vec::new())._arguments(args)
    }

    /// A constant of PHP or of an extension: `JSON_THROW_ON_ERROR`.
    pub fn constant(name: &str) -> Php {
        Php::new(name, Vec::new())
    }

    /// A static method of a class, `new` for its constructor or `::new` for a method of that name.
    pub fn of_class(class: &str, name: &str, args: Vec<(&str, Php)>) -> Php {
        Php::scoped(&format!("\\{class}"), name, args)
    }

    // The usual Rust callback has zero or one parameter and no default to evaluate.
    #[doc(hidden)]
    pub fn callback_closure(start: &str, callback: Value, parameter: Option<(&str, String)>) -> Php {
        let mut parameters = Vec::new();
        let mut values = Vec::new();
        if let Some((name, kind)) = parameter {
            php_parameter(&mut parameters, "", name, kind, None);
            values.push(("", Php::variable(name)));
        }
        Php::closure_of(start, &parameters, "", callback.apply(values))
    }

    pub fn closure_of(start: &str, parameters: &[String], kind: &str, body: Php) -> Php {
        Php::new(format!("{start}{}){kind} => ", parameters.join(", ")), Vec::new())._operator_of(body, ")")
    }

    /// A function with statements. USED is what it takes from the step: the values of its placeholders.
    pub fn function_of(start: &str, parameters: &[String], mut used: Vec<String>, kind: String, body: Php) -> Php {
        if body.code.contains([VALUE, USED]) {
            used.push(USED.to_string());
        }
        let used = if used.is_empty() { String::new() } else { format!(" use ({})", used.join(", ")) };
        Php::new(format!("({start}function({}){used}{kind} {{ ", parameters.join(", ")), Vec::new())._operator_of(body, "})")
    }

    /// The object of an anonymous class, whose code has every value in it.
    pub fn class_of(start: &str, args: Vec<(&str, Php)>, class: Php) -> Php {
        let mut php = Php::new(format!("(new {start}class"), Vec::new())._arguments(args);
        php.code.push_str(&class.code);
        php._then("})")
    }

    pub fn variable(name: &str) -> Php {
        Php::new(format!("${}", name.trim_start_matches('.')), Vec::new())
    }

    /// `parent::total()`, `self::rows()`: a method of the class around it.
    pub fn scoped(class: &str, name: &str, args: Vec<(&str, Php)>) -> Php {
        if name == "new" {
            return Php::new(format!("(new {class}"), Vec::new())._arguments(args)._then(")");
        }
        let name = name.trim_start_matches(':');
        Php::new(format!("{class}::{name}"), Vec::new())._arguments(args)
    }

    pub fn statement(&mut self, start: &str, value: Php) {
        self.head(start, value, "; ");
    }

    pub fn head(&mut self, start: &str, value: Php, end: &str) {
        self._add(start, value);
        self.code.push_str(end);
    }

    pub fn constant_of(&mut self, start: &str, value: Php) {
        self.code.push_str(&format!("{start} = {}; ", value.literal()));
    }

    pub fn property(&mut self, flags: &str, kind: String, name: &str, value: Option<Php>) {
        let value = value.map_or(String::new(), |value| format!(" = {}", value.literal()));
        self.code.push_str(&format!("{flags}{kind}${name}{value}; "));
    }

    pub fn method(&mut self, flags: &str, name: &str, parameters: &[String], kind: String, body: Php) {
        let name = if name == "new" { "__construct" } else { name };
        self.code.push_str(&format!("{flags}function {name}({}){kind} {{ {}}} ", parameters.join(", "), body.literal()));
    }

    /// The code with its values in it, where PHP can take nothing from the step.
    fn literal(self) -> String {
        let mut args = self.args.iter();
        let mut code = String::with_capacity(self.code.len());
        for letter in self.code.replace(&format!(" use ({USED})"), "").replace(&format!(", {USED}"), "").chars() {
            match letter {
                VALUE => code += &args.next().map_or(String::new(), php_literal),
                THIS => code += "context()",
                letter => code.push(letter),
            }
        }
        code
    }

    /// A function as a value: `is_array(...)`.
    pub fn callable(name: &str) -> Php {
        Php::new(format!("{name}(...)"), Vec::new())
    }

    /// A static method as a value: `Str::upper(...)`.
    pub fn callable_of(class: String, name: &str) -> Php {
        Php::new(format!("\\{class}::{name}(...)"), Vec::new())
    }

    /// `$this` in a closure that `call()` or `Closure::bind()` gives to an object.
    pub fn this() -> Php {
        Php::new("$this", Vec::new())
    }

    /// What a PHP file returns.
    pub fn required(file: impl Into<Php>) -> Php {
        Php::new("(require ", Vec::new())._operator_of(file.into(), ")")
    }

    /// `php_match!(role; ["admin", "owner"] => 1, _ => 2)`: the value of the first equal case. PHP raises without one.
    pub fn matching(subject: Php, arms: Vec<(Vec<Php>, Php)>) -> Php {
        let mut php = Php::new("(match (", Vec::new());
        php._add("", subject);
        let mut before = ") { ".to_owned();
        for (cases, value) in arms {
            if cases.is_empty() {
                before += "default";
            }
            for (index, case) in cases.into_iter().enumerate() {
                php._add(if index > 0 { ", " } else { &before }, case);
                before.clear();
            }
            php._add(&format!("{before} => "), value);
            before = ", ".to_owned();
        }
        // Without any case it only raises.
        php._then(if before == ", " { " })" } else { ") {})" })
    }

    // PHP evaluates each one in turn, and keeps the last.
    pub fn last_of(statements: Vec<Php>) -> Php {
        let last = statements.len().saturating_sub(1);
        Php::list(statements)._then(&format!("[{last}]"))
    }

    pub fn list(items: Vec<Php>) -> Php {
        Php::array(items.into_iter().map(|item| (None, item)).collect())
    }

    // Compile the common short vector constructors once instead of expanding
    // vec! at every call site. The macro still converts each key before its value.
    pub fn one_entry(key: Php, value: Php) -> Php {
        Php::array(vec![(Some(key), value)])
    }

    pub fn two_entries(k1: Php, v1: Php, k2: Php, v2: Php) -> Php {
        Php::array(vec![(Some(k1), v1), (Some(k2), v2)])
    }

    pub fn array(items: Vec<(Option<Php>, Php)>) -> Php {
        Php::items(items.into_iter().map(|(key, item)| ("", key, item)).collect())
    }

    pub fn items(items: Vec<(&str, Option<Php>, Php)>) -> Php {
        let mut php = Php::new("[", Vec::new());
        for (index, (spread, key, item)) in items.into_iter().enumerate() {
            let comma = if index > 0 { ", " } else { "" };
            match key {
                Some(key) => {
                    php._add(comma, key);
                    php._add(" => ", item);
                }
                None => php._add(&format!("{comma}{spread}"), item),
            }
        }
        php._then("]")
    }

    /// The format with a value in place of each {}.
    pub fn text(format: &str, values: Vec<Php>) -> Php {
        let mut parts = Vec::new();
        let mut plain = String::new();
        let mut values = values.into_iter();
        let mut chars = format.chars().peekable();
        while let Some(c) = chars.next() {
            if (c == '{' || c == '}') && chars.peek() == Some(&c) {
                chars.next();
                plain.push(c);
            } else if c == '{' && chars.peek() == Some(&'}') {
                chars.next();
                if !plain.is_empty() {
                    parts.push(Php::from(std::mem::take(&mut plain)));
                }
                parts.push(values.next().expect("a value for each {}"));
            } else {
                plain.push(c);
            }
        }
        if !plain.is_empty() {
            parts.push(Php::from(plain));
        }
        let mut php = Php::new("(", Vec::new());
        for (index, part) in parts.into_iter().enumerate() {
            php._add(if index > 0 { " . " } else { "" }, part);
        }
        php._then(")")
    }
}

macro_rules! plain_expressions {
    ($($type:ty),*) => {
        $(impl From<$type> for Php {
            fn from(value: $type) -> Self {
                Php::new(VALUE, vec![value.into()])
            }
        })*
    };
}
plain_expressions!(Value, &Value, &str, String, i64, bool, f64);
impl From<&&Value> for Php {
    fn from(value: &&Value) -> Self {
        Php::from(*value)
    }
}
impl From<&String> for Php {
    fn from(value: &String) -> Self {
        Php::from(value.as_str())
    }
}
impl<const N: usize> From<[&str; N]> for Php {
    fn from(items: [&str; N]) -> Self {
        Php::from(Value::from(items))
    }
}
impl From<&Php> for Php {
    fn from(php: &Php) -> Self {
        php.clone()
    }
}
impl From<Php> for Value {
    #[track_caller]
    fn from(php: Php) -> Self {
        php.now()
    }
}

const EVALUATE: usize = 20;

/// Runs an expression: in Rust when it only reads what Rust has already, and in the backend otherwise.
fn evaluate(php: Php) -> Result<Value> {
    let Php { code, args, strict } = php;
    let mut app = Application::current()?;
    // A parameter gives its value as it came: a date and a case stay the objects that they are.
    #[cfg(rust_data)]
    if let ([value], Some((kind, "\u{1}"))) = (args.as_slice(), typed_parameter(&code)) {
        if let Some(value) = typed_value(kind, value).or_else(|| rust_backend::data::objects::is_of(value, kind).then(|| value.clone())).or_else(|| rust_backend::data::objects::case_of_parameter(value, kind)) {
            return Ok(value);
        }
    }
    #[cfg(rust_data)]
    let kind = typed_parameter(&code).map(|(kind, _)| kind.to_owned());
    #[cfg(rust_backend)]
    let value = app.step(EVALUATE, "the expression", vec![Text(code.into_bytes()), make_list(args)]);
    // A case written in the call itself, `accepts(Role::ADMIN)`, comes back as its value alone.
    #[cfg(rust_data)]
    let value = value.map(|value| kind.and_then(|kind| rust_backend::data::objects::case_of_parameter(&value, &kind)).unwrap_or(value));
    #[cfg(rust_backend)]
    return value;
    #[cfg(not(rust_backend))]
    {
        if code.len() == 1 && code.starts_with(THIS) {
            if let test @ Object(_) = app.test_object()? {
                return Ok(test);
            }
        }
        if let Some(value) = answered(&code, &args) {
            return Ok(value);
        }
        // The same constant of a class for the whole process, except a handle of this case.
        let id = php_id(1 << 13, false, &code);
        let constant = args.is_empty() && class_constant(&code);
        if constant {
            if let Some(value) = CONSTANTS.lock().ok().and_then(|all| all.get(&id).cloned()) {
                return Ok(value);
            }
            if let Some(value) = app.shared.borrow().tokens.get(&id) {
                return Ok(value.clone());
            }
        }
        let mut input = format!("{} ", STEP + EVALUATE);
        Text(code.clone().into_bytes()).encode(&mut input);
        Bool(strict.unwrap_or(STRICT.get())).encode(&mut input);
        for arg in &args {
            arg.encode(&mut input);
        }
        input.push('\n');
        let value = app.request(Some(STEP + EVALUATE), &input).map_err(|error| {
            // Kept only for the case that fails or expects it.
            if error.is::<ServiceException>() { located(error, STEP + EVALUATE, readable(&code, &args).leak()) } else { error }
        })?;
        if constant {
            if value.has_handles() {
                app.shared.borrow_mut().tokens.insert(id, value.clone());
            } else if let Ok(mut all) = CONSTANTS.lock() {
                all.insert(id, value.clone());
            }
        }
        Ok(value)
    }
}

/// The expression with its values in place, for an error.
fn readable(code: &str, args: &[Value]) -> String {
    let mut args = args.iter();
    let mut out = String::with_capacity(code.len());
    for letter in code.chars() {
        match letter {
            THIS => out.push_str("$this"),
            VALUE => match args.next() {
                Some(Text(text)) if text.len() <= 80 => out.push_str(&format!("'{}'", String::from_utf8_lossy(text))),
                Some(Int(number)) => out.push_str(&number.to_string()),
                Some(Bool(value)) => out.push_str(&value.to_string()),
                Some(Null) => out.push_str("null"),
                Some(Array(_)) => out.push_str("[...]"),
                _ => out.push_str("$value"),
            },
            letter => out.push(letter),
        }
    }
    out
}

// What Rust answers exactly for these operands.
fn answered(code: &str, args: &[Value]) -> Option<Value> {
    if let [value] = args {
        if let Some((kind, "\u{1}")) = typed_parameter(code) {
            return typed_value(kind, value);
        }
        if code == "((string)\u{1})" {
            return Application::native("cast_string", args);
        }
    }
    if let Some(Object(response)) = args.first() {
        return RESPONSES.with_borrow(|all| all.get(response)?.answer_expression(code, args));
    }
    None
}

/// A constant of a class, or a case of an enum.
#[derive(Clone, Copy)]
pub struct Constant {
    pub class: &'static str,
    pub name: &'static str,
}
impl From<Constant> for Php {
    fn from(constant: Constant) -> Self {
        Php::new(format!("\\{}::{}", class_path(constant.class), constant.name), Vec::new())
    }
}
impl From<Constant> for Value {
    #[track_caller]
    fn from(constant: Constant) -> Self {
        Php::from(constant).now()
    }
}

/// `App::Models::Tag`, as a macro writes it, in PHP's form.
pub fn class_path(path: &str) -> String {
    path.split("::").map(str::trim).collect::<Vec<_>>().join("\\")
}

/// A type of PHP: a class of `classes!`, or the text of any other.
pub trait TypeName {
    fn type_name(&self) -> String;
}
impl TypeName for &str {
    fn type_name(&self) -> String {
        (*self).to_owned()
    }
}
/// A class or null.
pub struct Nullable<T>(pub T);
impl<T: TypeName> TypeName for Nullable<T> {
    fn type_name(&self) -> String {
        format!("?{}", self.0.type_name())
    }
}

/// What an expression can start with: a value, another expression, a constant or the test.
pub trait Subject {
    fn as_php(&self) -> Php;

    /// `tag.attr("name")`: a property, or a column, an accessor or a relation of a model.
    fn attr(&self, name: &str) -> Php {
        self.as_php()._then("->")._then(name)
    }
    /// The same for a subject that can be null.
    fn attr_if_any(&self, name: &str) -> Php {
        self.as_php()._then("?->")._then(name)
    }
    fn set_attr(&self, name: &str, value: impl Into<Php>) -> Php
    where
        Self: Sized,
    {
        self.attr(name)._writable()._operator(" = ", value.into())
    }
    /// A method by its name in PHP.
    fn call(&self, name: &str, args: Vec<(&str, Php)>) -> Php {
        self.as_php()._method(name, args)
    }
    fn call_if_any(&self, name: &str, args: Vec<(&str, Php)>) -> Php {
        self.as_php()._then("?->")._then(name)._arguments(args)
    }
    /// What the test keeps in a variable to call it: a closure, or an object or pair that is callable.
    fn closure(&self) -> Php {
        Php::function("asClosure", vec![("", self.as_php())])
    }
    fn apply(&self, args: Vec<(&str, Php)>) -> Php {
        Php::new("(", Vec::new())._operator_of(self.as_php(), ")")._arguments(args)
    }
    /// A method whose name is a value.
    fn call_named(&self, name: impl Into<Php>, args: Vec<(&str, Php)>) -> Php
    where
        Self: Sized,
    {
        let mut php = self.as_php()._then("->{");
        php._add("", name.into());
        php._then("}")._arguments(args)
    }
    /// A property whose name is a value.
    fn attr_named(&self, name: impl Into<Php>) -> Php
    where
        Self: Sized,
    {
        let mut php = self.as_php();
        php._add("->{", name.into());
        php._then("}")
    }
    fn assign(&self, value: impl Into<Php>) -> Php
    where
        Self: Sized,
    {
        self.as_php()._writable()._operator(" = ", value.into())
    }
    /// An entry of an array, or of an object that answers as one.
    fn entry(&self, key: impl Into<Php>) -> Php
    where
        Self: Sized,
    {
        let mut php = self.as_php();
        php._add("[", key.into());
        php._then("]")
    }
    /// This, or the other value when it is null or missing.
    fn or(&self, other: impl Into<Php>) -> Php
    where
        Self: Sized,
    {
        self.as_php()._operator(" ?? ", other.into())
    }
    /// A method as a value: `$this->sync(...)`.
    fn callable(&self, method: &str) -> Php {
        self.as_php()._then(&format!("->{method}(...)"))
    }
    /// Adds an item at the end: `$rows[] = $row`.
    fn append(&self, item: impl Into<Php>) -> Php
    where
        Self: Sized,
    {
        let mut php = Php::new("(", Vec::new());
        php._add("", self.as_php()._writable());
        php._add("[] = ", item.into());
        php._then(")")
    }
    /// The value before `$this->calls++`, which adds one to it.
    fn add_after(&self) -> Php {
        Php::new("(", Vec::new())._operator_of(self.as_php()._writable(), "++)")
    }
    /// The value after `++$this->calls`.
    fn add_before(&self) -> Php {
        Php::new("(++", Vec::new())._operator_of(self.as_php()._writable(), ")")
    }
    fn subtract_after(&self) -> Php {
        Php::new("(", Vec::new())._operator_of(self.as_php()._writable(), "--)")
    }
    fn subtract_before(&self) -> Php {
        Php::new("(--", Vec::new())._operator_of(self.as_php()._writable(), ")")
    }
    /// A static property of the class that this names or is an object of.
    fn static_attr(&self, name: &str) -> Php {
        self.as_php()._then("::$")._then(name)
    }
    fn negated(&self) -> Php {
        Php::new("(-", Vec::new())._operator_of(self.as_php(), ")")
    }
    /// Without the warnings that PHP gives: `@unlink($path)`.
    fn quietly(&self) -> Php {
        Php::new("(@", Vec::new())._operator_of(self.as_php(), ")")
    }
    /// Throws this exception.
    fn throw(&self) -> Php {
        Php::new("(throw ", Vec::new())._operator_of(self.as_php(), ")")
    }
    /// A property that only the object itself can read.
    fn hidden_attr(&self, name: &str) -> Php {
        Php::new(format!("(fn() => $this->{name})->call("), Vec::new())._operator_of(self.as_php(), ")")
    }
    fn is_set(&self) -> Php {
        Php::new("isset(", Vec::new())._operator_of(self.as_php(), ")")
    }
    fn is_blank(&self) -> Php {
        Php::new("empty(", Vec::new())._operator_of(self.as_php(), ")")
    }
    fn is_not(&self) -> Php {
        Php::new("(!", Vec::new())._operator_of(self.as_php(), ")")
    }
    fn cloned(&self) -> Php {
        Php::new("(clone ", Vec::new())._operator_of(self.as_php(), ")")
    }
    /// `(string) $value`, and the same for int, float, bool, array and object.
    fn cast(&self, kind: &str) -> Php {
        Php::new(format!("(({kind})"), Vec::new())._operator_of(self.as_php(), ")")
    }
    /// The two values with an operator of PHP: `total.op("+", 1)`.
    fn op(&self, operator: &str, other: impl Into<Php>) -> Php
    where
        Self: Sized,
    {
        let on = self.as_php();
        // `+=`, `.=` and the like write in it.
        let writes = operator.ends_with('=') && !matches!(operator, "==" | "===" | "!=" | "!==" | "<=" | ">=");
        let on = if writes { on._writable() } else { on };
        on._operator(&format!(" {operator} "), other.into())
    }
    fn choose(&self, yes: impl Into<Php>, no: impl Into<Php>) -> Php
    where
        Self: Sized,
    {
        let mut php = Php::new("(", Vec::new());
        php._add("", self.as_php());
        php._add(" ? ", yes.into());
        php._add(" : ", no.into());
        php._then(")")
    }
    /// A static method of the class that this names or is an object of.
    fn call_static(&self, name: &str, args: Vec<(&str, Php)>) -> Php {
        self.as_php()._then("::")._then(name)._arguments(args)
    }
    /// An object of the class that this names.
    fn construct(&self, args: Vec<(&str, Php)>) -> Php {
        Php::new("(new (", Vec::new())._operator_of(self.as_php(), ")")._arguments(args)._then(")")
    }
    /// The name of its class: `$user::class`.
    fn class_of(&self) -> Php {
        self.as_php()._then("::class")
    }
    fn instance_of(&self, class: impl TypeName) -> Php
    where
        Self: Sized,
    {
        Php::new("(", Vec::new())._operator_of(self.as_php(), &format!(" instanceof {})", class.type_name()))
    }
    /// Whether PHP takes it as true in a condition.
    #[track_caller]
    fn truthy(&self) -> bool {
        self.as_php().now().truthy()
    }
    /// The value, which must be of this type: `user.typed(User)`, `total.typed("?int")`.
    fn typed(&self, kind: impl TypeName) -> Php
    where
        Self: Sized,
    {
        Php::new(format!("(static fn({} $v) => $v)(", kind.type_name()), Vec::new())._operator_of(self.as_php(), ")")
    }
    /// What a URL has for the model.
    fn route_key(&self) -> Php {
        self.as_php()._method("getRouteKey", Vec::new())
    }
    /// The columns of a new row, for `create!`.
    fn create_row(&self, columns: Vec<(&str, Php)>) -> Php {
        let columns = columns.into_iter().map(|(name, value)| (Some(Php::from(name.strip_prefix("r#").unwrap_or(name))), value)).collect();
        self.as_php()._method("create", vec![("", Php::array(columns))])
    }
}

impl Subject for Value {
    fn as_php(&self) -> Php {
        Php::from(self)
    }
}
impl Subject for Php {
    fn as_php(&self) -> Php {
        self.clone()
    }
}
impl Subject for Constant {
    fn as_php(&self) -> Php {
        Php::from(*self)
    }
}
impl Subject for Application {
    fn as_php(&self) -> Php {
        Php::new(THIS, Vec::new())
    }
}
impl Application {
    /// A closure that has the test as its `$this`.
    pub fn bound(&self, closure: impl Into<Php>) -> Php {
        Php::function("bindContext", vec![("", closure.into())])
    }
    /// The test itself: `$this`.
    pub fn this(&self) -> Php {
        self.as_php()
    }
}

/// The PHP file declares strict types: the suite build gives them to the expressions of its cases.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! strict_types {
    () => {};
}

/// Arguments for `call` and `apply`, whose methods this file does not declare. `"name" => value` is PHP's named
/// argument, and `"..." => values` spreads them.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! args {
    ($($value:expr $(=> $named:expr)?),* $(,)?) => { vec![$(php_argument!($value $(, $named)?)),*] };
}
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_argument {
    ($value:expr) => { ("", Php::from($value)) };
    ($name:expr, $value:expr) => { ($name, Php::from($value)) };
}
/// A list and an array with expressions: PHP evaluates them where they are.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_list {
    ($($value:expr),* $(,)?) => { Php::list(vec![$(Php::from($value)),*]) };
}
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_array {
    ($key:expr => $value:expr $(,)?) => { Php::one_entry(Php::from($key), Php::from($value)) };
    ($k1:expr => $v1:expr, $k2:expr => $v2:expr $(,)?) => {
        Php::two_entries(Php::from($k1), Php::from($v1), Php::from($k2), Php::from($v2))
    };
    ($($key:expr => $value:expr),* $(,)?) => { Php::array(vec![$((Some(Php::from($key)), Php::from($value))),*]) };
}
/// An array with the entries of others in it, as `[...$defaults, "id" => $id]`: `php_merge![..&defaults, "id" => &id]`.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_merge {
    (@ [$($done:tt)*]) => { Php::items(vec![$($done)*]) };
    (@ [$($done:tt)*] ..$value:expr $(, $($rest:tt)*)?) => { php_merge!(@ [$($done)* ("...", None, Php::from($value)),] $($($rest)*)?) };
    (@ [$($done:tt)*] $key:expr => $value:expr $(, $($rest:tt)*)?) => { php_merge!(@ [$($done)* ("", Some(Php::from($key)), Php::from($value)),] $($($rest)*)?) };
    (@ [$($done:tt)*] $value:expr $(, $($rest:tt)*)?) => { php_merge!(@ [$($done)* ("", None, Php::from($value)),] $($($rest)*)?) };
    ($($items:tt)*) => { php_merge!(@ [] $($items)*) };
}
/// A closure that PHP runs, written in Rust: `php_fn!((user: User) => user.attr("id").op("===", &id))`.
/// Its parameters are PHP's: the expression says what to do with them, once, when the test runs.
/// With statements it is a function, which says what it takes from the closure around it:
/// `php_fn!((items: "array", &total) use (rate) { for item in (items) { total += item; } })`.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_fn {
    (static $($rest:tt)*) => { php_fn!(@ "static " $($rest)*) };
    (($($rest:tt)*) $($body:tt)*) => { php_fn!(@ "" ($($rest)*) $($body)*) };
    (@ $static:literal ($($parameters:tt)*) => $body:expr) => {{
        let mut parameters: Vec<String> = Vec::new();
        php_parameters!(@ parameters [] $($parameters)*);
        Php::closure_of(concat!("(", $static, "fn("), &parameters, "", Php::from($body))
    }};
    (@ $static:literal ($($parameters:tt)*) $(use ($($used:tt)*))? -> ? $kind:tt { $($body:tt)* }) => {
        php_fn!(@@ $static [$($parameters)*] [$($($used)*)?] format!(": ?{}", php_type!($kind)), $($body)*)
    };
    (@ $static:literal ($($parameters:tt)*) $(use ($($used:tt)*))? -> $kind:tt { $($body:tt)* }) => {
        php_fn!(@@ $static [$($parameters)*] [$($($used)*)?] format!(": {}", php_type!($kind)), $($body)*)
    };
    (@ $static:literal ($($parameters:tt)*) $(use ($($used:tt)*))? { $($body:tt)* }) => {
        php_fn!(@@ $static [$($parameters)*] [$($($used)*)?] String::new(), $($body)*)
    };
    (@@ $static:literal [$($parameters:tt)*] [$($used:tt)*] $kind:expr, $($body:tt)*) => {{
        let mut used: Vec<String> = Vec::new();
        php_uses!(used $($used)*);
        let mut parameters: Vec<String> = Vec::new();
        php_parameters!(@ parameters [] $($parameters)*);
        let mut body = Php::new("", Vec::new());
        php_body!(@ body $($body)*);
        Php::function_of($static, &parameters, used, $kind, body)
    }};
}
/// A closure of Rust that PHP calls, with the signature that PHP sees:
/// `DB::listen(rust_fn!((query) use (&count) { count += 1; }))`. It takes a copy of each value
/// after `use`, by another name after `as`; `&` is a `Shared` variable, which it changes for the test too. A first `app,` gives
/// it the application.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! rust_fn {
    (@ $app:ident static $($rest:tt)*) => { rust_fn!(@@ $app "static " $($rest)*) };
    (@ $app:ident $($rest:tt)*) => { rust_fn!(@@ $app "" $($rest)*) };
    (@@ $app:ident $static:literal ($($parameters:tt)*) $(use ($($used:tt)*))? -> ? $kind:tt $body:block) => {
        rust_fn!(@@@ $app $static [$($parameters)*] [$($($used)*)?] [format!(": ?{}", php_type!($kind))], $body)
    };
    (@@ $app:ident $static:literal ($($parameters:tt)*) $(use ($($used:tt)*))? -> $kind:tt $body:block) => {
        rust_fn!(@@@ $app $static [$($parameters)*] [$($($used)*)?] [format!(": {}", php_type!($kind))], $body)
    };
    (@@ $app:ident $static:literal ($($parameters:tt)*) $(use ($($used:tt)*))? $body:block) => {
        rust_fn!(@@@ $app $static [$($parameters)*] [$($($used)*)?] [], $body)
    };
    (@@@ $app:ident $static:literal [$($parameters:tt)*] [$($used:tt)*] $kind:tt, $body:block) => {{
        rust_uses!(@ $($used)*);
        #[allow(unused_variables)]
        let callback = Application::current().or_raise().register(move |$app, args| {
            rust_uses!(& $($used)*);
            rust_parameters!(args 0, $($parameters)*);
            Returned::returned($body)
        });
        rust_fn!(@:signature callback $static [$($parameters)*] $kind)
    }};
    (@:signature $callback:ident $static:literal [] []) => {
        Php::callback_closure(concat!("(", $static, "fn("), $callback, None)
    };
    (@:signature $callback:ident $static:literal [$name:ident $($php:literal)? $(: $kind:tt)? $(,)?] []) => {
        Php::callback_closure(concat!("(", $static, "fn("), $callback,
            Some((php_variable!($name $($php)?), rust_fn!(@:type $($kind)?))))
    };
    (@:type) => { String::new() };
    (@:type $kind:tt) => { php_type!($kind) };
    (@:signature $callback:ident $static:literal [$($parameters:tt)*] []) => {
        rust_fn!(@:signature $callback $static [$($parameters)*] [String::new()])
    };
    (@:signature $callback:ident $static:literal [$($parameters:tt)*] [$kind:expr]) => {{
        let (mut parameters, mut values): (Vec<String>, Vec<(&str, Php)>) = Default::default();
        php_parameters!(@ parameters [] $($parameters)*);
        rust_values!(values $($parameters)*);
        Php::closure_of(concat!("(", $static, "fn("), &parameters, &$kind, $callback.apply(values))
    }};
    ($app:ident, $($rest:tt)*) => { rust_fn!(@ $app $($rest)*) };
    ($($rest:tt)*) => { rust_fn!(@ app $($rest)*) };
}
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! rust_uses {
    (@) => {};
    (@ & $name:ident $(as $local:ident)? $(, $($rest:tt)*)?) => { rust_uses!(@@ $name [$($local)?] $name.clone()); rust_uses!(@ $($($rest)*)?); };
    (@ $name:ident $(as $local:ident)? $(, $($rest:tt)*)?) => { rust_uses!(@@ $name [$($local)?] $name.taken()); rust_uses!(@ $($($rest)*)?); };
    (@@ $name:ident [] $value:expr) => { let $name = $value; };
    (@@ $name:ident [$local:ident] $value:expr) => { let $local = $value; };
    (&) => {};
    // `count += 1` needs its own `mut` one in each call.
    (& & $name:ident $(as $local:ident)? $(, $($rest:tt)*)?) => { rust_uses!(&& $name [$($local)?]); rust_uses!(& $($($rest)*)?); };
    (& $name:ident $(as $local:ident)? $(, $($rest:tt)*)?) => { rust_uses!(& $($($rest)*)?); };
    (&& $name:ident []) => { #[allow(unused_mut, unused_variables)] let mut $name = $name.clone(); };
    (&& $name:ident [$local:ident]) => { #[allow(unused_mut, unused_variables)] let mut $local = $local.clone(); };
}
/// The variables of the parameters: the values that PHP gave, in order.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! rust_parameters {
    ($args:ident $index:expr, ) => {};
    ($args:ident $index:expr, & $name:ident $($php:literal)? : ? $kind:tt $(= $default:expr)? $(, $($rest:tt)*)?) => {
        #[allow(unused_variables)]
        let $name = Reference($args.value($index));
        rust_parameters!($args $index + 1, $($($rest)*)?);
    };
    ($args:ident $index:expr, & $name:ident $($php:literal)? : $kind:tt $(= $default:expr)? $(, $($rest:tt)*)?) => {
        #[allow(unused_variables)]
        let $name = Reference($args.value($index));
        rust_parameters!($args $index + 1, $($($rest)*)?);
    };
    ($args:ident $index:expr, & $name:ident $($php:literal)? $(= $default:expr)? $(, $($rest:tt)*)?) => {
        #[allow(unused_variables)]
        let $name = Reference($args.value($index));
        rust_parameters!($args $index + 1, $($($rest)*)?);
    };
    ($args:ident $index:expr, $name:ident $($php:literal)? : ? $kind:tt $(= $default:expr)? $(, $($rest:tt)*)?) => {
        #[allow(unused_variables)]
        let $name = $args.declared($index, || php_type!($kind).to_string());
        rust_parameters!($args $index + 1, $($($rest)*)?);
    };
    ($args:ident $index:expr, $name:ident $($php:literal)? : $kind:tt $(= $default:expr)? $(, $($rest:tt)*)?) => {
        #[allow(unused_variables)]
        let $name = $args.declared($index, || php_type!($kind).to_string());
        rust_parameters!($args $index + 1, $($($rest)*)?);
    };
    ($args:ident $index:expr, $name:ident $($php:literal)? $(= $default:expr)? $(, $($rest:tt)*)?) => {
        #[allow(unused_variables)]
        let $name = $args.value($index);
        rust_parameters!($args $index + 1, $($($rest)*)?);
    };
}
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! rust_values {
    ($list:ident) => {};
    ($list:ident & $name:ident $($php:literal)? : ? $kind:tt $(= $default:expr)? $(, $($rest:tt)*)?) => {
        $list.push(("", Php::function("sharedValue", vec![("", $name)])));
        rust_values!($list $($($rest)*)?);
    };
    ($list:ident & $name:ident $($php:literal)? : $kind:tt $(= $default:expr)? $(, $($rest:tt)*)?) => {
        $list.push(("", Php::function("sharedValue", vec![("", $name)])));
        rust_values!($list $($($rest)*)?);
    };
    ($list:ident & $name:ident $($php:literal)? $(= $default:expr)? $(, $($rest:tt)*)?) => {
        $list.push(("", Php::function("sharedValue", vec![("", $name)])));
        rust_values!($list $($($rest)*)?);
    };
    ($list:ident $name:ident $($php:literal)? : ? $kind:tt $(= $default:expr)? $(, $($rest:tt)*)?) => {
        $list.push(("", $name));
        rust_values!($list $($($rest)*)?);
    };
    ($list:ident $name:ident $($php:literal)? : $kind:tt $(= $default:expr)? $(, $($rest:tt)*)?) => {
        $list.push(("", $name));
        rust_values!($list $($($rest)*)?);
    };
    ($list:ident $name:ident $($php:literal)? $(= $default:expr)? $(, $($rest:tt)*)?) => {
        $list.push(("", $name));
        rust_values!($list $($($rest)*)?);
    };
}
/// What a function takes from the closure around it: `rate`, or `&total` to change it there.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_uses {
    ($list:ident) => {};
    ($list:ident & $name:ident $(, $($rest:tt)*)?) => { $list.push(format!("&{}", $name.code)); php_uses!($list $($($rest)*)?); };
    ($list:ident $name:ident $(, $($rest:tt)*)?) => { $list.push($name.code.clone()); php_uses!($list $($($rest)*)?); };
}
/// A type of PHP as a signature has it: a class, or the text of any other.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_type {
    ($kind:tt) => { TypeName::type_name(&$kind) };
}
/// `(user: User, &total, limit "maxItems": ?"int" = Null)`: the literal is the name in PHP, when it is another.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_parameters {
    (@ $list:ident []) => {};
    (@ $list:ident [$($flag:literal)*] pub $($rest:tt)*) => { php_parameters!(@ $list [$($flag)* "public "] $($rest)*); };
    (@ $list:ident [$($flag:literal)*] protected $($rest:tt)*) => { php_parameters!(@ $list [$($flag)* "protected "] $($rest)*); };
    (@ $list:ident [$($flag:literal)*] private $($rest:tt)*) => { php_parameters!(@ $list [$($flag)* "private "] $($rest)*); };
    (@ $list:ident [$($flag:literal)*] readonly $($rest:tt)*) => { php_parameters!(@ $list [$($flag)* "readonly "] $($rest)*); };
    (@ $list:ident [$($flag:literal)*] & $($rest:tt)*) => { php_parameters!(@ $list [$($flag)* "&"] $($rest)*); };
    (@ $list:ident [$($flag:literal)*] $name:ident $($php:literal)? : ? $kind:tt $(= $default:expr)? $(, $($rest:tt)*)?) => {
        php_parameters!(@@ $list $name $($php)?, concat!($($flag),*), format!("?{}", php_type!($kind)) $(, $default)?);
        php_parameters!(@ $list [] $($($rest)*)?);
    };
    (@ $list:ident [$($flag:literal)*] $name:ident $($php:literal)? : $kind:tt $(= $default:expr)? $(, $($rest:tt)*)?) => {
        php_parameters!(@@ $list $name $($php)?, concat!($($flag),*), php_type!($kind) $(, $default)?);
        php_parameters!(@ $list [] $($($rest)*)?);
    };
    (@ $list:ident [$($flag:literal)*] $name:ident $($php:literal)? $(= $default:expr)? $(, $($rest:tt)*)?) => {
        php_parameters!(@@ $list $name $($php)?, concat!($($flag),*), String::new() $(, $default)?);
        php_parameters!(@ $list [] $($($rest)*)?);
    };
    (@@ $list:ident $name:ident $($php:literal)?, $flags:expr, $kind:expr $(, $default:expr)?) => {
        php_parameter(&mut $list, $flags, php_variable!($name $($php)?), $kind, None $(.or(Some(Php::from($default))))?);
        let $name = Php::variable(php_variable!($name $($php)?));
    };
}
/// The statements of a function or method of PHP, in Rust. A condition and a list have parentheses:
/// `let total = 0; for (key, item) in (items) { if (item.op(">", 1)) { total += item; } } total`.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_body {
    (@ $done:ident) => {};
    (@ $done:ident let $name:ident $($php:literal)? = $value:expr; $($rest:tt)*) => {
        let value = Php::from($value);
        let $name = Php::variable(php_variable!($name $($php)?));
        $done.statement("", $name.assign(value));
        php_body!(@ $done $($rest)*);
    };
    // A variable that only the blocks after it set.
    (@ $done:ident let $name:ident $($php:literal)?; $($rest:tt)*) => {
        let $name = Php::variable(php_variable!($name $($php)?));
        php_body!(@ $done $($rest)*);
    };
    (@ $done:ident return; $($rest:tt)*) => { $done.code.push_str("return; "); php_body!(@ $done $($rest)*); };
    (@ $done:ident return $value:expr; $($rest:tt)*) => { $done.statement("return ", Php::from($value)); php_body!(@ $done $($rest)*); };
    (@ $done:ident continue; $($rest:tt)*) => { $done.code.push_str("continue; "); php_body!(@ $done $($rest)*); };
    (@ $done:ident break; $($rest:tt)*) => { $done.code.push_str("break; "); php_body!(@ $done $($rest)*); };
    (@ $done:ident unset($value:expr); $($rest:tt)*) => { $done.head("unset(", Php::from($value), "); "); php_body!(@ $done $($rest)*); };
    (@ $done:ident echo $value:expr; $($rest:tt)*) => { $done.statement("echo ", Php::from($value)); php_body!(@ $done $($rest)*); };
    (@ $done:ident static $name:ident $($php:literal)? = $value:expr; $($rest:tt)*) => {
        let $name = Php::variable(php_variable!($name $($php)?));
        $done.statement(&format!("static {} = ", $name.code), Php::from($value));
        php_body!(@ $done $($rest)*);
    };
    (@ $done:ident if ($test:expr) { $($body:tt)* } $($rest:tt)*) => {
        $done.head("if (", Php::from($test), ") { ");
        php_body!(@@ $done { $($body)* });
        php_body!(@ $done $($rest)*);
    };
    (@ $done:ident else if ($test:expr) { $($body:tt)* } $($rest:tt)*) => {
        $done.head("elseif (", Php::from($test), ") { ");
        php_body!(@@ $done { $($body)* });
        php_body!(@ $done $($rest)*);
    };
    (@ $done:ident else { $($body:tt)* } $($rest:tt)*) => {
        $done.code.push_str("else { ");
        php_body!(@@ $done { $($body)* });
        php_body!(@ $done $($rest)*);
    };
    (@ $done:ident while ($test:expr) { $($body:tt)* } $($rest:tt)*) => {
        $done.head("while (", Php::from($test), ") { ");
        php_body!(@@ $done { $($body)* });
        php_body!(@ $done $($rest)*);
    };
    (@ $done:ident for ($key:ident $($php_key:literal)?, $item:ident $($php:literal)?) in ($list:expr) { $($body:tt)* } $($rest:tt)*) => {
        $done.head("foreach (", Php::from($list), concat!(" as $", php_variable!($key $($php_key)?), " => $", php_variable!($item $($php)?), ") { "));
        php_body!(@@ $done { let $key $($php_key)?; let $item $($php)?; $($body)* });
        php_body!(@ $done $($rest)*);
    };
    (@ $done:ident for $item:ident $($php:literal)? in ($list:expr) { $($body:tt)* } $($rest:tt)*) => {
        $done.head("foreach (", Php::from($list), concat!(" as $", php_variable!($item $($php)?), ") { "));
        php_body!(@@ $done { let $item $($php)?; $($body)* });
        php_body!(@ $done $($rest)*);
    };
    (@ $done:ident try { $($body:tt)* } $($rest:tt)*) => {
        $done.code.push_str("try { ");
        php_body!(@@ $done { $($body)* });
        php_body!(@ $done $($rest)*);
    };
    (@ $done:ident catch ($error:ident $($php:literal)? : $kind:tt) { $($body:tt)* } $($rest:tt)*) => {
        $done.code.push_str(&format!("catch ({} ${}) {{ ", php_type!($kind), php_variable!($error $($php)?)));
        php_body!(@@ $done { let $error $($php)?; $($body)* });
        php_body!(@ $done $($rest)*);
    };
    (@ $done:ident finally { $($body:tt)* } $($rest:tt)*) => {
        $done.code.push_str("finally { ");
        php_body!(@@ $done { $($body)* });
        php_body!(@ $done $($rest)*);
    };
    (@ $done:ident $name:ident = $value:expr; $($rest:tt)*) => { $done.statement("", $name.assign(Php::from($value))); php_body!(@ $done $($rest)*); };
    (@ $done:ident $name:ident += $value:expr; $($rest:tt)*) => { $done.statement("", $name.op("+=", Php::from($value))); php_body!(@ $done $($rest)*); };
    (@ $done:ident $name:ident -= $value:expr; $($rest:tt)*) => { $done.statement("", $name.op("-=", Php::from($value))); php_body!(@ $done $($rest)*); };
    (@ $done:ident $value:expr; $($rest:tt)*) => { $done.statement("", Php::from($value)); php_body!(@ $done $($rest)*); };
    // The value of the function.
    (@ $done:ident $value:expr) => { $done.statement("return ", Php::from($value)); };
    (@@ $done:ident { $($body:tt)* }) => {{
        php_body!(@ $done $($body)*);
        $done.code.push_str("} ");
    }};
}
/// An object of a class that only the test has, which PHP declares:
/// ```text
/// php_class!((&actor) extends Catalog implements Countable {
///     use FormatsRows { format_row as pub };
///     pub calls: "array" = list![];
///     fn new(this, private actor: Actor) {}
///     pub fn tables(this, database: "string" = "main") -> "array" {
///         this.attr("calls").append(&database);
///         list![]
///     }
/// })
/// ```
/// Its methods run in PHP, so they only have their parameters: give the class what it needs from the test.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_class {
    // Classes with the same body in two places of a file are two classes.
    (# $site:literal $($rest:tt)*) => { php_class!(@ concat!("/* ", $site, " */ "), $($rest)*) };
    (readonly $($rest:tt)*) => { php_class!(@ "", readonly $($rest)*) };
    (($($args:tt)*) $($rest:tt)*) => { php_class!(@ "", ($($args)*) $($rest)*) };
    (@ $site:expr, readonly $($rest:tt)*) => { php_class!(@@ $site, "readonly ", $($rest)*) };
    (@ $site:expr, $($rest:tt)*) => { php_class!(@@ $site, "", $($rest)*) };
    (@@ $site:expr, $kind:literal, ($($args:tt)*) $(extends $parent:ident)? $(implements $($contract:ident),+)? { $($members:tt)* }) => {{
        let args = args![$($args)*];
        let mut class = Php::new("", Vec::new());
        $(class.code.push_str(&format!(" extends {}", php_type!($parent)));)?
        $(class.code.push_str(&format!(" implements {}", [$(php_type!($contract)),+].join(", ")));)?
        class.code.push_str(" { ");
        php_members!(class [] $($members)*);
        Php::class_of(concat!($site, $kind), args, class)
    }};
}
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_members {
    ($class:ident []) => {};
    ($class:ident [] use $($used:ident),+; $($rest:tt)*) => {
        $class.code.push_str(&format!("use {}; ", [$(php_type!($used)),+].join(", ")));
        php_members!($class [] $($rest)*);
    };
    ($class:ident [] use $($used:ident),+ { $($method:ident as $($word:ident)+),* $(,)? }; $($rest:tt)*) => {
        $class.code.push_str(&format!("use {} {{ ", [$(php_type!($used)),+].join(", ")));
        $($class.code.push_str(&trait_alias(stringify!($method), &[$(stringify!($word)),+]));)*
        $class.code.push_str("} ");
        php_members!($class [] $($rest)*);
    };
    ($class:ident [$($flag:literal)*] pub $($rest:tt)*) => { php_members!($class [$($flag)* "public "] $($rest)*); };
    ($class:ident [$($flag:literal)*] protected $($rest:tt)*) => { php_members!($class [$($flag)* "protected "] $($rest)*); };
    ($class:ident [$($flag:literal)*] private $($rest:tt)*) => { php_members!($class [$($flag)* "private "] $($rest)*); };
    ($class:ident [$($flag:literal)*] static $($rest:tt)*) => { php_members!($class [$($flag)* "static "] $($rest)*); };
    ($class:ident [$($flag:literal)*] readonly $($rest:tt)*) => { php_members!($class [$($flag)* "readonly "] $($rest)*); };
    ($class:ident [$($flag:literal)*] const $name:ident : $kind:tt = $value:expr; $($rest:tt)*) => {
        $class.constant_of(&format!(concat!($($flag,)* "const {} ", stringify!($name)), php_type!($kind)), Php::from($value));
        php_members!($class [] $($rest)*);
    };
    ($class:ident [$($flag:literal)*] const $name:ident = $value:expr; $($rest:tt)*) => {
        $class.constant_of(concat!($($flag,)* "const ", stringify!($name)), Php::from($value));
        php_members!($class [] $($rest)*);
    };
    ($class:ident [$($flag:literal)*] fn $name:ident $($php:literal)? ($($parameters:tt)*) -> ? $kind:tt { $($body:tt)* } $($rest:tt)*) => {
        php_members!(@ $class [$($flag)*] php_name!($name $($php)?), format!(": ?{}", php_type!($kind)), ($($parameters)*) { $($body)* });
        php_members!($class [] $($rest)*);
    };
    ($class:ident [$($flag:literal)*] fn $name:ident $($php:literal)? ($($parameters:tt)*) -> $kind:tt { $($body:tt)* } $($rest:tt)*) => {
        php_members!(@ $class [$($flag)*] php_name!($name $($php)?), format!(": {}", php_type!($kind)), ($($parameters)*) { $($body)* });
        php_members!($class [] $($rest)*);
    };
    ($class:ident [$($flag:literal)*] fn $name:ident $($php:literal)? ($($parameters:tt)*) { $($body:tt)* } $($rest:tt)*) => {
        php_members!(@ $class [$($flag)*] php_name!($name $($php)?), String::new(), ($($parameters)*) { $($body)* });
        php_members!($class [] $($rest)*);
    };
    ($class:ident [$($flag:literal)*] $name:ident $($php:literal)? : ? $kind:tt $(= $value:expr)?; $($rest:tt)*) => {
        $class.property(concat!($($flag),*), format!("?{} ", php_type!($kind)), php_name!($name $($php)?), None $(.or(Some(Php::from($value))))?);
        php_members!($class [] $($rest)*);
    };
    ($class:ident [$($flag:literal)*] $name:ident $($php:literal)? : $kind:tt $(= $value:expr)?; $($rest:tt)*) => {
        $class.property(concat!($($flag),*), php_type!($kind) + " ", php_name!($name $($php)?), None $(.or(Some(Php::from($value))))?);
        php_members!($class [] $($rest)*);
    };
    ($class:ident [$($flag:literal)*] $name:ident $($php:literal)? $(= $value:expr)?; $($rest:tt)*) => {
        $class.property(concat!($($flag),*), String::new(), php_name!($name $($php)?), None $(.or(Some(Php::from($value))))?);
        php_members!($class [] $($rest)*);
    };
    (@ $class:ident [$($flag:literal)*] $name:expr, $kind:expr, ($($parameters:tt)*) { $($body:tt)* }) => {{
        let mut parameters: Vec<String> = Vec::new();
        php_parameters!(@ parameters [] $($parameters)*);
        let mut body = Php::new("", Vec::new());
        php_body!(@ body $($body)*);
        $class.method(concat!($($flag),*), $name, &parameters, $kind, body);
    }};
}
/// `format_row as pub`, `rows as protected own_rows`.
pub fn trait_alias(method: &str, words: &[&str]) -> String {
    let words: Vec<String> = words.iter().map(|word| if *word == "pub" { "public".to_owned() } else { camel(word) }).collect();
    format!("{} as {}; ", camel(method), words.join(" "))
}
/// The value of the first case equal to the subject, in PHP: `php_match!(role; ["admin", "owner"] => 1, _ => 2)`
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_match {
    ($subject:expr; $($case:tt => $value:expr),* $(,)?) => {
        Php::matching(Php::from($subject), vec![$((php_match!(@ $case), Php::from($value))),*])
    };
    (@ [$($case:expr),*]) => { vec![$(Php::from($case)),*] };
    (@ _) => { Vec::new() };
}
/// The statements of a closure that PHP runs, whose value is the last one:
/// `php_do! { let user = find(&id); user.save(); user.attr("name") }`
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_do {
    (@ $done:ident let $name:ident $($php:literal)? = $value:expr; $($rest:tt)*) => {
        let value = Php::from($value);
        let $name = Php::variable(php_variable!($name $($php)?));
        $done.push($name.assign(value));
        php_do!(@ $done $($rest)*)
    };
    (@ $done:ident $value:expr; $($rest:tt)*) => {
        $done.push(Php::from($value));
        php_do!(@ $done $($rest)*)
    };
    (@ $done:ident $value:expr) => { $done.push(Php::from($value)); };
    ($($statements:tt)*) => {{
        let mut done: Vec<Php> = Vec::new();
        php_do!(@ done $($statements)*);
        Php::last_of(done)
    }};
}
/// A parameter of a closure or a method. PHP takes only a constant for its default value.
/// The name of a variadic one starts with three dots, and `this` is not one of them in PHP.
pub fn php_parameter(list: &mut Vec<String>, flags: &str, name: &str, kind: String, default: Option<Php>) {
    if name == "this" {
        return;
    }
    let (flags, by) = flags.strip_suffix('&').map_or((flags, ""), |flags| (flags, "&"));
    let kind = if kind.is_empty() { kind } else { kind + " " };
    let default = default.map_or(String::new(), |default| format!(" = {}", default.literal()));
    let spread = if name.starts_with("...") { "..." } else { "" };
    list.push(format!("{flags}{kind}{by}{spread}${}{default}", name.trim_start_matches('.')));
}
fn php_literal(value: &Value) -> String {
    match value {
        Null => "null".to_owned(),
        Bool(value) => value.to_string(),
        Int(number) => number.to_string(),
        Float(number) if number.is_nan() => "NAN".to_owned(),
        Float(number) if number.is_infinite() => if *number > 0.0 { "INF" } else { "-INF" }.to_owned(),
        Float(number) => {
            let digits = php_float(*number);
            if digits.contains(['.', 'e', 'E']) { digits } else { digits + ".0" }
        }
        Text(text) => match std::str::from_utf8(text) {
            Ok(text) if !text.chars().any(|c| c < ' ' && c != '\n') => format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'")),
            _ => format!("\"{}\"", text.iter().map(|byte| format!("\\x{byte:02x}")).collect::<String>()),
        },
        Array(items) => format!("[{}]", items.iter().map(|(key, item)| format!("{} => {}", php_literal(key), php_literal(item))).collect::<Vec<_>>().join(", ")),
        _ => panic!("PHP needs a constant here: give the class or the function what it needs from the test"),
    }
}
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_variable {
    ($name:ident) => { stringify!($name) };
    ($name:ident $php:literal) => { $php };
}
/// `php_text!("/users/{}", user.route_key())`
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_text {
    ($format:literal $(, $value:expr)* $(,)?) => { Php::text($format, vec![$(Php::from($value)),*]) };
}

/// What a closure takes without `&`: the value that a `Shared` one has now.
pub trait Taken {
    type Own;
    fn taken(&self) -> Self::Own;
}
impl Taken for Shared {
    type Own = Value;
    fn taken(&self) -> Value {
        self.get()
    }
}
macro_rules! taken {
    ($($kind:ty),*) => { $(impl Taken for $kind {
        type Own = Self;
        fn taken(&self) -> Self {
            self.clone()
        }
    })* };
}
taken!(Value, Reference, Checks, Php);

/// What a closure of Rust gives to PHP: nothing is `null`.
pub trait Returned {
    fn returned(self) -> Result<Value>;
}
impl Returned for () {
    fn returned(self) -> Result<Value> {
        Ok(Null)
    }
}
impl Returned for Result<Value> {
    fn returned(self) -> Result<Value> {
        self
    }
}

/// A parameter that PHP takes by reference: `set` changes the variable of who called.
#[derive(Clone)]
pub struct Reference(pub Value);
impl Reference {
    pub fn get(&self) -> Value {
        self.0.attr("value").now()
    }
    pub fn set(&self, value: impl Into<Php>) {
        self.0.set_attr("value", value).now();
    }
}

// `count += 1` and `count -= 1`, as `$count++` and `$count--`.
impl std::ops::AddAssign<i64> for Shared {
    #[track_caller]
    fn add_assign(&mut self, step: i64) {
        self.set(self.get().after(step).or_raise());
    }
}
impl std::ops::SubAssign<i64> for Shared {
    #[track_caller]
    fn sub_assign(&mut self, step: i64) {
        self.set(self.get().after(-step).or_raise());
    }
}

/// `str_contains()`, which needs PHP only for what is not text.
#[track_caller]
pub fn text_contains(text: impl Into<Php>, part: impl Into<Php>) -> bool {
    let (text, part) = (text.into().now(), part.into().now());
    match (&text, &part) {
        (Text(_), Text(_)) => text.check("toContain", &part).or_raise(),
        _ => Php::function("\\str_contains", vec![("", Php::from(text)), ("", Php::from(part))]).now().truthy(),
    }
}

/// What PHP gives to a closure of Rust.
pub trait Arguments {
    fn value(&self, index: usize) -> Value;
    /// The one of a parameter with a type.
    fn declared(&self, index: usize, kind: impl FnOnce() -> String) -> Value;
}
impl Arguments for Vec<Value> {
    fn value(&self, index: usize) -> Value {
        self.get(index).cloned().unwrap_or_else(|| raise("missing callback argument".into()))
    }
    #[cfg(rust_data)]
    fn declared(&self, index: usize, kind: impl FnOnce() -> String) -> Value {
        // The evaluator gives a case as its value alone, and `===` compares it with the cases that the test writes.
        let value = self.value(index);
        rust_backend::data::objects::case_of_parameter(&value, &format!("?{}", kind())).unwrap_or(value)
    }
    #[cfg(not(rust_data))]
    fn declared(&self, index: usize, _: impl FnOnce() -> String) -> Value {
        self.value(index)
    }
}

/// `with_company` is `withCompany` in PHP.
pub fn camel(name: &str) -> String {
    let name = name.strip_prefix("r#").unwrap_or(name);
    let mut out = String::with_capacity(name.len());
    let mut upper = false;
    for letter in name.chars() {
        if letter == '_' && out.contains(|c| c != '_') {
            upper = true;
        } else if std::mem::take(&mut upper) {
            out.push(letter.to_ascii_uppercase());
        } else {
            out.push(letter);
        }
    }
    out
}

#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_name {
    ($name:ident) => { &camel(stringify!($name)) };
    ($name:ident $php:literal) => { $php };
}
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_arguments {
    (@ $first:ident) => { Php::one_argument($first.into()) };
    (@ $first:ident, $second:ident) => { Php::two_arguments($first.into(), $second.into()) };
    ($(@)? $($value:ident $($named:literal)?),*) => { vec![$((concat!("" $(, $named)?), $value.into())),*] };
}
/// The methods of PHP that a file calls, with their names in Rust's form:
/// `methods! { with_company(company); }` lets it write `factory.with_company(&company)`.
/// `create_user(email: "ownerEmail")` gives PHP a named argument, and `= "name"` another method's name.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! methods {
    ($($name:ident($($value:ident $(: $named:literal)?),* $(,)?) $(= $php:literal)?;)*) => {
        trait Methods: Subject {
            $(fn $name(&self $(, $value: impl Into<Php>)*) -> Php {
                self.as_php()._method(php_name!($name $($php)?), php_arguments!(@ $($value $($named)?),*))
            })*
        }
        impl<T: Subject> Methods for T {}
    };
}
/// The functions of PHP that a file calls.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! functions {
    ($($name:ident($($value:ident $(: $named:literal)?),* $(,)?) $(= $php:literal)?;)*) => {
        $(fn $name($($value: impl Into<Php>),*) -> Php {
            Php::function(function_name!($name $($php)?), php_arguments!(@ $($value $($named)?),*))
        })*
    };
}
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! function_name {
    ($name:ident) => { stringify!($name) };
    ($name:ident $php:literal) => { $php };
}
// These expressions are identical for every class apart from the path.
// Compile the formatting once, even when a batch names hundreds of classes.
pub fn class_property(path: &str, name: &str) -> Php {
    Php::new(format!("\\{}::${name}", class_path(path)), Vec::new())
}
pub fn class_type_name(path: &str) -> String {
    format!("\\{}", class_path(path))
}

/// The classes of PHP that a file names, with the static methods, constructors and constants it
/// uses: `classes! { App::Models::Tag { const LIMIT; factory(); } }`.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! classes {
    ($($($part:ident)::+ $(as $alias:ident)? { $($body:tt)* })*) => { $(classes!(@ [$($alias)?] [stringify!($($part)::+)] { $($body)* } $($part)::+);)* };
    (@ [] [$path:expr] $body:tt $class:ident) => { classes!(@struct $class $path, $body); };
    (@ [] [$path:expr] $body:tt $first:ident :: $($rest:ident)::+) => { classes!(@ [] [$path] $body $($rest)::+); };
    (@ [$alias:ident] [$path:expr] $body:tt $($part:ident)::+) => { classes!(@struct $alias $path, $body); };
    (@struct $class:ident $path:expr, { const $($constant:ident),*; $($methods:tt)* }) => {
        classes!(@struct $class $path, { $($methods)* });
        #[allow(non_upper_case_globals)]
        impl $class {
            $(const $constant: Constant = Constant { class: $path, name: stringify!($constant) };)*
        }
    };
    (@struct $class:ident $path:expr, { $($name:ident($($value:ident $(: $named:literal)?),* $(,)?) $(= $php:literal)?;)* }) => {
        #[allow(non_camel_case_types)]
        #[derive(Clone, Copy)]
        struct $class;
        #[allow(clippy::new_ret_no_self)]
        impl $class {
            $(fn $name($($value: impl Into<Php>),*) -> Php {
                Php::of_class(&class_path($path), php_name!($name $($php)?), php_arguments!(@ $($value $($named)?),*))
            })*
            fn class() -> String {
                class_path($path)
            }
            fn property(name: &str) -> Php {
                $crate::class_property($path, name)
            }
        }
        impl TypeName for $class {
            fn type_name(&self) -> String {
                $crate::class_type_name($path)
            }
        }
    };
}
/// `create!(Issue::factory().closed() { title: "X" }).now()`
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! create {
    ($class:ident $(:: $factory:ident)? ($($arg:expr),* $(,)?) $(.$state:ident($($value:expr),* $(,)?))* { $($column:ident : $given:expr),* $(,)? }) => {
        $class $(::$factory)?($($arg),*)$(.$state($($value),*))*.create_row(vec![$((stringify!($column), Php::from($given))),*])
    };
}

// --- Expectations ----------------------------------------------------------

/// `checks.expect(issue.attr("title")).to_be("X")`
pub trait Expect {
    fn expect(&self, value: impl Into<Value>) -> Expectation;
}
impl Expect for Checks {
    #[track_caller]
    fn expect(&self, value: impl Into<Value>) -> Expectation {
        self.record(1);
        Expectation { value: value.into(), negated: false }
    }
}
/// The value of `checks.expect(value)`. A mismatch fails the test; `?` is for a comparison that
/// itself fails, such as one that PHP rejects.
pub struct Expectation {
    pub value: Value,
    pub negated: bool,
}
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! expectations {
    ($($name:ident $php:literal),* ; $($with:ident $php_with:literal),* ; $($two:ident $php_two:literal),*) => {
        // The names are those of Pest, which end a chain.
        #[allow(dead_code, clippy::wrong_self_convention)]
        impl Expectation {
            fn unary(matcher: &str) -> bool {
                matches!(matcher, $($php)|*)
            }
            /// How many values a matcher compares with; None for one that isn't here.
            pub fn takes(matcher: &str) -> Option<usize> {
                match matcher {
                    $($php)|* => Some(0),
                    $($php_with)|* => Some(1),
                    $($php_two)|* => Some(2),
                    _ => None,
                }
            }
            $(#[track_caller]
            pub fn $name(self) -> Result<()> {
                self.matches($php, Null)
            })*
            $(#[track_caller]
            pub fn $with(self, want: impl Into<Value>) -> Result<()> {
                self.matches($php_with, want.into())
            })*
            $(#[track_caller]
            pub fn $two(self, first: impl Into<Value>, second: impl Into<Value>) -> Result<()> {
                let first = first.into();
                self.matches($php_two, list![first, second.into()])
            })*
        }
    };
}
expectations! {
    to_be_null "toBeNull", to_be_true "toBeTrue", to_be_false "toBeFalse", to_be_empty "toBeEmpty", to_be_string "toBeString",
    to_be_array "toBeArray", to_be_int "toBeInt", to_be_bool "toBeBool", to_be_float "toBeFloat", to_be_falsy "toBeFalsy",
    to_be_truthy "toBeTruthy", to_be_numeric "toBeNumeric", to_be_scalar "toBeScalar", to_be_object "toBeObject",
    to_be_iterable "toBeIterable", to_be_digits "toBeDigits", to_be_alpha "toBeAlpha", to_be_alpha_numeric "toBeAlphaNumeric",
    to_be_lowercase "toBeLowercase", to_be_uppercase "toBeUppercase", to_be_snake_case "toBeSnakeCase",
    to_be_kebab_case "toBeKebabCase", to_be_camel_case "toBeCamelCase", to_be_studly_case "toBeStudlyCase", to_be_uuid "toBeUuid",
    to_be_ulid "toBeUlid", to_be_email "toBeEmail", to_be_url "toBeUrl", to_be_slug "toBeSlug", to_be_ip_address "toBeIpAddress",
    to_be_mac_address "toBeMacAddress", to_be_hostname "toBeHostname", to_be_domain "toBeDomain", to_be_base64 "toBeBase64",
    to_be_hexadecimal "toBeHexadecimal";
    to_be "toBe", to_contain "toContain", to_have_count "toHaveCount", to_have_key "toHaveKey", to_start_with "toStartWith",
    to_end_with "toEndWith", to_be_greater_than "toBeGreaterThan", to_be_less_than "toBeLessThan",
    to_be_greater_than_or_equal "toBeGreaterThanOrEqual", to_be_less_than_or_equal "toBeLessThanOrEqual", to_match "toMatch",
    to_be_instance_of "toBeInstanceOf", to_equal "toEqual", to_equal_canonicalizing "toEqualCanonicalizing", to_be_in "toBeIn";
    to_have_key_with "toHaveKeyWith", to_equal_with_delta "toEqualWithDelta"
}
#[allow(dead_code)]
impl Expectation {
    pub fn not(mut self) -> Self {
        self.negated = !self.negated;
        self
    }
    #[track_caller]
    pub fn matches(self, matcher: &str, want: Value) -> Result<()> {
        match self.missed(matcher, &want)? {
            Some(why) => panic!("{why}"),
            None => Ok(()),
        }
    }
    /// Why it doesn't hold, if so.
    pub fn missed(&self, matcher: &str, want: &Value) -> Result<Option<String>> {
        // Pest counts these as two assertions.
        if matches!(matcher, "toBeGreaterThanOrEqual" | "toBeLessThanOrEqual") {
            asserted();
        }
        Ok((self.value.holds(matcher, want)? == self.negated).then(|| self.failure(matcher, want)))
    }
    // Null is a placeholder for a missing operand, not the expected value of a predicate.
    #[cold]
    fn failure(&self, matcher: &str, want: &Value) -> String {
        if !Self::unary(matcher) {
            let not = if self.negated { "not " } else { "" };
            if matcher == "toBe" {
                let relation = if self.negated { "expected anything but" } else { "expected" };
                return format!("{not}toBe: got {}, {relation} {}", brief(&self.value), brief(want));
            }
            let args = match (matcher, want) {
                ("toHaveKeyWith" | "toEqualWithDelta", Array(args)) => args.iter().map(|(_, v)| brief(v)).collect::<Vec<_>>().join(", "),
                _ => brief(want),
            };
            return format!("{not}{matcher}({args}): got {}", brief(&self.value));
        }
        let actual = match &self.value {
            Text(bytes) => format!("'{}'", String::from_utf8_lossy(bytes).escape_debug()),
            Array(_) if !self.negated && matches!(matcher, "toBeTrue" | "toBeFalse" | "toBeNull") => "an array".into(),
            value => shown(value),
        };
        let name = matcher.trim_start_matches("toBe").to_ascii_lowercase();
        if self.negated {
            return match matcher {
                "toBeTrue" | "toBeFalse" | "toBeNull" | "toBeTruthy" | "toBeFalsy" => format!("Expecting {actual} not to be {name} ."),
                _ => format!("not {matcher}(): got {actual}"),
            };
        }
        match matcher {
            "toBeTruthy" => "Failed asserting that false is true.".into(),
            "toBeFalsy" => "Failed asserting that true is false.".into(),
            "toBeTrue" | "toBeFalse" | "toBeNull" => format!("Failed asserting that {actual} is {name}."),
            "toBeString" | "toBeInt" | "toBeFloat" | "toBeArray" | "toBeObject" | "toBeIterable"
            | "toBeScalar" | "toBeBool" | "toBeNumeric" => format!("Failed asserting that {actual} is of type {name}."),
            _ => format!("{matcher}(): got {actual}"),
        }
    }
}
fn brief(value: &Value) -> String {
    let text = match value {
        Text(text) => format!("{:?}", String::from_utf8_lossy(text)),
        // The date, the case or the collection that it is, and not its number.
        #[cfg(rust_data)]
        Object(_) if rust_backend::data::objects::told(value).is_some() => shown(value),
        other => format!("{other:?}"),
    };
    if text.chars().count() > 400 { text.chars().take(400).chain("...".chars()).collect() } else { text }
}

impl Value {
    /// Whether a matcher of Pest holds. PHP decides on its objects, and on what it compares its own way.
    pub fn holds(&self, matcher: &str, want: &Value) -> Result<bool> {
        #[cfg(rust_data)]
        rust_backend::bindings::asserted(self, matcher, want)?;
        #[cfg(rust_backend)]
        if let Some(answer) = rust_backend::language::matches_unsized(self, matcher, want)? {
            return Ok(answer);
        }
        // A list that a method of the enum gives has its cases by their values, as expect() compares them.
        #[cfg(rust_data)]
        if matcher == "toContain" && matches!(self, Array(_)) && rust_backend::data::objects::is_case(want) {
            return rust_backend::data::objects::opened(self).check(matcher, &rust_backend::data::objects::opened(want));
        }
        // The settings of a file that the environment changes: an array, of which a helper of the project says each part.
        #[cfg(rust_data)]
        if rust_backend::environment::is_file(self) && matcher != "toHaveKey" {
            return if matcher == "toBeArray" { Ok(true) } else { Err(format!("needs PHP ({matcher} of a whole file of config/, which reads the environment: a helper says one setting, `config.app.name`)").into()) };
        }
        let in_php = match matcher {
            "toContain" => matches!((self, want), (Object(_), _) | (Text(_), Null | Bool(_) | Int(_) | Float(_) | Array(_) | Object(_))),
            "toHaveKey" if !matches!(self, Array(_)) => {
                return Php::function("keySubject", vec![("", Php::from(self))]).result()?.check(matcher, want);
            }
            "toHaveCount" | "toBeEmpty" | "toBeIterable" => matches!(self, Object(_)),
            "toBeGreaterThan" | "toBeLessThan" | "toBeGreaterThanOrEqual" | "toBeLessThanOrEqual" => !matches!((self, want), (Int(_), Int(_))),
            // The same value is equal, whatever its type: NaN is not the same as itself.
            "toEqual" if self == want && !self.has_handles() => return Ok(true),
            "toBeIn" => {
                if !matches!(want, Array(_) | Object(_)) {
                    return Err("expected iterable for toBeIn".into());
                }
                return want.holds("toContain", self);
            }
            "toHaveKey" | "toBe" | "toBeNull" | "toBeTrue" | "toBeFalse" | "toBeString" | "toBeNumeric" | "toBeFloat" | "toBeScalar" | "toBeObject" | "toBeTruthy"
            | "toBeFalsy" | "toBeInt" | "toBeArray" | "toBeBool" | "toStartWith" | "toEndWith" => false,
            _ => true,
        };
        if in_php {
            return Ok(Application::current()?.step(21, "the expectation", vec![self.clone(), text(matcher), want.clone()])? == Bool(true));
        }
        let holds = self.check(matcher, want)?;
        #[cfg(rust_data)]
        if !holds && matcher == "toBe" && rust_backend::data::objects::may_be_cases(self, want) {
            return Err("needs PHP (toBe of arrays that differ in what may be a case of an enum or its value)".into());
        }
        #[cfg(rust_data)]
        if !holds {
            browser_data::unlike(format!("{matcher}: found {}, expected {}", shown(self), shown(want)));
        }
        Ok(holds)
    }

    /// `rows.at("name")?`: an entry of an array, a byte of a string, or what an object of PHP answers for the key.
    #[track_caller]
    pub fn at(&self, key: impl Into<Value>) -> Result<Value> {
        let key = key.into();
        #[cfg(rust_data)]
        if let Some(items) = rust_backend::data::objects::collection(self) {
            return items.get(&key).and_then(rust_backend::bindings::taken);
        }
        #[cfg(rust_data)]
        if let Some(value) = rust_backend::http_request_entry(self, &key) {
            return value;
        }
        match self {
            Object(_) => Php::function("offsetValue", vec![("", Php::from(self)), ("", Php::from(key))]).result(),
            #[cfg(rust_data)]
            _ => self.get(&key).and_then(rust_backend::bindings::taken),
            #[cfg(not(rust_data))]
            _ => self.get(&key),
        }
    }
    /// The items of an array or of a PHP iterator, in turn: `for issue in issues.iter() { ... }`
    pub fn iter(&self) -> impl Iterator<Item = Value> + use<> {
        self.entries().map(|(_, item)| item)
    }
    /// The keys with their items: `for (name, value) in columns.entries() { ... }`
    pub fn entries(&self) -> impl Iterator<Item = (Value, Value)> + use<> {
        #[cfg(rust_data)]
        let opened = rust_backend::data::objects::collection(self)
            .or_else(|| rust_backend::xml::is_simple(self).then(|| Array(rust_backend::xml::walked(self).or_raise())))
            .or_else(|| rust_backend::generators::for_the_test(self).or_raise().map(Array));
        #[cfg(rust_data)]
        let this = opened.as_ref().unwrap_or(self);
        #[cfg(not(rust_data))]
        let this = self;
        #[cfg(rust_data)]
        let mut walk = rust_backend::Walk::of_iterator(this);
        let (items, pull) = match this {
            Array(items) => (items.clone(), None),
            #[cfg(rust_data)]
            Object(_) if walk.is_some() => (Vec::new(), None),
            Object(_) => (Vec::new(), Some(Php::function("iteration", vec![("", Php::from(self))]).now())),
            _ => raise("expected iterable for foreach".into()),
        };
        let mut items = items.into_iter();
        std::iter::from_fn(move || {
            #[cfg(rust_data)]
            if let Some(walk) = &mut walk {
                return walk.next().or_raise();
            }
            match &pull {
                #[cfg(rust_data)]
                None => items.next().map(|(key, item)| (key, rust_backend::bindings::taken(item).or_raise())),
                #[cfg(not(rust_data))]
                None => items.next(),
                Some(pull) => match pull.apply(Vec::new()).now() {
                    Array(pair) => {
                        let mut pair = pair.into_iter().map(|(_, part)| part);
                        pair.next().zip(pair.next())
                    }
                    _ => None,
                },
            }
        })
    }
    /// The entry of a path of keys, or null without one: `rows.lookup(list![0, "name"])?`
    pub fn lookup(&self, keys: impl Into<Value>) -> Result<Value> {
        self.nested("lookup", keys.into())
    }
    /// Whether the entry of a path of keys is there and is not null.
    pub fn has(&self, keys: impl Into<Value>) -> Result<bool> {
        Ok(self.nested("isset", keys.into())?.truthy())
    }
    /// How many entries an array or a countable object has.
    pub fn len(&self) -> Result<Value> {
        self.nested("count", list![])
    }
    /// The value after `++`, or `--` with -1.
    pub fn after(&self, step: i64) -> Result<Value> {
        match self {
            Int(number) if number.checked_add(step).is_some() => Ok(Int(number + step)),
            _ => Php::new(if step > 0 { "(++\u{1})" } else { "(--\u{1})" }, vec![self.clone()]).result(),
        }
    }
    /// This array with an entry at a path of keys, as `$rows[0]["name"] = $value` leaves it.
    pub fn with_entry(&self, keys: impl Into<Value>, value: impl Into<Value>) -> Result<Value> {
        let (keys, value) = (keys.into(), value.into());
        if let (Array(_), Array(path)) = (self, &keys) {
            let path: Vec<Value> = path.iter().map(|(_, key)| key.clone()).collect();
            let mut changed = self.clone();
            if path.iter().all(Value::plain_offset) && changed.set_path(&path, &value, false) {
                return Ok(changed);
            }
        }
        Php::function("withEntry", vec![("", Php::from(self)), ("", Php::from(keys)), ("", Php::from(value))]).result()
    }
    /// The same for an array at a path of keys: `$rows[0]["tags"][] = $value`.
    pub fn with_item_in(&self, keys: impl Into<Value>, value: impl Into<Value>) -> Result<Value> {
        Php::function("withItem", vec![("", Php::from(self)), ("", Php::from(keys.into())), ("", Php::from(value.into()))]).result()
    }
    /// This array without the entry at a path of keys.
    pub fn without_entry(&self, keys: impl Into<Value>) -> Result<Value> {
        Php::function("withoutEntry", vec![("", Php::from(self)), ("", Php::from(keys.into()))]).result()
    }
    /// This array with one more item, as `$rows[] = $value` leaves it.
    pub fn with_item(&self, value: impl Into<Value>) -> Result<Value> {
        self.grown("append", vec![self.clone(), value.into()], list![])
    }
    /// The same in place: `names.push_next(tag.attr("name"))?`
    pub fn push_next(&mut self, value: impl Into<Value>) -> Result<()> {
        let value = value.into();
        if self.is_list() {
            return self.push_item(value);
        }
        *self = self.with_item(value)?;
        Ok(())
    }
    /// The same for the array at a key: `$rows[$key][] = $value`.
    pub fn with_item_at(&self, key: impl Into<Value>, value: impl Into<Value>) -> Result<Value> {
        let key = key.into();
        self.grown("append_nested", vec![self.clone(), key.clone(), value.into()], list![key])
    }
    fn grown(&self, op: &str, args: Vec<Value>, keys: Value) -> Result<Value> {
        if let Some(value) = Application::native(op, &args) {
            return Ok(value);
        }
        let value = args.last().cloned().unwrap_or(Null);
        Php::function("withItem", vec![("", Php::from(self)), ("", Php::from(keys)), ("", Php::from(value))]).result()
    }
    fn nested(&self, op: &str, keys: Value) -> Result<Value> {
        let Array(keys) = keys else { return Err("expected a list of keys".into()) };
        let keys: Vec<Value> = keys.into_iter().map(|(_, key)| key).collect();
        if let Some(value) = self.peek(op, &keys) {
            #[cfg(rust_data)]
            let value = rust_backend::bindings::taken(value)?;
            return Ok(value);
        }
        let entry = keys.into_iter().fold(Php::from(self), |php, key| php.entry(key));
        match op {
            "lookup" => entry.or(Null),
            "isset" => entry.is_set(),
            _ => Php::function("\\count", vec![("", entry)]),
        }
        .result()
    }
}

// --- Database --------------------------------------------------------------

impl Application {
    fn in_database(&self, step: usize, table: Value, columns: Option<Value>, expected: Value) -> DatabaseAssertion {
        DatabaseAssertion { app: self.same(), step, table, columns, expected, connection: Null }
    }
    pub fn assert_database_has(&self, table: impl Into<Value>, columns: impl Into<Value>) -> DatabaseAssertion {
        self.in_database(2, table.into(), Some(columns.into()), Bool(true))
    }
    pub fn assert_database_missing(&self, table: impl Into<Value>, columns: impl Into<Value>) -> DatabaseAssertion {
        self.in_database(2, table.into(), Some(columns.into()), Bool(false))
    }
    pub fn assert_database_count(&self, table: impl Into<Value>, count: impl Into<Value>) -> DatabaseAssertion {
        self.in_database(3, table.into(), None, count.into())
    }
    pub fn assert_database_empty(&self, table: impl Into<Value>) -> DatabaseAssertion {
        self.assert_database_count(table, 0)
    }
    pub fn assert_model_exists(&self, model: &Value) -> DatabaseAssertion {
        self.in_database(4, model.clone(), None, Bool(true))
    }
    pub fn assert_model_missing(&self, model: &Value) -> DatabaseAssertion {
        self.in_database(4, model.clone(), None, Bool(false))
    }
}

pub struct DatabaseAssertion {
    pub app: Application,
    pub step: usize,
    pub table: Value,
    pub columns: Option<Value>,
    pub expected: Value,
    pub connection: Value,
}

impl DatabaseAssertion {
    pub fn connection(mut self, name: impl Into<Value>) -> Self {
        self.connection = name.into();
        self
    }

    #[track_caller]
    pub fn check(self) -> Result<()> {
        asserted();
        let table = shown(&self.table);
        let columns = self.columns.as_ref().map(shown).unwrap_or_default();
        let mut args = vec![self.table];
        args.extend(self.columns);
        args.push(self.connection);
        let found = self.app.step(self.step, "the database assertion", args)?;
        assert!(found == self.expected, "expected {} for the rows of {table} {columns}, got {}", shown(&self.expected), shown(&found));
        Ok(())
    }

    #[track_caller]
    pub fn wait(self) -> Result<()> {
        self.check()
    }
}

impl std::future::IntoFuture for DatabaseAssertion {
    type Output = ();
    type IntoFuture = std::future::Ready<()>;

    #[track_caller]
    fn into_future(self) -> Self::IntoFuture {
        match self.check() {
            Ok(checked) => std::future::ready(checked),
            Err(error) => panic!("the database assertion threw: {error}"),
        }
    }
}

// --- Responses -------------------------------------------------------------

pub fn asserted() {
    ASSERTED.set(ASSERTED.get() + 1);
}

// A value in a failure message, as JSON.
pub fn shown(value: &Value) -> String {
    let mut out = String::new();
    show(value, &mut out);
    if out.chars().count() > 2000 {
        out = out.chars().take(2000).collect::<String>() + "…";
    }
    out
}

pub fn show(value: &Value, out: &mut String) {
    match value {
        Null => out.push_str("null"),
        Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Int(value) => out.push_str(&value.to_string()),
        Float(value) => out.push_str(&format!("{value:?}")),
        Text(bytes) => out.push_str(&format!("{:?}", String::from_utf8_lossy(bytes))),
        Array(items) => {
            let list = value.is_list();
            out.push(if list { '[' } else { '{' });
            for (i, (key, item)) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                if !list {
                    show(key, out);
                    out.push_str(": ");
                }
                show(item, out);
            }
            out.push(if list { ']' } else { '}' });
        }
        #[cfg(rust_data)]
        Object(_) if rust_backend::data::objects::told(value).is_some() => out.push_str(&rust_backend::data::objects::told(value).unwrap_or_default()),
        Object(_) | Callback(_) | Stream(_) => out.push_str("a PHP object"),
    }
}

impl Response {
    pub fn excerpt(&self) -> String {
        let body = self.body.as_deref().map(String::from_utf8_lossy).unwrap_or_else(|| "a streamed body".into());
        format!("The response was {} with the body:\n{}", self.status, body.chars().take(2000).collect::<String>())
    }

    pub fn header(&self, name: &str) -> Option<String> {
        // Symfony reads X_NAME as X-Name.
        let name = name.replace('_', "-");
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name.as_bytes())).map(|(_, value)| String::from_utf8_lossy(value).into_owned())
    }

    #[track_caller]
    pub fn text(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(self.body.as_deref().expect("the response is streamed, so it has no text"))
    }

    #[track_caller]
    pub fn json(&self) -> &Value {
        match self.body_json() {
            Some(body) => body,
            None => panic!("expected a JSON response\n\n{}", self.excerpt()),
        }
    }
}

#[cfg_attr(unit_runtime, macro_export)]
macro_rules! assert_statuses {
    ($($name:ident => $status:literal,)*) => {
        $(#[track_caller]
        pub fn $name(&self) -> &Self {
            self.assert_status($status)
        })*
    };
}

impl Application {
    // php! with its arguments by reference.
    #[inline(never)]
    pub fn php_ref(&mut self, id: usize, code: &'static str, args: &[&Value]) -> Result<Value> {
        self.php(id, code, args.iter().map(|&value| value.clone()).collect())
    }

    /// Run the PHP of one step. The suite build wrote it to a file under this id.
    pub fn php(&mut self, id: usize, code: &'static str, args: Vec<Value>) -> Result<Value> {
        #[cfg(rust_backend)]
        return rust_backend::evaluated(code, args);
        // The step's code, without the names of its Rust arguments after a NUL.
        let code = code.split('\0').next().unwrap_or(code);
        if code == "$this" {
            // The test's own object, the same one for the whole case.
            if let test @ Object(_) = self.test_object()? {
                return Ok(test);
            }
            let test = self.call(id, args).map_err(|error| located(error, id, code))?;
            self.shared.borrow_mut().tokens.insert(usize::MAX, test.clone());
            return Ok(test);
        }
        if let Some((ty, argument)) = typed_parameter(code) {
            // A literal null or one local: Rust knows its type.
            let value = match (argument, args.as_slice()) {
                ("null", []) => Some(&Null),
                (name, [value]) if name.starts_with('$') && !name[1..].contains(|c: char| c != '_' && !c.is_ascii_alphanumeric()) => Some(value),
                _ => None,
            };
            if let Some(value) = value.and_then(|value| typed_value(ty, value)) {
                return Ok(value);
            }
        }
        if args.is_empty() && class_constant(code) {
            if let Some(value) = CONSTANTS.lock().ok().and_then(|all| all.get(&id).cloned()) {
                return Ok(value);
            }
            if let Some(value) = self.shared.borrow().tokens.get(&id) {
                return Ok(value.clone());
            }
            let value = self.call(id, args).map_err(|error| located(error, id, code))?;
            if value.has_handles() {
                // An enum case: its handle holds for this case only.
                self.shared.borrow_mut().tokens.insert(id, value.clone());
            } else if let Ok(mut all) = CONSTANTS.lock() {
                all.insert(id, value.clone());
            }
            return Ok(value);
        }
        if let [Object(object)] = args.as_slice() {
            if let Some(value) = RESPONSES.with_borrow(|all| all.get(object)?.answer(code)) {
                return Ok(value);
            }
        }
        self.call(id, args).map_err(|error| located(error, id, code))
    }
}

impl Response {
    // What these steps read of a response. PHP answers the others, and reports an invalid body.
    pub fn answer(&self, code: &str) -> Option<Value> {
        let code = code.replace("(static fn(TestResponse $v) => $v)", "");
        let read = |before: &str, after: &str| {
            let name = code.strip_prefix(before)?.strip_suffix(after)?.trim_start_matches('(').trim_end_matches(')');
            let name = name.strip_prefix('$')?;
            name.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric()).then_some(())
        };
        if ["()", ")"].iter().any(|end| code.ends_with(end)) {
            if read("responseStatus(", ")").or_else(|| read("", "->status()")).or_else(|| read("", "->getStatusCode()")).is_some() {
                return Some(Int(self.status));
            }
            if read("responseOk(", ")").is_some() {
                return Some(Bool(self.status == 200));
            }
            if read("", "->json()").is_some() {
                return self.body_json().cloned();
            }
        }
        let (response, path) = code.strip_suffix("')")?.split_once("->json('")?;
        let name = response.strip_prefix('$')?;
        let plain = name.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric()) && !path.contains(['\'', '\\']);
        plain.then(|| self.body_json().map(|json| descend(json, path)))?
    }

    // The same for an expression, whose literals are arguments.
    pub fn answer_expression(&self, code: &str, args: &[Value]) -> Option<Value> {
        match (code, args) {
            ("responseStatus(\u{1})", [_]) => return Some(Int(self.status)),
            ("responseOk(\u{1})", [_]) => return Some(Bool(self.status == 200)),
            _ => {}
        }
        let read = code.strip_prefix("(static fn(\\Illuminate\\Testing\\TestResponse $v) => $v)(").map_or(code.to_owned(), |rest| rest.replacen(')', "", 1));
        match (read.strip_prefix(VALUE)?, args) {
            ("->status()" | "->getStatusCode()", [_]) => Some(Int(self.status)),
            ("->json()", [_]) => self.body_json().cloned(),
            ("->json(\u{1})", [_, Text(path)]) => {
                let path = std::str::from_utf8(path).ok().filter(|path| !path.contains(['\'', '\\']))?;
                self.body_json().map(|json| descend(json, path))
            }
            _ => None,
        }
    }

    pub fn body_json(&self) -> Option<&Value> {
        self.json.get_or_init(|| parse_json(self.body.as_deref()?).filter(|json| !matches!(json, Null | Bool(false)))).as_ref()
    }
}

// A translated test keeps every PHP value in a Value, also its responses.
impl Value {
    #[track_caller]
    pub fn response(&self) -> std::rc::Rc<Response> {
        asserted();
        let Object(id) = self else { panic!("expected an HTTP response, got {}", shown(self)) };
        RESPONSES.with_borrow(|all| all.get(id).cloned()).expect("expected an HTTP response, got another PHP object")
    }

    #[track_caller]
    pub fn assert_status(&self, expected: impl Into<Value>) -> &Self {
        let (response, expected) = (self.response(), expected.into());
        assert!(Int(response.status) == expected, "expected the status {}\n\n{}", shown(&expected), response.excerpt());
        self
    }

    assert_statuses! {
        assert_ok => 200, assert_created => 201, assert_accepted => 202, assert_moved_permanently => 301,
        assert_found => 302, assert_not_modified => 304, assert_temporary_redirect => 307,
        assert_permanent_redirect => 308, assert_bad_request => 400, assert_unauthorized => 401,
        assert_payment_required => 402, assert_forbidden => 403, assert_not_found => 404,
        assert_method_not_allowed => 405, assert_not_acceptable => 406, assert_request_timeout => 408,
        assert_conflict => 409, assert_gone => 410, assert_unsupported_media_type => 415,
        assert_unprocessable => 422, assert_failed_dependency => 424, assert_too_many_requests => 429,
        assert_internal_server_error => 500, assert_service_unavailable => 503,
    }

    #[track_caller]
    pub fn assert_status_class(&self, class: i64, name: &str) -> &Self {
        let response = self.response();
        assert!(response.status / 100 == class, "expected a {name} status\n\n{}", response.excerpt());
        self
    }

    #[track_caller]
    pub fn assert_successful(&self) -> &Self {
        self.assert_status_class(2, "successful")
    }

    #[track_caller]
    pub fn assert_client_error(&self) -> &Self {
        self.assert_status_class(4, "client error")
    }

    #[track_caller]
    pub fn assert_server_error(&self) -> &Self {
        self.assert_status_class(5, "server error")
    }

    #[track_caller]
    pub fn assert_no_content(&self) -> &Self {
        self.assert_status(204);
        let response = self.response();
        assert!(response.body.as_ref().is_some_and(Vec::is_empty), "expected an empty body\n\n{}", response.excerpt());
        self
    }

    #[track_caller]
    pub fn assert_header(&self, name: &str, expected: impl Into<Value>) -> &Self {
        let (response, expected) = (self.response(), String::from_utf8_lossy(&expected.into().concat_bytes().expect("a header is text")).into_owned());
        let actual = response.header(name);
        assert!(actual.as_ref().is_some_and(|actual| actual.to_lowercase() == expected.to_lowercase()), "expected the header {name} to be {expected:?}, but it's {actual:?}");
        self
    }

    #[track_caller]
    pub fn assert_header_present(&self, name: &str) -> &Self {
        assert!(self.response().header(name).is_some(), "expected the header {name}");
        self
    }

    #[track_caller]
    pub fn assert_header_missing(&self, name: &str) -> &Self {
        assert!(self.response().header(name).is_none(), "unexpected header {name}");
        self
    }

    /// Assert that the body has the text, escaped for HTML.
    #[track_caller]
    pub fn assert_see(&self, text: impl Into<Value>) -> &Self {
        let (response, wanted) = (self.response(), escaped(text.into()));
        assert!(response.text().contains(&wanted), "expected the response to contain {wanted:?}\n\n{}", response.excerpt());
        self
    }

    #[track_caller]
    pub fn assert_dont_see(&self, text: impl Into<Value>) -> &Self {
        let (response, unwanted) = (self.response(), escaped(text.into()));
        assert!(!response.text().contains(&unwanted), "expected the response not to contain {unwanted:?}\n\n{}", response.excerpt());
        self
    }

    #[track_caller]
    pub fn assert_json_path(&self, path: impl Into<Value>, expected: impl Into<Value>) -> &Self {
        let (response, path, expected) = (self.response(), path_of(path.into()), expected.into());
        let actual = descend(response.json(), &path);
        assert!(!holds_object(&expected), "{path} is compared with a PHP object: assert it in php!(...)");
        assert!(actual == expected, "expected {path} of the JSON response to be {}, but it's {}\n\n{}", shown(&expected), shown(&actual), response.excerpt());
        self
    }

    /// The value at a path of the JSON body, or null.
    #[track_caller]
    pub fn json_path(&self, path: &str) -> Value {
        descend(self.response().json(), path)
    }

    #[track_caller]
    pub fn assert_json_missing_path(&self, path: impl Into<Value>) -> &Self {
        let (response, path) = (self.response(), path_of(path.into()));
        assert!(!has_path(response.json(), &path), "unexpected {path} in the JSON response\n\n{}", response.excerpt());
        self
    }

    #[track_caller]
    pub fn assert_json_count(&self, count: impl Into<Value>) -> &Self {
        let response = self.response();
        assert_count(response.json(), count.into(), "the JSON response", &response);
        self
    }

    #[track_caller]
    pub fn assert_json_count_at(&self, path: impl Into<Value>, count: impl Into<Value>) -> &Self {
        let (response, path) = (self.response(), path_of(path.into()));
        assert_count(&descend(response.json(), &path), count.into(), &path, &response);
        self
    }

    /// Assert that the JSON body contains these keys and values, among others.
    #[track_caller]
    pub fn assert_json(&self, expected: impl Into<Value>) -> &Self {
        let (response, expected) = (self.response(), expected.into());
        if holds_object(&expected) {
            assert_object_json(response.json(), expected, false);
            return self;
        }
        // Laravel throws for a body that is a single value.
        assert!(matches!(response.json(), Array(_)) && contains(response.json(), &expected), "expected the JSON response to contain {}\n\n{}", shown(&expected), response.excerpt());
        self
    }

    #[track_caller]
    pub fn assert_exact_json(&self, expected: impl Into<Value>) -> &Self {
        let (response, expected) = (self.response(), expected.into());
        if holds_object(&expected) {
            assert_object_json(response.json(), expected, true);
            return self;
        }
        // Laravel makes a list of a body that is a single value.
        let actual = match response.json() {
            array @ Array(_) => array.clone(),
            value => Array(vec![(Int(0), value.clone())]),
        };
        assert!(same_json(&actual, &expected), "expected the JSON response to be exactly {}\n\n{}", shown(&expected), response.excerpt());
        self
    }

    #[track_caller]
    pub fn assert_json_structure(&self, structure: impl Into<Value>) -> &Self {
        let (response, structure) = (self.response(), structure.into());
        if let Some(missing) = missing_key(response.json(), &structure) {
            panic!("expected {missing} in the JSON response\n\n{}", response.excerpt());
        }
        self
    }

    /// Assert that each field has a validation error.
    #[track_caller]
    pub fn assert_invalid(&self, fields: &[&str]) -> &Self {
        let response = self.response();
        let errors = descend(response.json(), "errors");
        for field in fields {
            assert!(errors.plain_entry(&key_of(field)).is_some(), "expected a validation error for {field}\n\n{}", response.excerpt());
        }
        self
    }
}

pub fn path_of(path: Value) -> String {
    String::from_utf8_lossy(&path.concat_bytes().expect("a JSON path is text")).into_owned()
}

pub fn holds_object(value: &Value) -> bool {
    match value {
        Object(_) | Callback(_) | Stream(_) => true,
        Array(items) => items.iter().any(|(_, item)| holds_object(item)),
        _ => false,
    }
}

#[track_caller]
pub fn assert_count(value: &Value, count: Value, name: &str, response: &Response) {
    let actual = if let Array(items) = value { Int(items.len() as i64) } else { Null };
    assert!(actual == count, "expected {name} to have {} items, not {}\n\n{}", shown(&count), shown(&actual), response.excerpt());
}

// PHP turns the numeric keys of an object into integers.
pub fn key_of(segment: &str) -> Value {
    match segment.parse::<i64>() {
        Ok(number) if number.to_string() == segment => Int(number),
        _ => text(segment),
    }
}

pub fn entry<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    if let Some(found) = value.plain_entry(&key_of(path)) {
        return Some(found);
    }
    path.split('.').try_fold(value, |value, segment| value.plain_entry(&key_of(segment)))
}

// Laravel's assertJsonMissingPath: with a *, it looks for the path in the keys of Arr::dot().
pub fn has_path(value: &Value, path: &str) -> bool {
    fn dotted(value: &Value, before: &str, found: &mut impl FnMut(&str) -> bool) -> bool {
        match value {
            Array(items) if !items.is_empty() => items.iter().any(|(key, item)| {
                let key = String::from_utf8_lossy(&key.clone().concat_bytes().unwrap_or_default()).into_owned();
                dotted(item, &format!("{before}{key}."), found)
            }),
            _ => found(before.strip_suffix('.').unwrap_or(before)),
        }
    }
    // Laravel makes a list of a body that is a single value, or fails with a TypeError.
    if !matches!(value, Array(_)) {
        return *value != Null && (!path.contains('*') && value.truthy() || path.contains('*') && has_path(&Array(vec![(Int(0), value.clone())]), path));
    }
    if !path.contains('*') {
        return entry(value, path).is_some();
    }
    let wanted: Vec<&str> = path.split('.').collect();
    matches!(value, Array(items) if !items.is_empty())
        && dotted(value, "", &mut |key| {
            let key: Vec<&str> = key.split('.').collect();
            key.len() >= wanted.len() && wanted.iter().zip(&key).all(|(wanted, key)| if *wanted == "*" { !key.is_empty() } else { wanted == key })
        })
}

// Laravel's data_get: a missing path is null, and * reads every item.
pub fn descend(value: &Value, path: &str) -> Value {
    found_at(value, path).unwrap_or(Null)
}

// The same, where a missing path is told from a null one.
pub fn found_at(value: &Value, path: &str) -> Option<Value> {
    let segments: Vec<&str> = path.split('.').collect();
    get_path(value, &segments)
}

pub fn get_path(value: &Value, segments: &[&str]) -> Option<Value> {
    let Some((segment, rest)) = segments.split_first() else { return Some(value.clone()) };
    if *segment == "*" {
        let Array(items) = value else { return None };
        let found: Vec<Value> = items.iter().map(|(_, item)| get_path(item, rest).unwrap_or(Null)).collect();
        let flat: Vec<Value> = if rest.contains(&"*") {
            found.into_iter().filter_map(|item| if let Array(items) = item { Some(items) } else { None }).flatten().map(|(_, item)| item).collect()
        } else {
            found
        };
        return Some(make_list(flat));
    }
    let found = match (*segment, value) {
        ("{first}", Array(items)) => items.first().map(|(_, item)| item),
        ("{last}", Array(items)) => items.last().map(|(_, item)| item),
        _ => value.plain_entry(&key_of(segment)),
    };
    found.and_then(|item| get_path(item, rest))
}

// PHP's == for the values that JSON has.
pub fn loosely(actual: &Value, expected: &Value) -> bool {
    actual == expected
        || match (actual, expected) {
            // null is the empty text, and no other: "0" is false but not null.
            (Null, Text(text)) | (Text(text), Null) => text.is_empty(),
            (Null | Bool(_), _) | (_, Null | Bool(_)) => actual.truthy() == expected.truthy(),
            (Int(_), Int(_)) => false,
            (Int(_) | Float(_) | Text(_), Int(_) | Float(_) | Text(_)) => {
                // An integer stays one: above 2^53, two of them can be the same float.
                let read = |value: &Value| match value {
                    Int(number) => Some((Some(*number), *number as f64)),
                    Float(number) => Some((None, *number)),
                    Text(bytes) if value.numeric() => {
                        let text = std::str::from_utf8(bytes).ok()?.trim();
                        Some((text.parse().ok(), text.parse().ok()?))
                    }
                    _ => None,
                };
                // Integers that don't fit compare by their digits.
                let digits = |value: &Value| matches!(value, Text(bytes) if !bytes.iter().any(|b| matches!(b, b'.' | b'e' | b'E')));
                match (read(actual), read(expected)) {
                    (Some((Some(a), _)), Some((Some(b), _))) => a == b,
                    (Some((_, a)), Some((_, b))) if a == b && a.is_infinite() && matches!((actual, expected), (Text(_), Text(_))) => false,
                    (Some((_, a)), Some((_, b))) => a == b && !(digits(actual) && digits(expected)),
                    _ => false,
                }
            }
            _ => false,
        }
}

fn assert_object_json(actual: &Value, expected: Value, exact: bool) {
    Php::function("assertObjectJson", vec![("", Php::from(actual.clone())), ("", Php::from(expected)), ("", Php::from(exact))]).now();
}

pub fn contains(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Array(_), Array(items)) => items.iter().all(|(key, item)| actual.plain_entry(key).is_some_and(|found| contains(found, item))),
        _ => loosely(actual, expected),
    }
}

pub fn same_json(actual: &Value, expected: &Value) -> bool {
    // Laravel sorts the keys first, so a list may have been written in another order.
    let is_list = |value: &Value, size: usize| (0..size).all(|key| value.plain_entry(&Int(key as i64)).is_some());
    match (actual, expected) {
        (Array(a), Array(b)) => a.len() == b.len() && is_list(actual, a.len()) == is_list(expected, b.len()) && b.iter().all(|(key, item)| actual.plain_entry(key).is_some_and(|found| same_json(found, item))),
        // Laravel compares the JSON that PHP writes: 1000.0 is 1000, 1e17 is 1.0e+17 and -0.0 is -0.
        (Int(a), Float(b)) | (Float(b), Int(a)) => b.abs() < 1e17 && b.to_string() == a.to_string(),
        (Float(a), Float(b)) => a.to_bits() == b.to_bits(),
        _ => actual == expected,
    }
}

pub fn missing_key(actual: &Value, structure: &Value) -> Option<String> {
    let Array(keys) = structure else { return Some("a list of keys".into()) };
    // For an item that is null, Laravel looks in the whole that has it.
    let within = |item: &Value, structure: &Value| missing_key(if *item == Null { actual } else { item }, structure);
    for (key, item) in keys {
        match item {
            Array(_) if *key == text("*") => {
                let Array(items) = actual else { return Some("a list".into()) };
                if let Some(missing) = items.iter().find_map(|(_, entry)| within(entry, item)) {
                    return Some(missing);
                }
            }
            Array(_) => match actual.plain_entry(key) {
                None => return Some(shown(key)),
                Some(entry) => {
                    if let Some(missing) = within(entry, item) {
                        return Some(missing);
                    }
                }
            },
            name => {
                // The name "0" is the key 0.
                let key = if let Text(bytes) = name { std::str::from_utf8(bytes).map(key_of).unwrap_or_else(|_| name.clone()) } else { name.clone() };
                if actual.plain_entry(&key).is_none() {
                    return Some(shown(name));
                }
            }
        }
    }
    None
}

// Laravel's e().
pub fn escaped(value: Value) -> String {
    // An HtmlString, or another object that says itself what a page has.
    if holds_object(&value) {
        let text = Php::function("e", vec![("", Php::from(value))]).now();
        return String::from_utf8_lossy(&text.concat_bytes().expect("the text of a page")).into_owned();
    }
    let bytes = value.concat_bytes().expect("the text of a page");
    String::from_utf8_lossy(&bytes).replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#039;")
}

// json_decode($body, true). None when PHP would answer null for invalid JSON.
pub fn parse_json(body: &[u8]) -> Option<Value> {
    parse_json_with(body, 512, false)
}

// With json_decode()'s depth, and JSON_BIGINT_AS_STRING.
pub fn parse_json_with(body: &[u8], most: usize, big_as_text: bool) -> Option<Value> {
    let mut parser = Json { body, at: 0, most, big_as_text };
    let value = parser.value(0)?;
    parser.space();
    (parser.at == body.len()).then_some(value)
}

pub struct Json<'a> {
    pub body: &'a [u8],
    pub at: usize,
    pub most: usize,
    pub big_as_text: bool,
}

impl Json<'_> {
    pub fn space(&mut self) {
        while matches!(self.body.get(self.at), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.at += 1;
        }
    }

    pub fn take(&mut self, word: &[u8]) -> bool {
        let found = self.body[self.at..].starts_with(word);
        self.at += if found { word.len() } else { 0 };
        found
    }

    pub fn value(&mut self, depth: usize) -> Option<Value> {
        self.space();
        match self.body.get(self.at)? {
            b'{' | b'[' => self.items(depth),
            b'"' => self.string().map(Text),
            b't' => self.take(b"true").then_some(Bool(true)),
            b'f' => self.take(b"false").then_some(Bool(false)),
            b'n' => self.take(b"null").then_some(Null),
            _ => {
                let rest = &self.body[self.at..];
                let end = rest.iter().position(|b| !matches!(b, b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')).unwrap_or(rest.len());
                let number = std::str::from_utf8(&rest[..end]).ok()?;
                self.at += end;
                // JSON writes no leading zeros, and digits on both sides of the point.
                let digits = number.strip_prefix('-').unwrap_or(number);
                let whole = digits.bytes().take_while(u8::is_ascii_digit).count();
                let decimals = digits[whole..].strip_prefix('.');
                if whole == 0 || (whole > 1 && digits.starts_with('0')) || decimals.is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit())) {
                    return None;
                }
                // PHP reads an integer that doesn't fit as a float, unless it is told to keep its digits.
                match number.parse() {
                    Ok(number) => Some(Int(number)),
                    Err(_) if self.big_as_text && whole == digits.len() => Some(Text(number.as_bytes().to_vec())),
                    Err(_) => number.parse().ok().map(Float),
                }
            }
        }
    }

    pub fn items(&mut self, depth: usize) -> Option<Value> {
        // What is in an array is one deeper, also when nothing is.
        if depth + 1 >= self.most {
            return None;
        }
        let object = self.body[self.at] == b'{';
        let close: &[u8] = if object { b"}" } else { b"]" };
        self.at += 1;
        let mut items: Vec<(Value, Value)> = Vec::new();
        self.space();
        if self.take(close) {
            return Some(Array(items));
        }
        loop {
            self.space();
            let key = if object {
                let name = self.string()?;
                self.space();
                if !self.take(b":") {
                    return None;
                }
                std::str::from_utf8(&name).map(key_of).unwrap_or(Text(name))
            } else {
                Int(items.len() as i64)
            };
            let value = self.value(depth + 1)?;
            // A repeated key keeps its place and takes the last value.
            match items.iter_mut().find(|(found, _)| object && *found == key) {
                Some((_, slot)) => *slot = value,
                None => items.push((key, value)),
            }
            self.space();
            if self.take(close) {
                return Some(Array(items));
            }
            if !self.take(b",") {
                return None;
            }
        }
    }

    pub fn string(&mut self) -> Option<Vec<u8>> {
        if !self.take(b"\"") {
            return None;
        }
        let mut out = Vec::new();
        loop {
            let rest = &self.body[self.at..];
            let plain = rest.iter().position(|b| matches!(b, b'"' | b'\\'))?;
            // PHP answers null for a control character or bytes that aren't UTF-8.
            if rest[..plain].iter().any(|b| *b < 0x20) || std::str::from_utf8(&rest[..plain]).is_err() {
                return None;
            }
            out.extend_from_slice(&rest[..plain]);
            self.at += plain + 1;
            if rest[plain] == b'"' {
                return Some(out);
            }
            let escape = *self.body.get(self.at)?;
            self.at += 1;
            out.push(match escape {
                b'n' => b'\n',
                b't' => b'\t',
                b'r' => b'\r',
                b'b' => 8,
                b'f' => 12,
                b'u' => {
                    let mut code = self.hex()?;
                    if (0xd800..0xdc00).contains(&code) && self.take(b"\\u") {
                        code = 0x10000 + ((code - 0xd800) << 10) + self.hex()?.checked_sub(0xdc00)?;
                    }
                    let mut buffer = [0; 4];
                    out.extend_from_slice(char::from_u32(code)?.encode_utf8(&mut buffer).as_bytes());
                    continue;
                }
                b'"' | b'\\' | b'/' => escape,
                _ => return None,
            });
        }
    }

    pub fn hex(&mut self) -> Option<u32> {
        let digits = self.body.get(self.at..self.at + 4)?;
        self.at += 4;
        u32::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
    }
}
