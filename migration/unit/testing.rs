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
    pub fn step(&mut self, step: usize, name: &'static str, args: Vec<Value>) -> Result<Value> {
        #[cfg(rust_backend)]
        return rust_backend::step(step, args);
        #[cfg(not(rust_backend))]
        self.php(STEP + step, name, args)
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
    pub fn get(&mut self, uri: impl Into<Value>) -> TestRequest<'_> {
        TestRequest::new(self, "GET", uri.into())
    }
    pub fn post(&mut self, uri: impl Into<Value>) -> TestRequest<'_> {
        TestRequest::new(self, "POST", uri.into())
    }
    pub fn put(&mut self, uri: impl Into<Value>) -> TestRequest<'_> {
        TestRequest::new(self, "PUT", uri.into())
    }
    pub fn patch(&mut self, uri: impl Into<Value>) -> TestRequest<'_> {
        TestRequest::new(self, "PATCH", uri.into())
    }
    pub fn delete(&mut self, uri: impl Into<Value>) -> TestRequest<'_> {
        TestRequest::new(self, "DELETE", uri.into())
    }
}

pub struct TestRequest<'a> {
    pub app: &'a mut Application,
    pub method: &'static str,
    pub uri: Value,
    pub json: bool,
    pub body: Value,
    pub headers: Value,
    pub user: Value,
    pub guard: Value,
}

impl<'a> TestRequest<'a> {
    pub fn new(app: &'a mut Application, method: &'static str, uri: Value) -> Self {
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

impl<'a> std::future::IntoFuture for TestRequest<'a> {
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
        Array(items.into_iter().enumerate().map(|(index, item)| (Int(index as i64), text(item))).collect())
    }
}

impl Application {
    /// `app.json_api("tags").include_paths(["author"]).get("/api/v1/tags").now()`: a JSON:API
    /// request that expects this resource type, or any with null. The backend sends it: the
    /// application in PHP with laravel-json-api's test builder, the one in Rust by itself.
    pub fn json_api(&mut self, resource: impl Into<Value>) -> JsonApi<'_> {
        JsonApi { app: self, resource: resource.into(), steps: Vec::new(), user: Null, guard: Null }
    }
}

pub struct JsonApi<'a> {
    pub app: &'a mut Application,
    pub resource: Value,
    // What the request has: laravel-json-api's name of each part, and its arguments.
    pub steps: Vec<Value>,
    pub user: Value,
    pub guard: Value,
}

impl<'a> JsonApi<'a> {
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

    pub fn get(self, uri: impl Into<Value>) -> JsonApiRequest<'a> {
        JsonApiRequest { request: self, method: "GET", uri: uri.into() }
    }
    pub fn post(self, uri: impl Into<Value>) -> JsonApiRequest<'a> {
        JsonApiRequest { request: self, method: "POST", uri: uri.into() }
    }
    pub fn put(self, uri: impl Into<Value>) -> JsonApiRequest<'a> {
        JsonApiRequest { request: self, method: "PUT", uri: uri.into() }
    }
    pub fn patch(self, uri: impl Into<Value>) -> JsonApiRequest<'a> {
        JsonApiRequest { request: self, method: "PATCH", uri: uri.into() }
    }
    pub fn delete(self, uri: impl Into<Value>) -> JsonApiRequest<'a> {
        JsonApiRequest { request: self, method: "DELETE", uri: uri.into() }
    }
}

pub struct JsonApiRequest<'a> {
    pub request: JsonApi<'a>,
    pub method: &'static str,
    pub uri: Value,
}

impl JsonApiRequest<'_> {
    pub fn wait(self) -> Result<Value> {
        let JsonApi { app, resource, steps, user, guard } = self.request;
        let steps = Array(steps.into_iter().enumerate().map(|(index, step)| (Int(index as i64), step)).collect());
        app.step(6, "the JSON:API request", vec![resource, steps, text(self.method), self.uri, user, guard])
    }
}

impl std::future::IntoFuture for JsonApiRequest<'_> {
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
        let args = Array(args.into_iter().enumerate().map(|(index, arg)| (Int(index as i64), arg)).collect());
        let checked = Application::current().and_then(|mut app| app.step(7, "the JSON:API assertion", vec![self.clone(), text(method), args]));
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

// --- Models ----------------------------------------------------------------

/// `models! { App::Models::Issue; App::Models::User; }`
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! models {
    ($($($part:ident)::+ $(as $alias:ident)?;)*) => { $(models!(@ [$($alias)?] [stringify!($($part)::+)] $($part)::+);)* };
    (@ [] [$name:expr] $model:ident) => { models!(@struct $model $name); };
    (@ [] [$name:expr] $first:ident :: $($rest:ident)::+) => { models!(@ [] [$name] $($rest)::+); };
    (@ [$alias:ident] [$name:expr] $($part:ident)::+) => { models!(@struct $alias $name); };
    (@struct $model:ident $name:expr) => {
        struct $model;
        impl $model {
            fn factory() -> Factory { Factory { model: $name, calls: Vec::new() } }
        }
    };
}

/// The states of the factories that a file uses, with PHP's names in Rust's form:
/// `states! { with_company(company); }` lets it write `Tag::factory().with_company(&company)`.
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! states {
    ($($name:ident($($value:ident),* $(,)?);)*) => {
        trait States: Sized {
            $(fn $name(self $(, $value: impl Into<Value>)*) -> Self;)*
        }
        impl States for Factory {
            $(fn $name(self $(, $value: impl Into<Value>)*) -> Self {
                self.call(&camel(stringify!($name)), list![$($value.into()),*])
            })*
        }
    };
}

/// `with_company` is `withCompany` in PHP.
pub fn camel(name: &str) -> String {
    let mut words = name.split('_');
    let mut out = words.next().unwrap_or_default().to_owned();
    for word in words {
        let mut letters = word.chars();
        out.extend(letters.next().map(|letter| letter.to_ascii_uppercase()));
        out.push_str(letters.as_str());
    }
    out
}

/// A factory of the application: the backend that runs the test makes its models.
#[derive(Clone)]
pub struct Factory {
    pub model: &'static str,
    pub calls: Vec<Value>,
}

impl Factory {
    /// A state by its name in PHP, or any other method of the factory that returns it.
    pub fn call(mut self, name: &str, args: impl Into<Value>) -> Self {
        self.calls.push(list![name, args.into()]);
        self
    }

    pub fn count(self, count: impl Into<Value>) -> Self {
        self.call("count", list![count.into()])
    }

    pub fn state(self, attributes: impl Into<Value>) -> Self {
        self.call("state", list![attributes.into()])
    }

    pub fn for_(self, parent: impl Into<Value>) -> Self {
        self.call("for", list![parent.into()])
    }

    pub fn create(self) -> Create {
        Create { factory: self, method: "create", attributes: Vec::new() }
    }

    /// The model without saving it.
    pub fn make(self) -> Create {
        Create { factory: self, method: "make", attributes: Vec::new() }
    }
}

/// `create!(Issue::factory().closed() { title: "X" }).await?`
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! create {
    ($model:ident :: factory() $(.$state:ident($($value:expr),* $(,)?))* { $($column:ident : $given:expr),* $(,)? }) => {
        $model::factory()$(.$state($($value),*))*.create()$(.set(stringify!($column), $given))*
    };
}

pub struct Create {
    pub factory: Factory,
    pub method: &'static str,
    pub attributes: Vec<(Value, Value)>,
}

impl Create {
    pub fn set(mut self, column: &str, value: impl Into<Value>) -> Self {
        self.attributes.push((text(column.strip_prefix("r#").unwrap_or(column)), value.into()));
        self
    }

    pub fn wait(self) -> Result<Value> {
        let class: String = self.factory.model.split("::").map(str::trim).collect::<Vec<_>>().join("\\");
        let calls = Array(self.factory.calls.into_iter().enumerate().map(|(index, call)| (Int(index as i64), call)).collect());
        Application::current()?.step(1, "the factory", vec![class.into(), calls, self.method.into(), Array(self.attributes)])
    }
}

// Models: a value of the backend that made it.
impl Value {
    /// `tag.attr("name")?`: a column, an accessor or a relation.
    pub fn attr(&self, name: &str) -> Result<Value> {
        Application::current()?.step(8, "the attribute", vec![self.clone(), name.into()])
    }
    fn model_step(&self, method: &str) -> Result<Value> {
        Application::current()?.step(9, "the model", vec![self.clone(), method.into()])
    }
    /// What a URL has for the model.
    pub fn route_key(&self) -> Result<Value> {
        self.model_step("getRouteKey")
    }
    pub fn key(&self) -> Result<Value> {
        self.model_step("getKey")
    }
    /// The model as the database has it now, in another value.
    pub fn fresh(&self) -> Result<Value> {
        self.model_step("fresh")
    }
    pub fn refresh(&self) -> Result<Value> {
        self.model_step("refresh")
    }
    pub fn save(&self) -> Result<Value> {
        self.model_step("save")
    }
    pub fn delete(&self) -> Result<Value> {
        self.model_step("delete")
    }
}

// What a test keeps for its other functions: `$this->company` in PHP.
impl Application {
    pub fn attr(&self, name: &str) -> Result<Value> {
        Application::current()?.step(10, "the test's attribute", vec![name.into()])
    }
    pub fn set_attr(&self, name: &str, value: impl Into<Value>) -> Result<Value> {
        Application::current()?.step(11, "the test's attribute", vec![name.into(), value.into()])
    }
}

impl std::future::IntoFuture for Create {
    type Output = Result<Value>;
    type IntoFuture = std::future::Ready<Result<Value>>;

    fn into_future(self) -> Self::IntoFuture {
        std::future::ready(self.wait())
    }
}

// --- Database --------------------------------------------------------------

impl Application {
    pub fn assert_database_has(&mut self, table: impl Into<Value>, columns: impl Into<Value>) -> DatabaseAssertion<'_> {
        DatabaseAssertion { app: self, step: 2, table: table.into(), columns: Some(columns.into()), expected: Bool(true), connection: Null }
    }
    pub fn assert_database_missing(&mut self, table: impl Into<Value>, columns: impl Into<Value>) -> DatabaseAssertion<'_> {
        DatabaseAssertion { app: self, step: 2, table: table.into(), columns: Some(columns.into()), expected: Bool(false), connection: Null }
    }
    pub fn assert_database_count(&mut self, table: impl Into<Value>, count: impl Into<Value>) -> DatabaseAssertion<'_> {
        DatabaseAssertion { app: self, step: 3, table: table.into(), columns: None, expected: count.into(), connection: Null }
    }
    pub fn assert_database_empty(&mut self, table: impl Into<Value>) -> DatabaseAssertion<'_> {
        self.assert_database_count(table, 0)
    }
    pub fn assert_model_exists(&mut self, model: &Value) -> DatabaseAssertion<'_> {
        DatabaseAssertion { app: self, step: 4, table: model.clone(), columns: None, expected: Bool(true), connection: Null }
    }
    pub fn assert_model_missing(&mut self, model: &Value) -> DatabaseAssertion<'_> {
        DatabaseAssertion { app: self, step: 4, table: model.clone(), columns: None, expected: Bool(false), connection: Null }
    }
}

pub struct DatabaseAssertion<'a> {
    pub app: &'a mut Application,
    pub step: usize,
    pub table: Value,
    pub columns: Option<Value>,
    pub expected: Value,
    pub connection: Value,
}

impl DatabaseAssertion<'_> {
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

impl std::future::IntoFuture for DatabaseAssertion<'_> {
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
        Object(_) | Callback(_) | Stream(_) => out.push_str("a PHP object"),
    }
}

impl Response {
    pub fn excerpt(&self) -> String {
        let body = self.body.as_deref().map(String::from_utf8_lossy).unwrap_or_else(|| "a streamed body".into());
        format!("The response was {} with the body:\n{}", self.status, body.chars().take(2000).collect::<String>())
    }

    pub fn header(&self, name: &str) -> Option<String> {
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
        return rust_backend::php(code, args);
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
        assert!(entry(response.json(), &path).is_none(), "unexpected {path} in the JSON response\n\n{}", response.excerpt());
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
        assert!(contains(response.json(), &expected), "expected the JSON response to contain {}\n\n{}", shown(&expected), response.excerpt());
        self
    }

    #[track_caller]
    pub fn assert_exact_json(&self, expected: impl Into<Value>) -> &Self {
        let (response, expected) = (self.response(), expected.into());
        assert!(same_json(response.json(), &expected), "expected the JSON response to be exactly {}\n\n{}", shown(&expected), response.excerpt());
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
            assert!(errors.has_key(field.as_bytes()), "expected a validation error for {field}\n\n{}", response.excerpt());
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

// Laravel's data_get: a missing path is null, and * reads every item.
pub fn descend(value: &Value, path: &str) -> Value {
    let segments: Vec<&str> = path.split('.').collect();
    get_path(value, &segments)
}

pub fn get_path(value: &Value, segments: &[&str]) -> Value {
    let Some((segment, rest)) = segments.split_first() else { return value.clone() };
    if *segment == "*" {
        let Array(items) = value else { return Null };
        let found: Vec<Value> = items.iter().map(|(_, item)| get_path(item, rest)).collect();
        let flat: Vec<Value> = if rest.contains(&"*") {
            found.into_iter().filter_map(|item| if let Array(items) = item { Some(items) } else { None }).flatten().map(|(_, item)| item).collect()
        } else {
            found
        };
        return Array(flat.into_iter().enumerate().map(|(i, item)| (Int(i as i64), item)).collect());
    }
    let found = match (*segment, value) {
        ("{first}", Array(items)) => items.first().map(|(_, item)| item),
        ("{last}", Array(items)) => items.last().map(|(_, item)| item),
        _ => value.plain_entry(&key_of(segment)),
    };
    found.map_or(Null, |item| get_path(item, rest))
}

// PHP's == for the values that JSON has.
pub fn loosely(actual: &Value, expected: &Value) -> bool {
    actual == expected
        || match (actual, expected) {
            (Null | Bool(_), _) | (_, Null | Bool(_)) => actual.truthy() == expected.truthy(),
            (Int(_) | Float(_) | Text(_), Int(_) | Float(_) | Text(_)) => {
                let number = |value: &Value| value.numeric().then(|| value.clone().concat_bytes().ok().and_then(|b| String::from_utf8(b).ok()?.trim().parse::<f64>().ok()).or(value.number().ok())).flatten();
                matches!((number(actual), number(expected)), (Some(a), Some(b)) if a == b)
            }
            _ => false,
        }
}

pub fn contains(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Array(_), Array(items)) => items.iter().all(|(key, item)| actual.plain_entry(key).is_some_and(|found| contains(found, item))),
        _ => loosely(actual, expected),
    }
}

pub fn same_json(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Array(a), Array(b)) => a.len() == b.len() && actual.is_list() == expected.is_list() && b.iter().all(|(key, item)| actual.plain_entry(key).is_some_and(|found| same_json(found, item))),
        // PHP writes the float 1000.0 as the JSON number 1000.
        (Int(a), Float(b)) | (Float(b), Int(a)) => *a as f64 == *b,
        _ => actual == expected,
    }
}

pub fn missing_key(actual: &Value, structure: &Value) -> Option<String> {
    let Array(keys) = structure else { return Some("a list of keys".into()) };
    for (key, item) in keys {
        match item {
            Array(_) if *key == text("*") => {
                let Array(items) = actual else { return Some("a list".into()) };
                if let Some(missing) = items.iter().find_map(|(_, entry)| missing_key(entry, item)) {
                    return Some(missing);
                }
            }
            Array(_) => match actual.plain_entry(key) {
                None => return Some(shown(key)),
                Some(entry) => {
                    if let Some(missing) = missing_key(entry, item) {
                        return Some(missing);
                    }
                }
            },
            name => {
                if actual.plain_entry(name).is_none() {
                    return Some(shown(name));
                }
            }
        }
    }
    None
}

// Laravel's e().
pub fn escaped(value: Value) -> String {
    let bytes = value.concat_bytes().expect("the text of a page");
    String::from_utf8_lossy(&bytes).replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#039;")
}

// json_decode($body, true). None when PHP would answer null for invalid JSON.
pub fn parse_json(body: &[u8]) -> Option<Value> {
    let mut parser = Json { body, at: 0 };
    let value = parser.value(0)?;
    parser.space();
    (parser.at == body.len()).then_some(value)
}

pub struct Json<'a> {
    pub body: &'a [u8],
    pub at: usize,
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
        if depth > 512 {
            return None;
        }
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
                // PHP reads an integer that doesn't fit as a float.
                number.parse().map(Int).ok().or_else(|| number.parse().ok().map(Float))
            }
        }
    }

    pub fn items(&mut self, depth: usize) -> Option<Value> {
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
