// The PDF files that a test makes with FPDF to give them to the application, and the pages that FPDI counts in one. The
// parts are those of FPDF 1.9 in its order; the streams are kept without compression, which a reader doesn't notice.
// Compiled inside backend.rs, with the application's data or without it.

use super::answers::property;
use super::*;

const FPDF: &str = "FPDF";
const FPDI: &str = "setasign\\Fpdi\\Fpdi";
const READER: &str = "setasign\\Fpdi\\PdfParser\\StreamReader";
const CROSS: &str = "setasign\\Fpdi\\PdfParser\\CrossReference\\CrossReferenceException";

/// What a character of Windows-1252 is in Unicode, as the fonts of FPDF say it: ranges, then characters.
const RANGES: [(u8, u8, u16); 6] = [(0, 127, 0), (134, 135, 8224), (145, 146, 8216), (147, 148, 8220), (150, 151, 8211), (160, 255, 160)];
const LETTERS: [(u8, u16); 19] = [
    (128, 8364), (130, 8218), (131, 402), (132, 8222), (133, 8230), (136, 710), (137, 8240), (138, 352), (139, 8249), (140, 338), (142, 381), (149, 8226), (152, 732), (153, 8482), (154, 353), (155, 8250), (156, 339), (158, 382),
    (159, 376),
];

#[derive(Clone, Default)]
struct Page {
    written: Vec<u8>,
    /// Its width and height, when they aren't those of the document.
    size: Option<(f64, f64)>,
}

/// A document in the making. Lengths are in the unit of the test, `scale` points each.
#[derive(Clone)]
struct Document {
    scale: f64,
    portrait: bool,
    size: (f64, f64),
    /// Of the page that is being written.
    current: (bool, (f64, f64)),
    wide: f64,
    high: f64,
    at: (f64, f64),
    last_height: f64,
    pages: Vec<Page>,
    /// The names of its fonts, in their order.
    fonts: Vec<&'static str>,
    /// The place of its font and its size in points.
    font: Option<(usize, f64)>,
    closed: Option<Vec<u8>>,
}

thread_local! {
    static DOCUMENTS: RefCell<Vec<Document>> = const { RefCell::new(Vec::new()) };
}

fn refused(message: &str) -> Box<dyn std::error::Error> {
    failure("Exception", &format!("FPDF error: {message}"), 0)
}

fn failure(class: &str, message: &str, code: i64) -> Box<dyn std::error::Error> {
    let made = object(class, vec![("message".into(), text(message)), ("code".into(), Int(code)), ("previous".into(), Null)]);
    language::thrown(&made).unwrap_or_else(|error| error)
}

fn float(value: &Value) -> Result<f64> {
    match value {
        Int(number) => Ok(*number as f64),
        Float(number) => Ok(*number),
        _ => Err(format!("needs PHP (a length {} of a PDF)", shown(value)).into()),
    }
}

/// The width and the height of a page, the longer one last.
fn size_of(size: &Value, scale: f64) -> Result<(f64, f64)> {
    if let Array(both) = size {
        let [(_, wide), (_, high)] = both.as_slice() else { return Err("needs PHP (the size of a PDF)".into()) };
        let (wide, high) = (float(wide)?, float(high)?);
        return Ok(if wide > high { (high, wide) } else { (wide, high) });
    }
    let (wide, high) = match string(size)?.to_lowercase().as_str() {
        "a3" => (841.89, 1190.55),
        "a4" => (595.28, 841.89),
        "a5" => (420.94, 595.28),
        "letter" => (612.0, 792.0),
        "legal" => (612.0, 1008.0),
        other => return Err(refused(&format!("Unknown page size: {other}"))),
    };
    Ok((wide / scale, high / scale))
}

fn document(args: &[Value]) -> Result<Document> {
    let word = |at: usize, usual: &str| args.get(at).map_or(Ok(usual.to_owned()), string);
    let unit = word(1, "mm")?;
    let scale = match unit.as_str() {
        "pt" => 1.0,
        "mm" => 72.0 / 25.4,
        "cm" => 72.0 / 2.54,
        "in" => 72.0,
        _ => return Err(refused(&format!("Incorrect unit: {unit}"))),
    };
    let size = size_of(args.get(2).unwrap_or(&text("A4")), scale)?;
    let orientation = word(0, "P")?.to_lowercase();
    let portrait = match orientation.as_str() {
        "p" | "portrait" => true,
        "l" | "landscape" => false,
        _ => return Err(refused(&format!("Incorrect orientation: {orientation}"))),
    };
    let (wide, high) = if portrait { size } else { (size.1, size.0) };
    Ok(Document { scale, portrait, size, current: (portrait, size), wide, high, at: (0.0, 0.0), last_height: 0.0, pages: Vec::new(), fonts: Vec::new(), font: None, closed: None })
}

impl Document {
    fn margin(&self) -> f64 {
        28.35 / self.scale
    }

    fn write(&mut self, line: &[u8]) -> Result<()> {
        if self.closed.is_some() {
            return Err(refused("The document is closed"));
        }
        let page = self.pages.last_mut().ok_or_else(|| refused("No page has been added yet"))?;
        page.written.extend(line);
        page.written.push(b'\n');
        Ok(())
    }

    fn write_font(&mut self) -> Result<()> {
        match self.font {
            Some((at, size)) if !self.pages.is_empty() => self.write(format!("BT /F{} {size:.2} Tf ET", at + 1).as_bytes()),
            _ => Ok(()),
        }
    }

    fn add_page(&mut self, portrait: bool, size: (f64, f64)) -> Result<()> {
        if self.closed.is_some() {
            return Err(refused("The document is closed"));
        }
        if self.current != (portrait, size) {
            (self.wide, self.high) = if portrait { size } else { (size.1, size.0) };
            self.current = (portrait, size);
        }
        let own = (portrait, size) != (self.portrait, self.size);
        self.pages.push(Page { written: Vec::new(), size: own.then_some((self.wide * self.scale, self.high * self.scale)) });
        self.at = (self.margin(), self.margin());
        self.write(b"2 J")?;
        self.write(b"0.57 w")?;
        self.write_font()
    }

    fn set_font(&mut self, family: &str, style: &str, size: f64) -> Result<()> {
        let mut letters: Vec<char> = style.to_uppercase().chars().collect();
        letters.sort_unstable();
        let style: String = letters.into_iter().collect();
        let name = match (family.to_lowercase().as_str(), style.as_str()) {
            ("helvetica" | "arial", "") => "Helvetica",
            ("helvetica" | "arial", "B") => "Helvetica-Bold",
            ("helvetica" | "arial", "I") => "Helvetica-Oblique",
            ("helvetica" | "arial", "BI") => "Helvetica-BoldOblique",
            ("times", "") => "Times-Roman",
            ("times", "B") => "Times-Bold",
            ("times", "I") => "Times-Italic",
            ("times", "BI") => "Times-BoldItalic",
            ("courier", "") => "Courier",
            ("courier", "B") => "Courier-Bold",
            ("courier", "I") => "Courier-Oblique",
            ("courier", "BI") => "Courier-BoldOblique",
            (family, style) => return Err(format!("needs PHP (the font {family} {style} of a PDF)").into()),
        };
        let at = self.fonts.iter().position(|font| *font == name).unwrap_or_else(|| {
            self.fonts.push(name);
            self.fonts.len() - 1
        });
        let size = if size == 0.0 { self.font.map_or(12.0, |(_, size)| size) } else { size };
        // It asks by the name that it was given, and none of its fonts has this one.
        if self.font != Some((at, size)) || family.eq_ignore_ascii_case("arial") {
            self.font = Some((at, size));
            self.write_font()?;
        }
        Ok(())
    }

    fn cell(&mut self, wide: f64, high: f64, words: &[u8], line: i64) -> Result<()> {
        // Two margins are left at the end of a page; the next one begins when the cell doesn't fit.
        if !self.pages.is_empty() && self.at.1 + high > self.high - 2.0 * self.margin() {
            let left = self.at.0;
            let (portrait, size) = self.current;
            self.add_page(portrait, size)?;
            self.at.0 = left;
        }
        let wide = if wide == 0.0 { self.wide - self.margin() - self.at.0 } else { wide };
        if !words.is_empty() {
            let (_, size) = self.font.ok_or_else(|| refused("No font has been set"))?;
            let left = (self.at.0 + self.margin() / 10.0) * self.scale;
            let up = (self.high - (self.at.1 + 0.5 * high + 0.3 * size / self.scale)) * self.scale;
            let mut said = format!("BT {left:.2} {up:.2} Td (").into_bytes();
            said.extend(escaped(words));
            said.extend(b") Tj ET");
            self.write(&said)?;
        }
        self.last_height = high;
        if line > 0 {
            self.at.1 += high;
            if line == 1 {
                self.at.0 = self.margin();
            }
        } else {
            self.at.0 += wide;
        }
        Ok(())
    }

    /// The whole file: closing it a second time gives the same one.
    fn output(&mut self) -> Result<Vec<u8>> {
        if let Some(file) = &self.closed {
            return Ok(file.clone());
        }
        if self.pages.is_empty() {
            self.add_page(self.portrait, self.size)?;
        }
        let mut file = b"%PDF-1.3\n".to_vec();
        let mut places = Vec::new();
        let count = self.pages.len();
        let mut put = |number: usize, content: &[u8]| {
            places.push((number, file.len()));
            file.extend(format!("{number} 0 obj\n").as_bytes());
            file.extend(content);
            file.extend(b"\nendobj\n");
        };
        // Number 1 is the list of pages and number 2 what they share; each page has its own and its text.
        for (at, page) in self.pages.iter().enumerate() {
            let size = page.size.map_or(String::new(), |(wide, high)| format!("/MediaBox [0 0 {wide:.2} {high:.2}]\n"));
            put(3 + 2 * at, format!("<</Type /Page\n/Parent 1 0 R\n{size}/Resources 2 0 R\n/Contents {} 0 R>>", 4 + 2 * at).as_bytes());
            put(4 + 2 * at, &stream(&page.written));
        }
        let pages: String = (0..count).map(|at| format!("{} 0 R ", 3 + 2 * at)).collect();
        let (wide, high) = if self.portrait { self.size } else { (self.size.1, self.size.0) };
        put(1, format!("<</Type /Pages\n/Kids [{pages}]\n/Count {count}\n/MediaBox [0 0 {:.2} {:.2}]\n>>", wide * self.scale, high * self.scale).as_bytes());
        let mut next = 3 + 2 * count;
        if !self.fonts.is_empty() {
            put(next, &stream(&letters()));
        }
        let shared = next;
        let mut fonts = String::new();
        for (at, name) in self.fonts.iter().enumerate() {
            next += 1;
            put(next, format!("<</Type /Font\n/BaseFont /{name}\n/Subtype /Type1\n/Encoding /WinAnsiEncoding\n/ToUnicode {shared} 0 R\n>>").as_bytes());
            fonts += &format!("/F{} {next} 0 R\n", at + 1);
        }
        put(2, format!("<<\n/ProcSet [/PDF /Text /ImageB /ImageC /ImageI]\n/Font <<\n{fonts}>>\n/XObject <<\n>>\n>>").as_bytes());
        let info = if self.fonts.is_empty() { next } else { next + 1 };
        let day = bytes_of(&language::of_values("date", &[text("YmdHisO")])?.ok_or("the date of a PDF")?)?;
        let day = String::from_utf8(day)?;
        let (day, minutes) = day.split_at(day.len() - 2);
        put(info, format!("<<\n/Producer (FPDF 1.9)\n/CreationDate (D:{day}'{minutes}')\n>>").as_bytes());
        put(info + 1, b"<<\n/Type /Catalog\n/Pages 1 0 R\n>>");
        let table = file.len();
        places.sort_unstable();
        let places: String = places.iter().map(|(_, place)| format!("{place:010} 00000 n \n")).collect();
        let size = info + 2;
        file.extend(format!("xref\n0 {size}\n0000000000 65535 f \n{places}trailer\n<<\n/Size {size}\n/Root {} 0 R\n/Info {info} 0 R\n>>\nstartxref\n{table}\n%%EOF\n", info + 1).as_bytes());
        self.closed = Some(file.clone());
        Ok(file)
    }
}

fn stream(content: &[u8]) -> Vec<u8> {
    [format!("<</Length {}>>\nstream\n", content.len()).as_bytes(), content, b"\nendstream"].concat()
}

fn escaped(words: &[u8]) -> Vec<u8> {
    let mut all = Vec::with_capacity(words.len());
    for letter in words {
        match letter {
            b'\\' | b'(' | b')' => all.extend([b'\\', *letter]),
            b'\r' => all.extend(b"\\r"),
            _ => all.push(*letter),
        }
    }
    all
}

/// The map from the letters of a font to Unicode.
fn letters() -> Vec<u8> {
    let ranges: Vec<String> = RANGES.iter().map(|(from, to, first)| format!("<{from:02X}> <{to:02X}> <{first:04X}>\n")).collect();
    let letters: Vec<String> = LETTERS.iter().map(|(letter, unicode)| format!("<{letter:02X}> <{unicode:04X}>\n")).collect();
    format!(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo\n<</Registry (Adobe)\n/Ordering (UCS)\n/Supplement 0\n>> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n{} beginbfrange\n{}endbfrange\n{} beginbfchar\n{}endbfchar\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend",
        ranges.len(),
        ranges.concat(),
        letters.len(),
        letters.concat()
    )
    .into_bytes()
}

pub(super) fn construct(class: &str, args: &[Value]) -> Result<Option<Value>> {
    let class = class.trim_start_matches('\\');
    let made = match (class, args) {
        (FPDF | FPDI, [] | [_] | [_, _] | [_, _, _]) => document(args)?,
        _ => return Ok(None),
    };
    Ok(Some(DOCUMENTS.with_borrow_mut(|documents| {
        documents.push(made);
        object(class, vec![("index".into(), Int(documents.len() as i64 - 1))])
    })))
}

pub(super) fn static_call_of(class: &str, name: &str, args: &[Value]) -> Option<Value> {
    match (class.trim_start_matches('\\'), name, args) {
        (READER, "createByString", [Text(_)]) => Some(object(READER, vec![("content".into(), args[0].clone())])),
        _ => None,
    }
}

pub(super) fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    if !matches!(class.as_str(), FPDF | FPDI) {
        return Ok(None);
    }
    let Int(index) = *property(&properties, "index") else { return Ok(None) };
    if (class.as_str(), name) == (FPDI, "setSourceFile") {
        let [source] = args else { return Ok(None) };
        let file = match plain_object(source) {
            Some((class, properties)) if class == READER => bytes_of(property(&properties, "content"))?,
            _ => std::fs::read(string(source)?).map_err(|error| format!("needs PHP (a PDF that can't be read: {error})"))?,
        };
        return page_count(&file).map(|count| Some(Int(count)));
    }
    DOCUMENTS.with_borrow_mut(|documents| of_document(&mut documents[index as usize], name, args)).map(Some)
}

fn of_document(document: &mut Document, name: &str, args: &[Value]) -> Result<Value> {
    let unknown = || Err(format!("needs PHP (->{name}() of a PDF, or an argument of it)").into());
    match (name, args) {
        ("AddPage", args) if args.len() <= 2 => {
            let portrait = match args.first() {
                None => document.portrait,
                Some(given) => match string(given)?.chars().next().map(|letter| letter.to_ascii_uppercase()) {
                    None => document.portrait,
                    Some('P') => true,
                    Some('L') => false,
                    Some(_) => return unknown(),
                },
            };
            let size = match args.get(1) {
                None => document.size,
                Some(Text(size)) if size.is_empty() => document.size,
                Some(size) => size_of(size, document.scale)?,
            };
            document.add_page(portrait, size)?;
        }
        ("SetFont", [family, rest @ ..]) if rest.len() <= 2 => {
            let style = rest.first().map_or(Ok(String::new()), string)?;
            document.set_font(&string(family)?, &style, rest.get(1).map_or(Ok(0.0), float)?)?;
        }
        ("Cell", [wide, rest @ ..]) if rest.len() <= 5 => {
            // A frame around it and another side need the lengths of its letters.
            let plain = matches!(rest.get(2), None | Some(Int(0))) && rest.get(4).is_none_or(|side| matches!(side, Text(side) if matches!(side.as_slice(), b"" | b"L")));
            if !plain {
                return unknown();
            }
            let words = rest.get(1).map_or(Ok(Vec::new()), bytes_of)?;
            let line = rest.get(3).map_or(Ok(0), int_of)?;
            document.cell(float(wide)?, rest.first().map_or(Ok(0.0), float)?, &words, line)?;
        }
        ("Ln", args) if args.len() <= 1 => {
            document.at.0 = document.margin();
            document.at.1 += match args {
                [Null] | [] => document.last_height,
                [high, ..] => float(high)?,
            };
        }
        // Its streams never are compressed here.
        ("SetCompression", [Bool(_)]) => {}
        ("PageNo", []) => return Ok(Int(document.pages.len() as i64)),
        ("Output", [kind, rest @ ..]) => {
            return match (string(kind)?.as_str(), rest) {
                ("S" | "s", _) => Ok(Text(document.output()?)),
                ("F" | "f", [path]) => {
                    let path = string(path)?;
                    let file = document.output()?;
                    if !std::path::Path::new(&path).parent().is_some_and(|folder| folder.as_os_str().is_empty() || folder.is_dir()) {
                        return Err(refused(&format!("Unable to create output file: {path}")));
                    }
                    super::write_file(&text(&path), &file, "->Output()")?;
                    Ok(text(""))
                }
                _ => unknown(),
            };
        }
        _ => return unknown(),
    }
    Ok(Null)
}

// --- The pages of a file ------------------------------------------------------------

/// What FPDI's own parser counts: it follows the table of the file to its list of pages, and refuses a newer table.
fn page_count(file: &[u8]) -> Result<i64> {
    let other = |what: &str| -> Box<dyn std::error::Error> { format!("needs PHP (the pages of a PDF: {what})").into() };
    if !file.starts_with(b"%PDF-") {
        return Err(other("it has something before its version"));
    }
    let tail = file.len().saturating_sub(5500);
    let Some(at) = last(&file[tail..], b"startxref") else {
        return Err(failure(CROSS, "Unable to find pointer to xref table", 0x0107));
    };
    let (start, _) = number(&file[tail + at + 9..]).ok_or_else(|| other("no number after startxref"))?;
    let mut places: HashMap<usize, usize> = HashMap::new();
    let (mut next, mut seen, mut root) = (Some(start), Vec::new(), None);
    while let Some(start) = next {
        if seen.contains(&start) || start >= file.len() {
            return Err(other("where its table is"));
        }
        seen.push(start);
        let table = file[start..].trim_ascii_start();
        let Some(mut rest) = table.strip_prefix(b"xref") else {
            let dictionary = object_at(file, start, None).ok_or_else(|| other("its table"))?;
            return Err(if name_of(dictionary, "Type") == Some(b"XRef") && value_of(dictionary, "Encrypt").is_none() {
                failure(
                    CROSS,
                    "This PDF document probably uses a compression technique which is not supported by the free parser shipped with FPDI. (See https://www.setasign.com/fpdi-pdf-parser for more details)",
                    0x010B,
                )
            } else {
                other("its table")
            });
        };
        let trailer = loop {
            rest = rest.trim_ascii_start();
            if let Some(trailer) = rest.strip_prefix(b"trailer") {
                break trailer;
            }
            let (first, after) = number(rest).ok_or_else(|| other("its table"))?;
            let (count, after) = number(after).ok_or_else(|| other("its table"))?;
            rest = after;
            for number_of in first..first + count {
                let (place, after) = number(rest).ok_or_else(|| other("its table"))?;
                let (_, after) = number(after).ok_or_else(|| other("its table"))?;
                let after = after.trim_ascii_start();
                match after.first() {
                    Some(b'n') => {
                        places.entry(number_of).or_insert(place);
                    }
                    Some(b'f') => {
                        places.entry(number_of).or_insert(usize::MAX);
                    }
                    _ => return Err(other("its table")),
                }
                rest = &after[1..];
            }
        };
        let trailer = dictionary(trailer).ok_or_else(|| other("its trailer"))?;
        if value_of(trailer, "Encrypt").is_some() {
            return Err(failure(CROSS, "This PDF document is encrypted and cannot be processed with FPDI.", 0x010C));
        }
        if root.is_none() {
            root = Some(value_of(trailer, "Root").and_then(reference).ok_or_else(|| other("its catalog"))?);
        }
        next = value_of(trailer, "Prev").and_then(number).map(|(previous, _)| previous);
    }
    let read = |wanted: usize| places.get(&wanted).and_then(|place| object_at(file, *place, Some(wanted)));
    let catalog = root.and_then(read).ok_or_else(|| other("its catalog"))?;
    let pages = value_of(catalog, "Pages").and_then(reference).and_then(read).ok_or_else(|| other("its list of pages"))?;
    let count = value_of(pages, "Count").filter(|count| reference(count).is_none()).and_then(number).ok_or_else(|| other("their count"))?;
    Ok(count.0 as i64)
}

fn last(file: &[u8], word: &[u8]) -> Option<usize> {
    file.windows(word.len()).rposition(|part| part == word)
}

/// A whole number at the beginning, and what follows it.
fn number(written: &[u8]) -> Option<(usize, &[u8])> {
    let written = written.trim_ascii_start();
    let digits = written.iter().take_while(|letter| letter.is_ascii_digit()).count();
    Some((std::str::from_utf8(&written[..digits]).ok()?.parse().ok()?, &written[digits..]))
}

/// The number of `12 0 R`.
fn reference(written: &[u8]) -> Option<usize> {
    let (wanted, rest) = number(written)?;
    let (_, rest) = number(rest)?;
    rest.trim_ascii_start().starts_with(b"R").then_some(wanted)
}

/// The dictionary of the object that is at a place, if it is the one that is looked for.
fn object_at(file: &[u8], place: usize, wanted: Option<usize>) -> Option<&[u8]> {
    let (found, rest) = number(file.get(place..)?)?;
    let (_, rest) = number(rest)?;
    let rest = rest.trim_ascii_start().strip_prefix(b"obj")?;
    wanted.is_none_or(|wanted| wanted == found).then(|| dictionary(rest)).flatten()
}

/// What is between `<<` and its `>>`.
fn dictionary(written: &[u8]) -> Option<&[u8]> {
    let inside = written.trim_ascii_start().strip_prefix(b"<<")?;
    let mut at = 0;
    while !inside[at..].starts_with(b">>") {
        at += item(&inside[at..])?;
    }
    Some(&inside[..at])
}

/// The length of the next thing: a name, a text, a list, a dictionary, a space or another letter.
fn item(written: &[u8]) -> Option<usize> {
    Some(match written.first()? {
        b'<' if written.starts_with(b"<<") => 4 + dictionary(written)?.len(),
        b'<' => 1 + written.iter().position(|letter| *letter == b'>')?,
        b'[' => {
            let mut at = 1;
            while *written.get(at)? != b']' {
                at += item(&written[at..])?;
            }
            at + 1
        }
        b'(' => {
            let (mut at, mut open) = (1, 1);
            while open > 0 {
                match written.get(at)? {
                    b'\\' => at += 1,
                    b'(' => open += 1,
                    b')' => open -= 1,
                    _ => {}
                }
                at += 1;
            }
            at
        }
        b'/' => 1 + written[1..].iter().take_while(|letter| !letter.is_ascii_whitespace() && !b"/<>[]()%{}".contains(letter)).count(),
        // A comment could hide anything.
        b'%' => return None,
        _ => 1,
    })
}

/// What a dictionary has for a name, up to its end.
fn value_of<'a>(dictionary: &'a [u8], wanted: &str) -> Option<&'a [u8]> {
    let (mut at, mut key) = (0, true);
    while at < dictionary.len() {
        let long = item(&dictionary[at..])?;
        let found = &dictionary[at..at + long];
        if found.starts_with(b"/") {
            if key && &found[1..] == wanted.as_bytes() {
                return Some(dictionary[at + long..].trim_ascii_start());
            }
            // A name after a name is its value.
            key = !key;
        } else if !found.trim_ascii().is_empty() {
            key = true;
        }
        at += long;
    }
    None
}

fn name_of<'a>(dictionary: &'a [u8], wanted: &str) -> Option<&'a [u8]> {
    let value = value_of(dictionary, wanted)?;
    value.starts_with(b"/").then(|| &value[1..item(value).unwrap_or(1)])
}
