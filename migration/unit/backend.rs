// The steps of a translated test, answered by the application in Rust (laravel-rust) instead of
// PHP. `cargo laravel-test suite rust` compiles it with `--cfg rust_backend`, after runtime.rs and
// testing.rs, into a crate that depends on the application. The test files stay the same: a
// request, a factory, a database assertion or a simple step of PHP runs here; any other step
// fails with "needs PHP" and the PHP it would run.
//
// Factories come from factories.rs, generated from the application's PHP factories and models.
// The project can write its PHP test helpers in Rust (`[rust] helpers`): a call to `makeInvoice(...)`
// in a step runs the Rust helper registered as "makeInvoice".
#[allow(dead_code)]
pub mod rust_backend {
    use super::*;
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};
    use std::future::Future;

    // --- Cases ----------------------------------------------------------------

    /// Run one case inside the application, as `#[laravel::test]` runs a test.
    pub fn run(name: &'static str, application: fn(&[(String, Value)]) -> laravel::Application, case: fn() -> Result<()>) {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("the test runtime couldn't be created");
        // config([...]) runs the case again in an application created with those values: the
        // application in Rust reads its configuration once. The case's rows roll back between runs.
        let mut overrides: Vec<(String, Value)> = Vec::new();
        let outcome = loop {
            let outcome = attempt(&runtime, name, application, case, &overrides);
            match outcome {
                Ok(Err(error)) if error.is::<Restart>() => {
                    let Ok(restart) = error.downcast::<Restart>() else { unreachable!() };
                    overrides = restart.0;
                }
                other => break other,
            }
        };
        match outcome {
            Ok(Ok(())) => {}
            Ok(Err(error)) if error.is::<Skipped>() => println!("{name}: {error}"),
            // The framework's panic hook may keep quiet on this thread, so the failure is said here.
            Ok(Err(error)) => {
                eprintln!("{name}: {error}{}", last_request());
                std::panic::resume_unwind(Box::new(error.to_string()))
            }
            Err(panic) => {
                let message = panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|text| text.to_string()));
                eprintln!("{name}: {}{}", message.as_deref().unwrap_or("panicked"), last_request());
                std::panic::resume_unwind(panic)
            }
        }
    }

    type Outcome = std::thread::Result<Result<()>>;

    fn last_request() -> String {
        STATE.with_borrow(|state| if state.last_request.is_empty() { String::new() } else { format!(" [last request: {}]", state.last_request) })
    }

    fn attempt(
        runtime: &tokio::runtime::Runtime,
        name: &'static str,
        application: fn(&[(String, Value)]) -> laravel::Application,
        case: fn() -> Result<()>,
        overrides: &[(String, Value)],
    ) -> Outcome {
        CONFIG_ERROR.with_borrow_mut(Option::take);
        let applied = overrides.to_vec();
        runtime.block_on(async {
            let app = application(overrides);
            if let Some(error) = CONFIG_ERROR.with_borrow_mut(Option::take) {
                return Ok(Err(error.into()));
            }
            let scoped = app.clone();
            app.scope(async move || {
                APP.with_borrow_mut(|current| *current = Some(scoped));
                // The case's steps are synchronous: each one waits for its future here.
                tokio::task::block_in_place(|| {
                    CASE.set(name);
                    ASSERTED.set(0);
                    RESPONSES.with_borrow_mut(HashMap::clear);
                    STATE.with_borrow_mut(|state| *state = State { config: applied, ..State::default() });
                    // A raised error (`.or_raise()`) unwinds; it becomes the case's error again.
                    let outcome = std::panic::catch_unwind(case).or_else(|payload| raised(payload).map(Err));
                    // The fakes go before the application's scope ends.
                    HTTP.with_borrow_mut(Option::take);
                    APP.with_borrow_mut(|current| *current = None);
                    outcome
                })
            })
            .await
        })
    }

    /// Http::fake(): the client fake of the case's application, made on the first call.
    fn http_fake(change: impl FnOnce(laravel::http::client::HttpFake) -> laravel::http::client::HttpFake) -> Result<()> {
        HTTP.with_borrow_mut(|current| {
            let fake = current.take().unwrap_or_else(laravel::http::client::fake);
            *current = Some(change(fake));
        });
        Ok(())
    }

    /// The requests the application sent while Http::fake() was on, each as an `HttpRequest`.
    fn http_sent() -> Result<Vec<Value>> {
        HTTP.with_borrow(|current| {
            let fake = current.as_ref().ok_or("Http::assert…() without Http::fake()")?;
            fake.sent()
                .iter()
                .map(|request| {
                    let mut headers = Vec::new();
                    for (name, value) in request.headers() {
                        headers.push((text(name.as_str()), text(value.to_str().unwrap_or_default())));
                    }
                    Ok(array![
                        "__http_request" => list![
                            request.method().as_str(),
                            request.url(),
                            Text(request.body().to_vec()),
                            Array(headers)
                        ]
                    ])
                })
                .collect()
        })
    }

    /// A value of Http::fake([...]) as laravel-rust's fake handler: Http::response(), a status, a
    /// body or an array that answers as JSON.
    fn http_handler(handler: &Value) -> Result<laravel::http::client::FakeHandler> {
        use laravel::http::client::response;
        let json = |value: &Value| -> Result<String> {
            let mut out = String::new();
            encode_json(value, &mut out)?;
            Ok(out)
        };
        let fake = match handler {
            Array(items) if items.first().is_some_and(|(key, _)| *key == text("__http_response")) => {
                let parts = array_items(items[0].1.clone());
                let (body, status, headers) = (&parts[0].1, &parts[1].1, &parts[2].1);
                let mut fake = response().status(int_of(status)? as u16);
                fake = match body {
                    Text(bytes) => fake.body(bytes.clone()),
                    Null => fake,
                    other => fake.header("content-type", "application/json").body(json(other)?),
                };
                for (name, value) in array_items(headers.clone()) {
                    fake = fake.header(&string(&name)?, &string(&value)?);
                }
                fake.into()
            }
            Int(status) => (*status as u16).into(),
            Text(bytes) => response().body(bytes.clone()).into(),
            Array(_) => response().header("content-type", "application/json").body(json(handler)?).into(),
            other => return Err(format!("needs PHP (Http::fake() with {})", shown(other)).into()),
        };
        Ok(fake)
    }

    /// The methods of a request that Http::assertSent(fn ($request) => ...) reads.
    fn http_request_method(request: &[Value], name: &str, args: &[Value]) -> Result<Value> {
        let [method, url, body, headers] = request else { return Err("a request".into()) };
        let header = |wanted: &str| {
            array_items(headers.clone()).into_iter().find(|(key, _)| string(key).is_ok_and(|key| key.eq_ignore_ascii_case(wanted))).map(|(_, value)| value)
        };
        Ok(match (name, args) {
            ("url", []) => url.clone(),
            ("method", []) => method.clone(),
            ("body", []) => body.clone(),
            ("data" | "json", []) => parse_json(&body.clone().concat_bytes()?).unwrap_or(list![]),
            ("header", [wanted]) => match header(&string(wanted)?) {
                Some(value) => list![value],
                None => list![],
            },
            ("hasHeader", [wanted]) => Bool(header(&string(wanted)?).is_some()),
            ("hasHeader", [wanted, value]) => Bool(header(&string(wanted)?).is_some_and(|found| found == *value)),
            _ => return Err(format!("->{name}() of a request").into()),
        })
    }

    /// Sets a PHP configuration key in the Rust configuration: the `configure` function of the
    /// project's [rust] helpers.
    pub type Configure = fn(&mut laravel::config::Config, &str, &Value) -> Result<()>;

    /// The `with_config` callback of a case's application: the values its config([...]) set.
    pub fn configure(config: &mut laravel::config::Config, overrides: &[(String, Value)], configure: Option<Configure>) {
        for (key, value) in overrides {
            let result = match configure {
                Some(configure) => configure(config, key, value),
                None => Err(format!("needs PHP (config('{key}') needs a `configure` function in the [rust] helpers)").into()),
            };
            if let Err(error) = result {
                CONFIG_ERROR.with_borrow_mut(|first| {
                    first.get_or_insert_with(|| error.to_string());
                });
                return;
            }
        }
    }

    /// Run the case again with these configuration values.
    #[derive(Debug)]
    struct Restart(Vec<(String, Value)>);

    impl std::fmt::Display for Restart {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("the case changes the configuration")
        }
    }

    impl std::error::Error for Restart {}

    /// Wait for a future of the application, inside its case.
    pub fn wait<F: Future>(future: F) -> F::Output {
        tokio::runtime::Handle::current().block_on(future)
    }

    pub fn app() -> Result<laravel::Application> {
        APP.with_borrow(Clone::clone).ok_or_else(|| "no Rust application is running".into())
    }

    thread_local! {
        static APP: RefCell<Option<laravel::Application>> = const { RefCell::new(None) };
        static STATE: RefCell<State> = RefCell::new(State::default());
        static CONFIG_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
        /// The HTTP client fake of Http::fake(), until the case ends.
        static HTTP: RefCell<Option<laravel::http::client::HttpFake>> = const { RefCell::new(None) };
    }

    /// What PHP's test case would hold: its models, `$this->...` and who it acts as.
    #[derive(Default)]
    pub struct State {
        pub models: Vec<Model>,
        pub this: Vec<(String, Value)>,
        pub actor: Option<(Value, Value)>,
        pub token: Option<(Value, String)>,
        pub responses: u64,
        pub unique: HashMap<String, HashSet<String>>,
        pub seed: u64,
        /// The config([...]) values the application was created with.
        pub config: Vec<(String, Value)>,
        /// The values config([...]) set so far in this run of the case.
        pub config_set: Vec<(String, Value)>,
        /// Whether a request reached the application, which reads its configuration then.
        pub requested: bool,
        /// The last request and its status, said with a failure: `GET /api/users -> 404`.
        pub last_request: String,
    }

    /// A row that a factory, a helper or `Model::create` made, as PHP's model holds it.
    #[derive(Clone, Debug)]
    pub struct Model {
        pub class: String,
        pub attributes: Vec<(String, Value)>,
    }

    // Models are PHP objects to the test: an id in their own range, apart from the responses'.
    const MODELS: u64 = 1 << 40;

    pub fn model(value: &Value) -> Option<Model> {
        let Object(id) = value else { return None };
        let index = id.checked_sub(MODELS)? as usize;
        STATE.with_borrow(|state| state.models.get(index).cloned())
    }

    pub fn remember(model: Model) -> Value {
        STATE.with_borrow_mut(|state| {
            state.models.push(model);
            Object(MODELS + state.models.len() as u64 - 1)
        })
    }

    fn replace(value: &Value, model: Model) {
        if let Object(id) = value {
            if let Some(index) = id.checked_sub(MODELS) {
                STATE.with_borrow_mut(|state| state.models[index as usize] = model);
            }
        }
    }

    /// An attribute of a model, as `$model->name` reads it.
    pub fn attribute(value: &Value, name: &str) -> Result<Value> {
        let model = model(value).ok_or_else(|| format!("->{name} of {} needs PHP", shown(value)))?;
        Ok(model.attributes.iter().find(|(key, _)| key == name).map_or(Null, |(_, value)| value.clone()))
    }

    /// The model's primary key.
    pub fn key(value: &Value) -> Result<Value> {
        let model = model(value).ok_or("expected a model")?;
        attribute(value, info(&model.class)?.key)
    }

    // --- Steps of testing.rs --------------------------------------------------

    pub fn step(step: usize, args: Vec<Value>) -> Result<Value> {
        match step {
            0 => request(args),
            1 => {
                let mut args = args.into_iter();
                let (Some(class), Some(count), Some(Array(attributes))) = (args.next(), args.next(), args.next()) else {
                    return Err("invalid factory step".into());
                };
                let class = string(&class)?;
                if count == Null {
                    return create(&class, &[], attributes);
                }
                let count = match count {
                    Int(count) => count,
                    other => return Err(format!("a count of {}", shown(&other)).into()),
                };
                let mut models = Vec::new();
                for i in 0..count {
                    models.push((Int(i), create(&class, &[], attributes.clone())?));
                }
                Ok(Array(models))
            }
            2 => {
                let [table, Array(columns), _] = <[Value; 3]>::try_from(args).map_err(|_| "invalid database step")? else {
                    return Err("expected the columns of the rows".into());
                };
                Ok(Bool(count_rows(&table_of(&table)?, &columns)? > 0))
            }
            3 => {
                let [table, _] = <[Value; 2]>::try_from(args).map_err(|_| "invalid database step")?;
                Ok(Int(count_rows(&table_of(&table)?, &[])?))
            }
            4 => {
                let [model, _] = <[Value; 2]>::try_from(args).map_err(|_| "invalid database step")?;
                let found = self::model(&model).ok_or("expected a model")?;
                let info = info(&found.class)?;
                Ok(Bool(count_rows(info.table, &[(text(info.key), key(&model)?)])? > 0))
            }
            _ => Err(format!("step {step} needs PHP").into()),
        }
    }

    fn table_of(table: &Value) -> Result<String> {
        let name = string(table)?;
        // A model class names its table.
        Ok(match info(&name) {
            Ok(info) => info.table.to_owned(),
            Err(_) => name,
        })
    }

    fn request(args: Vec<Value>) -> Result<Value> {
        use laravel::testing::MakesHttpRequests;
        let [method, uri, kind, body, headers, user, _guard] = <[Value; 7]>::try_from(args).map_err(|_| "invalid request step")?;
        let shown_request = format!("{} {}", string(&method)?, string(&uri)?);
        STATE.with_borrow_mut(|state| state.last_request = shown_request);
        // A restart unwinds to `run`, past the step's own handling of its errors.
        if let Err(restart) = configured() {
            raise(restart);
        }
        if user != Null {
            acting_as(user, list!["*"]);
        }
        let app = app()?;
        let method = laravel::http::Method::from_bytes(string(&method)?.as_bytes())?;
        let json = string(&kind)? == "json";
        let mut request = app.request(method.clone(), string(&uri)?);
        if json {
            request = request.header("accept", "application/json");
        }
        let has_body = matches!(&body, Array(items) if !items.is_empty()) || !matches!(body, Array(_));
        if method != laravel::http::Method::GET && (json || has_body) {
            let mut encoded = String::new();
            encode_json(&body, &mut encoded)?;
            if json {
                request = request.header("content-type", "application/json").body(encoded);
            } else {
                request = request.form(serde_form(&body)?);
            }
        }
        if let Array(headers) = &headers {
            for (name, value) in headers {
                request = request.header(&string(name)?, string(value)?);
            }
        }
        if let Some(token) = bearer()? {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let response = wait(std::future::IntoFuture::into_future(request));
        let mut headers = Vec::new();
        for (name, value) in response.headers() {
            headers.push((text(name.as_str()), Text(value.as_bytes().to_vec())));
        }
        let id = STATE.with_borrow_mut(|state| {
            state.responses += 1;
            state.responses
        });
        let parts = list![Int(i64::from(response.status().as_u16())), Array(headers), Text(response.text().into_bytes())];
        Response::remember(id, parts)?;
        Ok(Object(id))
    }

    // A form body as the pairs that `form` sends.
    fn serde_form(body: &Value) -> Result<Vec<(String, String)>> {
        let Array(items) = body else { return Err("a form body is an array".into()) };
        items.iter().map(|(key, value)| Ok((string(key)?, string(value)?))).collect()
    }

    // --- Authentication -------------------------------------------------------

    /// `Sanctum::actingAs($user, $abilities)` and `actingAs($user)`: the requests after it carry a
    /// Sanctum token of the user, as the application in Rust reads them from the database.
    pub fn acting_as(user: Value, abilities: Value) {
        STATE.with_borrow_mut(|state| {
            if state.actor.as_ref().is_some_and(|(actor, _)| actor == &user) {
                return;
            }
            state.actor = Some((user, abilities));
            state.token = None;
        });
    }

    fn bearer() -> Result<Option<String>> {
        let Some((user, abilities)) = STATE.with_borrow(|state| state.actor.clone()) else { return Ok(None) };
        if let Some((_, token)) = STATE.with_borrow(|state| state.token.clone()) {
            return Ok(Some(token));
        }
        let model = model(&user).ok_or("acting as a value that is not a model")?;
        let plain = random_text(40);
        let mut abilities_json = String::new();
        encode_json(&abilities, &mut abilities_json)?;
        let row = array![
            "tokenable_type" => model.class.as_str(),
            "tokenable_id" => key(&user)?,
            "name" => "test",
            "token" => Text(sha256_hex(plain.as_bytes()).into_bytes()),
            "abilities" => abilities_json.as_str()
        ];
        let token = create(crate::factories::TOKEN_MODEL, &[], array_items(row))?;
        let id = string(&key(&token)?)?;
        let bearer = format!("{id}|{plain}");
        STATE.with_borrow_mut(|state| state.token = Some((token, bearer.clone())));
        Ok(Some(bearer))
    }

    // --- Models and factories -------------------------------------------------

    /// What the application's PHP says of a model: factories.rs lists them.
    pub struct ModelInfo {
        pub class: &'static str,
        pub table: &'static str,
        pub key: &'static str,
        /// "int" (incrementing), "uuid", "ulid" or "string".
        pub key_type: &'static str,
        pub created_at: Option<&'static str>,
        pub updated_at: Option<&'static str>,
        /// `$attributes`, as JSON.
        pub defaults: &'static [(&'static str, &'static str)],
        /// The belongsToMany relations: name, pivot table, foreign pivot key, related pivot key,
        /// parent key, related key, created_at and updated_at columns, and whether the pivot
        /// keeps timestamps.
        pub relations: &'static [(&'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str, bool)],
        /// The hasMany and hasOne relations: name, related model, foreign key, local key.
        pub children: &'static [(&'static str, &'static str, &'static str, &'static str)],
        pub factory: Option<fn(&mut Faker) -> Result<Vec<(&'static str, Attr)>>>,
        pub states: &'static [(&'static str, fn(&mut Faker) -> Result<Vec<(&'static str, Attr)>>)],
    }

    /// A column of a factory's definition.
    pub enum Attr {
        Value(Value),
        /// `Customer::factory()`: the key of a new parent, unless the column is given.
        Parent(&'static str),
        /// PHP that has no Rust form yet: an error unless the column is given.
        Php(&'static str),
    }

    pub fn info(class: &str) -> Result<&'static ModelInfo> {
        let class = class.trim_start_matches('\\');
        let models = crate::factories::MODELS;
        if let Some(info) = models.iter().find(|info| info.class == class) {
            return Ok(info);
        }
        // A step names the class as its file imports it.
        let mut short = models.iter().filter(|info| !class.contains('\\') && super::rust_backend::short(info.class) == class);
        match (short.next(), short.next()) {
            (Some(info), None) => Ok(info),
            _ => Err(format!("no model {class} in factories.rs").into()),
        }
    }

    /// `Model::factory()->state()->create($attributes)` or, without a factory, `Model::create(...)`.
    pub fn create(class: &str, states: &[&str], attributes: Vec<(Value, Value)>) -> Result<Value> {
        let info = info(class)?;
        let mut row: Vec<(String, Value)> = Vec::new();
        let set = |row: &mut Vec<(String, Value)>, column: &str, value: Value| {
            match row.iter_mut().find(|(name, _)| name == column) {
                Some(entry) => entry.1 = value,
                None => row.push((column.to_owned(), value)),
            }
        };
        for (column, json) in info.defaults {
            set(&mut row, column, parse_json(json.as_bytes()).unwrap_or(Null));
        }
        let given: Vec<(String, Value)> = attributes
            .into_iter()
            .map(|(column, value)| Ok((string(&column)?, value)))
            .collect::<Result<_>>()?;
        let mut definition = Vec::new();
        let mut faker = Faker;
        if let Some(factory) = info.factory {
            definition.extend(factory(&mut faker)?);
        } else if !states.is_empty() {
            return Err(format!("{class} has no factory").into());
        }
        for state in states {
            let (_, state) = info.states.iter().find(|(name, _)| name == state).ok_or_else(|| format!("no state {state} in the factory of {class}"))?;
            definition.extend(state(&mut faker)?);
        }
        for (column, attr) in definition {
            if given.iter().any(|(name, _)| name == column) {
                continue;
            }
            let value = match attr {
                Attr::Value(value) => value,
                Attr::Parent(parent) => key(&create(parent, &[], Vec::new())?)?,
                Attr::Php(php) => return Err(format!("the factory of {class} sets {column} with PHP that has no Rust form: {php}").into()),
            };
            set(&mut row, column, value);
        }
        for (column, value) in given {
            let value = if model(&value).is_some() { key(&value)? } else { value };
            set(&mut row, &column, value);
        }
        if !row.iter().any(|(name, _)| name == info.key) {
            match info.key_type {
                "uuid" => set(&mut row, info.key, text(&uuid7())),
                "ulid" => set(&mut row, info.key, text(&laravel::str::ulid().to_string())),
                _ => {}
            }
        }
        let now = text(&now());
        for column in [info.created_at, info.updated_at].into_iter().flatten() {
            if !row.iter().any(|(name, _)| name == column) {
                set(&mut row, column, now.clone());
            }
        }
        let attributes = insert(info.table, &row)?;
        Ok(remember(Model { class: info.class.to_owned(), attributes }))
    }

    /// Insert a row, PostgreSQL turning each JSON value into its column's type, and read it back.
    pub fn insert(table: &str, row: &[(String, Value)]) -> Result<Vec<(String, Value)>> {
        let columns: Vec<String> = row.iter().map(|(column, _)| quote(column)).collect::<Result<_>>()?;
        let table = quote(table)?;
        let list = columns.join(", ");
        let mut json = String::new();
        encode_json(&Array(row.iter().map(|(column, value)| (text(column), json_value(value))).collect()), &mut json)?;
        let sql = format!(
            "INSERT INTO {table} AS t ({list}) SELECT {list} FROM json_populate_record(NULL::{table}, $1::json) RETURNING row_to_json(t)::text"
        );
        let rows = query_json(&sql, vec![json])?;
        let Some(Array(attributes)) = rows.into_iter().next() else { return Err(format!("the insert into {table} returned nothing").into()) };
        attributes.into_iter().map(|(column, value)| Ok((string(&column)?, value))).collect()
    }

    /// Update a model's row and its attributes, as `$model->update([...])` and `->forceFill()->save()`.
    pub fn update(value: &Value, changes: &[(Value, Value)]) -> Result<()> {
        let mut found = model(value).ok_or("expected a model")?;
        let info = info(&found.class)?;
        let mut row: Vec<(String, Value)> = changes.iter().map(|(column, value)| Ok((string(column)?, value.clone()))).collect::<Result<_>>()?;
        if let Some(updated) = info.updated_at {
            if !row.iter().any(|(name, _)| name == updated) {
                row.push((updated.to_owned(), text(&now())));
            }
        }
        let table = quote(info.table)?;
        let assignments: Vec<String> = row.iter().map(|(column, _)| Ok(format!("{0} = r.{0}", quote(column)?))).collect::<Result<_>>()?;
        let mut json = String::new();
        encode_json(&Array(row.iter().map(|(column, value)| (text(column), json_value(value))).collect()), &mut json)?;
        let mut key_json = String::new();
        encode_json(&key(value)?, &mut key_json)?;
        let sql = format!(
            "UPDATE {table} AS t SET {} FROM json_populate_record(NULL::{table}, $1::json) AS r WHERE t.{key}::text = ($2::json #>> '{{}}') RETURNING row_to_json(t)::text",
            assignments.join(", "),
            key = quote(info.key)?
        );
        let rows = query_json(&sql, vec![json, key_json])?;
        if let Some(Array(attributes)) = rows.into_iter().next() {
            found.attributes = attributes.into_iter().map(|(column, value)| Ok((string(&column)?, value))).collect::<Result<_>>()?;
            replace(value, found);
        }
        Ok(())
    }

    /// `$model->refresh()`: its attributes as the database has them now.
    pub fn refresh(value: &Value) -> Result<Value> {
        let mut found = model(value).ok_or("expected a model")?;
        let info = info(&found.class)?;
        let mut key_json = String::new();
        encode_json(&key(value)?, &mut key_json)?;
        let sql = format!("SELECT row_to_json(t)::text FROM {} AS t WHERE t.{}::text = ($1::json #>> '{{}}')", quote(info.table)?, quote(info.key)?);
        let rows = query_json(&sql, vec![key_json])?;
        let Some(Array(attributes)) = rows.into_iter().next() else { return Ok(Null) };
        found.attributes = attributes.into_iter().map(|(column, value)| Ok((string(&column)?, value))).collect::<Result<_>>()?;
        replace(value, found);
        Ok(value.clone())
    }

    /// The rows of `table` with these column values, as `assertDatabaseHas` counts them.
    /// $model->relation()->attach/detach/sync/syncWithoutDetaching(...) on a belongsToMany pivot.
    pub fn pivot(parent: &Value, relation: &str, operation: &str, args: &[Value]) -> Result<Value> {
        let found = model(parent).ok_or("expected a model")?;
        let info = info(&found.class)?;
        let Some(&(_, table, foreign, related, parent_key, related_key, created, updated, timestamps)) =
            info.relations.iter().find(|entry| entry.0 == relation)
        else {
            return Err(format!("->{relation}() of {} is not a belongsToMany relation", found.class).into());
        };
        let owner = attribute(parent, parent_key)?;
        // The ids, each with its pivot attributes: 5, $model, [5, 6], [5 => ['role' => 'x']].
        let mut ids: Vec<(Value, Vec<(Value, Value)>)> = Vec::new();
        let extra = match args.get(1) {
            Some(Array(extra)) => extra.clone(),
            _ => Vec::new(),
        };
        let related_id = |value: &Value| -> Result<Value> { if model(value).is_some() { attribute(value, related_key) } else { Ok(value.clone()) } };
        match args.first() {
            None | Some(Null) => {}
            Some(Array(items)) => {
                for (key, item) in items {
                    match item {
                        Array(attributes) if model(item).is_none() => ids.push((key.clone(), attributes.clone())),
                        _ => ids.push((related_id(item)?, extra.clone())),
                    }
                }
            }
            Some(value) => ids.push((related_id(value)?, extra.clone())),
        }
        let pivot = quote(table)?;
        let (foreign_column, related_column) = (quote(foreign)?, quote(related)?);
        let delete = |only: Option<&[Value]>| -> Result<()> {
            let mut json = String::new();
            let ids = Array(only.unwrap_or_default().iter().map(|id| (Int(0), json_value(id))).collect());
            encode_json(&array![foreign => json_value(&owner), "ids" => ids], &mut json)?;
            let filter = match only {
                Some(_) => format!(" AND t.{related_column}::text IN (SELECT jsonb_array_elements_text(($1::jsonb)->'ids'))"),
                None => String::new(),
            };
            query_json(&format!("WITH gone AS (DELETE FROM {pivot} AS t USING json_populate_record(NULL::{pivot}, $1::json) AS w WHERE t.{foreign_column} = w.{foreign_column}{filter} RETURNING 1) SELECT to_json(count(*))::text FROM gone"), vec![json])?;
            Ok(())
        };
        let attach = |ids: &[(Value, Vec<(Value, Value)>)]| -> Result<()> {
            for (id, attributes) in ids {
                let mut row = vec![(foreign.to_owned(), owner.clone()), (related.to_owned(), id.clone())];
                for (column, value) in attributes {
                    row.push((string(column)?, value.clone()));
                }
                if timestamps {
                    for column in [created, updated] {
                        if !column.is_empty() && !row.iter().any(|(name, _)| name == column) {
                            row.push((column.to_owned(), text(&now())));
                        }
                    }
                }
                insert(table, &row)?;
            }
            Ok(())
        };
        let existing = || -> Result<Vec<Value>> {
            let mut json = String::new();
            encode_json(&array![foreign => json_value(&owner)], &mut json)?;
            query_json(&format!("SELECT to_json(t.{related_column})::text FROM {pivot} AS t, json_populate_record(NULL::{pivot}, $1::json) AS w WHERE t.{foreign_column} = w.{foreign_column}"), vec![json])
        };
        match operation {
            "attach" => attach(&ids)?,
            "detach" => {
                let only: Vec<Value> = ids.iter().map(|(id, _)| id.clone()).collect();
                delete(if args.is_empty() || args[0] == Null { None } else { Some(&only) })?;
            }
            "sync" | "syncWithoutDetaching" => {
                let had: Vec<String> = existing()?.iter().map(string).collect::<Result<_>>()?;
                let wanted: Vec<String> = ids.iter().map(|(id, _)| string(id)).collect::<Result<_>>()?;
                if operation == "sync" {
                    let gone: Vec<Value> = had.iter().filter(|id| !wanted.contains(id)).map(|id| text(id)).collect();
                    if !gone.is_empty() {
                        delete(Some(&gone))?;
                    }
                }
                let new: Vec<_> = ids.into_iter().filter(|(id, _)| !had.contains(&string(id).unwrap_or_default())).collect();
                attach(&new)?;
            }
            _ => return Err(format!("->{relation}()->{operation}()").into()),
        }
        Ok(Null)
    }

    pub fn count_rows(table: &str, columns: &[(Value, Value)]) -> Result<i64> {
        let table = quote(table)?;
        let mut conditions = Vec::new();
        for (column, value) in columns {
            let column = quote(&string(column)?)?;
            conditions.push(if *value == Null { format!("t.{column} IS NULL") } else { format!("t.{column} IS NOT DISTINCT FROM w.{column}") });
        }
        let mut json = String::new();
        encode_json(&Array(columns.iter().map(|(column, value)| (column.clone(), json_value(value))).collect()), &mut json)?;
        let filter = if conditions.is_empty() { String::new() } else { format!(" WHERE {}", conditions.join(" AND ")) };
        let sql = format!("SELECT to_json(count(*))::text FROM {table} AS t, json_populate_record(NULL::{table}, $1::json) AS w{filter}");
        match query_json(&sql, vec![json])?.into_iter().next() {
            Some(Int(count)) => Ok(count),
            other => Err(format!("expected a count, got {other:?}").into()),
        }
    }

    /// Run SQL whose rows are JSON text, binding each argument as text.
    pub fn query_json(sql: &str, binds: Vec<String>) -> Result<Vec<Value>> {
        let connection = laravel::db::default_connection().map_err(|error| error.to_string())?;
        let mut query = connection.query(laravel::db::AssertSqlSafe(sql.to_owned()));
        for bind in binds {
            query = query.bind(bind);
        }
        let rows = wait(query.select()).map_err(|error| error.to_string())?;
        let mut values = Vec::with_capacity(rows.len());
        for row in rows {
            let json: Option<String> = row.try_get(0).map_err(|error| error.to_string())?;
            values.push(json.and_then(|json| parse_json(json.as_bytes())).unwrap_or(Null));
        }
        Ok(values)
    }

    fn quote(name: &str) -> Result<String> {
        if name.is_empty() || !name.bytes().all(|b| b == b'_' || b == b'.' || b.is_ascii_alphanumeric()) {
            return Err(format!("unexpected column or table name {name:?}").into());
        }
        Ok(name.split('.').map(|part| format!("\"{part}\"")).collect::<Vec<_>>().join("."))
    }

    // A value for a JSON column is JSON itself; dates and other text go as they are.
    fn json_value(value: &Value) -> Value {
        match model(value) {
            Some(_) => key(value).unwrap_or(Null),
            None => value.clone(),
        }
    }

    // --- Values ----------------------------------------------------------------

    pub fn string(value: &Value) -> Result<String> {
        match value {
            Text(bytes) => Ok(String::from_utf8_lossy(bytes).into_owned()),
            Int(number) => Ok(number.to_string()),
            Float(number) => Ok(number.to_string()),
            Bool(true) => Ok("1".into()),
            Bool(false) | Null => Ok(String::new()),
            other => Err(format!("expected text, got {}", shown(other)).into()),
        }
    }

    pub fn int_of(value: &Value) -> Result<i64> {
        match value {
            Int(number) => Ok(*number),
            other => Err(format!("expected an integer, got {}", shown(other)).into()),
        }
    }

    pub fn ucfirst(value: &Value) -> Result<Value> {
        let value = string(value)?;
        let mut chars = value.chars();
        Ok(text(&chars.next().map(|first| first.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()))
    }

    pub fn array_items(value: Value) -> Vec<(Value, Value)> {
        match value {
            Array(items) => items,
            _ => Vec::new(),
        }
    }

    pub fn encode_json(value: &Value, out: &mut String) -> Result<()> {
        use std::fmt::Write as _;
        match value {
            Null => out.push_str("null"),
            Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Int(n) => write!(out, "{n}")?,
            Float(f) if f.is_finite() => write!(out, "{f}")?,
            Float(_) => out.push_str("null"),
            Text(bytes) => {
                out.push('"');
                for c in String::from_utf8_lossy(bytes).chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32)?,
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            Array(items) if value.is_list() => {
                out.push('[');
                for (i, (_, item)) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    encode_json(item, out)?;
                }
                out.push(']');
            }
            Array(items) => {
                out.push('{');
                for (i, (key, item)) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    encode_json(&text(&string(key)?), out)?;
                    out.push(':');
                    encode_json(item, out)?;
                }
                out.push('}');
            }
            object @ Object(_) if model(object).is_some() => encode_json(&key(object)?, out)?,
            other => return Err(format!("{} has no JSON form here", shown(other)).into()),
        }
        Ok(())
    }

    /// The application's time as PHP's `now()` writes it to a column, in UTC.
    pub fn now() -> String {
        format_time(laravel::now().timestamp())
    }

    pub fn format_time(time: laravel::time::Timestamp) -> String {
        time.strftime("%Y-%m-%d %H:%M:%S").to_string()
    }

    pub fn parse_time(value: &str) -> Result<laravel::time::Timestamp> {
        let value = value.trim().replacen(' ', "T", 1);
        if let Ok(time) = value.parse::<laravel::time::Timestamp>() {
            return Ok(time);
        }
        let value = if value.len() == 10 { format!("{value}T00:00:00") } else { value };
        Ok(format!("{value}Z").parse::<laravel::time::Timestamp>().map_err(|_| format!("{value:?} is not a date"))?)
    }

    pub fn uuid7() -> String {
        laravel::str::uuid7().to_string()
    }

    pub fn random_text(length: usize) -> String {
        const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        (0..length).map(|_| CHARS[(next_random() % CHARS.len() as u64) as usize] as char).collect()
    }

    fn next_random() -> u64 {
        STATE.with_borrow_mut(|state| {
            if state.seed == 0 {
                state.seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
            }
            // xorshift64*
            let mut x = state.seed;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            state.seed = x;
            x.wrapping_mul(0x2545_f491_4f6c_dd1d)
        })
    }

    pub fn sha256_hex(data: &[u8]) -> String {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
            0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
            0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
            0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
            0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
            0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
            0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
        ];
        let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
        let mut message = data.to_vec();
        message.push(0x80);
        while message.len() % 64 != 56 {
            message.push(0);
        }
        message.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
        for chunk in message.chunks(64) {
            let mut w = [0u32; 64];
            for i in 0..16 {
                w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
            }
            let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
            for i in 0..64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ (!e & g);
                let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let t2 = s0.wrapping_add(maj);
                hh = g;
                g = f;
                f = e;
                e = d.wrapping_add(t1);
                d = c;
                c = b;
                b = a;
                a = t1.wrapping_add(t2);
            }
            for (slot, value) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
                *slot = slot.wrapping_add(value);
            }
        }
        h.iter().map(|word| format!("{word:08x}")).collect()
    }

    // --- Faker -----------------------------------------------------------------

    /// The formatters of PHP's Faker that the generated factories call, with plausible values.
    pub struct Faker;

    const FIRST: &[&str] = &["Ana", "Luis", "Marta", "Jorge", "Lucía", "Pablo", "Sara", "Diego", "Elena", "Hugo", "Irene", "Mario"];
    const LAST: &[&str] = &["García", "López", "Martín", "Sánchez", "Pérez", "Gómez", "Ruiz", "Díaz", "Moreno", "Muñoz", "Romero", "Navarro"];
    const WORDS: &[&str] = &["alpha", "beta", "gamma", "delta", "ocean", "river", "stone", "light", "cloud", "field", "north", "amber"];
    const CITIES: &[&str] = &["Madrid", "Valencia", "Sevilla", "Bilbao", "Málaga", "Zaragoza", "Murcia", "Granada"];
    const COUNTRIES: &[&str] = &["España", "Portugal", "Francia", "Italia", "Alemania", "México", "Chile", "Perú"];

    impl Faker {
        fn pick(&self, items: &[&str]) -> String {
            items[(next_random() % items.len() as u64) as usize].to_owned()
        }

        fn number(&self, min: i64, max: i64) -> i64 {
            if max <= min {
                return min;
            }
            min + (next_random() % (max - min + 1) as u64) as i64
        }

        fn words(&self, count: usize) -> String {
            (0..count).map(|_| self.pick(WORDS)).collect::<Vec<_>>().join(" ")
        }

        fn sentence(&self) -> String {
            let mut sentence = self.words(self.number(4, 8) as usize);
            if let Some(first) = sentence.get(..1) {
                sentence = first.to_uppercase() + &sentence[1..];
            }
            sentence + "."
        }

        /// `fake()->$formatter(...$args)`, or `fake()->unique()->$formatter(...)` when `unique`.
        pub fn value(&mut self, formatter: &str, args: &[Value], unique: bool) -> Result<Value> {
            for attempt in 0..1000 {
                let value = self.format(formatter, args)?;
                if !unique {
                    return Ok(value);
                }
                let mut seen = string(&value).unwrap_or_default();
                if attempt >= 100 {
                    // Make it unique the way Faker would after many tries: a new suffix.
                    seen = format!("{}{}", next_random() % 1_000_000, seen);
                }
                let fresh = STATE.with_borrow_mut(|state| state.unique.entry(formatter.to_owned()).or_default().insert(seen.clone()));
                if fresh {
                    return Ok(if attempt >= 100 { text(&seen) } else { value });
                }
            }
            Err(format!("fake()->unique()->{formatter}() ran out of values").into())
        }

        fn format(&mut self, formatter: &str, args: &[Value]) -> Result<Value> {
            let int = |i: usize, default: i64| match args.get(i) {
                Some(Int(n)) => *n,
                _ => default,
            };
            let user = || format!("{}.{}{}", self.pick(FIRST), self.pick(LAST), next_random() % 1000).to_lowercase();
            Ok(text(&match formatter {
                "name" => format!("{} {}", self.pick(FIRST), self.pick(LAST)),
                "firstName" | "firstNameMale" | "firstNameFemale" => self.pick(FIRST),
                "lastName" => self.pick(LAST),
                "userName" => user(),
                "safeEmail" | "email" | "freeEmail" | "companyEmail" => format!("{}@example.{}", user(), if formatter == "companyEmail" { "com" } else { "org" }),
                "phoneNumber" | "e164PhoneNumber" | "phone" => format!("+346{:08}", next_random() % 100_000_000),
                "company" => format!("{} {}", self.pick(LAST), self.pick(&["S.L.", "S.A.", "y Asociados", "Group"])),
                "catchPhrase" | "bs" | "jobTitle" => self.words(3),
                "word" => self.pick(WORDS),
                "words" => self.words(int(0, 3) as usize),
                "sentence" | "realText" => self.sentence(),
                "paragraph" | "text" | "sentences" | "paragraphs" => (0..3).map(|_| self.sentence()).collect::<Vec<_>>().join(" "),
                "slug" => self.words(3).replace(' ', "-"),
                "address" | "streetAddress" => format!("Calle {} {}", self.pick(LAST), self.number(1, 200)),
                "city" => self.pick(CITIES),
                "state" | "region" => self.pick(CITIES),
                "country" => self.pick(COUNTRIES),
                "countryCode" => self.pick(&["ES", "PT", "FR", "IT", "DE", "MX"]),
                "postcode" | "postalCode" => format!("{:05}", next_random() % 100_000),
                "url" => format!("https://{}.example.com/{}", self.pick(WORDS), self.pick(WORDS)),
                "domainName" => format!("{}.example.com", self.pick(WORDS)),
                "uuid" => uuid7(),
                "ipv4" | "localIpv4" => format!("10.{}.{}.{}", next_random() % 255, next_random() % 255, next_random() % 255),
                "md5" => sha256_hex(&next_random().to_le_bytes())[..32].to_owned(),
                "sha1" => sha256_hex(&next_random().to_le_bytes())[..40].to_owned(),
                "sha256" => sha256_hex(&next_random().to_le_bytes()),
                "hexColor" | "hexcolor" | "safeHexColor" => format!("#{:06x}", next_random() % 0x100_0000),
                "colorName" | "safeColorName" => self.pick(&["red", "green", "blue", "yellow", "purple", "orange"]),
                "randomLetter" => self.pick(&["a", "b", "c", "d", "e", "f"]),
                "locale" | "languageCode" => self.pick(&["es", "en"]),
                "timezone" => "Europe/Madrid".to_owned(),
                "currencyCode" => "EUR".to_owned(),
                "iban" => format!("ES{:022}", next_random() % 10_000_000_000_000_000_000),
                "random" => random_text(int(0, 16) as usize),
                "dateTime" | "dateTimeThisYear" | "dateTimeThisMonth" | "dateTimeBetween" | "past" => {
                    format_time(laravel::now().timestamp().checked_sub(laravel::time::SignedDuration::from_secs((next_random() % (30 * 86_400)) as i64))?)
                }
                "date" => format_time(laravel::now().timestamp())[..10].to_owned(),
                "time" => format_time(laravel::now().timestamp())[11..].to_owned(),
                "randomNumber" | "randomDigit" | "randomDigitNotNull" | "numberBetween" | "randomFloat" | "boolean" | "randomElement" => {
                    return Ok(match formatter {
                        "randomNumber" => Int(self.number(0, 10i64.pow(int(0, 5).clamp(1, 9) as u32) - 1)),
                        "randomDigit" => Int(self.number(0, 9)),
                        "randomDigitNotNull" => Int(self.number(1, 9)),
                        "numberBetween" => Int(self.number(int(0, 0), int(1, 2_147_483_647))),
                        "randomFloat" => Float(self.number(int(1, 0), int(2, 1000)) as f64 + 0.5),
                        "boolean" => Bool(self.number(1, 100) <= int(0, 50)),
                        _ => match args.first() {
                            Some(Array(items)) if !items.is_empty() => items[(next_random() % items.len() as u64) as usize].1.clone(),
                            _ => return Err("randomElement needs an array".into()),
                        },
                    });
                }
                other => return Err(format!("fake()->{other}() has no Rust form in the factories").into()),
            }))
        }
    }

    // --- PHP steps -------------------------------------------------------------

    /// A helper of the project's tests, written in Rust.
    pub type Helper = fn(Vec<Value>) -> Result<Value>;

    /// A step of PHP: what this evaluator reads runs here, the rest needs PHP.
    pub fn php(code: &str, args: Vec<Value>) -> Result<Value> {
        // php!(app, "code", a, b = 1) passes "code\0a\0b": the names of its arguments.
        let mut parts = code.split('\0');
        let code = parts.next().unwrap_or_default();
        let given: Vec<&str> = parts.collect();
        let mut parser = Parser { tokens: tokens(code)?, at: 0 };
        let expression = parser.statement().map_err(|error| needs_php(code, &error))?;
        if parser.at != parser.tokens.len() {
            return Err(needs_php(code, "a statement this evaluator doesn't read").into());
        }
        // The values of the case's Rust variables, in the order the step names them.
        let mut names = Vec::new();
        if given.len() == args.len() && !given.is_empty() {
            names = given.iter().map(|name| name.to_string()).collect();
        } else {
            collect_variables(&expression, &mut names);
        }
        let locals: Vec<(String, Value)> = names.into_iter().zip(args).collect();
        let mut scope = Scope { locals };
        scope.eval(&expression).map_err(|error| -> Box<dyn std::error::Error> {
            if error.is::<Restart>() || error.to_string().contains("needs PHP") { error } else { needs_php(code, &error.to_string()).into() }
        })
    }

    fn needs_php(code: &str, why: &str) -> String {
        let code: String = code.chars().take(300).collect();
        format!("needs PHP ({why}): {code}")
    }

    #[derive(Clone, Debug, PartialEq)]
    enum Token {
        Variable(String),
        Name(String),
        Text(String),
        Int(i64),
        Float(f64),
        Symbol(&'static str),
    }

    fn tokens(code: &str) -> Result<Vec<Token>> {
        const SYMBOLS: &[&str] = &["?->", "...", "=>", "->", "::", "??", "===", "!==", "==", "!=", "<=", ">=", "&&", "||", "(", ")", "[", "]", ",", ".", "=", "+", "-", "*", "/", "!", "<", ">", "?", ":", "%", "|", "&"];
        let chars: Vec<char> = code.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c == '/' && chars.get(i + 1) == Some(&'*') {
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            if c == '$' || c.is_alphabetic() || c == '_' || c == '\\' {
                let start = i;
                i += 1;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || (chars[i] == '\\' && c != '$')) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                out.push(if let Some(name) = word.strip_prefix('$') { Token::Variable(name.to_owned()) } else { Token::Name(word.trim_start_matches('\\').to_owned()) });
                continue;
            }
            if c.is_ascii_digit() {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '_' || (chars[i] == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit))) {
                    i += 1;
                }
                let number: String = chars[start..i].iter().filter(|c| **c != '_').collect();
                out.push(if number.contains('.') { Token::Float(number.parse()?) } else { Token::Int(number.parse()?) });
                continue;
            }
            if c == '\'' || c == '"' {
                let mut value = String::new();
                i += 1;
                while i < chars.len() && chars[i] != c {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        let next = chars[i + 1];
                        match (c, next) {
                            ('\'', '\'' | '\\') => value.push(next),
                            ('"', 'n') => value.push('\n'),
                            ('"', 't') => value.push('\t'),
                            ('"', '"' | '\\' | '$') => value.push(next),
                            _ => {
                                value.push('\\');
                                value.push(next);
                            }
                        }
                        i += 2;
                        continue;
                    }
                    if c == '"' && chars[i] == '$' {
                        return Err("a string with variables".into());
                    }
                    value.push(chars[i]);
                    i += 1;
                }
                i += 1;
                out.push(Token::Text(value));
                continue;
            }
            let rest: String = chars[i..chars.len().min(i + 3)].iter().collect();
            let symbol = SYMBOLS.iter().find(|symbol| rest.starts_with(**symbol)).ok_or_else(|| format!("unexpected {c:?}"))?;
            out.push(Token::Symbol(symbol));
            i += symbol.chars().count();
        }
        Ok(out)
    }

    #[derive(Clone, Debug)]
    enum Expr {
        Literal(Value),
        Variable(String),
        Array(Vec<(Option<Expr>, Expr, bool)>),
        Property(Box<Expr>, String, bool),
        Method(Box<Expr>, String, Vec<Expr>, bool),
        Static(String, String, Vec<Expr>),
        Constant(String, String),
        Call(String, Vec<Expr>),
        Assign(Box<Expr>, Box<Expr>),
        Binary(&'static str, Box<Expr>, Box<Expr>),
        Not(Box<Expr>),
        Negate(Box<Expr>),
        /// An arrow function: its parameters and its body.
        Lambda(Vec<String>, Box<Expr>),
        /// A call of an expression: `(fn($v) => $v)($actual)`.
        Invoke(Box<Expr>, Vec<Expr>),
    }

    struct Parser {
        tokens: Vec<Token>,
        at: usize,
    }

    impl Parser {
        fn peek(&self) -> Option<&Token> {
            self.tokens.get(self.at)
        }

        fn eat(&mut self, symbol: &str) -> bool {
            if matches!(self.peek(), Some(Token::Symbol(s)) if *s == symbol) {
                self.at += 1;
                return true;
            }
            false
        }

        fn expect(&mut self, symbol: &str) -> std::result::Result<(), String> {
            if self.eat(symbol) { Ok(()) } else { Err(format!("expected {symbol}")) }
        }

        fn statement(&mut self) -> std::result::Result<Expr, String> {
            let target = self.expression(0)?;
            if self.eat("=") {
                let value = self.expression(0)?;
                return Ok(Expr::Assign(Box::new(target), Box::new(value)));
            }
            Ok(target)
        }

        fn expression(&mut self, level: u8) -> std::result::Result<Expr, String> {
            let mut left = self.unary()?;
            loop {
                let (symbol, power) = match self.peek() {
                    Some(Token::Symbol(s @ ("??"))) => (*s, 1),
                    Some(Token::Symbol(s @ ("||"))) => (*s, 2),
                    Some(Token::Symbol(s @ ("&&"))) => (*s, 3),
                    Some(Token::Symbol(s @ ("===" | "!==" | "==" | "!=" | "<" | ">" | "<=" | ">="))) => (*s, 4),
                    Some(Token::Symbol(s @ ("+" | "-" | "."))) => (*s, 5),
                    Some(Token::Symbol(s @ ("*" | "/" | "%"))) => (*s, 6),
                    _ => return Ok(left),
                };
                if power <= level {
                    return Ok(left);
                }
                self.at += 1;
                let right = self.expression(power)?;
                left = Expr::Binary(symbol, Box::new(left), Box::new(right));
            }
        }

        fn unary(&mut self) -> std::result::Result<Expr, String> {
            if self.eat("!") {
                return Ok(Expr::Not(Box::new(self.unary()?)));
            }
            if self.eat("-") {
                return Ok(Expr::Negate(Box::new(self.unary()?)));
            }
            let mut expression = self.primary()?;
            loop {
                let nullsafe = self.eat("?->");
                if nullsafe || self.eat("->") {
                    let Some(Token::Name(name)) = self.peek().cloned() else { return Err("a dynamic member".into()) };
                    self.at += 1;
                    if self.eat("(") {
                        let args = self.arguments()?;
                        expression = Expr::Method(Box::new(expression), name, args, nullsafe);
                    } else {
                        expression = Expr::Property(Box::new(expression), name, nullsafe);
                    }
                    continue;
                }
                if matches!(expression, Expr::Lambda(..)) && self.eat("(") {
                    expression = Expr::Invoke(Box::new(expression), self.arguments()?);
                    continue;
                }
                return Ok(expression);
            }
        }

        // fn(Type $a, $b): Type => body, after `fn`.
        fn lambda(&mut self) -> std::result::Result<Expr, String> {
            self.expect("(")?;
            let mut params = Vec::new();
            loop {
                match self.peek().cloned() {
                    Some(Token::Symbol(")")) => {
                        self.at += 1;
                        break;
                    }
                    Some(Token::Variable(name)) => params.push(name),
                    Some(Token::Name(_)) | Some(Token::Symbol("?" | "," | "|")) => {}
                    _ => return Err("an arrow function's parameters".into()),
                }
                self.at += 1;
            }
            while !self.eat("=>") {
                match self.peek() {
                    Some(Token::Name(_)) | Some(Token::Symbol(":" | "?" | "|")) => self.at += 1,
                    _ => return Err("an arrow function without =>".into()),
                }
            }
            Ok(Expr::Lambda(params, Box::new(self.expression(0)?)))
        }

        fn arguments(&mut self) -> std::result::Result<Vec<Expr>, String> {
            let mut args = Vec::new();
            while !self.eat(")") {
                if let (Some(Token::Name(_)), Some(Token::Symbol(":"))) = (self.tokens.get(self.at), self.tokens.get(self.at + 1)) {
                    return Err("a named argument".into());
                }
                args.push(self.expression(0)?);
                if !self.eat(",") {
                    self.expect(")")?;
                    break;
                }
            }
            Ok(args)
        }

        fn primary(&mut self) -> std::result::Result<Expr, String> {
            let token = self.peek().cloned().ok_or("an incomplete expression")?;
            self.at += 1;
            Ok(match token {
                Token::Int(n) => Expr::Literal(Int(n)),
                Token::Float(f) => Expr::Literal(Float(f)),
                Token::Text(s) => Expr::Literal(text(&s)),
                Token::Variable(name) => Expr::Variable(name),
                Token::Symbol("(") => {
                    // A cast: (string) $value, (int) $value, ...
                    if let (Some(Token::Name(kind)), Some(Token::Symbol(")"))) = (self.tokens.get(self.at).cloned(), self.tokens.get(self.at + 1).cloned()) {
                        let kind = kind.to_ascii_lowercase();
                        if ["string", "int", "integer", "bool", "boolean", "float", "array"].contains(&kind.as_str()) {
                            self.at += 2;
                            return Ok(Expr::Call(format!("({kind})"), vec![self.unary()?]));
                        }
                    }
                    let inner = self.expression(0)?;
                    self.expect(")")?;
                    inner
                }
                Token::Symbol("[") => {
                    let mut items = Vec::new();
                    while !self.eat("]") {
                        let spread = self.eat("...");
                        let first = self.expression(0)?;
                        if !spread && self.eat("=>") {
                            items.push((Some(first), self.expression(0)?, false));
                        } else {
                            items.push((None, first, spread));
                        }
                        if !self.eat(",") {
                            self.expect("]")?;
                            break;
                        }
                    }
                    Expr::Array(items)
                }
                Token::Name(name) => match name.to_ascii_lowercase().as_str() {
                    "true" => Expr::Literal(Bool(true)),
                    "false" => Expr::Literal(Bool(false)),
                    "null" => Expr::Literal(Null),
                    "static" if matches!(self.peek(), Some(Token::Name(next)) if next == "fn") => {
                        self.at += 1;
                        self.lambda()?
                    }
                    "fn" => self.lambda()?,
                    "function" | "new" | "static" | "match" | "clone" => return Err(format!("{name}")),
                    _ if self.eat("::") => {
                        let member = match self.peek().cloned() {
                            Some(Token::Name(member)) => member,
                            Some(Token::Variable(_)) => return Err("a static property".into()),
                            _ => return Err("a dynamic static member".into()),
                        };
                        self.at += 1;
                        if self.eat("(") { Expr::Static(name, member, self.arguments()?) } else { Expr::Constant(name, member) }
                    }
                    _ if self.eat("(") => Expr::Call(name, self.arguments()?),
                    _ => match name.trim_start_matches('\\') {
                        // json_encode's flags change nothing this evaluator encodes, but PRETTY_PRINT.
                        "JSON_THROW_ON_ERROR" => Expr::Literal(Int(4_194_304)),
                        "JSON_UNESCAPED_SLASHES" => Expr::Literal(Int(64)),
                        "JSON_UNESCAPED_UNICODE" => Expr::Literal(Int(256)),
                        "JSON_PRESERVE_ZERO_FRACTION" => Expr::Literal(Int(1024)),
                        "PHP_EOL" => Expr::Literal(text("\n")),
                        "PHP_INT_MAX" => Expr::Literal(Int(i64::MAX)),
                        _ => return Err(format!("the constant {name}")),
                    },
                },
                Token::Symbol(symbol) => return Err(format!("{symbol}")),
            })
        }
    }

    fn collect_variables(expression: &Expr, names: &mut Vec<String>) {
        let mut add = |name: &String| {
            if name != "this" && !names.contains(name) {
                names.push(name.clone());
            }
        };
        match expression {
            Expr::Variable(name) => add(name),
            Expr::Literal(_) | Expr::Constant(..) => {}
            Expr::Array(items) => {
                for (key, value, _) in items {
                    if let Some(key) = key {
                        collect_variables(key, names);
                    }
                    collect_variables(value, names);
                }
            }
            Expr::Property(object, _, _) => collect_variables(object, names),
            Expr::Method(object, _, args, _) => {
                collect_variables(object, names);
                args.iter().for_each(|arg| collect_variables(arg, names));
            }
            Expr::Static(_, _, args) | Expr::Call(_, args) => args.iter().for_each(|arg| collect_variables(arg, names)),
            Expr::Assign(a, b) | Expr::Binary(_, a, b) => {
                collect_variables(a, names);
                collect_variables(b, names);
            }
            Expr::Not(a) | Expr::Negate(a) => collect_variables(a, names),
            Expr::Lambda(params, body) => {
                let mut inner = Vec::new();
                collect_variables(body, &mut inner);
                for name in inner {
                    if !params.contains(&name) {
                        add(&name);
                    }
                }
            }
            Expr::Invoke(function, args) => {
                collect_variables(function, names);
                args.iter().for_each(|arg| collect_variables(arg, names));
            }
        }
    }

    struct Scope {
        locals: Vec<(String, Value)>,
    }

    /// Helpers of the project's tests end with the hash of their PHP: `makeInvoice_1a2b3c4d`.
    pub fn helper_name(name: &str) -> &str {
        match name.rsplit_once('_') {
            Some((base, hash)) if hash.len() == 8 && hash.bytes().all(|b| b.is_ascii_hexdigit()) => base,
            _ => name,
        }
    }

    pub fn short(class: &str) -> &str {
        class.rsplit('\\').next().unwrap_or(class)
    }

    impl Scope {
        fn eval(&mut self, expression: &Expr) -> Result<Value> {
            Ok(match expression {
                Expr::Literal(value) => value.clone(),
                Expr::Variable(name) if name == "this" => Object(u64::MAX),
                Expr::Variable(name) => {
                    self.locals.iter().find(|(local, _)| local == name).map(|(_, value)| value.clone()).ok_or_else(|| format!("${name} is not given to the step"))?
                }
                Expr::Array(items) => {
                    let mut array = Array(Vec::new());
                    for (key, value, spread) in items {
                        let value = self.eval(value)?;
                        match (key, spread) {
                            (Some(key), _) => array.put(self.eval(key)?, value)?,
                            (None, true) => {
                                for (key, item) in array_items(value) {
                                    if let Int(_) = key { array.push_item(item)? } else { array.put(key, item)? }
                                }
                            }
                            (None, false) => array.push_item(value)?,
                        }
                    }
                    array
                }
                Expr::Assign(target, value) => {
                    let value = self.eval(value)?;
                    match &**target {
                        Expr::Property(object, name, _) if matches!(&**object, Expr::Variable(this) if this == "this") || self.eval(object)? == Object(u64::MAX) => {
                            STATE.with_borrow_mut(|state| match state.this.iter_mut().find(|(key, _)| key == name) {
                                Some(entry) => entry.1 = value.clone(),
                                None => state.this.push((name.clone(), value.clone())),
                            });
                        }
                        _ => return Err("an assignment to something other than $this->property".into()),
                    }
                    value
                }
                Expr::Property(object, name, nullsafe) => {
                    // An enum case is its value already: Status::Done->value, Status::Done->name.
                    if let Expr::Constant(class, case) = &**object {
                        match name.as_str() {
                            "value" => return constant(class, case),
                            "name" => return Ok(text(case)),
                            _ => {}
                        }
                    }
                    if matches!(&**object, Expr::Variable(this) if this == "this") {
                        return STATE.with_borrow(|state| state.this.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone())).ok_or_else(|| format!("$this->{name} is not set").into());
                    }
                    let object = self.eval(object)?;
                    if object == Object(u64::MAX) {
                        return STATE.with_borrow(|state| state.this.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone())).ok_or_else(|| format!("$this->{name} is not set").into());
                    }
                    if object == Null && *nullsafe {
                        return Ok(Null);
                    }
                    if response_of(&object).is_some() {
                        if name == "headers" {
                            return Ok(object);
                        }
                        return Err(format!("->{name} of a response").into());
                    }
                    if let Text(time) = &object {
                        return time_property(&String::from_utf8_lossy(time), name);
                    }
                    attribute(&object, name)?
                }
                Expr::Method(object, name, args, nullsafe) => {
                    if let Expr::Method(parent, relation, inner, false) = &**object {
                        if inner.is_empty() && ["create", "make"].contains(&name.as_str()) {
                            let parent = self.eval(parent)?;
                            if let Some(found) = model(&parent) {
                                if let Some(&(_, related, foreign, local)) = info(&found.class)?.children.iter().find(|child| child.0 == relation) {
                                    let mut attributes = match args.first().map(|arg| self.eval(arg)).transpose()? {
                                        Some(Array(attributes)) => attributes,
                                        _ => Vec::new(),
                                    };
                                    attributes.push((text(foreign), attribute(&parent, local)?));
                                    return create(related, &[], attributes);
                                }
                            }
                        }
                        if inner.is_empty() && ["attach", "detach", "sync", "syncWithoutDetaching"].contains(&name.as_str()) {
                            let parent = self.eval(parent)?;
                            if model(&parent).is_some() {
                                let args: Vec<Value> = args.iter().map(|arg| self.eval(arg)).collect::<Result<_>>()?;
                                return pivot(&parent, relation, name, &args);
                            }
                        }
                    }
                    if let [Expr::Lambda(params, body)] = args.as_slice() {
                        let target = self.eval(object)?;
                        if let Array(items) = &target {
                            let items = items.clone();
                            let mut out = Vec::new();
                            for (key, item) in items {
                                let depth = self.locals.len();
                                let given = [item.clone(), key.clone()];
                                for (param, value) in params.iter().zip(given) {
                                    self.locals.insert(0, (param.clone(), value));
                                }
                                let result = self.eval(body);
                                self.locals.drain(..self.locals.len() - depth);
                                let result = result?;
                                match name.as_str() {
                                    "map" => out.push((key, result)),
                                    "filter" | "where" if result.truthy() => out.push((key, item)),
                                    "filter" | "where" => {}
                                    "reject" if !result.truthy() => out.push((key, item)),
                                    "reject" => {}
                                    _ => return Err(format!("->{name}(fn) of an array").into()),
                                }
                            }
                            return Ok(Array(out));
                        }
                        return Err(format!("->{name}(fn) of {}", shown(&target)).into());
                    }
                    let target = self.eval(object)?;
                    if target == Null && *nullsafe {
                        return Ok(Null);
                    }
                    let args: Vec<Value> = args.iter().map(|arg| self.eval(arg)).collect::<Result<_>>()?;
                    method(&target, object, name, args)?
                }
                Expr::Constant(class, name) => constant(class, name)?,
                Expr::Static(class, name, args) if short(class) == "Http" && matches!(args.as_slice(), [Expr::Lambda(..)]) => {
                    let [Expr::Lambda(params, body)] = args.as_slice() else { unreachable!() };
                    let mut matched = 0;
                    let mut recorded = Vec::new();
                    for request in http_sent()? {
                        let depth = self.locals.len();
                        if let Some(param) = params.first() {
                            self.locals.insert(0, (param.clone(), request.clone()));
                        }
                        let result = self.eval(body);
                        self.locals.drain(..self.locals.len() - depth);
                        if result?.truthy() {
                            matched += 1;
                            recorded.push((Int(recorded.len() as i64), request));
                        }
                    }
                    match name.as_str() {
                        "recorded" => Array(recorded),
                        "assertSent" if matched == 0 => return Err("Http::assertSent(): no request matched".into()),
                        "assertNotSent" if matched > 0 => return Err(format!("Http::assertNotSent(): {matched} requests matched").into()),
                        "assertSent" | "assertNotSent" => Null,
                        _ => return Err(format!("Http::{name}(fn)").into()),
                    }
                }
                Expr::Static(class, name, args) => {
                    let args: Vec<Value> = args.iter().map(|arg| self.eval(arg)).collect::<Result<_>>()?;
                    static_call(class, name, args)?
                }
                Expr::Call(name, args) => {
                    let args: Vec<Value> = args.iter().map(|arg| self.eval(arg)).collect::<Result<_>>()?;
                    function(name, args)?
                }
                Expr::Binary(op, left, right) => {
                    let left = self.eval(left)?;
                    if *op == "??" {
                        return if left == Null { self.eval(right) } else { Ok(left) };
                    }
                    let right = self.eval(right)?;
                    match *op {
                        "." => Text([left.concat_bytes()?, right.concat_bytes()?].concat()),
                        "===" => Bool(left == right),
                        "!==" => Bool(left != right),
                        "==" => Bool(left.loose_equals(&right).ok_or("a loose comparison")?),
                        "!=" => Bool(!left.loose_equals(&right).ok_or("a loose comparison")?),
                        "&&" => Bool(left.truthy() && right.truthy()),
                        "||" => Bool(left.truthy() || right.truthy()),
                        "+" => left.binary("plus", right)?,
                        "-" => left.binary("minus", right)?,
                        "*" => match (&left, &right) {
                            (Int(a), Int(b)) => Int(a.checked_mul(*b).ok_or("integer overflow")?),
                            _ => Float(left.number()? * right.number()?),
                        },
                        "/" => {
                            let (a, b) = (left.number()?, right.number()?);
                            if b == 0.0 {
                                return Err("division by zero".into());
                            }
                            if a % b == 0.0 && matches!((&left, &right), (Int(_), Int(_))) { Int((a / b) as i64) } else { Float(a / b) }
                        }
                        "%" => Int(int_of(&left)?.checked_rem(int_of(&right)?).ok_or("modulo by zero")?),
                        "<" | ">" | "<=" | ">=" => {
                            let ordering = match (&left, &right) {
                                (Text(a), Text(b)) => a.cmp(b),
                                _ => left.number()?.partial_cmp(&right.number()?).ok_or("a comparison with NAN")?,
                            };
                            Bool(match *op {
                                "<" => ordering.is_lt(),
                                ">" => ordering.is_gt(),
                                "<=" => ordering.is_le(),
                                _ => ordering.is_ge(),
                            })
                        }
                        other => return Err(format!("the operator {other}").into()),
                    }
                }
                Expr::Not(value) => Bool(!self.eval(value)?.truthy()),
                Expr::Lambda(..) => return Err("an arrow function as a value".into()),
                Expr::Invoke(function, args) => {
                    let Expr::Lambda(params, body) = &**function else { return Err("a call of a value".into()) };
                    let mut values = Vec::new();
                    for arg in args {
                        values.push(self.eval(arg)?);
                    }
                    let depth = self.locals.len();
                    for (param, value) in params.iter().zip(values) {
                        self.locals.insert(0, (param.clone(), value));
                    }
                    let result = self.eval(body);
                    self.locals.drain(..self.locals.len() - depth);
                    result?
                }
                Expr::Negate(value) => Int(0).binary("minus", self.eval(value)?)?,
            })
        }
    }

    fn response_of(value: &Value) -> Option<std::rc::Rc<Response>> {
        let Object(id) = value else { return None };
        RESPONSES.with_borrow(|all| all.get(id).cloned())
    }

    fn constant(class: &str, name: &str) -> Result<Value> {
        if name == "class" {
            return Ok(text(class));
        }
        crate::factories::ENUMS
            .iter()
            .find(|(enum_class, case, _)| (*enum_class == class || short(enum_class) == short(class)) && *case == name)
            .map(|(_, _, value)| parse_json(value.as_bytes()).unwrap_or(Null))
            .ok_or_else(|| format!("{class}::{name}").into())
    }

    fn helper(name: &str) -> Option<Helper> {
        let base = helper_name(name);
        crate::helpers::helpers().into_iter().find(|(helper, _)| *helper == base).map(|(_, function)| function)
    }

    fn function(name: &str, args: Vec<Value>) -> Result<Value> {
        if let Some(helper) = helper(name) {
            return helper(args);
        }
        Ok(match (name, args.as_slice()) {
            ("now", []) => text(&now()),
            ("config", [Array(values)]) => {
                let mut values: Vec<(String, Value)> = values.iter().map(|(key, value)| Ok((string(key)?, value.clone()))).collect::<Result<_>>()?;
                config(&mut values)?;
                Null
            }
            ("(string)", [value]) => text(&string(value)?),
            ("str_replace", [search, replace, subject]) => text(&string(subject)?.replace(&string(search)?, &string(replace)?)),
            ("(int)" | "(integer)", [value]) => match value {
                Float(number) => Int(*number as i64),
                Bool(flag) => Int(*flag as i64),
                Null => Int(0),
                Text(_) => Int(string(value)?.trim().parse::<f64>().map(|number| number as i64).unwrap_or(0)),
                other => Int(int_of(other)?),
            },
            ("(float)", [value]) => Float(string(value)?.trim().parse().unwrap_or(0.0)),
            ("(bool)" | "(boolean)", [value]) => Bool(value.truthy()),
            ("(array)", [value]) => match value {
                Array(_) => value.clone(),
                Null => list![],
                other => list![other.clone()],
            },
            ("urlencode" | "rawurlencode", [value]) => text(&url_encode(&string(value)?, name == "urlencode")),
            ("json_encode", [value, ..]) if args.get(1).is_none_or(|flags| int_of(flags).is_ok_and(|flags| flags & 128 == 0)) => {
                let mut out = String::new();
                encode_json(value, &mut out)?;
                text(&out)
            }
            ("json_decode", [value, ..]) => parse_json(&value.clone().concat_bytes()?).unwrap_or(Null),
            ("count", [Array(items)]) => Int(items.len() as i64),
            ("strtoupper", [value]) => text(&string(value)?.to_uppercase()),
            ("strtolower", [value]) => text(&string(value)?.to_lowercase()),
            ("ucfirst", [value]) => {
                let value = string(value)?;
                let mut chars = value.chars();
                text(&chars.next().map(|first| first.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default())
            }
            ("str_repeat", [value, Int(times)]) => text(&string(value)?.repeat((*times).max(0) as usize)),
            ("array_merge", _) => {
                let mut merged = Array(Vec::new());
                for array in args {
                    for (key, item) in array_items(array) {
                        if let Int(_) = key { merged.push_item(item)? } else { merged.put(key, item)? }
                    }
                }
                merged
            }
            ("collect", [value]) => value.clone(),
            ("collect", []) => Array(Vec::new()),
            ("array_values", [Array(items)]) => Array(items.iter().enumerate().map(|(i, (_, item))| (Int(i as i64), item.clone())).collect()),
            ("array_keys", [Array(items)]) => Array(items.iter().enumerate().map(|(i, (key, _))| (Int(i as i64), key.clone())).collect()),
            ("in_array", [needle, Array(items), ..]) => Bool(items.iter().any(|(_, item)| item == needle)),
            ("is_null", [value]) => Bool(*value == Null),
            ("trim", [value]) => text(string(value)?.trim()),
            _ => return Err(format!("{name}()").into()),
        })
    }

    /// `config([...])`: the application in Rust reads its configuration once, when it is created,
    /// so the values set before the case's first request are the ones it is created with. After a
    /// request, a value that changes needs PHP.
    fn config(values: &mut Vec<(String, Value)>) -> Result<()> {
        STATE.with_borrow_mut(|state| {
            for (key, value) in values.drain(..) {
                if state.requested {
                    let current = state.config_set.iter().chain(&state.config).find(|(other, _)| *other == key).map(|(_, set)| set);
                    if current != Some(&value) {
                        return Err(format!("needs PHP (config('{key}') changes after a request)").into());
                    }
                }
                state.config_set.retain(|(other, _)| *other != key);
                state.config_set.push((key, value));
            }
            Ok(())
        })
    }

    /// Before the case's first request: run the case again when config([...]) set values the
    /// application was not created with.
    fn configured() -> Result<()> {
        STATE.with_borrow_mut(|state| {
            if std::mem::replace(&mut state.requested, true) {
                return Ok(());
            }
            let mut wanted = state.config.clone();
            for (key, value) in &state.config_set {
                wanted.retain(|(other, _)| other != key);
                wanted.push((key.clone(), value.clone()));
            }
            if wanted.iter().all(|entry| state.config.contains(entry)) && wanted.len() == state.config.len() {
                Ok(())
            } else {
                Err(Box::new(Restart(wanted)) as Box<dyn std::error::Error>)
            }
        })
    }

    fn url_encode(value: &str, plus: bool) -> String {
        let mut out = String::new();
        for byte in value.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(byte as char),
                b'~' if !plus => out.push('~'),
                b' ' if plus => out.push('+'),
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
        out
    }

    fn static_call(class: &str, name: &str, args: Vec<Value>) -> Result<Value> {
        Ok(match (short(class), name, args.as_slice()) {
            // Memoized values live in PHP; the Rust application keeps none between steps.
            ("Once", "flush", []) => Null,
            ("Http", "fake", []) => {
                http_fake(|fake| fake)?;
                Null
            }
            ("Http", "fake", [Array(handlers)]) => {
                for (pattern, handler) in handlers {
                    let pattern = string(pattern)?;
                    let handler = http_handler(handler)?;
                    http_fake(|fake| fake.with(&pattern, handler))?;
                }
                Null
            }
            ("Http", "preventStrayRequests", []) => {
                http_fake(laravel::http::client::HttpFake::prevent_stray_requests)?;
                Null
            }
            // A fake response for Http::fake([...]): [body, status, headers].
            ("Http", "response", rest) if rest.len() <= 3 => array![
                "__http_response" => list![
                    rest.first().cloned().unwrap_or(Null),
                    rest.get(1).cloned().unwrap_or(Int(200)),
                    rest.get(2).cloned().unwrap_or(list![])
                ]
            ],
            // Http::recorded(): the requests, as the translated assertions count them.
            ("Http", "recorded", []) => Array(http_sent()?.into_iter().enumerate().map(|(index, request)| (Int(index as i64), request)).collect()),
            ("Http", "assertNothingSent", []) => {
                let sent = http_sent()?.len();
                if sent > 0 {
                    return Err(format!("Http::assertNothingSent(): {sent} requests were sent").into());
                }
                Null
            }
            ("Http", "assertSentCount", [count]) => {
                let sent = http_sent()?.len() as i64;
                if sent != int_of(count)? {
                    return Err(format!("Http::assertSentCount(): {sent} requests were sent").into());
                }
                Null
            }
            // The application in Rust sends its mail and notifications through laravel-rust's fakes,
            // whose assertions take the Rust type of the mailable or notification: a PHP class
            // can't name it until laravel-rust shows what its fakes recorded.
            ("Mail" | "Notification", _, _) => {
                return Err(format!("needs PHP ({}::{name}(): laravel-rust's fakes have no public view of what they recorded)", short(class)).into());
            }
            ("Sanctum", "actingAs", [user, rest @ ..]) => {
                acting_as(user.clone(), rest.first().cloned().unwrap_or(list![]));
                user.clone()
            }
            (_, "create", [Array(attributes)]) if info(class).is_ok() => create(class, &[], attributes.clone())?,
            ("Date" | "Carbon" | "CarbonImmutable", "parse", [value, ..]) => text(&format_time(parse_time(&string(value)?)?)),
            ("Date" | "Carbon" | "CarbonImmutable", "now", []) => text(&now()),
            ("Date" | "Carbon" | "CarbonImmutable" | "Sleep", "setTestNow", []) => {
                app()?.travel_back();
                Null
            }
            ("Date" | "Carbon" | "CarbonImmutable", "setTestNow", [value]) => {
                app()?.travel_to(parse_time(&string(value)?)?);
                Null
            }
            ("Str", "random", [Int(length)]) => text(&random_text(*length as usize)),
            ("Str", "uuid" | "orderedUuid" | "uuid7", []) => text(&uuid7()),
            ("Str", "lower", [value]) => text(&string(value)?.to_lowercase()),
            ("Str", "upper", [value]) => text(&string(value)?.to_uppercase()),
            _ => {
                if let Some(helper) = helper(&format!("{}::{name}", short(class))) {
                    return helper(args);
                }
                return Err(format!("{class}::{name}()").into());
            }
        })
    }

    // A date as the steps keep it: text in UTC, "Y-m-d H:i:s".
    fn time_method(time: &str, name: &str, args: &[Value]) -> Result<Value> {
        let amount = match args.first() {
            Some(Int(n)) => *n,
            None => 1,
            Some(other) => return Err(format!("->{name}({})", shown(other)).into()),
        };
        let seconds = match name.trim_start_matches("sub").trim_start_matches("add").trim_end_matches('s') {
            "Second" => 1,
            "Minute" => 60,
            "Hour" => 3600,
            "Day" => 86_400,
            "Week" => 7 * 86_400,
            _ => return Err(format!("->{name}() of a date").into()),
        };
        let sign = if name.starts_with("sub") { -1 } else if name.starts_with("add") { 1 } else { return Err(format!("->{name}() of a date").into()) };
        let moved = parse_time(time)?.checked_add(laravel::time::SignedDuration::from_secs(sign * amount * seconds))?;
        Ok(text(&format_time(moved)))
    }

    fn time_property(time: &str, name: &str) -> Result<Value> {
        let time = parse_time(time)?;
        Ok(match name {
            "timestamp" => Int(time.as_second()),
            _ => return Err(format!("->{name} of a date").into()),
        })
    }

    fn method(target: &Value, source: &Expr, name: &str, args: Vec<Value>) -> Result<Value> {
        // $this->...: the test case.
        if *target == Object(u64::MAX) {
            return Ok(match (name, args.as_slice()) {
                ("actingAs" | "be", [user, ..]) => {
                    acting_as(user.clone(), list!["*"]);
                    Object(u64::MAX)
                }
                ("travelTo", [time]) => {
                    app()?.travel_to(parse_time(&string(time)?)?);
                    Null
                }
                ("travelBack", []) => {
                    app()?.travel_back();
                    Null
                }
                // $this->getJson($uri), $this->postJson($uri, $data, $headers), $this->get($uri, $headers)...
                (
                    "get" | "post" | "put" | "patch" | "delete" | "getJson" | "postJson" | "putJson" | "patchJson" | "deleteJson",
                    [uri, rest @ ..],
                ) if rest.len() <= 2 => {
                    let json = name.ends_with("Json");
                    let method = name.trim_end_matches("Json").to_ascii_uppercase();
                    let (body, headers) = match (method.as_str(), rest) {
                        ("GET", [headers]) => (list![], headers.clone()),
                        (_, [body, headers]) => (body.clone(), headers.clone()),
                        (_, [body]) => (body.clone(), list![]),
                        _ => (list![], list![]),
                    };
                    request(vec![text(&method), uri.clone(), text(if json { "json" } else { "http" }), body, headers, Null, Null])?
                }
                _ => {
                    if let Some(helper) = helper(&format!("TestCase::{name}")) {
                        return helper(args);
                    }
                    return Err(format!("$this->{name}()").into());
                }
            });
        }
        if let Some(response) = response_of(target) {
            let is_headers = matches!(source, Expr::Property(_, property, _) if property == "headers");
            return Ok(match (name, args.as_slice()) {
                ("get", [header]) if is_headers => response.header(&string(header)?).map_or(Null, |value| text(&value)),
                ("has", [header]) if is_headers => Bool(response.header(&string(header)?).is_some()),
                ("json" | "collect", []) => response.body_json().cloned().unwrap_or(Null),
                ("json" | "collect", [path]) => descend(response.json(), &string(path)?),
                ("status" | "getStatusCode", []) => Int(response.status),
                ("getContent" | "content", []) => Text(response.body.clone().unwrap_or_default()),
                ("assertOk" | "assertSuccessful" | "assertCreated" | "assertNoContent" | "assertNotFound" | "assertForbidden" | "assertUnauthorized" | "assertStatus", _) => {
                    let expected = match (name, args.as_slice()) {
                        ("assertStatus", [status]) => int_of(status)?,
                        ("assertOk" | "assertSuccessful", _) => 200,
                        ("assertCreated", _) => 201,
                        ("assertNoContent", _) => 204,
                        ("assertNotFound", _) => 404,
                        ("assertForbidden", _) => 403,
                        ("assertUnauthorized", _) => 401,
                        _ => return Err(format!("->{name}() of a response").into()),
                    };
                    let ok = if name == "assertSuccessful" { (200..300).contains(&response.status) } else { response.status == expected };
                    if !ok {
                        return Err(format!("expected the status {expected}, got {}", response.status).into());
                    }
                    target.clone()
                }
                _ => return Err(format!("->{name}() of a response").into()),
            });
        }
        if let Text(time) = target {
            if name == "toDateTimeString" || name == "toIso8601String" || name == "copy" || name == "utc" || name == "toImmutable" {
                return Ok(target.clone());
            }
            if name == "format" {
                let format = string(args.first().ok_or("->format() needs a format")?)?;
                let format = format.replace('Y', "%Y").replace('m', "%m").replace('d', "%d").replace('H', "%H").replace('i', "%M").replace('s', "%S");
                return Ok(text(&parse_time(&String::from_utf8_lossy(time))?.strftime(&format).to_string()));
            }
            return time_method(&String::from_utf8_lossy(time), name, &args);
        }
        if let Array(items) = target {
            if let [(key, Array(parts))] = items.as_slice() {
                if *key == text("__http_request") {
                    let parts: Vec<Value> = parts.iter().map(|(_, part)| part.clone()).collect();
                    return http_request_method(&parts, name, &args);
                }
            }
        }
        if model(target).is_some() {
            return Ok(match (name, args.as_slice()) {
                ("update", [Array(changes)]) => {
                    update(target, changes)?;
                    Bool(true)
                }
                ("forceFill" | "fill", [Array(changes)]) => {
                    update(target, changes)?;
                    target.clone()
                }
                ("save", []) => Bool(true),
                ("refresh", []) => refresh(target)?,
                ("fresh", []) => {
                    let copy = remember(model(target).ok_or("expected a model")?);
                    refresh(&copy)?
                }
                ("getKey", []) => key(target)?,
                _ => {
                    let class = model(target).map(|found| found.class).unwrap_or_default();
                    if let Some(helper) = helper(&format!("{}->{name}", short(&class))) {
                        let mut all = vec![target.clone()];
                        all.extend(args);
                        return helper(all);
                    }
                    return Err(format!("->{name}() of {class}").into());
                }
            });
        }
        // Collections: PHP's arrays and Laravel's collection methods that tests chain.
        if let Array(items) = target {
            return Ok(match (name, args.as_slice()) {
                ("all" | "toArray", []) => target.clone(),
                ("values", []) => Array(items.iter().enumerate().map(|(i, (_, item))| (Int(i as i64), item.clone())).collect()),
                ("keys", []) => Array(items.iter().enumerate().map(|(i, (key, _))| (Int(i as i64), key.clone())).collect()),
                ("count", []) => Int(items.len() as i64),
                ("pluck", [path]) => {
                    let path = string(path)?;
                    Array(items.iter().enumerate().map(|(i, (_, item))| (Int(i as i64), descend(item, &path))).collect())
                }
                ("sort", []) => {
                    let mut sorted = items.clone();
                    sorted.sort_by(|(_, a), (_, b)| compare(a, b));
                    Array(sorted)
                }
                ("first", []) => items.first().map_or(Null, |(_, item)| item.clone()),
                ("last", []) => items.last().map_or(Null, |(_, item)| item.clone()),
                ("get", [key]) => target.plain_entry(key).cloned().unwrap_or(Null),
                _ => return Err(format!("->{name}() of an array").into()),
            });
        }
        Err(format!("->{name}() of {}", shown(target)).into())
    }

    fn compare(a: &Value, b: &Value) -> std::cmp::Ordering {
        match (a, b) {
            (Int(x), Int(y)) => x.cmp(y),
            (Text(x), Text(y)) => x.cmp(y),
            _ => a.number().ok().partial_cmp(&b.number().ok()).unwrap_or(std::cmp::Ordering::Equal),
        }
    }
}
