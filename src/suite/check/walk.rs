//! A case, step by step, without running it: each value is what is known of it before (a model, a date, a service),
//! and each form is looked for in what the evaluator answers.
use super::facts::{Facts, Served};
use super::files::{File, Test, chain};
use super::reads::*;
use super::tables::{Arm, Sort as Of, Tables};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// Whose work it is that a case has no step that needs PHP.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Whose {
    /// The application in Rust lacks it.
    Port,
    /// The same, and a helper of the project has to connect it.
    Helper,
    /// A class of the application that a helper of the project gives to the one in Rust: nothing in the test or in the
    /// evaluator changes for it.
    Class,
    /// A form that the evaluator lacks.
    Translator,
    /// It is about the source in PHP.
    Php,
    /// Only a run tells.
    Unknown,
}

/// How sure it is that a run reaches it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum When {
    /// In a listener of a model, in `setUp()` or in a double: the evaluator goes on without what stops there, and says
    /// so only when the case fails.
    Aside,
    /// In a branch, or in a function that something else calls.
    Perhaps,
    Sure,
}

pub type Reasons = BTreeMap<(Whose, String), When>;

/// What is known of a value.
#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    Unknown,
    Null,
    Bool,
    Int,
    Float,
    Text(Option<String>),
    /// A text, a number, a boolean or null.
    Plain,
    Date,
    /// The entries that are known, and what the rest is.
    Array(Rc<Vec<(String, Kind)>>, Box<Kind>),
    List(Box<Kind>),
    Model(String),
    Query(String),
    Factory(String, bool),
    Object(String),
    Enum(String),
    Case,
    Response,
    JsonApi,
    Faker,
    Disk,
    Config,
    /// `$this->travel(5)`, which waits for its unit.
    Travel,
    /// What a test puts in the place of a service.
    Double,
    Closure(usize),
    /// One of these functions.
    Choice(Vec<usize>),
    /// `new class { ... }`
    Written(usize),
    Expectation(Box<Kind>),
    /// Something that Laravel, PHP or a package gives, of a class that isn't told here, and never one of the
    /// application's.
    Foreign,
}
use Kind as K;

impl Kind {
    fn list(of: Kind) -> Kind {
        K::List(Box::new(of))
    }
    fn array(of: Kind) -> Kind {
        K::Array(Rc::default(), Box::new(of))
    }
    fn any() -> Kind {
        K::array(K::Unknown)
    }
    /// The letters of tables::Kinds, none when it may be any.
    fn letters(&self) -> &'static str {
        match self {
            K::Null => "n",
            K::Bool => "b",
            K::Int => "i",
            K::Float => "f",
            K::Text(_) | K::Date => "t",
            K::Enum(_) => "ti",
            K::Plain => "nbift",
            K::Array(..)
            | K::List(_)
            | K::Query(_)
            | K::Factory(..)
            | K::Disk
            | K::Faker
            | K::Config => "a",
            K::Closure(_) | K::Choice(_) => "c",
            K::Object(_) | K::Double | K::Written(_) | K::Case => "o",
            _ => "",
        }
    }
    fn item(&self) -> Kind {
        match self {
            K::Array(entries, rest) => entries
                .iter()
                .fold(None, |all: Option<Kind>, (_, one)| {
                    Some(all.map_or(one.clone(), |all| all.or(one)))
                })
                .map_or((**rest).clone(), |all| {
                    if **rest == K::Null { all } else { all.or(rest) }
                }),
            K::List(item) => (**item).clone(),
            K::Query(class) => K::model(class),
            _ => K::Unknown,
        }
    }
    fn model(class: &str) -> Kind {
        if class.is_empty() {
            K::Unknown
        } else {
            K::Model(class.to_owned())
        }
    }
    /// One of the two.
    fn or(&self, other: &Kind) -> Kind {
        match (self, other) {
            (one, other) if one == other => one.clone(),
            // Null has no methods: what is asked of it is asked of the other one.
            (K::Null, other) | (other, K::Null) => other.clone(),
            (K::Text(_), K::Text(_)) => K::Text(None),
            (K::Array(one, rest), K::Array(other, others))
                if one.len() == other.len()
                    && one.iter().zip(other.iter()).all(|(a, b)| a.0 == b.0) =>
            {
                K::Array(
                    Rc::new(
                        one.iter()
                            .zip(other.iter())
                            .map(|(a, b)| (a.0.clone(), a.1.or(&b.1)))
                            .collect(),
                    ),
                    Box::new(rest.or(others)),
                )
            }
            (K::Array(..), K::Array(..)) => K::array(self.item().or(&other.item())),
            (K::List(one), K::List(other)) => K::list(one.or(other)),
            (K::Closure(one), K::Closure(other)) => K::Choice(vec![*one, *other]),
            (K::Choice(all), K::Closure(one)) | (K::Closure(one), K::Choice(all)) => {
                K::Choice(all.iter().copied().chain([*one]).collect())
            }
            (one, other) if one.is_plain() && other.is_plain() => K::Plain,
            _ => K::Unknown,
        }
    }
    fn is_plain(&self) -> bool {
        matches!(
            self,
            K::Null | K::Bool | K::Int | K::Float | K::Text(_) | K::Plain
        )
    }
    fn of_value(value: &Value) -> Kind {
        match value {
            Value::Null => K::Null,
            Value::Bool(_) => K::Bool,
            Value::Int(_) => K::Int,
            Value::Float(_) => K::Float,
            Value::Text(text) => K::Text(Some(String::from_utf8_lossy(text).into_owned())),
            Value::Array(items) => {
                let key = |key: &Value| match key {
                    Value::Text(text) => String::from_utf8_lossy(text).into_owned(),
                    Value::Int(number) => number.to_string(),
                    _ => String::new(),
                };
                K::Array(
                    Rc::new(
                        items
                            .iter()
                            .map(|(name, item)| (key(name), K::of_value(item)))
                            .collect(),
                    ),
                    Box::new(K::Null),
                )
            }
            _ => K::Unknown,
        }
    }
    fn text(&self) -> Option<&str> {
        self.path().filter(|text| !text.contains(HOLE))
    }
    /// A text with a HOLE for each part that only a run knows.
    fn path(&self) -> Option<&str> {
        match self {
            K::Text(Some(text)) => Some(text),
            _ => None,
        }
    }
}

enum Answer {
    Yes,
    /// The same, and it depends on what the application in Rust does with it.
    Notes(String),
    Refuses(String),
    No,
}

type Locals = HashMap<String, Kind>;

/// What the walks of all the cases share.
pub struct Known<'a> {
    pub facts: &'a Facts,
    pub tables: &'a Tables,
    pub natives: &'a BTreeSet<String>,
    /// The functions of the files that the tests share.
    pub shared: &'a File,
    /// The methods that the application writes, by their names alone.
    pub methods: &'a HashSet<String>,
    /// The functions that the translation takes out of the tests.
    removed: &'a BTreeSet<String>,
    /// The checks that the translation writes itself.
    written: &'a BTreeSet<String>,
    /// What each seeder reaches, which is the same for every case that runs it.
    seeded: std::cell::RefCell<HashMap<String, Reasons>>,
    index: HashMap<(u8, &'a str), Vec<(&'a str, &'a Arm)>>,
}

impl<'a> Known<'a> {
    pub fn new(
        facts: &'a Facts,
        tables: &'a Tables,
        natives: &'a BTreeSet<String>,
        shared: &'a File,
        methods: &'a HashSet<String>,
        removed: &'a BTreeSet<String>,
        written: &'a BTreeSet<String>,
    ) -> Self {
        let mut index: HashMap<(u8, &'a str), Vec<(&'a str, &'a Arm)>> = HashMap::new();
        for (table, found) in &tables.all {
            for arm in &found.arms {
                match &arm.name {
                    Some(names) => names.iter().for_each(|name| {
                        index
                            .entry((found.sort as u8, name))
                            .or_default()
                            .push((table, arm))
                    }),
                    None => index
                        .entry((found.sort as u8, ""))
                        .or_default()
                        .push((table, arm)),
                }
            }
        }
        Self {
            facts,
            tables,
            natives,
            shared,
            methods,
            removed,
            written,
            seeded: Default::default(),
            index,
        }
    }
}

pub struct Walk<'a> {
    known: &'a Known<'a>,
    file: &'a File,
    pub reasons: Reasons,
    /// The helpers of the project that do a part of the case.
    pub asked: BTreeSet<String>,
    /// Whether what is walked runs.
    when: When,
    this: Locals,
    bound: HashMap<String, Kind>,
    locals: Locals,
    closures: Vec<(Rc<Closure>, Locals)>,
    /// What was walked already in this case, how sure it was that it ran, and what it gave.
    done: HashMap<String, Vec<(When, Kind)>>,
    /// The closures that run now, and with what.
    running: Vec<(usize, Vec<Kind>)>,
    /// The methods that the doubles of the case were told of.
    told: HashSet<String>,
    /// Whether one of its doubles answers a method that it wasn't told of.
    lenient: bool,
    depth: usize,
    /// How many functions it has entered.
    calls: usize,
    lineage: Vec<String>,
    /// The class of the case, where the file writes one.
    class: Option<Rc<language::Class>>,
    returned: Vec<Kind>,
    /// Whether what is walked is only for what it gives: a helper of the project does it.
    mute: bool,
    /// Whether the application has answered already.
    requested: bool,
    /// The class whose method is walked, for `self` and `static`.
    own: Vec<String>,
    /// How many listeners of the application it is in, one inside another.
    heard: usize,
}

const DEEPEST: usize = 40;
/// How many functions the walk of a case enters: two calls to itself in each would never end.
const MOST: usize = 20_000;
/// How many turns of a loop are walked one by one.
const TURNS: usize = 12;

/// How many columns the name of Laravel's dynamic where has: 2 in `whereCodeAndKind`, none in another method.
fn name_of_columns(name: &str) -> usize {
    let capital = |rest: &str| rest.starts_with(|first: char| first.is_ascii_uppercase());
    match name.strip_prefix("where").filter(|rest| capital(rest)) {
        Some(rest) => {
            1 + rest
                .match_indices("And")
                .filter(|(at, _)| *at > 0 && capital(&rest[at + 3..]))
                .count()
        }
        None => 0,
    }
}

/// Whether a class is of a package that isn't Laravel's, nor the one of the tenants, which the evaluator knows.
fn of_package(class: &str) -> bool {
    class
        .split_once('\\')
        .is_some_and(|(vendor, _)| !matches!(vendor, "Illuminate" | "Laravel" | "Stancl"))
}

/// What only PHP can say of PHP.
fn is_about_php(class: &str) -> bool {
    class.starts_with("PhpParser\\")
        || class.starts_with("Reflection")
        || class.starts_with("Pest\\")
        || class.starts_with("PHPUnit\\")
        || class.starts_with("PestRustUnit\\")
        || class.contains("\\Arch\\")
        || class.starts_with("Composer\\")
}

impl<'a> Walk<'a> {
    pub fn new(known: &'a Known<'a>, file: &'a File, lineage: Vec<String>) -> Self {
        Self {
            known,
            file,
            reasons: Reasons::new(),
            asked: BTreeSet::new(),
            when: When::Sure,
            this: Locals::new(),
            bound: HashMap::new(),
            locals: Locals::new(),
            closures: Vec::new(),
            done: HashMap::new(),
            running: Vec::new(),
            told: HashSet::new(),
            lenient: false,
            depth: 0,
            calls: 0,
            lineage,
            class: None,
            returned: Vec::new(),
            own: Vec::new(),
            heard: 0,
            mute: false,
            requested: false,
        }
    }

    fn facts(&self) -> &'a Facts {
        self.known.facts
    }

    fn why(&mut self, whose: Whose, what: impl Into<String>) {
        if self.mute {
            return;
        }
        let when = self.when;
        let known = self.reasons.entry((whose, what.into())).or_insert(when);
        *known = (*known).max(when);
    }

    /// What this gave when it was walked before, if that says all that walking it here would: what stopped in
    /// `setUp()` is only aside, and the same stops the case that asks for it itself.
    fn walked(&self, key: &str) -> Option<Kind> {
        let before = self.done.get(key)?;
        let found = before.iter().find(|(when, _)| *when >= self.when)?;
        Some(found.1.clone())
    }

    fn walks(&mut self, key: &str, kind: Kind) {
        let when = self.when;
        let before = self.done.entry(key.to_owned()).or_default();
        before.retain(|(other, _)| *other != when);
        before.push((when, kind));
    }

    /// Whether a helper of the project does this, and the case relies on it.
    fn asks(&mut self, name: &str) -> bool {
        let found = self.known.facts.helper(name);
        if found && !self.mute {
            self.asked.insert(name.to_owned());
        }
        found
    }

    fn at<T>(&mut self, when: When, walk: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.when;
        self.when = before.min(when);
        let given = walk(self);
        self.when = before;
        given
    }

    /// What a function gives, when a helper of the project does its work.
    fn given_in_php(&mut self, walk: impl FnOnce(&mut Self) -> Kind) -> Kind {
        let mute = std::mem::replace(&mut self.mute, true);
        let done = if mute {
            None
        } else {
            Some(std::mem::take(&mut self.done))
        };
        let kind = walk(self);
        self.mute = mute;
        if let Some(done) = done {
            self.done = done;
        }
        kind
    }

    fn maybe<T>(&mut self, walk: impl FnOnce(&mut Self) -> T) -> T {
        self.at(When::Perhaps, walk)
    }

    // --- A case ------------------------------------------------------------------------

    pub fn case(&mut self, test: &Test, set_up: bool) {
        for class in self.lineage.clone() {
            for (name, json) in self
                .facts()
                .test_properties
                .get(&class)
                .into_iter()
                .flatten()
            {
                let value = serde_json::from_str::<serde_json::Value>(json)
                    .map_or(K::Unknown, |value| of_json(&value));
                self.this.insert(name.clone(), value);
            }
        }
        if set_up {
            self.set_up();
        }
        for (name, value) in &self.file.variables {
            let kind = self.eval(value);
            self.locals.insert(name.clone(), kind);
        }
        let outside = self.locals.clone();
        for before in &test.before {
            self.locals.clone_from(&outside);
            self.body(before, Vec::new());
        }
        if let Some(error) = &test.unread {
            self.why(Whose::Translator, format!("PHP that isn't read: {error}"));
        }
        if let Some(chained) = &test.chain {
            self.chained(chained);
        }
        if let Some(body) = &test.body {
            self.locals.clone_from(&outside);
            let given = self.data(test, &body.params);
            self.body(body, given);
        }
        for after in &test.after {
            self.locals.clone_from(&outside);
            self.body(after, Vec::new());
        }
    }

    /// A case that is a method of a class.
    pub fn method_case(&mut self, class: &Rc<language::Class>, name: &str, set_up: bool) {
        self.class = Some(class.clone());
        if set_up {
            self.set_up();
        }
        for (property, _, value) in &class.properties {
            let kind = value.as_ref().map_or(K::Unknown, |value| self.eval(value));
            self.this.insert(
                property.clone(),
                if kind == K::Null { K::Unknown } else { kind },
            );
        }
        for name in ["setUp", name, "tearDown"] {
            if let Some((_, _, method)) = class.methods.iter().find(|(own, ..)| own == name) {
                self.locals.clear();
                self.own.push(class.name.clone());
                self.body(method, Vec::new());
                self.own.pop();
            } else if !matches!(name, "setUp" | "tearDown") {
                self.why(Whose::Unknown, "a case that isn't found in its file");
            }
        }
    }

    /// `arch()->expect(...)`, and `it('...')->expect(...)`.
    fn chained(&mut self, of: &Expr) {
        let calls = chain(of);
        if calls.first().is_some_and(|(name, _)| *name == "arch") {
            self.why(Whose::Php, "arch()");
            return;
        }
        for (name, args) in calls.iter().skip(1) {
            if !matches!(
                *name,
                "with"
                    | "group"
                    | "skip"
                    | "todo"
                    | "covers"
                    | "coversNothing"
                    | "coversClass"
                    | "repeat"
                    | "depends"
                    | "after"
                    | "beforeEach"
                    | "only"
                    | "skipOnCi"
            ) {
                args.iter().for_each(|arg| {
                    self.eval(arg);
                });
            }
        }
    }

    /// What the parameters of a case may be, from its data.
    fn data(&mut self, test: &Test, params: &[Param]) -> Vec<Kind> {
        let count = params.len();
        let mut found: Vec<Option<Kind>> = vec![None; count];
        let mut from = 0;
        for data in &test.data {
            let set = match data {
                Expr::Literal(Value::Text(name)) => {
                    let name = String::from_utf8_lossy(name).into_owned();
                    let named = self
                        .file
                        .datasets
                        .get(&name)
                        .or_else(|| self.known.shared.datasets.get(&name));
                    let Some(set) = named else { break };
                    set
                }
                set => set,
            };
            let mut width = 1;
            // One that a function gives doesn't say how many parameters it fills, so none is known from there on.
            let rows: Vec<&Expr> = match set {
                Expr::Array(items) if is_told(items) => {
                    items.iter().map(|(_, item, _)| item).collect()
                }
                _ => break,
            };
            let unclear = |row: &&Expr| matches!(row, Expr::Array(items) if !is_told(items));
            if count > from && rows.iter().any(unclear) {
                break;
            }
            for row in rows {
                let parts: Vec<&Expr> = match row {
                    Expr::Array(items) if count > from => {
                        items.iter().map(|(_, item, _)| item).collect()
                    }
                    one => vec![one],
                };
                width = width.max(parts.len());
                for (at, part) in parts.into_iter().enumerate() {
                    let Some(place) = found.get_mut(from + at) else {
                        continue;
                    };
                    let kind = match self.eval(part) {
                        // A closure of the data runs before the case, which gets what it gives.
                        // One is a value of the case where the case asks for a function.
                        K::Closure(id)
                            if !params.get(from + at).is_some_and(|param| {
                                matches!(short(&param.kind), "Closure")
                                    || matches!(
                                        param.written.as_str(),
                                        "callable" | "mixed" | "Closure"
                                    )
                            }) =>
                        {
                            self.invoke(&K::Closure(id), Vec::new())
                        }
                        kind => kind,
                    };
                    let kind = if let K::Text(_) = kind {
                        K::Text(None)
                    } else {
                        kind
                    };
                    *place = Some(
                        place
                            .take()
                            .map_or(kind.clone(), |known: Kind| known.or(&kind)),
                    );
                }
            }
            from += width;
        }
        found
            .into_iter()
            .map(|kind| kind.unwrap_or(K::Unknown))
            .collect()
    }

    fn set_up(&mut self) {
        let lineage = self.lineage.clone();
        for class in lineage.iter().rev() {
            for name in ["setUp".to_owned(), format!("setUp{}", short(class))] {
                if !self
                    .known
                    .facts
                    .test_methods
                    .contains_key(&(class.clone(), name.clone()))
                {
                    continue;
                }
                if self.facts().helper(&format!("{}::{name}", short(class))) {
                    self.given_in_php(|walk| {
                        walk.method_of_case(class, &name, Vec::new())
                            .unwrap_or(K::Unknown)
                    });
                    continue;
                }
                // Most cases ask nothing of what it leaves undone. A trait that the file names stops its cases.
                let own = name != "setUp"
                    && (self.file.imports.contains(class) || self.file.uses.contains(class));
                self.at(if own { When::Sure } else { When::Aside }, |walk| {
                    walk.method_of_case(class, &name, Vec::new())
                });
            }
        }
    }

    fn method_of_case(&mut self, class: &str, name: &str, mut given: Vec<Kind>) -> Option<Kind> {
        let source = self
            .facts()
            .test_methods
            .get(&(class.to_owned(), name.to_owned()))?;
        given.insert(0, K::Case);
        self.own.push(class.to_owned());
        let kind = self.source(&format!("{}->{name}()", short(class)), source, given);
        self.own.pop();
        Some(kind)
    }

    // --- Functions ---------------------------------------------------------------------

    /// A function in PHP that the facts have.
    fn source(&mut self, named: &str, source: &str, given: Vec<Kind>) -> Kind {
        let key = format!("{named} {given:?}");
        if let Some(kind) = self.walked(&key) {
            return kind;
        }
        self.walks(&key, K::Unknown);
        // Of the application, one that the evaluator has no form for: a cast, or a relation of another kind.
        if source.is_empty() {
            self.why(Whose::Helper, named);
            return K::Unknown;
        }
        let read = tokens(source)
            .map_err(|error| error.to_string())
            .and_then(|tokens| {
                let mut parser = Parser {
                    tokens,
                    at: 0,
                    depth: 0,
                    returns: String::new(),
                };
                parser
                    .statement()
                    .inspect_err(|error| super::files::unread(&parser, error))
            });
        let kind = match read {
            Ok(Expr::Lambda(params, body)) => {
                let function = Closure {
                    params,
                    body: *body,
                    captured: Vec::new(),
                    returns: String::new(),
                };
                let locals = std::mem::take(&mut self.locals);
                let kind = self.body(&function, given);
                self.locals = locals;
                kind
            }
            Ok(_) => K::Unknown,
            Err(error) => {
                self.why(Whose::Translator, format!("PHP that isn't read: {error}"));
                K::Unknown
            }
        };
        self.walks(&key, kind.clone());
        kind
    }

    /// Walks a function, with these arguments, over the variables that are in reach.
    fn body(&mut self, function: &Closure, given: Vec<Kind>) -> Kind {
        if self.depth >= DEEPEST {
            self.why(Whose::Unknown, "calls deeper than the check follows");
            return K::Unknown;
        }
        if self.calls >= MOST {
            self.why(Whose::Unknown, "more calls than the check follows");
            return K::Unknown;
        }
        self.calls += 1;
        self.depth += 1;
        let mut given = given.into_iter();
        for param in &function.params {
            let kind = if param.variadic {
                let rest: Vec<Kind> = given.by_ref().collect();
                K::array(rest.iter().fold(K::Null, |all, one| all.or(one)))
            } else {
                match given.next() {
                    Some(K::Unknown) | None => {
                        match (&param.default, self.typed(&param.kind, &param.written)) {
                            (Some(default), K::Unknown) => self.eval(default),
                            (_, kind) => kind,
                        }
                    }
                    Some(kind) => kind,
                }
            };
            self.locals.insert(param.name.clone(), kind);
        }
        let value = self.eval(&function.body);
        self.depth -= 1;
        value
    }

    /// What a type of PHP says.
    fn typed(&self, class: &str, written: &str) -> Kind {
        let class = class.trim_start_matches('\\');
        match written.trim_start_matches("null|") {
            "int" => K::Int,
            "string" => K::Text(None),
            "bool" => K::Bool,
            "float" => K::Float,
            "array" | "iterable" => K::any(),
            _ if class.contains('\\') || self.facts().models.contains_key(class) => {
                self.instance(class)
            }
            _ => K::Unknown,
        }
    }

    fn instance(&self, class: &str) -> Kind {
        let class = class.trim_start_matches('\\');
        let facts = self.facts();
        if facts.models.contains_key(class) {
            return K::Model(class.to_owned());
        }
        if facts.enums.contains_key(class) {
            return K::Enum(class.to_owned());
        }
        match short(class) {
            "Carbon" | "CarbonImmutable" | "CarbonInterface" | "DateTimeInterface"
            | "DateTimeImmutable" | "DateTime" => K::Date,
            "Collection" if class.starts_with("Illuminate\\") => K::list(K::Unknown),
            "TestResponse" => K::Response,
            "MockInterface" | "LegacyMockInterface" => K::Double,
            "TestCase" => K::Case,
            "Builder" if class.starts_with("Illuminate\\Database") => K::Query(String::new()),
            "Model" | "Closure" | "stdClass" => K::Unknown,
            "Factory" if class.starts_with("Illuminate\\Database") => {
                K::Factory(String::new(), false)
            }
            _ => K::Object(class.to_owned()),
        }
    }

    fn invoke(&mut self, function: &Kind, given: Vec<Kind>) -> Kind {
        if let K::Choice(all) = function {
            return self.maybe(|walk| {
                let kinds: Vec<Kind> = all
                    .iter()
                    .map(|id| walk.invoke(&K::Closure(*id), given.clone()))
                    .collect();
                kinds
                    .into_iter()
                    .reduce(|all, one| all.or(&one))
                    .unwrap_or(K::Unknown)
            });
        }
        let K::Closure(id) = function else {
            return K::Unknown;
        };
        let Some((closure, captured)) = self.closures.get(*id).cloned() else {
            return K::Unknown;
        };
        // One that calls itself asks nothing new.
        let run = (*id, given.clone());
        if self.running.contains(&run) {
            return K::Unknown;
        }
        self.running.push(run);
        let outside = std::mem::replace(&mut self.locals, captured);
        let kind = self.body(&closure, given);
        self.running.pop();
        // `use (&$found)`: what it sets stays.
        let inside = std::mem::replace(&mut self.locals, outside);
        if let Expr::Keeping(names, _) = &closure.body {
            for name in names {
                if let Some(kind) = inside.get(name) {
                    self.locals.insert(name.clone(), kind.clone());
                }
            }
        }
        kind
    }

    // --- Statements --------------------------------------------------------------------

    fn run(&mut self, statements: &[Stmt]) {
        for statement in statements {
            self.statement(statement);
        }
    }

    fn statement(&mut self, statement: &Stmt) {
        match statement {
            Stmt::Expr(expression) => {
                self.eval(expression);
            }
            Stmt::Return(value) => {
                let kind = value.as_ref().map_or(K::Null, |value| self.eval(value));
                if let Some(returned) = self.returned.last_mut() {
                    *returned = returned.or(&kind);
                }
            }
            Stmt::Foreach(items, key, target, body) => {
                let items = self.eval(items);
                if let K::Array(entries, rest) = &items
                    && **rest == K::Null
                    && (2..=TURNS).contains(&entries.len())
                    && entries.iter().any(|(_, item)| *item != entries[0].1)
                {
                    // Of a list that is written whole, each turn has its own names. One before may end it.
                    let code = format!("{body:?}");
                    let ends = ["Break(", "Return(", "Throw"]
                        .iter()
                        .any(|end| code.contains(end));
                    for (turn, (name, item)) in entries.iter().enumerate() {
                        if let Some(key) = key {
                            let known = match name.parse::<i64>() {
                                Ok(_) => K::Int,
                                Err(_) => K::Text(Some(name.clone())),
                            };
                            self.locals.insert(key.clone(), known);
                        }
                        self.assign(target, item.clone());
                        if ends && turn > 0 {
                            self.maybe(|walk| walk.run(body));
                        } else {
                            self.run(body);
                        }
                    }
                    return;
                }
                if let Some(key) = key {
                    self.locals.insert(key.clone(), K::Plain);
                }
                self.assign(target, items.item());
                // A list that is written has something.
                let some = matches!(&items, K::Array(entries, _) if !entries.is_empty());
                if some {
                    self.run(body)
                } else {
                    self.maybe(|walk| walk.run(body))
                }
            }
            Stmt::For(begins, first, conditions, step, body) => {
                first.iter().for_each(|part| {
                    self.eval(part);
                });
                // `do`: the body runs before any condition.
                if *begins {
                    self.run(body);
                }
                conditions.iter().for_each(|part| {
                    self.eval(part);
                });
                self.maybe(|walk| {
                    walk.run(body);
                    step.iter().for_each(|part| {
                        walk.eval(part);
                    });
                });
            }
            Stmt::If(branches, other) => {
                for (condition, body) in branches {
                    let always = matches!(condition, Expr::Literal(Value::Bool(true)));
                    self.eval(condition);
                    if always {
                        self.run(body)
                    } else {
                        self.maybe(|walk| walk.run(body))
                    }
                }
                self.maybe(|walk| walk.run(other));
            }
            Stmt::Break(_) | Stmt::Continue(_) => {}
            Stmt::Switch(subject, cases) => {
                self.eval(subject);
                self.maybe(|walk| {
                    for (value, body) in cases {
                        if let Some(value) = value {
                            walk.eval(value);
                        }
                        walk.run(body);
                    }
                });
            }
            Stmt::Try(body, catches, last) => {
                self.run(body);
                self.maybe(|walk| {
                    for (classes, variable, body) in catches {
                        if let Some(variable) = variable {
                            walk.locals.insert(
                                variable.clone(),
                                K::Object(classes.first().cloned().unwrap_or_default()),
                            );
                        }
                        walk.run(body);
                    }
                });
                self.run(last);
            }
            Stmt::Echo(parts) => parts.iter().for_each(|part| {
                self.eval(part);
            }),
            Stmt::Static(place, name, value) => {
                // What an earlier call left in it, or another function, isn't known.
                let kind = match self.eval(value) {
                    _ if *place == GLOBAL => K::Unknown,
                    K::Null => K::Unknown,
                    kind => kind,
                };
                self.locals.insert(name.clone(), kind);
            }
        }
    }

    fn assign(&mut self, target: &Expr, kind: Kind) {
        match target {
            Expr::Variable(name) => {
                self.locals.insert(name.clone(), kind);
            }
            Expr::Property(object, name, _) => match self.eval(object) {
                K::Case => {
                    self.this.insert(name.clone(), kind);
                }
                K::Object(class) => {
                    self.this.insert(format!("{class}->{name}"), kind);
                }
                K::Written(at) => {
                    let class = language::declared(at).name.clone();
                    self.this.insert(format!("{class}->{name}"), kind);
                }
                _ => {}
            },
            Expr::Array(items) => {
                for (at, (key, item, _)) in items.iter().enumerate() {
                    let key = match key {
                        Some(key) => self.eval(key).text().map(str::to_owned),
                        None => Some(at.to_string()),
                    };
                    let part = key.map_or(K::Unknown, |key| self.entry(&kind, &key));
                    self.assign(item, part);
                }
            }
            Expr::Index(array, key) => {
                let known = self.eval_set(array);
                let key = self.eval(key);
                let changed = match (known, key.text()) {
                    (K::Array(entries, rest), Some(key)) => {
                        let mut entries = (*entries).clone();
                        entries.retain(|(name, _)| name != key);
                        entries.push((key.to_owned(), kind));
                        K::Array(Rc::new(entries), rest)
                    }
                    (K::Array(..) | K::Null, None) => K::array(kind),
                    (K::Null, Some(key)) => {
                        K::Array(Rc::new(vec![(key.to_owned(), kind)]), Box::new(K::Null))
                    }
                    (known, _) => known,
                };
                self.assign(array, changed);
            }
            Expr::Append(array) => {
                let known = self.eval_set(array);
                let changed = match known {
                    K::Array(..) => K::array(known.item().or(&kind)),
                    K::Null => K::array(kind),
                    known => known,
                };
                self.assign(array, changed);
            }
            _ => {}
        }
    }

    /// The target of a change, which may not be set.
    fn eval_set(&mut self, of: &Expr) -> Kind {
        match of {
            Expr::Variable(name) => self.locals.get(name).cloned().unwrap_or(K::Null),
            other => self.eval(other),
        }
    }

    fn entry(&self, of: &Kind, key: &str) -> Kind {
        match of {
            K::Array(entries, rest) => entries
                .iter()
                .find(|(name, _)| name == key)
                .map_or_else(|| (**rest).clone(), |(_, kind)| kind.clone()),
            K::List(item) => (**item).clone(),
            K::Text(_) => K::Text(None),
            K::Model(class) => self.column(class, key),
            _ => K::Unknown,
        }
    }

    // --- Expressions -------------------------------------------------------------------

    fn eval_all(&mut self, args: &[Expr]) -> Vec<Kind> {
        let mut found = Vec::new();
        for arg in args {
            match arg {
                Expr::Named(_, value) => found.push(self.eval(value)),
                Expr::Call(name, inner) if name == "..." => {
                    if let Some(inner) = inner.first() {
                        match self.eval(inner) {
                            K::Array(entries, rest) if *rest == K::Null => {
                                found.extend(entries.iter().map(|(_, kind)| kind.clone()))
                            }
                            kind => found.push(kind.item()),
                        }
                    }
                }
                arg => found.push(self.eval(arg)),
            }
        }
        found
    }

    pub fn eval(&mut self, expression: &Expr) -> Kind {
        match expression {
            Expr::Literal(value) => K::of_value(value),
            Expr::Variable(name) if name == "this" => {
                self.locals.get("this").cloned().unwrap_or(K::Case)
            }
            Expr::Variable(name) => self.locals.get(name).cloned().unwrap_or(K::Unknown),
            Expr::Array(items) => {
                let mut entries: Vec<(String, Kind)> = Vec::new();
                let mut rest = K::Null;
                let mut next = 0;
                for (key, item, spread) in items {
                    let kind = self.eval(item);
                    match key {
                        _ if *spread => match kind {
                            K::Array(more, other) => {
                                for (key, kind) in more.iter() {
                                    entries.retain(|(name, _)| {
                                        name != key || key.parse::<i64>().is_ok()
                                    });
                                    entries.push((key.clone(), kind.clone()));
                                }
                                rest = rest.or(&other);
                            }
                            kind => rest = rest.or(&kind.item()),
                        },
                        Some(key) => match self.eval(key) {
                            K::Text(Some(key)) => {
                                entries.retain(|(name, _)| *name != key);
                                entries.push((key, kind));
                            }
                            _ => rest = rest.or(&kind),
                        },
                        None => {
                            entries.push((next.to_string(), kind));
                            next += 1;
                        }
                    }
                }
                K::Array(Rc::new(entries), Box::new(rest))
            }
            Expr::Property(object, name, _) => self.property(object, name),
            Expr::DynamicProperty(object, name, _) => {
                match self.eval(name).text().map(str::to_owned) {
                    Some(name) => self.property(object, &name),
                    None => {
                        self.eval(object);
                        K::Unknown
                    }
                }
            }
            Expr::Method(object, name, args, _) => self.method(object, name, args),
            Expr::Static(class, name, args) => self.statics(class, name, args),
            Expr::Constant(class, name) => self.constant(class, name),
            Expr::Call(name, args) => self.call(name, args),
            Expr::Assign(target, value) => {
                let kind = self.eval(value);
                self.assign(target, kind.clone());
                kind
            }
            Expr::Binary(op, left, right) => {
                let left = if *op == "??" {
                    self.maybe(|walk| walk.eval(left))
                } else {
                    self.eval(left)
                };
                let right = if matches!(*op, "??" | "&&" | "||") {
                    self.maybe(|walk| walk.eval(right))
                } else {
                    self.eval(right)
                };
                match *op {
                    "??" => left.or(&right),
                    "." => K::Text(Some(format!(
                        "{}{}",
                        left.path().unwrap_or(HOLE),
                        right.path().unwrap_or(HOLE)
                    ))),
                    "+" if matches!(left, K::Array(..)) => K::array(left.item().or(&right.item())),
                    "+" | "-" | "*" | "/" | "%" | "**" | "|" | "&" | "^" | "<<" | ">>" | "<=>" => {
                        if left == K::Int && right == K::Int && *op != "/" {
                            K::Int
                        } else {
                            K::Plain
                        }
                    }
                    _ => K::Bool,
                }
            }
            Expr::Not(value) => {
                self.eval(value);
                K::Bool
            }
            Expr::Negate(value) => self.eval(value),
            Expr::Lambda(params, body) => {
                let closure = Rc::new(Closure {
                    params: params.clone(),
                    body: (**body).clone(),
                    captured: Vec::new(),
                    returns: String::new(),
                });
                self.closures.push((closure, self.locals.clone()));
                K::Closure(self.closures.len() - 1)
            }
            Expr::Invoke(function, args) => {
                let function = self.eval(function);
                let given = self.eval_all(args);
                match &function {
                    K::Closure(_) | K::Choice(_) => self.invoke(&function, given),
                    K::Object(_) | K::Written(_) => self.called(&function, "__invoke", given, args),
                    _ => {
                        self.why(Whose::Unknown, "a call of a value");
                        K::Unknown
                    }
                }
            }
            Expr::Index(array, key) => {
                let array = self.eval(array);
                let key = self.eval(key);
                match key.text() {
                    Some(key) => self.entry(&array, key),
                    None => match &array {
                        K::Array(entries, _) if key == K::Int && entries.len() == 1 => {
                            entries[0].1.clone()
                        }
                        K::Unknown => K::Unknown,
                        other => other.item(),
                    },
                }
            }
            Expr::Named(_, value) => self.eval(value),
            Expr::New(class, args) => self.make(class, args),
            Expr::NewDynamic(class, args) => {
                let named = self.eval(class);
                match named.text().map(str::to_owned) {
                    Some(class) => self.make(&class, args),
                    None => {
                        self.eval_all(args);
                        self.why(Whose::Unknown, "new of a class that only a run says");
                        K::Unknown
                    }
                }
            }
            Expr::Match(subject, arms) => {
                self.eval(subject);
                self.maybe(|walk| {
                    let mut found: Option<Kind> = None;
                    for (conditions, value) in arms {
                        for condition in conditions.iter().flatten() {
                            walk.eval(condition);
                        }
                        let kind = walk.eval(value);
                        found = Some(found.map_or(kind.clone(), |all| all.or(&kind)));
                    }
                    found.unwrap_or(K::Unknown)
                })
            }
            Expr::Ternary(condition, then, other) => {
                let asked = self.eval(condition);
                self.maybe(|walk| {
                    let then = then.as_ref().map_or(asked, |then| walk.eval(then));
                    let other = walk.eval(other);
                    then.or(&other)
                })
            }
            Expr::Append(array) => self.eval_set(array).item(),
            Expr::Increment(target, _) => self.eval(target),
            Expr::Skipped => K::Null,
            // The body of a function, or what a compound assignment holds while it writes: each gives what it returns.
            Expr::Block(statements) => {
                self.returned.push(K::Null);
                self.run(statements);
                self.returned.pop().unwrap_or(K::Null)
            }
            Expr::Keeping(_, body) => self.eval(body),
            Expr::InstanceOf(value, class) => {
                self.eval(value);
                self.eval(class);
                K::Bool
            }
            Expr::Anonymous(at, args) => {
                self.eval_all(args);
                K::Written(*at)
            }
        }
    }

    // --- Properties --------------------------------------------------------------------

    fn property(&mut self, object: &Expr, name: &str) -> Kind {
        if let Expr::Constant(..) = object
            && matches!(name, "value" | "name")
        {
            self.eval(object);
            return K::Text(None);
        }
        let target = self.eval(object);
        self.property_of(&target, name)
    }

    fn property_of(&mut self, target: &Kind, name: &str) -> Kind {
        match target {
            K::Case if name == "app" => K::Object("Illuminate\\Foundation\\Application".into()),
            K::Case if name == "faker" => K::Faker,
            K::Case => self.this.get(name).cloned().unwrap_or(K::Unknown),
            K::Expectation(of) if matches!(name, "not" | "each") => {
                K::Expectation(if name == "each" {
                    Box::new(of.item())
                } else {
                    of.clone()
                })
            }
            K::Expectation(of) => {
                let kind = self.property_of(of, name);
                K::Expectation(Box::new(kind))
            }
            K::Model(class) => {
                let accessor = self
                    .facts()
                    .model_methods
                    .get(&(class.clone(), format!("get:{name}")));
                if let Some(source) = accessor {
                    return self.source(
                        &format!("{}->{name}", short(class)),
                        source,
                        vec![target.clone(), K::Null, K::any()],
                    );
                }
                if self
                    .facts()
                    .accessors
                    .contains(&(class.clone(), name.to_owned()))
                {
                    self.why(
                        Whose::Helper,
                        format!("->{name} of {}, an accessor", short(class)),
                    );
                    return K::Unknown;
                }
                self.column(class, name)
            }
            K::Enum(_) => K::Text(None),
            K::Date => K::Int,
            // `$users->map->name`
            K::List(item)
                if matches!(
                    name,
                    "map"
                        | "each"
                        | "filter"
                        | "first"
                        | "sum"
                        | "every"
                        | "sortBy"
                        | "flatMap"
                        | "contains"
                        | "keyBy"
                        | "groupBy"
                        | "reject"
                        | "max"
                        | "min"
                ) =>
            {
                K::list((**item).clone())
            }
            K::List(item) => {
                let kind = self.property_of(item, name);
                K::list(kind)
            }
            // `tenancy()->tenant`
            K::Foreign if name == "tenant" && self.facts().tenant.is_some() => {
                K::Model(self.facts().tenant.clone().unwrap_or_default())
            }
            K::Factory(..) if name == "faker" => K::Faker,
            K::Faker => self.called(&K::Faker, name, Vec::new(), &[]),
            K::Written(at) => self.held(&language::declared(*at), name),
            K::Object(class) => {
                if name == "faker" && self.makes_requests(class) {
                    return K::Faker;
                }
                if let Some(written) = self.written(class) {
                    return self.held(&written, name);
                }
                if self.facts().observers.contains_key(class) {
                    let given = &self.facts().observers[class].0;
                    return given
                        .iter()
                        .find(|(own, _)| own == name)
                        .map_or(K::Unknown, |(_, kind)| self.instance(kind));
                }
                if let Some(data) = self.facts().data.get(class) {
                    // Only one type says what it holds.
                    return match data.properties.get(name).map(|(types, _)| types.as_slice()) {
                        Some([kind]) => self.typed(kind, kind),
                        _ => K::Unknown,
                    };
                }
                if self.facts().is_app(class) || class.contains("Tests\\") {
                    K::Unknown
                } else {
                    K::Foreign
                }
            }
            _ => K::Unknown,
        }
    }

    /// A property of an object that the tests write the class of.
    fn held(&mut self, class: &language::Class, name: &str) -> Kind {
        if let Some(kind) = self.this.get(&format!("{}->{name}", class.name)) {
            return kind.clone();
        }
        let given = class
            .properties
            .iter()
            .find(|(own, ..)| own == name)
            .and_then(|(_, _, value)| value.clone());
        if let Some(value) = given {
            return match self.eval(&value) {
                K::Null => K::Unknown,
                kind if kind == K::any() => K::any(),
                K::Array(entries, _) if entries.is_empty() => K::any(),
                kind => kind,
            };
        }
        let made = class.methods.iter().find(|(own, ..)| own == "__construct");
        let param =
            made.and_then(|(_, _, made)| made.params.iter().find(|param| param.name == name));
        param.map_or(K::Unknown, |param| self.typed(&param.kind, &param.written))
    }

    fn column(&self, class: &str, name: &str) -> Kind {
        let facts = self.facts();
        let key = (class.to_owned(), name.to_owned());
        if let Some(related) = facts.related.get(&key) {
            return if facts.one.contains(&key) {
                K::model(related)
            } else {
                K::list(K::model(related))
            };
        }
        if let Some(cast) = facts.casts.get(&key) {
            let (kind, more) = cast.split_once(':').unwrap_or((cast, ""));
            return match kind.to_lowercase().as_str() {
                "date" | "datetime" | "immutable_date" | "immutable_datetime" | "timestamp"
                | "custom_datetime" => K::Date,
                "array" | "json" | "object" | "encrypted"
                    if kind != "encrypted" || more == "array" =>
                {
                    K::any()
                }
                "collection" => K::list(K::Unknown),
                "integer" | "int" => K::Int,
                "boolean" | "bool" => K::Bool,
                "float" | "double" | "real" => K::Float,
                "string" | "decimal" | "encrypted" | "hashed" => K::Text(None),
                _ if facts.enums.contains_key(kind) => K::Enum(kind.to_owned()),
                "enum" => K::Enum(more.to_owned()),
                _ if short(kind) == "AsArrayObject" => K::any(),
                _ if facts.data_classes.contains(kind) => K::Object(kind.to_owned()),
                _ if short(kind).contains("Collection") => K::list(K::Unknown),
                _ => K::Unknown,
            };
        }
        match name {
            "created_at" | "updated_at" | "deleted_at" => K::Date,
            "id" | "uuid" | "name" | "email" => K::Text(None),
            "pivot" => K::Unknown,
            _ if name.ends_with("_id") => K::Text(None),
            _ => K::Unknown,
        }
    }

    fn constant(&mut self, class: &str, name: &str) -> Kind {
        let class = self.this_class(class);
        let class = class.trim_start_matches('\\');
        if name == "class" {
            return K::Text(Some(class.to_owned()));
        }
        let facts = self.facts();
        if facts
            .enums
            .get(class)
            .is_some_and(|cases| cases.contains(name))
        {
            return K::Enum(class.to_owned());
        }
        if class.is_empty() && matches!(name, "__DIR__" | "__FILE__" | "__LINE__") {
            return K::Text(None);
        }
        if let Some(value) = language::constant(&if class.is_empty() {
            name.to_owned()
        } else {
            format!("{class}::{name}")
        }) {
            return K::of_value(&value);
        }
        if let Some(written) = self.written(class) {
            return written
                .constants
                .iter()
                .find(|(own, _)| own == name)
                .map(|(_, value)| value.clone())
                .map_or(K::Unknown, |value| self.eval(&value));
        }
        K::Unknown
    }

    fn this_class(&self, class: &str) -> String {
        match class {
            "self" | "static" => self.own.last().cloned().unwrap_or_else(|| class.to_owned()),
            class => class.to_owned(),
        }
    }

    // --- What the evaluator answers -------------------------------------------------------

    fn table(
        &self,
        sort: Of,
        name: &str,
        args: &[Kind],
        fits: &dyn Fn(&str, &Arm) -> bool,
    ) -> Answer {
        let mut refused = None;
        for key in [name, ""] {
            for (table, arm) in self
                .known
                .index
                .get(&(sort as u8, key))
                .into_iter()
                .flatten()
            {
                if !fits(table, arm) {
                    continue;
                }
                if key.is_empty() {
                    // Another function decides, of this class or of this value.
                    if (arm.class.is_some() || arm.on.is_some())
                        && arm.asks.iter().any(|asked| self.decides(asked, name, args))
                    {
                        return Answer::Yes;
                    }
                    continue;
                }
                // These have what the function changes, or its stream, apart from what else it is given.
                let of_the_rest = BESIDES_THE_FIRST.contains(table)
                    && takes(arm, args.get(1..).unwrap_or_default());
                if !of_the_rest && !takes(arm, args) {
                    continue;
                }
                match &arm.refuses {
                    None => return arm.notes.clone().map_or(Answer::Yes, Answer::Notes),
                    Some(why) if !arm.guarded || refused.is_none() => refused = Some(why.clone()),
                    Some(_) => {}
                }
            }
        }
        refused.map_or(Answer::No, Answer::Refuses)
    }

    fn decides(&self, table: &str, name: &str, args: &[Kind]) -> bool {
        self.known.tables.all.get(table).is_some_and(|table| {
            table.arms.iter().any(|arm| {
                arm.refuses.is_none()
                    && arm.name.as_ref().is_some_and(|names| names.contains(name))
                    && takes(arm, args)
            })
        })
    }

    fn is_open(&self, table: &str) -> bool {
        self.known.tables.open.contains(table)
    }

    fn arms_on(&self, on: &[&str], name: &str, args: &[Kind]) -> Answer {
        self.table(Of::Method, name, args, &|_, arm| {
            arm.on.is_some_and(|own| on.contains(&own))
        })
    }

    fn refusal(&mut self, why: String, what: String) {
        // "needs PHP (Http::{name}())": the holes are of a run.
        let why = why
            .trim_start_matches("needs PHP (")
            .trim_end_matches(')')
            .to_owned();
        let whose = if why.contains("the application in Rust") {
            Whose::Port
        } else {
            Whose::Translator
        };
        self.why(
            whose,
            if why.contains('{') {
                what
            } else {
                format!("{what}: {why}")
            },
        );
    }

    // --- Functions of PHP and of Laravel ----------------------------------------------------

    fn call(&mut self, name: &str, args: &[Expr]) -> Kind {
        let name = name.trim_start_matches('\\');
        // `use function Pest\Laravel\actingAs;`
        if let Some(own) = name.strip_prefix("Pest\\Laravel\\") {
            let given = self.eval_all(args);
            return self.of_case(own, given, args);
        }
        match name {
            "__throw" => {
                args.iter().for_each(|arg| {
                    self.eval(arg);
                });
                // Nothing goes on with it.
                return K::Null;
            }
            "isset" | "empty" => {
                self.maybe(|walk| walk.eval_all(args));
                return K::Bool;
            }
            "__instanceof" => {
                self.eval_all(args);
                return K::Bool;
            }
            "__unset" | "..." => return K::Null,
            _ if self.known.removed.contains(name) => return K::Null,
            "__clone" => return self.eval(&args[0]),
            // `$object->{$name}(...)`: the method, when what names it is known.
            "__named" => {
                let named = self.eval(&args[0]).text().map(str::to_owned);
                return match (named, &args[1]) {
                    (Some(name), Expr::Method(object, _, given, nullsafe)) => self.eval(
                        &Expr::Method(object.clone(), name, given.clone(), *nullsafe),
                    ),
                    (None, Expr::Method(object, _, given, _)) => {
                        self.eval(object);
                        self.eval_all(given);
                        self.why(Whose::Unknown, "a method whose name only a run says");
                        K::Unknown
                    }
                    _ => K::Unknown,
                };
            }
            "__static" => {
                let of = self.eval(&args[0]);
                let member = self.eval(&args[1]).text().map(str::to_owned);
                if let Some(Expr::Static(.., given)) = args.get(2)
                    && let Some(name) = &member
                    && let Some(class) = of.text().map(str::to_owned).or(match &of {
                        K::Model(class) | K::Object(class) => Some(class.clone()),
                        _ => None,
                    })
                {
                    return self.statics(&class, name, given);
                }
                return match &of {
                    K::Model(class) | K::Object(class) => K::Text(Some(class.clone())),
                    _ => K::Unknown,
                };
            }
            "expect" => {
                let of = args.first().map_or(K::Null, |arg| self.eval(arg));
                return K::Expectation(Box::new(of));
            }
            "test" | "it" if args.is_empty() => return K::Case,
            "arch" => {
                self.why(Whose::Php, "arch()");
                return K::Unknown;
            }
            "tap" | "value" | "with" => {
                let given = self.eval_all(args);
                return match given.as_slice() {
                    [of, function @ K::Closure(_), ..] => {
                        let answer = self.invoke(function, vec![of.clone()]);
                        if name == "tap" { of.clone() } else { answer }
                    }
                    [function @ K::Closure(_), ..] => self.invoke(function, Vec::new()),
                    [of, ..] => of.clone(),
                    [] => {
                        self.why(Whose::Translator, format!("{name}() without arguments"));
                        K::Unknown
                    }
                };
            }
            "mock" | "spy" | "partialMock" | "swap" => {
                return self.double(name, args);
            }
            _ => {}
        }
        if let [Expr::Call(all, none)] = args
            && all == "..."
            && none.is_empty()
        {
            return self.named_function(name);
        }
        // The functions of the tests.
        let own = self
            .file
            .functions
            .get(name)
            .or_else(|| self.known.shared.functions.get(name))
            .cloned();
        if let Some(function) = own {
            let given = self.given(&function.params, args);
            if self.asks(name) {
                return self.given_in_php(|walk| {
                    let outside = std::mem::take(&mut walk.locals);
                    let kind = walk.body(&function, given);
                    walk.locals = outside;
                    kind
                });
            }
            let key = format!("{name}() {given:?}");
            if let Some(kind) = self.walked(&key) {
                return kind;
            }
            self.walks(&key, K::Unknown);
            let outside = std::mem::take(&mut self.locals);
            let kind = self.body(&function, given);
            self.locals = outside;
            self.walks(&key, kind.clone());
            return kind;
        }
        let given = self.eval_all(args);
        if self.asks(name) {
            return match self.facts().test_functions.get(name) {
                Some(source) => {
                    self.given_in_php(|walk| walk.source(&format!("{name}()"), source, given))
                }
                None => K::Unknown,
            };
        }
        if let Some(error) = self
            .file
            .unread_functions
            .get(name)
            .or_else(|| self.known.shared.unread_functions.get(name))
        {
            self.why(Whose::Translator, format!("PHP that isn't read: {error}"));
            return K::Unknown;
        }
        if let Some(source) = self.facts().test_functions.get(name) {
            return self.source(&format!("{name}()"), source, given);
        }
        if let ("resolve" | "app", Some(class)) = (name, given.first()) {
            return match class.text().map(str::to_owned) {
                Some(class) => self.resolve(&class),
                None => {
                    self.why(Whose::Unknown, "resolve() of a class that only a run says");
                    K::Unknown
                }
            };
        }
        if let Some(kind) = self.calls_back(name, &given) {
            return kind;
        }
        // What the functions that it is given do runs with it.
        for (at, function) in given.iter().enumerate() {
            if let K::Closure(_) = function {
                let item = given
                    .iter()
                    .enumerate()
                    .find(|(other, kind)| *other != at && matches!(kind, K::Array(..) | K::List(_)))
                    .map_or(K::Unknown, |(_, kind)| kind.item());
                self.invoke(
                    function,
                    vec![
                        item.clone(),
                        if name == "usort" { item } else { K::Unknown },
                    ],
                );
            }
        }
        if name == "config" && matches!(given.first(), Some(K::Array(..))) {
            self.configured();
        }
        if name == "require" {
            let what = given.first().and_then(Kind::path).unwrap_or_default();
            let operation = what
                .rsplit('/')
                .next()
                .unwrap_or(what)
                .trim_end_matches(".php");
            let operation = format!(
                "Operations\\_{}",
                operation.replace(
                    |letter: char| !letter.is_ascii_alphanumeric() && letter != '_',
                    "_"
                )
            );
            if self.facts().seeders.contains_key(&operation) {
                return K::Object(operation);
            }
            if what.contains("migrations/") || what.contains(HOLE) {
                self.why(Whose::Php, "a migration that the test runs by its file");
            } else if let Some(file) = what
                .strip_prefix("config/")
                .and_then(|file| file.strip_suffix(".php"))
            {
                // The application in Rust says it of one made with the environment that the test has by then.
                let below = format!("config.{file}.");
                if !self
                    .facts()
                    .helpers
                    .iter()
                    .any(|name| name.starts_with(&below))
                {
                    self.why(
                        Whose::Helper,
                        format!("the configuration file {file}.php read again"),
                    );
                }
                return K::Unknown;
            } else if !what.contains("/routes/") {
                self.why(Whose::Translator, "require of a file");
            }
            return K::Foreign;
        }
        match self.table(Of::Function, name, &given, &|table, _| self.is_open(table)) {
            Answer::Yes | Answer::Notes(_) => {}
            Answer::Refuses(why) => self.refusal(why, format!("{name}()")),
            Answer::No => {
                if name.starts_with('(')
                    || matches!(
                        name,
                        "app"
                            | "now"
                            | "today"
                            | "exit"
                            | "die"
                            | "print"
                            | "compact"
                            | "once"
                            | "preg_match"
                            | "preg_match_all"
                            | "parse_str"
                            | "list"
                    )
                {
                    // The evaluator has them out of its tables: casts, and what writes a variable.
                } else if name == "view" && !given.is_empty() {
                    let view = given[0].text().unwrap_or("that a value names");
                    self.why(Whose::Helper, format!("the view {view} of the application"));
                } else if let ("event", Some(K::Object(event) | K::Text(Some(event)))) =
                    (name, given.first())
                    && self.facts().is_app(event)
                {
                    self.why(
                        Whose::Helper,
                        format!("what the application does on {}", short(event)),
                    );
                } else if self.facts().functions.contains(name) {
                    self.why(
                        Whose::Helper,
                        format!("{name}(), a function of the application"),
                    );
                } else if matches!(
                    name,
                    "class_exists"
                        | "function_exists"
                        | "interface_exists"
                        | "enum_exists"
                        | "trait_exists"
                        | "get_class_methods"
                        | "get_object_vars"
                        | "class_implements"
                        | "class_uses"
                        | "class_uses_recursive"
                        | "get_parent_class"
                        | "token_get_all"
                        | "get_declared_classes"
                ) {
                    self.why(Whose::Php, format!("{name}()"));
                } else if self.known.index.contains_key(&(Of::Function as u8, name)) {
                    self.why(Whose::Translator, format!("{name}() with these arguments"));
                } else {
                    self.why(Whose::Translator, format!("{name}()"));
                }
            }
        }
        self.gives(name, args, &given)
    }

    /// `name(...)`: the function of the tests, or one that the evaluator has.
    fn named_function(&mut self, name: &str) -> Kind {
        let own = self
            .file
            .functions
            .get(name)
            .or_else(|| self.known.shared.functions.get(name));
        if let Some(function) = own {
            self.closures.push((function.clone(), Locals::new()));
            return K::Closure(self.closures.len() - 1);
        }
        self.maybe(|walk| walk.named(&K::Text(Some(name.to_owned())), None));
        K::Foreign
    }

    /// What PHP runs of a function that it is given by its name, or as `[$object, 'method']`. Without `given`, it is
    /// only known that something may run it.
    fn named(&mut self, function: &Kind, given: Option<Vec<Kind>>) -> Kind {
        let known = given.is_some();
        let given = given.unwrap_or_default();
        // The values, in variables that no PHP has.
        let mut args = Vec::new();
        for (at, kind) in given.iter().enumerate() {
            let name = format!(" {at}");
            self.locals.insert(name.clone(), kind.clone());
            args.push(Expr::Variable(name));
        }
        match function {
            K::Text(Some(name)) => match name.split_once("::") {
                Some((class, method)) => self.statics(class, method, &args),
                None => {
                    let name = name.trim_start_matches('\\');
                    let has = self.known.index.contains_key(&(Of::Function as u8, name));
                    let of_tests = self.file.functions.contains_key(name)
                        || self.known.shared.functions.contains_key(name)
                        || self.facts().test_functions.contains_key(name);
                    // How many arguments it gets is of who calls it, which its arms can't tell.
                    if has && !of_tests || !known && self.facts().helper(name) {
                        self.gives(name, &args, &given)
                    } else {
                        self.call(name, &args)
                    }
                }
            },
            K::Array(pair, _) if pair.len() == 2 => match (&pair[0].1, pair[1].1.text()) {
                (K::Text(Some(class)), Some(method)) => self.statics(class, method, &args),
                (object, Some(method)) => self.called(object, method, given, &args),
                _ => {
                    self.why(Whose::Unknown, "a function that only a run says");
                    K::Unknown
                }
            },
            K::Closure(_) | K::Choice(_) => self.invoke(function, given),
            // `strlen(...)`, which was looked for where it is written.
            K::Foreign => K::Unknown,
            _ => {
                self.why(Whose::Unknown, "a function that only a run says");
                K::Unknown
            }
        }
    }

    /// What the functions of PHP that take another by its name do with it. None when it is a closure, which whoever
    /// reads the arguments runs.
    fn calls_back(&mut self, name: &str, given: &[Kind]) -> Option<Kind> {
        let item = |at: usize| given.get(at).map_or(K::Unknown, Kind::item);
        if name == "call_user_func" {
            return Some(self.named(given.first()?, Some(given[1..].to_vec())));
        }
        if name == "call_user_func_array" {
            let args = match given.get(1) {
                Some(K::Array(entries, rest)) if **rest == K::Null => {
                    entries.iter().map(|(_, kind)| kind.clone()).collect()
                }
                all => vec![all.map_or(K::Unknown, Kind::item)],
            };
            return Some(self.named(given.first()?, Some(args)));
        }
        let (at, args) = match name {
            "array_map" => (0, (1..given.len()).map(item).collect()),
            "array_filter" => (1, vec![item(0)]),
            "usort" | "uasort" => (1, vec![item(0), item(0)]),
            "uksort" => (1, vec![K::Plain, K::Plain]),
            "array_walk" | "array_find" | "array_any" | "array_all" => (1, vec![item(0), K::Plain]),
            "array_reduce" => (1, vec![K::Unknown, item(0)]),
            "preg_replace_callback" => (1, vec![K::any()]),
            _ => return None,
        };
        let function = given.get(at)?;
        if !matches!(function, K::Closure(_) | K::Choice(_) | K::Null) {
            self.named(function, Some(args));
        }
        None
    }

    /// The arguments in the order of the parameters.
    fn given(&mut self, params: &[Param], args: &[Expr]) -> Vec<Kind> {
        let mut found = Vec::new();
        let mut named = Vec::new();
        let counted = !args
            .iter()
            .any(|arg| matches!(arg, Expr::Call(all, _) if all == "..."));
        // A text that it gives by default is that text when the call leaves it out.
        let omitted = |param: &Param| match &param.default {
            Some(Expr::Literal(text @ Value::Text(_))) if counted => Some(K::of_value(text)),
            _ => None,
        };
        let last = params
            .iter()
            .take_while(|param| !param.variadic)
            .collect::<Vec<_>>()
            .iter()
            .rposition(|param| omitted(param).is_some());
        for arg in args {
            match arg {
                Expr::Named(name, value) => {
                    let kind = self.eval(value);
                    named.push((name.clone(), kind));
                }
                Expr::Call(all, _) if all == "..." => {
                    found.extend(self.eval_all(std::slice::from_ref(arg)))
                }
                arg => found.push(self.eval(arg)),
            }
        }
        for (at, param) in params.iter().enumerate().skip(found.len()) {
            if named.is_empty() && last.is_none_or(|last| at > last) {
                break;
            }
            let at = named.iter().position(|(name, _)| *name == param.name);
            found.push(at.map_or_else(
                || omitted(param).unwrap_or(K::Unknown),
                |at| named.remove(at).1,
            ));
        }
        found
    }

    fn gives(&mut self, name: &str, args: &[Expr], given: &[Kind]) -> Kind {
        let first = given.first().cloned().unwrap_or(K::Null);
        match name {
            "now" | "today" | "(date)" => K::Date,
            "collect" => K::list(match &first {
                K::List(item) => (**item).clone(),
                K::Array(..) => first.item(),
                other => other.item(),
            }),
            "tenant" if given.is_empty() && self.facts().tenant.is_some() => {
                K::Model(self.facts().tenant.clone().unwrap_or_default())
            }
            "str" if args.is_empty() => K::Unknown,
            "str" => K::Object("Illuminate\\Support\\Stringable".into()),
            "fake" | "faker" => K::Faker,
            "config" if args.is_empty() => K::Config,
            "app" if args.is_empty() => K::Object("Illuminate\\Foundation\\Application".into()),
            "auth" | "session" | "cache" | "response" | "request" | "tenancy" | "url"
            | "redirect" | "view" | "logger"
                if args.is_empty() =>
            {
                K::Foreign
            }
            "config" if given.len() == 1 => match &first {
                K::Text(Some(_)) => K::Unknown,
                _ => K::Null,
            },
            "count" | "strlen" | "mb_strlen" | "(int)" | "intval" | "time" | "strpos"
            | "random_int" | "array_push" | "filesize" | "abs" | "crc32" => K::Int,
            "is_array" | "is_string" | "in_array" | "str_contains" | "str_starts_with"
            | "str_ends_with" | "array_key_exists" | "(bool)" | "filled" | "blank"
            | "file_exists" | "is_null" | "method_exists" | "preg_match" => K::Bool,
            "(string)" | "strtolower" | "strtoupper" | "implode" | "join" | "sprintf" | "trim"
            | "substr" | "str_replace" | "json_encode" | "ucfirst" | "str_repeat" | "md5"
            | "sha1" | "hash" | "base64_encode" | "number_format" | "url" | "class_basename"
            | "basename" | "dirname" | "file_get_contents" | "storage_path" | "bcrypt" | "__"
            | "trans" | "date" | "uniqid" | "rtrim" | "ltrim" | "preg_replace" | "encrypt"
            | "get_class" => K::Text(None),
            "base_path" | "database_path" | "app_path" | "resource_path" | "config_path"
            | "public_path" => K::Text(Some(format!(
                "{}/{}",
                name.trim_end_matches("_path"),
                first.path().unwrap_or("")
            ))),
            "route" => K::Text(
                first
                    .text()
                    .and_then(|name| self.facts().routes.get(name))
                    .map(|uri| {
                        let parts = uri
                            .split('/')
                            .map(|part| if part.starts_with('{') { HOLE } else { part });
                        parts.collect::<Vec<_>>().join("/")
                    }),
            ),
            "(float)" | "floatval" | "microtime" | "round" => K::Float,
            "(array)" | "array_values" | "array_filter" | "array_unique" | "array_reverse"
            | "array_slice" | "array_merge" | "array_diff" | "iterator_to_array"
            | "array_intersect" | "array_replace" => match (&first, given.len()) {
                (K::Array(..), 1) if name == "(array)" => first,
                // Of a list that only a run knows, so are its items.
                _ if given.iter().any(|kind| kind.letters().is_empty()) => K::any(),
                _ => K::array(
                    given
                        .iter()
                        .filter(|kind| matches!(kind, K::Array(..) | K::List(_)))
                        .fold(K::Null, |all, one| all.or(&one.item())),
                ),
            },
            "array_map" => {
                let kind = if let (function @ K::Closure(_), Some(items)) = (&first, given.get(1)) {
                    let item = items.item();
                    self.invoke(&function.clone(), vec![item])
                } else {
                    K::Unknown
                };
                K::array(kind)
            }
            "array_keys" | "explode" | "range" | "str_split" | "array_column" | "array_flip"
            | "array_combine" | "array_fill" | "array_fill_keys" | "preg_split" | "file"
            | "glob" | "scandir" | "parse_url" | "array_chunk" | "array_count_values" => K::any(),
            "json_decode" => K::any(),
            "end" | "reset" | "current" | "array_pop" | "array_shift" | "head" | "last" => {
                first.item()
            }
            "data_get" | "optional" => K::Unknown,
            "max" | "min" | "array_sum" | "array_search" | "array_key_first" | "array_key_last"
            | "key" => K::Plain,
            _ => K::Unknown,
        }
    }

    /// `resolve(Service::class)`.
    fn resolve(&mut self, class: &str) -> Kind {
        let class = class.trim_start_matches('\\');
        if let Some(kind) = self.bound.get(class) {
            return kind.clone();
        }
        let facts = self.facts();
        if facts.seeders.contains_key(class)
            || facts.served.contains(short(class))
            || facts.helper("resolve") && !class.contains('\\')
        {
            return K::Object(class.to_owned());
        }
        if self.written(class).is_some() || facts.test_classes.contains_key(class) {
            if let Some((_, why)) = facts
                .listener_classes
                .get(class)
                .filter(|(_, why)| !why.is_empty())
            {
                self.why(
                    Whose::Php,
                    format!("what the container gives for {}: {why}", short(class)),
                );
            }
            return K::Object(class.to_owned());
        }
        // A name that the application gives to one of its services: Laravel's own have no dash.
        if class.contains('-') && !class.contains('\\') {
            if !facts.helper(&format!("{class}::resolve")) {
                self.why(Whose::Class, format!("the service {class}"));
            }
            return K::Unknown;
        }
        if let Answer::Yes = self.table(Of::New, class, &[], &|_, _| true) {
            return K::Object(class.to_owned());
        }
        if class == "auth" {
            return K::Foreign;
        }
        if class == "events" {
            return K::Object("Illuminate\\Events\\Dispatcher".into());
        }
        // What the package of roles and permissions keeps in the cache.
        if class == "Spatie\\Permission\\PermissionRegistrar" && !facts.roles.is_empty() {
            return K::Object(class.to_owned());
        }
        if is_about_php(class) {
            self.why(Whose::Php, format!("resolve({})", short(class)));
        } else if facts.is_app(class) {
            self.why(Whose::Class, format!("the service {}", short(class)));
        } else if of_package(class) {
            // The project can write the helper `Service::resolve` for it.
            if !facts.helper(&format!("{}::resolve", short(class))) {
                self.why(Whose::Class, format!("the service {}", short(class)));
            }
        } else {
            self.why(Whose::Translator, format!("resolve({})", short(class)));
        }
        K::Object(class.to_owned())
    }

    // --- new ----------------------------------------------------------------------------

    fn written(&self, class: &str) -> Option<Rc<language::Class>> {
        let class = class.trim_start_matches('\\');
        if let Some(found) = self
            .file
            .classes
            .get(class)
            .or_else(|| self.known.shared.classes.get(class))
        {
            return Some(found.clone());
        }
        thread_local! {
            static READ: std::cell::RefCell<HashMap<String, Option<Rc<language::Class>>>> = std::cell::RefCell::default();
        }
        let facts = self.facts();
        // One that only the listeners make, unless the project has helpers for it.
        let listened = facts
            .listener_classes
            .get(class)
            .filter(|_| self.heard > 0 && !facts.served.contains(short(class)));
        if !facts.test_classes.contains_key(class)
            && !facts.seeders.contains_key(class)
            && listened.is_none()
        {
            return None;
        }
        READ.with_borrow_mut(|read| {
            read.entry(class.to_owned())
                .or_insert_with(|| {
                    // The PHP of a seeder is in its own file.
                    let source = match facts.test_classes.get(class) {
                        Some(source) => source.clone(),
                        None => std::fs::read_to_string(
                            facts
                                .seeders
                                .get(class)
                                .or(listened.map(|(path, _)| path))?,
                        )
                        .ok()?,
                    };
                    let tokens = tokens(&source).ok()?;
                    Parser {
                        tokens,
                        at: 0,
                        depth: 0,
                        returns: String::new(),
                    }
                    .class_body(class)
                    .ok()
                    .map(Rc::new)
                })
                .clone()
        })
    }

    fn make(&mut self, class: &str, args: &[Expr]) -> Kind {
        let class = self.this_class(class);
        let class = class.trim_start_matches('\\');
        let facts = self.facts();
        if let Some(written) = self.written(class) {
            let made = written
                .methods
                .iter()
                .find(|(name, ..)| name == "__construct");
            let given = match made {
                Some((_, _, made)) => self.given(&made.params, args),
                None => self.eval_all(args),
            };
            if let Some((_, _, made)) = made {
                for (param, kind) in made.params.iter().zip(&given) {
                    if written.promoted.contains(&param.name) {
                        self.this
                            .insert(format!("{}->{}", written.name, param.name), kind.clone());
                    }
                }
            }
            return K::Object(class.to_owned());
        }
        let given = self.eval_all(args);
        if facts.models.contains_key(class) {
            return K::Model(class.to_owned());
        }
        let plain_exception = facts.exceptions.get(class).copied().unwrap_or(false)
            || facts.throwables.contains(class)
            || class == "Illuminate\\Database\\Eloquent\\ModelNotFoundException"
            || !class.contains('\\') && (class.ends_with("Exception") || class.ends_with("Error"));
        if facts.served.contains(short(class))
            || plain_exception
            || facts.jobs.contains(class)
            || facts.data_classes.contains(class)
            || facts.collections.contains(class)
            || facts.mcp.contains(class)
            || facts.test_classes.contains_key(class)
            || facts.seeders.contains_key(class)
        {
            return K::Object(class.to_owned());
        }
        for name in [class, short(class)] {
            if name == class || !facts.is_app(class) {
                match self.table(Of::New, name, &given, &|_, _| true) {
                    Answer::Yes | Answer::Notes(_) => {
                        return match name {
                            "Collection" => K::list(given.first().map_or(K::Unknown, Kind::item)),
                            _ => self.instance(class),
                        };
                    }
                    Answer::Refuses(why) => {
                        self.refusal(why, format!("new {}", short(class)));
                        return K::Unknown;
                    }
                    Answer::No => {}
                }
            }
        }
        if matches!(
            short(class),
            "Carbon" | "CarbonImmutable" | "DateTimeImmutable" | "DateTime"
        ) {
            return K::Date;
        }
        // Where the evaluator reads a `new`, in no table.
        if class == "Laravel\\Sanctum\\NewAccessToken" && given.len() == 2 {
            return K::Object(class.to_owned());
        }
        if is_about_php(class) || short(class) == "SourceFile" {
            self.why(Whose::Php, format!("new {}", short(class)));
        } else if facts.is_app(class) {
            self.why(Whose::Class, format!("new {}", short(class)));
        } else {
            self.why(Whose::Translator, format!("new {}", short(class)));
        }
        K::Object(class.to_owned())
    }

    /// `$this->seed(OrderSeeder::class)`: what its run() does.
    fn seeds(&mut self, given: Option<&Kind>) {
        let classes: Vec<Option<String>> = match given {
            None => vec![Some("Database\\Seeders\\DatabaseSeeder".into())],
            Some(K::Array(entries, _)) => entries
                .iter()
                .map(|(_, kind)| kind.text().map(str::to_owned))
                .collect(),
            Some(kind) => vec![kind.text().map(str::to_owned)],
        };
        for class in classes {
            match class {
                Some(class) => {
                    let class = class.trim_start_matches('\\').to_owned();
                    self.seeder(&class);
                }
                None => self.why(Whose::Unknown, "a seeder that only a run says"),
            }
        }
    }

    fn seeder(&mut self, class: &str) {
        let found = self.known.seeded.borrow().get(class).cloned();
        let found = match found {
            Some(found) => found,
            None => {
                self.known
                    .seeded
                    .borrow_mut()
                    .insert(class.to_owned(), Reasons::new());
                let mut alone = Walk::new(self.known, self.file, self.lineage.clone());
                match alone.written(class) {
                    Some(written) => {
                        match written.methods.iter().find(|(name, ..)| name == "run") {
                            Some((_, _, run)) => {
                                let run = run.clone();
                                alone.method_written(
                                    &written,
                                    "run",
                                    &run,
                                    Some(K::Object(class.to_owned())),
                                    Vec::new(),
                                );
                            }
                            None => {
                                alone.inherited(
                                    &written,
                                    &K::Object(class.to_owned()),
                                    "run",
                                    Vec::new(),
                                );
                            }
                        }
                    }
                    None if alone.facts().helper(&format!("{}->run", short(class))) => {}
                    None => alone.why(
                        Whose::Translator,
                        format!("the seeder {}, which isn't read", short(class)),
                    ),
                }
                self.known
                    .seeded
                    .borrow_mut()
                    .insert(class.to_owned(), alone.reasons.clone());
                alone.reasons
            }
        };
        if self.mute {
            return;
        }
        for ((whose, what), when) in found {
            self.at(when, |walk| walk.why(whose, what));
        }
    }

    // --- Static calls ----------------------------------------------------------------------

    fn job(&mut self, class: &str) {
        let facts = self.facts();
        let class = class.trim_start_matches('\\');
        if facts.is_app(class)
            && facts.jobs.contains(class)
            && !facts.port.has_job(class)
            && !facts.helper(&format!("{}::dispatch", short(class)))
        {
            self.why(Whose::Port, format!("the job {}", short(class)));
        }
    }

    fn command(&mut self, line: &Kind) {
        let Some(line) = line.text().map(str::to_owned) else {
            self.why(Whose::Unknown, "a command that only a run says");
            return;
        };
        let facts = self.facts();
        if line.contains('\\') {
            // Laravel runs the one with the name that the class says.
            if let Some(signature) = facts.commands.get(line.trim_start_matches('\\')) {
                let name = signature.split_whitespace().next().unwrap_or_default();
                self.command(&K::Text(Some(name.to_owned())));
            }
            return;
        }
        let Some(name) = line.split_whitespace().next() else {
            return;
        };
        if self.asks(&format!("artisan {name}")) || facts.port.commands.contains(name) {
            return;
        }
        if name.starts_with("migrate") || name.starts_with("make:") || name.starts_with("schema:") {
            self.why(Whose::Php, format!("the command {name}"));
        } else if !facts.port.commands_of_packages.contains(name) {
            self.why(Whose::Port, format!("the command {name}"));
        }
    }

    fn statics(&mut self, class: &str, name: &str, args: &[Expr]) -> Kind {
        let parent = class == "parent";
        let class = self.this_class(class);
        let class = class.trim_start_matches('\\');
        if let [Expr::Call(all, none)] = args
            && all == "..."
            && none.is_empty()
        {
            return K::Unknown;
        }
        let facts = self.facts();
        // `TestResponse::cast($response)`, of the package of JSON:API: the same response.
        if class == "LaravelJsonApi\\Testing\\TestResponse" && name == "cast" {
            self.eval_all(args);
            return K::Response;
        }
        // They change the variable that they are given, so the evaluator has them where it reads one.
        if short(class) == "Arr" && matches!((name, args.len()), ("set", 3) | ("forget", 2)) {
            self.eval_all(args);
            return K::Unknown;
        }
        // The helpers of the project go before the classes of the tests.
        if !facts.helper(&format!("{}::{name}", short(class)))
            && let Some(written) = self.written(class)
            && let Some((_, _, method)) = written
                .methods
                .iter()
                .find(|(own, shared, _)| *shared && own == name)
        {
            let given = self.given(&method.params, args);
            return self.method_written(&written, name, method, None, given);
        }
        // `parent::name()`, whose class the evaluator knows by its name: a method of the same object.
        if let Some(this) = self.locals.get("this").cloned()
            && !facts.helper(&format!("{}->{name}", short(class)))
            && let Some(written) = self.written(class)
            && self.has_method(&written, name)
        {
            let given = self.eval_all(args);
            return match written.methods.iter().find(|(own, ..)| own == name) {
                Some((_, _, method)) => {
                    self.method_written(&written, name, method, Some(this), given)
                }
                None => self.inherited(&written, &this, name, given),
            };
        }
        let given = self.eval_all(args);
        // `language::of_validation` has it, in no arm of a `match`.
        if short(class) == "ValidationException" && name == "withMessages" {
            return K::Object("Illuminate\\Validation\\ValidationException".into());
        }
        if name.is_empty() {
            self.why(Whose::Unknown, "a method whose name only a run says");
            return K::Unknown;
        }
        if parent {
            return K::Unknown;
        }
        if self.asks(&format!("{}::{name}", short(class))) {
            self.run_functions(&given, K::Unknown);
            let source = facts
                .test_methods
                .get(&(class.to_owned(), format!("::{name}")))
                .or_else(|| {
                    facts
                        .model_methods
                        .get(&(class.to_owned(), format!("::{name}")))
                });
            let kind = match source {
                Some(source) => self.given_in_php(|walk| {
                    walk.source(
                        &format!("{}::{name}()", short(class)),
                        source,
                        given.clone(),
                    )
                }),
                None => K::Unknown,
            };
            if short(class) == "Artisan"
                && let Some(line) = given.first()
            {
                self.maybe(|walk| walk.command(line));
            }
            return match kind {
                K::Unknown | K::Null => match self.returned_by(class, name) {
                    K::Unknown if !facts.is_app(class) => self.given_by(short(class), name, &given),
                    kind => kind,
                },
                kind => kind,
            };
        }
        if facts.mcp_servers.contains(class) {
            return K::Object(format!(
                "Laravel\\Mcp\\Server\\Testing\\{}",
                if name == "actingAs" {
                    "PendingTestResponse"
                } else {
                    "TestResponse"
                }
            ));
        }
        if let Some(source) = facts
            .test_methods
            .get(&(class.to_owned(), format!("::{name}")))
        {
            self.own.push(class.to_owned());
            let kind = self.source(&format!("{}::{name}()", short(class)), source, given);
            self.own.pop();
            return kind;
        }
        if let Some(model) = facts.factories.get(class)
            && name == "new"
        {
            return K::Factory(model.clone(), false);
        }
        if name == "factory"
            && given.is_empty()
            && let Some(factory) = self.factory_of_request(class)
        {
            return self.statics(&factory, "new", &[]);
        }
        if name == "new" && self.makes_requests(class) {
            return K::Object(class.to_owned());
        }
        if facts.models.contains_key(class) {
            return self.static_of_model(class, name, given, args);
        }
        if facts.enums.contains_key(class) {
            if let Some(source) = facts
                .model_methods
                .get(&(class.to_owned(), format!("::{name}")))
            {
                return self.source(&format!("{}::{name}()", short(class)), source, given);
            }
            match name {
                "cases" => return K::list(K::Enum(class.to_owned())),
                "from" | "tryFrom" => return K::Enum(class.to_owned()),
                _ if facts
                    .enum_methods
                    .contains(&(class.to_owned(), format!("::{name}"))) =>
                {
                    return self.returned_by(class, name);
                }
                _ => {}
            }
        }
        if facts.data_classes.contains(class)
            && matches!(
                name,
                "from" | "collect" | "optional" | "empty" | "factory" | "validateAndCreate"
            )
        {
            if matches!(name, "from" | "optional")
                && facts.data.get(class).is_some_and(|data| data.lacks)
            {
                self.why(Whose::Class, format!("{}::{name}()", short(class)));
            }
            return K::Object(class.to_owned());
        }
        if facts.jobs.contains(class) && name.starts_with("dispatch") {
            self.job(class);
            return K::Unknown;
        }
        let own = if facts.is_app(class) {
            class
        } else {
            short(class)
        };
        if matches!(own, "Queue" | "Bus")
            && (name.starts_with("assert")
                || matches!(
                    name,
                    "pushed" | "dispatched" | "dispatch" | "dispatchSync" | "fake"
                ))
        {
            match given.first() {
                Some(K::Text(Some(job))) => self.job(&job.clone()),
                Some(K::Object(job)) => self.job(&job.clone()),
                Some(K::Array(entries, _)) => {
                    for (_, kind) in entries.iter() {
                        if let K::Text(Some(job)) | K::Object(job) = kind {
                            self.job(job);
                        }
                    }
                }
                _ => {}
            }
        }
        if own == "Config" && name == "set" {
            self.configured();
        }
        if own == "Artisan"
            && matches!(
                name,
                "shouldReceive" | "shouldNotReceive" | "expects" | "allows"
            )
        {
            // laravel-rust runs no command by its name: the project says where its application begins one.
            if !facts.helper("Artisan::double") {
                self.why(
                    Whose::Helper,
                    "Artisan::double, the place for a double of the commands",
                );
            }
            return K::Double;
        }
        if own == "Artisan" && matches!(name, "call" | "queue") {
            if let Some(line) = given.first() {
                self.command(line);
            }
            return K::Int;
        }
        if own == "App" && matches!(name, "make" | "makeWith") {
            return match given
                .first()
                .and_then(|class| class.text().map(str::to_owned))
            {
                Some(class) => self.resolve(&class),
                None => K::Unknown,
            };
        }
        if matches!(own, "App" | "Http") && matches!(name, "instance" | "bind" | "singleton")
            || own == "Mockery"
        {
            // `Mockery::mock(Service::class, [$argument])`
            if own == "Mockery"
                && let Answer::No = self.table(Of::Static, name, &given, &|_, arm| {
                    arm.class
                        .as_ref()
                        .is_some_and(|classes| classes.contains("Mockery"))
                })
            {
                self.why(
                    Whose::Translator,
                    format!("Mockery::{name}() with these arguments"),
                );
            }
            return self.double(name, args);
        }
        if own == "Event"
            && matches!(
                name,
                "assertDispatched" | "assertNotDispatched" | "assertDispatchedTimes" | "dispatched"
            )
            && let Some(event) = given.first().and_then(Kind::text)
        {
            let event = short(event);
            if !["broadcastAs", "dispatched"]
                .iter()
                .all(|name| facts.helper(&format!("{event}::{name}")))
            {
                self.why(Whose::Helper, format!("what is dispatched of {event}"));
            }
            self.run_functions(
                &given[1..],
                K::Object(given[0].text().unwrap_or_default().to_owned()),
            );
            return K::Foreign;
        }
        // The evaluator asks for the whole name of the class, or for that of a model.
        if own == "Model" && name == "clearBootedModels" && given.is_empty() {
            return K::Null;
        }
        let fits = |_: &str, arm: &Arm| {
            arm.class
                .as_ref()
                .is_some_and(|classes| classes.contains(own) || classes.contains(class))
        };
        let mut answer = self.table(Of::Static, name, &given, &fits);
        if let Answer::No = answer {
            // One of the functions that say what the facade is by themselves.
            answer = match own {
                "Mail" | "Notification" | "Queue" | "Bus"
                    if self.decides("backend::fake_call", name, &given)
                        || own == "Notification"
                            && self.decides("forms::notices", name, &given) =>
                {
                    Answer::Yes
                }
                // The translation counts what these give: `Mail::assertQueued()` is `queued()->count()`.
                "Mail" | "Queue" | "Bus" => match counted_as(own, name) {
                    Some(gives) => {
                        // The evaluator has them by the count that the translation writes. How many there should be is
                        // not for it, and a mail takes its function apart.
                        let counts = format!("{gives}()->count");
                        let filter = given
                            .get(1)
                            .filter(|one| matches!(one, K::Closure(_) | K::Choice(_) | K::Unknown));
                        let asked: Vec<Kind> =
                            given.first().into_iter().chain(filter).cloned().collect();
                        let of_mail = own == "Mail" && !asked.is_empty();
                        let some = self.decides("backend::recorded_jobs", &counts, &asked)
                            || self.decides("backend::fake_call", &counts, &asked)
                            || of_mail && self.decides("backend::fake_call", &counts, &asked[..1]);
                        if some { Answer::Yes } else { answer }
                    }
                    None => answer,
                },
                _ => answer,
            };
        }
        self.run_functions(
            &given,
            match own {
                "Http" => K::Object("Illuminate\\Http\\Client\\Request".into()),
                "Schema" => K::Object("Illuminate\\Database\\Schema\\Blueprint".into()),
                _ => K::Unknown,
            },
        );
        match answer {
            // As `fake()`, in any language.
            Answer::Yes if class == "Faker\\Factory" && name == "create" => return K::Faker,
            Answer::Yes => return self.given_by(own, name, &given),
            Answer::Notes(note) => {
                self.why(Whose::Unknown, note);
                return self.given_by(own, name, &given);
            }
            Answer::Refuses(why) => self.refusal(why, format!("{own}::{name}()")),
            Answer::No if is_about_php(class) => {
                self.why(Whose::Php, format!("{}::{name}()", short(class)))
            }
            // One of a trait of the application, which a class of the tests uses.
            Answer::No
                if facts.is_app(class)
                    || self.known.methods.contains(name)
                        && !self.known.index.contains_key(&(Of::Static as u8, name)) =>
            {
                let whose = if facts.is_app(class) {
                    Whose::Class
                } else {
                    Whose::Helper
                };
                self.why(whose, format!("{}::{name}()", short(class)))
            }
            Answer::No => self.why(Whose::Translator, format!("{own}::{name}()")),
        }
        K::Unknown
    }

    /// The functions that a call is given: whether they run, and with what, only a run says.
    fn run_functions(&mut self, given: &[Kind], with: Kind) {
        for function in given {
            match function {
                K::Closure(_) => {
                    self.maybe(|walk| walk.invoke(function, vec![with.clone(), K::Unknown]));
                }
                K::Array(entries, _) => {
                    for (_, function) in entries
                        .iter()
                        .filter(|(_, kind)| matches!(kind, K::Closure(_)))
                    {
                        self.maybe(|walk| walk.invoke(function, vec![with.clone(), K::Unknown]));
                    }
                }
                _ => {}
            }
        }
    }

    /// The application in Rust reads its configuration once.
    fn configured(&mut self) {
        if self.requested {
            self.why(
                Whose::Unknown,
                "a value of config() that changes after a request",
            );
        }
    }

    fn given_by(&mut self, class: &str, name: &str, given: &[Kind]) -> Kind {
        match (class, name) {
            ("Date" | "Carbon" | "CarbonImmutable", _) => K::Date,
            ("DB", "table") => K::Query(String::new()),
            ("DB", "transaction") => given
                .first()
                .map_or(K::Unknown, |function| self.invoke(function, Vec::new())),
            ("DB", "select") => K::any(),
            ("DB", "connection") => K::Object("Illuminate\\Database\\Connection".into()),
            ("Str", "of") => K::Object("Illuminate\\Support\\Stringable".into()),
            ("Str", _) => K::Text(None),
            ("Storage", "disk" | "fake") => K::Disk,
            ("Http", "recorded")
            | ("Mail", "sent" | "queued")
            | ("Queue", "pushed")
            | ("Bus", "dispatched")
            | ("Notification", "sent") => K::list(K::Unknown),
            ("Sanctum", "actingAs") => given.first().cloned().unwrap_or(K::Unknown),
            ("Collection", _) => K::list(K::Unknown),
            (
                "Log" | "Cache" | "Storage" | "Event" | "Queue" | "Http" | "Redis" | "Mail",
                "spy"
                | "partialMock"
                | "shouldReceive"
                | "shouldHaveReceived"
                | "shouldNotReceive"
                | "expects"
                | "shouldNotHaveReceived",
            ) => {
                self.tells(name, given);
                K::Double
            }
            ("Auth", "user")
            | ("Cache", "get" | "remember" | "pull" | "rememberForever" | "sear") => K::Unknown,
            ("UploadedFile", _) => K::Object("Illuminate\\Http\\UploadedFile".into()),
            _ if !self.facts().is_app(class) => K::Foreign,
            _ => K::Unknown,
        }
    }

    fn returned_by(&self, class: &str, name: &str) -> Kind {
        let facts = self.facts();
        let own = [name.to_owned(), format!("::{name}")]
            .into_iter()
            .find_map(|name| facts.returns.get(&(class.to_owned(), name)));
        match own.map(String::as_str) {
            Some("array") => K::any(),
            Some("collection") => K::list(K::Unknown),
            Some("date") => K::Date,
            Some(class) if class.contains('\\') => self.instance(class),
            _ => match facts.declared.get(&(class.to_owned(), name.to_owned())) {
                Some(kind) => self.typed(kind, kind),
                None => K::Unknown,
            },
        }
    }

    // --- Models --------------------------------------------------------------------------

    fn static_of_model(
        &mut self,
        class: &str,
        name: &str,
        given: Vec<Kind>,
        args: &[Expr],
    ) -> Kind {
        let facts = self.facts();
        if let Some(source) = facts
            .model_methods
            .get(&(class.to_owned(), format!("::{name}")))
        {
            self.own.push(class.to_owned());
            let kind = self.source(&format!("{}::{name}()", short(class)), source, given);
            self.own.pop();
            return kind;
        }
        match name {
            "factory" => {
                return K::Factory(
                    class.to_owned(),
                    matches!(given.first(), Some(K::Int | K::Plain)),
                );
            }
            "query" | "newQuery" => return K::Query(class.to_owned()),
            "create" | "forceCreate" => {
                self.writes(class, &["saving", "creating", "created", "saved"]);
                return K::Model(class.to_owned());
            }
            "withoutEvents" | "withoutTimestamps" => {
                return given
                    .first()
                    .map_or(K::Unknown, |function| self.invoke(function, Vec::new()));
            }
            "retrieved" | "creating" | "created" | "updating" | "updated" | "saving" | "saved"
            | "deleting" | "deleted"
                if !given.is_empty() =>
            {
                self.why(Whose::Unknown, format!("a listener that the test gives to a model on {name}, which the application in Rust may not call"));
                self.run_functions(&given, K::Model(class.to_owned()));
                return K::Null;
            }
            "retrieved"
            | "creating"
            | "created"
            | "updating"
            | "updated"
            | "saving"
            | "saved"
            | "deleting"
            | "deleted"
            | "observe"
            | "flushEventListeners"
            | "getEventDispatcher"
            | "unguard"
            | "reguard"
            | "clearBootedModels" => return K::Null,
            _ => {}
        }
        self.query(class, name, given, args)
    }

    /// What the application does when a model is written: a listener that stops says so when the case fails.
    fn writes(&mut self, class: &str, events: &[&str]) {
        let Some(model) = self.facts().models.get(class) else {
            return;
        };
        for (event, place) in model
            .events
            .iter()
            .filter(|(event, _)| events.contains(&event.as_str()))
        {
            let key = format!("{class} {event} {place}");
            self.at(When::Aside, |walk| {
                if walk.walked(&key).is_none() {
                    walk.walks(&key, K::Null);
                    walk.listener(class, event, place);
                }
            });
        }
    }

    fn listener(&mut self, class: &str, event: &str, place: &str) {
        self.heard += 1;
        self.hears(class, event, place);
        self.heard -= 1;
    }

    fn hears(&mut self, class: &str, event: &str, place: &str) {
        let facts = self.facts();
        let what = format!("{} runs PHP on {event}: {}", short(class), short(place));
        if place.contains(".php:") {
            match facts.listeners.get(&(class.to_owned(), place.to_owned())) {
                Some(source) => {
                    self.source(&what, source, vec![K::Model(class.to_owned())]);
                }
                None => self.why(Whose::Helper, what),
            }
            return;
        }
        let (observer, method) = place.split_once('@').unwrap_or((place, "handle"));
        let known = facts
            .observers
            .get(observer)
            .filter(|(_, hears)| hears != "queue");
        match known.and_then(|_| {
            facts
                .observer_methods
                .get(&(observer.to_owned(), method.to_owned()))
        }) {
            Some(source) => {
                self.own.push(observer.to_owned());
                self.source(
                    &what,
                    source,
                    vec![K::Object(observer.to_owned()), K::Model(class.to_owned())],
                );
                self.own.pop();
            }
            None => self.why(Whose::Helper, what),
        }
    }

    /// What the package that keeps queries in the cache adds to one, as `packages::of_cached_query`
    /// has it: the query again, unless the model has a method of that name.
    fn keeps_no_cache(&self, class: &str, name: &str) -> bool {
        let facts = self.facts();
        let own = |name: String| facts.model_methods.contains_key(&(class.to_owned(), name));
        matches!(
            name,
            "dontCache" | "doNotCache" | "flushQueryCache" | "flushQueryCacheWithTag"
        ) && facts.cached.contains(class)
            && !own(name.to_owned())
            && !own(format!("::{name}"))
    }

    fn query(&mut self, class: &str, name: &str, given: Vec<Kind>, args: &[Expr]) -> Kind {
        let facts = self.facts();
        let query = K::Query(class.to_owned());
        let functions = |walk: &mut Self, with: &Kind| {
            for function in given.iter().filter(|kind| matches!(kind, K::Closure(_))) {
                walk.invoke(function, vec![with.clone(), K::Unknown]);
            }
        };
        // `Role::findByName()`, of the package that has the roles.
        if facts.roles.contains(class)
            && self.decides("packages::catalogue", name, &given)
            && !facts
                .model_methods
                .contains_key(&(class.to_owned(), format!("::{name}")))
        {
            return K::model(class);
        }
        if self.keeps_no_cache(class, name) {
            return query;
        }
        if !class.is_empty() {
            if self.asks(&format!("{}::{name}", short(class)))
                || self.asks(&format!("{}->{name}", short(class)))
            {
                return query;
            }
            for key in [format!("scope:{name}"), name.to_owned()] {
                if let Some(source) = facts.scopes.get(&(class.to_owned(), key)) {
                    let mut all = vec![query.clone()];
                    all.extend(given.iter().cloned());
                    self.source(
                        &format!("the scope {name} of {}", short(class)),
                        source,
                        all,
                    );
                    return query;
                }
            }
            if facts
                .models
                .get(class)
                .is_some_and(|model| model.scopes.iter().any(|scope| scope == name))
            {
                return query;
            }
        }
        if matches!(
            name,
            "create"
                | "forceCreate"
                | "firstOrCreate"
                | "updateOrCreate"
                | "save"
                | "createMany"
                | "saveMany"
        ) && !class.is_empty()
        {
            self.writes(class, &["saving", "creating", "created", "saved"]);
        }
        let answer = self.arms_on(&["Query"], name, &given);
        match answer {
            Answer::Yes | Answer::Notes(_) => {}
            Answer::Refuses(why) => self.refusal(why, format!("->{name}() of a query")),
            Answer::No => {
                let scope = name
                    .split_at_checked(1)
                    .map_or(String::new(), |(first, rest)| {
                        format!("scope{}{rest}", first.to_uppercase())
                    });
                if self.known.methods.contains(&scope)
                    || !self.knows(name) && self.known.methods.contains(name)
                {
                    self.why(
                        Whose::Helper,
                        format!("the scope {name} of {}", short(class)),
                    );
                } else if facts.helper(&format!("{name}()")) {
                    // Of what a helper of the project gives in the place of a query.
                    return K::Unknown;
                } else if name_of_columns(name) == given.len() && !given.is_empty() {
                    // `->whereCode($code)`: whether the table has the column is of the run.
                    return query;
                } else {
                    self.why(Whose::Translator, format!("->{name}() of a query"));
                }
                return K::Unknown;
            }
        }
        match name {
            "get" | "all" | "findMany" | "hydrate" | "cursor" | "lazy" | "createMany" => {
                K::list(K::model(class))
            }
            "first" | "firstOrFail" | "sole" | "create" | "firstOrCreate" | "updateOrCreate"
            | "firstOrNew" | "make" | "forceCreate" | "save" | "firstWhere" | "latestOfMany" => {
                K::model(class)
            }
            "find" | "findOrFail" => {
                if let Some(K::Array(..) | K::List(_)) = given.first() {
                    K::list(K::model(class))
                } else {
                    K::model(class)
                }
            }
            "count" | "update" | "delete" | "insert" | "increment" | "decrement"
            | "forceDelete" => K::Int,
            "exists" | "doesntExist" => K::Bool,
            "pluck" => K::list(K::Plain),
            "value" => given
                .first()
                .and_then(Kind::text)
                .map_or(K::Unknown, |column| {
                    if class.is_empty() {
                        K::Plain
                    } else {
                        self.column(class, column)
                    }
                }),
            "sum" | "max" | "min" | "avg" => K::Plain,
            "toSql" => K::Text(None),
            "paginate" | "simplePaginate" | "cursorPaginate" => K::list(K::model(class)),
            "tap" | "when" | "unless" => {
                functions(self, &query);
                query
            }
            "each" | "chunk" | "map" | "chunkById" => {
                let of = if name == "chunk" || name == "chunkById" {
                    K::list(K::model(class))
                } else {
                    K::model(class)
                };
                functions(self, &of);
                K::list(K::Unknown)
            }
            "whereHas" | "whereDoesntHave" | "has" | "with" | "withCount" | "orWhereHas"
            | "withWhereHas" => {
                let related = given.first().and_then(Kind::text).and_then(|name| {
                    facts
                        .related
                        .get(&(class.to_owned(), name.to_owned()))
                        .cloned()
                });
                functions(self, &K::Query(related.unwrap_or_default()));
                query
            }
            _ => {
                let _ = args;
                functions(self, &query);
                query
            }
        }
    }

    fn factory(&mut self, class: &str, many: bool, name: &str, given: Vec<Kind>) -> Kind {
        let facts = self.facts();
        let same = K::Factory(class.to_owned(), many);
        let made = if many {
            K::list(K::model(class))
        } else {
            K::model(class)
        };
        let mut all = vec![same.clone()];
        all.extend(given.iter().cloned());
        if let Some(source) = facts
            .factory_methods
            .get(&(class.to_owned(), name.to_owned()))
        {
            let gives = self.source(
                &format!("the factory of {}, ->{name}()", short(class)),
                source,
                all,
            );
            // A method of its own may give what it made.
            if name != "create" {
                return match gives {
                    K::Unknown if source.contains("return $factory") => same,
                    gives => gives,
                };
            }
        }
        match name {
            "create" | "createOne" | "createQuietly" | "createMany" | "make" | "makeOne" => {
                if name.starts_with("create") && name != "createQuietly" {
                    self.writes(class, &["saving", "creating", "created", "saved"]);
                }
                let configured = facts
                    .factory_methods
                    .get(&(class.to_owned(), "configure".into()));
                if let Some(source) = configured {
                    self.source(
                        &format!("the factory of {}, ->configure()", short(class)),
                        source,
                        vec![same.clone()],
                    );
                }
                return match name {
                    "createOne" | "makeOne" => K::model(class),
                    "createMany" => K::list(K::model(class)),
                    _ => made,
                };
            }
            "count" | "times" | "forEachSequence" => return K::Factory(class.to_owned(), true),
            "raw" => return K::any(),
            "newModel" => return K::model(class),
            "afterCreating" | "afterMaking" => {
                for function in &given {
                    self.maybe(|walk| walk.invoke(function, vec![K::model(class)]));
                }
            }
            "state" | "sequence" | "set" => self.run_functions(&given, K::any()),
            _ => {}
        }
        if facts
            .models
            .get(class)
            .is_some_and(|model| model.states.iter().any(|state| state == name))
        {
            return same;
        }
        match self.arms_on(&["Factory"], name, &given) {
            Answer::Yes | Answer::Notes(_) => {}
            Answer::Refuses(why) => self.refusal(why, format!("->{name}() of a factory")),
            Answer::No => {
                let related = ["has", "for"]
                    .iter()
                    .filter_map(|start| name.strip_prefix(start))
                    .any(|rest| {
                        let relation = rest
                            .chars()
                            .next()
                            .map(|first| {
                                first.to_lowercase().collect::<String>() + &rest[first.len_utf8()..]
                            })
                            .unwrap_or_default();
                        facts.related.contains_key(&(class.to_owned(), relation))
                    });
                if related || self.known.methods.contains(name) {
                    self.why(
                        Whose::Translator,
                        format!("->{name}() of the factory of {}", short(class)),
                    );
                } else {
                    self.why(Whose::Translator, format!("->{name}() of a factory"));
                }
            }
        }
        same
    }

    // --- Methods ----------------------------------------------------------------------------

    fn method(&mut self, object: &Expr, name: &str, args: &[Expr]) -> Kind {
        let target = self.eval(object);
        if let [Expr::Call(all, none)] = args
            && all == "..."
            && none.is_empty()
        {
            return K::Unknown;
        }
        if let K::Expectation(of) = &target {
            return self.expectation(of, name, args);
        }
        let given = match &target {
            K::Written(at) => {
                let class = language::declared(*at);
                match class.methods.iter().find(|(own, ..)| own == name) {
                    Some((_, _, method)) => self.given(&method.params, args),
                    None => self.eval_all(args),
                }
            }
            K::Object(class) => match self.written(class).and_then(|class| {
                class
                    .methods
                    .iter()
                    .find(|(own, ..)| own == name)
                    .map(|(.., method)| method.params.clone())
            }) {
                Some(params) => self.given(&params, args),
                None => self.eval_all(args),
            },
            _ => self.eval_all(args),
        };
        self.called(&target, name, given, args)
    }

    fn expectation(&mut self, of: &Kind, name: &str, args: &[Expr]) -> Kind {
        let same = K::Expectation(Box::new(of.clone()));
        match name {
            "and" => K::Expectation(Box::new(args.first().map_or(K::Null, |arg| self.eval(arg)))),
            "not" | "dd" | "dump" => same,
            "each" | "sequence" => {
                let given = self.eval_all(args);
                for function in &given {
                    self.invoke(
                        function,
                        vec![K::Expectation(Box::new(of.item())), K::Plain],
                    );
                }
                same
            }
            "toThrow" => {
                self.eval_all(args);
                self.invoke(of, Vec::new());
                same
            }
            "scoped" | "when" | "unless" | "tap" | "pipe" => {
                let given = self.eval_all(args);
                for function in &given {
                    self.invoke(function, vec![same.clone()]);
                }
                same
            }
            "json" => K::Expectation(Box::new(K::any())),
            _ if self.known.shared.expectations.contains(name) => {
                self.eval_all(args);
                same
            }
            _ if name.starts_with("to") => {
                self.eval_all(args);
                if matches!(
                    name,
                    "toExtend"
                        | "toUse"
                        | "toOnlyUse"
                        | "toOnlyBeUsedIn"
                        | "toBeUsed"
                        | "toBeUsedIn"
                        | "toUseStrictTypes"
                        | "toBeFinal"
                        | "toBeClasses"
                        | "toImplement"
                        | "toHaveSuffix"
                        | "toHavePrefix"
                        | "toUseTrait"
                        | "toBeEnums"
                ) {
                    self.why(Whose::Php, "expect()->toUse(), of the architecture");
                } else if !self.knows(name) && !self.writes_check(name) {
                    self.why(Whose::Translator, format!("expect()->{name}()"));
                }
                same
            }
            _ => {
                let given = self.eval_all(args);
                let kind = self.called(of, name, given, args);
                K::Expectation(Box::new(kind))
            }
        }
    }

    /// Whether the translation writes this check itself, with other steps. What the evaluator runs in PHP, as a method
    /// of the class of the tests, isn't written by it.
    fn writes_check(&self, name: &str) -> bool {
        self.own.is_empty() && self.known.written.contains(name)
    }

    /// Whether the evaluator has a method of this name of any value.
    fn knows(&self, name: &str) -> bool {
        self.known.index.contains_key(&(Of::Method as u8, name))
            || self.known.natives.contains(name)
    }

    fn method_written(
        &mut self,
        class: &language::Class,
        name: &str,
        method: &Closure,
        this: Option<Kind>,
        given: Vec<Kind>,
    ) -> Kind {
        // What an inherited one gives may be the object that it is asked of.
        let key = format!("{}->{name} {this:?} {given:?}", class.name);
        if let Some(kind) = self.walked(&key) {
            return kind;
        }
        self.walks(&key, K::Unknown);
        let outside = std::mem::take(&mut self.locals);
        self.locals
            .extend(this.map(|this| ("this".to_owned(), this)));
        self.own.push(class.name.clone());
        let kind = self.body(method, given);
        self.own.pop();
        self.locals = outside;
        self.walks(&key, kind.clone());
        kind
    }

    fn called(&mut self, target: &Kind, name: &str, given: Vec<Kind>, args: &[Expr]) -> Kind {
        let facts = self.facts();
        if name.is_empty() {
            self.run_functions(&given, K::Unknown);
            self.why(Whose::Unknown, "a method whose name only a run says");
            return K::Unknown;
        }
        match target {
            K::Unknown | K::Plain => {
                self.run_functions(&given, K::Unknown);
                if self.known.methods.contains(name) && !self.knows(name) {
                    self.why(
                        Whose::Unknown,
                        format!("->{name}() of the application, of a value that only a run says"),
                    );
                } else if !self.knows(name) {
                    self.why(
                        Whose::Unknown,
                        format!("->{name}() of a value that only a run says"),
                    );
                } else {
                    self.why(
                        Whose::Unknown,
                        format!(
                            "->{name}(), which the evaluator has, of a value that only a run says"
                        ),
                    );
                }
                K::Unknown
            }
            K::Foreign => {
                self.run_functions(&given, K::Unknown);
                // A method of a collection, of a query or of a text says nothing of this one.
                let of_object = self.table(Of::Method, name, &given, &|table, arm| {
                    arm.class.is_some() || is_of_object(table, arm)
                });
                let by_name = [Of::Static, Of::Function]
                    .iter()
                    .any(|sort| self.known.index.contains_key(&(*sort as u8, name)));
                match of_object {
                    Answer::Yes | Answer::Notes(_) => {}
                    _ if by_name || self.known.natives.contains(name) => {}
                    _ if self.known.methods.contains(name) => self.why(
                        Whose::Unknown,
                        format!("->{name}() of the application, of a value that only a run says"),
                    ),
                    _ if self.knows(name) => self.why(
                        Whose::Unknown,
                        format!("->{name}() of an object of Laravel, which the evaluator has of other values"),
                    ),
                    _ => self.why(
                        Whose::Translator,
                        format!("->{name}() of an object of Laravel"),
                    ),
                }
                K::Foreign
            }
            K::Travel => {
                match self.arms_on(&["Travel"], name, &given) {
                    Answer::Yes | Answer::Notes(_) => {}
                    _ => self.why(Whose::Translator, format!("$this->travel()->{name}()")),
                }
                K::Null
            }
            K::Closure(_) | K::Choice(_) if matches!(name, "bindTo" | "bind") => target.clone(),
            K::Closure(_) | K::Choice(_) if matches!(name, "call" | "__invoke") => {
                self.invoke(target, given)
            }
            K::Null | K::Bool | K::Float | K::Closure(_) | K::Choice(_) => K::Unknown,
            // What a connection does, `DB` does on it.
            K::Object(class) if class == "Illuminate\\Database\\Connection" => {
                // Its name and its PDO are of the connection alone.
                let own = self.table(Of::Method, name, &given, &|table, arm| {
                    table == "connections::method"
                        && arm.class.as_ref().is_some_and(|own| own.contains(class))
                });
                if matches!(own, Answer::Yes) {
                    return K::Unknown;
                }
                self.statics("DB", name, args)
            }
            K::Case => self.of_case(name, given, args),
            K::Double => self.of_double(name, &given),
            K::Model(class) => self.of_model(class, name, given, args),
            K::Query(class) => self.query(class, name, given, args),
            K::Factory(class, many) => self.factory(class, *many, name, given),
            K::Written(at) => {
                let class = language::declared(*at);
                match class.methods.iter().find(|(own, ..)| own == name) {
                    Some((_, _, method)) => {
                        self.method_written(&class, name, method, Some(target.clone()), given)
                    }
                    None => self.inherited(&class, target, name, given),
                }
            }
            K::Object(class) => self.of_object(class, target, name, given),
            K::Expectation(_) => target.clone(),
            K::Response => {
                self.run_functions(&given, K::Unknown);
                if !self.known.natives.contains(name) {
                    match self.table(Of::Method, name, &given, &|table, arm| {
                        arm.on == Some("Response")
                            || table == "facades::response"
                            || table.starts_with("mcp::")
                            || table == "backend::json_api_assert"
                    }) {
                        Answer::Yes | Answer::Notes(_) => {}
                        Answer::Refuses(why) => {
                            self.refusal(why, format!("->{name}() of a response"))
                        }
                        Answer::No => {
                            self.why(Whose::Translator, format!("->{name}() of a response"))
                        }
                    }
                }
                match name {
                    "json" | "original" | "headers" => K::Unknown,
                    "collect" => K::list(K::Unknown),
                    "getContent" | "content" | "streamedContent" | "getStatusCode" | "status" => {
                        K::Plain
                    }
                    _ => K::Response,
                }
            }
            K::JsonApi => self.request(name, &given).unwrap_or(K::JsonApi),
            K::Enum(class) => {
                if let Some(source) = facts.model_methods.get(&(class.clone(), name.to_owned())) {
                    return self.source(
                        &format!("{}->{name}()", short(class)),
                        source,
                        [vec![target.clone()], given].concat(),
                    );
                }
                if facts
                    .enum_methods
                    .contains(&(class.clone(), name.to_owned()))
                    || facts.helper(&format!("{}->{name}", short(class)))
                {
                    return self.returned_by(class, name);
                }
                self.why(Whose::Translator, format!("->{name}() of an enum"));
                K::Unknown
            }
            K::Int | K::Text(_) | K::Date => {
                self.of_table(&["Text"], "a date or a text", target, name, given)
            }
            K::Array(..) | K::List(_) => self.of_list(target, name, given),
            // `fake()->unique()`, which the evaluator has beside the values that it makes.
            K::Faker if matches!(name, "unique" | "optional") => K::Faker,
            K::Faker => self.of_table(&["Faker"], "the faker", target, name, given),
            K::Disk => self.of_table(&["Disk"], "a disk", target, name, given),
            // The evaluator has it as an array with one key.
            K::Config if name == "set" => {
                self.configured();
                K::Null
            }
            K::Config => self.of_table(
                &["Config", "List"],
                "the configuration",
                target,
                name,
                given,
            ),
        }
    }

    fn of_table(
        &mut self,
        on: &[&str],
        what: &str,
        target: &Kind,
        name: &str,
        given: Vec<Kind>,
    ) -> Kind {
        // It is written in both ways.
        let name = if name.eq_ignore_ascii_case("toISOString") {
            "toISOString"
        } else {
            name
        };
        match self.arms_on(on, name, &given) {
            Answer::Yes | Answer::Notes(_) => {}
            Answer::Refuses(why) => self.refusal(why, format!("->{name}() of {what}")),
            Answer::No => match self.table(Of::Method, name, &given, &|table, arm| {
                arm.on.is_none()
                    && (self.is_open(table)
                        || matches!(table, "backend::method" | "backend::uri_method"))
                    || table.starts_with("language::of_")
            }) {
                Answer::Yes | Answer::Notes(_) => {}
                _ => self.why(Whose::Translator, format!("->{name}() of {what}")),
            },
        }
        match target {
            K::Date
                if name.starts_with("to") && !matches!(name, "toImmutable" | "toMutable")
                    || matches!(
                        name,
                        "format" | "translatedFormat" | "isoFormat" | "diffForHumans"
                    ) =>
            {
                K::Text(None)
            }
            K::Date
                if name.starts_with("is")
                    || name.starts_with("diffIn")
                    || matches!(
                        name,
                        "eq" | "gt"
                            | "lt"
                            | "gte"
                            | "lte"
                            | "equalTo"
                            | "getTimestamp"
                            | "timestamp"
                    ) =>
            {
                K::Plain
            }
            K::Date => K::Date,
            K::Disk if matches!(name, "allFiles" | "files" | "directories") => K::any(),
            K::Faker if name.starts_with("dateTime") => K::Date,
            _ => K::Plain,
        }
    }

    fn of_list(&mut self, target: &Kind, name: &str, given: Vec<Kind>) -> Kind {
        let item = target.item();
        let mut answers = K::Unknown;
        if let (
            "map" | "flatMap" | "each" | "filter" | "mapWithKeys" | "transform",
            Some(function @ K::Text(Some(_))),
        ) = (name, given.first())
        {
            answers = self.named(function, Some(vec![item.clone()]));
        }
        for function in given.iter().filter(|kind| matches!(kind, K::Closure(_))) {
            answers = self.invoke(
                function,
                vec![
                    item.clone(),
                    if name == "sort" {
                        item.clone()
                    } else {
                        K::Plain
                    },
                ],
            );
        }
        match self.arms_on(&["List"], name, &given) {
            Answer::Yes | Answer::Notes(_) => {}
            Answer::Refuses(why) => self.refusal(why, format!("->{name}() of a collection")),
            Answer::No => match self.table(Of::Method, name, &given, &|table, arm| {
                arm.on.is_none() && self.is_open(table) || table == "language::of_collection"
            }) {
                Answer::Yes | Answer::Notes(_) => {}
                // What is a collection for the facts may be a query or a page.
                _ if self.decides("models::query_method", name, &given) => {}
                _ => self.why(Whose::Translator, format!("->{name}() of a collection")),
            },
        }
        match name {
            "first" | "firstWhere" | "last" | "sole" | "find" | "firstOrFail" | "pop" | "shift"
            | "random" => item,
            "get" => match (given.first().and_then(Kind::text), target) {
                (Some(key), K::Array(..)) => self.entry(target, key),
                _ => item,
            },
            "map" | "flatMap" | "mapWithKeys" => K::list(answers),
            "pluck" => match (&item, given.first().and_then(Kind::text)) {
                (K::Model(class), Some(column)) => K::list(self.column(class, column)),
                _ => K::list(K::Unknown),
            },
            "all" | "toArray" => K::array(item),
            "count" | "sum" | "avg" | "max" | "min" | "search" => K::Plain,
            "contains" | "isEmpty" | "isNotEmpty" | "every" | "has" | "doesntContain" | "some" => {
                K::Bool
            }
            "implode" | "join" | "toJson" => K::Text(None),
            "groupBy" | "chunk" | "partition" => K::list(K::list(item)),
            "keys" => K::list(K::Plain),
            "reduce" => K::Unknown,
            _ => K::list(item),
        }
    }

    fn of_model(&mut self, class: &str, name: &str, given: Vec<Kind>, args: &[Expr]) -> Kind {
        let facts = self.facts();
        let target = K::Model(class.to_owned());
        let key = (class.to_owned(), name.to_owned());
        if self.asks(&format!("{}->{name}", short(class))) {
            return match facts.related.get(&key) {
                Some(related) => K::Query(related.clone()),
                None => match facts.model_methods.get(&key) {
                    Some(source) => self.given_in_php(|walk| {
                        walk.source(
                            &format!("{}->{name}()", short(class)),
                            source,
                            [vec![target], given].concat(),
                        )
                    }),
                    None => self.returned_by(class, name),
                },
            };
        }
        match name {
            "save" | "update" | "fill" | "forceFill" | "saveOrFail" | "updateOrFail" | "push"
            | "touch" => self.writes(class, &["saving", "updating", "updated", "saved"]),
            "delete" | "forceDelete" => self.writes(class, &["deleting", "deleted"]),
            "restore" => self.writes(class, &["restoring", "restored"]),
            _ => {}
        }
        if let Some(source) = facts.model_methods.get(&key) {
            self.own.push(class.to_owned());
            let kind = self.source(
                &format!("{}->{name}()", short(class)),
                source,
                [vec![target], given].concat(),
            );
            self.own.pop();
            return kind;
        }
        if let Some(related) = facts.related.get(&key) {
            return K::Query(related.clone());
        }
        if self.keeps_no_cache(class, name) {
            return K::Query(class.to_owned());
        }
        self.run_functions(&given, target.clone());
        let answer = self.table(Of::Method, name, &given, &|table, arm| match arm.on {
            Some("Model" | "Object") => true,
            None => self.is_open(table) || table == "events::method",
            Some(_) => false,
        });
        match answer {
            Answer::Yes | Answer::Notes(_) => {}
            Answer::Refuses(why) => self.refusal(why, format!("->{name}() of a model")),
            Answer::No if matches!(name, "refresh" | "save" | "update" | "fill" | "forceFill") => {}
            Answer::No if self.known.methods.contains(name) => {
                self.why(Whose::Helper, format!("{}->{name}()", short(class)))
            }
            // A method that the model gives to a query.
            Answer::No if self.decides("models::query_method", name, &given) => {
                return self.query(class, name, given, args);
            }
            Answer::No if facts.dynamic_relations.contains(name) => {
                self.why(Whose::Helper, format!("{}->{name}()", short(class)))
            }
            Answer::No => self.why(Whose::Translator, format!("->{name}() of a model")),
        }
        match name {
            "refresh" | "fresh" | "fill" | "forceFill" | "load" | "loadMissing" | "replicate"
            | "setAttribute" | "setRelation" | "loadCount" | "syncRoles" | "assignRole"
            | "givePermissionTo" | "makeVisible" | "makeHidden" | "unsetRelation"
            | "withoutRelations" => target,
            "getKey" | "getRouteKey" | "getMorphClass" | "getTable" => K::Text(None),
            "toArray" | "getAttributes" | "only" | "getChanges" | "attributesToArray" => K::any(),
            "getAttribute" | "getOriginal" | "getRelation" => given
                .first()
                .and_then(Kind::text)
                .map_or(K::Unknown, |column| self.column(class, column)),
            "is" | "isNot" | "save" | "update" | "delete" | "exists" | "wasChanged" | "isDirty"
            | "trashed" | "hasRole" | "can" | "relationLoaded" => K::Bool,
            "newQuery" | "notifications" | "tokens" => K::Query(String::new()),
            _ => K::Unknown,
        }
    }

    fn of_object(&mut self, class: &str, target: &Kind, name: &str, given: Vec<Kind>) -> Kind {
        let facts = self.facts();
        if self.asks(&format!("{}->{name}", short(class))) {
            self.run_functions(&given, K::Unknown);
            return match self.returned_by(class, name) {
                K::Unknown if !facts.is_app(class) => given_by_laravel(target, name),
                kind => kind,
            };
        }
        if facts.seeders.contains_key(class) {
            match name {
                "run" | "__invoke" if given.is_empty() => {
                    self.seeder(class);
                    return K::Null;
                }
                "call" | "callSilent" | "callWith" | "callOnce" => {
                    self.seeds(given.first());
                    return K::Null;
                }
                "setCommand" | "setContainer" => return target.clone(),
                _ => {}
            }
        }
        if let Some(written) = self.written(class) {
            return match written.methods.iter().find(|(own, ..)| own == name) {
                Some((_, _, method)) => {
                    self.method_written(&written, name, method, Some(target.clone()), given)
                }
                None => self.inherited(&written, target, name, given),
            };
        }
        if let Some(source) = facts
            .observer_methods
            .get(&(class.to_owned(), name.to_owned()))
        {
            return self.source(
                &format!("{}->{name}()", short(class)),
                source,
                [vec![target.clone()], given].concat(),
            );
        }
        if class == "Illuminate\\Foundation\\Application" {
            return match name {
                // `app()->call([$job, 'handle'])`
                "call" => match given.first() {
                    Some(K::Array(entries, _)) if entries.len() == 2 => {
                        let (of, method) = (
                            entries[0].1.clone(),
                            entries[1].1.text().unwrap_or_default().to_owned(),
                        );
                        let of = match of.text() {
                            Some(class) => self.resolve(class),
                            None => of,
                        };
                        self.called(&of, &method, Vec::new(), &[])
                    }
                    Some(function @ K::Closure(_)) => self.invoke(function, Vec::new()),
                    _ => K::Unknown,
                },
                // The container makes it with what the application gives each service.
                "build" if matches!(given.first(), Some(K::Text(Some(class))) if facts.is_app(class)) => {
                    match given[0].text().map(str::to_owned) {
                        Some(class) => self.resolve(&class),
                        None => K::Unknown,
                    }
                }
                "make" | "makeWith" | "get" => match given
                    .first()
                    .and_then(|class| class.text().map(str::to_owned))
                {
                    Some(class) => self.resolve(&class),
                    None => K::Unknown,
                },
                "instance" | "bind" | "singleton" | "scoped" | "extend" => {
                    if let (Some(class), Some(double)) =
                        (given.first().and_then(Kind::text), given.get(1))
                    {
                        let double = match double {
                            K::Closure(_) => K::Double,
                            double => double.clone(),
                        };
                        self.bound
                            .insert(class.trim_start_matches('\\').to_owned(), double.clone());
                        self.taken(class.to_owned());
                        return double;
                    }
                    K::Unknown
                }
                _ => {
                    self.framework(class, target, name, &given);
                    K::Unknown
                }
            };
        }
        if facts.jobs.contains(class) {
            match name {
                "handle"
                | "failed"
                | "withFakeQueueInteractions"
                | "middleware"
                | "backoff"
                | "uniqueId"
                | "retryUntil"
                | "tags" => {
                    self.job(class);
                    return if name == "withFakeQueueInteractions" {
                        target.clone()
                    } else {
                        K::Unknown
                    };
                }
                _ => {}
            }
        }
        if let Some(data) = facts.data.get(class) {
            if let Some(source) = data.methods.get(name) {
                let given = [vec![target.clone()], given].concat();
                return self.source(&format!("{}->{name}()", short(class)), source, given);
            }
            if name == "toArray" && data.own_array {
                self.why(Whose::Class, format!("{}->toArray()", short(class)));
                return K::any();
            }
            if self.decides("laravel_data::method", name, &given) {
                if name != "all" && !self.is_all_data(class, &mut Vec::new()) {
                    self.why(
                        Whose::Unknown,
                        format!("->{name}() of {}, which has more than data", short(class)),
                    );
                }
                return if name == "toJson" {
                    K::Text(None)
                } else {
                    K::any()
                };
            }
        }
        if facts.data_classes.contains(class) && !self.known.methods.contains(name) {
            return self.framework(class, target, name, &given);
        }
        if facts.exceptions.contains_key(class) && name.starts_with("get") {
            return K::Unknown;
        }
        if facts.is_app(class) {
            self.run_functions(&given, K::Unknown);
            if facts.seeders.contains_key(class) && matches!(name, "run" | "__invoke" | "call") {
                return K::Null;
            }
            let has = self.table(Of::Method, name, &given, &|table, arm| {
                arm.on.is_none() && self.is_open(table)
            });
            // Of a mailable or a notification, what Laravel's own class has.
            let of_laravel =
                facts.ancestors.contains_key(class) && !self.known.methods.contains(name);
            if !(of_laravel && matches!(has, Answer::Yes)) {
                self.why(Whose::Class, format!("{}->{name}()", short(class)));
            }
            return self.returned_by(class, name);
        }
        self.framework(class, target, name, &given)
    }

    /// A method of an object of Laravel, of PHP or of a package.
    fn framework(&mut self, class: &str, target: &Kind, name: &str, given: &[Kind]) -> Kind {
        self.run_functions(given, K::Unknown);
        // The evaluator has these before the arms: any other method is one of what the command expects.
        if short(class) == "PendingCommand" && matches!(name, "run" | "execute") {
            return K::Unknown;
        }
        // `UploadedFile::fake()->image()`
        if short(class) == "UploadedFile"
            && (self.decides("steps::factory", name, given)
                || matches!(
                    self.table(Of::Static, name, given, &|_, arm| arm
                        .class
                        .as_ref()
                        .is_some_and(|classes| classes.contains("UploadedFile"))),
                    Answer::Yes
                ))
        {
            return target.clone();
        }
        let answer = self.table(Of::Method, name, given, &|table, arm| match &arm.class {
            Some(classes) => classes.contains(class) || classes.contains(short(class)),
            None if table == "steps::command" => short(class) == "PendingCommand",
            None => {
                is_of_object(table, arm)
                    || arm.on == Some("HttpRequest") && class.ends_with("Client\\Request")
            }
        });
        let answer = match answer {
            // What a text of `str()` has no answer for, `Str::name()` has.
            Answer::No if class == "Illuminate\\Support\\Stringable" => {
                let whole = [&[K::Text(None)], given].concat();
                self.table(Of::Static, name, &whole, &|_, arm| {
                    arm.class
                        .as_ref()
                        .is_some_and(|classes| classes.contains("Str"))
                })
            }
            answer => answer,
        };
        match answer {
            Answer::Yes | Answer::Notes(_) => {}
            Answer::Refuses(why) => self.refusal(why, format!("->{name}() of {}", short(class))),
            // `auth()`: the functions that answer for it take only the name.
            Answer::No
                if class.is_empty()
                    || !class.contains('\\')
                        && self.known.index.contains_key(&(Of::Function as u8, name)) => {}
            Answer::No if is_about_php(class) => {
                self.why(Whose::Php, format!("->{name}() of {}", short(class)))
            }
            // An object that the application gives by a name of its own, as `resolve()` has it.
            Answer::No if class.contains('-') && !class.contains('\\') => {
                self.why(Whose::Class, format!("{class}->{name}()"))
            }
            Answer::No => self.why(Whose::Translator, format!("->{name}() of {}", short(class))),
        }
        match class {
            "Laravel\\Mcp\\Server\\Testing\\PendingTestResponse" => {
                K::Object("Laravel\\Mcp\\Server\\Testing\\TestResponse".into())
            }
            "Illuminate\\Support\\Stringable" => target.clone(),
            "Illuminate\\Database\\Connection" if name == "table" => K::Query(String::new()),
            "Illuminate\\Database\\Schema\\Blueprint" => target.clone(),
            _ => given_by_laravel(target, name),
        }
    }

    /// Whether a class or one that it extends has a method of an object by this name.
    fn has_method(&self, class: &language::Class, name: &str) -> bool {
        let own = class.methods.iter().find(|(own, ..)| own == name);
        own.map_or_else(
            || {
                let parents = class
                    .parents
                    .iter()
                    .filter_map(|parent| self.written(parent));
                parents
                    .into_iter()
                    .any(|parent| self.has_method(&parent, name))
            },
            |(_, shared, _)| !shared,
        )
    }

    /// Whether the evaluator makes an array of a data object whatever it holds: a cast that only PHP has, a model or an
    /// object of another class stops it.
    fn is_all_data(&self, class: &str, seen: &mut Vec<String>) -> bool {
        if seen.iter().any(|known| known == class) {
            return true;
        }
        seen.push(class.to_owned());
        let Some(data) = self.facts().data.get(class) else {
            return false;
        };
        let plain = |kind: &str| {
            matches!(
                kind,
                "int" | "float" | "string" | "bool" | "true" | "false" | "null"
            )
        };
        data.properties.values().all(|(types, of_items)| {
            types.iter().all(|kind| match kind.as_str() {
                kind if plain(kind) => true,
                "array" => of_items.is_empty() || self.is_all_data(of_items, seen),
                kind => {
                    matches!(self.instance(kind), K::Enum(_) | K::Date)
                        || self.is_all_data(kind, seen)
                }
            })
        })
    }

    /// Whether it is a factory of requests of the package that has them.
    fn makes_requests(&self, class: &str) -> bool {
        self.written(class).is_some_and(|written| {
            written
                .parents
                .iter()
                .any(|parent| short(parent) == "RequestFactory" || self.makes_requests(parent))
        })
    }

    /// The factory that the evaluator takes for `Request::factory()`, which the package gives to every request: the one
    /// that the request names, or that of the tests with its name, the nearest to their root.
    fn factory_of_request(&self, class: &str) -> Option<String> {
        let facts = self.facts();
        let class = class.trim_start_matches('\\');
        if self.written(class).is_some()
            || facts.models.contains_key(class)
            || facts.helper(&format!("{}::factory", short(class)))
        {
            return None;
        }
        if let Some(factory) = facts.request_factories.get(class) {
            return Some(factory.clone());
        }
        let within = class.strip_prefix("App\\Http\\Requests\\").unwrap_or(class);
        [class, within].into_iter().find_map(|own| {
            let own = format!("\\{own}Factory");
            facts
                .test_classes
                .keys()
                .filter(|known| known.ends_with(&own) && self.makes_requests(known))
                .min_by_key(|known| (known.len(), (*known).clone()))
                .cloned()
        })
    }

    /// A method of the class that one of the tests extends.
    fn inherited(
        &mut self,
        class: &language::Class,
        target: &Kind,
        name: &str,
        given: Vec<Kind>,
    ) -> Kind {
        for parent in &class.parents {
            if let Some(parent) = self.written(parent) {
                return match parent.methods.iter().find(|(own, ..)| own == name) {
                    Some((_, _, method)) => {
                        self.method_written(&parent, name, method, Some(target.clone()), given)
                    }
                    None => self.inherited(&parent, target, name, given),
                };
            }
            if self.facts().is_app(parent) {
                self.why(Whose::Helper, format!("{}->{name}()", short(parent)));
                return K::Unknown;
            }
        }
        if self.makes_requests(&class.name) {
            self.run_functions(&given, K::any());
            match name {
                "configure" | "state" | "without" | "afterCreating" => return target.clone(),
                "create" => {
                    for own in ["definition", "files"] {
                        self.called(target, own, Vec::new(), &[]);
                    }
                    return K::any();
                }
                "files" => return K::any(),
                "faker" => return K::Faker,
                _ => {}
            }
        }
        for used in &class.traits {
            if let Some(used) = self.written(used)
                && let Some((_, _, method)) = used.methods.iter().find(|(own, ..)| own == name)
            {
                return self.method_written(&used, name, method, Some(target.clone()), given);
            }
            if self.facts().is_app(used)
                && !self.facts().helper(&format!("{}->{name}", short(used)))
            {
                self.why(Whose::Helper, format!("{}->{name}()", short(used)));
                return K::Unknown;
            }
        }
        self.framework(
            class.parents.first().map_or("", String::as_str),
            target,
            name,
            &given,
        )
    }

    // --- The test case ------------------------------------------------------------------------

    /// What a test puts in the place of a service.
    fn double(&mut self, name: &str, args: &[Expr]) -> Kind {
        let given = self.eval_all(args);
        let class = given
            .first()
            .and_then(|class| class.text().map(str::to_owned));
        // `Mockery::on(fn ($user) => ...)` is asked of what the application gives the double.
        self.run_functions(&given, if name == "on" { K::Unknown } else { K::Double });
        self.tells(name, &given);
        match (name, class) {
            (
                "mock" | "spy" | "partialMock" | "swap" | "instance" | "bind" | "singleton",
                Some(class),
            ) => {
                let double = match given.get(1) {
                    Some(double) if name == "instance" || name == "swap" => double.clone(),
                    _ => K::Double,
                };
                self.bound
                    .insert(class.trim_start_matches('\\').to_owned(), double.clone());
                self.taken(class);
                double
            }
            _ => K::Double,
        }
    }

    /// A method of a double or of what it expects, or one that the test told it to answer.
    fn of_double(&mut self, name: &str, given: &[Kind]) -> Kind {
        self.run_functions(given, K::Unknown);
        self.tells(name, given);
        if ["doubles::of_double", "doubles::of_expectation"]
            .iter()
            .any(|table| self.decides(table, name, given))
        {
            return K::Double;
        }
        if !self.told.contains(name) {
            if self.lenient {
                self.why(
                    Whose::Unknown,
                    format!("->{name}() of a double that wasn't told of it"),
                );
            } else {
                self.why(Whose::Translator, format!("->{name}() of a double"));
            }
        }
        K::Unknown
    }

    /// What a double is told: the methods that it answers, or to answer any.
    fn tells(&mut self, name: &str, given: &[Kind]) {
        match name {
            "shouldReceive" | "shouldNotReceive" | "allows" | "expects" => {
                for asked in given {
                    let names: Vec<Option<String>> = match asked {
                        K::Text(Some(name)) => vec![Some(name.clone())],
                        // `['name' => $answer]`
                        K::Array(entries, rest) if **rest == K::Null => {
                            entries.iter().map(|(name, _)| Some(name.clone())).collect()
                        }
                        _ => vec![None],
                    };
                    self.lenient |= names.contains(&None);
                    self.told.extend(names.into_iter().flatten());
                }
            }
            "spy" | "partialMock" | "makePartial" | "shouldIgnoreMissing" => self.lenient = true,
            _ => {}
        }
    }

    /// The application in Rust takes a double only where a helper of the project gives it.
    fn taken(&mut self, class: String) {
        let class = class.trim_start_matches('\\');
        let own = short(class);
        if self.facts().is_app(class)
            && !["bind", "instance", "double"]
                .iter()
                .any(|name| self.facts().helper(&format!("{own}::{name}")))
        {
            self.at(When::Aside, |walk| {
                walk.why(
                    Whose::Helper,
                    format!("a double of {own} in the application"),
                )
            });
        }
    }

    fn request(&mut self, name: &str, given: &[Kind]) -> Option<Kind> {
        let verb = match name {
            "get" | "getJson" => "GET",
            "post" | "postJson" => "POST",
            "put" | "putJson" => "PUT",
            "patch" | "patchJson" => "PATCH",
            "delete" | "deleteJson" => "DELETE",
            "options" | "optionsJson" => "OPTIONS",
            "head" => "HEAD",
            "json" | "call" => given.first()?.text()?,
            _ => return None,
        }
        .to_uppercase();
        self.requested = true;
        let uri = if matches!(name, "json" | "call") {
            given.get(1)
        } else {
            given.first()
        };
        self.route(&verb, uri);
        Some(K::Response)
    }

    fn route(&mut self, verb: &str, uri: Option<&Kind>) {
        let Some(uri) = uri
            .and_then(Kind::path)
            .filter(|uri| *uri != HOLE)
            .map(str::to_owned)
        else {
            self.why(Whose::Unknown, "a request whose address only a run says");
            return;
        };
        let path = uri.split_once("://").map_or(uri.as_str(), |(_, rest)| {
            rest.find('/').map_or("/", |at| &rest[at..])
        });
        let path = path.split(['?', '#']).next().unwrap_or(path);
        let served = self.facts().port.has_route(verb, path);
        if served != Served::Yes && !self.facts().both_lack(verb, path) {
            let shape: Vec<&str> = path
                .split('/')
                .map(|part| {
                    if part.contains(HOLE)
                        || part.chars().any(|c| c.is_ascii_digit()) && !part.starts_with('v')
                    {
                        "{id}"
                    } else {
                        part
                    }
                })
                .collect();
            let whose = if served == Served::No {
                Whose::Port
            } else {
                Whose::Unknown
            };
            self.why(whose, format!("the route {verb} {}", shape.join("/")));
        }
    }

    /// Whether it is an assertion of PHPUnit that the evaluator has: the translation asks `Assert` for it.
    fn asserts(&self, name: &str, given: &[Kind]) -> bool {
        (name.starts_with("assert") || name == "fail")
            && self.decides("steps::assertion", name, given)
    }

    fn of_case(&mut self, name: &str, given: Vec<Kind>, args: &[Expr]) -> Kind {
        let facts = self.facts();
        let mut at = self.class.clone();
        while let Some(class) = at {
            if let Some((_, _, method)) = class.methods.iter().find(|(own, ..)| own == name) {
                return self.method_written(&class, name, method, None, given);
            }
            for used in &class.traits {
                if let Some(used) = self.written(used)
                    && let Some((_, _, method)) = used.methods.iter().find(|(own, ..)| own == name)
                {
                    return self.method_written(&used, name, method, None, given);
                }
            }
            at = class
                .parents
                .first()
                .and_then(|parent| self.written(parent));
        }
        // `uses(ATrait::class)`, of a trait that the file or another one of the tests declares.
        for used in &self.file.uses.clone() {
            if let Some(used) = self.written(used)
                && let Some((_, _, method)) = used.methods.iter().find(|(own, ..)| own == name)
            {
                return self.method_written(&used, name, method, None, given);
            }
        }
        let lineage = self.lineage.clone();
        if ["TestCase"]
            .into_iter()
            .chain(lineage.iter().map(|class| short(class)))
            .any(|class| self.asks(&format!("{class}::{name}")))
        {
            self.run_functions(&given, K::Unknown);
            if name == "artisan" {
                if let Some(line) = given.first() {
                    self.maybe(|walk| walk.command(line));
                }
                return K::Object("Illuminate\\Testing\\PendingCommand".into());
            }
            let own = lineage
                .iter()
                .find(|class| {
                    facts
                        .test_methods
                        .contains_key(&((*class).clone(), name.to_owned()))
                })
                .cloned();
            return match own {
                Some(class) => self.given_in_php(|walk| {
                    walk.method_of_case(&class, name, given)
                        .unwrap_or(K::Unknown)
                }),
                None if self.known.natives.contains(name) => K::Case,
                None => K::Unknown,
            };
        }
        let own = lineage.iter().find(|class| {
            facts
                .test_methods
                .contains_key(&((*class).clone(), name.to_owned()))
        });
        if let Some(class) = own {
            return self
                .method_of_case(&class.clone(), name, given)
                .unwrap_or(K::Unknown);
        }
        if let Some(response) = self.request(name, &given) {
            return response;
        }
        match name {
            "jsonApi" => return K::JsonApi,
            "mock" | "spy" | "partialMock" | "swap" | "instance" => return self.double(name, args),
            "artisan" => {
                if let Some(line) = given.first() {
                    self.command(line);
                }
                return K::Object("Illuminate\\Testing\\PendingCommand".into());
            }
            "seed" => {
                self.seeds(given.first());
                return K::Case;
            }
            "travel" => return K::Travel,
            "travelTo" | "freezeTime" | "travelBack" | "freezeSecond" => {
                self.run_functions(&given, K::Unknown);
                return if name.starts_with("freeze") {
                    K::Date
                } else {
                    K::Foreign
                };
            }
            _ if self.asserts(name, &given)
                || self.writes_check(name)
                || self.known.natives.contains(name)
                || matches!(
                    name,
                    "fail"
                        | "markTestSkipped"
                        | "markTestIncomplete"
                        | "expectException"
                        | "expectExceptionMessage"
                        | "expectNotToPerformAssertions"
                        | "addToAssertionCount"
                        | "beginDatabaseTransaction"
                ) =>
            {
                self.run_functions(&given, K::Unknown);
                return if matches!(name, "actingAs" | "be") {
                    K::Case
                } else {
                    K::Unknown
                };
            }
            _ => {}
        }
        // Another class of the tests has one: the evaluator takes it when there is only one.
        let other = facts
            .test_methods
            .keys()
            .find(|(_, method)| method == name)
            .map(|(class, _)| class.clone());
        if let Some(class) = other {
            return self
                .method_of_case(&class, name, given)
                .unwrap_or(K::Unknown);
        }
        self.run_functions(&given, K::Unknown);
        match self.table(Of::Method, name, &given, &|table, arm| {
            arm.on == Some("Case") || table == "facades::test_case"
        }) {
            Answer::Yes | Answer::Notes(_) => {}
            Answer::Refuses(why) => self.refusal(why, format!("$this->{name}()")),
            Answer::No => self.why(Whose::Translator, format!("$this->{name}()")),
        }
        if name.starts_with("with") || name.starts_with("from") || name.starts_with("acting") {
            K::Case
        } else {
            K::Unknown
        }
    }
}

/// What the translation counts for an assertion of a fake: `assertNotQueued` and `assertQueuedTimes` are of `queued()`.
fn counted_as(facade: &str, name: &str) -> Option<&'static str> {
    let rest = name.strip_prefix("assert")?;
    let gives: &[(&str, &str)] = match facade {
        "Mail" => &[("Sent", "sent"), ("Queued", "queued")],
        "Queue" => &[("Pushed", "pushed")],
        "Bus" => &[("Dispatched", "dispatched")],
        _ => &[],
    };
    gives.iter().find_map(|(action, gives)| {
        let asked = match rest.strip_prefix("Not") {
            Some(rest) => rest == *action,
            None => matches!(rest.strip_prefix(action), Some("" | "Once" | "Times")),
        };
        asked.then_some(*gives)
    })
}

/// Whether an array says each of its items, and none comes from another list: `[...$rows]`.
fn is_told(items: &[(Option<Expr>, Expr, bool)]) -> bool {
    items.iter().all(|(.., spread)| !spread)
}

/// What a method of an object of Laravel gives, by its name.
fn given_by_laravel(target: &Kind, name: &str) -> Kind {
    if ["assert", "expects", "with", "should"]
        .iter()
        .any(|start| name.starts_with(start))
    {
        target.clone()
    } else {
        K::Foreign
    }
}

/// A part of a path that only a run knows.
pub const HOLE: &str = "\u{1}";

/// The tables whose methods are of one kind of object, which an arm of the class gives.
const BESIDES_THE_FIRST: &[&str] = &["language::changing", "language::of_streams"];

const OF_OTHERS: &[&str] = &[
    "backend::uri_method",
    "backend::pivot",
    "models::pivot",
    "models::of_factory",
    "backend::format",
    "facades::response",
    "facades::test_case",
];

/// Whether an arm without a class is of any object, and not of another kind of value.
fn is_of_object(table: &str, arm: &Arm) -> bool {
    arm.on == Some("Object") || arm.on.is_none() && !OF_OTHERS.contains(&table)
}

fn takes(arm: &Arm, args: &[Kind]) -> bool {
    args.len() >= arm.least
        && arm.most.is_none_or(|most| args.len() <= most)
        && arm
            .kinds
            .iter()
            .zip(args)
            .all(|(wanted, given)| match wanted {
                None => true,
                Some(wanted) => {
                    let letters = given.letters();
                    letters.is_empty() || letters.chars().any(|letter| wanted.contains(letter))
                }
            })
}

fn of_json(value: &serde_json::Value) -> Kind {
    match value {
        serde_json::Value::Null => K::Unknown,
        serde_json::Value::Bool(_) => K::Bool,
        serde_json::Value::Number(_) => K::Int,
        serde_json::Value::String(text) => K::Text(Some(text.clone())),
        serde_json::Value::Array(items) if items.is_empty() => K::any(),
        serde_json::Value::Array(items) => K::Array(
            Rc::new(
                items
                    .iter()
                    .enumerate()
                    .map(|(at, item)| (at.to_string(), of_json(item)))
                    .collect(),
            ),
            Box::new(K::Null),
        ),
        serde_json::Value::Object(items) => K::Array(
            Rc::new(
                items
                    .iter()
                    .map(|(key, item)| (key.clone(), of_json(item)))
                    .collect(),
            ),
            Box::new(K::Null),
        ),
    }
}
