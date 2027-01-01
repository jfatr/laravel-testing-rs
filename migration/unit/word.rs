// The documents of Word that a test makes with PHPWord to give the application a template, and the variables that it
// reads from one. The parts of the file that hold what the test wrote are those that PHPWord 1 writes; the theme, the
// fonts and the other parts that never change are left out. Compiled inside backend.rs, with the application's data or
// without it.

use super::answers::{list_of, property, property_of};

const DOCUMENT: &str = "PhpOffice\\PhpWord\\PhpWord";
const WRITER: &str = "PhpOffice\\PhpWord\\Writer\\Word2007";
const SECTION: &str = "PhpOffice\\PhpWord\\Element\\Section";
const HEADER: &str = "PhpOffice\\PhpWord\\Element\\Header";
const FOOTER: &str = "PhpOffice\\PhpWord\\Element\\Footer";
const WORDS: &str = "PhpOffice\\PhpWord\\Element\\Text";
const RUN: &str = "PhpOffice\\PhpWord\\Element\\TextRun";
const BREAK: &str = "PhpOffice\\PhpWord\\Element\\TextBreak";
const TABLE: &str = "PhpOffice\\PhpWord\\Element\\Table";
const ROW: &str = "PhpOffice\\PhpWord\\Element\\Row";
const CELL: &str = "PhpOffice\\PhpWord\\Element\\Cell";
const IMAGE: &str = "PhpOffice\\PhpWord\\Element\\Image";
const INFO: &str = "PhpOffice\\PhpWord\\Metadata\\DocInfo";
const TEMPLATE: &str = "PhpOffice\\PhpWord\\TemplateProcessor";

const START: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const NAMES: &str = "xmlns:ve=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\" xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:w10=\"urn:schemas-microsoft-com:office:word\" xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:wne=\"http://schemas.microsoft.com/office/word/2006/wordml\"";
const KINDS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPES: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";
/// An A4 page, as a section without a style has it.
const PAGE: &str = "<w:pgSz w:orient=\"portrait\" w:w=\"11905.511811023622\" w:h=\"16837.79527559055\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/><w:cols w:num=\"1\" w:space=\"720\"/>";

fn is(class: &str, of: &str) -> bool {
    class.trim_start_matches('\\') == of
}

fn within(value: &Value, name: &str) -> Vec<Value> {
    if let Array(items) = property_of(value, name) { items.into_iter().map(|(_, item)| item).collect() } else { Vec::new() }
}

/// A new element at the end of a list of another one.
fn added(to: &Value, name: &str, class: &str, properties: Vec<(&str, Value)>) -> Value {
    let made = object(class, properties.into_iter().map(|(name, value)| (name.to_owned(), value)).collect());
    let items = within(to, name).into_iter().chain([made.clone()]);
    super::set_property(to, name, list_of(items));
    made
}

fn unknown(class: &str, name: &str) -> Box<dyn std::error::Error> {
    format!("needs PHP (->{name}() of {class}, or a style of it)").into()
}

pub(super) fn construct(class: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(match args {
        [] if is(class, DOCUMENT) => {
            let info = object(INFO, vec![("created".into(), super::php("date('c')", Vec::new())?)]);
            Some(object(DOCUMENT, vec![("sections".into(), Array(Vec::new())), ("info".into(), info)]))
        }
        [path] if is(class, TEMPLATE) => {
            let variables = variables(&string(path)?)?;
            Some(object(TEMPLATE, vec![("variables".into(), variables)]))
        }
        _ => None,
    })
}

pub(super) fn static_call_of(class: &str, name: &str, args: &[Value]) -> Option<Value> {
    match (class.trim_start_matches('\\'), name, args) {
        ("PhpOffice\\PhpWord\\IOFactory", "createWriter", [document, format @ ..]) if matches!(format, [] | [Text(_)]) => {
            let word = !matches!(format, [Text(format)] if format.as_slice() != b"Word2007");
            word.then(|| object(WRITER, vec![("document".into(), document.clone())]))
        }
        // Where PHPWord keeps its own copy of a file while it works, which nothing here makes.
        ("PhpOffice\\PhpWord\\Settings", "setTempDir", [Text(_)]) => Some(Null),
        _ => None,
    }
}

pub(super) fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    let of = |name: &str| property(&properties, name).clone();
    let list = || Array(Vec::new());
    Ok(Some(match (class.as_str(), name, args) {
        (DOCUMENT, "addSection", []) => added(target, "sections", SECTION, vec![("elements", list()), ("headers", list()), ("footers", list())]),
        (DOCUMENT, "getDocInfo", []) => of("info"),
        (INFO, "setTitle" | "setCreator" | "setSubject" | "setDescription" | "setKeywords" | "setCategory", [value]) => {
            super::set_property(target, &name[3..].to_lowercase(), text(&string(value)?));
            target.clone()
        }
        (INFO, "getTitle" | "getCreator" | "getSubject" | "getDescription" | "getKeywords" | "getCategory", []) => {
            text(&string(&of(&name[3..].to_lowercase()))?)
        }
        (DOCUMENT, "save", [path]) => {
            save(target, path)?;
            Bool(true)
        }
        (DOCUMENT, "save", [path, Text(format)]) if format.as_slice() == b"Word2007" => {
            save(target, path)?;
            Bool(true)
        }
        (WRITER, "save", [path]) => {
            save(&of("document"), path)?;
            Null
        }
        (SECTION, "addHeader", []) => added(target, "headers", HEADER, vec![("elements", list())]),
        (SECTION, "addFooter", []) => added(target, "footers", FOOTER, vec![("elements", list())]),
        (SECTION | HEADER | FOOTER | CELL | RUN, "addText", [words]) => added(target, "elements", WORDS, vec![("text", text(&string(words)?))]),
        // One in a header is listed in another part of the file.
        (SECTION, "addImage", [path @ Text(_), style @ ..]) if matches!(style, [] | [Array(_)]) => {
            let source = string(path)?;
            let size = super::images::image_size(&std::fs::read(&source).map_err(|_| unknown(&class, name))?)?;
            let extension = match size {
                Bool(_) => return Err(unknown(&class, name)),
                _ if size.get(&Int(2))? == Int(2) => "jpg",
                _ => "png",
            };
            let (own_width, own_height) = (size.get(&Int(0))?, size.get(&Int(1))?);
            let (mut width, mut height) = (Null, Null);
            if let [Array(style)] = style {
                for (key, value) in style {
                    match (key, value) {
                        (Text(key), Int(1..)) if key.as_slice() == b"width" => width = value.clone(),
                        (Text(key), Int(1..)) if key.as_slice() == b"height" => height = value.clone(),
                        _ => return Err(unknown(&class, name)),
                    }
                }
            }
            // The side that the test doesn't say keeps the shape of the picture.
            let scaled = |own: &Value, side: &Value, of: &Value| super::php("$own * ($side / $of)", vec![own.clone(), side.clone(), of.clone()]);
            let (width, height) = match (&width, &height) {
                (Null, Null) => (own_width, own_height),
                (_, Null) => (width.clone(), scaled(&own_height, &width, &own_width)?),
                (Null, _) => (scaled(&own_width, &height, &own_height)?, height),
                _ => (width, height),
            };
            added(target, "elements", IMAGE, vec![("source", path.clone()), ("extension", text(extension)), ("width", width), ("height", height)])
        }
        (SECTION | HEADER | FOOTER | CELL, "addTextRun", []) => added(target, "elements", RUN, vec![("elements", list())]),
        (SECTION | HEADER | FOOTER | CELL, "addTable", []) => added(target, "elements", TABLE, vec![("rows", list())]),
        (SECTION | HEADER | FOOTER | CELL, "addTextBreak", [] | [Int(_)]) => {
            for _ in 0..if let [Int(count)] = args { *count } else { 1 } {
                added(target, "elements", BREAK, Vec::new());
            }
            Null
        }
        (TABLE, "addRow", []) => added(target, "rows", ROW, vec![("cells", list())]),
        (TABLE, "addCell", _) => {
            let row = within(target, "rows").pop().ok_or("needs PHP (a cell of a table without rows)")?;
            return method(&row, name, args);
        }
        (ROW, "addCell", [] | [Int(_) | Null] | [Int(_) | Null, Array(_)]) => {
            let mut span = Null;
            if let [_, Array(style)] = args {
                for (key, value) in style {
                    match (key, value) {
                        (Text(key), Int(_)) if key.as_slice() == b"gridSpan" => span = value.clone(),
                        _ => return Err(unknown(&class, name)),
                    }
                }
            }
            added(target, "cells", CELL, vec![("elements", list()), ("width", args.first().cloned().unwrap_or(Null)), ("span", span)])
        }
        (WORDS, "getText", []) => of("text"),
        (TEMPLATE, "getVariables", []) => of("variables"),
        (DOCUMENT | WRITER | SECTION | HEADER | FOOTER | WORDS | RUN | BREAK | TABLE | ROW | CELL | TEMPLATE | IMAGE | INFO, ..) => return Err(unknown(&class, name)),
        _ => return Ok(None),
    }))
}

// --- The file ----------------------------------------------------------------------

/// The parts of the document, in PHPWord's order.
fn save(document: &Value, path: &Value) -> Result<()> {
    let mut files: Vec<(String, String)> = Vec::new();
    let mut pictures: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let (mut types, mut relations, mut body) = (String::new(), String::new(), String::new());
    // The six first ones are of the parts that every document has.
    for (at, (kind, file)) in [("styles", "styles.xml"), ("numbering", "numbering.xml"), ("settings", "settings.xml")].into_iter().enumerate() {
        types += &format!("<Override PartName=\"/word/{file}\" ContentType=\"{TYPES}.{kind}+xml\"/>");
        relations += &format!("<Relationship Id=\"rId{}\" Type=\"{KINDS}/{kind}\" Target=\"{file}\"/>", at + 1);
    }
    let mut last = 6;
    let sections = within(document, "sections");
    // Each picture is once in the file, whatever the times that it is in the document.
    let (mut images, mut extensions): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    let mut defaults = String::new();
    for image in sections.iter().flat_map(|section| within(section, "elements")) {
        if !plain_object(&image).is_some_and(|(class, _)| class == IMAGE) {
            continue;
        }
        let (source, extension) = (string(&property_of(&image, "source"))?, string(&property_of(&image, "extension"))?);
        if images.contains(&source) {
            continue;
        }
        images.push(source.clone());
        last += 1;
        let file = format!("media/section_image{}.{extension}", images.len());
        relations += &format!("<Relationship Id=\"rId{last}\" Type=\"{KINDS}/image\" Target=\"{file}\"/>");
        pictures.push((format!("word/{file}").into_bytes(), std::fs::read(&source)?));
        if !extensions.contains(&extension) {
            let kind = if extension == "jpg" { "jpeg" } else { "png" };
            defaults += &format!("<Default Extension=\"{extension}\" ContentType=\"image/{kind}\"/>");
            extensions.push(extension);
        }
    }
    for (place, section) in sections.iter().enumerate() {
        let mut settings = String::from("<w:sectPr>");
        for (kind, tag) in [("header", "hdr"), ("footer", "ftr")] {
            for (at, part) in within(section, &format!("{kind}s")).iter().enumerate() {
                last += 1;
                let file = format!("{kind}{}.xml", place * 3 + at + 1);
                files.push((format!("word/{file}"), format!("{START}<w:{tag} {NAMES}>{}</w:{tag}>", content(part, &[])?)));
                types += &format!("<Override PartName=\"/word/{file}\" ContentType=\"{TYPES}.{kind}+xml\"/>");
                relations += &format!("<Relationship Id=\"rId{last}\" Type=\"{KINDS}/{kind}\" Target=\"{file}\"/>");
                settings += &format!("<w:{kind}Reference w:type=\"default\" r:id=\"rId{last}\"/>");
            }
        }
        settings += &format!("{PAGE}</w:sectPr>");
        body += &content(section, &images)?;
        body += &if place + 1 == sections.len() { settings } else { format!("<w:p><w:pPr>{settings}</w:pPr></w:p>") };
    }
    let body = if body.is_empty() { "<w:body/>".to_owned() } else { format!("<w:body>{body}</w:body>") };
    let xml = |name: &str, content: String| (name.to_owned(), START.to_owned() + &content);
    let word = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
    let package = "http://schemas.openxmlformats.org/package/2006";
    files.push(xml("[Content_Types].xml", format!("<Types xmlns=\"{package}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>{defaults}<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/><Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"{TYPES}.document.main+xml\"/>{types}</Types>")));
    files.push(xml("_rels/.rels", format!("<Relationships xmlns=\"{package}/relationships\"><Relationship Id=\"rId1\" Type=\"{package}/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/><Relationship Id=\"rId2\" Type=\"{KINDS}/extended-properties\" Target=\"docProps/app.xml\"/><Relationship Id=\"rId4\" Type=\"{KINDS}/officeDocument\" Target=\"word/document.xml\"/></Relationships>")));
    files.push(xml("word/_rels/document.xml.rels", format!("<Relationships xmlns=\"{package}/relationships\">{relations}</Relationships>")));
    files.push(xml("word/document.xml", format!("<w:document {NAMES}>{body}</w:document>")));
    files.push(xml("docProps/app.xml", "<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\" xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\"><Application>PHPWord</Application><Company></Company><Manager></Manager></Properties>".to_owned()));
    files.push(xml("docProps/core.xml", properties(&property_of(document, "info"))?));
    files.push(xml("word/styles.xml", format!("<w:styles {word}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Arial\" w:hAnsi=\"Arial\" w:eastAsia=\"Arial\" w:cs=\"Arial\"/><w:color w:val=\"000000\"/><w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/><w:lang w:val=\"en-US\"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style></w:styles>")));
    files.push(xml("word/numbering.xml", format!("<w:numbering {NAMES}/>")));
    files.push(xml("word/settings.xml", format!("<w:settings {word}><w:defaultTabStop w:val=\"708\"/><w:updateFields w:val=\"false\"/><w:zoom w:percent=\"100\"/></w:settings>")));
    let entries: Vec<(Vec<u8>, Vec<u8>)> = pictures.into_iter().chain(files.into_iter().map(|(name, content)| (name.into_bytes(), content.into_bytes()))).collect();
    super::php("file_put_contents($path, $content)", vec![path.clone(), Text(super::spreadsheets::zipped(&entries)?)])?;
    Ok(())
}

/// The title of the document and the rest that `getDocInfo()` keeps.
fn properties(info: &Value) -> Result<String> {
    let mut xml = String::from("<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:dcmitype=\"http://purl.org/dc/dcmitype/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">");
    for tag in ["dc:creator", "dc:title", "dc:description", "dc:subject", "cp:keywords", "cp:category", "cp:lastModifiedBy"] {
        let said = string(&property_of(info, &tag[3..]))?;
        let said = said.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\r', "&#13;");
        xml += &format!("<{tag}>{said}</{tag}>");
    }
    let created = string(&property_of(info, "created"))?;
    for tag in ["created", "modified"] {
        xml += &format!("<dcterms:{tag} xsi:type=\"dcterms:W3CDTF\">{created}</dcterms:{tag}>");
    }
    Ok(xml + "</cp:coreProperties>")
}

/// What a section, a header or a cell has inside. The pictures of the file are numbered after the six first parts.
fn content(container: &Value, images: &[String]) -> Result<String> {
    let mut xml = String::new();
    let mut last = String::new();
    for element in within(container, "elements") {
        let (class, _) = plain_object(&element).ok_or("an element of a document")?;
        xml += &match class.as_str() {
            WORDS => format!("<w:p><w:pPr/>{}</w:p>", words(&element)?),
            RUN => {
                let runs = within(&element, "elements").iter().map(words).collect::<Result<String>>()?;
                format!("<w:p><w:pPr/>{runs}</w:p>")
            }
            TABLE => table(&element)?,
            IMAGE => {
                let source = string(&property_of(&element, "source"))?;
                let at = images.iter().position(|image| *image == source).ok_or("a picture of a document")? + 7;
                let (width, height) = (string(&property_of(&element, "width"))?, string(&property_of(&element, "height"))?);
                format!("<w:p><w:pPr/><w:r><w:pict><v:shape type=\"#_x0000_t75\" stroked=\"f\" style=\"width:{width}pt; height:{height}pt; margin-left:0pt; margin-top:0pt; mso-position-horizontal:left; mso-position-vertical:top; mso-position-horizontal-relative:char; mso-position-vertical-relative:line;\"><w10:wrap type=\"inline\"/><v:imagedata r:id=\"rId{at}\" o:title=\"\"/></v:shape></w:pict></w:r></w:p>")
            }
            _ => "<w:p/>".to_owned(),
        };
        last = class;
    }
    // A cell ends with a paragraph.
    let is_cell = plain_object(container).is_some_and(|(class, _)| class == CELL);
    if is_cell && (last.is_empty() || last == TABLE) {
        xml += "<w:p/>";
    }
    Ok(xml)
}

/// A text as it is: PHPWord escapes nothing unless it is told to.
fn words(element: &Value) -> Result<String> {
    let (_, properties) = plain_object(element).ok_or("a text of a document")?;
    let words = string(property(&properties, "text"))?;
    if words.chars().any(|letter| letter < ' ' && !matches!(letter, '\t' | '\n' | '\r')) {
        return Err("needs PHP (a control character in a document of Word)".into());
    }
    Ok(format!("<w:r><w:rPr/><w:t xml:space=\"preserve\">{words}</w:t></w:r>"))
}

fn table(table: &Value) -> Result<String> {
    let rows: Vec<Vec<Value>> = within(table, "rows").iter().map(|row| within(row, "cells")).collect();
    // The columns are those of the first of the longest rows.
    let Some(count) = rows.iter().map(Vec::len).max() else { return Ok(String::new()) };
    let longest = rows.iter().find(|row| row.len() == count).ok_or("the rows of a table")?;
    let mut columns = String::new();
    for cell in longest {
        columns += &match property_of(cell, "width") {
            Null => "<w:gridCol/>".to_owned(),
            width => format!("<w:gridCol w:w=\"{}\" w:type=\"dxa\"/>", string(&width)?),
        };
    }
    let mut xml = if columns.is_empty() { "<w:tbl><w:tblGrid/>".to_owned() } else { format!("<w:tbl><w:tblGrid>{columns}</w:tblGrid>") };
    for row in &rows {
        if row.is_empty() {
            return Err("needs PHP (a row without cells of a document of Word)".into());
        }
        xml += "<w:tr><w:trPr/>";
        for cell in row {
            xml += "<w:tc><w:tcPr>";
            if let width @ Int(_) = property_of(cell, "width") {
                xml += &format!("<w:tcW w:w=\"{}\" w:type=\"dxa\"/>", string(&width)?);
            }
            if let span @ Int(_) = property_of(cell, "span") {
                xml += &format!("<w:gridSpan w:val=\"{}\"/>", string(&span)?);
            }
            xml += &format!("<w:noWrap/></w:tcPr>{}</w:tc>", content(cell, &[])?);
        }
        xml += "</w:tr>";
    }
    Ok(xml + "</w:tbl>")
}

// --- The variables of a template ---------------------------------------------------

/// The `${names}` of the document, and then of its headers and of its footers, each one once.
fn variables(path: &str) -> Result<Value> {
    let zip = super::spreadsheets::Zip::open(path)?;
    let mut parts = vec![zip.read("word/document.xml")?.ok_or("needs PHP (a document of Word without its text)")?];
    for kind in ["header", "footer"] {
        for at in 1.. {
            let Some(part) = zip.read(&format!("word/{kind}{at}.xml"))? else { break };
            parts.push(part);
        }
    }
    let mut names: Vec<Value> = Vec::new();
    for part in parts {
        let part = mended(std::str::from_utf8(&part).map_err(|_| "needs PHP (a document of Word that isn't UTF-8)")?);
        let mut rest = part.as_str();
        while let Some(at) = rest.find("${") {
            let inside = &rest[at + 2..];
            // The name is in one line.
            match inside.find('}') {
                Some(end) if !inside[..end].contains('\n') => {
                    let name = &inside[..end];
                    let number = name.parse::<i64>().ok().filter(|number| number.to_string() == name);
                    let name = number.map_or_else(|| text(name), Int);
                    if !names.contains(&name) {
                        names.push(name);
                    }
                    rest = &inside[end + 1..];
                }
                _ => rest = inside,
            }
        }
    }
    Ok(list_of(names))
}

/// The variables that Word wrote in pieces, `$</w:t>…<w:t>{name}`, without the tags in between.
fn mended(part: &str) -> String {
    let mut whole = String::new();
    let mut rest = part;
    while let Some(at) = rest.find('$') {
        whole += &rest[..at];
        let from = &rest[at..];
        let opens = match from[1..].find(['{', '$']) {
            Some(to) if from[1 + to..].starts_with('{') && (to == 0 || from[..1 + to].ends_with('>')) => Some(to + 2),
            _ => None,
        };
        let ends = opens.and_then(|start| from[start..].find(['}', '$']).filter(|to| from[start + to..].starts_with('}')).map(|to| start + to + 1));
        let Some(end) = ends else {
            whole.push('$');
            rest = &from[1..];
            continue;
        };
        let mut tag = false;
        for letter in from[..end].chars() {
            match letter {
                '<' => tag = true,
                '>' if tag => tag = false,
                _ if !tag => whole.push(letter),
                _ => {}
            }
        }
        rest = &from[end..];
    }
    whole + rest
}
