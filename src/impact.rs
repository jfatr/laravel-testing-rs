// `suite ... --tia`: the test files a change can reach, read from the source, without a coverage driver.
//
// Every PHP file of the application's autoloaded directories, of routes/ and of the views becomes a node.
// A file points at the files of the classes it names (imports, `new`, `::`, attributes, type hints,
// class strings), at the views and translation files its strings name, and at what Laravel resolves
// by convention: a model's factory, policy and observer, an event's listeners (the type of their
// handle()). The wiring files (providers, configuration, bootstrap) link the classes they pair, such
// as an event and its listeners or an interface and its binding. The routes Laravel lists link a test
// to the controllers, middleware and JSON:API schemas of the URIs and route names its strings name,
// and the artisan commands to the tests that call them by name.
//
// A changed file selects the tests that reach it. Whatever the graph cannot place runs the whole
// suite: a change to the wiring itself (configuration, providers, bootstrap, routes, migrations,
// seeders, composer, phpunit.xml, tests/Pest.php), a deleted PHP file, or a changed file that no
// test reaches.
//
// A test can also depend on a file it reads as text, as those that scan the source do. The recorded map
// has the files each test read and the folders it listed; without one, the tests whose code reads files
// always run.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::tia;

#[derive(Debug, PartialEq)]
pub enum Selection {
    Full(String),
    Files(Vec<String>),
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Name(String),
    Str(String),
    Var,
    Punct(&'static str),
}

// PHP source as names, strings and punctuation; comments and whitespace dropped.
fn tokens(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let n = bytes.len();
    let name_byte = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80;
    while i < n {
        let b = bytes[i];
        match b {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'#' if bytes.get(i + 1) == Some(&b'[') => {
                out.push(Token::Punct("#["));
                i += 2;
            }
            b'#' => {
                while i < n && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < n && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < n && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
            }
            b'\'' | b'"' => {
                let quote = b;
                let mut text = Vec::new();
                i += 1;
                while i < n && bytes[i] != quote {
                    if bytes[i] == b'\\' && i + 1 < n {
                        let next = bytes[i + 1];
                        if next == quote || next == b'\\' {
                            text.push(next);
                            i += 2;
                            continue;
                        }
                    }
                    text.push(bytes[i]);
                    i += 1;
                }
                i += 1;
                out.push(Token::Str(String::from_utf8_lossy(&text).into_owned()));
            }
            b'<' if source[i..].starts_with("<<<") => {
                // Heredoc or nowdoc: the body up to the line that closes it.
                let rest = &source[i + 3..];
                let line_end = rest.find('\n').unwrap_or(rest.len());
                let label = rest[..line_end]
                    .trim()
                    .trim_matches(|c| c == '\'' || c == '"')
                    .to_string();
                let body_start = i + 3 + line_end + 1;
                let mut end = n;
                let mut cursor = body_start.min(n);
                while cursor < n {
                    let line_end = source[cursor..].find('\n').map_or(n, |at| cursor + at);
                    let line = source[cursor..line_end].trim_start();
                    if !label.is_empty()
                        && line.starts_with(&label)
                        && !line[label.len()..]
                            .starts_with(|c: char| c.is_alphanumeric() || c == '_')
                    {
                        end = cursor;
                        i = cursor + (source[cursor..line_end].len() - line.len()) + label.len();
                        break;
                    }
                    cursor = line_end + 1;
                }
                if end == n {
                    i = n;
                }
                out.push(Token::Str(source[body_start.min(n)..end].to_string()));
            }
            b'$' => {
                i += 1;
                while i < n && name_byte(bytes[i]) {
                    i += 1;
                }
                out.push(Token::Var);
            }
            _ if name_byte(b) || b == b'\\' => {
                let start = i;
                while i < n && (name_byte(bytes[i]) || bytes[i] == b'\\') {
                    i += 1;
                }
                out.push(Token::Name(source[start..i].to_string()));
            }
            _ => {
                let two = &source.as_bytes()[i..(i + 2).min(n)];
                let punct: &'static str = match two {
                    b"=>" => "=>",
                    b"::" => "::",
                    b"->" => "->",
                    b"?-" if bytes.get(i + 2) == Some(&b'>') => "?->",
                    _ => match b {
                        b'(' => "(",
                        b')' => ")",
                        b'[' => "[",
                        b']' => "]",
                        b'{' => "{",
                        b'}' => "}",
                        b';' => ";",
                        b',' => ",",
                        _ => ".",
                    },
                };
                i += punct.len().max(1);
                // Skip the rest of a multi-byte character.
                while i < n && !source.is_char_boundary(i) {
                    i += 1;
                }
                out.push(Token::Punct(punct));
            }
        }
    }
    out
}

const KEYWORDS: &[&str] = &[
    "namespace",
    "use",
    "class",
    "interface",
    "trait",
    "enum",
    "extends",
    "implements",
    "function",
    "fn",
    "return",
    "new",
    "static",
    "self",
    "parent",
    "public",
    "private",
    "protected",
    "readonly",
    "final",
    "abstract",
    "const",
    "if",
    "else",
    "elseif",
    "foreach",
    "for",
    "while",
    "do",
    "switch",
    "case",
    "default",
    "match",
    "break",
    "continue",
    "try",
    "catch",
    "finally",
    "throw",
    "instanceof",
    "as",
    "true",
    "false",
    "null",
    "array",
    "string",
    "int",
    "float",
    "bool",
    "void",
    "mixed",
    "never",
    "object",
    "iterable",
    "callable",
    "echo",
    "print",
    "isset",
    "unset",
    "empty",
    "list",
    "and",
    "or",
    "xor",
    "global",
    "yield",
    "from",
    "clone",
    "insteadof",
];

/// What one file names.
#[derive(Default, Debug)]
struct Parsed {
    /// Fully qualified class names, in order.
    classes: Vec<String>,
    strings: Vec<String>,
    /// Class names grouped by statement, for the wiring files: (classes of the statement, `key => value` pairs).
    statements: Vec<Vec<String>>,
    pairs: Vec<(String, Vec<String>)>,
    /// The class the first parameter of `handle(` names, for listeners.
    handles: Option<String>,
    /// Whether its code reads files, lists folders or starts processes.
    reads: bool,
}

/// PHP functions and Laravel helpers of the code that reads files, and Pest's arch().
const READING_FUNCTIONS: [&str; 41] = [
    "app_path",
    "arch",
    "base_path",
    "config_path",
    "database_path",
    "dir",
    "exec",
    "file",
    "file_exists",
    "file_get_contents",
    "filemtime",
    "filesize",
    "fopen",
    "glob",
    "hash_file",
    "highlight_file",
    "is_dir",
    "is_file",
    "is_readable",
    "lang_path",
    "md5_file",
    "opendir",
    "parse_ini_file",
    "passthru",
    "php_strip_whitespace",
    "popen",
    "proc_open",
    "public_path",
    "readfile",
    "realpath",
    "resource_path",
    "scandir",
    "sha1_file",
    "shell_exec",
    "show_source",
    "simplexml_load_file",
    "stat",
    "storage_path",
    "system",
    "token_get_all",
    "yaml_parse_file",
];

const READING_CLASSES: [&str; 12] = [
    "DirectoryIterator",
    "FilesystemIterator",
    "GlobIterator",
    "Illuminate\\Filesystem\\Filesystem",
    "Illuminate\\Support\\Facades\\File",
    "Illuminate\\Support\\Facades\\Process",
    "RecursiveDirectoryIterator",
    "SplFileInfo",
    "SplFileObject",
    "Symfony\\Component\\Finder\\Finder",
    "Symfony\\Component\\Process\\Process",
    "ZipArchive",
];

fn reads_files(tokens: &[Token], classes: &[String]) -> bool {
    classes
        .iter()
        .any(|class| READING_CLASSES.contains(&class.as_str()))
        || tokens.windows(2).enumerate().any(|(at, pair)| {
            let (Token::Name(name), Token::Punct("(")) = (&pair[0], &pair[1]) else {
                return false;
            };
            let method = at > 0
                && match &tokens[at - 1] {
                    Token::Punct(before) => ["->", "?->", "::"].contains(before),
                    Token::Name(before) => {
                        before.eq_ignore_ascii_case("function")
                            || before.eq_ignore_ascii_case("new")
                    }
                    _ => false,
                };
            let name = name.trim_start_matches('\\').to_ascii_lowercase();
            !method && READING_FUNCTIONS.contains(&name.as_str())
        })
}

fn parse(source: &str) -> Parsed {
    let tokens = tokens(source);
    let mut parsed = Parsed::default();
    let mut namespace = String::new();
    let mut imports: HashMap<String, String> = HashMap::new();
    let mut depth = 0usize;
    let mut statement: Vec<String> = Vec::new();
    let resolve =
        |name: &str, namespace: &str, imports: &HashMap<String, String>| -> Option<String> {
            if let Some(absolute) = name.strip_prefix('\\') {
                return Some(absolute.to_string());
            }
            let (first, rest) = name
                .split_once('\\')
                .map_or((name, None), |(first, rest)| (first, Some(rest)));
            if KEYWORDS.contains(&first.to_ascii_lowercase().as_str()) && rest.is_none() {
                return None;
            }
            if let Some(imported) = imports.get(&first.to_ascii_lowercase()) {
                return Some(rest.map_or(imported.clone(), |rest| format!("{imported}\\{rest}")));
            }
            if !first.starts_with(|c: char| c.is_ascii_uppercase()) {
                return None;
            }
            Some(if namespace.is_empty() {
                name.to_string()
            } else {
                format!("{namespace}\\{name}")
            })
        };
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            Token::Name(word) if word.eq_ignore_ascii_case("namespace") && depth == 0 => {
                if let Some(Token::Name(name)) = tokens.get(i + 1) {
                    namespace = name.trim_start_matches('\\').to_string();
                    i += 2;
                    continue;
                }
            }
            Token::Name(word) if word.eq_ignore_ascii_case("use") && depth == 0 => {
                // use A\B; use A\B as C; use A\{B, C as D}; use function / const: skipped.
                let mut j = i + 1;
                if matches!(tokens.get(j), Some(Token::Name(kind)) if kind == "function" || kind == "const")
                {
                    while j < tokens.len() && tokens[j] != Token::Punct(";") {
                        j += 1;
                    }
                    i = j + 1;
                    continue;
                }
                let mut prefix = String::new();
                let mut current: Option<String> = None;
                let mut alias: Option<String> = None;
                let add = |prefix: &str,
                           current: &Option<String>,
                           alias: &Option<String>,
                           imports: &mut HashMap<String, String>,
                           classes: &mut Vec<String>| {
                    if let Some(name) = current {
                        let full = format!("{prefix}{}", name.trim_start_matches('\\'));
                        let short = alias.clone().unwrap_or_else(|| {
                            full.rsplit('\\').next().unwrap_or(&full).to_string()
                        });
                        imports.insert(short.to_ascii_lowercase(), full.clone());
                        classes.push(full);
                    }
                };
                while j < tokens.len() {
                    match &tokens[j] {
                        Token::Punct(";") => break,
                        Token::Punct("{") => {
                            prefix = current
                                .take()
                                .unwrap_or_default()
                                .trim_start_matches('\\')
                                .to_string();
                            if !prefix.ends_with('\\') {
                                prefix.push('\\');
                            }
                        }
                        Token::Punct(",") | Token::Punct("}") => {
                            add(&prefix, &current, &alias, &mut imports, &mut parsed.classes);
                            current = None;
                            alias = None;
                        }
                        Token::Name(word) if word.eq_ignore_ascii_case("as") => {
                            if let Some(Token::Name(name)) = tokens.get(j + 1) {
                                alias = Some(name.clone());
                                j += 1;
                            }
                        }
                        Token::Name(name) => current = Some(name.clone()),
                        _ => {}
                    }
                    j += 1;
                }
                add(&prefix, &current, &alias, &mut imports, &mut parsed.classes);
                i = j + 1;
                continue;
            }
            Token::Punct("{" | "}" | ";") => {
                match &tokens[i] {
                    Token::Punct("{") => depth += 1,
                    Token::Punct("}") => depth = depth.saturating_sub(1),
                    _ => {}
                }
                if !statement.is_empty() {
                    parsed.statements.push(std::mem::take(&mut statement));
                }
            }
            Token::Name(word) if word.eq_ignore_ascii_case("function") => {
                if let Some(Token::Name(name)) = tokens.get(i + 1)
                    && name == "handle"
                    && parsed.handles.is_none()
                {
                    // function handle(Event $event)
                    let mut j = i + 3;
                    while let Some(Token::Name(kind)) = tokens.get(j) {
                        if let Some(class) = resolve(kind, &namespace, &imports) {
                            parsed.handles = Some(class);
                            break;
                        }
                        j += 1;
                    }
                }
                // The function's own name is not a class.
                i += 2;
                continue;
            }
            Token::Name(name) => {
                let before = i.checked_sub(1).map(|at| &tokens[at]);
                let after = tokens.get(i + 1);
                let member = matches!(before, Some(Token::Punct("->" | "?->" | "::")));
                let call = matches!(after, Some(Token::Punct("(")))
                    && !matches!(before, Some(Token::Name(word)) if word.eq_ignore_ascii_case("new"));
                if !member
                    && !call
                    && let Some(class) = resolve(name, &namespace, &imports)
                {
                    parsed.classes.push(class.clone());
                    statement.push(class);
                }
            }
            Token::Str(text) => {
                parsed.strings.push(text.clone());
                if text.contains('\\')
                    && text.starts_with(|c: char| c.is_ascii_uppercase())
                    && !text.contains(char::is_whitespace)
                {
                    let class = text.trim_start_matches('\\').to_string();
                    parsed.classes.push(class.clone());
                    statement.push(class);
                }
            }
            _ => {}
        }
        i += 1;
    }
    if !statement.is_empty() {
        parsed.statements.push(statement);
    }
    parsed.reads = reads_files(&tokens, &parsed.classes);
    // key => value pairs whose key names a class: the classes of the value, up to the next comma at the
    // key's depth or the bracket that closes it.
    for (at, token) in tokens.iter().enumerate() {
        if *token != Token::Punct("=>") || at < 3 {
            continue;
        }
        let key = match (&tokens[at - 3], &tokens[at - 2], &tokens[at - 1]) {
            (Token::Name(name), Token::Punct("::"), Token::Name(class)) if class == "class" => {
                resolve(name, &namespace, &imports)
            }
            (_, _, Token::Str(text)) if text.contains('\\') => {
                Some(text.trim_start_matches('\\').to_string())
            }
            _ => None,
        };
        let Some(key) = key else { continue };
        let mut values = Vec::new();
        let mut level = 0i32;
        let mut j = at + 1;
        while j < tokens.len() {
            match &tokens[j] {
                Token::Punct("(" | "[" | "{") => level += 1,
                Token::Punct(")" | "]" | "}") => {
                    level -= 1;
                    if level < 0 {
                        break;
                    }
                }
                Token::Punct(",") if level == 0 => break,
                Token::Punct(";") => break,
                Token::Name(name) if matches!(tokens.get(j + 1), Some(Token::Punct("::"))) => {
                    if let Some(class) = resolve(name, &namespace, &imports) {
                        values.push(class);
                    }
                }
                Token::Str(text) if text.contains('\\') && !text.contains(char::is_whitespace) => {
                    values.push(text.trim_start_matches('\\').to_string())
                }
                _ => {}
            }
            j += 1;
        }
        if !values.is_empty() {
            parsed.pairs.push((key, values));
        }
    }
    parsed
}

// Quoted strings and <x-component> tags of a Blade view.
fn parse_blade(source: &str) -> Parsed {
    let mut parsed = Parsed::default();
    for quote in ['\'', '"'] {
        for (index, part) in source.split(quote).enumerate() {
            if index % 2 == 1 && part.len() < 200 && !part.contains('\n') {
                parsed.strings.push(part.to_string());
            }
        }
    }
    for tag in source.split("<x-").skip(1) {
        let name: String = tag
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | ':' | '_'))
            .collect();
        if !name.is_empty() {
            parsed.strings.push(format!("components.{name}"));
            let class = name
                .split('.')
                .map(|part| part.split('-').map(capitalize).collect::<String>())
                .collect::<Vec<_>>()
                .join("\\");
            parsed
                .classes
                .push(format!("App\\View\\Components\\{class}"));
        }
    }
    for line in source.lines() {
        if let Some(at) = line.find("\\App\\") {
            let name: String = line[at + 1..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '\\' || *c == '_')
                .collect();
            parsed.classes.push(name);
        }
    }
    parsed
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

fn dasherize(word: &str) -> String {
    let mut out = String::new();
    for (index, c) in word.chars().enumerate() {
        if c.is_uppercase() {
            if index > 0 {
                out.push('-');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn plural(word: &str) -> String {
    if let Some(stem) = word.strip_suffix('y')
        && !stem.ends_with(['a', 'e', 'i', 'o', 'u'])
    {
        return format!("{stem}ies");
    }
    if word.ends_with(['s', 'x', 'z']) || word.ends_with("ch") || word.ends_with("sh") {
        return format!("{word}es");
    }
    format!("{word}s")
}

/// The application as a graph of files, relative to its root.
pub struct Graph {
    root: PathBuf,
    psr4: Vec<(String, String)>,
    /// file → the files it reaches.
    edges: BTreeMap<String, BTreeSet<String>>,
    /// The wiring files that name each file.
    wired: HashMap<String, BTreeSet<String>>,
    tests: BTreeSet<String>,
    /// The tests whose code reads files, themselves or through a helper of tests/.
    readers: BTreeSet<String>,
    /// Every string of each file, for the changed files that are not PHP.
    strings: HashMap<String, Vec<String>>,
}

/// Configuration, providers, bootstrap, routes, migrations, seeders: Laravel reads them on every boot.
fn is_wiring(file: &str) -> bool {
    [
        "config/",
        "bootstrap/",
        "app/Providers/",
        "routes/",
        "database/migrations/",
        "database/seeders/",
    ]
    .iter()
    .any(|dir| file.starts_with(dir))
        || file == "tests/Pest.php"
}

/// A change to these runs everything.
fn is_global(file: &str) -> Option<&'static str> {
    if is_wiring(file) {
        return Some("the change touches the application's wiring");
    }
    match file {
        "composer.json" | "composer.lock" => Some("the change touches composer"),
        "phpunit.xml" | "phpunit.dist.xml" | "phpunit.xml.dist" | ".env.testing" | "artisan" => {
            Some("the change touches the test configuration")
        }
        _ if file.starts_with("lang/") && file.ends_with(".json") => {
            Some("the change touches the JSON translations")
        }
        _ => None,
    }
}

impl Graph {
    /// `tests`: the test files of the suite, relative to the root. `routes`: `php artisan route:list --json`.
    pub fn build(root: &Path, tests: &[String], routes: Option<&Value>) -> Graph {
        let mut psr4: Vec<(String, String)> = Vec::new();
        if let Ok(text) = fs::read_to_string(root.join("composer.json"))
            && let Ok(composer) = serde_json::from_str::<Value>(&text)
        {
            for section in ["autoload", "autoload-dev"] {
                if let Some(map) = composer[section]["psr-4"].as_object() {
                    for (prefix, dirs) in map {
                        let dirs: Vec<&str> = match dirs {
                            Value::String(dir) => vec![dir.as_str()],
                            Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
                            _ => vec![],
                        };
                        for dir in dirs {
                            psr4.push((prefix.clone(), format!("{}/", dir.trim_end_matches('/'))));
                        }
                    }
                }
            }
        }
        psr4.sort_by_key(|(prefix, _)| std::cmp::Reverse(prefix.len()));
        let mut graph = Graph {
            root: root.to_path_buf(),
            psr4,
            edges: BTreeMap::new(),
            wired: HashMap::new(),
            tests: tests.iter().cloned().collect(),
            readers: BTreeSet::new(),
            strings: HashMap::new(),
        };
        let mut files: Vec<String> = Vec::new();
        let mut dirs: BTreeSet<String> = graph.psr4.iter().map(|(_, dir)| dir.clone()).collect();
        dirs.extend(
            [
                "routes/",
                "config/",
                "bootstrap/",
                "database/",
                "resources/views/",
                "lang/",
                "tests/",
            ]
            .map(String::from),
        );
        for dir in &dirs {
            collect(root, &root.join(dir), &mut files);
        }
        files.extend(tests.iter().cloned());
        files.sort();
        files.dedup();
        let known: HashSet<String> = files.iter().cloned().collect();
        let mut parsed: BTreeMap<String, Parsed> = BTreeMap::new();
        for file in &files {
            let Ok(source) = fs::read_to_string(root.join(file)) else {
                continue;
            };
            let result = if file.ends_with(".blade.php") {
                parse_blade(&source)
            } else {
                parse(&source)
            };
            parsed.insert(file.clone(), result);
        }
        // Views and translation files, by the names strings give them.
        let views: HashSet<&str> = known
            .iter()
            .filter(|file| file.starts_with("resources/views/"))
            .map(String::as_str)
            .collect();
        let lang_files: BTreeMap<String, Vec<String>> = {
            let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for file in known
                .iter()
                .filter(|file| file.starts_with("lang/") && file.ends_with(".php"))
            {
                // lang/es/policies.php → policies; lang/vendor/x/es/y.php is left out.
                let parts: Vec<&str> = file.split('/').collect();
                if parts.len() == 3 {
                    map.entry(parts[2].trim_end_matches(".php").to_string())
                        .or_default()
                        .push(file.clone());
                }
            }
            map
        };
        let commands = commands(&parsed);
        let schemas = schemas(&parsed, &known);
        for (file, result) in &parsed {
            let mut targets: BTreeSet<String> = BTreeSet::new();
            for class in &result.classes {
                if let Some(target) = graph.class_file(class, &known) {
                    targets.insert(target);
                }
            }
            for text in &result.strings {
                if let Some(view) = view_file(text, &views) {
                    targets.insert(view);
                }
                if let Some((group, key)) = text.split_once('.')
                    && !key.is_empty()
                    && !text.contains(char::is_whitespace)
                    && let Some(found) = lang_files.get(group)
                {
                    targets.extend(found.iter().cloned());
                }
                if let Some(command) = text.split_whitespace().next()
                    && let Some(found) = commands.get(command)
                {
                    targets.insert(found.clone());
                }
            }
            if let Some(event) = &result.handles
                && file.starts_with("app/Listeners/")
                && let Some(event_file) = graph.class_file(event, &known)
            {
                graph
                    .edges
                    .entry(event_file)
                    .or_default()
                    .insert(file.clone());
            }
            if is_wiring(file) {
                for class in &result.classes {
                    if let Some(target) = graph.class_file(class, &known) {
                        graph.wired.entry(target).or_default().insert(file.clone());
                    }
                }
                let link = |from: &str, to: &[String], graph: &mut Graph| {
                    let Some(from) = graph.class_file(from, &known) else {
                        return;
                    };
                    for class in to {
                        if let Some(target) = graph.class_file(class, &known)
                            && target != from
                        {
                            graph.edges.entry(from.clone()).or_default().insert(target);
                        }
                    }
                };
                for statement in &result.statements {
                    let unique: Vec<String> = statement
                        .iter()
                        .filter(|class| graph.class_file(class, &known).is_some())
                        .cloned()
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect();
                    if (2..=4).contains(&unique.len()) {
                        link(&statement[0], &statement[1..], &mut graph);
                    }
                }
                for (key, values) in &result.pairs {
                    link(key, values, &mut graph);
                }
            }
            graph.edges.entry(file.clone()).or_default().extend(targets);
            graph.strings.insert(file.clone(), result.strings.clone());
        }
        // A model's factory, policy and observer, by Laravel's names for them.
        for file in &files {
            let Some(rest) = file
                .strip_prefix("app/Models/")
                .and_then(|rest| rest.strip_suffix(".php"))
            else {
                continue;
            };
            let base = rest.rsplit('/').next().unwrap_or(rest);
            for target in [
                format!("database/factories/{rest}Factory.php"),
                format!("app/Policies/{base}Policy.php"),
                format!("app/Observers/{base}Observer.php"),
            ] {
                if known.contains(&target) {
                    graph.edges.entry(file.clone()).or_default().insert(target);
                }
            }
        }
        graph.readers = graph
            .tests
            .iter()
            .filter(|test| graph.reads_through_helpers(test, &parsed))
            .cloned()
            .collect();
        if let Some(routes) = routes.and_then(Value::as_array) {
            graph.link_routes(routes, &known, &schemas);
        }
        graph
    }

    // Whether the test or a file of tests/ that it names reads files. What every test extends or uses
    // says nothing of one of them.
    fn reads_through_helpers(&self, test: &str, parsed: &BTreeMap<String, Parsed>) -> bool {
        const EVERY_TEST: [&str; 3] = [
            "tests/CreatesApplication.php",
            "tests/Pest.php",
            "tests/TestCase.php",
        ];
        let mut seen: HashSet<&str> = HashSet::new();
        let mut pending = vec![test];
        while let Some(file) = pending.pop() {
            if !seen.insert(file) || EVERY_TEST.contains(&file) {
                continue;
            }
            if parsed.get(file).is_some_and(|parsed| parsed.reads) {
                return true;
            }
            pending.extend(
                self.edges
                    .get(file)
                    .into_iter()
                    .flatten()
                    .filter(|target| self.is_test_side(target))
                    .map(String::as_str),
            );
        }
        false
    }

    // A test, or a file of its folder, such as the helpers of a module's tests.
    fn is_test_side(&self, file: &str) -> bool {
        file.starts_with("tests/") || self.tests.contains(file)
    }

    fn class_file(&self, class: &str, known: &HashSet<String>) -> Option<String> {
        let class = class.trim_start_matches('\\');
        for (prefix, dir) in &self.psr4 {
            if let Some(rest) = class.strip_prefix(prefix.as_str()) {
                let file = format!("{dir}{}.php", rest.replace('\\', "/"));
                if known.contains(&file) {
                    return Some(file);
                }
            }
        }
        None
    }

    // Each test file to the controllers, middleware and schemas of the routes its strings name.
    fn link_routes(
        &mut self,
        routes: &[Value],
        known: &HashSet<String>,
        schemas: &HashMap<String, Vec<String>>,
    ) {
        struct Route {
            segments: Vec<String>,
            name: Option<String>,
            targets: Vec<String>,
        }
        let mut list = Vec::new();
        for route in routes {
            let mut targets = Vec::new();
            if let Some(action) = route["action"].as_str() {
                let class = action.split('@').next().unwrap_or(action);
                if let Some(file) = self.class_file(class, known) {
                    targets.push(file);
                }
            }
            for middleware in route["middleware"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if let Some(file) =
                    self.class_file(middleware.split(':').next().unwrap_or(middleware), known)
                {
                    targets.push(file);
                }
            }
            let name = route["name"].as_str().map(String::from);
            // JSON:API: {server}.{type}.{action} names the schema of the type.
            if let Some(name) = &name {
                let parts: Vec<&str> = name.split('.').collect();
                if parts.len() >= 3
                    && let Some(files) = schemas.get(parts[1])
                {
                    targets.extend(files.iter().cloned());
                }
            }
            if targets.is_empty() {
                continue;
            }
            let uri = route["uri"].as_str().unwrap_or("");
            list.push(Route {
                segments: segments(uri),
                name,
                targets,
            });
        }
        let mut by_first: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, route) in list.iter().enumerate() {
            by_first
                .entry(route.segments.first().cloned().unwrap_or_default())
                .or_default()
                .push(index);
        }
        let names: HashMap<&str, usize> = list
            .iter()
            .enumerate()
            .filter_map(|(index, route)| Some((route.name.as_deref()?, index)))
            .collect();
        let test_side: Vec<String> = self
            .edges
            .keys()
            .filter(|file| self.is_test_side(file))
            .cloned()
            .collect();
        for file in test_side {
            let Some(strings) = self.strings.get(&file) else {
                continue;
            };
            let mut targets = BTreeSet::new();
            for text in strings {
                if let Some(index) = names.get(text.as_str()) {
                    targets.extend(list[*index].targets.iter().cloned());
                    continue;
                }
                let Some((literal, prefix)) = route_literal(text) else {
                    continue;
                };
                let candidates = by_first.get(&literal[0]).into_iter().flatten();
                for index in candidates {
                    let route = &list[*index];
                    if matches(&literal, prefix, &route.segments) {
                        targets.extend(route.targets.iter().cloned());
                    }
                }
            }
            self.edges.entry(file).or_default().extend(targets);
        }
    }

    /// The tests that `changed` (files relative to the root) can affect, without a map: those that
    /// reach it and, whatever changed, those that read files.
    pub fn select(&self, changed: &[String]) -> Selection {
        match self.place(changed, None) {
            Selection::Files(files) if !changed.is_empty() => {
                let mut files: BTreeSet<String> = files.into_iter().collect();
                files.extend(self.readers.iter().cloned());
                Selection::Files(files.into_iter().collect())
            }
            selection => selection,
        }
    }

    // The tests that reach `changed`. `read`: with a map, the changed files that some test read.
    fn place(&self, changed: &[String], read: Option<&HashSet<String>>) -> Selection {
        let mut reverse: HashMap<&str, Vec<&str>> = HashMap::new();
        for (from, targets) in &self.edges {
            for to in targets {
                reverse.entry(to.as_str()).or_default().push(from.as_str());
            }
        }
        let mut selected = BTreeSet::new();
        for file in changed {
            if let Some(reason) = is_global(file) {
                return Selection::Full(format!("{reason} ({file})"));
            }
            if self.tests.contains(file) {
                selected.insert(file.clone());
                continue;
            }
            // Outside the application only what a test reads matters.
            if file.starts_with("../") {
                continue;
            }
            let code = file.ends_with(".php") && self.in_graph_dirs(file);
            // The tests that read a file that is not the application's code are all it needs.
            let placed = !code && read.is_some_and(|read| read.contains(file));
            let exists = self.root.join(file).is_file();
            let starts: Vec<String> = if self.edges.contains_key(file) {
                vec![file.clone()]
            } else if file.ends_with(".php") {
                if !exists {
                    return Selection::Full(format!("a PHP file was deleted ({file})"));
                }
                if placed {
                    continue;
                }
                return Selection::Full(if code {
                    format!("{file} is outside the graph")
                } else {
                    unread(file, read.is_some())
                });
            } else if !self.in_graph_dirs(file)
                && !file.starts_with("resources/")
                && !self.is_test_side(file)
                && !file.starts_with("storage/")
            {
                // Docs, scripts, deployment: a string that names it does not tell who else reads it.
                if placed {
                    continue;
                }
                return Selection::Full(unread(file, read.is_some()));
            } else {
                // A fixture, template or asset: the files whose strings name it.
                let name = file.rsplit('/').next().unwrap_or(file);
                let found: Vec<String> = self
                    .strings
                    .iter()
                    .filter(|(_, strings)| strings.iter().any(|text| text.contains(name)))
                    .map(|(owner, _)| owner.clone())
                    .collect();
                if found.is_empty() {
                    if placed {
                        continue;
                    }
                    return Selection::Full(format!("no PHP file names {file}"));
                }
                found
            };
            let mut reached = 0;
            let mut seen: HashSet<&str> = HashSet::new();
            let mut queue: VecDeque<&str> = starts.iter().map(String::as_str).collect();
            while let Some(current) = queue.pop_front() {
                if !seen.insert(current) {
                    continue;
                }
                if self.tests.contains(current) {
                    selected.insert(current.to_string());
                    reached += 1;
                }
                for from in reverse.get(current).into_iter().flatten() {
                    queue.push_back(from);
                }
            }
            if reached == 0 && !placed {
                let why = if seen.iter().any(|file| self.wired.contains_key(*file)) {
                    "the wiring names it but no test reaches it"
                } else {
                    "no test reaches it"
                };
                return Selection::Full(format!("{file}: {why}"));
            }
        }
        Selection::Files(selected.into_iter().collect())
    }

    fn in_graph_dirs(&self, file: &str) -> bool {
        self.psr4
            .iter()
            .any(|(_, dir)| file.starts_with(dir.as_str()))
            || [
                "routes/",
                "config/",
                "bootstrap/",
                "database/",
                "resources/views/",
                "lang/",
            ]
            .iter()
            .any(|dir| file.starts_with(dir))
    }
}

fn unread(file: &str, recorded: bool) -> String {
    if recorded {
        format!("no recorded test reads {file}")
    } else {
        format!("nothing tells which tests read {file}")
    }
}

fn collect(root: &Path, dir: &Path, files: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, files);
        } else if path.extension().is_some_and(|ext| ext == "php")
            && let Ok(relative) = path.strip_prefix(root)
        {
            files.push(relative.to_string_lossy().into_owned());
        }
    }
}

fn view_file(text: &str, views: &HashSet<&str>) -> Option<String> {
    if text.is_empty()
        || text.len() > 120
        || text.contains(char::is_whitespace)
        || text.contains('/')
    {
        return None;
    }
    let name = text.rsplit("::").next().unwrap_or(text);
    let file = format!("resources/views/{}.blade.php", name.replace('.', "/"));
    views.contains(file.as_str()).then_some(file)
}

// Artisan commands by name: `$signature = 'name {args}'`, `$name = 'name'` or #[AsCommand(name: 'name')].
fn commands(parsed: &BTreeMap<String, Parsed>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for (file, result) in parsed {
        if !file.starts_with("app/Console/") {
            continue;
        }
        for text in &result.strings {
            let Some(name) = text.split_whitespace().next() else {
                continue;
            };
            if name.contains(':')
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, ':' | '-' | '_'))
            {
                map.insert(name.to_string(), file.clone());
                break;
            }
        }
    }
    map
}

// JSON:API schemas by resource type: every file of the schema's directory.
fn schemas(
    parsed: &BTreeMap<String, Parsed>,
    known: &HashSet<String>,
) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for (file, result) in parsed {
        if !file.starts_with("app/JsonApi/") || !file.ends_with("Schema.php") {
            continue;
        }
        let dir = file.rsplit_once('/').map_or("", |(dir, _)| dir);
        let siblings: Vec<String> = known
            .iter()
            .filter(|other| {
                other
                    .rsplit_once('/')
                    .is_some_and(|(parent, _)| parent == dir)
            })
            .cloned()
            .collect();
        let mut types = BTreeSet::new();
        let base = file
            .rsplit('/')
            .next()
            .unwrap_or(file)
            .trim_end_matches(".php")
            .trim_end_matches("Schema");
        types.insert(dasherize(&plural(base)));
        if let Some(model) = result
            .classes
            .iter()
            .find(|class| class.starts_with("App\\Models\\"))
        {
            types.insert(dasherize(&plural(
                model.rsplit('\\').next().unwrap_or(model),
            )));
        }
        if let Some(dir_name) = dir.rsplit('/').next() {
            types.insert(dasherize(dir_name));
        }
        // An explicit `$type = 'name'`.
        for text in &result.strings {
            if !text.is_empty()
                && text
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                && text.contains('-')
            {
                types.insert(text.clone());
            }
        }
        for name in types {
            map.entry(name)
                .or_default()
                .extend(siblings.iter().cloned());
        }
    }
    map
}

fn segments(uri: &str) -> Vec<String> {
    uri.trim_matches('/')
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| {
            if part.starts_with('{') {
                "*".to_string()
            } else {
                part.to_string()
            }
        })
        .collect()
}

// A string that may be a URI the test requests: its segments, interpolations as wildcards, and whether
// it ends with a slash (the start of a concatenated URI).
fn route_literal(text: &str) -> Option<(Vec<String>, bool)> {
    if text.len() > 300 || text.contains(char::is_whitespace) || !text.contains('/') {
        return None;
    }
    let mut text = text;
    for scheme in ["http://", "https://"] {
        if let Some(rest) = text.strip_prefix(scheme) {
            text = rest.split_once('/').map_or("", |(_, path)| path);
        }
    }
    let text = text.split(['?', '#']).next().unwrap_or("");
    let prefix = text.ends_with('/');
    let parts: Vec<String> = text
        .trim_matches('/')
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| {
            if part.contains('$') || part.contains('{') {
                "*".to_string()
            } else {
                part.to_string()
            }
        })
        .collect();
    if parts.len() < 2
        || parts[0] == "*"
        || parts
            .iter()
            .any(|part| part.contains('.') && part.ends_with("php"))
    {
        return None;
    }
    Some((parts, prefix))
}

fn matches(literal: &[String], prefix: bool, route: &[String]) -> bool {
    if literal.len() > route.len() || (!prefix && literal.len() != route.len()) {
        return false;
    }
    literal
        .iter()
        .zip(route)
        .all(|(a, b)| a == "*" || b == "*" || a == b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let composer = json!({"autoload": {"psr-4": {"App\\": "app/", "Database\\Factories\\": "database/factories/"}}, "autoload-dev": {"psr-4": {"Tests\\": "tests/"}}});
        fs::write(dir.path().join("composer.json"), composer.to_string()).unwrap();
        for (path, source) in files {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, source).unwrap();
        }
        dir
    }

    fn select(
        dir: &tempfile::TempDir,
        tests: &[&str],
        routes: Option<Value>,
        changed: &[&str],
    ) -> Selection {
        let tests: Vec<String> = tests.iter().map(|test| test.to_string()).collect();
        let graph = Graph::build(dir.path(), &tests, routes.as_ref());
        graph.select(
            &changed
                .iter()
                .map(|file| file.to_string())
                .collect::<Vec<_>>(),
        )
    }

    fn files(list: &[&str]) -> Selection {
        Selection::Files(list.iter().map(|file| file.to_string()).collect())
    }

    #[test]
    fn reads_the_classes_a_file_names() {
        let parsed = parse(
            r#"<?php
namespace App\Services;

use App\Models\{Policy, Receipt as Paid};
use Illuminate\Support\Str;
use function Foo\bar;

#[ObservedBy(Observers\PolicyObserver::class)]
final class Billing extends Base implements \App\Contracts\Bills
{
    use Concerns\Logs;

    // new Ignored();
    public function handle(Events\Billed $event): ?Paid
    {
        $x = new Helper();
        $y = Policy::query()->where('a', 1);
        $z = $this->helper();
        $w = 'App\Models\Claim';
        $label = <<<TXT
            template.name
            TXT;
        return now();
    }
}
"#,
        );
        for class in [
            "App\\Models\\Policy",
            "App\\Models\\Receipt",
            "App\\Services\\Observers\\PolicyObserver",
            "App\\Services\\Base",
            "App\\Contracts\\Bills",
            "App\\Services\\Concerns\\Logs",
            "App\\Services\\Helper",
            "App\\Models\\Claim",
        ] {
            assert!(
                parsed.classes.contains(&class.to_string()),
                "{class} missing from {:?}",
                parsed.classes
            );
        }
        assert!(
            !parsed.classes.iter().any(|class| class.ends_with("Ignored")
                || class.ends_with("now")
                || class.ends_with("helper")
                || class == "Foo\\bar")
        );
        assert_eq!(
            parsed.handles.as_deref(),
            Some("App\\Services\\Events\\Billed")
        );
        assert!(
            parsed
                .strings
                .iter()
                .any(|text| text.trim() == "template.name")
        );
    }

    #[test]
    fn a_change_selects_the_tests_that_reach_it() {
        let dir = app(&[
            (
                "app/Models/Policy.php",
                "<?php namespace App\\Models; class Policy {}",
            ),
            (
                "app/Models/Claim.php",
                "<?php namespace App\\Models; class Claim {}",
            ),
            (
                "database/factories/PolicyFactory.php",
                "<?php namespace Database\\Factories; class PolicyFactory {}",
            ),
            (
                "app/Services/Renewal.php",
                "<?php namespace App\\Services; use App\\Models\\Policy; class Renewal { function run(Policy $p) {} }",
            ),
            (
                "tests/Feature/RenewalTest.php",
                "<?php use App\\Services\\Renewal; it('renews', fn () => app(Renewal::class)->run());",
            ),
            (
                "tests/Feature/ClaimTest.php",
                "<?php use App\\Models\\Claim; it('claims', fn () => Claim::factory());",
            ),
        ]);
        let tests = [
            "tests/Feature/ClaimTest.php",
            "tests/Feature/RenewalTest.php",
        ];
        assert_eq!(
            select(&dir, &tests, None, &["app/Models/Policy.php"]),
            files(&["tests/Feature/RenewalTest.php"])
        );
        assert_eq!(
            select(
                &dir,
                &tests,
                None,
                &["database/factories/PolicyFactory.php"]
            ),
            files(&["tests/Feature/RenewalTest.php"])
        );
        assert_eq!(
            select(&dir, &tests, None, &["tests/Feature/ClaimTest.php"]),
            files(&["tests/Feature/ClaimTest.php"])
        );
        assert_eq!(
            select(
                &dir,
                &tests,
                None,
                &["tests/Feature/ClaimTest.php", "README.md"]
            ),
            Selection::Full("nothing tells which tests read README.md".into())
        );
        assert!(matches!(
            select(&dir, &tests, None, &["config/app.php"]),
            Selection::Full(_)
        ));
        assert!(matches!(
            select(&dir, &tests, None, &["composer.lock"]),
            Selection::Full(_)
        ));
        assert!(matches!(
            select(&dir, &tests, None, &["app/Models/Gone.php"]),
            Selection::Full(_)
        ));
    }

    #[test]
    fn routes_link_tests_to_controllers_and_middleware() {
        let dir = app(&[
            (
                "app/Http/Controllers/PolicyController.php",
                "<?php namespace App\\Http\\Controllers; class PolicyController {}",
            ),
            (
                "app/Http/Middleware/Locale.php",
                "<?php namespace App\\Http\\Middleware; class Locale {}",
            ),
            (
                "app/Http/Controllers/ClaimController.php",
                "<?php namespace App\\Http\\Controllers; class ClaimController {}",
            ),
            (
                "tests/Feature/PolicyTest.php",
                "<?php it('shows', fn () => $this->getJson(\"api/v1/policies/{$policy->id}/-actions/renew\"));",
            ),
            (
                "tests/Feature/ClaimTest.php",
                "<?php it('lists', fn () => $this->get(route('claims.index')));",
            ),
        ]);
        let routes = json!([
            {"uri": "api/v1/policies/{policy}/-actions/renew", "name": null, "action": "App\\Http\\Controllers\\PolicyController@renew", "middleware": ["api", "App\\Http\\Middleware\\Locale:es"]},
            {"uri": "api/v1/claims", "name": "claims.index", "action": "App\\Http\\Controllers\\ClaimController@index", "middleware": ["api"]}
        ]);
        let tests = [
            "tests/Feature/ClaimTest.php",
            "tests/Feature/PolicyTest.php",
        ];
        assert_eq!(
            select(
                &dir,
                &tests,
                Some(routes.clone()),
                &["app/Http/Controllers/PolicyController.php"]
            ),
            files(&["tests/Feature/PolicyTest.php"])
        );
        assert_eq!(
            select(
                &dir,
                &tests,
                Some(routes.clone()),
                &["app/Http/Middleware/Locale.php"]
            ),
            files(&["tests/Feature/PolicyTest.php"])
        );
        assert_eq!(
            select(
                &dir,
                &tests,
                Some(routes),
                &["app/Http/Controllers/ClaimController.php"]
            ),
            files(&["tests/Feature/ClaimTest.php"])
        );
        // Without the routes, nothing reaches a controller: the whole suite runs.
        assert!(matches!(
            select(
                &dir,
                &tests,
                None,
                &["app/Http/Controllers/ClaimController.php"]
            ),
            Selection::Full(_)
        ));
    }

    #[test]
    fn wiring_listeners_views_and_commands() {
        let dir = app(&[
            (
                "app/Events/Paid.php",
                "<?php namespace App\\Events; class Paid {}",
            ),
            (
                "app/Listeners/SendReceipt.php",
                "<?php namespace App\\Listeners; use App\\Events\\Paid; class SendReceipt { public function handle(Paid $e) { return view('mail.receipt'); } }",
            ),
            (
                "app/Contracts/Gateway.php",
                "<?php namespace App\\Contracts; interface Gateway {}",
            ),
            (
                "app/Services/Stripe.php",
                "<?php namespace App\\Services; class Stripe {}",
            ),
            (
                "app/Providers/AppServiceProvider.php",
                "<?php namespace App\\Providers; use App\\Contracts\\Gateway; use App\\Services\\Stripe; class AppServiceProvider { function register() { $this->app->bind(Gateway::class, Stripe::class); } }",
            ),
            (
                "app/Console/Commands/Purge.php",
                "<?php namespace App\\Console\\Commands; class Purge { protected $signature = 'records:purge {--days=}'; }",
            ),
            (
                "resources/views/mail/receipt.blade.php",
                "<p>{{ __('receipts.title') }}</p>",
            ),
            (
                "lang/es/receipts.php",
                "<?php return ['title' => 'Recibo'];",
            ),
            (
                "tests/Feature/PayTest.php",
                "<?php use App\\Events\\Paid; use App\\Contracts\\Gateway; it('pays', fn () => event(new Paid));",
            ),
            (
                "tests/Feature/PurgeTest.php",
                "<?php it('purges', fn () => $this->artisan('records:purge --days=3'));",
            ),
            ("tests/fixtures/receipt.xlsx", "x"),
            (
                "tests/Feature/ImportTest.php",
                "<?php it('imports', fn () => fixture('tests/fixtures/receipt.xlsx'));",
            ),
        ]);
        let tests = [
            "tests/Feature/ImportTest.php",
            "tests/Feature/PayTest.php",
            "tests/Feature/PurgeTest.php",
        ];
        assert_eq!(
            select(&dir, &tests, None, &["app/Listeners/SendReceipt.php"]),
            files(&["tests/Feature/PayTest.php"])
        );
        assert_eq!(
            select(
                &dir,
                &tests,
                None,
                &["resources/views/mail/receipt.blade.php"]
            ),
            files(&["tests/Feature/PayTest.php"])
        );
        assert_eq!(
            select(&dir, &tests, None, &["lang/es/receipts.php"]),
            files(&["tests/Feature/PayTest.php"])
        );
        assert_eq!(
            select(&dir, &tests, None, &["app/Services/Stripe.php"]),
            files(&["tests/Feature/PayTest.php"])
        );
        assert_eq!(
            select(&dir, &tests, None, &["app/Console/Commands/Purge.php"]),
            files(&["tests/Feature/PurgeTest.php"])
        );
        assert_eq!(
            select(&dir, &tests, None, &["tests/fixtures/receipt.xlsx"]),
            files(&["tests/Feature/ImportTest.php"])
        );
        assert!(matches!(
            select(
                &dir,
                &tests,
                None,
                &["app/Providers/AppServiceProvider.php"]
            ),
            Selection::Full(_)
        ));
    }

    #[test]
    fn route_literals() {
        assert_eq!(
            route_literal("/api/v1/policies/"),
            Some((vec!["api".into(), "v1".into(), "policies".into()], true))
        );
        assert_eq!(
            route_literal("api/v1/x/{$p->id}?include=a"),
            Some((
                vec!["api".into(), "v1".into(), "x".into(), "*".into()],
                false
            ))
        );
        assert_eq!(route_literal("hello world/x"), None);
        assert_eq!(route_literal("one"), None);
        assert!(matches(
            &segments("api/v1"),
            true,
            &segments("api/v1/policies/{policy}")
        ));
        assert!(!matches(
            &segments("api/v1"),
            false,
            &segments("api/v1/policies/{policy}")
        ));
        assert_eq!(dasherize(&plural("PolicyCategory")), "policy-categories");
        assert_eq!(dasherize(&plural("Branch")), "branches");
    }
}

/// The path relative to `root`, with `../` for what is outside it.
fn relative(path: &Path, root: &Path) -> String {
    let mut up = String::new();
    for base in root.ancestors() {
        if let Ok(rest) = path.strip_prefix(base) {
            return format!("{up}{}", rest.display());
        }
        up.push_str("../");
    }
    path.display().to_string()
}

/// What the map keeps of each path the extension reported, a folder's with a slash at the end: the path
/// relative to the root and, through a symbolic link, also the one git knows. Nothing for a path that git
/// ignores, such as a log or a compiled view: no change has it.
fn tracked<'a>(reported: &BTreeSet<&'a str>, root: &Path) -> HashMap<&'a str, Vec<String>> {
    let repository = tia::git::toplevel(root).unwrap_or_else(|_| root.to_path_buf());
    let mut found: HashMap<&str, Vec<String>> = HashMap::new();
    let mut real: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for &report in reported {
        if report == ANY {
            found.insert(report, vec![ANY.into()]);
            continue;
        }
        let path = Path::new(report);
        // Whether a folder exists says nothing of its files.
        if !report.ends_with('/') && path.is_dir() {
            continue;
        }
        let target = path.canonicalize().ok().or_else(|| {
            let parent = path.parent()?.canonicalize().ok()?;
            Some(parent.join(path.file_name()?))
        });
        let name = |path: &Path| {
            let name = relative(path, root);
            match (report.ends_with('/'), name.as_str()) {
                (true, "") => "./".to_string(),
                (true, folder) if !folder.ends_with('/') => format!("{folder}/"),
                _ => name,
            }
        };
        let names = found.entry(report).or_default();
        names.push(name(path));
        if let Some(target) = target.filter(|target| target.starts_with(&repository)) {
            let target = name(&target);
            if target != names[0] {
                names.push(target.clone());
            }
            // git refuses the whole list for one of these.
            if !target.ends_with("./") {
                real.entry(target).or_default().push(report);
            }
        }
    }
    for ignored in ignored(root, real.keys()) {
        for report in real.get(&ignored).into_iter().flatten() {
            found.remove(report);
        }
    }
    found
}

/// The paths that git ignores; none when it cannot tell.
fn ignored<'a>(root: &Path, paths: impl Iterator<Item = &'a String>) -> Vec<String> {
    use std::io::Write;
    let list: String = paths.map(|path| format!("{path}\0")).collect();
    let run = || -> std::io::Result<Vec<u8>> {
        let mut input = tempfile::tempfile()?;
        input.write_all(list.as_bytes())?;
        std::io::Seek::rewind(&mut input)?;
        let output = std::process::Command::new("git")
            .current_dir(root)
            .args(["check-ignore", "-z", "--stdin"])
            .stdin(input)
            .stderr(std::process::Stdio::null())
            .output()?;
        Ok(output.stdout)
    };
    String::from_utf8_lossy(&run().unwrap_or_default())
        .split_terminator('\0')
        .map(String::from)
        .collect()
}

/// In the map's reads, any file: the test started a process, which can read them all.
const ANY: &str = "*";

/// Takes out of the map the tests that ran or read a file of `changes`, those since the commit it was
/// recorded on: the map is about to stand for another commit, where that file has other lines.
pub fn forget(map: &mut tia::Map, changes: &[tia::FileChange]) {
    let reads = Reads::new(map);
    let index = map.index();
    let mut stale: BTreeSet<String> = BTreeSet::new();
    for change in changes {
        stale.extend(reads.tests(change).into_iter().map(String::from));
        if let Some(&id) = index.file_ids.get(change.path.as_str()) {
            let tests = index.tests_by_file[id as usize].iter();
            stale.extend(tests.map(|test| map.tests[*test as usize].name.clone()));
        }
    }
    map.tests.retain(|test| !stale.contains(&test.name));
}

/// Folds the lines the laravel_tia extension wrote to `dir` ({"test": ..., "functions": ["id", "id\tfile\tstart\tend\tname"],
/// "reads": ["path\tid,id"], "boot": ["path\tid,id"]}, with `?` before a path only asked about) into `map`, in the TIA engine's
/// format: one `php` binary whose tests are the test files. The tests that ran replace what the map knew of them. Functions
/// outside the root, and vendor/, are left out. A test of `failed` stopped before it ran all it runs, so
/// the map does not vouch for it. Returns how many tests ran.
pub fn record(
    map: &mut tia::Map,
    dir: &Path,
    root: &Path,
    commit: &str,
    failed: &BTreeSet<String>,
) -> usize {
    type Function = (String, u32, u32, String);
    let prefix = format!("{}/", root.display());
    // Every function once, and each test as the indexes of the functions it ran.
    let mut functions: Vec<Function> = Vec::new();
    let mut function_ids: HashMap<Function, u32> = HashMap::new();
    let mut intern = |function: Function| -> u32 {
        *function_ids.entry(function).or_insert_with_key(|function| {
            functions.push(function.clone());
            functions.len() as u32 - 1
        })
    };
    let mut known: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    let mut known_reads: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut unproven: BTreeSet<String> = BTreeSet::new();
    let known_paths = map.reads.take().unwrap_or_default();
    for test in &map.tests {
        if !test.passed {
            unproven.insert(test.name.clone());
        }
        let paths = test
            .reads
            .iter()
            .map(|&at| known_paths[at as usize].clone());
        known_reads.insert(test.name.clone(), paths.collect());
        let ran = known.entry(test.name.clone()).or_default();
        for &function in &test.functions {
            let function = &map.functions[function as usize];
            for span in &function.spans {
                ran.insert(intern((
                    map.files[span.file as usize].clone(),
                    span.start,
                    span.end,
                    function.name.clone(),
                )));
            }
        }
    }
    // One file per process, in the order it ran: a function's first report carries what it is.
    let mut ran: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    let texts: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| fs::read_to_string(entry.path()).ok())
        .collect();
    // The paths each test read, those each function read for any test, and those of the boot.
    let mut read: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut read_by: HashMap<u32, BTreeSet<String>> = HashMap::new();
    let mut boot: BTreeSet<String> = BTreeSet::new();
    for text in &texts {
        let mut described: HashMap<u32, Option<u32>> = HashMap::new();
        for line in text.lines() {
            let Ok(row) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let Some(test) = row["test"].as_str() else {
                continue;
            };
            let functions = ran.entry(test.to_string()).or_default();
            for report in row["functions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let mut parts = report.splitn(5, '\t');
                let Some(Ok(id)) = parts.next().map(str::parse::<u32>) else {
                    continue;
                };
                if let (Some(file), Some(start), Some(end), Some(name)) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
                {
                    let function = match (start.parse(), end.parse(), file.strip_prefix(&prefix)) {
                        (Ok(start), Ok(end), Some(relative))
                            if !relative.starts_with("vendor/") =>
                        {
                            Some(intern((relative.to_string(), start, end, name.to_string())))
                        }
                        _ => None,
                    };
                    described.insert(id, function);
                }
                if let Some(Some(function)) = described.get(&id) {
                    functions.insert(*function);
                }
            }
            let paths = |field: &str| -> Vec<(String, Vec<u32>)> {
                let reports = row[field].as_array().into_iter().flatten();
                reports
                    .filter_map(Value::as_str)
                    .filter_map(|report| report.rsplit_once('\t'))
                    .map(|(path, ids)| {
                        let ids = ids.split(',').filter_map(|id| id.parse().ok()).collect();
                        (path.to_string(), ids)
                    })
                    .collect()
            };
            // Packages look at whole folders while they boot: only what they open counts.
            boot.extend(
                paths("boot")
                    .into_iter()
                    .map(|(path, _)| path)
                    .filter(|path| !path.starts_with('?')),
            );
            let test_reads = read.entry(test.to_string()).or_default();
            for (path, ids) in paths("reads") {
                let path = path.trim_start_matches('?').to_string();
                for id in ids {
                    if let Some(Some(function)) = described.get(&id) {
                        read_by.entry(*function).or_default().insert(path.clone());
                    }
                }
                test_reads.insert(path);
            }
        }
    }
    let count = ran.len();
    let reported: BTreeSet<&str> = read
        .values()
        .chain(read_by.values())
        .chain([&boot])
        .flatten()
        .map(String::as_str)
        .collect();
    let tracked = tracked(&reported, root);
    let names = |paths: &BTreeSet<String>| -> BTreeSet<String> {
        paths
            .iter()
            .filter_map(|path| tracked.get(path.as_str()))
            .flatten()
            .cloned()
            .collect()
    };
    for test in ran.keys() {
        unproven.remove(test);
    }
    unproven.extend(failed.iter().cloned());
    known.extend(ran);
    known_reads.extend(
        read.iter()
            .map(|(test, paths)| (test.clone(), names(paths))),
    );
    // A test that ran a function that reads a file depends on it, though another test of its process
    // read it first and the function kept what it had.
    let read_by: HashMap<u32, BTreeSet<String>> = read_by
        .iter()
        .map(|(function, paths)| (*function, names(paths)))
        .collect();
    for (test, functions) in &known {
        let reads = known_reads.entry(test.clone()).or_default();
        for paths in functions
            .iter()
            .filter_map(|function| read_by.get(function))
        {
            reads.extend(paths.iter().cloned());
        }
    }
    let boot: BTreeSet<String> = map
        .boot
        .drain(..)
        .chain(names(&boot))
        // PHP code read at boot is what Laravel looks for commands and listeners in: that code's own
        // functions tell which tests run it. A folder's list is read again on the next boot.
        .filter(|path| path != ANY && !path.ends_with(".php") && !path.ends_with('/'))
        .collect();
    let paths: BTreeSet<&String> = known_reads.values().flatten().collect();
    let path_ids: HashMap<&str, u32> = paths
        .iter()
        .enumerate()
        .map(|(at, path)| (path.as_str(), at as u32))
        .collect();
    // The map keeps the files and functions some test still runs, in order.
    let used: BTreeSet<u32> = known.values().flatten().copied().collect();
    let mut order: Vec<u32> = used.into_iter().collect();
    order.sort_by(|a, b| functions[*a as usize].cmp(&functions[*b as usize]));
    let files: Vec<String> = order
        .iter()
        .map(|id| functions[*id as usize].0.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let file_ids: HashMap<&str, u32> = files
        .iter()
        .enumerate()
        .map(|(at, file)| (file.as_str(), at as u32))
        .collect();
    let renumber: HashMap<u32, u32> = order
        .iter()
        .enumerate()
        .map(|(at, id)| (*id, at as u32))
        .collect();
    let map_functions = order
        .iter()
        .map(|id| {
            let (file, start, end, name) = &functions[*id as usize];
            tia::Function {
                name: if name.is_empty() {
                    file.clone()
                } else {
                    name.clone()
                },
                spans: vec![tia::Span {
                    file: file_ids[file.as_str()],
                    start: *start,
                    end: *end,
                }],
            }
        })
        .collect();
    let tests = known
        .into_iter()
        .map(|(name, ran)| {
            let mut ids: Vec<u32> = ran.iter().map(|id| renumber[id]).collect();
            ids.sort_unstable();
            tia::Test {
                binary: 0,
                functions: ids,
                passed: !unproven.contains(&name),
                millis: 0,
                js_gaps: Vec::new(),
                reads: known_reads[&name]
                    .iter()
                    .map(|path| path_ids[path.as_str()])
                    .collect(),
                name,
            }
        })
        .collect();
    *map = tia::Map {
        format: tia::FORMAT,
        commit: commit.to_string(),
        created_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|at| at.as_secs())
            .unwrap_or_default(),
        rustc: String::new(),
        cargo_args: Vec::new(),
        files,
        functions: map_functions,
        binaries: vec![tia::Binary {
            id: "php".into(),
            package: "php".into(),
            kind: "php".into(),
            packages: Vec::new(),
            opaque: false,
        }],
        units: Vec::new(),
        tests,
        ignored: Vec::new(),
        reads: Some(paths.into_iter().cloned().collect()),
        boot: boot.into_iter().collect(),
    };
    count
}

/// The tests that read each path of the map.
struct Reads(HashMap<String, Vec<String>>);

impl Reads {
    fn new(map: &tia::Map) -> Reads {
        let mut tests: HashMap<String, Vec<String>> = HashMap::new();
        let paths = map.reads.as_deref().unwrap_or_default();
        for test in &map.tests {
            for &path in &test.reads {
                tests
                    .entry(paths[path as usize].clone())
                    .or_default()
                    .push(test.name.clone());
            }
        }
        Reads(tests)
    }

    fn of(&self, path: &str) -> impl Iterator<Item = &str> {
        self.0.get(path).into_iter().flatten().map(String::as_str)
    }

    /// The tests that read the changed file or, when it is new or deleted, listed a folder above it. A
    /// list of paths, without lines, does not tell whether they are new.
    fn tests(&self, change: &tia::FileChange) -> BTreeSet<&str> {
        let mut tests: BTreeSet<&str> = self.of(&change.path).collect();
        if change.kind != tia::ChangeKind::Modified || change.hunks.is_empty() {
            let mut above = change.path.as_str();
            while let Some((folder, _)) = above.trim_end_matches('/').rsplit_once('/') {
                above = &change.path[..folder.len() + 1];
                tests.extend(self.of(above));
            }
            if !change.path.starts_with("../") {
                tests.extend(self.of("./"));
            }
        }
        tests
    }
}

/// How many of the changes are outside the application, where no test read them.
pub fn unread_outside(map: &tia::Map, changes: &[tia::FileChange]) -> usize {
    let reads = Reads::new(map);
    changes
        .iter()
        .filter(|change| change.path.starts_with("../") && reads.tests(change).is_empty())
        .count()
}

/// Whether a string of the PHP file goes over several lines: a line of it can look like a comment.
fn has_long_strings(source: &str) -> bool {
    tokens(source)
        .iter()
        .any(|token| matches!(token, Token::Str(text) if text.contains('\n')))
}

/// Whether every line a hunk adds or removes is blank, a comment, or a namespace import (`use` at the
/// start of the line; a trait's `use` is indented inside its class): an import alone changes nothing,
/// the code that starts using it changes as well. A test that reads the file as text still sees it.
fn changes_nothing(hunk: &tia::git::Hunk) -> bool {
    hunk.removed.iter().chain(&hunk.added).all(|line| {
        let code = line.trim();
        // What follows a comment that ends in this line is code.
        if code.split_once("*/").is_some_and(|(_, rest)| !rest.trim().is_empty()) {
            return false;
        }
        code.is_empty()
            || code.starts_with("//")
            || (code.starts_with('#') && !code.starts_with("#["))
            || code.starts_with("/*")
            // A docblock's line, not a product continued from the line before (`* $rate`).
            || code == "*"
            || code.starts_with("*/")
            || code.strip_prefix("* ").is_some_and(|rest| !rest.starts_with(['$', '(']) && !rest.starts_with(|c: char| c.is_ascii_digit()))
            || (line.starts_with("use ") && code.ends_with(';'))
    })
}

/// The tests `changes` affect. In a file the map knows, a changed line inside a function selects the
/// tests that ran that function (the innermost one, as the TIA engine decides), and a line outside every
/// function (a constant, a property, an import) the tests that ran any code of the file; the tests that
/// name the file's class themselves also run, since reading a constant runs no code of its file. A file no
/// test ran (an interface, an enum, a view) is placed by the source graph. Whatever the lines are, the
/// tests that read the file, or listed the folder where it is new, run. Test files the map does not know,
/// and those that failed when it was recorded, always run; those that started a process, on any change.
pub fn select(
    map: &tia::Map,
    graph: &Graph,
    changes: &[tia::FileChange],
    granularity: tia::select::Granularity,
) -> Selection {
    let index = map.index();
    let recorded: HashSet<&str> = map.tests.iter().map(|test| test.name.as_str()).collect();
    let mut selected: BTreeSet<String> = graph
        .tests
        .iter()
        .filter(|test| !recorded.contains(test.as_str()))
        .cloned()
        .collect();
    let unproven = map.tests.iter().filter(|test| !test.passed);
    selected.extend(unproven.map(|test| test.name.clone()));
    let reads = Reads::new(map);
    if !changes.is_empty() {
        selected.extend(reads.of(ANY).map(String::from));
    }
    let mut read = HashSet::new();
    let mut unplaced = Vec::new();
    for change in changes {
        let file = change.path.as_str();
        if let Some(reason) = is_global(file) {
            return Selection::Full(format!("{reason} ({file})"));
        }
        if map.boot.iter().any(|path| path == file) {
            return Selection::Full(format!("the application reads {file} when it boots"));
        }
        let readers = reads.tests(change);
        if !readers.is_empty() {
            read.insert(file.to_string());
        }
        selected.extend(readers.into_iter().map(String::from));
        if graph.tests.contains(file) {
            selected.insert(file.to_string());
            continue;
        }
        let Some(&id) = index.file_ids.get(file) else {
            unplaced.push(file.to_string());
            continue;
        };
        let mut tests: BTreeSet<u32> = BTreeSet::new();
        let whole = || index.tests_by_file[id as usize].iter().copied();
        let comments = file.ends_with(".php")
            && fs::read_to_string(graph.root.join(file))
                .is_ok_and(|source| !has_long_strings(&source));
        let hunks: Vec<&tia::git::Hunk> = change
            .hunks
            .iter()
            .filter(|hunk| !(comments && changes_nothing(hunk)))
            .collect();
        if change.hunks.is_empty()
            || (granularity == tia::select::Granularity::File && !hunks.is_empty())
        {
            tests.extend(whole());
        }
        for hunk in hunks
            .into_iter()
            .filter(|_| granularity == tia::select::Granularity::Function)
        {
            let (_, functions, outside) = tia::affected(&index.spans_by_file[id as usize], hunk);
            for function in functions {
                tests.extend(index.tests_by_function[function as usize].iter().copied());
            }
            if outside {
                tests.extend(whole());
            }
        }
        selected.extend(
            tests
                .into_iter()
                .map(|test| map.tests[test as usize].name.clone()),
        );
        selected.extend(
            graph
                .tests
                .iter()
                .filter(|test| {
                    graph
                        .edges
                        .get(*test)
                        .is_some_and(|targets| targets.contains(file))
                })
                .cloned(),
        );
    }
    if !unplaced.is_empty() {
        match graph.place(&unplaced, Some(&read)) {
            Selection::Full(reason) => return Selection::Full(reason),
            Selection::Files(files) => selected.extend(files),
        }
    }
    // The map can know tests that are gone.
    selected.retain(|test| graph.tests.contains(test));
    Selection::Files(selected.into_iter().collect())
}

#[cfg(test)]
mod map_tests {
    use super::*;
    use serde_json::json;

    fn hunk(old_start: u32, old_count: u32) -> tia::git::Hunk {
        tia::git::Hunk {
            old_start,
            old_count,
            new_start: old_start,
            removed: vec!["x".into()],
            added: vec!["y".into()],
            in_string: true,
        }
    }

    #[test]
    fn a_recorded_run_selects_the_tests_that_ran_the_changed_function() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("app");
        for (path, source) in [
            (
                "composer.json",
                r#"{"autoload": {"psr-4": {"App\\": "app/"}}}"#,
            ),
            (
                "app/Models/Policy.php",
                "<?php namespace App\\Models;\nclass Policy {\n    const KIND = 'p';\n    function renew() {\n        return 1;\n    }\n    function cancel() {\n        return 2;\n    }\n}\n",
            ),
            (
                "app/Enums/Status.php",
                "<?php namespace App\\Enums; enum Status { case Active; }",
            ),
            (
                "app/Services/Renewal.php",
                "<?php namespace App\\Services; use App\\Enums\\Status; class Renewal { function run() { return Status::Active; } }",
            ),
            (
                "tests/Feature/RenewalTest.php",
                "<?php use App\\Services\\Renewal; it('renews', fn () => (new Renewal)->run());",
            ),
            (
                "tests/Feature/CancelTest.php",
                "<?php it('cancels', fn () => true);",
            ),
            (
                "tests/Feature/PolicyTest.php",
                "<?php use App\\Models\\Policy; it('reads', fn () => Policy::KIND);",
            ),
            (
                "tests/Feature/NewTest.php",
                "<?php it('is new', fn () => true);",
            ),
        ] {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, source).unwrap();
        }
        let lines = dir.path().join("tia");
        fs::create_dir(&lines).unwrap();
        let at = |id: u32, function: &str| format!("{id}\t{}/{function}", root.display());
        // Process 1 describes each function the first time it reports it; process 2 has its own ids.
        let rows = [
            json!({"test": "tests/Feature/RenewalTest.php", "functions": [
                at(0, "app/Services/Renewal.php\t1\t1\tApp\\Services\\Renewal::run"),
                at(1, "app/Models/Policy.php\t4\t6\tApp\\Models\\Policy::renew"),
                at(2, "app/Models/Policy.php\t0\t0\t"),
                at(3, "vendor/x.php\t1\t2\tx"),
            ]}),
            json!({"test": "tests/Feature/PolicyTest.php", "functions": ["3"]}),
        ];
        fs::write(
            lines.join("1.jsonl"),
            rows.iter()
                .map(|row| format!("{row}\n"))
                .collect::<String>(),
        )
        .unwrap();
        fs::write(lines.join("2.jsonl"), format!("{}\n", json!({"test": "tests/Feature/CancelTest.php", "functions": [at(0, "app/Models/Policy.php\t7\t9\tApp\\Models\\Policy::cancel")]}))).unwrap();
        let mut map = tia::Map {
            format: tia::FORMAT,
            commit: String::new(),
            created_at: 0,
            rustc: String::new(),
            cargo_args: Vec::new(),
            files: Vec::new(),
            functions: Vec::new(),
            binaries: Vec::new(),
            units: Vec::new(),
            tests: Vec::new(),
            ignored: Vec::new(),
            reads: None,
            boot: Vec::new(),
        };
        assert_eq!(record(&mut map, &lines, &root, "abc", &BTreeSet::new()), 3);
        assert_eq!(
            map.files,
            ["app/Models/Policy.php", "app/Services/Renewal.php"]
        );
        // A second run of one test replaces only what the map knew of it.
        fs::remove_file(lines.join("1.jsonl")).unwrap();
        assert_eq!(record(&mut map, &lines, &root, "def", &BTreeSet::new()), 1);
        assert_eq!(
            (map.tests.len(), map.functions.len(), map.commit.as_str()),
            (3, 4, "def")
        );

        let tests: Vec<String> = [
            "tests/Feature/CancelTest.php",
            "tests/Feature/NewTest.php",
            "tests/Feature/PolicyTest.php",
            "tests/Feature/RenewalTest.php",
        ]
        .map(String::from)
        .to_vec();
        let graph = Graph::build(&root, &tests, None);
        let pick_with =
            |granularity: tia::select::Granularity, path: &str, hunks: Vec<tia::git::Hunk>| {
                match select(
                    &map,
                    &graph,
                    &[tia::FileChange {
                        path: path.into(),
                        kind: tia::ChangeKind::Modified,
                        hunks,
                    }],
                    granularity,
                ) {
                    Selection::Files(files) => files
                        .into_iter()
                        .map(|file| file.trim_start_matches("tests/Feature/").to_string())
                        .collect::<Vec<_>>(),
                    Selection::Full(reason) => vec![format!("full: {reason}")],
                }
            };
        let pick = |path: &str, hunks: Vec<tia::git::Hunk>| {
            pick_with(tia::select::Granularity::Function, path, hunks)
        };
        // By file, as Pest does: every test that ran code of the file, but still not for an import.
        assert_eq!(
            pick_with(
                tia::select::Granularity::File,
                "app/Models/Policy.php",
                vec![hunk(8, 1)]
            )
            .len(),
            4
        );
        // Inside cancel(): its test, the test that names the class, and the new one.
        assert_eq!(
            pick("app/Models/Policy.php", vec![hunk(8, 1)]),
            ["CancelTest.php", "NewTest.php", "PolicyTest.php"]
        );
        // An import or a comment changes nothing; an indented `use` (a trait) does.
        let lines = |added: &[&str]| tia::git::Hunk {
            old_start: 2,
            old_count: 0,
            new_start: 2,
            removed: Vec::new(),
            added: added.iter().map(|line| line.to_string()).collect(),
            in_string: true,
        };
        assert_eq!(
            pick(
                "app/Models/Policy.php",
                vec![lines(&["use App\\Enums\\Status;", "", "// why"])]
            ),
            ["NewTest.php", "PolicyTest.php"]
        );
        assert_eq!(
            pick(
                "app/Models/Policy.php",
                vec![lines(&["    use HasFactory;"])]
            )
            .len(),
            4
        );
        // The constant, outside every function: every test that ran code of the file.
        assert_eq!(
            pick("app/Models/Policy.php", vec![hunk(3, 1)]),
            [
                "CancelTest.php",
                "NewTest.php",
                "PolicyTest.php",
                "RenewalTest.php"
            ]
        );
        // A list of paths, without lines: the whole file.
        assert_eq!(
            pick("app/Models/Policy.php", Vec::new()),
            [
                "CancelTest.php",
                "NewTest.php",
                "PolicyTest.php",
                "RenewalTest.php"
            ]
        );
        // No test ran the enum: the source graph places it.
        assert_eq!(
            pick("app/Enums/Status.php", vec![hunk(1, 1)]),
            ["NewTest.php", "RenewalTest.php"]
        );
        assert!(pick("config/app.php", Vec::new())[0].starts_with("full: "));
    }

    /// What `lines`, one process's reports, make of the map of an application in a git repository.
    fn recorded(
        files: &[(&str, &str)],
        lines: &[Value],
        failed: &[&str],
    ) -> (tempfile::TempDir, tia::Map) {
        let dir = tempfile::tempdir().unwrap();
        for (path, source) in files {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, source).unwrap();
        }
        tia::git::git(dir.path(), &["init", "-q"]).unwrap();
        let mut map = tia::Map::default();
        let reports = tempfile::tempdir().unwrap();
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        let base = dir.path().canonicalize().unwrap();
        fs::write(
            reports.path().join("1.jsonl"),
            text.replace("ROOT", &base.display().to_string()),
        )
        .unwrap();
        let failed = failed.iter().map(|test| test.to_string()).collect();
        record(&mut map, reports.path(), &base.join("app"), "abc", &failed);
        (dir, map)
    }

    fn reads<'a>(map: &'a tia::Map, test: &str) -> Vec<&'a str> {
        let test = map.tests.iter().find(|other| other.name == test).unwrap();
        let paths = map.reads.as_ref().unwrap();
        test.reads
            .iter()
            .map(|&path| paths[path as usize].as_str())
            .collect()
    }

    fn changed(path: &str, kind: tia::ChangeKind, added: &[&str]) -> tia::FileChange {
        tia::FileChange {
            path: path.into(),
            kind,
            hunks: vec![tia::git::Hunk {
                old_start: 3,
                old_count: 0,
                new_start: 4,
                removed: Vec::new(),
                added: added.iter().map(|line| line.to_string()).collect(),
                in_string: true,
            }],
        }
    }

    #[test]
    fn the_map_keeps_what_each_test_read() {
        let files = [
            ("app/composer.json", "{}"),
            ("app/app/A.php", "<?php"),
            ("app/docs/a.md", "a"),
            ("app/.gitignore", "/storage\n"),
            ("app/storage/log", ""),
            ("shared/cases.json", "{}"),
        ];
        let load = "0\tROOT/app/tests/Support/Docs.php\t3\t5\tDocs::load";
        let get = "1\tROOT/app/tests/Support/Docs.php\t7\t9\tDocs::get";
        let lines = [
            json!({"test": "tests/One.php", "functions": [load, get], "boot": ["ROOT/app/.env\t", "?ROOT/app/bun.lock\t", "ROOT/app/app/A.php\t", "ROOT/app/app/\t"],
                "reads": ["ROOT/app/docs/a.md\t0,1", "ROOT/app/storage/log\t", "ROOT/app/\t"]}),
            // Another test of the process finds what load() kept.
            json!({"test": "tests/Two.php", "functions": ["1"], "reads": ["?ROOT/shared/cases.json\t", "?ROOT/app/app\t", "ROOT/app/app/\t", "ROOT/app/none.md\t"], "boot": []}),
            json!({"test": "tests/Three.php", "functions": [], "reads": ["*\t"], "boot": ["*\t"]}),
        ];
        let (_dir, map) = recorded(&files, &lines, &["tests/Three.php"]);
        assert_eq!(reads(&map, "tests/One.php"), ["./", "docs/a.md"]);
        assert_eq!(
            reads(&map, "tests/Two.php"),
            ["../shared/cases.json", "app/", "docs/a.md", "none.md"]
        );
        assert_eq!(reads(&map, "tests/Three.php"), ["*"]);
        assert_eq!(map.boot, [".env"]);
        let passed: Vec<bool> = map.tests.iter().map(|test| test.passed).collect();
        assert_eq!(
            passed,
            [true, false, true],
            "One, Three (it failed) and Two"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_file_read_through_a_symbolic_link_is_the_one_git_knows() {
        let files = [("app/composer.json", "{}"), ("rules/one.md", "1")];
        let (dir, _) = recorded(&files, &[], &[]);
        std::os::unix::fs::symlink("../rules", dir.path().join("app/rules")).unwrap();
        let base = dir.path().canonicalize().unwrap();
        let folder = format!("{}/app/rules/", base.display());
        let file = format!("{folder}one.md");
        let found = tracked(
            &BTreeSet::from([folder.as_str(), file.as_str()]),
            &base.join("app"),
        );
        assert_eq!(found[folder.as_str()], ["rules/", "../rules/"]);
        assert_eq!(found[file.as_str()], ["rules/one.md", "../rules/one.md"]);
    }

    #[test]
    fn what_a_test_read_selects_it() {
        let controller =
            "<?php namespace App;\nclass A {\n    function run() {\n        return 1;\n    }\n}\n";
        let text = "<?php namespace App;\nclass B {\n    function run() {\n        return <<<MD\n# Title\nMD;\n    }\n}\n";
        let files = [
            (
                "app/composer.json",
                r#"{"autoload": {"psr-4": {"App\\": "app/"}}}"#,
            ),
            ("app/app/A.php", controller),
            ("app/app/B.php", text),
            ("app/tests/ArchTest.php", "<?php"),
            ("app/tests/ProcessTest.php", "<?php"),
            ("app/tests/RunTest.php", "<?php"),
            ("app/tests/SharedTest.php", "<?php"),
        ];
        let run = |id: u32, class: &str| {
            format!("{id}\tROOT/app/app/{class}.php\t3\t7\tApp\\{class}::run")
        };
        let lines = [
            json!({"test": "tests/ArchTest.php", "functions": [], "reads": ["ROOT/app/app/\t", "ROOT/app/app/A.php\t", "ROOT/app/tests/\t", "ROOT/app/tests/RunTest.php\t"], "boot": []}),
            json!({"test": "tests/ProcessTest.php", "functions": [], "reads": ["*\t"], "boot": []}),
            json!({"test": "tests/RunTest.php", "functions": [run(0, "A"), run(1, "B")], "reads": [], "boot": []}),
            json!({"test": "tests/SharedTest.php", "functions": [], "reads": ["ROOT/shared/cases.json\t"], "boot": []}),
        ];
        let (dir, mut map) = recorded(&files, &lines, &[]);
        let root = dir.path().canonicalize().unwrap().join("app");
        let tests = files[3..]
            .iter()
            .map(|(path, _)| path.replacen("app/", "", 1))
            .collect::<Vec<_>>();
        let graph = Graph::build(&root, &tests, None);
        let pick = |changes: &[tia::FileChange]| match select(
            &map,
            &graph,
            changes,
            tia::select::Granularity::Function,
        ) {
            Selection::Files(files) => files
                .iter()
                .map(|file| file.trim_start_matches("tests/").replace("Test.php", ""))
                .collect::<Vec<_>>()
                .join(" "),
            Selection::Full(reason) => format!("full: {reason}"),
        };
        let modified = tia::ChangeKind::Modified;
        let added = tia::ChangeKind::Added;
        // Nothing changed: not even the test that starts a process runs.
        assert_eq!(pick(&[]), "");
        // A comment does not run, but the test that read the file sees it.
        let comment = changed("app/A.php", modified, &["    // Line"]);
        assert_eq!(pick(std::slice::from_ref(&comment)), "Arch Process");
        // In a file with a text of several lines, it may be part of the text.
        let title = changed("app/B.php", modified, &["# Other title"]);
        assert_eq!(pick(&[title]), "Process Run");
        // What follows the comment is code.
        let code = changed("app/A.php", modified, &["    /** @var int $x */ $x = 2;"]);
        assert_eq!(pick(&[code]), "Arch Process Run");
        // Another test's file is also source that a test reads.
        let test = changed("tests/RunTest.php", modified, &["// Line"]);
        assert_eq!(pick(&[test]), "Arch Process Run");
        let shared = changed("../shared/cases.json", modified, &["1"]);
        assert_eq!(pick(&[shared]), "Process Shared");
        // A class that no test reaches still runs everything, though a test lists its folder.
        fs::write(
            root.join("app/New.php"),
            "<?php namespace App; class New_ {}",
        )
        .unwrap();
        assert_eq!(
            pick(&[changed("app/New.php", added, &["1"])]),
            "full: app/New.php is outside the graph"
        );
        assert_eq!(
            pick(&[changed("app/notes.md", added, &["1"])]),
            "Arch Process"
        );
        assert_eq!(
            pick(&[changed("scripts/a.php", modified, &["1"])]),
            "full: a PHP file was deleted (scripts/a.php)"
        );
        // Another commit has other lines in that file: the tests that read or ran it are recorded again.
        forget(&mut map, &[comment]);
        let left: Vec<&str> = map.tests.iter().map(|test| test.name.as_str()).collect();
        assert_eq!(left, ["tests/ProcessTest.php", "tests/SharedTest.php"]);
    }
}
