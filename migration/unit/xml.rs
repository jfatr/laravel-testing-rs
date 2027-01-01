// DOMDocument, DOMXPath and SimpleXMLElement, with which a test reads the XML that the application wrote. A document is read once, and its
// elements are plain objects. What is asked of them besides this needs PHP. Compiled inside backend.rs.

use super::answers::{list_of, property_of as of};

const DOCUMENT: &str = "DOMDocument";
const ELEMENT: &str = "DOMElement";
const ATTRIBUTE: &str = "DOMAttr";
const LIST: &str = "DOMNodeList";
const MAP: &str = "DOMNamedNodeMap";
const XPATH: &str = "DOMXPath";
const SIMPLE: &str = "SimpleXMLElement";
const NO_BLANKS: i64 = 256;
const XML_PREFIX: (&str, &str) = ("xml", "http://www.w3.org/XML/1998/namespace");

type Scope = Vec<(String, String)>;

fn wrong() -> Box<dyn std::error::Error> {
    "needs PHP (XML that isn't plain, or isn't well formed)".into()
}

fn said(node: &Value, name: &str) -> Result<String> {
    match of(node, name) {
        Null => Ok(String::new()),
        value => string(&value),
    }
}

fn is(node: &Value, class: &str) -> bool {
    plain_object(node).is_some_and(|(own, _)| own == class)
}

fn nodes(found: Vec<Value>) -> Value {
    object(LIST, vec![("length".into(), Int(found.len() as i64)), ("getIterator()".into(), list_of(found))])
}

pub(super) fn construct(class: &str, args: &[Value]) -> Option<Value> {
    match (class.trim_start_matches('\\'), args) {
        (DOCUMENT, [] | [Text(_)] | [Text(_), Text(_)]) => {
            Some(object(DOCUMENT, vec![("preserveWhiteSpace".into(), Bool(true)), ("documentElement".into(), Null)]))
        }
        (XPATH, [document]) if is(document, DOCUMENT) => {
            Some(object(XPATH, vec![("document".into(), document.clone()), ("__namespaces".into(), list![])]))
        }
        // One that isn't well formed throws, and PHP says what.
        (SIMPLE, [source @ Text(_)]) => read(source, true).ok().map(|root| simple(vec![root], false)),
        _ => None,
    }
}

pub(super) fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (name, args) {
        ("simplexml_load_string", [source @ Text(_)]) => simple(vec![read(source, true)?], false),
        ("count" | "iterator_count", [value]) if is(value, SIMPLE) => Int(walked(value)?.len() as i64),
        ("iterator_to_array", [value, rest @ ..]) if is(value, SIMPLE) => {
            let items = walked(value)?;
            if rest.first().is_some_and(|keeps| !keeps.truthy()) {
                return Ok(Some(list_of(items.into_iter().map(|(_, item)| item))));
            }
            // The elements of one name have one key, and the last one stays.
            let mut kept: Vec<(Value, Value)> = Vec::new();
            for (name, item) in items {
                match kept.iter_mut().find(|(known, _)| *known == name) {
                    Some((_, held)) => *held = item,
                    None => kept.push((name, item)),
                }
            }
            Array(kept)
        }
        _ => return Ok(None),
    }))
}

pub(super) fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, _)) = plain_object(target) else { return Ok(None) };
    let value = match (class.as_str(), name, args) {
        (DOCUMENT, "loadXML", [source @ Text(_), options @ ..]) if options.len() <= 1 => {
            let options = options.first().map_or(Ok(0), int_of)?;
            if options & !NO_BLANKS != 0 {
                return Err(format!("needs PHP (DOMDocument->loadXML() with the options {options})").into());
            }
            let keeps_blanks = options & NO_BLANKS == 0 && of(target, "preserveWhiteSpace").truthy();
            set_property(target, "documentElement", read(source, keeps_blanks)?);
            Bool(true)
        }
        (DOCUMENT | ELEMENT, "getElementsByTagName", [wanted]) => {
            let wanted = string(wanted)?;
            nodes(below(target, class == DOCUMENT)?.into_iter().filter(|node| wanted == "*" || said(node, "localName").is_ok_and(|name| name == wanted)).collect())
        }
        (DOCUMENT | ELEMENT, "getElementsByTagNameNS", [space, wanted]) => {
            let (space, wanted) = (string(space)?, string(wanted)?);
            let fits = |node: &Value| -> Result<bool> {
                Ok((space == "*" || said(node, "namespaceURI")? == space) && (wanted == "*" || said(node, "localName")? == wanted))
            };
            let mut found = Vec::new();
            for node in below(target, class == DOCUMENT)? {
                if fits(&node)? {
                    found.push(node);
                }
            }
            nodes(found)
        }
        (ELEMENT, "getAttribute" | "hasAttribute", [wanted]) => {
            let wanted = string(wanted)?;
            if wanted.starts_with("xmlns") {
                return Err("needs PHP (the declaration of a namespace as an attribute)".into());
            }
            given(target, name, |attribute| Ok(said(attribute, "nodeName")? == wanted))?
        }
        (ELEMENT, "getAttributeNS" | "hasAttributeNS", [space, wanted]) => {
            let (space, wanted) = (if *space == Null { String::new() } else { string(space)? }, string(wanted)?);
            given(target, name, |attribute| Ok(said(attribute, "namespaceURI")? == space && said(attribute, "localName")? == wanted))?
        }
        (LIST | MAP, "item", [at]) => {
            let at = int_of(at)?;
            array_items(of(target, "getIterator()")).into_iter().nth(usize::try_from(at).unwrap_or(usize::MAX)).map_or(Null, |(_, node)| node)
        }
        (LIST | MAP, "count", []) => of(target, "length"),
        (XPATH, "registerNamespace", [prefix, space]) => {
            let mut known = of(target, "__namespaces");
            known.push_item(list![prefix.clone(), space.clone()])?;
            set_property(target, "__namespaces", known);
            Bool(true)
        }
        (XPATH, "query" | "evaluate", [expression, rest @ ..]) if rest.len() <= 1 => {
            let root = of(&of(target, "document"), "documentElement");
            if root == Null {
                return Err("needs PHP (DOMXPath over a document that wasn't read)".into());
            }
            let context = rest.first().filter(|context| **context != Null).cloned();
            // The prefixes of the document come before those that the test registers. Those of another element aren't kept.
            let mut scope = pairs(&of(&root, "__scope"))?;
            if context.is_some() && scope.iter().any(|(prefix, _)| !prefix.is_empty()) && context.as_ref() != Some(&root) {
                scope.clear();
            }
            scope.extend(pairs(&of(target, "__namespaces"))?.into_iter().rev());
            let source = string(expression)?;
            let here = context.unwrap_or_else(|| root.clone());
            let paths = Paths { root, scope };
            let read = Reader { rest: &source, whole: &source }.whole()?;
            match paths.value(&read, &here, (1, 1))? {
                Found::Nodes(found) => nodes(found),
                _ if name == "query" => return Err("needs PHP (DOMXPath->query() of something that is no node)".into()),
                Found::Text(found) => text(&found),
                Found::Number(found) => Float(found),
                Found::Bool(found) => Bool(found),
            }
        }
        (SIMPLE, "count", []) => Int(walked(target)?.len() as i64),
        (SIMPLE, "getName", []) => of(&first(target)?, "localName"),
        (SIMPLE, "__toString", []) => simple_text(target).ok_or_else(wrong)?,
        (SIMPLE, "registerXPathNamespace", [prefix, space]) => {
            let mut known = of(target, "__namespaces");
            known.push_item(list![prefix.clone(), space.clone()])?;
            set_property(target, "__namespaces", known);
            Bool(true)
        }
        (SIMPLE, "xpath", [expression]) => {
            let here = first(target)?;
            if !is(&here, ELEMENT) {
                return Err("needs PHP (SimpleXMLElement->xpath() of an attribute)".into());
            }
            // The prefixes of the element come before those that the test registers.
            let mut scope = pairs(&of(&here, "__scope"))?;
            scope.extend(pairs(&of(target, "__namespaces"))?.into_iter().rev());
            let source = string(expression)?;
            let read = Reader { rest: &source, whole: &source }.whole()?;
            let paths = Paths { root: of(target, "__root"), scope };
            match paths.value(&read, &here, (1, 1))? {
                Found::Nodes(found) => list_of(found.into_iter().map(|node| simple_within(target, vec![node], false))),
                _ => return Err("needs PHP (SimpleXMLElement->xpath() of something that is no node)".into()),
            }
        }
        (DOCUMENT | ELEMENT | ATTRIBUTE | LIST | MAP | XPATH | SIMPLE, ..) => {
            return Err(format!("needs PHP ({class}->{name}())").into());
        }
        _ => return Ok(None),
    };
    Ok(Some(value))
}

// --- SimpleXMLElement ---------------------------------------------------------------

/// An element as SimpleXML has it, or all those of one name inside another: these are walked and counted by themselves,
/// and read as the first one.
fn simple(found: Vec<Value>, many: bool) -> Value {
    let root = found.first().cloned().unwrap_or(Null);
    simple_of(root, found, many)
}

fn simple_within(whole: &Value, found: Vec<Value>, many: bool) -> Value {
    simple_of(of(whole, "__root"), found, many)
}

fn simple_of(root: Value, found: Vec<Value>, many: bool) -> Value {
    object(SIMPLE, vec![("__nodes".into(), list_of(found)), ("__many".into(), Bool(many)), ("__namespaces".into(), list![]), ("__root".into(), root)])
}

pub fn is_simple(value: &Value) -> bool {
    is(value, SIMPLE)
}

fn first(target: &Value) -> Result<Value> {
    array_items(of(target, "__nodes")).into_iter().next().map(|(_, node)| node).ok_or_else(wrong)
}

/// Without `children('...')`, only what has no prefix is seen.
fn is_plain(node: &Value) -> bool {
    of(node, "prefix") == text("")
}

/// `$xml->Name`.
pub(super) fn simple_property(target: &Value, name: &str) -> Result<Value> {
    let wanted = text(name);
    let found: Vec<Value> = children(&first(target)?).into_iter().filter(|child| is_plain(child) && of(child, "localName") == wanted).collect();
    if found.is_empty() {
        return Err(format!("->{name} of {SIMPLE} is not set").into());
    }
    Ok(simple_within(target, found, true))
}

/// `$xml->Name[1]`, and `$xml['attribute']`.
pub(super) fn simple_element(target: &Value, key: &Value) -> Result<Value> {
    let node = match key {
        Int(at) if *at >= 0 => array_items(of(target, "__nodes")).into_iter().nth(usize::try_from(*at)?).map(|(_, node)| node),
        Text(name) if !name.first().is_some_and(u8::is_ascii_digit) => {
            let listed = array_items(of(&of(&first(target)?, "attributes"), "getIterator()"));
            listed.into_iter().map(|(_, attribute)| attribute).find(|attribute| is_plain(attribute) && of(attribute, "localName") == *key)
        }
        _ => return Err(format!("needs PHP ({SIMPLE}[{}])", shown(key)).into()),
    };
    Ok(node.map_or(Null, |node| simple_within(target, vec![node], false)))
}

/// What PHP walks, and counts: the elements of a name, or those inside one.
pub fn walked(target: &Value) -> Result<Vec<(Value, Value)>> {
    let found = if of(target, "__many").truthy() {
        array_items(of(target, "__nodes")).into_iter().map(|(_, node)| node).collect()
    } else {
        let here = first(target)?;
        if !is(&here, ELEMENT) {
            return Err("needs PHP (an attribute of SimpleXML, walked or counted)".into());
        }
        children(&here).into_iter().filter(is_plain).collect::<Vec<_>>()
    };
    Ok(found.into_iter().map(|node| (of(&node, "localName"), simple_within(target, vec![node], false))).collect())
}

/// Its own text, without that of the elements inside it.
pub(super) fn simple_text(target: &Value) -> Option<Value> {
    let node = is(target, SIMPLE).then(|| first(target).ok()).flatten()?;
    Some(of(&node, if is(&node, ELEMENT) { "__text" } else { "value" }))
}

fn pairs(listed: &Value) -> Result<Scope> {
    let both = |pair: Value| Ok((string(&pair.get(&Int(0))?)?, string(&pair.get(&Int(1))?)?));
    array_items(listed.clone()).into_iter().map(|(_, pair)| both(pair)).collect()
}

fn given(element: &Value, name: &str, fits: impl Fn(&Value) -> Result<bool>) -> Result<Value> {
    let mut found = None;
    for (_, attribute) in array_items(of(&of(element, "attributes"), "getIterator()")) {
        if found.is_none() && fits(&attribute)? {
            found = Some(attribute);
        }
    }
    Ok(if name.starts_with("has") { Bool(found.is_some()) } else { found.map_or_else(|| text(""), |attribute| of(&attribute, "value")) })
}

fn children(element: &Value) -> Vec<Value> {
    array_items(of(element, "__children")).into_iter().map(|(_, child)| child).collect()
}

/// The elements inside an element or a document, in the order of the document.
fn below(node: &Value, is_document: bool) -> Result<Vec<Value>> {
    fn walk(element: &Value, found: &mut Vec<Value>) {
        for child in children(element) {
            found.push(child.clone());
            walk(&child, found);
        }
    }
    let mut found = Vec::new();
    if is_document {
        let root = of(node, "documentElement");
        if root == Null {
            return Ok(found);
        }
        found.push(root.clone());
        walk(&root, &mut found);
    } else {
        walk(node, &mut found);
    }
    Ok(found)
}

// --- Reading ------------------------------------------------------------------------

/// The declaration, with its encoding.
static DECLARATION: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    let pattern = r#"(?x)^<\?xml [\ \t\r\n]+ version B=B (?: "1\.[0-9]*" | '1\.[0-9]*' )
        (?: [\ \t\r\n]+ encoding B=B (?: "([A-Za-z][A-Za-z0-9._-]*)" | '([A-Za-z][A-Za-z0-9._-]*)' ) )?
        (?: [\ \t\r\n]+ standalone B=B (?: "(?:yes|no)" | '(?:yes|no)' ) )? B \?>"#;
    regex::Regex::new(&pattern.replace('B', r"[\ \t\r\n]*")).expect("the pattern of a declaration")
});

/// The characters that XML may have.
fn is_of_xml(letter: char) -> bool {
    matches!(letter, '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..)
}

/// The root element of a document.
fn read(source: &Value, keeps_blanks: bool) -> Result<Value> {
    let Text(bytes) = source else { return Err(wrong()) };
    let source = std::str::from_utf8(bytes).map_err(|_| "needs PHP (XML that isn't UTF-8)")?.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    if !source.chars().all(is_of_xml) {
        return Err(wrong());
    }
    let is_declared = source.strip_prefix("<?xml").is_some_and(|rest| rest.starts_with([' ', '\t', '\n', '\r']) || rest.starts_with("?>"));
    let rest = if is_declared {
        let declared = DECLARATION.captures(&source).ok_or_else(wrong)?;
        let said = declared.get(1).or_else(|| declared.get(2)).map(|said| said.as_str());
        if !source.is_ascii() && said.is_some_and(|said| !said.eq_ignore_ascii_case("utf-8")) {
            return Err("needs PHP (XML that says another encoding)".into());
        }
        &source[declared[0].len()..]
    } else {
        source.as_str()
    };
    let mut parser = Parser { rest, order: 0, keeps_blanks, says_space: false };
    parser.between()?;
    let root = parser.element(&vec![(XML_PREFIX.0.to_owned(), XML_PREFIX.1.to_owned())])?;
    parser.between()?;
    if parser.rest.is_empty() { Ok(root) } else { Err(wrong()) }
}

struct Parser<'a> {
    rest: &'a str,
    /// The place of the next node in the document.
    order: i64,
    keeps_blanks: bool,
    /// Whether an `xml:space` was read.
    says_space: bool,
}

fn is_of_a_name(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '-' | '.' | ':' | '\u{b7}')
}

fn entities(text: &str) -> Result<String> {
    let mut parts = text.split('&');
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (name, rest) = part.split_once(';').ok_or_else(wrong)?;
        out.push(match name {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            name => {
                let number = name.strip_prefix('#').ok_or_else(wrong)?;
                let code = number.strip_prefix('x').map_or_else(|| number.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok());
                code.and_then(char::from_u32).filter(|letter| is_of_xml(*letter)).ok_or_else(wrong)?
            }
        });
        out.push_str(rest);
    }
    Ok(out)
}

impl<'a> Parser<'a> {
    fn eat(&mut self, wanted: &str) -> bool {
        let after = self.rest.strip_prefix(wanted);
        self.rest = after.unwrap_or(self.rest);
        after.is_some()
    }

    fn until(&mut self, end: &str) -> Result<&'a str> {
        let (inside, after) = self.rest.split_once(end).ok_or_else(wrong)?;
        self.rest = after;
        Ok(inside)
    }

    fn blanks(&mut self) -> bool {
        let after = self.rest.trim_start_matches([' ', '\t', '\n', '\r']);
        let had = after.len() < self.rest.len();
        self.rest = after;
        had
    }

    fn name(&mut self) -> Result<&'a str> {
        let end = self.rest.find(|letter| !is_of_a_name(letter)).unwrap_or(self.rest.len());
        let (name, after) = self.rest.split_at(end);
        self.rest = after;
        let starts_well = name.starts_with(|letter: char| letter.is_alphabetic() || letter == '_');
        if starts_well && name.matches(':').count() <= 1 && !name.ends_with(':') { Ok(name) } else { Err(wrong()) }
    }

    /// The rest of a comment, after its `<!--`.
    fn comment(&mut self) -> Result<()> {
        let inside = self.until("-->")?;
        if inside.contains("--") || inside.ends_with('-') { Err(wrong()) } else { Ok(()) }
    }

    /// The rest of an instruction, after its `<?`. The declaration is none.
    fn instruction(&mut self) -> Result<()> {
        let target = self.name()?;
        if target.eq_ignore_ascii_case("xml") || !self.blanks() && !self.rest.starts_with("?>") {
            return Err(wrong());
        }
        self.until("?>").map(|_| ())
    }

    /// What may be around the root: comments and instructions. A DOCTYPE isn't read.
    fn between(&mut self) -> Result<()> {
        loop {
            self.blanks();
            if self.eat("<!--") {
                self.comment()?;
            } else if self.eat("<?") {
                self.instruction()?;
            } else {
                return Ok(());
            }
        }
    }

    fn element(&mut self, outside: &Scope) -> Result<Value> {
        if !self.eat("<") {
            return Err(wrong());
        }
        let name = self.name()?;
        let (mut attributes, mut declared) = (Vec::new(), Scope::new());
        let closed = loop {
            let apart = self.blanks();
            if self.eat("/>") {
                break true;
            }
            if self.eat(">") {
                break false;
            }
            if !apart {
                return Err(wrong());
            }
            let name = self.name()?;
            self.blanks();
            if !self.eat("=") {
                return Err(wrong());
            }
            self.blanks();
            let quote = if self.eat("\"") { "\"" } else if self.eat("'") { "'" } else { return Err(wrong()) };
            let written = self.until(quote)?;
            self.says_space |= name == "xml:space";
            if written.contains('<') || attributes.iter().any(|(known, _)| *known == name) {
                return Err(wrong());
            }
            // Written as such, a tab or the end of a line is a space.
            let value = entities(&written.replace(['\t', '\n', '\r'], " "))?;
            match name.strip_prefix("xmlns") {
                Some("") => declared.push((String::new(), value)),
                Some(prefix) if prefix.starts_with(':') => declared.push((prefix[1..].to_owned(), value)),
                _ => attributes.push((name, value)),
            }
        };
        let mut scope = declared;
        scope.extend(outside.iter().cloned());
        let space = |name: &str, takes_default: bool| -> Result<(Value, Value, Value)> {
            let (prefix, local) = name.split_once(':').unwrap_or(("", name));
            let found = scope.iter().find(|(known, _)| known == prefix).map(|(_, space)| space.as_str()).filter(|space| !space.is_empty());
            match found {
                None if !prefix.is_empty() => Err(wrong()),
                Some(space) if takes_default || !prefix.is_empty() => Ok((text(prefix), text(local), text(space))),
                _ => Ok((text(prefix), text(local), Null)),
            }
        };
        let place = self.next_place();
        let mut listed = Vec::new();
        for (name, value) in attributes {
            let (prefix, local, uri) = space(name, false)?;
            let made = object(
                ATTRIBUTE,
                vec![
                    ("name".into(), local.clone()),
                    ("value".into(), text(&value)),
                    ("nodeName".into(), text(name)),
                    ("nodeValue".into(), text(&value)),
                    ("textContent".into(), text(&value)),
                    ("localName".into(), local.clone()),
                    ("prefix".into(), prefix),
                    ("namespaceURI".into(), uri),
                    ("__at".into(), self.next_place()),
                ],
            );
            listed.push((local, made));
        }
        let (mut inside, mut texts) = (Vec::new(), Vec::<(usize, String)>::new());
        // How many of the texts are blanks that libxml may leave out, and whether there is more than texts and elements.
        let (mut blanks, mut is_mixed) = (0, false);
        while !closed {
            if self.eat("</") {
                if self.name()? != name {
                    return Err(wrong());
                }
                self.blanks();
                if !self.eat(">") {
                    return Err(wrong());
                }
                break;
            }
            if self.eat("<!--") {
                self.comment()?;
                is_mixed = true;
            } else if self.eat("<![CDATA[") {
                texts.push((inside.len(), self.until("]]>")?.to_owned()));
            } else if self.eat("<?") {
                self.instruction()?;
                is_mixed = true;
            } else if self.rest.starts_with('<') {
                inside.push(self.element(&scope)?);
            } else {
                let (written, after) = self.rest.split_at(self.rest.find('<').ok_or_else(wrong)?);
                self.rest = after;
                if written.contains("]]>") {
                    return Err(wrong());
                }
                // A blank that is written as a reference stays.
                blanks += usize::from(written.chars().all(|letter| matches!(letter, ' ' | '\t' | '\n' | '\r')));
                texts.push((inside.len(), entities(written)?));
            }
        }
        // libxml leaves out the blanks between the elements. Beside anything else it depends on what came before each one.
        if !self.keeps_blanks && blanks > 0 && (is_mixed || !inside.is_empty() || texts.len() > 1) {
            if is_mixed || self.says_space || blanks < texts.len() {
                return Err("needs PHP (the blanks that libxml leaves out beside other content)".into());
            }
            texts.clear();
        }
        let own: String = texts.iter().map(|(_, text)| text.as_str()).collect();
        let mut content = String::new();
        let mut texts = texts.into_iter().peekable();
        for at in 0..=inside.len() {
            while let Some((_, text)) = texts.next_if(|(before, _)| *before == at) {
                content += &text;
            }
            if let Some(child) = inside.get(at) {
                content += &said(child, "textContent")?;
            }
        }
        let (prefix, local, uri) = space(name, true)?;
        Ok(object(
            ELEMENT,
            vec![
                ("nodeName".into(), text(name)),
                ("tagName".into(), text(name)),
                ("localName".into(), local),
                ("prefix".into(), prefix),
                ("namespaceURI".into(), uri),
                ("nodeValue".into(), text(&content)),
                ("textContent".into(), text(&content)),
                ("attributes".into(), object(MAP, vec![("length".into(), Int(listed.len() as i64)), ("getIterator()".into(), Array(listed))])),
                ("__children".into(), list_of(inside)),
                ("__text".into(), text(&own)),
                ("__scope".into(), list_of(scope.iter().map(|(prefix, space)| list![text(prefix), text(space)]))),
                ("__at".into(), place),
            ],
        ))
    }

    fn next_place(&mut self) -> Value {
        self.order += 1;
        Int(self.order)
    }
}

// --- XPath --------------------------------------------------------------------------

/// The part of XPath 1.0 that this reads.
enum Asked {
    /// From the document, from the node that is looked at, or from what another expression finds.
    Path(Start, Vec<Step>),
    Call(String, Vec<Asked>),
    Text(String),
    Number(f64),
    Equal(Box<Asked>, Box<Asked>, bool),
}

enum Start {
    Document,
    Here,
    /// With what each one of them has to be.
    Of(Box<Asked>, Vec<Asked>),
}

struct Step {
    /// `//`: it is looked for at any depth.
    deep: bool,
    test: Test,
    conditions: Vec<Asked>,
}

enum Test {
    Element(String),
    Attribute(String),
    Itself,
}

enum Found {
    Nodes(Vec<Value>),
    Text(String),
    Number(f64),
    Bool(bool),
}

struct Reader<'a> {
    rest: &'a str,
    whole: &'a str,
}

impl Reader<'_> {
    fn unknown(&self) -> Box<dyn std::error::Error> {
        format!("needs PHP (the XPath {})", self.whole).into()
    }

    fn eat(&mut self, wanted: &str) -> bool {
        self.rest = self.rest.trim_start();
        let after = self.rest.strip_prefix(wanted);
        self.rest = after.unwrap_or(self.rest);
        after.is_some()
    }

    fn whole(mut self) -> Result<Asked> {
        let asked = self.expression()?;
        if self.rest.trim().is_empty() { Ok(asked) } else { Err(self.unknown()) }
    }

    fn expression(&mut self) -> Result<Asked> {
        let left = self.operand()?;
        let equal = if self.eat("!=") { false } else if self.eat("=") { true } else { return Ok(left) };
        Ok(Asked::Equal(Box::new(left), Box::new(self.operand()?), equal))
    }

    /// `*` or a name with its prefix.
    fn name(&mut self) -> Option<String> {
        if self.eat("*") {
            return Some("*".into());
        }
        let end = self.rest.find(|letter| !is_of_a_name(letter)).unwrap_or(self.rest.len());
        let (name, after) = self.rest.split_at(end);
        // `p:*`: any of a namespace.
        if let Some(after) = after.strip_prefix('*').filter(|_| name.len() > 1 && name.find(':') == Some(name.len() - 1)) {
            self.rest = after;
            return Some(format!("{name}*"));
        }
        // An axis, and what starts as a number, aren't names.
        let fits = name.starts_with(|letter: char| letter.is_alphabetic() || letter == '_') && !name.ends_with(':') && name.matches(':').count() <= 1;
        fits.then(|| {
            self.rest = after;
            name.to_owned()
        })
    }

    fn operand(&mut self) -> Result<Asked> {
        self.rest = self.rest.trim_start();
        for quote in ['"', '\''] {
            if let Some((inside, after)) = self.rest.strip_prefix(quote).and_then(|rest| rest.split_once(quote)) {
                self.rest = after;
                return Ok(Asked::Text(inside.to_owned()));
            }
        }
        let digits = self.rest.find(|letter: char| !letter.is_ascii_digit() && letter != '.').unwrap_or(self.rest.len());
        if self.rest.starts_with(|letter: char| letter.is_ascii_digit()) {
            let (number, after) = self.rest.split_at(digits);
            self.rest = after;
            return Ok(Asked::Number(number.parse()?));
        }
        if self.eat("(") {
            let inside = self.expression()?;
            if !self.eat(")") {
                return Err(self.unknown());
            }
            let conditions = self.conditions()?;
            return self.steps(Start::Of(Box::new(inside), conditions));
        }
        let before = self.rest;
        if let Some(name) = self.name().filter(|name| name != "*") {
            if self.eat("(") {
                let mut args = Vec::new();
                while !self.eat(")") {
                    if !args.is_empty() && !self.eat(",") {
                        return Err(self.unknown());
                    }
                    args.push(self.expression()?);
                }
                return Ok(Asked::Call(name, args));
            }
        }
        self.rest = before;
        if self.rest.starts_with('/') {
            return self.steps(Start::Document);
        }
        let first = self.step(false)?;
        match self.steps(Start::Here)? {
            Asked::Path(from, mut steps) => {
                steps.insert(0, first);
                Ok(Asked::Path(from, steps))
            }
            other => Ok(other),
        }
    }

    fn steps(&mut self, from: Start) -> Result<Asked> {
        let mut steps = Vec::new();
        loop {
            let deep = self.eat("//");
            if !deep && !self.eat("/") {
                return Ok(Asked::Path(from, steps));
            }
            steps.push(self.step(deep)?);
        }
    }

    fn step(&mut self, deep: bool) -> Result<Step> {
        let test = if self.eat("..") {
            return Err(self.unknown());
        } else if self.eat(".") {
            Test::Itself
        } else if self.eat("@") {
            Test::Attribute(self.name().ok_or_else(|| self.unknown())?)
        } else {
            Test::Element(self.name().ok_or_else(|| self.unknown())?)
        };
        // `text()` and the like.
        if self.rest.starts_with('(') {
            return Err(self.unknown());
        }
        Ok(Step { deep, test, conditions: self.conditions()? })
    }

    fn conditions(&mut self) -> Result<Vec<Asked>> {
        let mut conditions = Vec::new();
        while self.eat("[") {
            conditions.push(self.expression()?);
            if !self.eat("]") {
                return Err(self.unknown());
            }
        }
        Ok(conditions)
    }
}

/// What a number is as text: a whole one has no decimals.
fn number_of(text: &str) -> f64 {
    let text = text.trim_matches([' ', '\t', '\n', '\r']);
    let plain = !text.is_empty() && text.bytes().all(|letter| letter.is_ascii_digit() || matches!(letter, b'.' | b'-'));
    if plain { text.parse().unwrap_or(f64::NAN) } else { f64::NAN }
}

impl Found {
    fn text(&self) -> Result<String> {
        Ok(match self {
            Found::Nodes(nodes) => nodes.first().map_or(Ok(String::new()), |node| said(node, "textContent"))?,
            Found::Text(text) => text.clone(),
            Found::Number(number) if number.fract() == 0.0 && number.abs() < 1e15 => format!("{number}"),
            Found::Number(_) => return Err("needs PHP (a number of XPath as text)".into()),
            Found::Bool(value) => value.to_string(),
        })
    }

    fn truthy(&self) -> bool {
        match self {
            Found::Nodes(nodes) => !nodes.is_empty(),
            Found::Text(text) => !text.is_empty(),
            Found::Number(number) => *number != 0.0 && !number.is_nan(),
            Found::Bool(value) => *value,
        }
    }
}

struct Paths {
    root: Value,
    /// The first one with a prefix is the one that counts.
    scope: Scope,
}

impl Paths {
    /// `position`: the place of the node among those that are looked at, and how many they are.
    fn value(&self, asked: &Asked, here: &Value, position: (usize, usize)) -> Result<Found> {
        Ok(match asked {
            Asked::Text(text) => Found::Text(text.clone()),
            Asked::Number(number) => Found::Number(*number),
            Asked::Equal(left, right, equal) => {
                let (left, right) = (self.value(left, here, position)?, self.value(right, here, position)?);
                Found::Bool(Self::same(&left, &right, *equal)?)
            }
            Asked::Path(from, steps) => {
                let mut found = match from {
                    // The document is over the root, and Null stands for it.
                    Start::Document => vec![Null],
                    Start::Here => vec![here.clone()],
                    Start::Of(inside, conditions) => match self.value(inside, here, position)? {
                        Found::Nodes(nodes) => self.those(nodes, conditions)?,
                        value if steps.is_empty() && conditions.is_empty() => return Ok(value),
                        _ => return Err("needs PHP (an XPath over something that is no node)".into()),
                    },
                };
                for step in steps {
                    found = self.step(&found, step)?;
                }
                Found::Nodes(found)
            }
            Asked::Call(name, args) => {
                let given = args.iter().map(|arg| self.value(arg, here, position)).collect::<Result<Vec<_>>>()?;
                match (name.as_str(), given.as_slice()) {
                    ("string", [value]) => Found::Text(value.text()?),
                    ("count", [Found::Nodes(nodes)]) => Found::Number(nodes.len() as f64),
                    ("local-name", []) if *here != Null => Found::Text(said(here, "localName")?),
                    ("local-name", [Found::Nodes(nodes)]) => Found::Text(nodes.first().map_or(Ok(String::new()), |node| said(node, "localName"))?),
                    ("contains", [text, part]) => Found::Bool(text.text()?.contains(&part.text()?)),
                    ("starts-with", [text, part]) => Found::Bool(text.text()?.starts_with(&part.text()?)),
                    ("not", [value]) => Found::Bool(!value.truthy()),
                    ("position", []) => Found::Number(position.0 as f64),
                    ("last", []) => Found::Number(position.1 as f64),
                    _ => return Err(format!("needs PHP ({name}() of XPath)").into()),
                }
            }
        })
    }

    /// Any of the nodes is enough, for `=` and for `!=` too.
    fn same(left: &Found, right: &Found, equal: bool) -> Result<bool> {
        let texts = |found: &Found| -> Result<Vec<String>> {
            match found {
                Found::Nodes(nodes) => nodes.iter().map(|node| said(node, "textContent")).collect(),
                other => Ok(vec![other.text()?]),
            }
        };
        if matches!(left, Found::Bool(_)) || matches!(right, Found::Bool(_)) {
            return Ok((left.truthy() == right.truthy()) == equal);
        }
        let as_numbers = matches!(left, Found::Number(_)) || matches!(right, Found::Number(_));
        let rights = texts(right)?;
        Ok(texts(left)?.iter().any(|one| {
            rights.iter().any(|other| (if as_numbers { number_of(one) == number_of(other) } else { one == other }) == equal)
        }))
    }

    fn those(&self, mut nodes: Vec<Value>, conditions: &[Asked]) -> Result<Vec<Value>> {
        for condition in conditions {
            let mut kept = Vec::new();
            let many = nodes.len();
            for (at, node) in nodes.into_iter().enumerate() {
                let holds = match self.value(condition, &node, (at + 1, many))? {
                    Found::Number(number) => number == (at + 1) as f64,
                    value => value.truthy(),
                };
                if holds {
                    kept.push(node);
                }
            }
            nodes = kept;
        }
        Ok(nodes)
    }

    fn step(&self, from: &[Value], step: &Step) -> Result<Vec<Value>> {
        let mut parents = Vec::new();
        for node in from {
            parents.push(node.clone());
            if step.deep {
                if *node == Null {
                    parents.push(self.root.clone());
                    parents.extend(below(&self.root, false)?);
                } else {
                    parents.extend(below(node, false)?);
                }
            }
        }
        let mut found: Vec<(i64, Value)> = Vec::new();
        for parent in parents {
            let candidates = match &step.test {
                Test::Itself if parent == Null => return Err("needs PHP (the document as a node of XPath)".into()),
                Test::Itself => vec![parent],
                Test::Attribute(name) => {
                    let all = array_items(of(&of(&parent, "attributes"), "getIterator()")).into_iter().map(|(_, attribute)| attribute);
                    self.named(all.collect(), name)?
                }
                Test::Element(name) => self.named(if parent == Null { vec![self.root.clone()] } else { children(&parent) }, name)?,
            };
            for node in self.those(candidates, &step.conditions)? {
                found.push((int_of(&of(&node, "__at"))?, node));
            }
        }
        // Each one once, in the order of the document.
        found.sort_by_key(|(at, _)| *at);
        found.dedup_by_key(|(at, _)| *at);
        Ok(found.into_iter().map(|(_, node)| node).collect())
    }

    /// Those with a name. One without a prefix is of no namespace, whatever the document says.
    fn named(&self, nodes: Vec<Value>, name: &str) -> Result<Vec<Value>> {
        if name == "*" {
            return Ok(nodes);
        }
        let (prefix, local) = name.split_once(':').unwrap_or(("", name));
        let space = match prefix {
            "" => "",
            prefix => {
                let found = self.scope.iter().find(|(known, _)| known == prefix);
                found.map(|(_, space)| space.as_str()).ok_or_else(|| format!("needs PHP (the prefix {prefix} of an XPath)"))?
            }
        };
        let mut found = Vec::new();
        for node in nodes {
            if (local == "*" || said(&node, "localName")? == local) && said(&node, "namespaceURI")? == space {
                found.push(node);
            }
        }
        Ok(found)
    }
}
