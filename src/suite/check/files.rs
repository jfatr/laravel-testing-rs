//! The files of the tests in PHP: the cases with what runs before each one, the functions and the classes.
use super::facts::Uses;
use super::reads::*;
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// A case as it is written, once for all its data.
#[derive(Clone)]
pub struct Test {
    pub body: Option<Rc<Closure>>,
    pub before: Vec<Rc<Closure>>,
    pub after: Vec<Rc<Closure>>,
    /// What `->with(...)` gives it.
    pub data: Vec<Expr>,
    /// `arch()` and the expectations that a case without a function chains.
    pub chain: Option<Expr>,
    /// Why the evaluator's parser doesn't read it.
    pub unread: Option<String>,
}

/// The folders of `->in(...)`, the functions before each case and the classes that Pest.php gives them.
type Given = (Vec<String>, Vec<Rc<Closure>>, Vec<String>);

#[derive(Default)]
pub struct File {
    pub tests: BTreeMap<usize, Test>,
    pub functions: HashMap<String, Rc<Closure>>,
    pub unread_functions: HashMap<String, String>,
    pub classes: HashMap<String, Rc<language::Class>>,
    pub datasets: HashMap<String, Expr>,
    /// The classes and the traits of `uses(...)`.
    pub uses: Vec<String>,
    /// What Pest.php says for the files of some folders: these, the functions before each case, the classes.
    pub given: Vec<Given>,
    /// The names of `expect()->extend('name', ...)`: the translation writes what each one does where it is asked.
    pub expectations: HashSet<String>,
    /// What the file itself does when it is loaded.
    pub variables: Vec<(String, Expr)>,
    pub imports: HashSet<String>,
    /// `const PORTAL = '...';`: what each one is.
    pub constants: HashMap<String, Vec<Token>>,
}

/// A mark of the line of a case, before it.
const AT: &str = "__at";

fn closure(from: &Expr) -> Option<Rc<Closure>> {
    match from {
        Expr::Lambda(params, body) => Some(Rc::new(Closure {
            params: params.clone(),
            body: (**body).clone(),
            captured: Vec::new(),
            returns: String::new(),
        })),
        _ => None,
    }
}

/// The classes that a file names, with their whole names. `known`: whether a class exists.
pub fn resolved(
    tokens: Vec<Token>,
    space: &str,
    uses: &Uses,
    functions: &Uses,
    known: &dyn Fn(&str) -> bool,
) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    for at in 0..tokens.len() {
        let Token::Name(name) = &tokens[at] else {
            out.push(tokens[at].clone());
            continue;
        };
        let before = at.checked_sub(1).map(|at| &tokens[at]);
        let after = tokens.get(at + 1);
        let member = matches!(before, Some(Token::Symbol("->" | "?->" | "::")))
            || matches!(before, Some(Token::Name(word)) if matches!(word.as_str(), "function" | "const"));
        let named = matches!(after, Some(Token::Symbol(":")))
            && matches!(before, Some(Token::Symbol("(" | ",")));
        let called = matches!(after, Some(Token::Symbol("(")))
            && !matches!(before, Some(Token::Name(word)) if word == "new");
        let (first, rest) = name
            .split_once('\\')
            .map_or((name.as_str(), None), |(first, rest)| (first, Some(rest)));
        let whole = if member || named {
            None
        } else if called && rest.is_none() {
            functions.get(name).cloned()
        } else if let Some(found) = uses.get(first) {
            Some(rest.map_or(found.clone(), |rest| format!("{found}\\{rest}")))
        } else if first.starts_with(|c: char| c.is_uppercase()) && !space.is_empty() {
            Some(format!("{space}\\{name}")).filter(|whole| known(whole))
        } else {
            None
        };
        out.push(whole.map_or_else(|| tokens[at].clone(), Token::Name));
    }
    out
}

pub struct Reader<'a> {
    pub known: &'a dyn Fn(&str) -> bool,
    mark: Regex,
}

impl<'a> Reader<'a> {
    pub fn new(known: &'a dyn Fn(&str) -> bool) -> Self {
        Self {
            known,
            mark: Regex::new(r"^\s*(?:it|test|arch|todo|describe)\s*\(").expect("a pattern"),
        }
    }

    /// Reads a file, whose cases start in these lines. `given`: the constants of the files that it shares. `place`:
    /// where it is, for `__DIR__`.
    pub fn read(
        &self,
        code: &str,
        place: &std::path::Path,
        lines: &BTreeSet<usize>,
        given: &HashMap<String, Vec<Token>>,
    ) -> std::result::Result<File, String> {
        let code = code.trim_start_matches('\u{feff}');
        let mut marked = String::with_capacity(code.len() + lines.len() * 12);
        for (index, line) in code.lines().enumerate() {
            let line = if index == 0 {
                line.strip_prefix("<?php").unwrap_or(line)
            } else {
                line
            };
            if lines.contains(&(index + 1)) && self.mark.is_match(line) {
                marked += &format!("{AT}({}); ", index + 1);
            }
            marked += line;
            marked.push('\n');
        }
        let read = tokens(&marked).map_err(|error| error.to_string())?;
        let mut file = File::default();
        let (mut space, mut uses, mut functions) = (String::new(), Uses::new(), Uses::new());
        let start = head(&read, &mut space, &mut uses, &mut functions);
        file.imports = uses.values().cloned().collect();
        let tokens = resolved(
            read[start..].to_vec(),
            &space,
            &uses,
            &functions,
            self.known,
        );
        file.constants = constants(&tokens);
        // The translation writes what each constant of the tests is.
        let folder = place
            .parent()
            .map_or(String::new(), |folder| folder.display().to_string());
        let mut whole = Vec::with_capacity(tokens.len());
        put(
            &tokens,
            &[&file.constants, given],
            &folder,
            place,
            &mut whole,
            0,
        );
        let mut parser = Parser {
            tokens: whole,
            at: 0,
            depth: 0,
            returns: String::new(),
        };
        let mut inside = Inside::default();
        statements(&mut parser, &mut file, &mut inside, &space, false);
        inside.give(&mut file, &BTreeSet::new());
        Ok(file)
    }
}

/// The constants that a file declares outside of its classes.
fn constants(tokens: &[Token]) -> HashMap<String, Vec<Token>> {
    let mut found = HashMap::new();
    let mut depth = 0i32;
    for at in 0..tokens.len() {
        match &tokens[at] {
            Token::Symbol("{") => depth += 1,
            Token::Symbol("}") => depth -= 1,
            Token::Name(word) if word == "const" && depth == 0 => {
                if let (Some(Token::Name(name)), Some(Token::Symbol("="))) =
                    (tokens.get(at + 1), tokens.get(at + 2))
                {
                    let end = tokens[at..]
                        .iter()
                        .position(|token| *token == Token::Symbol(";"))
                        .map_or(tokens.len(), |end| at + end);
                    found.insert(name.clone(), tokens[at + 3..end].to_vec());
                }
            }
            _ => {}
        }
    }
    found
}

fn put(
    tokens: &[Token],
    constants: &[&HashMap<String, Vec<Token>>],
    folder: &str,
    place: &std::path::Path,
    out: &mut Vec<Token>,
    depth: usize,
) {
    for (at, token) in tokens.iter().enumerate() {
        let before = at.checked_sub(1).map(|at| &tokens[at]);
        let member = matches!(before, Some(Token::Symbol("->" | "?->" | "::")))
            || matches!(before, Some(Token::Name(word)) if matches!(word.as_str(), "const" | "function" | "new"));
        let called = matches!(tokens.get(at + 1), Some(Token::Symbol("(" | "::" | ":")));
        match token {
            Token::Name(name) if name == "__DIR__" => {
                out.push(Token::Text(folder.as_bytes().to_vec()))
            }
            Token::Name(name) if name == "__FILE__" => {
                out.push(Token::Text(place.display().to_string().into_bytes()))
            }
            Token::Name(name)
                if !member
                    && depth < 8
                    && (!called || matches!(tokens.get(at + 1), Some(Token::Symbol(":")))) =>
            {
                match constants.iter().find_map(|known| known.get(short(name))) {
                    Some(value) => {
                        out.push(Token::Symbol("("));
                        put(value, constants, folder, place, out, depth + 1);
                        out.push(Token::Symbol(")"));
                    }
                    None => out.push(token.clone()),
                }
            }
            token => out.push(token.clone()),
        }
    }
}

/// `declare`, `namespace` and `use`: where the rest starts.
fn head(tokens: &[Token], space: &mut String, uses: &mut Uses, functions: &mut Uses) -> usize {
    let mut at = 0;
    let end = |at: usize| {
        tokens[at..]
            .iter()
            .position(|token| *token == Token::Symbol(";"))
            .map_or(tokens.len(), |found| at + found + 1)
    };
    while let Some(Token::Name(word)) = tokens.get(at) {
        let next = end(at);
        match word.as_str() {
            "declare" => {}
            "namespace" => {
                if let Some(Token::Name(name)) = tokens.get(at + 1) {
                    space.clone_from(name);
                }
            }
            "use" => imports(
                &tokens[at + 1..next.saturating_sub(1).max(at + 1)],
                uses,
                functions,
            ),
            _ => return at,
        }
        at = next;
    }
    at
}

fn imports(tokens: &[Token], uses: &mut Uses, functions: &mut Uses) {
    let (target, tokens) = match tokens.first() {
        Some(Token::Name(word)) if word == "function" => (functions, &tokens[1..]),
        Some(Token::Name(word)) if word == "const" => return,
        _ => (uses, tokens),
    };
    let mut prefix = String::new();
    let mut found: Option<(String, String)> = None;
    let mut aliased = false;
    for token in tokens.iter().chain([&Token::Symbol(",")]) {
        match token {
            Token::Symbol("{") => {
                prefix = found.take().map_or(String::new(), |(_, whole)| {
                    format!("{}\\", whole.trim_end_matches('\\'))
                });
            }
            Token::Symbol("," | "}") => {
                if let Some((alias, whole)) = found.take() {
                    target.insert(alias, whole);
                }
                aliased = false;
            }
            Token::Name(word) if word == "as" => aliased = true,
            Token::Name(alias) if aliased => found = found.map(|(_, whole)| (alias.clone(), whole)),
            Token::Name(name) => found = Some((short(name).to_owned(), format!("{prefix}{name}"))),
            _ => {}
        }
    }
}

/// The hooks of a file or of a `describe()`.
#[derive(Default)]
struct Inside {
    before: Vec<Rc<Closure>>,
    after: Vec<Rc<Closure>>,
    /// Why the evaluator's parser doesn't read one of them.
    unread: Option<String>,
    line: usize,
}

impl Inside {
    /// To each case but these ones, when the level ends: Pest takes a hook that is written after the cases too.
    fn give(self, file: &mut File, but: &BTreeSet<usize>) {
        for (_, test) in file
            .tests
            .iter_mut()
            .filter(|(line, _)| !but.contains(line))
        {
            test.before.splice(0..0, self.before.iter().cloned());
            test.after.extend(self.after.iter().cloned());
            test.unread = test.unread.take().or_else(|| self.unread.clone());
        }
    }
}

fn word_at(parser: &Parser, at: usize) -> &str {
    match parser.tokens.get(at) {
        Some(Token::Name(word)) => word,
        _ => "",
    }
}

fn is(parser: &Parser, at: usize, symbol: &str) -> bool {
    matches!(parser.tokens.get(at), Some(Token::Symbol(found)) if *found == symbol)
}

/// Takes out of a statement the `->with(function () { yield ... })`, and goes back to its start: the translation has
/// the rows of a generator, which PHP gives, so they stop no case. False if it has none.
fn without_yielded(parser: &mut Parser, start: usize) -> bool {
    parser.at = start;
    skip(parser);
    let end = parser.at;
    let mut found = false;
    let mut at = start;
    while at < end.min(parser.tokens.len()) {
        if is(parser, at, "->")
            && matches!(parser.tokens.get(at + 1), Some(Token::Name(name)) if name == "with")
            && is(parser, at + 2, "(")
        {
            parser.at = at + 3;
            skip_group(parser);
            let last = parser.at;
            let yields = |token: &Token| matches!(token, Token::Name(name) if name == "yield");
            if parser.tokens[at..last].iter().any(yields) {
                parser.tokens.drain(at..last);
                found = true;
                break;
            }
        }
        at += 1;
    }
    parser.at = start;
    found
}

/// After the end of the group that it is in.
fn skip_group(parser: &mut Parser) {
    let mut depth = 1;
    while depth > 0 && parser.at < parser.tokens.len() {
        match parser.tokens[parser.at] {
            Token::Symbol("(" | "[" | "{") => depth += 1,
            Token::Symbol(")" | "]" | "}") => depth -= 1,
            _ => {}
        }
        parser.at += 1;
    }
}

/// To the end of a statement, whatever it has.
fn skip(parser: &mut Parser) {
    let mut depth = 0i32;
    while let Some(token) = parser.tokens.get(parser.at) {
        match token {
            Token::Symbol("(" | "[" | "{") => depth += 1,
            Token::Symbol(")" | "]" | "}") if depth == 0 => return,
            Token::Symbol(")" | "]" | "}") => depth -= 1,
            Token::Symbol(";") if depth == 0 => {
                parser.at += 1;
                return;
            }
            _ => {}
        }
        parser.at += 1;
    }
}

/// For who looks for what the evaluator doesn't read: `CHECK_UNREAD=1` prints the code before each place that stopped it.
pub fn unread(parser: &Parser, error: &dyn std::fmt::Display) {
    if std::env::var_os("CHECK_UNREAD").is_some() {
        let from = parser.at.saturating_sub(14);
        let near = &parser.tokens[from..(parser.at + 4).min(parser.tokens.len())];
        eprintln!("unread: {error}: {near:?}");
    }
}

/// To the end of the braces that open next.
fn skip_body(parser: &mut Parser) {
    let mut depth = 0i32;
    while let Some(token) = parser.tokens.get(parser.at) {
        parser.at += 1;
        match token {
            Token::Symbol("{") => depth += 1,
            Token::Symbol("}") => {
                depth -= 1;
                if depth == 0 {
                    return;
                }
            }
            _ => {}
        }
    }
}

fn statements(
    parser: &mut Parser,
    file: &mut File,
    inside: &mut Inside,
    space: &str,
    nested: bool,
) {
    while parser.at < parser.tokens.len() {
        if is(parser, parser.at, "}") {
            if nested {
                parser.at += 1;
                return;
            }
            parser.at += 1;
            continue;
        }
        if parser.eat(";") {
            continue;
        }
        let start = parser.at;
        let mut word = word_at(parser, start).to_owned();
        while matches!(word.as_str(), "final" | "abstract" | "readonly") {
            parser.at += 1;
            word = word_at(parser, parser.at).to_owned();
        }
        match word.as_str() {
            "function" if !word_at(parser, parser.at + 1).is_empty() => {
                let name = word_at(parser, parser.at + 1).to_owned();
                parser.at += 2;
                let from = parser.at;
                parser.depth = 1;
                let read = parser.function();
                parser.depth = 0;
                match read {
                    Ok(function) => {
                        if let Some(function) = closure(&function) {
                            file.functions.insert(name, function);
                        }
                    }
                    Err(error) => {
                        unread(parser, &error);
                        file.unread_functions.insert(name, error);
                        parser.at = from;
                        skip_body(parser);
                    }
                }
            }
            "class" | "trait" | "interface" | "enum"
                if !word_at(parser, parser.at + 1).is_empty() =>
            {
                let name = word_at(parser, parser.at + 1).to_owned();
                parser.at += 2;
                let from = parser.at;
                let whole = if space.is_empty() || name.contains('\\') {
                    name.clone()
                } else {
                    format!("{space}\\{name}")
                };
                match parser.class_body(&whole) {
                    Ok(class) => {
                        file.classes.insert(whole, Rc::new(class));
                    }
                    Err(error) => {
                        unread(parser, &error);
                        file.unread_functions.insert(format!("class {name}"), error);
                        parser.at = from;
                        skip_body(parser);
                    }
                }
            }
            // `if (! function_exists('name')) { function name() { ... } }`
            "if" if is(parser, start + 2, "!")
                && word_at(parser, start + 3) == "function_exists" =>
            {
                while parser.at < parser.tokens.len() && !is(parser, parser.at, "{") {
                    parser.at += 1;
                }
                parser.at += 1;
                statements(parser, file, inside, space, true);
            }
            "describe" if is(parser, start + 1, "(") => {
                // Its cases one by one, so that one that isn't read leaves the others.
                while parser.at < parser.tokens.len() && !is(parser, parser.at, "{") {
                    parser.at += 1;
                }
                parser.at += 1;
                let mut own = Inside {
                    line: inside.line,
                    ..Inside::default()
                };
                let before = file.tests.keys().copied().collect::<BTreeSet<_>>();
                statements(parser, file, &mut own, space, true);
                own.give(file, &before);
                let end = parser.at;
                skip(parser);
                // `describe(...)->with(...)` gives its data to each one.
                let mut rest = Parser {
                    tokens: vec![
                        Token::Name("it".into()),
                        Token::Symbol("("),
                        Token::Symbol(")"),
                    ],
                    at: 0,
                    depth: 0,
                    returns: String::new(),
                };
                rest.tokens.extend(
                    parser.tokens[(end + 1).min(parser.at)..parser.at]
                        .iter()
                        .cloned(),
                );
                if let Ok(chain) = rest.whole() {
                    let data = with(&chain);
                    for (_, test) in file
                        .tests
                        .iter_mut()
                        .filter(|(line, _)| !before.contains(line))
                    {
                        test.data.extend(data.iter().cloned());
                    }
                }
            }
            _ => match parser.statement_of_block().or_else(|error| {
                if without_yielded(parser, start) {
                    parser.statement_of_block()
                } else {
                    Err(error)
                }
            }) {
                Ok(statement) => top(&statement, file, inside),
                Err(error) => {
                    unread(parser, &error);
                    parser.at = start;
                    if inside.line > 0 && matches!(word.as_str(), "it" | "test" | "arch" | "todo") {
                        let line = std::mem::take(&mut inside.line);
                        file.tests.insert(
                            line,
                            Test {
                                body: None,
                                before: Vec::new(),
                                after: Vec::new(),
                                data: Vec::new(),
                                chain: None,
                                unread: Some(error),
                            },
                        );
                    } else if matches!(word.as_str(), "beforeEach" | "afterEach") {
                        inside.unread = Some(error);
                    }
                    skip(parser);
                    if parser.at == start {
                        parser.at += 1;
                    }
                }
            },
        }
    }
}

/// The calls of a chain, the first one first.
pub fn chain(of: &Expr) -> Vec<(&str, &[Expr])> {
    let mut found = Vec::new();
    let mut at = of;
    loop {
        match at {
            Expr::Method(object, name, args, _) => {
                found.push((name.as_str(), args.as_slice()));
                at = object;
            }
            Expr::Property(object, name, _) => {
                found.push((name.as_str(), &[]));
                at = object;
            }
            Expr::Call(name, args) => {
                found.push((name.as_str(), args.as_slice()));
                break;
            }
            _ => break,
        }
    }
    found.reverse();
    found
}

fn with(of: &Expr) -> Vec<Expr> {
    chain(of)
        .iter()
        .filter(|(name, _)| *name == "with")
        .flat_map(|(_, args)| args.iter().cloned())
        .collect()
}

fn classes(args: &[Expr]) -> impl Iterator<Item = String> + '_ {
    args.iter().filter_map(|arg| match arg {
        Expr::Constant(class, name) if name == "class" => Some(class.clone()),
        _ => None,
    })
}

fn top(statement: &Stmt, file: &mut File, inside: &mut Inside) {
    let expression = match statement {
        Stmt::Expr(expression) => expression,
        // Cases in a loop: each of the ones it writes.
        Stmt::Foreach(_, _, _, body) => {
            return body
                .iter()
                .for_each(|statement| top(statement, file, inside));
        }
        Stmt::If(branches, other) => {
            branches
                .iter()
                .flat_map(|(_, body)| body)
                .chain(other)
                .for_each(|statement| top(statement, file, inside));
            return;
        }
        _ => return,
    };
    if let Expr::Assign(target, value) = expression {
        if let Expr::Variable(name) = &**target {
            file.variables.push((name.clone(), (**value).clone()));
        }
        return;
    }
    let calls = chain(expression);
    let Some((first, args)) = calls.first() else {
        return;
    };
    match *first {
        AT => {
            if let [Expr::Literal(Value::Int(line))] = args {
                inside.line = *line as usize;
            }
        }
        "it" | "test" | "arch" | "todo" => {
            let line = std::mem::take(&mut inside.line);
            let own = |wanted: &str| {
                calls
                    .iter()
                    .filter(|(name, _)| *name == wanted)
                    .filter_map(|(_, args)| closure(args.first()?))
                    .collect::<Vec<_>>()
            };
            let body = args.iter().find_map(closure);
            let chained = body.is_none() || *first == "arch";
            let test = Test {
                body,
                before: own("beforeEach"),
                after: own("after"),
                data: with(expression),
                chain: chained.then(|| expression.clone()),
                unread: None,
            };
            file.tests.insert(line, test);
        }
        "expect" => {
            for (_, args) in calls.iter().filter(|(name, _)| *name == "extend") {
                if let Some(Expr::Literal(Value::Text(name))) = args.first() {
                    file.expectations
                        .insert(String::from_utf8_lossy(name).into_owned());
                }
            }
        }
        "beforeEach" => inside.before.extend(args.iter().filter_map(closure)),
        "afterEach" => inside.after.extend(args.iter().filter_map(closure)),
        "dataset" => {
            if let [Expr::Literal(name), data] = args {
                file.datasets.insert(
                    String::from_utf8_lossy(match name {
                        Value::Text(name) => name,
                        _ => b"",
                    })
                    .into_owned(),
                    data.clone(),
                );
            }
        }
        "uses" | "pest" => {
            let mut given = Vec::new();
            let mut before = Vec::new();
            let mut folders = None;
            for (name, args) in &calls {
                match *name {
                    "uses" | "use" | "extend" | "extends" => given.extend(classes(args)),
                    "beforeEach" => before.extend(args.iter().filter_map(closure)),
                    "in" => {
                        folders = Some(
                            args.iter()
                                .map(|arg| match arg {
                                    Expr::Literal(Value::Text(path)) => {
                                        String::from_utf8_lossy(path).into_owned()
                                    }
                                    _ => String::new(),
                                })
                                .collect(),
                        )
                    }
                    _ => {}
                }
            }
            match folders {
                Some(folders) => file.given.push((folders, before, given)),
                None => {
                    file.uses.extend(given);
                    inside.before.extend(before);
                }
            }
        }
        _ => {}
    }
}
