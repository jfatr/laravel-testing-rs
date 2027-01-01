// `new Reader` of OpenSpout for XLSX, which a test opens to see what the application wrote. Its rows are those that
// OpenSpout 4 and 5 give without options. Compiled inside backend.rs, with the application's data or without it.

use super::answers::property;

const READER: &str = "OpenSpout\\Reader\\XLSX\\Reader";
const SHEET: &str = "OpenSpout\\Reader\\XLSX\\Sheet";
const ZIP: &str = "ZipArchive";
const ROW: &str = "OpenSpout\\Common\\Entity\\Row";

fn list(items: Vec<Value>, first: i64) -> Value {
    Array(items.into_iter().enumerate().map(|(at, item)| (Int(at as i64 + first), item)).collect())
}

pub(super) fn construct(class: &str, args: &[Value]) -> Option<Value> {
    match class.trim_start_matches('\\') {
        READER if args.is_empty() => Some(object(READER, vec![("path".into(), Null)])),
        ZIP if args.is_empty() => Some(object(ZIP, vec![("path".into(), Null), ("entries".into(), Null)])),
        _ => None,
    }
}

pub(super) fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    if class == ZIP {
        return archive(target, &properties, name, args);
    }
    let of = |name: &str| property(&properties, name).clone();
    Ok(Some(match (class.as_str(), name, args) {
        (READER, "open", [path]) => {
            // What it throws for a file that is no spreadsheet is of PHP.
            Zip::open(&string(path)?)?;
            super::set_property(target, "path", path.clone());
            Null
        }
        (READER, "close", []) => {
            super::set_property(target, "path", Null);
            Null
        }
        (READER, "getSheetIterator", []) if of("path") != Null => {
            let path = of("path");
            let sheets = Book::open(&string(&path)?)?.sheets()?;
            let sheets = sheets.into_iter().enumerate().map(|(index, sheet)| {
                object(SHEET, vec![("path".into(), path.clone()), ("file".into(), text(&sheet.file)), ("name".into(), text(&sheet.name)), ("index".into(), Int(index as i64)), ("visible".into(), Bool(sheet.visible))])
            });
            list(sheets.collect(), 1)
        }
        (SHEET, "getName", []) => of("name"),
        (SHEET, "getIndex", []) => of("index"),
        (SHEET, "isVisible", []) => of("visible"),
        (SHEET, "getRowIterator", []) => {
            let rows = Book::open(&string(&of("path"))?)?.rows(&string(&of("file"))?)?;
            list(rows.into_iter().map(|cells| object(ROW, vec![("cells".into(), Array(cells.into_iter().map(|(at, cell)| (Int(at as i64), cell)).collect()))])).collect(), 1)
        }
        (ROW, "toArray", []) => of("cells"),
        (ROW, "isEmpty", []) => {
            let Array(cells) = of("cells") else { return Err("the cells of a row".into()) };
            Bool(cells.iter().all(|(_, cell)| is_empty(cell)))
        }
        (ROW, "getNumCells", []) => {
            let Array(cells) = of("cells") else { return Err("the cells of a row".into()) };
            Int(cells.iter().filter_map(|(at, _)| if let Int(at) = at { Some(at + 1) } else { None }).max().unwrap_or(0))
        }
        (READER | SHEET | ROW, ..) => return Err(format!("needs PHP (->{name}() of {class})").into()),
        _ => return Ok(None),
    }))
}

fn is_empty(cell: &Value) -> bool {
    *cell == Null || matches!(cell, Text(text) if text.is_empty())
}

// --- The spreadsheet ---------------------------------------------------------------

struct Sheet {
    name: String,
    file: String,
    visible: bool,
}

pub(super) struct Book {
    zip: Zip,
    /// The files that the workbook names: identifier, type and path.
    parts: Vec<(String, String, String)>,
    since_1904: bool,
    /// Whether a formula gives the result that the file has of it, as FastExcel reads it, or its text.
    works_out: bool,
}

/// A cell that PhpSpreadsheet reads: its place, its value, whether the text has parts, and whether it has a format.
type Placed = ((usize, usize), Value, bool, bool);

type Cells = Vec<(usize, Value)>;

impl Book {
    pub(super) fn open(path: &str) -> Result<Book> {
        let zip = Zip::open(path)?;
        let nodes = zip.xml("xl/_rels/workbook.xml.rels")?.ok_or("needs PHP (a spreadsheet without its relationships)")?;
        let parts = nodes.iter().filter(|node| node.starts("Relationship")).map(|node| {
            let of = |name: &str| node.attribute(name).unwrap_or_default();
            (of("Id"), of("Type"), of("Target"))
        });
        let parts = parts.collect();
        let since_1904 = zip.xml("xl/workbook.xml")?.is_some_and(|nodes| {
            let last = nodes.iter().rfind(|node| node.starts("workbookPr"));
            last.and_then(|node| node.attribute("date1904")).is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"))
        });
        Ok(Book { zip, parts, since_1904, works_out: false })
    }

    pub(super) fn names(&self) -> Result<Vec<String>> {
        Ok(self.sheets()?.into_iter().map(|sheet| sheet.name).collect())
    }

    /// The rows of a sheet for FastExcel: the cells in their order with their places, and the result of each formula.
    pub(super) fn worked_out(mut self, index: usize) -> Result<Vec<Vec<(usize, Value)>>> {
        self.works_out = true;
        let sheet = self.sheets()?.into_iter().nth(index).ok_or("a sheet")?;
        // A text that starts as a formula has no result.
        let value = |value: Value| if matches!(&value, Text(letters) if letters.starts_with(b"=")) { Null } else { value };
        Ok(self.rows(&sheet.file)?.into_iter().map(|cells| cells.into_iter().map(|(at, cell)| (at, value(cell))).collect()).collect())
    }

    /// The sheets as PhpSpreadsheet reads them, each with the last row and column that it says something of, and the
    /// one that is open. The text of a formula has a zero after its sign.
    pub(super) fn pages(&self, plain: bool) -> Result<(Vec<(String, Vec<Placed>, (usize, usize))>, usize)> {
        let (shared, formats) = (self.parts_of_texts()?, self.formats()?);
        let on = |node: &Node, name: &str| node.attribute(name).is_some_and(|value| matches!(value.as_str(), "1" | "true"));
        let mut pages = Vec::new();
        for sheet in self.sheets()? {
            let nodes = self.zip.xml(&sheet.file)?.ok_or("needs PHP (a spreadsheet without the file of a sheet)")?;
            let (mut cells, mut edge): (Vec<Placed>, _) = (Vec::new(), (1, 1));
            let (mut row, mut last) = (0, 0);
            let mut at = 0;
            while let Some(node) = nodes.get(at) {
                at += 1;
                if node.starts("col") {
                    let has = ["style", "width"].iter().any(|name| node.attribute(name).is_some() && !(plain && *name == "style"));
                    if has || on(node, "hidden") || on(node, "collapsed") || node.attribute("outlineLevel").is_some_and(|level| level != "0") {
                        edge.1 = edge.1.max(node.attribute("max").and_then(|max| max.parse().ok()).unwrap_or(1).min(16_384));
                    }
                } else if node.starts("row") {
                    row = node.attribute("r").map_or(Ok(row + 1), |row| row.parse::<usize>()).map_err(|_| "needs PHP (the number of a row)")?;
                    last = 0;
                    let says = ["ht", "s"].iter().any(|name| node.attribute(name).is_some()) || ["customFormat", "hidden", "collapsed"].iter().any(|name| on(node, name)) || node.attribute("outlineLevel").is_some_and(|level| level != "0");
                    if says && !plain {
                        edge.0 = edge.0.max(row);
                    }
                } else if node.starts("c") {
                    let column = match node.attribute("r") {
                        Some(cell) => column(&cell)? + 1,
                        None => last + 1,
                    };
                    last = column;
                    let end = if node.closed() { at } else { at + nodes[at..].iter().position(|node| node.ends("c")).ok_or("needs PHP (a cell without its end)")? };
                    let inside = &nodes[at..end];
                    at = end;
                    let text_of = |name: &str| -> Option<String> {
                        let start = inside.iter().position(|node| node.starts(name))?;
                        Some(if inside[start].closed() { String::new() } else { inside[start..].iter().take_while(|node| !node.ends(name)).filter_map(Node::text).collect() })
                    };
                    let kind = node.attribute("t").unwrap_or_default();
                    if inside.iter().any(|node| node.starts("f") && node.attribute("t").is_some_and(|kind| kind != "normal")) {
                        return Err("needs PHP (a formula that cells share)".into());
                    }
                    let (value, rich) = if let Some(formula) = text_of("f").filter(|formula| !formula.is_empty()) {
                        (text(&format!("=\0{}", formula.replace("_xlfn.", "").replace("_xlws.", ""))), false)
                    } else {
                        match kind.as_str() {
                            "s" => match text_of("v").filter(|value| !value.is_empty()) {
                                Some(value) => {
                                    let (found, rich) = value.trim().parse::<usize>().ok().and_then(|at| shared.get(at)).ok_or("needs PHP (a cell with a text that isn't there)")?;
                                    (text(found), *rich && !plain)
                                }
                                None => (text(""), false),
                            },
                            "inlineStr" => (text(&inside.iter().filter_map(Node::text).collect::<String>()), !plain),
                            "b" => (text_of("v").map_or(Null, |value| Bool(value != "0")), false),
                            "str" => (text_of("v").map_or(Null, |value| text(&value)), false),
                            "" | "n" => match text_of("v") {
                                None => (Null, false),
                                Some(written) => match (written.trim().parse::<i64>(), written.trim().parse::<f64>()) {
                                    (Ok(whole), _) => (Int(whole), false),
                                    (_, Ok(number)) => (Float(number), false),
                                    _ => return Err(format!("needs PHP (a cell with the number {written:?})").into()),
                                },
                            },
                            kind => return Err(format!("needs PHP (a cell of the type {kind})").into()),
                        }
                    };
                    // PhpSpreadsheet makes the empty cells of a file too, unless they are of no type.
                    let style = node.attribute("s").and_then(|style| style.parse::<usize>().ok()).unwrap_or(0);
                    cells.push(((row, column), value, rich, !plain && formats.get(style).copied().unwrap_or(false)));
                }
            }
            pages.push((sheet.name, cells, edge));
        }
        let open = self.zip.xml("xl/workbook.xml")?.and_then(|nodes| nodes.iter().find(|node| node.starts("workbookView")).and_then(|node| node.attribute("activeTab"))).and_then(|tab| tab.parse().ok()).unwrap_or(0);
        let open = if open < pages.len() { open } else { 0 };
        Ok((pages, open))
    }

    /// The shared texts with their blanks, and whether each one has parts.
    fn parts_of_texts(&self) -> Result<Vec<(String, bool)>> {
        let Some(file) = self.part("sharedStrings") else { return Ok(Vec::new()) };
        let nodes = self.zip.xml(&file)?.ok_or("needs PHP (a spreadsheet without its texts)")?;
        let mut all: Vec<(String, bool)> = Vec::new();
        let (mut within, mut aside) = (false, false);
        for node in &nodes {
            match node {
                node if node.starts("si") => all.push((String::new(), false)),
                node if node.starts("rPh") || node.ends("rPh") => aside = node.starts("rPh"),
                node if node.starts("r") => all.last_mut().into_iter().for_each(|(_, rich)| *rich = true),
                node if node.starts("t") || node.ends("t") => within = node.starts("t") && !node.closed(),
                Node::Text(part) if within && !aside => all.last_mut().into_iter().for_each(|(text, _)| text.push_str(part)),
                _ => {}
            }
        }
        if all.iter().any(|(text, _)| text.contains("_x")) {
            return Err("needs PHP (a spreadsheet with control characters)".into());
        }
        Ok(all)
    }

    /// Whether each style has another format than the general one or that of a text.
    fn formats(&self) -> Result<Vec<bool>> {
        let Some(file) = self.part("styles") else { return Ok(Vec::new()) };
        let nodes = self.zip.xml(&file)?.unwrap_or_default();
        let start = nodes.iter().position(|node| node.starts("cellXfs")).unwrap_or(nodes.len());
        let end = nodes[start..].iter().position(|node| node.ends("cellXfs")).map_or(nodes.len(), |end| start + end);
        Ok(nodes[start..end].iter().filter(|node| node.starts("xf")).map(|node| !matches!(node.attribute("numFmtId").as_deref(), None | Some("0" | "49"))).collect())
    }

    fn part(&self, kind: &str) -> Option<String> {
        let (.., target) = self.parts.iter().rfind(|(_, of, _)| of.ends_with(&format!("/relationships/{kind}")))?;
        Some(if target.contains("/xl/") { target.trim_start_matches('/').to_owned() } else { format!("xl/{target}") })
    }

    fn sheets(&self) -> Result<Vec<Sheet>> {
        let nodes = self.zip.xml("xl/workbook.xml")?.unwrap_or_default();
        let end = nodes.iter().position(|node| node.ends("sheets")).unwrap_or(nodes.len());
        let sheets: Vec<Sheet> = nodes[..end]
            .iter()
            .filter(|node| node.starts("sheet"))
            .map(|node| {
                let id = node.attribute("r:id").ok_or("needs PHP (a sheet without its file)")?;
                let target = self.parts.iter().find(|(of, ..)| *of == id).map(|(.., target)| target.as_str()).unwrap_or_default();
                let file = if target.starts_with("/xl/") { target.to_owned() } else { format!("/xl/{target}") };
                let visible = !matches!(node.attribute("state").as_deref(), Some("hidden" | "veryHidden"));
                Ok(Sheet { name: unescaped(&node.attribute("name").ok_or("needs PHP (a sheet without a name)")?), file: file.trim_start_matches('/').to_owned(), visible })
            })
            .collect::<Result<_>>()?;
        if sheets.is_empty() { Err("needs PHP (a spreadsheet without sheets)".into()) } else { Ok(sheets) }
    }

    fn shared(&self) -> Result<Vec<String>> {
        let Some(file) = self.part("sharedStrings") else { return Ok(Vec::new()) };
        let nodes = self.zip.xml(&file)?.ok_or("needs PHP (a spreadsheet without its texts)")?;
        let mut all = Vec::new();
        let mut open: Vec<&Node> = Vec::new();
        for node in &nodes {
            match node {
                Node::Start { name, closed, .. } => {
                    if name == "si" {
                        all.push(String::new());
                    }
                    if !closed {
                        open.push(node);
                    }
                }
                Node::End { .. } => {
                    open.pop();
                }
                Node::Text(text) => {
                    // The reading of a Japanese text, in rPh, is no part of it.
                    let [.., above, of] = open.as_slice() else { continue };
                    if of.starts("t") && (above.starts("si") || above.starts("r")) {
                        let kept = of.attribute("xml:space").is_some_and(|space| space == "preserve");
                        if let Some(last) = all.last_mut() {
                            last.push_str(if kept { text } else { trimmed(text) });
                        }
                    }
                }
            }
        }
        Ok(all)
    }

    /// The code of the number format of each style, and whether a number with it is a date.
    fn styles(&self) -> Result<Vec<(String, bool)>> {
        let nodes = match self.part("styles") {
            Some(file) => self.zip.xml(&file)?.unwrap_or_default(),
            None => return Ok(Vec::new()),
        };
        let within = |name: &str| {
            let start = nodes.iter().position(|node| node.starts(name)).unwrap_or(nodes.len());
            let end = nodes[start..].iter().position(|node| node.ends(name)).map_or(nodes.len(), |end| start + end);
            &nodes[start..end]
        };
        let number = |node: &Node, name: &str| node.attribute(name).map(|value| value.trim().parse::<i64>().unwrap_or(0));
        let own: Vec<(i64, String)> = within("numFmts").iter().filter(|node| node.starts("numFmt")).map(|node| (number(node, "numFmtId").unwrap_or(0), node.attribute("formatCode").unwrap_or_default())).collect();
        let styles = within("cellXfs").iter().filter(|node| node.starts("xf")).enumerate().map(|(index, node)| {
            let Some(id) = number(node, "numFmtId") else { return (String::new(), false) };
            let own = own.iter().rfind(|(of, _)| *of == id).map(|(_, code)| code.as_str());
            let known = built_in(id);
            let applied = !node.attribute("applyNumberFormat").is_some_and(|value| matches!(value.as_str(), "" | "0"));
            let is_date = index != 0 && applied && (known.is_some() || own.is_some_and(is_date_format));
            (known.or(own).unwrap_or_default().to_owned(), is_date)
        });
        Ok(styles.collect())
    }

    fn rows(&self, file: &str) -> Result<Vec<Cells>> {
        let nodes = self.zip.xml(file)?.ok_or("needs PHP (a spreadsheet without the file of a sheet)")?;
        let (shared, styles) = (self.shared()?, self.styles()?);
        let mut rows = Vec::new();
        let mut width = 0;
        let mut row = std::collections::BTreeMap::new();
        let mut last = None;
        let mut at = 0;
        while let Some(node) = nodes.get(at) {
            at += 1;
            if node.starts("dimension") {
                // `A1:M13`, or `A1` of an empty one.
                if let Some(end) = node.attribute("ref").and_then(|all| all.split_once(':').map(|(_, end)| end.to_owned())) {
                    width = column(&end)? + 1;
                }
            } else if node.starts("row") {
                let spans = node.attribute("spans").filter(|spans| !spans.is_empty());
                let wide = match spans.as_deref().map(|spans| spans.split(':').nth(1).and_then(|end| end.parse().ok())) {
                    Some(end) => end.ok_or("needs PHP (the columns of a row)")?,
                    None => width,
                };
                row = (0..wide).map(|at| (at, text(""))).collect();
                last = None;
            } else if node.starts("c") {
                let index = match node.attribute("r") {
                    Some(cell) => column(&cell)?,
                    None => last.map_or(0, |last: usize| last + 1),
                };
                last = Some(index);
                let end = if node.closed() { at } else { at + nodes[at..].iter().position(|node| node.ends("c")).ok_or("needs PHP (a cell without its end)")? };
                let cell = self.cell(node, &nodes[at..end], &shared, &styles)?;
                at = end;
                row.insert(index, cell);
            } else if node.ends("row") {
                if row.values().all(is_empty) {
                    continue;
                }
                let mut done = std::mem::take(&mut row);
                if width == 0 {
                    for at in 0..done.last_key_value().map_or(0, |(at, _)| at + 1) {
                        done.entry(at).or_insert_with(|| text(""));
                    }
                }
                rows.push(done.into_iter().collect());
            }
        }
        Ok(rows)
    }

    fn cell(&self, node: &Node, inside: &[Node], shared: &[String], styles: &[(String, bool)]) -> Result<Value> {
        // All the text within the first element of a name.
        let text_of = |name: &str| -> Option<String> {
            let start = inside.iter().position(|node| node.starts(name))?;
            Some(if inside[start].closed() { String::new() } else { inside[start..].iter().take_while(|node| !node.ends(name)).filter_map(Node::text).collect() })
        };
        let value = text_of("v").unwrap_or_default();
        let kind = node.attribute("t").filter(|kind| !kind.is_empty()).unwrap_or_else(|| "n".into());
        if let Some(formula) = text_of("f") {
            if !self.works_out {
                return Ok(text(&format!("={formula}")));
            }
            // A number that isn't there is 0 for PHP, and an error is nothing.
            if kind == "n" && value.is_empty() {
                return Ok(Float(0.0));
            }
            if kind == "e" {
                return Ok(Null);
            }
        }
        if value.is_empty() && kind != "inlineStr" {
            return Ok(text(""));
        }
        Ok(match kind.as_str() {
            "inlineStr" => {
                let mut whole = String::new();
                let mut within = false;
                for node in inside {
                    within = !node.ends("t") && (within || node.starts("t") && !node.closed());
                    if let (true, Some(part)) = (within, node.text()) {
                        whole.push_str(&unescaped(part));
                    }
                }
                text(&whole)
            }
            "s" => text(&unescaped(shared.get(value.trim().parse::<usize>().map_err(|_| "needs PHP (a cell with no text)")?).ok_or("needs PHP (a cell with a text that isn't there)")?)),
            "str" => text(&unescaped(trimmed(&value))),
            "b" => Bool(value != "0"),
            "n" => {
                let style = node.attribute("s").and_then(|style| style.parse::<usize>().ok()).unwrap_or(0);
                let (code, is_date) = styles.get(style).map_or(("", false), |(code, is_date)| (code.as_str(), *is_date));
                if matches!(code, "[h]" | "[hh]" | "[h]:mm" | "[hh]:mm" | "[h]:mm:ss" | "[hh]:mm:ss" | "[m]" | "[mm]" | "[m]:ss" | "[mm]:ss" | "[s]" | "[ss]") {
                    return Err("needs PHP (a cell with a duration)".into());
                }
                let number: f64 = value.trim().parse().map_err(|_| format!("needs PHP (a cell with the number {value:?})"))?;
                match value.trim().parse::<i64>() {
                    _ if is_date => self.date(number)?,
                    Ok(whole) => Int(whole),
                    Err(_) if number.trunc() == number && number.abs() < 9.2e18 => Int(number as i64),
                    Err(_) => Float(number),
                }
            }
            kind => return Err(format!("needs PHP (a cell of the type {kind})").into()),
        })
    }

    /// Days since the first one of the spreadsheet, as the date that PHP gives.
    fn date(&self, days: f64) -> Result<Value> {
        // From year 1 to 9999: what is before is written in another way.
        if !(-693_593.0..2_957_000.0).contains(&days) {
            return Err("needs PHP (a cell with a date that far)".into());
        }
        let seconds = days.trunc() as i64 * 86_400 + ((days % 1.0) * 86_400.0).round() as i64;
        // The days from 1970-01-01 to each start.
        let since = seconds.div_euclid(86_400) + if self.since_1904 { -24_107 } else { -25_569 };
        let time = seconds.rem_euclid(86_400);
        // The calendar in eras of 400 years that start in March.
        let days = since + 719_468;
        let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
        let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
        let of_year = day - (365 * year + year / 4 - year / 100);
        let shifted = (5 * of_year + 2) / 153;
        let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
        let year = year + era * 400 + i64::from(month <= 2);
        let date = text(&format!("{year:04}-{month:02}-{:02} {:02}:{:02}:{:02}", of_year - (153 * shifted + 2) / 5 + 1, time / 3600, time / 60 % 60, time % 60));
        #[cfg(rust_data)]
        super::data::objects::read(Some("datetime"), &date);
        Ok(date)
    }
}

/// `AB12`: the column, from 0.
fn column(cell: &str) -> Result<usize> {
    let letters: Vec<usize> = cell.bytes().take_while(u8::is_ascii_uppercase).map(|letter| usize::from(letter - b'A') + 1).collect();
    if letters.is_empty() || letters.len() > 3 {
        return Err(format!("needs PHP (the cell {cell:?})").into());
    }
    Ok(letters.iter().fold(0, |all, letter| all * 26 + letter) - 1)
}

/// The formats that a spreadsheet has without saying them, of those that are dates.
fn built_in(id: i64) -> Option<&'static str> {
    Some(match id {
        14 => "m/d/yyyy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "m/d/yyyy h:mm",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        _ => return None,
    })
}

fn is_date_format(code: &str) -> bool {
    if code.eq_ignore_ascii_case("General") || code == "0.00E+00" {
        return false;
    }
    let letters: Vec<char> = code.chars().collect();
    let escaped = |letters: &[char], at: usize| at > 0 && letters[at - 1] == '\\';
    // Without `[Red]`, and then without the texts in quotes.
    let mut left = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        if letters[at] == '[' && !escaped(&letters, at) {
            if let Some(end) = (at + 2..letters.len()).find(|&end| letters[end] == ']' && !escaped(&letters, end)) {
                at = end + 1;
                continue;
            }
        }
        left.push(letters[at]);
        at += 1;
    }
    let mut plain = Vec::new();
    let mut at = 0;
    while at < left.len() {
        if left[at] == '"' {
            if let Some(end) = (at + 1..left.len()).find(|&end| left[end] == '"').filter(|end| *end > at + 1) {
                at = end + 1;
                continue;
            }
        }
        plain.push(left[at].to_ascii_lowercase());
        at += 1;
    }
    (0..plain.len()).any(|at| !escaped(&plain, at) && (matches!(plain[at], 'e' | 'm' | 'd' | 'h' | 's') || plain[at] == 'y' && plain.get(at + 1) == Some(&'y')))
}

fn trimmed(text: &str) -> &str {
    text.trim_matches([' ', '\n', '\r', '\t', '\u{b}', '\0'])
}

/// `_x0007_` is a control character, and `_x005F_x0007_` the text `_x0007_`.
fn unescaped(text: &str) -> String {
    let code = |text: &str| -> Option<u32> {
        let digits = text.strip_prefix("_x")?.get(..4)?;
        let upper = digits.bytes().all(|digit| digit.is_ascii_digit() || (b'A'..=b'F').contains(&digit));
        (upper && text[6..].starts_with('_')).then(|| u32::from_str_radix(digits, 16).ok()).flatten()
    };
    let mut out = String::new();
    let mut rest = text;
    while let Some(letter) = rest.chars().next() {
        if let Some(code @ (0..=8 | 0xb..=0xc | 0xe..=0x1f)) = code(rest) {
            out.extend(char::from_u32(code));
            rest = &rest[7..];
        } else if rest.strip_prefix("_x005F").is_some_and(|after| code(after).is_some()) {
            out.push_str(&rest[6..13]);
            rest = &rest[13..];
        } else {
            out.push(letter);
            rest = &rest[letter.len_utf8()..];
        }
    }
    out
}

// --- XML ---------------------------------------------------------------------------

enum Node {
    Start { name: String, attributes: Vec<(String, String)>, closed: bool },
    End { name: String },
    Text(String),
}

impl Node {
    fn starts(&self, wanted: &str) -> bool {
        matches!(self, Node::Start { name, .. } if name == wanted)
    }
    fn ends(&self, wanted: &str) -> bool {
        matches!(self, Node::End { name } if name == wanted)
    }
    fn closed(&self) -> bool {
        matches!(self, Node::Start { closed: true, .. })
    }
    fn text(&self) -> Option<&str> {
        if let Node::Text(text) = self { Some(text) } else { None }
    }
    fn attribute(&self, wanted: &str) -> Option<String> {
        let Node::Start { attributes, .. } = self else { return None };
        attributes.iter().find(|(name, _)| name == wanted).map(|(_, value)| value.clone())
    }
}

/// The elements and the texts of a file, in their order. One whose elements have a prefix is read by PHP.
fn xml(source: &str) -> Result<Vec<Node>> {
    let wrong = || "needs PHP (a spreadsheet whose XML isn't plain)";
    let entities = |text: &str| -> Result<String> {
        let text = text.replace("\r\n", "\n");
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
                    code.and_then(char::from_u32).ok_or_else(wrong)?
                }
            });
            out.push_str(rest);
        }
        Ok(out)
    };
    let mut nodes = Vec::new();
    let mut rest = source.trim_start_matches('\u{feff}');
    while !rest.is_empty() {
        let Some(tag) = rest.strip_prefix('<') else {
            let (text, after) = rest.split_at(rest.find('<').unwrap_or(rest.len()));
            nodes.push(Node::Text(entities(text)?));
            rest = after;
            continue;
        };
        let until = |from: &'static str, end: &str| -> Result<Option<(&str, &str)>> {
            let Some(inside) = tag.strip_prefix(from) else { return Ok(None) };
            Ok(Some(inside.split_once(end).ok_or_else(wrong)?))
        };
        if let Some((_, after)) = until("!--", "-->")? {
            rest = after;
        } else if let Some((text, after)) = until("![CDATA[", "]]>")? {
            nodes.push(Node::Text(text.to_owned()));
            rest = after;
        } else if let Some((_, after)) = until("?", "?>")? {
            rest = after;
        } else if let Some((name, after)) = until("/", ">")? {
            nodes.push(Node::End { name: name.trim().to_owned() });
            rest = after;
        } else if tag.starts_with('!') {
            return Err(wrong().into());
        } else {
            let end = tag.find(|letter: char| letter.is_whitespace() || matches!(letter, '/' | '>')).ok_or_else(wrong)?;
            let name = tag[..end].to_owned();
            if matches!(name.rsplit_once(':'), Some((_, "worksheet" | "sst" | "styleSheet" | "workbook" | "Relationships"))) {
                return Err(wrong().into());
            }
            let mut left = tag[end..].trim_start();
            let mut attributes = Vec::new();
            let closed = loop {
                if let Some(after) = left.strip_prefix("/>") {
                    rest = after;
                    break true;
                }
                if let Some(after) = left.strip_prefix('>') {
                    rest = after;
                    break false;
                }
                let (name, after) = left.split_once('=').ok_or_else(wrong)?;
                let after = after.trim_start();
                let quote = after.chars().next().filter(|quote| matches!(quote, '"' | '\'')).ok_or_else(wrong)?;
                let (value, after) = after[1..].split_once(quote).ok_or_else(wrong)?;
                attributes.push((name.trim().to_owned(), entities(value)?));
                left = after.trim_start();
            };
            nodes.push(Node::Start { name, attributes, closed });
        }
    }
    Ok(nodes)
}

// --- ZIP ---------------------------------------------------------------------------

/// A ZIP file, whose entries are stored or deflated.
pub(super) struct Zip {
    bytes: Vec<u8>,
    /// Name, method, checksum, size, and where it is.
    entries: Vec<(String, u16, u32, usize, usize)>,
}

impl Zip {
    pub(super) fn open(path: &str) -> Result<Zip> {
        let wrong = || format!("needs PHP ({path} is no ZIP file)");
        let bytes = std::fs::read(path).map_err(|_| wrong())?;
        let short = |at: usize| bytes.get(at..at + 2).map(|two| u16::from_le_bytes([two[0], two[1]])).ok_or_else(wrong);
        let long = |at: usize| bytes.get(at..at + 4).map(|four| u32::from_le_bytes([four[0], four[1], four[2], four[3]])).ok_or_else(wrong);
        let end = bytes.windows(4).rposition(|four| four == b"PK\x05\x06").ok_or_else(wrong)?;
        let mut at = long(end + 16)? as usize;
        let mut entries = Vec::new();
        for _ in 0..short(end + 10)? {
            if long(at)? != 0x0201_4b50 {
                return Err(wrong().into());
            }
            let (name, extra, comment) = (short(at + 28)? as usize, short(at + 30)? as usize, short(at + 32)? as usize);
            let own = bytes.get(at + 46..at + 46 + name).ok_or_else(wrong)?;
            entries.push((String::from_utf8_lossy(own).into_owned(), short(at + 10)?, long(at + 16)?, long(at + 20)? as usize, long(at + 42)? as usize));
            at += 46 + name + extra + comment;
        }
        Ok(Zip { bytes, entries })
    }

    /// The names of its entries, in their order.
    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(name, ..)| name.as_str())
    }

    pub(super) fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let Some((_, method, checksum, size, at)) = self.entries.iter().find(|(own, ..)| own == name) else { return Ok(None) };
        let wrong = || format!("needs PHP ({name} of a ZIP file)");
        // Its own header has a name and an extra field of other sizes.
        let header = self.bytes.get(*at..*at + 30).filter(|header| header.starts_with(b"PK\x03\x04")).ok_or_else(wrong)?;
        let skipped = |at: usize| usize::from(u16::from_le_bytes([header[at], header[at + 1]]));
        let start = at + 30 + skipped(26) + skipped(28);
        let packed = self.bytes.get(start..start + size).ok_or_else(wrong)?;
        let content = match method {
            0 => packed.to_vec(),
            8 => inflated(packed).ok_or_else(wrong)?,
            _ => return Err(wrong().into()),
        };
        if super::crc32(&content) != *checksum {
            return Err(wrong().into());
        }
        Ok(Some(content))
    }

    fn xml(&self, name: &str) -> Result<Option<Vec<Node>>> {
        let Some(content) = self.read(name)? else { return Ok(None) };
        xml(std::str::from_utf8(&content).map_err(|_| "needs PHP (a spreadsheet that isn't UTF-8)")?).map(Some)
    }
}

/// `new ZipArchive`: one that is there is read from its file each time, and what is added waits for `close()`.
fn archive(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    let (path, entries) = (property(properties, "path"), property(properties, "entries"));
    let is_open = *path != Null;
    let reads = is_open && *entries == Null;
    let value = match (name, args) {
        ("open", [path, flags @ ..]) if flags.len() <= 1 => {
            let flags = flags.first().map_or(Ok(0), int_of)?;
            let there = std::fs::metadata(string(path)?).is_ok_and(|file| file.len() > 0);
            let reads = there && matches!(flags, 0 | 1 | 16);
            if reads {
                let archive = Zip::open(&string(path)?)?;
                super::set_property(target, "numFiles", Int(archive.names().count() as i64));
            } else if !matches!(flags, 1 | 8 | 9) || there && flags & 8 == 0 {
                return Err("needs PHP (ZipArchive::open() with these flags, or of a file that isn't there)".into());
            }
            if !reads {
                super::set_property(target, "numFiles", Int(0));
            }
            super::set_property(target, "path", path.clone());
            super::set_property(target, "entries", if reads { Null } else { list![] });
            super::set_property(target, "readonly", Bool(flags == 16));
            Bool(true)
        }
        ("getFromName", [name]) if reads => {
            Zip::open(&string(path)?)?.read(&string(name)?)?.map_or(Bool(false), Text)
        }
        // What was added is there before the file is closed.
        ("getFromName", [name @ Text(_)]) if is_open => {
            let mut found = Bool(false);
            for (_, entry) in array_items(entries.clone()) {
                if entry.get(&Int(0))? == *name {
                    found = entry.get(&Int(1))?;
                }
            }
            found
        }
        ("getNameIndex" | "getFromIndex", [at]) if reads => {
            let archive = Zip::open(&string(path)?)?;
            let entry = usize::try_from(int_of(at)?).ok().and_then(|at| archive.names().nth(at));
            match entry {
                None => Bool(false),
                Some(entry) if name == "getNameIndex" => text(entry),
                Some(entry) => archive.read(entry)?.map_or(Bool(false), Text),
            }
        }
        ("count", []) if reads => property(properties, "numFiles").clone(),
        // Every entry, each in the folder that its name says.
        ("extractTo", [folder]) if reads => {
            let archive = Zip::open(&string(path)?)?;
            let folder = string(folder)?;
            if !exists(&folder) {
                super::php("mkdir($folder, 0777, true)", vec![text(&folder)])?;
            }
            for entry in archive.names() {
                if entry.contains(['/', '\\']) || entry.starts_with('.') {
                    return Err("needs PHP (ZipArchive->extractTo() of an archive with folders)".into());
                }
                let content = archive.read(entry)?.ok_or("an entry of a ZIP file")?;
                super::php("file_put_contents($path, $content)", vec![text(&format!("{folder}/{entry}")), Text(content)])?;
            }
            Bool(true)
        }
        ("addFromString", [name @ Text(_), content @ Text(_)]) if is_open && *property(properties, "readonly") != Bool(true) => {
            // Of a file that was there, those that it has stay, and one of the same name gives its place to the new one.
            let mut entries = array_items(match entries {
                Null => {
                    let zip = Zip::open(&string(path)?)?;
                    let own = zip.names().map(|name| Ok(list![text(name), Text(zip.read(name)?.ok_or("an entry of a ZIP file")?)]));
                    make_list(own.collect::<Result<_>>()?)
                }
                entries => entries.clone(),
            });
            let mut same = None;
            for (at, (_, entry)) in entries.iter().enumerate() {
                if entry.get(&Int(0))? == *name {
                    same = Some(at);
                }
            }
            let entry = list![name.clone(), content.clone()];
            match same {
                Some(at) => entries[at].1 = entry,
                None => entries.push((Int(entries.len() as i64), entry)),
            }
            super::set_property(target, "numFiles", Int(entries.len() as i64));
            super::set_property(target, "entries", Array(entries));
            Bool(true)
        }
        ("close", []) if is_open => {
            if !reads {
                let mut added = Vec::new();
                for (_, entry) in array_items(entries.clone()) {
                    let (Text(name), Text(content)) = (entry.get(&Int(0))?, entry.get(&Int(1))?) else { return Err("an entry of a ZIP file".into()) };
                    added.push((name.to_vec(), content.to_vec()));
                }
                super::php("file_put_contents($path, $content)", vec![path.clone(), Text(zipped(&added)?)])?;
            }
            super::set_property(target, "path", Null);
            super::set_property(target, "numFiles", Int(0));
            Bool(true)
        }
        _ => return Err(format!("needs PHP (ZipArchive->{name}())").into()),
    };
    Ok(Some(value))
}

fn exists(path: &str) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// A new ZIP file with these entries, stored without compression, which any reader takes.
pub(super) fn zipped(entries: &[(Vec<u8>, Vec<u8>)]) -> Result<Vec<u8>> {
    let size = |bytes: &[u8]| u32::try_from(bytes.len()).map_err(|_| "a ZIP file that large");
    let (mut file, mut index) = (Vec::new(), Vec::new());
    for (name, content) in entries {
        let at = size(&file)?;
        // Version 2.0, names in UTF-8, stored, and 1 January 1980, the first day that the format has.
        let mut said = vec![20, 0, 0, 8, 0, 0, 0, 0, 33, 0];
        said.extend(super::crc32(content).to_le_bytes());
        said.extend([size(content)?.to_le_bytes(), size(content)?.to_le_bytes()].concat());
        said.extend(u16::try_from(name.len())?.to_le_bytes());
        said.extend([0, 0]);
        file.extend(b"PK\x03\x04");
        file.extend(&said);
        file.extend(name);
        file.extend(content);
        index.extend(b"PK\x01\x02\x14\0");
        index.extend(&said);
        index.extend([0; 10]);
        index.extend(at.to_le_bytes());
        index.extend(name);
    }
    let (at, count) = (size(&file)?, u16::try_from(entries.len())?.to_le_bytes());
    file.extend(&index);
    file.extend(b"PK\x05\x06\0\0\0\0");
    file.extend([count, count].concat());
    file.extend(size(&index)?.to_le_bytes());
    file.extend(at.to_le_bytes());
    file.extend([0, 0]);
    Ok(file)
}

/// The bits of a deflated stream, from the lowest of each byte.
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: usize) -> Option<usize> {
        let mut value = 0;
        for place in 0..count {
            let byte = self.bytes.get(self.at / 8)?;
            value |= usize::from(byte >> (self.at % 8) & 1) << place;
            self.at += 1;
        }
        Some(value)
    }

    fn symbol(&mut self, codes: &Codes) -> Option<usize> {
        let (mut code, mut first, mut index) = (0, 0, 0);
        for count in &codes.0[1..] {
            code |= self.take(1)?;
            if code < first + count {
                return codes.1.get(index + code - first).copied();
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

/// How many codes of Huffman there are of each length, and their symbols in order.
struct Codes([usize; 16], Vec<usize>);

impl Codes {
    fn new(lengths: &[usize]) -> Codes {
        let mut counts = [0; 16];
        lengths.iter().for_each(|&length| counts[length] += 1);
        counts[0] = 0;
        let symbols = (1..16).flat_map(|length| lengths.iter().enumerate().filter(move |(_, of)| **of == length).map(|(symbol, _)| symbol)).collect();
        Codes(counts, symbols)
    }
}

/// RFC 1951.
fn inflated(bytes: &[u8]) -> Option<Vec<u8>> {
    const LENGTHS: [usize; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
    const DISTANCES: [usize; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let mut bits = Bits { bytes, at: 0 };
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = bits.take(1)? == 1;
        let (letters, distances) = match bits.take(2)? {
            0 => {
                let start = bits.at.div_ceil(8);
                let size = usize::from(u16::from_le_bytes([*bytes.get(start)?, *bytes.get(start + 1)?]));
                out.extend(bytes.get(start + 4..start + 4 + size)?);
                bits.at = (start + 4 + size) * 8;
                if last {
                    return Some(out);
                }
                continue;
            }
            1 => {
                let lengths: Vec<usize> = (0..288).map(|symbol| match symbol { 0..=143 => 8, 144..=255 => 9, 256..=279 => 7, _ => 8 }).collect();
                (Codes::new(&lengths), Codes::new(&[5; 30]))
            }
            2 => {
                let (letters, distances, codes) = (bits.take(5)? + 257, bits.take(5)? + 1, bits.take(4)? + 4);
                let mut lengths = [0; 19];
                for place in &ORDER[..codes] {
                    lengths[*place] = bits.take(3)?;
                }
                let codes = Codes::new(&lengths);
                let mut lengths = Vec::new();
                while lengths.len() < letters + distances {
                    let (length, times) = match bits.symbol(&codes)? {
                        16 => (*lengths.last()?, 3 + bits.take(2)?),
                        17 => (0, 3 + bits.take(3)?),
                        18 => (0, 11 + bits.take(7)?),
                        length => (length, 1),
                    };
                    lengths.extend(std::iter::repeat_n(length, times));
                }
                (Codes::new(&lengths[..letters]), Codes::new(&lengths[letters..]))
            }
            _ => return None,
        };
        loop {
            match bits.symbol(&letters)? {
                letter @ 0..=255 => out.push(letter as u8),
                256 => break,
                symbol => {
                    let at = symbol - 257;
                    // 258 bytes have a code of their own, without more bits.
                    let more = if at < 8 || at == 28 { 0 } else { at / 4 - 1 };
                    let length = LENGTHS.get(at)? + bits.take(more)?;
                    let at = bits.symbol(&distances)?;
                    let distance = DISTANCES.get(at)? + bits.take(if at < 4 { 0 } else { at / 2 - 1 })?;
                    let from = out.len().checked_sub(distance)?;
                    for place in from..from + length {
                        out.push(out[place]);
                    }
                }
            }
        }
        if last {
            return Some(out);
        }
    }
}
