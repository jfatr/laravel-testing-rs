// The versioned form of a suite is one Rust file per Pest file, with the PHP of
// each step inside php!(...). This module groups those files into batches and
// writes what rustc and PHP need for each: tests.rs, bindings.php and report.json.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// Source bytes per binary: more binaries compile in parallel, fewer start faster.
const BATCH_BYTES: u64 = 320_000;

struct TestFile {
    path: String,
    source: Option<PathBuf>,
    row: Value,
}

pub fn read_manifest(dir: &Path) -> Result<BTreeMap<String, Value>> {
    let path = dir.join("manifest.json");
    let text = fs::read(&path).with_context(|| format!("Cannot read {}. Run suite translate", path.display()))?;
    serde_json::from_slice(&text).with_context(|| format!("Invalid {}", path.display()))
}

pub fn rust_path(dir: &Path, test: &str) -> Result<PathBuf> {
    let relative = test.strip_prefix("tests/").and_then(|p| p.strip_suffix(".php")).context("test path")?;
    ensure!(!relative.split('/').any(|part| part == ".."), "Unexpected test path {test}");
    Ok(dir.join(format!("{relative}.rs")))
}

pub fn generate(dir: &Path, target: &Path, only: Option<&str>) -> Result<Vec<PathBuf>> {
    // A folder's tests share binaries. Cases that need their own PHP process keep
    // a binary from sharing the pool's boot, so their files go apart.
    let mut groups: BTreeMap<(String, bool), Vec<TestFile>> = BTreeMap::new();
    for (path, row) in read_manifest(dir)? {
        if only.is_some_and(|only| path != only && !path.starts_with(&format!("{}/", only.trim_end_matches('/')))) {
            continue;
        }
        let cases = row["cases"].as_array().context("manifest cases")?;
        let isolated = cases.iter().any(|case| case[2].as_str() == Some("isolated"));
        let folders: Vec<&str> = path.split('/').skip(1).collect();
        let group = folders[..folders.len().saturating_sub(1).min(2)].join("-");
        let source = if cases.is_empty() { None } else { Some(rust_path(dir, &path)?) };
        groups.entry((group, isolated)).or_default().push(TestFile { path, source, row });
    }
    let shared = read_shared(dir)?;
    let mut batches = Vec::new();
    for ((group, isolated), files) in groups {
        // A partial run keeps its binaries apart from those of the whole suite.
        let group = if only.is_some() { format!("only-{group}") } else { group };
        let group = match (group.as_str(), isolated) {
            ("", false) => "root".to_string(),
            ("", true) => "root-isolated".to_string(),
            (name, false) => name.to_string(),
            (name, true) => format!("{name}-isolated"),
        };
        let mut batch: Vec<TestFile> = Vec::new();
        let mut size = 0;
        let mut number = 1;
        for file in files {
            let bytes = match &file.source {
                Some(source) => fs::metadata(source).with_context(|| format!("Missing {}", source.display()))?.len(),
                None => 0,
            };
            if !batch.is_empty() && size + bytes > BATCH_BYTES {
                batches.push(write_batch(&target.join(format!("{group}-{number}")), &batch, &shared)?);
                batch.clear();
                size = 0;
                number += 1;
            }
            size += bytes;
            batch.push(file);
        }
        batches.push(write_batch(&target.join(format!("{group}-{number}")), &batch, &shared)?);
    }
    ensure!(!batches.is_empty(), "No test matches {}", only.unwrap_or("the suite"));
    Ok(batches)
}

#[derive(Default)]
struct Php {
    uses: [Vec<String>; 2],
    arms: [BTreeMap<u64, String>; 2],
}

/// PHP functions that more than one test file calls, by mode and name.
type Shared = [BTreeMap<String, String>; 2];
const SHARED_FILES: [&str; 2] = ["helpers.php", "helpers-strict.php"];

// Move the functions that several files repeat into helpers.php. A shared name ends in the
// hash of its body, so equal names are equal functions. Returns the files it wrote.
pub fn share(dir: &Path, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
    const NOTE: &str = "\n// PHP functions of the test file that the steps above call.\n";
    let mut seen: [BTreeMap<String, usize>; 2] = Default::default();
    let mut sources = Vec::new();
    for file in files {
        let code = fs::read_to_string(file)?;
        let Some((head, tail)) = code.rsplit_once(NOTE) else { continue };
        let mut items: [Vec<String>; 2] = Default::default();
        let mut loaders: [Option<String>; 2] = Default::default();
        let mut rest = tail.trim_start();
        while !rest.is_empty() {
            let word = identifier(rest);
            let mode = match word {
                "php_items" => 0,
                "php_items_strict" => 1,
                _ => bail!("Unexpected code after the functions of {}", file.display()),
            };
            let (text, after) = literal(rest[word.len()..].strip_prefix("!(").context("php_items!")?)?;
            let functions = match text.trim_start().strip_prefix("//loaders\n") {
                None => text,
                Some(both) => {
                    let (first, second) = both.split_once("\n//functions\n").context("php_items! loaders")?;
                    loaders[mode] = Some(first.to_string());
                    second
                }
            };
            items[mode] = top_level(functions, "function ");
            for item in &items[mode] {
                *seen[mode].entry(item.clone()).or_default() += 1;
            }
            rest = after.trim_start().strip_prefix(");").context("php_items! end")?.trim_start();
        }
        sources.push((file, head.to_string(), items, loaders));
    }
    let shared: [BTreeMap<String, &String>; 2] = [0, 1].map(|mode| {
        seen[mode].iter().filter(|(_, count)| **count > 1).filter_map(|(item, _)| Some((shared_name(item)?.to_string(), item))).collect()
    });
    for (file, head, items, loaders) in sources {
        let mut tail = String::new();
        for mode in 0..2 {
            let own: Vec<&str> =
                items[mode].iter().filter(|i| !shared_name(i).is_some_and(|n| shared[mode].contains_key(n))).map(String::as_str).collect();
            if own.is_empty() && loaders[mode].is_none() {
                continue;
            }
            let loaders = loaders[mode].as_ref().map_or(String::new(), |l| format!("//loaders\n{l}\n//functions\n"));
            let text = format!("\n{loaders}{}\n", own.join("\n"));
            let mut marks = "#".to_string();
            while text.contains(&format!("\"{marks}")) {
                marks.push('#');
            }
            writeln!(tail, "php_items{}!(r{marks}\"{text}\"{marks});", if mode == 1 { "_strict" } else { "" })?;
        }
        fs::write(file, if tail.is_empty() { head } else { format!("{head}{NOTE}{tail}") })?;
    }
    let mut written = Vec::new();
    for mode in 0..2 {
        if shared[mode].is_empty() {
            continue;
        }
        let mut php = format!(
            "<?php\ndeclare(strict_types={mode});\n// Generated by `cargo laravel-test suite translate`: PHP functions that several tests call.\nnamespace PestRustUnit;\n"
        );
        for item in shared[mode].values() {
            write!(php, "\n{item}\n")?;
        }
        let path = dir.join(SHARED_FILES[mode]);
        fs::write(&path, php)?;
        written.push(path);
    }
    Ok(written)
}

fn shared_name(function: &str) -> Option<&str> {
    let name = identifier(function.strip_prefix("function ")?);
    let (_, hash) = name.rsplit_once('_')?;
    (hash.len() == 8 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(name)
}

pub fn shared_files(dir: &Path) -> [PathBuf; 2] {
    SHARED_FILES.map(|name| dir.join(name))
}

fn read_shared(dir: &Path) -> Result<Shared> {
    let mut shared = Shared::default();
    for (mode, path) in shared_files(dir).iter().enumerate() {
        if !path.is_file() {
            continue;
        }
        let text = fs::read_to_string(path)?;
        let (_, functions) = text.split_once("\nnamespace PestRustUnit;\n").with_context(|| format!("Invalid {}", path.display()))?;
        for item in top_level(functions, "function ") {
            let name = shared_name(&item).with_context(|| format!("Unexpected function in {}", path.display()))?;
            shared[mode].insert(name.to_string(), item);
        }
    }
    Ok(shared)
}

// The shared functions that this code names, and those that they name in turn.
fn add_shared(code: &str, shared: &Shared, functions: &mut [BTreeSet<String>; 2]) {
    let mut pending = vec![code];
    while let Some(text) = pending.pop() {
        for name in text.split(|c: char| !(c == '_' || c.is_ascii_alphanumeric())).filter(|word| word.len() > 9) {
            for mode in 0..2 {
                if let Some(item) = shared[mode].get(name) {
                    if functions[mode].insert(item.clone()) {
                        pending.push(item);
                    }
                }
            }
        }
    }
}

fn write_batch(dest: &Path, files: &[TestFile], shared: &Shared) -> Result<PathBuf> {
    fs::create_dir_all(dest)?;
    let mut rust = String::from(
        "#![forbid(unsafe_code)]\n#![allow(dead_code, unused_variables, unused_assignments, unused_macros, unused_parens)]\ninclude!(\"../runtime.rs\");\ninclude!(\"../testing.rs\");\n",
    );
    let (mut active, mut ignored) = (String::new(), String::new());
    let (mut cases, mut inactive, mut isolated, mut listed) = (vec![], vec![], vec![], vec![]);
    // Functions and class loaders are named after their content, so equal ones are one.
    let mut functions: [BTreeSet<String>; 2] = Default::default();
    let mut loaders: [BTreeSet<String>; 2] = Default::default();
    let mut scopes = Vec::new();
    for (index, file) in files.iter().enumerate() {
        listed.push(json!({"path": file.path, "sha256": file.row["sha256"]}));
        for (n, case) in file.row["cases"].as_array().into_iter().flatten().enumerate() {
            let (Some(function), Some(name)) = (case[0].as_str(), case[1].as_str()) else { bail!("Invalid case in {}", file.path) };
            let id = format!("case_f{index}_{n}");
            writeln!(active, "        (\"{id}\", || run(f{index}::{function}())),")?;
            if case[2].as_str() == Some("isolated") {
                isolated.push(id.clone());
            }
            cases.push(json!({"file": index, "name": name, "rust": id, "test": function}));
        }
        for (n, name) in file.row["inactive"].as_array().into_iter().flatten().enumerate() {
            let id = format!("case_f{index}_x{n}");
            writeln!(ignored, "        \"{id}\",")?;
            inactive.push(json!({"file": index, "name": name, "rust": id}));
        }
        let mut php = Php::default();
        if let Some(source) = &file.source {
            let code = fs::read_to_string(source)?;
            collect(&code, index as u64, &mut php, &mut functions, &mut loaders)
                .with_context(|| format!("Cannot read the PHP of {}", source.display()))?;
            add_shared(&code, shared, &mut functions);
            write!(rust, "#[rustfmt::skip]\nmod f{index} {{\nuse super::*;\nconst PHP_FILE: usize = {index};\n{code}\n}}\n")?;
        }
        scopes.push(php);
    }
    write!(
        rust,
        "include!(\"../batch.rs\");\n#[cfg(not(test))]\nfn main() -> Result<()> {{\n    run_batch(&[\n{active}    ], &[\n{ignored}    ])\n}}\n"
    )?;
    fs::write(dest.join("tests.rs"), rust)?;
    let strict = scopes.iter().any(|s| !s.arms[1].is_empty()) || !functions[1].is_empty() || !loaders[1].is_empty();
    fs::write(dest.join("bindings.php"), bindings(0, strict, &scopes, &functions[0], &loaders[0])?)?;
    if strict {
        fs::write(dest.join("strict.php"), bindings(1, strict, &scopes, &functions[1], &loaders[1])?)?;
    }
    let mut report = json!({"cases": cases, "inactive": inactive, "files": listed});
    if !isolated.is_empty() {
        report["isolated"] = json!(isolated);
    }
    fs::write(dest.join("report.json"), serde_json::to_vec(&report)?)?;
    Ok(dest.to_path_buf())
}

fn bindings(mode: usize, strict: bool, scopes: &[Php], functions: &BTreeSet<String>, loaders: &BTreeSet<String>) -> Result<String> {
    let mut out = format!("<?php\ndeclare(strict_types={mode});\n// Generated from the php!(...) steps of the Rust tests.\n");
    for loader in loaders {
        writeln!(out, "{loader}")?;
    }
    out.push_str("namespace PestRustUnit {\n");
    if mode == 0 {
        if strict {
            out.push_str("require __DIR__.'/strict.php';\n");
        }
        out.push_str("require __DIR__.'/adapter.php';\n");
        out.push_str("function invokeService(int $id,array $args): mixed {\n    return match ($id >> 48) {\n");
        for index in 0..scopes.len() {
            writeln!(out, "        {index} => phpFile{index}($id,$args),")?;
        }
        out.push_str("        default => throw new \\RuntimeException('Unknown service'),\n    };\n}\n");
    }
    for function in functions {
        writeln!(out, "{function}")?;
    }
    out.push_str("}\n");
    for (index, scope) in scopes.iter().enumerate() {
        if mode == 1 && scope.arms[1].is_empty() {
            continue;
        }
        out.push_str("namespace PestRustUnit {\n");
        for name in &scope.uses[0] {
            writeln!(out, "use {name};")?;
        }
        let name = if mode == 1 { "phpStrict" } else { "phpFile" };
        writeln!(out, "function {name}{index}(int $id,array $args): mixed {{\n    return match ($id) {{")?;
        for (id, php) in &scope.arms[mode] {
            writeln!(out, "        {id} => {php},")?;
        }
        let default = if mode == 0 && !scope.arms[1].is_empty() {
            format!("phpStrict{index}($id,$args)")
        } else {
            "throw new \\RuntimeException('Unknown service')".into()
        };
        writeln!(out, "        default => {default},\n    }};\n}}\n}}")?;
    }
    Ok(out)
}

// The same hash as php_id in runtime.rs.
fn php_id(scope: u64, strict: bool, code: &str) -> u64 {
    let mut hash: u64 = if strict { 0x9ae1_6a3b_2f90_404f } else { 0xcbf2_9ce4_8422_2325 };
    for byte in code.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    (scope << 48) | (hash & 0xffff_ffff_ffff)
}

fn collect(
    code: &str,
    scope: u64,
    php: &mut Php,
    functions: &mut [BTreeSet<String>; 2],
    loaders: &mut [BTreeSet<String>; 2],
) -> Result<()> {
    let mut at = 0;
    while at < code.len() {
        if let Some(end) = skip(code, at)? {
            at = end;
            continue;
        }
        let word = identifier(&code[at..]);
        if word.is_empty() {
            at += code[at..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let after = at + word.len();
        let strict = usize::from(word.ends_with("_strict"));
        let kind = word.strip_suffix("_strict").unwrap_or(word);
        if !matches!(kind, "php" | "scalar" | "php_use" | "php_items") || !code[after..].starts_with('!') {
            at = after;
            continue;
        }
        let open = after + 1 + (code[after + 1..].len() - code[after + 1..].trim_start().len());
        let body = &code[open + 1..];
        match kind {
            "php_use" => {
                let end = body.find('}').context("php_use!")?;
                for name in body[..end].split(';').map(str::trim).filter(|n| !n.is_empty()) {
                    php.uses[0].push(name.split_whitespace().collect::<String>().replace("::", "\\"));
                }
            }
            "php_items" => {
                let (text, _) = literal(body)?;
                let functions_text = match text.trim_start().strip_prefix("//loaders\n") {
                    None => text,
                    Some(rest) => {
                        let (first, second) = rest.split_once("\n//functions\n").context("php_items! loaders")?;
                        loaders[strict].extend(top_level(first, "namespace "));
                        second
                    }
                };
                functions[strict].extend(top_level(functions_text, "function "));
            }
            _ => {
                let parts = arguments(body)?;
                let first = if kind == "scalar" { 2 } else { 1 };
                let (text, rest) = literal(parts.get(first).context("php! code")?)?;
                let raw = rest.trim_start().starts_with(';');
                let mut key = text.to_string();
                let mut names = Vec::new();
                if !raw {
                    for part in &parts[first + 1..] {
                        let name = identifier(part.trim_start());
                        ensure!(!name.is_empty(), "Expected an argument name in {part}");
                        key.push('\0');
                        key.push_str(name);
                        names.push(name);
                    }
                }
                let id = php_id(scope, strict == 1, &key);
                let snippet = resolve(text, &names);
                if let Some(old) = php.arms[strict].insert(id, snippet.clone()) {
                    ensure!(old == snippet, "Two steps share the id {id}");
                }
            }
        }
        // Arguments can hold further steps, so continue inside the macro.
        at = open + 1;
    }
    Ok(())
}

/// `$name` is the argument of that name, and `$this` is the test case.
fn resolve(text: &str, names: &[&str]) -> String {
    let own = text.starts_with("/* own $this */");
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let word = identifier(&rest[at + 1..]);
        match names.iter().position(|name| *name == word) {
            Some(i) => write!(out, "$args[{i}]").unwrap(),
            None if word == "this" && !own => out.push_str("context()"),
            None => {
                out.push('$');
                out.push_str(word);
            }
        }
        rest = &rest[at + 1 + word.len()..];
    }
    out + rest
}

fn top_level(text: &str, keyword: &str) -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    for line in text.trim().split_inclusive('\n') {
        if line.starts_with(keyword) || items.is_empty() {
            items.push(String::new());
        }
        items.last_mut().unwrap().push_str(line);
    }
    items.into_iter().map(|item| item.trim().to_string()).filter(|item| !item.is_empty()).collect()
}

fn identifier(code: &str) -> &str {
    let end = code
        .char_indices()
        .find(|(i, c)| !(*c == '_' || if *i == 0 { c.is_ascii_alphabetic() } else { c.is_ascii_alphanumeric() }))
        .map_or(code.len(), |(i, _)| i);
    &code[..end]
}

/// The end of the string, character or comment that starts here.
fn skip(code: &str, at: usize) -> Result<Option<usize>> {
    let rest = &code[at..];
    let bytes = rest.as_bytes();
    if rest.starts_with("//") {
        return Ok(Some(at + rest.find('\n').unwrap_or(rest.len())));
    }
    if rest.starts_with("/*") {
        return Ok(Some(at + rest.find("*/").context("Unclosed comment")? + 2));
    }
    let previous = code[..at].bytes().last();
    if bytes[0] == b'r' && !previous.is_some_and(|b| b == b'_' || b.is_ascii_alphanumeric()) {
        let hashes = bytes[1..].iter().take_while(|b| **b == b'#').count();
        if bytes.get(1 + hashes) == Some(&b'"') {
            let close = format!("\"{}", "#".repeat(hashes));
            let start = 2 + hashes;
            return Ok(Some(at + start + rest[start..].find(&close).context("Unclosed raw string")? + close.len()));
        }
    }
    if bytes[0] == b'"' {
        let mut i = 1;
        while i < bytes.len() && bytes[i] != b'"' {
            i += if bytes[i] == b'\\' { 2 } else { 1 };
        }
        ensure!(i < bytes.len(), "Unclosed string");
        return Ok(Some(at + i + 1));
    }
    if bytes[0] == b'\'' {
        // A character literal; a lifetime has no closing quote right after one character.
        if bytes.get(1) == Some(&b'\\') {
            return Ok(Some(at + 3 + rest[3..].find('\'').context("Unclosed character")? + 1));
        }
        let length = rest[1..].chars().next().map_or(0, char::len_utf8);
        if bytes.get(1 + length) == Some(&b'\'') {
            return Ok(Some(at + length + 2));
        }
    }
    Ok(None)
}

/// The text of the PHP literal that starts here, and what follows it.
fn literal(code: &str) -> Result<(&str, &str)> {
    let code = code.trim_start();
    let end = skip(code, 0)?.context("Expected a string literal")?;
    let token = &code[..end];
    let text = if let Some(raw) = token.strip_prefix('r') {
        let hashes = raw.bytes().take_while(|b| *b == b'#').count();
        &raw[hashes + 1..raw.len() - hashes - 1]
    } else {
        let plain = token.strip_prefix('"').and_then(|t| t.strip_suffix('"')).context("Expected a string literal")?;
        ensure!(!plain.contains('\\'), "Write PHP with backslashes as a raw string: r#\"...\"#");
        plain
    };
    Ok((text, &code[end..]))
}

/// The arguments of the macro whose body starts here.
fn arguments(code: &str) -> Result<Vec<&str>> {
    let (mut parts, mut from, mut depth, mut at) = (Vec::new(), 0, 0usize, 0);
    while at < code.len() {
        if let Some(end) = skip(code, at)? {
            at = end;
            continue;
        }
        let c = code[at..].chars().next().unwrap();
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => {
                if !code[from..at].trim().is_empty() {
                    parts.push(&code[from..at]);
                }
                return Ok(parts);
            }
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&code[from..at]);
                from = at + 1;
            }
            _ => {}
        }
        at += c.len_utf8();
    }
    bail!("Unclosed macro")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_nested_steps_with_named_arguments() {
        let code = r##"
            // php!(app, "comment")
            let x = php!(app, "$user->update($data, $this->id, $user2)", user, data = array!["a" => php!(app, "now()")?])?;
            scalar_strict!(app, "count", r#"\count("$x")"#, x)?;
            php!(app, "implode('', $args)"; args)?;
        "##;
        let mut php = Php::default();
        collect(code, 3, &mut php, &mut Default::default(), &mut Default::default()).unwrap();
        let found: BTreeSet<&str> = php.arms[0].values().map(String::as_str).collect();
        assert_eq!(found, BTreeSet::from(["$args[0]->update($args[1], context()->id, $user2)", "now()", "implode('', $args)"]));
        assert_eq!(php.arms[1].values().collect::<Vec<_>>(), [r#"\count("$args[0]")"#]);
        assert!(php.arms[0].contains_key(&php_id(3, false, "$user->update($data, $this->id, $user2)\0user\0data")));
    }
}
