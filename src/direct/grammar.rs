//! Reads `migration/browser-selectors.grammar`, whose first lines say how it is written, for the selectors that
//! a test builds as it runs. `migration/browser-grammar.php` reads the same file for those that the translator
//! knows, so neither admits what the other doesn't.
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use laravel_browser::Regex;

static SELECTORS: LazyLock<Grammar> =
    LazyLock::new(|| Grammar::new(include_str!("../../migration/browser-selectors.grammar")));

/// Whether both engines are known to read a selector alike, or from where on they aren't.
pub fn reads(selector: &str) -> Result<(), &str> {
    let reader = Reader::new(&SELECTORS, selector);
    if reader.is(SELECTORS.names["selector"]) {
        return Ok(());
    }
    Err(&selector[reader.furthest.get()..])
}

enum Part {
    Rule(usize),
    Text(String),
    Expression(Regex),
    Either(Vec<Self>),
    All(Vec<Self>),
    Not(Box<Self>),
    Maybe(Box<Self>),
    /// As many as there are, and at least so many: none or one.
    Many(Box<Self>, bool),
    /// A JSON string whose text is all of this rule.
    Json(usize),
}

struct Grammar {
    rules: Vec<Part>,
    names: HashMap<String, usize>,
}

impl Grammar {
    fn new(source: &str) -> Self {
        // A line that begins with a space goes on with the one before.
        let mut lines: Vec<String> = Vec::new();
        for line in source.lines() {
            match lines.last_mut() {
                Some(last) if line.starts_with(' ') => {
                    last.push('\n');
                    last.push_str(line);
                }
                _ => lines.push(line.into()),
            }
        }
        let rules: Vec<(&str, &str)> = lines
            .iter()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| line.split_once('=').expect("a rule has a name"))
            .collect();
        let names: HashMap<String, usize> = rules
            .iter()
            .enumerate()
            .map(|(at, (name, _))| (name.trim().to_owned(), at))
            .collect();
        let token = Regex::new(r"'[^']*'|/(?:[^/\\]|\\.)+/|[a-z][a-z-]*|\S").expect("it is ours");
        let rules = rules
            .iter()
            .map(|(name, body)| {
                let tokens: Vec<&str> = token.find_iter(body).map(|found| found.as_str()).collect();
                let mut rule = Rule {
                    tokens: &tokens,
                    names: &names,
                };
                let part = rule.either();
                assert!(rule.tokens.is_empty(), "the rule {name} has something else");
                part
            })
            .collect();
        Self { rules, names }
    }
}

struct Rule<'a> {
    tokens: &'a [&'a str],
    names: &'a HashMap<String, usize>,
}

impl Rule<'_> {
    fn next(&mut self) -> &str {
        let (first, rest) = self.tokens.split_first().expect("the rule goes on");
        self.tokens = rest;
        first
    }

    fn eat(&mut self, token: &str) -> bool {
        let is_there = self.tokens.first() == Some(&token);
        if is_there {
            self.next();
        }
        is_there
    }

    fn either(&mut self) -> Part {
        let mut ways = vec![self.sequence()];
        while self.eat("|") {
            ways.push(self.sequence());
        }
        if ways.len() > 1 {
            return Part::Either(ways);
        }
        ways.remove(0)
    }

    fn sequence(&mut self) -> Part {
        let mut parts = Vec::new();
        while !self.tokens.is_empty() && !["|", ")"].contains(&self.tokens[0]) {
            let mut part = self.part();
            loop {
                part = match () {
                    () if self.eat("*") => Part::Many(Box::new(part), false),
                    () if self.eat("+") => Part::Many(Box::new(part), true),
                    () if self.eat("?") => Part::Maybe(Box::new(part)),
                    () => break,
                };
            }
            parts.push(part);
        }
        Part::All(parts)
    }

    fn part(&mut self) -> Part {
        if self.eat("!") {
            return Part::Not(Box::new(self.part()));
        }
        if self.eat("(") {
            let inside = self.either();
            assert!(self.eat(")"), "a bracket that nothing closes");
            return inside;
        }
        let is_json = self.eat("<");
        let names = self.names;
        let token = self.next();
        let inside = &token[1..token.len().max(2) - 1];
        if token.starts_with('\'') {
            return Part::Text(inside.into());
        }
        if token.starts_with('/') {
            // `\/` is a slash, which Rust writes as it is.
            let source = format!("^(?:{})", inside.replace("\\/", "/"));
            return Part::Expression(Regex::new(&source).expect("both read it"));
        }
        let rule = *names
            .get(token)
            .unwrap_or_else(|| panic!("no rule {token}"));
        if is_json {
            assert!(self.eat(">"), "a bracket that nothing closes");
            return Part::Json(rule);
        }
        Part::Rule(rule)
    }
}

/// Reads one text.
struct Reader<'a> {
    grammar: &'a Grammar,
    text: &'a str,
    /// Where each rule can end from each place.
    known: RefCell<HashMap<(usize, usize), BTreeSet<usize>>>,
    /// The end of the last part that was as it should.
    furthest: Cell<usize>,
}

impl<'a> Reader<'a> {
    fn new(grammar: &'a Grammar, text: &'a str) -> Self {
        Self {
            grammar,
            text,
            known: RefCell::default(),
            furthest: Cell::new(0),
        }
    }

    fn is(&self, rule: usize) -> bool {
        self.rule(rule, 0).contains(&self.text.len())
    }

    fn rule(&self, rule: usize, at: usize) -> BTreeSet<usize> {
        if let Some(ends) = self.known.borrow().get(&(rule, at)) {
            return ends.clone();
        }
        let ends = self.ends(&self.grammar.rules[rule], at);
        self.known.borrow_mut().insert((rule, at), ends.clone());
        ends
    }

    fn took(&self, end: usize) -> BTreeSet<usize> {
        self.furthest.set(self.furthest.get().max(end));
        BTreeSet::from([end])
    }

    /// Where a part can end if it begins at `at`.
    fn ends(&self, part: &Part, at: usize) -> BTreeSet<usize> {
        let rest = &self.text[at..];
        match part {
            Part::Rule(rule) => self.rule(*rule, at),
            Part::Text(text) if rest.starts_with(text.as_str()) => self.took(at + text.len()),
            Part::Text(_) => BTreeSet::new(),
            Part::Expression(expression) => match expression.find(rest) {
                Some(found) => self.took(at + found.end()),
                None => BTreeSet::new(),
            },
            Part::Either(ways) => ways.iter().flat_map(|way| self.ends(way, at)).collect(),
            Part::All(parts) => parts
                .iter()
                .fold(BTreeSet::from([at]), |ends, next| self.after(&ends, next)),
            Part::Not(part) => {
                // What only looks ahead doesn't take the text any further.
                let furthest = self.furthest.get();
                let is_there = !self.ends(part, at).is_empty();
                self.furthest.set(furthest);
                if is_there {
                    BTreeSet::new()
                } else {
                    BTreeSet::from([at])
                }
            }
            Part::Maybe(part) => {
                let mut ends = self.ends(part, at);
                ends.insert(at);
                ends
            }
            Part::Many(part, needs_one) => {
                let mut ends = if *needs_one {
                    self.ends(part, at)
                } else {
                    BTreeSet::from([at])
                };
                let mut last = ends.clone();
                while !last.is_empty() {
                    last = &self.after(&last, part) - &ends;
                    ends.extend(&last);
                }
                ends
            }
            Part::Json(rule) => {
                static STRING: LazyLock<Regex> =
                    LazyLock::new(|| Regex::new(r#"^"(?:[^"\\]|\\[\s\S])*""#).expect("it is ours"));
                let written = STRING.find(rest).map_or("", |found| found.as_str());
                match serde_json::from_str::<String>(written) {
                    Ok(inside) if Reader::new(self.grammar, &inside).is(*rule) => {
                        self.took(at + written.len())
                    }
                    _ => BTreeSet::new(),
                }
            }
        }
    }

    fn after(&self, places: &BTreeSet<usize>, part: &Part) -> BTreeSet<usize> {
        places.iter().flat_map(|at| self.ends(part, *at)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::reads;

    #[test]
    fn says_where_a_selector_stops_being_one() {
        for selector in [
            "#a",
            "li:nth-child(2 of .a, li > b):visible",
            "text=it's here >> nth=-1",
            "internal:role=button[name=\"Save\"i]",
            "main >> internal:has=\"b >> nth=1\"",
            "//li[b=\"a >> b\"] >> ..",
        ] {
            assert_eq!(reads(selector), Ok(()), "{selector}");
        }
        for (selector, rest) in [
            ("p:near(b)", "near(b)"),
            ("role=button[checked]", "button[checked]"),
            ("a >> frame=b", "=b"),
            ("p >>", ""),
            ("", ""),
        ] {
            assert_eq!(reads(selector), Err(rest), "{selector}");
        }
    }

    /// The translator and a test that runs read the same file, each on its own.
    #[test]
    fn php_says_the_same_of_random_selectors() {
        let seed = std::process::id().to_string();
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migration/fixtures/selectors.php"
        );
        let said = std::process::Command::new("php")
            .args([script, "20000", &seed])
            .output()
            .expect("install the PHP CLI");
        assert!(said.status.success(), "{said:?}");
        let mut read = 0;
        for line in String::from_utf8(said.stdout).unwrap().lines() {
            let (is_read, selector) = line.split_at(1);
            let selector: String = serde_json::from_str(selector).unwrap();
            let is_read = is_read == "1";
            assert_eq!(
                reads(&selector).is_ok(),
                is_read,
                "{selector:?}, seed {seed}"
            );
            read += usize::from(is_read);
        }
        assert!((4000..16000).contains(&read), "{read} of 20000 were read");
    }
}
