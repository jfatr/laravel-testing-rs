//! What is known before a case runs: the facts that `suite rust` writes of the application in PHP (factories.rs and
//! app.rs), the helpers of the project, and the routes, commands and jobs of the application in Rust.
use anyhow::{Context, Result};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use syn::visit::Visit;
use syn::{Expr, Lit};

/// A value of a `static` of the facts.
#[derive(Debug, Clone)]
pub enum Fact {
    Text(String),
    True,
    Many(Vec<Fact>),
    Fields(Vec<(String, Fact)>),
    Other,
}

impl Fact {
    pub fn text(&self) -> &str {
        match self {
            Fact::Text(text) => text,
            _ => "",
        }
    }
    pub fn items(&self) -> &[Fact] {
        match self {
            Fact::Many(items) => items,
            _ => &[],
        }
    }
    pub fn at(&self, at: usize) -> &Fact {
        self.items().get(at).unwrap_or(&Fact::Other)
    }
    fn field(&self, wanted: &str) -> &Fact {
        match self {
            Fact::Fields(fields) => fields
                .iter()
                .find(|(name, _)| name == wanted)
                .map_or(&Fact::Other, |(_, fact)| fact),
            _ => &Fact::Other,
        }
    }
}

fn fact(expr: &Expr) -> Fact {
    match expr {
        Expr::Lit(lit) => match &lit.lit {
            Lit::Str(text) => Fact::Text(text.value()),
            Lit::Bool(is) if is.value => Fact::True,
            _ => Fact::Other,
        },
        Expr::Reference(inner) => fact(&inner.expr),
        Expr::Paren(inner) => fact(&inner.expr),
        Expr::Array(items) => Fact::Many(items.elems.iter().map(fact).collect()),
        Expr::Tuple(items) => Fact::Many(items.elems.iter().map(fact).collect()),
        Expr::Struct(item) => Fact::Fields(
            item.fields
                .iter()
                .map(|field| match &field.member {
                    syn::Member::Named(name) => (name.to_string(), fact(&field.expr)),
                    syn::Member::Unnamed(_) => (String::new(), Fact::Other),
                })
                .collect(),
        ),
        Expr::Call(call) if matches!(&*call.func, Expr::Path(path) if path.path.is_ident("Some")) => {
            call.args.first().map_or(Fact::Other, fact)
        }
        _ => Fact::Other,
    }
}

fn statics(code: &str) -> Result<HashMap<String, Fact>> {
    fn within(items: &[syn::Item], found: &mut HashMap<String, Fact>) {
        for item in items {
            match item {
                syn::Item::Static(item) => {
                    found.insert(item.ident.to_string(), fact(&item.expr));
                }
                syn::Item::Mod(inner) => within(
                    inner.content.as_ref().map_or(&[], |(_, items)| items),
                    found,
                ),
                _ => {}
            }
        }
    }
    let mut found = HashMap::new();
    within(&syn::parse_file(code)?.items, &mut found);
    Ok(found)
}

#[derive(Default, Debug)]
pub struct Model {
    /// The events of the model that something of the application hears: name and place.
    pub events: Vec<(String, String)>,
    pub scopes: Vec<String>,
    pub states: Vec<String>,
}

/// By class and name, what a function says in PHP.
type Sources = HashMap<(String, String), String>;

#[derive(Default)]
pub struct Facts {
    pub models: HashMap<String, Model>,
    /// The models that extend those of the package of roles and permissions.
    pub roles: BTreeSet<String>,
    /// The model that `tenant()` gives.
    pub tenant: Option<String>,
    /// The models whose queries a package keeps in the cache.
    pub cached: HashSet<String>,
    pub casts: HashMap<(String, String), String>,
    pub related: HashMap<(String, String), String>,
    pub one: HashSet<(String, String)>,
    pub accessors: HashSet<(String, String)>,
    /// The enums, and their cases.
    pub enums: HashMap<String, BTreeSet<String>>,
    /// Classes whose constants are known: with what they are called.
    pub constants: HashSet<(String, String)>,
    pub enum_methods: HashSet<(String, String)>,
    pub returns: HashMap<(String, String), String>,
    /// What each method of the application says that it returns.
    pub declared: HashMap<(String, String), String>,
    pub model_methods: Sources,
    pub factory_methods: Sources,
    pub factories: HashMap<String, String>,
    pub scopes: Sources,
    pub test_methods: Sources,
    pub test_cases: HashMap<String, Vec<String>>,
    pub test_properties: HashMap<String, Vec<(String, String)>>,
    pub test_classes: HashMap<String, String>,
    /// The factories that the requests name themselves.
    pub request_factories: HashMap<String, String>,
    pub test_functions: HashMap<String, String>,
    /// `Order::resolveRelationUsing('openLines', ...)`: the names of the relations that no class of a model writes.
    pub dynamic_relations: HashSet<String>,
    pub listeners: Sources,
    pub observers: HashMap<String, (Vec<(String, String)>, String)>,
    pub observer_methods: Sources,
    /// The classes that the listeners make or ask for: the file with the PHP of each, and why the container's has none.
    pub listener_classes: HashMap<String, (String, String)>,
    pub seeders: HashMap<String, String>,
    pub ancestors: HashMap<String, Vec<String>>,
    pub jobs: HashSet<String>,
    pub throwables: HashSet<String>,
    /// The exceptions, and whether the constructor is PHP's.
    pub exceptions: HashMap<String, bool>,
    pub collections: HashSet<String>,
    pub mcp: HashSet<String>,
    pub mcp_servers: HashSet<String>,
    pub data_classes: HashSet<String>,
    /// What the evaluator has of each of them.
    pub data: HashMap<String, Data>,
    pub config: HashSet<String>,
    pub php_constants: Vec<(String, String)>,
    pub routes: HashMap<String, String>,
    /// The verbs and the pattern of each route of the application in PHP; None where Rust can't read it.
    paths: Vec<(HashSet<String>, Option<Regex>)>,
    pub helpers: BTreeSet<String>,
    /// The first part of `Service->method` and `Service::__construct`.
    pub served: HashSet<String>,
    /// The namespaces of the application, from its composer.json.
    pub namespaces: Vec<String>,
    folders: Vec<PathBuf>,
    /// The functions that the application declares.
    pub functions: HashSet<String>,
    /// The commands of the application in PHP: class and signature.
    pub commands: HashMap<String, String>,
    pub port: Port,
}

/// What the application in Rust has.
#[derive(Default)]
pub struct Port {
    routes: Vec<Route>,
    /// The actions of the resources of JSON:API: `.resource::<Order>().action_with_id(Method::POST, "send", send)`.
    actions: Vec<Action>,
    /// What can be written of the resources: `.resource::<Order>().store_with(create)`.
    writes: HashSet<(String, Write)>,
    /// The resources that a function takes to add what it writes: `with_relations(server.resource::<Order>())`.
    handed: HashSet<String>,
    /// The name of a resource in the address, by its type in Rust: more than one where two types have the same name.
    types: HashMap<String, Vec<String>>,
    places: HashSet<String>,
    resources: HashSet<String>,
    pub commands: HashSet<String>,
    /// Those that its packages in Rust bring.
    pub commands_of_packages: HashSet<String>,
    /// Each job: its name and what its documentation names.
    pub jobs: Vec<(String, Vec<String>)>,
}

/// A route: its verb, its address, and whether the source tells for sure that the application has it.
struct Route {
    verb: String,
    at: Vec<String>,
    sure: bool,
}

impl Facts {
    /// Whether the application in PHP has no route for a request either, and both refuse it in the same way: then the
    /// answer is the one that the test expects, and a run doesn't take it for a route that the one in Rust lacks.
    pub fn both_lack(&self, method: &str, path: &str) -> bool {
        const IDS: [&str; 3] = ["7", "a", "00000000-0000-4000-8000-000000000000"];
        let whole = format!("/{}", path.trim_matches('/'));
        // Each part that only a run tells may be an id of another kind.
        let mut paths = vec![String::new()];
        for (at, part) in whole.split(super::walk::HOLE).enumerate() {
            let ids = if at == 0 { &[""][..] } else { &IDS[..] };
            paths = paths
                .iter()
                .flat_map(|path| ids.iter().map(move |id| format!("{path}{id}{part}")))
                .collect();
            if paths.len() > 100 {
                return false;
            }
        }
        let mut others = false;
        for (verbs, pattern) in &self.paths {
            // A run passes over the pattern that Rust can't read too.
            let is_it = pattern
                .as_ref()
                .is_some_and(|pattern| paths.iter().any(|path| pattern.is_match(path)));
            if is_it && verbs.contains(method) {
                return false;
            }
            others |= is_it;
        }
        if others {
            // 405: the address is there for another verb, which the one in Rust has to have as well.
            return ["GET", "POST", "PUT", "PATCH", "DELETE"]
                .iter()
                .any(|verb| self.port.has_route(verb, path) == Served::Yes);
        }
        // 404, unless what isn't known is the name of something that has a route.
        !self.paths.is_empty() && !path.contains(super::walk::HOLE)
    }
}

fn sources(table: Option<&Fact>) -> Sources {
    let mut found = Sources::new();
    for row in table.map_or(&[][..], Fact::items) {
        // The first of a name is the one that the evaluator takes.
        found
            .entry((row.at(0).text().into(), row.at(1).text().into()))
            .or_insert_with(|| row.at(2).text().into());
    }
    found
}

fn pairs(table: Option<&Fact>) -> impl Iterator<Item = (String, String)> + '_ {
    table
        .map_or(&[][..], Fact::items)
        .iter()
        .map(|row| (row.at(0).text().to_owned(), row.at(1).text().to_owned()))
}

fn texts(table: Option<&Fact>) -> HashSet<String> {
    let rows = table.map_or(&[][..], Fact::items).iter();
    rows.map(|row| match row {
        Fact::Text(text) => text.clone(),
        row => row.at(0).text().to_owned(),
    })
    .collect()
}

pub struct Places<'a> {
    /// The folder with factories.rs and app.rs.
    pub facts: &'a Path,
    pub helpers: Option<&'a Path>,
    pub root: &'a Path,
    pub krate: &'a Path,
    /// The source of the packages in Rust that the application is made with and that may have commands.
    pub packages: &'a [PathBuf],
    /// The table of the jobs in Rust, as jobs.rs writes it.
    pub jobs: &'a str,
}

impl Facts {
    pub fn read(places: &Places) -> Result<Self> {
        let read = |name: &str| {
            let path = places.facts.join(name);
            let code =
                fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
            statics(&code).with_context(|| path.display().to_string())
        };
        let (own, app) = std::thread::scope(|scope| {
            let app = scope.spawn(|| read("app.rs"));
            (read("factories.rs"), app.join().expect("app.rs, read"))
        });
        let (own, app) = (own?, app?);
        let mut facts = Facts::default();
        for row in own.get("MODELS").map_or(&[][..], Fact::items) {
            let class = row.field("class").text().to_owned();
            let names = |field: &str| {
                let rows = row.field(field).items().iter();
                rows.map(|row| row.at(0).text().to_owned()).collect()
            };
            facts.models.insert(
                class,
                Model {
                    events: pairs(Some(row.field("events"))).collect(),
                    scopes: names("scopes"),
                    states: names("states"),
                },
            );
        }
        let plain = texts(own.get("CONSTANTS"));
        for row in own.get("ENUMS").map_or(&[][..], Fact::items) {
            let (class, case) = (row.at(0).text().to_owned(), row.at(1).text().to_owned());
            facts.constants.insert((class.clone(), case.clone()));
            if !plain.contains(&class) {
                facts.enums.entry(class).or_default().insert(case);
            }
        }
        facts.casts = sources(app.get("CASTS"));
        facts.related = sources(app.get("RELATED"));
        facts.one = pairs(app.get("ONE")).collect();
        facts.accessors = pairs(app.get("ACCESSORS")).collect();
        facts.enum_methods = pairs(own.get("ENUM_METHODS")).collect();
        facts.returns = sources(own.get("RETURNS"));
        facts.returns.extend(sources(own.get("SERVICE_RETURNS")));
        for (name, kind) in pairs(own.get("LIST_TYPES")).chain(pairs(own.get("CLASS_TYPES"))) {
            if let Some((class, method)) = name.split_once("::") {
                let key = (class.to_owned(), method.to_owned());
                facts.returns.entry(key).or_insert(kind);
            }
        }
        facts.model_methods = sources(own.get("MODEL_METHODS"));
        facts.factory_methods = sources(own.get("FACTORY_METHODS"));
        facts.factories = pairs(own.get("FACTORY_CLASSES")).collect();
        for (class, state) in pairs(app.get("STATES")) {
            if let Some(model) = facts.models.get_mut(&class) {
                model.states.push(state);
            }
        }
        for ((class, state), _) in sources(own.get("STATE_FUNCTIONS")) {
            if let Some(model) = facts.models.get_mut(&class) {
                model.states.push(state);
            }
        }
        facts.scopes = sources(own.get("SCOPES"));
        facts.test_methods = sources(own.get("TEST_METHODS"));
        for row in own.get("TEST_CASES").map_or(&[][..], Fact::items) {
            let class = row.at(0).text().to_owned();
            let classes = row
                .at(1)
                .items()
                .iter()
                .map(|class| class.text().to_owned());
            facts.test_cases.insert(class.clone(), classes.collect());
            facts
                .test_properties
                .insert(class, pairs(Some(row.at(2))).collect());
        }
        facts.test_classes = pairs(own.get("TEST_CLASSES")).collect();
        facts.request_factories = pairs(own.get("REQUEST_FACTORIES")).collect();
        facts.test_functions = pairs(own.get("TEST_FUNCTIONS")).collect();
        facts.listeners = sources(own.get("LISTENERS"));
        for row in own.get("OBSERVERS").map_or(&[][..], Fact::items) {
            let given = pairs(Some(row.at(1))).collect();
            facts
                .observers
                .insert(row.at(0).text().into(), (given, row.at(2).text().into()));
        }
        facts.observer_methods = sources(own.get("OBSERVER_METHODS"));
        for row in own
            .get("LISTENER_CLASSES")
            .map_or(&[][..], Fact::items)
            .iter()
            .filter(|row| !row.at(1).text().is_empty())
        {
            facts.listener_classes.insert(
                row.at(0).text().into(),
                (row.at(1).text().into(), row.at(3).text().into()),
            );
        }
        facts.seeders = pairs(own.get("SEEDERS")).collect();
        for row in own.get("ANCESTORS").map_or(&[][..], Fact::items) {
            let all = row
                .at(1)
                .items()
                .iter()
                .map(|class| class.text().to_owned());
            facts
                .ancestors
                .insert(row.at(0).text().into(), all.collect());
        }
        facts.jobs = texts(own.get("JOBS"));
        facts.throwables = texts(own.get("THROWABLES"));
        for row in own.get("EXCEPTIONS").map_or(&[][..], Fact::items) {
            facts
                .exceptions
                .insert(row.at(0).text().into(), matches!(row.at(2), Fact::True));
        }
        facts.collections = texts(own.get("COLLECTIONS"));
        facts.mcp = texts(own.get("MCP"));
        facts.mcp_servers = own
            .get("MCP_SERVERS")
            .map_or(&[][..], Fact::items)
            .iter()
            .map(|row| row.at(0).text().to_owned())
            .collect();
        facts.data_classes = own
            .get("DATA_CLASSES")
            .map_or(&[][..], Fact::items)
            .iter()
            .map(|row| match row {
                Fact::Fields(fields) => fields.first().map_or("", |(_, name)| name.text()).into(),
                row => row.at(0).text().into(),
            })
            .collect();
        for row in own.get("DATA_CLASSES").map_or(&[][..], Fact::items) {
            let property = |row: &Fact| {
                let types = row.at(1).items().iter();
                let of_items = row.at(5).at(2).text().to_owned();
                let types = types.map(|kind| kind.text().trim_start_matches('?').to_owned());
                (row.at(0).text().to_owned(), (types.collect(), of_items))
            };
            facts.data.insert(
                row.field("name").text().to_owned(),
                Data {
                    lacks: !row.field("gap").text().is_empty()
                        && !matches!(row.field("from_array"), Fact::True),
                    own_array: !row.field("array").text().is_empty(),
                    methods: pairs(Some(row.field("methods"))).collect(),
                    properties: row
                        .field("properties")
                        .items()
                        .iter()
                        .map(property)
                        .collect(),
                },
            );
        }
        facts.roles = pairs(app.get("ROLES"))
            .flat_map(|(permission, role)| [permission, role])
            .collect();
        facts.tenant = match app.get("TENANCY").map_or(&[][..], Fact::items) {
            [Fact::Fields(fields), ..] => fields
                .iter()
                .find(|(name, _)| name == "model")
                .map(|(_, model)| model.text().to_owned()),
            _ => None,
        };
        facts.cached = texts(app.get("CACHED"));
        facts.config = texts(app.get("CONFIG"));
        facts.php_constants = pairs(own.get("PHP_CONSTANTS")).collect();
        facts.routes = pairs(app.get("ROUTES")).collect();
        facts.paths = pairs(app.get("PATHS"))
            .map(|(verbs, path)| {
                let verbs = verbs.split('|').map(str::to_owned).collect();
                (verbs, Regex::new(&path).ok())
            })
            .collect();
        if let Some(helpers) = places.helpers {
            let mut files = vec![helpers.to_owned()];
            files.extend(under(&helpers.with_extension(""), "rs"));
            // `#[path = "services.rs"] mod services;`, beside it.
            let beside = Regex::new(r"(?m)^\s*(?:pub(?:\(\w+\))? )?mod (\w+);")?;
            let code = fs::read_to_string(helpers)
                .with_context(|| format!("read {}", helpers.display()))?;
            files.extend(
                beside
                    .captures_iter(&code)
                    .map(|found| helpers.with_file_name(format!("{}.rs", &found[1])))
                    .filter(|file| file.is_file()),
            );
            for file in files {
                let code = fs::read_to_string(&file)
                    .with_context(|| format!("read {}", file.display()))?;
                let names = super::tables::helpers(&code)
                    .with_context(|| format!("read {}", file.display()))?;
                facts.helpers.extend(names);
                facts.served.extend(super::tables::services(&code)?);
            }
        }
        let served: Vec<String> = facts
            .helpers
            .iter()
            .filter_map(|name| {
                let own = name.split_once("->").map(|(class, _)| class);
                own.or_else(|| name.strip_suffix("::__construct"))
                    .or_else(|| name.strip_suffix("::resolve"))
            })
            .map(str::to_owned)
            .collect();
        facts.served.extend(served);
        facts.application(places.root)?;
        facts.port = Port::read(places.krate, places.jobs)?;
        for package in places.packages {
            for file in under(package, "rs") {
                let code = fs::read_to_string(&file)?;
                facts.port.commands_of_packages.extend(commands(&code));
            }
        }
        Ok(facts)
    }

    /// The namespaces of the application, its functions and its commands.
    fn application(&mut self, root: &Path) -> Result<()> {
        let composer = fs::read(root.join("composer.json")).unwrap_or_default();
        let composer: serde_json::Value = serde_json::from_slice(&composer).unwrap_or_default();
        let mut folders = vec![root.join("app")];
        if let Some(spaces) = composer["autoload"]["psr-4"].as_object() {
            for (space, folder) in spaces {
                self.namespaces.push(space.clone());
                folders.extend(folder.as_str().map(|folder| root.join(folder)));
            }
        }
        if self.namespaces.is_empty() {
            self.namespaces.push("App\\".into());
        }
        folders.sort();
        folders.dedup();
        self.folders.clone_from(&folders);
        let mut files: Vec<PathBuf> = folders
            .iter()
            .flat_map(|folder| under(folder, "php"))
            .collect();
        let loaded = composer["autoload"]["files"].as_array();
        files.extend(
            loaded
                .into_iter()
                .flatten()
                .filter_map(|file| Some(root.join(file.as_str()?))),
        );
        files.sort();
        files.dedup();
        let function = Regex::new(r"(?m)^(?:function|    function|        function) +(\w+)\s*\(")?;
        let space = Regex::new(r"(?m)^namespace +([\w\\]+)")?;
        let class = Regex::new(r"(?m)^(?:final |abstract |readonly )*class +(\w+)")?;
        let signature = Regex::new(
            r#"(?s)(?:\$signature\s*=\s*|AsCommand\(\s*(?:name:\s*)?)['"]\s*([\w:.-]+)"#,
        )?;
        let any_class = Regex::new(
            r"(?m)^(?:final |abstract |readonly )*(?:class|trait|interface|enum) +(\w+)",
        )?;
        let method = Regex::new(r"function\s+&?(\w+)\s*\(")?;
        let import = Regex::new(r"(?m)^use +([\w\\]+?)(?: +as +(\w+))?;")?;
        let relation = Regex::new(r#"resolveRelationUsing\(\s*['"](\w+)['"]"#)?;
        for file in files {
            let Ok(code) = fs::read_to_string(&file) else {
                continue;
            };
            self.declared
                .extend(declared(&code, &space, &any_class, &method, &import));
            self.dynamic_relations.extend(
                relation
                    .captures_iter(&code)
                    .map(|found| found[1].to_owned()),
            );
            let class = class.captures(&code);
            if class.is_none() {
                self.functions.extend(
                    function
                        .captures_iter(&code)
                        .map(|found| found[1].to_owned()),
                );
            } else if let (Some(class), Some(name)) = (class, signature.captures(&code)) {
                let space = space
                    .captures(&code)
                    .map_or(String::new(), |found| format!("{}\\", &found[1]));
                self.commands
                    .insert(format!("{space}{}", &class[1]), name[1].to_owned());
            }
        }
        Ok(())
    }

    /// The names of the methods that the application writes.
    pub fn methods(&self, root: &Path) -> Result<HashSet<String>> {
        let method = Regex::new(
            r"(?m)^\s+(?:(?:public|protected|private|static|final|abstract)\s+)+function\s+&?(\w+)",
        )?;
        let mut found = HashSet::new();
        for folder in &self.folders {
            for file in under(&root.join(folder), "php") {
                let Ok(code) = fs::read_to_string(file) else {
                    continue;
                };
                found.extend(method.captures_iter(&code).map(|found| found[1].to_owned()));
            }
        }
        Ok(found)
    }

    pub fn is_app(&self, class: &str) -> bool {
        self.namespaces
            .iter()
            .any(|space| class.starts_with(space.as_str()))
    }

    pub fn helper(&self, name: &str) -> bool {
        self.helpers.contains(name)
    }
}

/// `function open(string $path): ?Document`: the types that the methods of a class return, each with its whole name.
fn declared(
    code: &str,
    space: &Regex,
    class: &Regex,
    method: &Regex,
    import: &Regex,
) -> Vec<((String, String), String)> {
    let Some(class) = class.captures(code) else {
        return Vec::new();
    };
    let space = space
        .captures(code)
        .map_or(String::new(), |found| format!("{}\\", &found[1]));
    let own = format!("{space}{}", &class[1]);
    let imports: HashMap<&str, &str> = import
        .captures_iter(code)
        .filter_map(|found| {
            let whole = found.get(1)?.as_str();
            Some((
                found
                    .get(2)
                    .map_or_else(|| super::reads::short(whole), |name| name.as_str()),
                whole,
            ))
        })
        .collect();
    let mut all = Vec::new();
    for found in method.captures_iter(code) {
        let from = found.get(0).map_or(0, |whole| whole.end());
        let mut depth = 1;
        let end = code[from..].char_indices().find(|(_, letter)| {
            depth += i32::from(*letter == '(') - i32::from(*letter == ')');
            depth == 0
        });
        let Some((end, _)) = end else { continue };
        let Some(written) = code[from + end + 1..].trim_start().strip_prefix(':') else {
            continue;
        };
        let written = written.split(['{', ';']).next().unwrap_or_default().trim();
        let written = written
            .trim_start_matches('?')
            .trim_start_matches("null|")
            .trim_end_matches("|null");
        if written.is_empty()
            || !written
                .chars()
                .all(|letter| letter.is_alphanumeric() || matches!(letter, '_' | '\\'))
        {
            continue;
        }
        let whole = match written {
            "self" | "static" => own.clone(),
            "int" | "string" | "bool" | "float" | "array" | "iterable" | "void" | "mixed"
            | "object" | "callable" | "never" => written.to_owned(),
            _ if written.starts_with('\\') => written.trim_start_matches('\\').to_owned(),
            _ => imports
                .get(written)
                .map_or_else(|| format!("{space}{written}"), |whole| (*whole).to_owned()),
        };
        all.push(((own.clone(), found[1].to_owned()), whole));
    }
    all
}

/// The files of a folder with this ending.
pub fn under(folder: &Path, ending: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|other| other == ending) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn segments(path: &str) -> Vec<String> {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let parts = path.split('/').filter(|part| !part.is_empty());
    parts.map(str::to_owned).collect()
}

impl Port {
    fn read(krate: &Path, jobs: &str) -> Result<Self> {
        let mut port = Port::default();
        let resource = Regex::new(r#"const TYPE: &(?:'static )?str = "([^"]+)""#)?;
        // `impl Schema for Order { ... const TYPE: &'static str = "orders";`, before another `impl`.
        let named = Regex::new(
            r#"(?m)^\s*impl\b[^{;]*\bfor (?:\w+::)*(\w+)[^{;]*\{(?:[^}\n]*\n)??\s*const TYPE: &(?:'static )?str = "([^"]+)""#,
        )?;
        let server = Regex::new(r#"\.web\(\s*(?:"([^"]+)"|([A-Z_]+))"#)?;
        let constant = Regex::new(r#"const ([A-Z_]+): &(?:'static )?str = "([^"]*)""#)?;
        let mut files = Vec::new();
        let action = Regex::new(
            r"(?m)^\s*pub(?:\([^)]*\))? (?:async )?fn (index|create|store|show|edit|update|destroy)\b",
        )?;
        // The actions that each module has, for `resource!(photos)`.
        let mut modules: HashMap<String, HashSet<String>> = HashMap::new();
        for file in under(&krate.join("src"), "rs") {
            let code = fs::read_to_string(&file)?;
            let of = match file.file_stem() {
                Some(stem) if stem == "mod" => file.parent().and_then(Path::file_name),
                stem => stem,
            };
            if let Some(of) = of.and_then(|of| of.to_str()) {
                let own = action.captures_iter(&code).map(|found| found[1].to_owned());
                modules.entry(of.to_owned()).or_default().extend(own);
            }
            files.push(code);
        }
        let of = |code: &str| {
            constant
                .captures_iter(code)
                .map(|found| (found[1].to_owned(), found[2].to_owned()))
                .collect::<HashMap<_, _>>()
        };
        let all: HashMap<String, String> = files.iter().flat_map(|code| of(code)).collect();
        for found in files.iter().flat_map(|code| named.captures_iter(code)) {
            let types = port.types.entry(found[1].to_owned()).or_default();
            types.push(found[2].to_owned());
        }
        for code in files {
            port.commands.extend(commands(&code));
            // `mcp.web(PATH, SupportServer)`
            for found in server.captures_iter(&code) {
                let path = match found.get(1) {
                    Some(path) => Some(path.as_str().to_owned()),
                    None => Regex::new(&format!(r#"const {}: &str = "([^"]+)""#, &found[2]))?
                        .captures(&code)
                        .map(|found| found[1].to_owned()),
                };
                port.routes.extend(path.map(|path| Route {
                    verb: "ANY".to_owned(),
                    at: segments(&path),
                    sure: true,
                }));
            }
            // `const TYPE: &'static str = "orders";` of a schema of laravel_json_api.
            port.resources.extend(
                resource
                    .captures_iter(&code)
                    .map(|found| found[1].to_owned()),
            );
            if !["route", "Router", "resource::<"]
                .iter()
                .any(|word| code.contains(word))
            {
                continue;
            }
            let Ok(file) = syn::parse_file(&code) else {
                continue;
            };
            // Its own ones before those of the other files with the same name.
            let mut constants = all.clone();
            constants.extend(of(&code));
            let mut reader = Routes {
                port: &mut port,
                constants: &constants,
                modules: &modules,
                within: Vec::new(),
                locals: HashMap::new(),
                routers: HashSet::new(),
                changed: false,
            };
            reader.visit_file(&file);
        }
        let job = Regex::new(r#"job::<[^>]+>\("([^"]+)", &\[([^\]]*)\]"#)?;
        for found in job.captures_iter(jobs) {
            let says = found[2]
                .split(',')
                .map(|word| word.trim().trim_matches('"').to_owned());
            port.jobs.push((
                found[1].to_owned(),
                says.filter(|word| !word.is_empty()).collect(),
            ));
        }
        Ok(port)
    }

    pub fn has_job(&self, class: &str) -> bool {
        let class = super::reads::short(class);
        let plain = |name: &str| {
            let name = name
                .rsplit("::")
                .next()
                .unwrap_or(name)
                .replace('_', "")
                .to_lowercase();
            match name.strip_suffix("job") {
                Some(rest) if !rest.is_empty() => rest.to_owned(),
                _ => name,
            }
        };
        self.jobs.iter().any(|(name, says)| {
            plain(name) == plain(class) || says.iter().any(|word| word == class)
        })
    }

    /// Whether a request finds a route. None where the source of the application doesn't tell.
    pub fn has_route(&self, method: &str, path: &str) -> Served {
        let asked = segments(path);
        let mut served = if !self.is_resource(&asked) {
            Served::No
        } else if matches!(method, "GET" | "HEAD") {
            Served::Yes
        } else {
            self.is_written(method, &asked)
        };
        for Route {
            verb,
            at: route,
            sure,
        } in &self.routes
        {
            if served == Served::Yes {
                break;
            }
            if verb != method && verb != "ANY" && !(method == "HEAD" && verb == "GET") {
                continue;
            }
            let open = route.last().is_some_and(|part| part.starts_with("{*"));
            let own = if open {
                &route[..route.len() - 1]
            } else {
                &route[..]
            };
            // `/{_}/{id}`, of a start that isn't known, would be any address: it says nothing of this one.
            if own.first().is_some_and(|part| part == UNTOLD)
                && own.iter().all(|part| part.starts_with('{'))
            {
                continue;
            }
            let most = asked.len().saturating_sub(own.len());
            if asked.len() < own.len() || own.is_empty() && !asked.is_empty() {
                continue;
            }
            let starts = if open { 0..=most } else { most..=most };
            let found = starts.into_iter().any(|start| {
                asked[..start]
                    .iter()
                    .all(|part| part.contains(super::walk::HOLE) || self.places.contains(part))
                    && own.iter().zip(&asked[start..]).all(|(own, part)| {
                        own.starts_with('{') || own == part || part.contains(super::walk::HOLE)
                    })
            });
            if found {
                // `/{order}` in a function that another file gives its prefix to.
                let says = own.iter().any(|part| !part.starts_with('{'));
                served = if !sure || own.iter().any(|part| part == UNTOLD) {
                    Served::Perhaps
                } else if says || most == 0 {
                    Served::Yes
                } else {
                    Served::Perhaps
                };
            }
        }
        if served == Served::Yes {
            return served;
        }
        served.max(self.has_action(method, &asked))
    }

    /// `/v1/orders/7/-actions/send`, and `/v1/orders/-actions/send` of the resource as a whole.
    fn has_action(&self, method: &str, asked: &[String]) -> Served {
        let of = |action: &Action| {
            let own = [action.prefix.as_slice(), &action.name].concat();
            let Some(at) = asked.len().checked_sub(own.len()) else {
                return Served::No;
            };
            let is_it = own.iter().zip(&asked[at..]).all(|(own, part)| {
                own.starts_with('{') || own == part || part.contains(super::walk::HOLE)
            });
            let resource = asked[..at].iter().rev().nth(usize::from(action.with_id));
            let Some(resource) = resource.filter(|_| is_it && action.verb == method) else {
                return Served::No;
            };
            let Some(of) = &action.of else {
                // Of a function that takes the resource.
                return if self.may_have_more(resource) {
                    Served::Perhaps
                } else {
                    Served::No
                };
            };
            match self.types.get(of) {
                Some(names) if !names.contains(resource) => Served::No,
                Some(_) if !own.iter().any(|part| part == UNTOLD) => Served::Yes,
                _ => Served::Perhaps,
            }
        };
        self.actions.iter().map(of).max().unwrap_or(Served::No)
    }

    /// Whether the resource with this name may have more than what is written next to its type.
    fn may_have_more(&self, name: &String) -> bool {
        let mut types = self.types.iter().filter(|(_, names)| names.contains(name));
        let is_known = types.clone().next().is_some();
        !is_known || types.any(|(own, _)| self.handed.contains(own))
    }

    /// Whether a resource has this write: it has those that its source asks for, and the reads always.
    fn is_written(&self, method: &str, asked: &[String]) -> Served {
        let of = |(at, name): (usize, &String)| {
            // `/v1/{resource}/7/relationships/lines`, where only a run says of which one.
            let is_untold = name.contains(super::walk::HOLE)
                && !asked[..at].iter().any(|part| self.resources.contains(part));
            if !is_untold && !self.resources.contains(name) {
                return Served::No;
            }
            let write = match (method, &asked[at + 1..]) {
                ("POST", []) => Write::Store,
                ("PATCH", [_]) => Write::Update,
                ("DELETE", [_]) => Write::Destroy,
                ("POST" | "PATCH" | "DELETE", [_, part, _])
                    if part == "relationships" || part.contains(super::walk::HOLE) =>
                {
                    Write::Relationships
                }
                _ => return Served::No,
            };
            if is_untold {
                return Served::Perhaps;
            }
            let types = self.types.iter().filter(|(_, names)| names.contains(name));
            let types: Vec<_> = types.map(|(own, _)| own).collect();
            if self
                .writes
                .iter()
                .any(|(own, other)| *other == write && types.contains(&own))
            {
                return Served::Yes;
            }
            // A type that isn't known may be this one.
            let unknown =
                |(own, other): &(String, Write)| *other == write && !self.types.contains_key(own);
            if self.may_have_more(name) || self.writes.iter().any(unknown) {
                Served::Perhaps
            } else {
                Served::No
            }
        };
        asked.iter().enumerate().map(of).max().unwrap_or(Served::No)
    }

    /// `/v1/orders`, `/v1/orders/7`, `/v1/orders/7/lines`: a resource of JSON:API.
    fn is_resource(&self, asked: &[String]) -> bool {
        let Some(at) = asked.iter().rposition(|part| {
            self.resources.contains(part) && part.chars().any(|c| c.is_alphabetic())
        }) else {
            return false;
        };
        let first = asked
            .iter()
            .position(|part| self.resources.contains(part))
            .unwrap_or(at);
        // The relation of a resource may have the name of another one.
        let at = if at > first + 1 { first } else { at };
        let rest = &asked[at + 1..];
        rest.len() <= 3 && !rest.iter().any(|part| part == "-actions")
    }
}

struct Routes<'a> {
    port: &'a mut Port,
    /// The constants with a text: `const PREFIX: &str = "/v1/orders";`.
    constants: &'a HashMap<String, String>,
    /// `route.prefix("/v1/orders").group(|route| ...)`: where the routes of a function are.
    within: Vec<String>,
    /// What the function gives to each name: `let path = |action: &str| format!("/v1/orders/{action}");`.
    locals: HashMap<String, Local<'a>>,
    /// The actions that each module has a function for.
    modules: &'a HashMap<String, HashSet<String>>,
    /// The names that have a `Router`: the parameters of its functions and of its groups.
    routers: HashSet<String>,
    /// Within `route.resource(...).except(...)`, which changes what routes it has.
    changed: bool,
}

/// What a `let` gives to the addresses after it.
enum Local<'a> {
    /// None when it isn't a text that the source tells.
    Path(Option<String>),
    /// `let path = |action: &str| format!("/v2/orders/{action}");`
    Function(&'a syn::ExprClosure),
}

/// What a resource has: the action, its verbs and its address after that of the resource, or of one of them.
const RESOURCE: &[(&str, &[&str], &[&str])] = &[
    ("index", &["GET"], &[]),
    ("create", &["GET"], &["create"]),
    ("store", &["POST"], &[]),
    ("show", &["GET"], &["{one}"]),
    ("edit", &["GET"], &["{one}", "edit"]),
    ("update", &["PUT", "PATCH"], &["{one}"]),
    ("destroy", &["DELETE"], &["{one}"]),
];

/// The names of the commands of a file: `#[command("orders:send")]` and `#[command(about = "...", name = "orders:send")]`.
fn commands(code: &str) -> BTreeSet<String> {
    #[derive(Default)]
    struct Commands(BTreeSet<String>);
    impl<'a> Visit<'a> for Commands {
        fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
            let of_tests = item.attrs.iter().any(|attribute| {
                attribute.path().is_ident("cfg")
                    && matches!(&attribute.meta, syn::Meta::List(list) if list.tokens.to_string() == "test")
            });
            if !of_tests {
                syn::visit::visit_item_mod(self, item);
            }
        }
        fn visit_attribute(&mut self, attribute: &'a syn::Attribute) {
            let path = attribute.path().segments.last();
            if !path.is_some_and(|path| path.ident == "command") {
                return;
            }
            let syn::Meta::List(list) = &attribute.meta else {
                return;
            };
            let options = list.parse_args_with(
                syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated,
            );
            for (at, option) in options.into_iter().flatten().enumerate() {
                let name = match option {
                    Expr::Lit(name) if at == 0 => name.lit,
                    Expr::Assign(option) if matches!(&*option.left, Expr::Path(path) if path.path.is_ident("name")) => {
                        match *option.right {
                            Expr::Lit(name) => name.lit,
                            _ => continue,
                        }
                    }
                    _ => continue,
                };
                if let Lit::Str(name) = name {
                    self.0
                        .extend(name.value().split_whitespace().next().map(str::to_owned));
                }
            }
        }
    }
    let mut found = Commands::default();
    if code.contains("command(")
        && let Ok(file) = syn::parse_file(code)
    {
        found.visit_file(&file);
    }
    found.0
}

/// A part of the path of a route that its source doesn't tell.
const UNTOLD: &str = "{_}";

struct Action {
    verb: String,
    /// The type of the resource, if the source says it there.
    of: Option<String>,
    /// What its address has before its name.
    prefix: Vec<String>,
    name: Vec<String>,
    with_id: bool,
}

/// What `laravel_json_api` registers of a resource only when it is asked to.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Write {
    Store,
    Update,
    Destroy,
    Relationships,
}

/// The type of the resource that a chain of calls is of: `Order` of `server.resource::<Order>().store_with(create)`.
fn resource_of(mut of: &Expr) -> Option<String> {
    loop {
        let call = match of {
            Expr::MethodCall(call) => call,
            // `with_relations(server.resource::<Order>()).store_with(create)`
            Expr::Call(call) => return call.args.iter().find_map(resource_of),
            _ => return None,
        };
        if call.method == "resource" {
            return match call.turbofish.as_ref()?.args.first()? {
                syn::GenericArgument::Type(of) => type_name(of),
                _ => None,
            };
        }
        of = &call.receiver;
    }
}

/// `Order` of `crate::Order` and of `Order<'_>`.
fn type_name(of: &syn::Type) -> Option<String> {
    let syn::Type::Path(path) = of else {
        return None;
    };
    Some(path.path.segments.last()?.ident.to_string())
}

impl Routes<'_> {
    fn path(&self, of: &Expr) -> Option<String> {
        self.path_with(of, &HashMap::new(), &[])
    }

    /// The path that an expression gives, with the arguments of the closures that it is in, which are `open`.
    fn path_with(
        &self,
        of: &Expr,
        given: &HashMap<String, String>,
        open: &[&syn::ExprClosure],
    ) -> Option<String> {
        match of {
            Expr::Lit(lit) => match &lit.lit {
                Lit::Str(text) => Some(text.value()),
                _ => None,
            },
            Expr::Path(path) => {
                let name = path.path.segments.last()?.ident.to_string();
                if path.path.get_ident().is_some() {
                    if let Some(text) = given.get(&name) {
                        return Some(text.clone());
                    }
                    if let Some(local) = self.locals.get(&name) {
                        return match local {
                            Local::Path(path) => path.clone(),
                            Local::Function(_) => None,
                        };
                    }
                }
                // `Order::TYPE` is of that type, and `M::TYPE` of one that isn't known here.
                let owner = path.path.segments.iter().rev().nth(1);
                match owner.map(|owner| owner.ident.to_string()) {
                    Some(owner) if owner.starts_with(char::is_uppercase) => {
                        let own = self.port.types.get(&owner).filter(|_| name == "TYPE");
                        own.filter(|own| own.len() == 1).map(|own| own[0].clone())
                    }
                    _ => self.constants.get(&name).cloned(),
                }
            }
            Expr::Reference(inner) => self.path_with(&inner.expr, given, open),
            Expr::Macro(call) if call.mac.path.is_ident("format") => {
                self.formatted(&call.mac, given, open)
            }
            Expr::Call(call) => {
                let Expr::Path(name) = &*call.func else {
                    return None;
                };
                let Local::Function(closure) =
                    self.locals.get(&name.path.get_ident()?.to_string())?
                else {
                    return None;
                };
                // `let path = |at| path(at)` is of the one before it, which isn't kept.
                if open.iter().any(|open| std::ptr::eq(*open, *closure)) {
                    return None;
                }
                let mut own = HashMap::new();
                for (input, value) in closure.inputs.iter().zip(&call.args) {
                    let name = match input {
                        syn::Pat::Type(typed) => &*typed.pat,
                        input => input,
                    };
                    if let syn::Pat::Ident(name) = name {
                        let value = self.path_with(value, given, open);
                        own.insert(
                            name.ident.to_string(),
                            value.unwrap_or_else(|| UNTOLD.to_owned()),
                        );
                    }
                }
                self.path_with(&closure.body, &own, &[open, &[*closure]].concat())
            }
            _ => None,
        }
    }

    /// `format!("/v1/{}/{{order}}/{action}", TYPE)`, with `{_}` for the parts of a value that isn't known.
    fn formatted(
        &self,
        call: &syn::Macro,
        given: &HashMap<String, String>,
        open: &[&syn::ExprClosure],
    ) -> Option<String> {
        let args = call
            .parse_body_with(syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated)
            .ok()?;
        let mut args = args.iter();
        let Some(Expr::Lit(syn::ExprLit {
            lit: Lit::Str(text),
            ..
        })) = args.next()
        else {
            return None;
        };
        let text = text.value();
        let mut out = String::new();
        let mut letters = text.chars().peekable();
        while let Some(letter) = letters.next() {
            match letter {
                '{' | '}' if letters.peek() == Some(&letter) => {
                    letters.next();
                    out.push(letter);
                }
                '{' => {
                    let inside: String = letters.by_ref().take_while(|next| *next != '}').collect();
                    let value = if inside.is_empty() {
                        args.next()
                            .and_then(|value| self.path_with(value, given, open))
                    } else {
                        syn::parse_str::<Expr>(&inside)
                            .ok()
                            .and_then(|name| self.path_with(&name, given, open))
                    };
                    out.push_str(value.as_deref().unwrap_or(UNTOLD));
                }
                _ => out.push(letter),
            }
        }
        let whole = |part: &str| if part.contains(UNTOLD) { UNTOLD } else { part }.to_owned();
        Some(out.split('/').map(whole).collect::<Vec<_>>().join("/"))
    }

    /// The prefixes of `route.prefix("/v1").middleware(signed).group(...)`.
    fn before(&self, call: &syn::ExprMethodCall) -> Vec<String> {
        let mut found = Vec::new();
        let mut at = Some(call);
        while let Some(call) = at {
            if matches!(
                call.method.to_string().as_str(),
                "prefix" | "nest" | "group" | "actions_prefix"
            ) && let Some(path) = call.args.first().and_then(|path| self.path(path))
            {
                found.splice(0..0, segments(&path));
            }
            at = match &*call.receiver {
                Expr::MethodCall(call) => Some(call),
                _ => None,
            };
        }
        found
    }
}

impl Routes<'_> {
    /// These resources go where more can be added to them.
    fn hands<'e>(&mut self, given: impl IntoIterator<Item = &'e Expr>) {
        let given = given.into_iter().filter_map(resource_of);
        self.port.handed.extend(given);
    }

    fn action(&mut self, call: &syn::ExprMethodCall, with_id: bool) {
        let mut args = call.args.iter();
        let (Some(Expr::Path(verb)), Some(name)) = (args.next(), args.next()) else {
            return;
        };
        let (Some(verb), Some(name)) = (verb.path.segments.last(), self.path(name)) else {
            return;
        };
        let mut prefix = vec!["-actions".to_owned()];
        let mut at = &*call.receiver;
        while let Expr::MethodCall(inner) = at {
            if inner.method == "actions_prefix" {
                let own = inner.args.first().and_then(|own| self.path(own));
                prefix = own.map_or_else(|| vec![UNTOLD.to_owned()], |own| segments(&own));
                break;
            }
            at = &inner.receiver;
        }
        self.port.actions.push(Action {
            verb: verb.ident.to_string(),
            of: resource_of(&call.receiver),
            prefix,
            name: segments(&name),
            with_id,
        });
    }
}

impl Routes<'_> {
    fn adds(&mut self, verb: &str, within: &[String], at: &[&str], sure: bool) {
        let at = at.iter().map(|part| (*part).to_owned());
        self.port.routes.push(Route {
            verb: verb.to_owned(),
            at: within.iter().cloned().chain(at).collect(),
            sure,
        });
    }

    /// `photos.comments` is of `/photos/{photo}/comments`. `actions`: none when its source doesn't say which.
    fn resource(&mut self, name: &str, before: &[String], actions: Option<&HashSet<String>>) {
        let mut within = [self.within.as_slice(), before].concat();
        let (outer, own) = name.rsplit_once('.').unwrap_or(("", name));
        for outer in outer.split('.').filter(|outer| !outer.is_empty()) {
            within.extend(segments(outer));
            within.push("{one}".to_owned());
        }
        within.extend(segments(own));
        for (action, verbs, at) in RESOURCE {
            if actions.is_some_and(|actions| !actions.contains(*action)) {
                continue;
            }
            for verb in *verbs {
                self.adds(verb, &within, at, actions.is_some() && !self.changed);
            }
        }
    }

    /// Whether it is what `routes(route: &mut Router)` gets, with the attributes of a group or without them.
    fn is_router(&self, of: &Expr) -> bool {
        match of {
            Expr::Path(path) => path
                .path
                .get_ident()
                .is_some_and(|name| self.routers.contains(&name.to_string())),
            Expr::MethodCall(call) => self.is_router(&call.receiver),
            Expr::Reference(inner) => self.is_router(&inner.expr),
            _ => false,
        }
    }
}

/// The name that a pattern gives.
fn bound(pat: &syn::Pat) -> Option<String> {
    match pat {
        syn::Pat::Type(typed) => bound(&typed.pat),
        syn::Pat::Ident(name) => Some(name.ident.to_string()),
        _ => None,
    }
}

impl<'a> Visit<'a> for Routes<'a> {
    fn visit_signature(&mut self, sig: &'a syn::Signature) {
        for input in &sig.inputs {
            if let syn::FnArg::Typed(param) = input
                && let syn::Type::Reference(of) = &*param.ty
                && type_name(&of.elem).is_some_and(|name| name == "Router")
            {
                self.routers.extend(bound(&param.pat));
            }
        }
        syn::visit::visit_signature(self, sig);
    }

    /// `resource!(photos)` and `resource!(handlers::photos::{index, show})`, which write `route.resource(...)`.
    fn visit_macro(&mut self, call: &'a syn::Macro) {
        let is_resource = call.path.segments.last();
        if !is_resource.is_some_and(|name| name.ident == "resource") {
            return;
        }
        let Ok(mut tree) = call.parse_body::<syn::UseTree>() else {
            return;
        };
        let mut path = Vec::new();
        let listed = loop {
            match tree {
                syn::UseTree::Path(part) => {
                    path.push(part.ident.to_string());
                    tree = *part.tree;
                }
                syn::UseTree::Name(name) => {
                    path.push(name.ident.to_string());
                    break None;
                }
                syn::UseTree::Group(group) => {
                    let names = group.items.iter().filter_map(|item| match item {
                        syn::UseTree::Name(name) => Some(name.ident.to_string()),
                        _ => None,
                    });
                    break Some(names.collect::<HashSet<_>>());
                }
                _ => return,
            }
        };
        let module = path.last().and_then(|name| self.modules.get(name));
        let actions = listed.or_else(|| module.cloned());
        let from = path
            .iter()
            .rposition(|part| part == "handlers")
            .map_or(0, |at| at + 1);
        let name: Vec<String> = path[from..]
            .iter()
            .skip_while(|part| matches!(part.as_str(), "crate" | "self" | "super"))
            .map(|part| part.replace('_', "-"))
            .collect();
        self.resource(&name.join("."), &[], actions.as_ref());
    }

    fn visit_item_fn(&mut self, item: &'a syn::ItemFn) {
        let outside = std::mem::take(&mut self.locals);
        syn::visit::visit_item_fn(self, item);
        self.locals = outside;
    }

    fn visit_local(&mut self, local: &'a syn::Local) {
        syn::visit::visit_local(self, local);
        let name = match &local.pat {
            syn::Pat::Type(typed) => &*typed.pat,
            name => name,
        };
        if let (syn::Pat::Ident(name), Some(init)) = (name, &local.init) {
            self.hands([&*init.expr]);
            let local = match &*init.expr {
                Expr::Closure(function) => Local::Function(function),
                text => Local::Path(self.path(text)),
            };
            self.locals.insert(name.ident.to_string(), local);
        }
    }

    fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
        let name = call.method.to_string();
        if matches!(name.as_str(), "action" | "action_with_id") {
            self.action(call, name == "action_with_id");
        }
        let write = match name.as_str() {
            "store" | "store_with" => Some(Write::Store),
            "update" | "update_with" => Some(Write::Update),
            "destroy" | "destroy_with" => Some(Write::Destroy),
            "update_relationships" => Some(Write::Relationships),
            _ => None,
        };
        if let Some(write) = write
            && let Some(of) = resource_of(&call.receiver)
        {
            self.port.writes.insert((of, write));
        }
        self.hands(call.args.iter());
        let before = self.before(call);
        let path = if name == "on" {
            call.args.iter().nth(1)
        } else {
            call.args.first()
        };
        let is_router = self.is_router(&call.receiver);
        if is_router
            && let Some(Expr::Closure(routes)) = call.args.last().filter(|_| name == "group")
        {
            self.routers.extend(routes.inputs.first().and_then(bound));
        }
        if let Some(path) = path.and_then(|path| self.path(path)) {
            let verb = match name.as_str() {
                "get" | "post" | "put" | "patch" | "delete" | "options" | "any" => {
                    name.to_uppercase()
                }
                "on" => "ANY".to_owned(),
                "redirect" | "permanent_redirect" if is_router => "ANY".to_owned(),
                _ => String::new(),
            };
            // The address of a route may come without its first slash, as that of other things never does.
            if (path.starts_with('/') || is_router) && !verb.is_empty() {
                let within = [self.within.as_slice(), &before, &segments(&path)].concat();
                self.adds(&verb, &within, &[], true);
            }
            if is_router && name == "resource" {
                let mut actions = HashSet::new();
                let mut at = call.args.iter().nth(1);
                while let Some(Expr::MethodCall(action)) = at {
                    actions.insert(action.method.to_string());
                    at = Some(&action.receiver);
                }
                // `Resource::new().index(list)` says them here, and a function that gives it doesn't.
                let is_told = matches!(at, Some(Expr::Call(new)) if matches!(&*new.func, Expr::Path(path) if path.path.segments.iter().any(|part| part.ident == "Resource")));
                self.resource(&path, &before, is_told.then_some(&actions));
            }
        }
        let changed = self.changed;
        self.changed |= matches!(name.as_str(), "single" | "shallow" | "except");
        self.visit_expr(&call.receiver);
        self.changed = changed;
        let own = self.within.len();
        self.within.extend(before);
        call.args.iter().for_each(|arg| self.visit_expr(arg));
        self.within.truncate(own);
    }

    fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
        self.hands(call.args.iter());
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_lit_str(&mut self, text: &'a syn::LitStr) {
        let text = text.value();
        if text.starts_with('/') {
            self.port.places.extend(
                segments(&text)
                    .into_iter()
                    .filter(|part| !part.starts_with('{')),
            );
        }
    }
}

/// Whether the application in Rust has a route.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Served {
    No,
    /// One takes anything in this place, and its source doesn't tell of what.
    Perhaps,
    Yes,
}

/// The names that are called alike in Rust and in PHP: `assert_json_path` is `assertJsonPath`.
pub fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for letter in name.trim_end_matches('_').chars() {
        if letter == '_' {
            up = true;
        } else if up {
            out.extend(letter.to_uppercase());
            up = false;
        } else {
            out.push(letter);
        }
    }
    out
}

/// What the translation answers in Rust, without the evaluator: the public functions of testing.rs and runtime.rs.
pub fn natives(sources: &[&str]) -> Result<BTreeSet<String>> {
    struct Names(BTreeSet<String>);
    impl<'a> Visit<'a> for Names {
        fn visit_impl_item_fn(&mut self, item: &'a syn::ImplItemFn) {
            self.0.insert(camel(&item.sig.ident.to_string()));
        }
        // One of these writes functions, and not what one of them does.
        fn visit_block(&mut self, _: &'a syn::Block) {}
        fn visit_macro(&mut self, call: &'a syn::Macro) {
            words(call.tokens.clone(), &mut self.0);
        }
    }
    // `assert_statuses! { assert_ok => 200 }` and `assert_documents! { assert_meta "assertMeta" 0 (expected); }`.
    fn words(tokens: proc_macro2::TokenStream, names: &mut BTreeSet<String>) {
        for token in tokens {
            match token {
                proc_macro2::TokenTree::Group(group) => words(group.stream(), names),
                proc_macro2::TokenTree::Ident(name) => {
                    names.insert(camel(&name.to_string()));
                }
                proc_macro2::TokenTree::Literal(text) => {
                    if let Lit::Str(text) = Lit::new(text) {
                        names.insert(text.value());
                    }
                }
                _ => {}
            }
        }
    }
    let mut names = Names(BTreeSet::new());
    for source in sources {
        names.visit_file(&syn::parse_file(source)?);
    }
    Ok(names.0)
}

/// A data class of the application, as the evaluator has it.
#[derive(Default)]
pub struct Data {
    /// Whether `from()` needs PHP.
    pub lacks: bool,
    /// Whether its `toArray()` is its own.
    pub own_array: bool,
    /// The methods that its constructor calls, in PHP.
    pub methods: HashMap<String, String>,
    /// The types that each property takes, and the data class of its items.
    pub properties: HashMap<String, (Vec<String>, String)>,
}

pub type Uses = BTreeMap<String, String>;

#[cfg(test)]
mod tests {
    use super::*;

    /// The addresses that a function writes with `format!` and a closure are routes as the others.
    #[test]
    fn a_route_is_read_from_what_writes_its_path() {
        let krate = tempfile::tempdir().unwrap();
        fs::create_dir(krate.path().join("src")).unwrap();
        fs::write(
            krate.path().join("src/routes.rs"),
            r#"
const ORDERS: &str = "orders";
fn routes(route: &mut Router) {
    route.group(|route| {
        let path = |action: &str| format!("/v2/{ORDERS}/{{order}}/-actions/{action}");
        route.post(&path("send"), send);
        route.post(&path("send/again"), send);
    });
    let lines = format!("/v2/{}/{{id}}/lines", M::TYPE);
    route.patch(&lines, write);
    route.get(&format!("/v2/{}/{{id}}/history", Bill::TYPE), history);
}
fn chained<G: Guide>(route: &mut Router) {
    let all = "/v2/guides";
    let guide = format!("{all}/{}", G::SLUG);
    let visit = format!("{guide}/{{visit}}");
    let step = format!("{visit}/{{step}}");
    let notes = format!("{step}/notes");
    let note = format!("{notes}/{{note}}");
    route.put(&note, write);
    let note = format!("{note}/pages");
    route.put(&note, write);
    let other = written_elsewhere();
    let other = format!("{other}/{{one}}/{{two}}");
    route.put(&other, write);
    let named = format!("{}/{{one}}/names", written_elsewhere());
    route.put(&named, write);
    let again = |at: &str| again(at);
    route.put(&again("/v2/again"), write);
}
fn with_relations<M: Resource>(routes: ResourceRoutes<'_, M>) -> ResourceRoutes<'_, M> {
    routes.action_with_id(Method::POST, "press", press)
}
fn others(route: &mut Router) {
    route.post(&path("close"), close);
    Server::new("/v2").routes(route, |server| {
        server
            .resource::<Bill>()
            .store_with(create)
            .action_with_id(Method::POST, "pay", pay)
            .action(Method::GET, "totals/{year}", totals);
        server
            .resource::<Coin>()
            .update()
            .destroy_with(delete)
            .update_relationships()
            .actions_prefix("")
            .action_with_id(Method::POST, "melt", melt);
        with_relations(server.resource::<Mint>().store_with(create)).destroy();
        server.resource::<Vault>();
    });
}
impl Schema for Bill {
    const TYPE: &'static str = "bills";
}
impl Schema for Coin {
    const TYPE: &'static str = "coins";
}
impl Schema for Mint {
    const TYPE: &'static str = "mints";
}
impl Schema for Vault {
    const TYPE: &'static str = "vaults";
}
"#,
        )
        .unwrap();
        let port = Port::read(krate.path(), "").unwrap();
        let served = |verb: &str, path: &str| port.has_route(verb, path);
        assert!(served("POST", "/v2/orders/7/-actions/send") == Served::Yes);
        assert!(served("POST", "/v2/orders/7/-actions/send/again") == Served::Yes);
        assert!(served("POST", "/v2/orders/7/-actions/close") == Served::No);
        assert!(served("PATCH", "/v2/things/7/lines") == Served::Perhaps);
        assert!(served("PATCH", "/v2/things/7/pages") == Served::No);
        assert!(served("GET", "/v2/bills/7/history") == Served::Yes);
        // However long the chain of its variables is, and only for what it says.
        assert!(served("PUT", "/v2/guides/first/7/2/notes/3") == Served::Perhaps);
        assert!(served("PUT", "/v2/guides/first/7/2/notes/3/pages") == Served::Perhaps);
        assert!(served("PUT", "/v2/orders/first/7/2/notes/3") == Served::No);
        // One whose start isn't known is none of the others, unless it has something in common.
        assert!(served("PUT", "/v2/orders/7") == Served::No);
        assert!(served("PUT", "/v2/orders/7/names") == Served::Perhaps);
        assert!(served("PUT", "/v2/again") == Served::No);
        assert!(served("POST", "/v2/bills/7/-actions/pay") == Served::Yes);
        assert!(served("POST", "/v2/bills/-actions/pay") == Served::No);
        assert!(served("GET", "/v2/bills/7/-actions/pay") == Served::No);
        assert!(served("POST", "/v2/orders/7/-actions/pay") == Served::No);
        assert!(served("GET", "/v2/bills/-actions/totals/2026") == Served::Yes);
        // A resource has its reads, and only the writes that its source asks for.
        for (name, writes) in [("bills", "S"), ("coins", "UDR"), ("vaults", "")] {
            let one = format!("/v2/{name}/7");
            let relation = format!("{one}/relationships/owner");
            for (write, verb, path) in [
                ('S', "POST", format!("/v2/{name}")),
                ('U', "PATCH", one.clone()),
                ('D', "DELETE", one),
                ('R', "PATCH", relation.clone()),
                ('R', "POST", relation),
            ] {
                let is_written = if writes.contains(write) {
                    Served::Yes
                } else {
                    Served::No
                };
                assert!(served("GET", &path) == Served::Yes, "{path}");
                assert!(served(verb, &path) == is_written, "{verb} {path}");
            }
        }
        // What a function adds to it isn't told here.
        assert!(served("POST", "/v2/mints") == Served::Yes);
        assert!(served("DELETE", "/v2/mints/7") == Served::Yes);
        assert!(served("PATCH", "/v2/mints/7/relationships/owner") == Served::Perhaps);
        assert!(served("POST", "/v2/mints/7/-actions/press") == Served::Perhaps);
        assert!(served("POST", "/v2/bills/7/-actions/press") == Served::No);
        assert!(served("POST", "/v2/coins/7/melt") == Served::Yes);
        assert!(served("POST", "/v2/coins/7/-actions/melt") == Served::No);
        assert!(served("POST", "/v2/vaults/7/melt") == Served::No);
        let untold = format!("/v2/{}/7/relationships/coins", super::super::walk::HOLE);
        assert!(served("PATCH", &untold) == Served::Perhaps);
    }
}
