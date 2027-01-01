//! What the evaluator answers, read from its own code: the arms of each `match` over the name of a function or a
//! method. A form that the evaluator gets tomorrow is here without writing it twice.
use quote::ToTokens;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use syn::parse::Parser as _;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{BinOp, Expr, Item, Lit, Pat, Token};

/// Some names, or any.
pub type Names = Option<BTreeSet<String>>;

/// The kinds of value that a pattern takes, one letter each: n(ull), b(ool), i(nt), f(loat), t(ext), a(rray),
/// o(bject), c(allback); none for any.
pub type Kinds = Option<String>;

#[derive(Clone, Debug, Default)]
pub struct Arm {
    pub class: Names,
    pub name: Names,
    pub least: usize,
    pub most: Option<usize>,
    pub kinds: Vec<Kinds>,
    /// What the value is that has the method: `Case`, `Response`, `Model`...
    pub on: Option<&'static str>,
    /// It answers that it needs PHP: why.
    pub refuses: Option<String>,
    /// What it notes for a case that fails: `skip("...")`.
    pub notes: Option<String>,
    /// It asks more than its pattern says.
    pub guarded: bool,
    /// Another function of the evaluator decides.
    pub asks: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Function,
    Static,
    Method,
    /// `new Class(...)`: the names are the classes.
    New,
}

pub struct Table {
    pub sort: Sort,
    pub arms: Vec<Arm>,
}

#[derive(Default)]
pub struct Tables {
    /// By module and function: `facades::static_call`.
    pub all: BTreeMap<String, Table>,
    /// Those that the evaluator asks of any name, and not from the arm of one.
    pub open: BTreeSet<String>,
}

/// The methods of these functions are of one kind of value.
const OWNERS: &[(&str, &str)] = &[
    ("query_method", "Query"),
    ("relation_method", "Query"),
    ("pivot", "Query"),
    ("collected", "List"),
    ("factory_method", "Factory"),
    ("of_factory", "Factory"),
    ("time_method", "Text"),
    ("json_api_method", "JsonApi"),
    ("storage_method", "Disk"),
    ("http_request_method", "HttpRequest"),
    ("own_method", "Model"),
    ("role_method", "Model"),
    ("enum_method", "Text"),
    ("format", "Faker"),
];

pub fn read(sources: &[(String, String)]) -> anyhow::Result<Tables> {
    let mut files = Vec::new();
    for (module, code) in sources {
        files.push((module.clone(), syn::parse_file(code)?));
    }
    let mut words = Words::default();
    for (module, file) in &files {
        words.module.clone_from(module);
        words.visit_file(file);
    }
    let mut tables = Tables::default();
    for (module, file) in &files {
        functions(module, &file.items, &words, &mut tables);
    }
    // Who asks whom with the name as it came, from the functions that a step reaches.
    let known: BTreeSet<String> = tables.all.keys().cloned().collect();
    for table in tables.all.values_mut() {
        for arm in &mut table.arms {
            arm.asks.retain(|name| known.contains(name));
        }
    }
    let asked: BTreeSet<String> = tables
        .all
        .values()
        .flat_map(|table| table.arms.iter())
        .filter(|arm| arm.name.is_none() && (arm.class.is_some() || arm.on.is_some()))
        .flat_map(|arm| arm.asks.iter().cloned())
        .collect();
    tables.open = known.difference(&asked).cloned().collect();
    Ok(tables)
}

/// The constants with a text or a list of texts. Two files may give the same name to different ones: each has its own
/// before those of the others, and a module within a file has its own before those of the file.
#[derive(Default)]
struct Words {
    all: HashMap<String, Vec<String>>,
    own: HashMap<(String, String), Vec<String>>,
    /// The module or the file that each module is in.
    outer: HashMap<String, String>,
    module: String,
}

impl Words {
    fn get(&self, module: &str, name: &syn::Ident) -> Option<&Vec<String>> {
        let name = name.to_string();
        let mut module = Some(module.to_owned());
        while let Some(within) = module {
            module = self.outer.get(&within).cloned();
            if let Some(own) = self.own.get(&(within, name.clone())) {
                return Some(own);
            }
        }
        self.all.get(&name)
    }
}

impl<'a> Visit<'a> for Words {
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        let name = item.ident.to_string();
        if name == "rust_backend" || name == self.module {
            return visit::visit_item_mod(self, item);
        }
        let outer = std::mem::replace(&mut self.module, name.clone());
        // Two files may have a module of the same name: the first one says where it is.
        self.outer.entry(name).or_insert_with(|| outer.clone());
        visit::visit_item_mod(self, item);
        self.module = outer;
    }
    fn visit_item_const(&mut self, item: &'a syn::ItemConst) {
        let mut found = Texts::default();
        found.visit_expr(&item.expr);
        if !found.0.is_empty() {
            let name = item.ident.to_string();
            self.own
                .insert((self.module.clone(), name.clone()), found.0.clone());
            self.all.insert(name, found.0);
        }
    }
}

#[derive(Default)]
struct Texts(Vec<String>);
impl<'a> Visit<'a> for Texts {
    fn visit_lit_str(&mut self, text: &'a syn::LitStr) {
        self.0.push(text.value());
    }
}

fn functions(module: &str, items: &[Item], words: &Words, tables: &mut Tables) {
    for item in items {
        match item {
            Item::Mod(inner) => {
                if let Some((_, items)) = &inner.content {
                    let name = inner.ident.to_string();
                    let name = if name == "rust_backend" {
                        module
                    } else {
                        &name
                    };
                    functions(name, items, words, tables);
                }
            }
            Item::Fn(function) => add(module, &function.sig, &function.block, words, tables),
            Item::Impl(item) => {
                for member in &item.items {
                    if let syn::ImplItem::Fn(method) = member {
                        add(module, &method.sig, &method.block, words, tables);
                    }
                }
            }
            _ => {}
        }
    }
}

fn add(module: &str, sig: &syn::Signature, block: &syn::Block, words: &Words, tables: &mut Tables) {
    if sig.ident == "start_of" || sig.ident == "moved" {
        return units(module, &sig.ident.to_string(), block, tables);
    }
    if sig.ident == "in_php" {
        return in_words(module, block, tables);
    }
    let mut params = Vec::new();
    for input in &sig.inputs {
        if let syn::FnArg::Typed(param) = input
            && let Pat::Ident(name) = &*param.pat
        {
            params.push((
                name.ident.to_string(),
                param.ty.to_token_stream().to_string(),
            ));
        }
    }
    // Its name is that of the class.
    let makes = sig.ident == "http_exception";
    let Some(name) = params.iter().position(|(name, kind)| {
        !makes
            && kind.contains("str")
            && matches!(name.as_str(), "name" | "method" | "operation" | "formatter")
    }) else {
        return constructor(module, sig, block, words, &params, tables);
    };
    if !params.iter().any(|(_, kind)| {
        kind.contains("[Value]")
            || kind.contains("[Value ]")
            || kind.contains("[Expr]")
            || kind.contains("Vec < Value >")
    }) {
        return;
    }
    let own = sig.ident.to_string();
    let by_class = params
        .iter()
        .any(|(name, _)| matches!(name.as_str(), "class" | "facade"));
    let owner = OWNERS
        .iter()
        .find(|(name, _)| *name == own)
        .map(|(_, on)| *on);
    // `method(class, properties, name, args)` is of an object too, already open.
    let of_object = |name: &str| matches!(name, "target" | "properties");
    let sort = if owner.is_some() || params.iter().any(|(name, _)| of_object(name)) {
        Sort::Method
    } else if by_class {
        Sort::Static
    } else if name == 0 {
        Sort::Function
    } else {
        Sort::Method
    };
    let mut reader = Reader {
        module,
        words,
        name: params[name].0.clone(),
        arms: Vec::new(),
        class: None,
        on: owner,
        of_name: None,
        parts: HashMap::new(),
    };
    reader.visit_block(block);
    tables.all.insert(
        format!("{module}::{own}"),
        Table {
            sort,
            arms: reader.arms,
        },
    );
}

/// The arms of a `match`, each with the texts of its pattern and the first one that it gives.
#[derive(Default)]
struct Given(Vec<(Vec<Vec<String>>, String)>);

impl<'a> Visit<'a> for Given {
    fn visit_arm(&mut self, arm: &'a syn::Arm) {
        let texts = |pat: &Pat| {
            let mut found = Texts::default();
            found.visit_pat(pat);
            found.0
        };
        let cases: Vec<&Pat> = match &arm.pat {
            Pat::Or(or) => or.cases.iter().collect(),
            one => vec![one],
        };
        let mut body = Texts::default();
        body.visit_expr(&arm.body);
        let body = body.0.into_iter().next().unwrap_or_default();
        for case in cases {
            let parts = match case {
                Pat::Tuple(tuple) => tuple.elems.iter().map(texts).collect(),
                one => vec![texts(one)],
            };
            self.0.push((parts, body.clone()));
        }
    }
}

/// What the evaluator has in the words of PHP: `("Str", "kebab") => "fn (string $text) => ..."`. A method of a collection
/// or of a date has the value itself first.
fn in_words(module: &str, block: &syn::Block, tables: &mut Tables) {
    let mut given = Given::default();
    given.visit_block(block);
    for (parts, code) in given.0 {
        let [classes, names] = parts.as_slice() else {
            continue;
        };
        let (least, most) = taken(&code);
        for class in classes {
            let (sort, on, of): (_, _, &[&str]) = match class.as_str() {
                "" => (Sort::Function, None, &[]),
                "Collection" => (Sort::Method, Some("List"), &[]),
                "Date" => (
                    Sort::Method,
                    Some("Text"),
                    &["Date", "Carbon", "CarbonImmutable"],
                ),
                _ => (Sort::Static, None, &[]),
            };
            let mut arm = Arm {
                class: (sort == Sort::Static).then(|| BTreeSet::from([class.clone()])),
                name: Some(names.iter().cloned().collect()),
                least,
                most,
                ..Arm::default()
            };
            // `Carbon::create()` is no method of a date.
            if !of.is_empty() {
                let arm = Arm {
                    class: Some(of.iter().map(|class| (*class).to_owned()).collect()),
                    ..arm.clone()
                };
                push(
                    tables,
                    format!("{module}::in_php::{class}::static"),
                    Sort::Static,
                    arm,
                );
            }
            if on.is_some() {
                arm.on = on;
                arm.least = least.saturating_sub(1);
                arm.most = most.map(|most| most.saturating_sub(1));
            }
            push(tables, format!("{module}::in_php::{class}"), sort, arm);
        }
    }
}

/// `->startOfMonth()` and `->endOfMonth()`, of each unit that has a first moment, and `->addMonths()` and
/// `->subMonth()`, of each one that a date moves by.
fn units(module: &str, own: &str, block: &syn::Block, tables: &mut Tables) {
    let mut given = Given::default();
    given.visit_block(block);
    let units = given.0.iter().flat_map(|(parts, _)| parts.iter().flatten());
    let (names, most) = if own == "start_of" {
        let names = units.flat_map(|unit| [format!("startOf{unit}"), format!("endOf{unit}")]);
        (names.collect(), 0)
    } else {
        let mut names = BTreeSet::new();
        for unit in units {
            let unit = unit[..1].to_uppercase() + &unit[1..];
            for start in ["add", "sub"] {
                for end in ["", "s"] {
                    for overflow in ["", "NoOverflow", "WithoutOverflow", "WithOverflow"] {
                        names.insert(format!("{start}{unit}{end}{overflow}"));
                    }
                }
            }
        }
        (names, 1)
    };
    let arm = Arm {
        name: Some(names),
        most: Some(most),
        on: Some("Text"),
        ..Arm::default()
    };
    push(tables, format!("{module}::{own}"), Sort::Method, arm);
    // `->diffInDays()` divides, with no function of its own: those of months and years are in the words of PHP.
    if own == "start_of" {
        let units = [
            "Microsecond",
            "Millisecond",
            "Second",
            "Minute",
            "Hour",
            "Day",
            "Week",
        ];
        let arm = Arm {
            name: Some(units.iter().map(|unit| format!("diffIn{unit}s")).collect()),
            most: Some(2),
            on: Some("Text"),
            ..Arm::default()
        };
        push(tables, format!("{module}::diff_in"), Sort::Method, arm);
    }
}

fn push(tables: &mut Tables, table: String, sort: Sort, arm: Arm) {
    let new = || Table {
        sort,
        arms: Vec::new(),
    };
    tables.all.entry(table).or_insert_with(new).arms.push(arm);
}

/// The fewest and the most values that a function of PHP takes.
fn taken(code: &str) -> (usize, Option<usize>) {
    let (mut least, mut all, mut depth, mut quoted) = (0, 0, 0, false);
    let mut param = String::new();
    for letter in code.chars() {
        match letter {
            '\'' => quoted = !quoted,
            _ if quoted => {}
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ => {}
        }
        let ends = depth == 0 && letter == ')';
        if !quoted && (ends || depth == 1 && letter == ',') {
            if param.contains("...") {
                return (least, None);
            }
            if param.contains('$') {
                all += 1;
                least += usize::from(!param.contains('='));
            }
            param.clear();
            if ends {
                break;
            }
        } else {
            param.push(letter);
        }
    }
    (least, Some(all))
}

/// The functions that make the object of a `new`.
fn constructor(
    module: &str,
    sig: &syn::Signature,
    block: &syn::Block,
    words: &Words,
    params: &[(String, String)],
    tables: &mut Tables,
) {
    let own = sig.ident.to_string();
    let makes = matches!(
        own.as_str(),
        "construct"
            | "new_of_test"
            | "new_date"
            | "exception"
            | "http_exception"
            | "thrown"
            | "reflection"
    );
    if !makes || !params.iter().any(|(name, _)| name == "class") {
        return;
    }
    let mut reader = Reader {
        module,
        words,
        // That one gets the class without its namespace too.
        name: if own == "http_exception" {
            "name"
        } else {
            "class"
        }
        .into(),
        arms: Vec::new(),
        class: None,
        on: None,
        of_name: None,
        parts: HashMap::new(),
    };
    reader.visit_block(block);
    reader.arms.retain(|arm| arm.name.is_some());
    tables.all.insert(
        format!("{module}::{own}"),
        Table {
            sort: Sort::New,
            arms: reader.arms,
        },
    );
}

struct Reader<'a> {
    module: &'a str,
    words: &'a Words,
    name: String,
    arms: Vec<Arm>,
    class: Names,
    on: Option<&'static str>,
    /// Inside of what the evaluator does for these names.
    of_name: Names,
    /// Variables with a part of the name: `name.trim_start_matches("sub")`.
    parts: HashMap<String, Vec<String>>,
}

enum Role {
    Name,
    Class,
    Args,
    Other,
}

impl Reader<'_> {
    /// `name.trim_start_matches("sub").trim_start_matches("add").trim_end_matches('s')`: what it takes off.
    fn part(&self, expr: &Expr) -> Option<Vec<String>> {
        if let Expr::Path(path) = expr {
            return self.parts.get(&path.path.get_ident()?.to_string()).cloned();
        }
        let mut starts = Vec::new();
        let mut ends = false;
        let mut at = expr;
        while let Expr::MethodCall(call) = at {
            let mut texts = Texts::default();
            call.args.iter().for_each(|arg| texts.visit_expr(arg));
            match call.method.to_string().as_str() {
                "trim_start_matches" => starts.extend(texts.0),
                "trim_end_matches" => ends = true,
                _ => return None,
            }
            at = &call.receiver;
        }
        let of_name = matches!(at, Expr::Path(path) if path.path.is_ident(&self.name));
        if ends && starts.is_empty() {
            starts.push(String::new());
        }
        (of_name && !starts.is_empty()).then_some(starts)
    }

    /// The whole names of `match` over a part: `subMonth`, `addMonths`.
    fn whole(&mut self, starts: &[String], pat: &Pat) {
        let Some(texts) = self.texts(pat) else { return };
        let names = starts
            .iter()
            .flat_map(|start| {
                texts
                    .iter()
                    .flat_map(move |text| [format!("{start}{text}"), format!("{start}{text}s")])
            })
            .collect();
        self.arms.push(Arm {
            class: self.class.clone(),
            name: Some(names),
            on: self.on,
            ..Arm::default()
        });
    }

    fn role(&self, expr: &Expr) -> Role {
        let code = expr.to_token_stream().to_string();
        let has = |word: &str| {
            code.split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|part| part == word)
        };
        if has("args") || has("rest") || has("values") {
            Role::Args
        } else if has(&self.name) {
            Role::Name
        } else if has("class") || has("facade") {
            Role::Class
        } else {
            Role::Other
        }
    }

    fn texts(&self, pat: &Pat) -> Names {
        let mut found = BTreeSet::new();
        self.collect(pat, &mut found).then_some(found)
    }

    // False for a pattern that takes any text.
    fn collect(&self, pat: &Pat, found: &mut BTreeSet<String>) -> bool {
        match pat {
            Pat::Lit(lit) => match &lit.lit {
                Lit::Str(text) => {
                    found.insert(text.value());
                    true
                }
                // `true`, of what a function says of the class: it names none.
                _ => false,
            },
            Pat::Or(any) => any.cases.iter().all(|case| self.collect(case, found)),
            Pat::Paren(inner) => self.collect(&inner.pat, found),
            Pat::Reference(inner) => self.collect(&inner.pat, found),
            Pat::Ident(name) => match &name.subpat {
                Some((_, inner)) => self.collect(inner, found),
                None => match self.words.get(self.module, &name.ident) {
                    Some(texts) => {
                        found.extend(texts.iter().cloned());
                        true
                    }
                    None => false,
                },
            },
            Pat::Path(path) => match path
                .path
                .segments
                .last()
                .and_then(|part| self.words.get(self.module, &part.ident))
            {
                Some(texts) => {
                    found.extend(texts.iter().cloned());
                    true
                }
                None => false,
            },
            Pat::TupleStruct(inner) if inner.path.is_ident("Some") => {
                inner.elems.iter().all(|pat| self.collect(pat, found))
            }
            _ => false,
        }
    }

    fn arm(
        &self,
        roles: &[Role],
        pat: &Pat,
        guard: Option<&Expr>,
        body: Option<&Expr>,
        out: &mut Vec<Arm>,
    ) {
        match pat {
            Pat::Or(any) if roles.len() > 1 => {
                for case in &any.cases {
                    self.arm(roles, case, guard, body, out);
                }
                return;
            }
            Pat::Paren(inner) => return self.arm(roles, &inner.pat, guard, body, out),
            _ => {}
        }
        let mut arm = Arm {
            on: self.on,
            class: self.class.clone(),
            name: self.of_name.clone(),
            ..Arm::default()
        };
        let alone;
        let parts: Vec<&Pat> = match pat {
            Pat::Tuple(parts) if roles.len() > 1 => parts.elems.iter().collect(),
            _ => {
                alone = [pat];
                alone.to_vec()
            }
        };
        let mut named = false;
        for (index, role) in roles.iter().enumerate() {
            let part = parts.get(index).copied();
            match role {
                Role::Name => {
                    named = true;
                    if let Some(names) = part.and_then(|part| self.texts(part)) {
                        arm.name = Some(names);
                    }
                }
                Role::Class => {
                    if let Some(class) = part.and_then(|part| self.texts(part)) {
                        arm.class = Some(class);
                    }
                }
                Role::Args => {
                    if let Some(part) = part {
                        self.arguments(part, &mut arm);
                    }
                }
                Role::Other => {}
            }
        }
        if let Some(guard) = guard {
            let before = arm.name.is_some();
            self.guard(guard, &mut arm);
            arm.guarded = true;
            // `[path] if is(class, TEMPLATE)`: the name is only in what it asks.
            named |= !before && arm.name.is_some();
        }
        // Of the arms for any name, only those that ask somebody else say something.
        if let Some(body) = body {
            arm.refuses = refusal(body);
            arm.notes = note(body);
            if arm.name.is_none() {
                arm.asks = calls(self.module, body);
                if arm.refuses.is_none() && arm.asks.is_empty() && arm.class.is_none() {
                    return;
                }
            }
        } else if arm.name.is_none() {
            return;
        }
        if named {
            out.push(arm);
        }
    }

    fn arguments(&self, pat: &Pat, arm: &mut Arm) {
        match pat {
            Pat::Slice(slice) => {
                let rest = slice.elems.iter().any(is_rest);
                arm.least = slice.elems.len() - usize::from(rest);
                arm.most = (!rest).then_some(arm.least);
                arm.kinds = slice
                    .elems
                    .iter()
                    .take_while(|pat| !is_rest(pat))
                    .map(kinds)
                    .collect();
            }
            Pat::Or(any) => {
                let mut parts = any.cases.iter().map(|case| {
                    let mut part = Arm::default();
                    self.arguments(case, &mut part);
                    part
                });
                let Some(first) = parts.next() else { return };
                (arm.least, arm.most) =
                    parts.fold((first.least, first.most), |(least, most), part| {
                        (
                            least.min(part.least),
                            most.zip(part.most).map(|(a, b)| a.max(b)),
                        )
                    });
            }
            Pat::Ident(name) => {
                if let Some((_, inner)) = &name.subpat {
                    self.arguments(inner, arm);
                }
            }
            _ => {}
        }
    }

    /// `if rest.len() <= 1`, `if class == "X"`: what else the arm asks.
    fn guard(&self, guard: &Expr, arm: &mut Arm) {
        match guard {
            Expr::Binary(both) if matches!(both.op, BinOp::And(_)) => {
                self.guard(&both.left, arm);
                self.guard(&both.right, arm);
            }
            Expr::Binary(test) => {
                let left = test.left.to_token_stream().to_string();
                if let (true, Expr::Lit(lit)) = (left.ends_with("len ()"), &*test.right)
                    && let Lit::Int(number) = &lit.lit
                    && let Ok(number) = number.base10_parse::<usize>()
                {
                    // `[class, rest @ ..] if rest.len() <= 1`, but of all of them `args.len()`.
                    let base = if arm.most.is_none() && !left.starts_with("args") {
                        arm.least
                    } else {
                        0
                    };
                    match test.op {
                        BinOp::Le(_) => arm.most = Some(base + number),
                        BinOp::Lt(_) => arm.most = Some(base + number.saturating_sub(1)),
                        BinOp::Eq(_) => {
                            (arm.least, arm.most) = (base + number, Some(base + number))
                        }
                        BinOp::Ge(_) => arm.least = base + number,
                        _ => {}
                    }
                }
                self.tested(guard, arm);
            }
            _ => self.tested(guard, arm),
        }
    }

    fn tested(&self, test: &Expr, arm: &mut Arm) {
        let (class, name) = self.condition(test);
        if class.is_some() {
            arm.class = class;
        }
        if name.is_some() && arm.name.is_none() {
            arm.name = name;
        }
    }

    /// The classes and the names that a condition lets pass.
    fn condition(&self, test: &Expr) -> (Names, Names) {
        match test {
            Expr::Paren(inner) => self.condition(&inner.expr),
            Expr::Binary(both) if matches!(both.op, BinOp::And(_)) => {
                let (one, other) = (self.condition(&both.left), self.condition(&both.right));
                (one.0.or(other.0), one.1.or(other.1))
            }
            Expr::Binary(either) if matches!(either.op, BinOp::Or(_)) => {
                let (one, other) = (self.condition(&either.left), self.condition(&either.right));
                let both = |one: Names, other: Names| {
                    one.zip(other)
                        .map(|(one, other)| one.union(&other).cloned().collect())
                };
                (both(one.0, other.0), both(one.1, other.1))
            }
            Expr::Binary(test) if matches!(test.op, BinOp::Eq(_)) => {
                let found = match &*test.right {
                    Expr::Lit(lit) => match &lit.lit {
                        Lit::Str(text) => Some(BTreeSet::from([text.value()])),
                        _ => None,
                    },
                    Expr::Path(path) => path
                        .path
                        .segments
                        .last()
                        .and_then(|part| self.words.get(self.module, &part.ident))
                        .map(|texts| texts.iter().cloned().collect()),
                    _ => None,
                };
                self.told(&test.left, found)
            }
            // `is(class, DOCUMENT)`
            Expr::Call(call)
                if call.args.len() == 2
                    && matches!(&*call.func, Expr::Path(path) if path.path.is_ident("is")) =>
            {
                let found = match &call.args[1] {
                    Expr::Path(path) => path
                        .path
                        .segments
                        .last()
                        .and_then(|part| self.words.get(self.module, &part.ident))
                        .map(|texts| texts.iter().cloned().collect()),
                    _ => None,
                };
                self.told(&call.args[0], found)
            }
            Expr::MethodCall(call) if call.method == "contains" && call.args.len() == 1 => {
                let mut texts = Texts::default();
                texts.visit_expr(&call.receiver);
                if let Expr::Path(path) = &*call.receiver
                    && let Some(known) = path
                        .path
                        .segments
                        .last()
                        .and_then(|part| self.words.get(self.module, &part.ident))
                {
                    texts.0.extend(known.iter().cloned());
                }
                self.told(
                    &call.args[0],
                    (!texts.0.is_empty()).then(|| texts.0.into_iter().collect()),
                )
            }
            Expr::Macro(call) if call.mac.path.is_ident("matches") => match matched(&call.mac) {
                Some((value, pat, _)) => {
                    let found = self.texts(&pat);
                    match (&value, &pat) {
                        (Expr::Tuple(values), Pat::Tuple(pats)) => {
                            let mut out = (None, None);
                            for (value, pat) in values.elems.iter().zip(&pats.elems) {
                                let part = self.told(value, self.texts(pat));
                                out = (out.0.or(part.0), out.1.or(part.1));
                            }
                            out
                        }
                        _ => self.told(&value, found),
                    }
                }
                None => (None, None),
            },
            _ => (None, None),
        }
    }

    fn told(&self, of: &Expr, found: Names) -> (Names, Names) {
        match self.role(of) {
            Role::Class => (found, None),
            Role::Name => (None, found),
            _ => (None, None),
        }
    }

    /// What the value is, where the evaluator asks it before it looks for the method.
    fn receiver(&self, test: &Expr) -> Option<&'static str> {
        let code = test.to_token_stream().to_string();
        // `if *key == text("__travel")`, among those of an array: it is that, and not a list.
        let marked = self.on == Some("List") && code.contains("\"__");
        if code.starts_with('!') || !marked && self.on.is_some_and(|on| on != "Object") {
            return self.on;
        }
        const SIGNS: &[(&str, &str)] = &[
            ("target == Object (u64 :: MAX)", "Case"),
            ("response_of (target)", "Response"),
            ("\"__config\"", "Config"),
            ("\"__faker\"", "Faker"),
            ("\"__http_request\"", "HttpRequest"),
            ("\"__query\"", "Query"),
            ("\"__factory\"", "Factory"),
            ("\"__jsonapi\"", "JsonApi"),
            ("\"__disk\"", "Disk"),
            ("\"__travel\"", "Travel"),
            ("\"__relation\"", "Query"),
            ("let Text (time) = target", "Text"),
            ("let Array (items) = target", "List"),
            ("model (target)", "Model"),
            ("plain_object (target)", "Object"),
        ];
        SIGNS
            .iter()
            .find(|(sign, _)| code.contains(sign))
            .map(|(_, on)| *on)
            .or(self.on)
    }

    fn within(&mut self, test: Option<&Expr>, visit: impl FnOnce(&mut Self)) {
        let before = (self.class.clone(), self.on, self.of_name.clone());
        if let Some(test) = test {
            let (class, name) = self.condition(test);
            self.on = self.receiver(test);
            if class.is_some() {
                self.class = class;
            }
            if name.is_some() {
                self.of_name = name;
            }
        }
        visit(self);
        (self.class, self.on, self.of_name) = before;
    }

    fn matched(
        &mut self,
        on: &Expr,
        pat: &Pat,
        guard: Option<&Expr>,
        body: Option<&Expr>,
    ) -> Option<(Names, Names)> {
        let roles: Vec<Role> = match on {
            Expr::Tuple(parts) => parts.elems.iter().map(|part| self.role(part)).collect(),
            alone => vec![self.role(alone)],
        };
        let mut arms = Vec::new();
        self.arm(&roles, pat, guard, body, &mut arms);
        // A class alone: what is inside is of it.
        let inside = match (roles.as_slice(), arms.first()) {
            ([Role::Class], _) => Some((self.texts(pat), None)),
            (_, Some(arm)) => Some((arm.class.clone(), arm.name.clone())),
            _ => None,
        };
        self.arms.extend(arms);
        inside
    }
}

impl<'a> Visit<'a> for Reader<'_> {
    fn visit_expr_match(&mut self, found: &'a syn::ExprMatch) {
        self.visit_expr(&found.expr);
        if let Some(starts) = self.part(&found.expr) {
            found
                .arms
                .iter()
                .for_each(|arm| self.whole(&starts, &arm.pat));
        }
        for arm in &found.arms {
            let guard = arm.guard.as_ref().map(|(_, guard)| &**guard);
            let inside = self.matched(&found.expr, &arm.pat, guard, Some(&arm.body));
            let before = (self.class.clone(), self.of_name.clone());
            if let Some((class, name)) = inside {
                self.class = class.or(before.0.clone());
                self.of_name = name.or(before.1.clone());
            }
            // The arms inside of one that is found already only say more of it.
            self.visit_expr(&arm.body);
            (self.class, self.of_name) = before;
        }
    }

    fn visit_expr_if(&mut self, found: &'a syn::ExprIf) {
        let mut lets = Vec::new();
        conditions(&found.cond, &mut lets);
        let test: &Expr = &found.cond;
        // `if let ("x", [a]) = (name, args)`
        let mut inside = None;
        for part in &lets {
            if let Expr::Let(part) = part {
                inside = inside.or(self.matched(&part.expr, &part.pat, None, None));
            }
        }
        if lets.iter().all(|part| !matches!(part, Expr::Let(_)))
            && refusal_block(&found.then_branch).is_none()
        {
            let (class, name) = self.condition(test);
            if name.is_some() && !leaves(&found.then_branch) {
                self.arms.push(Arm {
                    class: class.or(self.class.clone()),
                    name,
                    on: self.receiver(test),
                    ..Arm::default()
                });
            }
        }
        // `if matches!(unit, "Month" | "Year")`, of a part of the name.
        self.visit_expr(test);
        self.within(Some(test), |this| {
            if let Some((class, name)) = inside {
                this.class = class.or(this.class.clone());
                this.of_name = name.or(this.of_name.clone());
            }
            this.visit_block(&found.then_branch);
        });
        if let Some((_, other)) = &found.else_branch {
            self.visit_expr(other);
        }
    }

    fn visit_block(&mut self, block: &'a syn::Block) {
        let before = (self.class.clone(), self.on, self.of_name.clone());
        for stmt in &block.stmts {
            // `if !matches!(class, "File" | ...) { return Ok(None); }`: the rest is of those.
            if let syn::Stmt::Expr(Expr::If(found), _) = stmt
                && leaves(&found.then_branch)
                && found.else_branch.is_none()
            {
                let mut parts = Vec::new();
                either(&found.cond, &mut parts);
                for part in parts {
                    let test = match part {
                        Expr::Unary(not) if matches!(not.op, syn::UnOp::Not(_)) => {
                            self.condition(&not.expr)
                        }
                        Expr::Binary(test) if matches!(test.op, BinOp::Ne(_)) => {
                            let mut test = test.clone();
                            test.op = BinOp::Eq(Default::default());
                            self.condition(&Expr::Binary(test))
                        }
                        _ => continue,
                    };
                    self.class = test.0.or(self.class.take());
                    self.of_name = test.1.or(self.of_name.take());
                }
            }
            self.visit_stmt(stmt);
        }
        (self.class, self.on, self.of_name) = before;
    }

    fn visit_local(&mut self, local: &'a syn::Local) {
        if let (Pat::Ident(name), Some(init)) = (&local.pat, &local.init)
            && let Some(starts) = self.part(&init.expr)
        {
            self.parts.insert(name.ident.to_string(), starts);
        }
        visit::visit_local(self, local);
    }

    fn visit_macro(&mut self, call: &'a syn::Macro) {
        if call.path.is_ident("matches")
            && let Some((value, pat, _)) = matched(call)
            && let Some(starts) = self.part(&value)
        {
            self.whole(&starts, &pat);
        }
    }

    fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
        // What it asks of others with the name as it came.
        if self.of_name.is_none()
            && call.args.iter().any(|arg| {
                let code = arg.to_token_stream().to_string();
                code == self.name || code == format!("& {}", self.name)
            })
            && let Some(asked) = path_of(self.module, &call.func)
        {
            self.arms.push(Arm {
                class: self.class.clone(),
                on: self.on,
                asks: vec![asked],
                ..Arm::default()
            });
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_item(&mut self, _: &'a Item) {}
}

fn leaves(block: &syn::Block) -> bool {
    let code = block.to_token_stream().to_string();
    matches!(
        code.as_str(),
        "{ return Ok (None) ; }" | "{ return None ; }" | "{ return Ok (None) }"
    )
}

fn refusal_block(block: &syn::Block) -> Option<String> {
    match block.stmts.as_slice() {
        [syn::Stmt::Expr(expr, _)] => refusal(expr),
        _ => None,
    }
}

/// The reason of an arm that only says that it needs PHP.
fn refusal(body: &Expr) -> Option<String> {
    let body = match body {
        Expr::Block(block) if block.block.stmts.len() == 1 => match &block.block.stmts[0] {
            syn::Stmt::Expr(expr, _) => expr,
            _ => return None,
        },
        body => body,
    };
    let body = match body {
        Expr::Return(value) => value.expr.as_deref()?,
        body => body,
    };
    let Expr::Call(call) = body else { return None };
    if !matches!(&*call.func, Expr::Path(path) if path.path.is_ident("Err")) {
        return None;
    }
    let code = call.to_token_stream();
    if code.to_string().contains("Failed") {
        return None;
    }
    first_text(code)
}

/// What an arm says with `skip()` whatever it is given.
fn note(body: &Expr) -> Option<String> {
    struct Notes(Option<String>);
    impl<'a> Visit<'a> for Notes {
        fn visit_expr_match(&mut self, _: &'a syn::ExprMatch) {}
        fn visit_expr_if(&mut self, _: &'a syn::ExprIf) {}
        fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
            if matches!(&*call.func, Expr::Path(path) if path.path.segments.last().is_some_and(|part| part.ident == "skip"))
            {
                self.0 = first_text(call.args.to_token_stream());
            }
            visit::visit_expr_call(self, call);
        }
    }
    let mut notes = Notes(None);
    notes.visit_expr(body);
    notes.0
}

fn first_text(code: proc_macro2::TokenStream) -> Option<String> {
    code.into_iter().find_map(|token| match token {
        proc_macro2::TokenTree::Group(group) => first_text(group.stream()),
        proc_macro2::TokenTree::Literal(lit) => match Lit::new(lit) {
            Lit::Str(text) => Some(text.value()),
            _ => None,
        },
        _ => None,
    })
}

struct Calls<'a>(&'a str, Vec<String>);
impl<'a> Visit<'a> for Calls<'_> {
    fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
        self.1.extend(path_of(self.0, &call.func));
        visit::visit_expr_call(self, call);
    }
}

fn calls(module: &str, body: &Expr) -> Vec<String> {
    let mut calls = Calls(module, Vec::new());
    calls.visit_expr(body);
    calls.1
}

fn path_of(module: &str, called: &Expr) -> Option<String> {
    let Expr::Path(path) = called else {
        return None;
    };
    let parts: Vec<String> = path
        .path
        .segments
        .iter()
        .map(|part| part.ident.to_string())
        .collect();
    let own = parts.last()?;
    let module = match parts.len() {
        1 => module.to_owned(),
        count => match parts[count - 2].as_str() {
            "self" => module.to_owned(),
            "super" | "rust_backend" => "backend".to_owned(),
            "data" => "models".to_owned(),
            other => other.to_owned(),
        },
    };
    Some(format!("{module}::{own}"))
}

fn conditions<'a>(test: &'a Expr, found: &mut Vec<&'a Expr>) {
    match test {
        Expr::Binary(both) if matches!(both.op, BinOp::And(_)) => {
            conditions(&both.left, found);
            conditions(&both.right, found);
        }
        other => found.push(other),
    }
}

fn either<'a>(test: &'a Expr, found: &mut Vec<&'a Expr>) {
    match test {
        Expr::Binary(both) if matches!(both.op, BinOp::Or(_)) => {
            either(&both.left, found);
            either(&both.right, found);
        }
        other => found.push(other),
    }
}

/// `matches!(value, pattern if guard)`
fn matched(call: &syn::Macro) -> Option<(Expr, Pat, Option<Expr>)> {
    let parser = |input: syn::parse::ParseStream| {
        let value = input.parse::<Expr>()?;
        input.parse::<Token![,]>()?;
        let pat = Pat::parse_multi_with_leading_vert(input)?;
        let guard = if input.peek(Token![if]) {
            input.parse::<Token![if]>()?;
            Some(input.parse::<Expr>()?)
        } else {
            None
        };
        let _ = input.parse::<Option<Token![,]>>()?;
        Ok((value, pat, guard))
    };
    parser.parse2(call.tokens.clone()).ok()
}

fn is_rest(pat: &Pat) -> bool {
    match pat {
        Pat::Rest(_) => true,
        Pat::Ident(name) => {
            matches!(&name.subpat, Some((_, inner)) if matches!(**inner, Pat::Rest(_)))
        }
        _ => false,
    }
}

fn kinds(pat: &Pat) -> Kinds {
    match pat {
        Pat::Ident(name) => match &name.subpat {
            Some((_, inner)) => kinds(inner),
            None if name.ident == "Null" => Some("n".into()),
            None => None,
        },
        Pat::Path(path) if path.path.is_ident("Null") => Some("n".into()),
        Pat::Paren(inner) => kinds(&inner.pat),
        Pat::Or(any) => any.cases.iter().map(kinds).collect::<Option<String>>(),
        Pat::TupleStruct(of) => {
            let name = of.path.segments.last()?.ident.to_string();
            let kind = match name.as_str() {
                "Bool" => "b",
                "Int" => "i",
                "Float" => "f",
                "Text" => "t",
                "Array" => "a",
                "Object" => "o",
                "Callback" => "c",
                _ => return None,
            };
            Some(kind.into())
        }
        _ => None,
    }
}

/// The names of a `const SERVICES: [&str; 2] = ["OrderService", ...]` of the helpers, which they go through to say what
/// `resolve()` gives of each one.
pub fn services(code: &str) -> anyhow::Result<BTreeSet<String>> {
    let mut words = Words::default();
    words.visit_file(&syn::parse_file(code)?);
    let is_class = |text: &String| {
        text.starts_with(|first: char| first.is_ascii_uppercase())
            && text.chars().all(|letter| letter.is_ascii_alphanumeric())
    };
    Ok(words
        .all
        .into_values()
        .filter(|texts| texts.iter().all(is_class))
        .flatten()
        .collect())
}

/// The functions of PHP that the translation takes out of the tests: `called($x, ['set_time_limit', ...])` before it
/// removes the statement.
pub fn removed(translation: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for line in translation
        .lines()
        .filter(|line| line.contains("REMOVE_NODE"))
    {
        let Some((_, names)) = line.split_once("called($x,[") else {
            continue;
        };
        let names = names.split(']').next().unwrap_or_default();
        found.extend(
            names
                .split(',')
                .map(|name| name.trim_matches('\'').to_owned()),
        );
    }
    found
}

/// The checks that the translation writes itself, by the names that compiler.php compares: `'assertGuest'` and
/// `'toMatchArray'`. It leaves to PHP, and says so, a case with a form of one that it doesn't write.
pub fn written(compiler: &str) -> BTreeSet<String> {
    let of_check = |name: &str| {
        ["assert", "to"].iter().any(|start| {
            name.strip_prefix(start)
                .is_some_and(|rest| rest.starts_with(|first: char| first.is_ascii_uppercase()))
        }) && name.bytes().all(|byte| byte.is_ascii_alphanumeric())
    };
    compiler
        .split('\'')
        .filter(|name| of_check(name))
        .map(str::to_owned)
        .collect()
}

/// The names that a file of the project's helpers registers: the texts that begin a pair. And those of the methods that
/// it gives to an object, as `toSql()`.
pub fn helpers(code: &str) -> anyhow::Result<BTreeSet<String>> {
    let file = syn::parse_file(code)?;
    let mut found = Pairs(BTreeSet::new());
    found.visit_file(&file);
    let mut texts = Vec::new();
    // By their tokens: `vec![…]` is a macro, and what it holds isn't parsed.
    let tokens = code
        .parse::<proc_macro2::TokenStream>()
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    all_texts(tokens, &mut texts);
    let is_method = |text: &String| {
        text.strip_suffix("()").is_some_and(|name| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|letter| letter.is_alphanumeric() || letter == '_')
        })
    };
    found.0.extend(texts.into_iter().filter(is_method));
    let mut made = Made::default();
    made.visit_file(&file);
    let Made { ends, given } = made;
    for (name, texts) in given {
        for end in ends.get(&name).into_iter().flatten() {
            found
                .0
                .extend(texts.iter().map(|text| format!("{text}{end}")));
        }
    }
    Ok(found.0)
}

/// The macros of a file that write names of helpers: `concat!($class, "->validate")`, for each text that they are given.
#[derive(Default)]
struct Made {
    ends: HashMap<String, Vec<String>>,
    given: Vec<(String, Vec<String>)>,
}
impl<'a> Visit<'a> for Made {
    fn visit_item_macro(&mut self, item: &'a syn::ItemMacro) {
        if let Some(name) = &item.ident {
            let ends = ends_of(item.mac.tokens.clone());
            self.ends.insert(name.to_string(), ends);
        }
        visit::visit_item_macro(self, item);
    }

    fn visit_macro(&mut self, call: &'a syn::Macro) {
        if let Some(name) = call.path.get_ident() {
            let mut texts = Vec::new();
            all_texts(call.tokens.clone(), &mut texts);
            self.given.push((name.to_string(), texts));
        }
    }
}

fn ends_of(code: proc_macro2::TokenStream) -> Vec<String> {
    let tokens: Vec<_> = code.into_iter().collect();
    let mut found = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        let proc_macro2::TokenTree::Group(group) = token else {
            continue;
        };
        let is_concat = at > 1 && tokens[at - 2].to_string() == "concat";
        if is_concat && group.stream().to_string().starts_with('$') {
            all_texts(group.stream(), &mut found);
        } else {
            found.extend(ends_of(group.stream()));
        }
    }
    found
}

fn all_texts(code: proc_macro2::TokenStream, found: &mut Vec<String>) {
    for token in code {
        match token {
            proc_macro2::TokenTree::Group(group) => all_texts(group.stream(), found),
            proc_macro2::TokenTree::Literal(lit) => {
                if let Lit::Str(text) = Lit::new(lit) {
                    found.push(text.value());
                }
            }
            _ => {}
        }
    }
}

struct Pairs(BTreeSet<String>);
impl<'a> Visit<'a> for Pairs {
    fn visit_expr_tuple(&mut self, pair: &'a syn::ExprTuple) {
        if let (2, Some(Expr::Lit(name))) = (pair.elems.len(), pair.elems.first())
            && let Lit::Str(name) = &name.lit
            && matches!(
                pair.elems[1],
                Expr::Closure(_)
                    | Expr::Path(_)
                    | Expr::Cast(_)
                    | Expr::Call(_)
                    | Expr::Reference(_)
            )
        {
            self.0.insert(name.value());
        }
        visit::visit_expr_tuple(self, pair);
    }

    fn visit_macro(&mut self, call: &'a syn::Macro) {
        if let Ok(items) =
            Punctuated::<Expr, Token![,]>::parse_terminated.parse2(call.tokens.clone())
        {
            for item in &items {
                // The tree is of this function, and only its texts stay.
                Pairs::own(self, item);
            }
        }
    }
}
impl Pairs {
    fn own(&mut self, item: &Expr) {
        let mut inner = Pairs(BTreeSet::new());
        inner.visit_expr(item);
        self.0.extend(inner.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVALUATOR: &str = r#"
        pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
            Ok(Some(match (name, args) {
                ("trim" | "ltrim", [value @ Text(_), rest @ ..]) if rest.len() <= 1 => trimmed(value)?,
                ("serialize", [Object(_)]) => return Err("needs PHP (serialize() of an object)".into()),
                ("serialize", [value]) => serialized(value)?,
                _ => return Ok(None),
            }))
        }
        fn time_method(target: &Value, name: &str, args: &[Value]) -> Result<Value> {
            let unit = name.trim_start_matches("sub").trim_start_matches("add").trim_end_matches('s');
            if matches!(unit, "Month" | "Year") {
                return moved(target);
            }
            Err("no".into())
        }
        pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
            Ok(Some(match (class, name, args) {
                ("DB", "listen", [Callback(_)]) => {
                    skip("DB::listen(): it hears other queries".into());
                    Null
                }
                _ => return Ok(None),
            }))
        }
    "#;

    fn arms(table: &str) -> Vec<Arm> {
        let tables = read(&[("language".to_owned(), EVALUATOR.to_owned())]).unwrap();
        tables
            .all
            .into_iter()
            .find(|(name, _)| name == table)
            .unwrap()
            .1
            .arms
    }

    fn named(arms: &[Arm], name: &str) -> Vec<(usize, Option<usize>, bool)> {
        let of_name = arms
            .iter()
            .filter(|arm| arm.name.as_ref().is_some_and(|names| names.contains(name)));
        of_name
            .map(|arm| (arm.least, arm.most, arm.refuses.is_some()))
            .collect()
    }

    #[test]
    fn the_arms_of_the_evaluator_tell_what_it_takes() {
        let functions = arms("language::function");
        assert_eq!(named(&functions, "ltrim"), [(1, Some(2), false)]);
        assert_eq!(
            named(&functions, "serialize"),
            [(1, Some(1), true), (1, Some(1), false)]
        );
        assert_eq!(named(&functions, "unserialize"), []);
    }

    #[test]
    fn each_file_has_its_own_constants() {
        let of = |class: &str| {
            format!(
                r#"
                const DOCUMENT: &str = "{class}";
                fn construct(class: &str, args: &[Value]) -> Option<Value> {{
                    match args {{
                        [] if is(class, DOCUMENT) => Some(Null),
                        _ => None,
                    }}
                }}
                fn method(target: &Value, name: &str, args: &[Value]) -> Option<Value> {{
                    match (class.as_str(), name, args) {{
                        (DOCUMENT, "save", [path]) => Some(Null),
                        _ => None,
                    }}
                }}
                "#
            )
        };
        let sources = [
            ("word".to_owned(), of("Word")),
            ("xml".to_owned(), of("Xml")),
        ];
        let tables = read(&sources).unwrap();
        for (module, class) in [("word", "Word"), ("xml", "Xml")] {
            let class = Some(BTreeSet::from([class.to_owned()]));
            assert_eq!(
                tables.all[&format!("{module}::construct")].arms[0].name,
                class
            );
            assert_eq!(
                tables.all[&format!("{module}::method")].arms[0].class,
                class
            );
        }
    }

    /// `may_be_thrown(&class)` is no class by its name.
    #[test]
    fn what_is_asked_of_a_class_is_no_name_of_it() {
        let code = r#"
            fn method(target: &Value, name: &str, args: &[Value]) -> Option<Value> {
                if let ("getMessage" | "getCode", [], true) = (name, args, may_be_thrown(&class)) {
                    return Some(Null);
                }
                None
            }
        "#;
        let tables = read(&[("language".to_owned(), code.to_owned())]).unwrap();
        let arms = &tables.all["language::method"].arms;
        assert_eq!(named(arms, "getMessage").len(), 1);
        assert!(arms.iter().all(|arm| arm.class.is_none()));
    }

    /// And a module within a file, whose method takes the class and what the object has.
    #[test]
    fn a_module_within_a_file_has_its_own_constants() {
        let inner = r#"
            const WAITS: &str = "Waits";
            pub mod tools {
                pub const RESPONSE: &str = "Mcp";
                pub fn method(class: &str, properties: &[(String, Value)], name: &str, args: &[Value]) -> Option<Value> {
                    match (class, name, args) {
                        (RESPONSE, "isError", []) => Some(Null),
                        (WAITS, "wait", []) => Some(Null),
                        _ => None,
                    }
                }
            }
        "#;
        let other = r#"const RESPONSE: &str = "Symfony"; const WAITS: &str = "Other";"#;
        let sources = [
            ("language".to_owned(), inner.to_owned()),
            ("steps".to_owned(), other.to_owned()),
        ];
        let tables = read(&sources).unwrap();
        let table = &tables.all["tools::method"];
        assert!(table.sort == Sort::Method);
        for (arm, class) in table.arms.iter().zip(["Mcp", "Waits"]) {
            assert_eq!(arm.class, Some(BTreeSet::from([class.to_owned()])));
        }
    }

    #[test]
    fn the_names_that_a_macro_of_the_helpers_writes_are_read() {
        let found = helpers(
            r#"
            macro_rules! engines {
                ($($class:literal => $alias:literal),*) => {
                    vec![$((concat!($alias, "::resolve"), |_| engine($alias)), (concat!($class, "->rules"), |_| rules($alias)),)*]
                };
            }
            pub fn helpers() -> Vec<(&'static str, Helper)> {
                let mut all = engines! { "OrderEngine" => "order-import" };
                all.push(("built", |_| Ok(object(BUILT, vec![("toSql()".into(), Null)]))));
                all
            }
            "#,
        )
        .unwrap();
        for name in [
            "order-import::resolve",
            "OrderEngine->rules",
            "built",
            "toSql()",
        ] {
            assert!(found.contains(name), "{name} in {found:?}");
        }
    }

    #[test]
    fn a_part_of_the_name_gives_the_whole_ones() {
        let dates = arms("language::time_method");
        for name in ["addMonth", "subMonths", "addYears"] {
            assert!(!named(&dates, name).is_empty(), "{name}");
        }
        assert_eq!(named(&dates, "addFortnight"), []);
    }

    #[test]
    fn an_arm_says_what_it_notes_for_a_case_that_fails() {
        let found = arms("language::static_call");
        let listen = found
            .iter()
            .find(|arm| {
                arm.name
                    .as_ref()
                    .is_some_and(|names| names.contains("listen"))
            })
            .unwrap();
        assert_eq!(
            listen.notes.as_deref(),
            Some("DB::listen(): it hears other queries")
        );
        assert_eq!(listen.class, Some(BTreeSet::from(["DB".to_owned()])));
    }

    #[test]
    fn what_the_evaluator_has_in_the_words_of_php_is_read_with_what_it_takes() {
        assert_eq!(taken("fn ($date) => $date->day"), (1, Some(1)));
        assert_eq!(
            taken("function (array $items, $by = ['(', ','], int $size) { return 1; }"),
            (2, Some(3))
        );
        assert_eq!(taken("fn (array $items, ...$lists) => 1"), (1, None));
    }

    /// The evaluator's own code: when it is written in another way, what it answers must still be read.
    #[test]
    fn what_the_evaluator_of_this_version_answers_is_read_from_its_code() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/unit");
        let sources: Vec<(String, String)> = crate::suite::browser::EVALUATOR
            .iter()
            .map(|name| name.to_string())
            .chain(["backend.rs".to_owned(), "language.rs".to_owned()])
            .filter_map(|name| {
                let text = std::fs::read_to_string(folder.join(&name)).ok()?;
                Some((name.trim_end_matches(".rs").to_owned(), text))
            })
            .collect();
        let tables = read(&sources).unwrap();
        let has = |on: &str, name: &str| {
            tables
                .all
                .values()
                .flat_map(|table| &table.arms)
                .any(|arm| {
                    arm.on == Some(on)
                        && arm.name.as_ref().is_some_and(|names| names.contains(name))
                })
        };
        for name in [
            "addYear",
            "subYear",
            "subDays",
            "addMonthsNoOverflow",
            "startOfMonth",
            "endOfYear",
            "isMonday",
            "diffInMonths",
            "diffInDays",
        ] {
            assert!(has("Text", name), "->{name}() of a date");
        }
        for name in ["second", "minutes", "months"] {
            assert!(has("Travel", name), "$this->travel()->{name}()");
        }
        assert!(has("List", "crossJoin"));
        let of_text = &tables.all["language::in_php::Str"];
        assert!(of_text.sort == Sort::Static && !named(&of_text.arms, "kebab").is_empty());
        assert!(!has("Text", "addFortnight"));
        let exceptions = &tables.all["language::http_exception"];
        assert!(
            exceptions.sort == Sort::New && !named(&exceptions.arms, "HttpException").is_empty()
        );
    }

    #[test]
    fn what_the_translation_removes_is_read_from_it() {
        let found = removed(
            "if (called($x,['set_time_limit','pcntl_alarm'])) return PhpParser\\NodeVisitor::REMOVE_NODE;\nif (called($x,['kept'])) return 1;",
        );
        assert_eq!(
            found,
            BTreeSet::from(["set_time_limit".to_owned(), "pcntl_alarm".to_owned()])
        );
    }
}
