// The spreadsheets that a test writes for the application, or reads from it, with PhpSpreadsheet and FastExcel: values of
// cells and their places. Styles, drawings and the result of a formula need PHP. Compiled inside backend.rs.

use std::cell::RefCell;
use std::collections::BTreeMap;

use super::answers::property;
use super::spreadsheets::{Book, zipped};
use super::*;

const BOOK: &str = "PhpOffice\\PhpSpreadsheet\\Spreadsheet";
const SHEET: &str = "PhpOffice\\PhpSpreadsheet\\Worksheet\\Worksheet";
const CELL: &str = "PhpOffice\\PhpSpreadsheet\\Cell\\Cell";
const RICH: &str = "PhpOffice\\PhpSpreadsheet\\RichText\\RichText";
const READER: &str = "PhpOffice\\PhpSpreadsheet\\Reader\\Xlsx";
const WRITER: &str = "PhpOffice\\PhpSpreadsheet\\Writer\\Xlsx";
const FACTORY: &str = "PhpOffice\\PhpSpreadsheet\\IOFactory";
const COORDINATE: &str = "PhpOffice\\PhpSpreadsheet\\Cell\\Coordinate";
const SPOUT: &str = "OpenSpout\\Writer\\XLSX\\Writer";
const SPOUT_SHEET: &str = "OpenSpout\\Writer\\Common\\Entity\\Sheet";
const SPOUT_ROW: &str = "OpenSpout\\Common\\Entity\\Row";
const FAST: &str = "Rap2hpoutre\\FastExcel\\FastExcel";

/// The largest whole number that a spreadsheet keeps as one.
const FIFTEEN_NINES: f64 = 999_999_999_999_999.0;

#[derive(Clone, PartialEq)]
enum Kind {
    Plain,
    /// `=A1+B1`, which PHP would work out.
    Formula,
    /// A text with parts, whose value is an object.
    Rich,
}

#[derive(Clone)]
struct Cell {
    value: Value,
    kind: Kind,
    /// Whether its number has a format of its own, which changes how it is shown.
    styled: bool,
}

#[derive(Default)]
struct Page {
    title: String,
    /// By row and column, from 1.
    cells: BTreeMap<(usize, usize), Cell>,
    /// The last row and the last column that the file says something of, beside their cells.
    edge: (usize, usize),
}

#[derive(Default)]
struct Work {
    pages: Vec<usize>,
    active: usize,
}

thread_local! {
    static WORKS: RefCell<Vec<Work>> = const { RefCell::new(Vec::new()) };
    static PAGES: RefCell<Vec<Page>> = const { RefCell::new(Vec::new()) };
}

fn unknown(class: &str, name: &str) -> Box<dyn std::error::Error> {
    format!("needs PHP (->{name}() of {class})").into()
}

fn listed(items: Vec<Value>) -> Value {
    Array(items.into_iter().enumerate().map(|(at, item)| (Int(at as i64), item)).collect())
}

fn new_page(page: Page) -> usize {
    PAGES.with_borrow_mut(|pages| {
        pages.push(page);
        pages.len() - 1
    })
}

fn new_work(pages: Vec<Page>, active: usize) -> Value {
    let pages = pages.into_iter().map(new_page).collect();
    WORKS.with_borrow_mut(|works| {
        works.push(Work { pages, active });
        object(BOOK, vec![("index".into(), Int(works.len() as i64 - 1))])
    })
}

fn index_of(properties: &[(String, Value)], name: &str) -> Result<usize> {
    if let Int(index) = property(properties, name) { Ok(*index as usize) } else { Err("a spreadsheet".into()) }
}

fn sheet(page: usize) -> Value {
    object(SHEET, vec![("index".into(), Int(page as i64))])
}

fn page<T>(index: usize, read: impl FnOnce(&mut Page) -> T) -> T {
    PAGES.with_borrow_mut(|pages| read(&mut pages[index]))
}

fn work<T>(index: usize, read: impl FnOnce(&mut Work) -> T) -> T {
    WORKS.with_borrow_mut(|works| read(&mut works[index]))
}

/// The last row and the last column that a sheet may have: PhpSpreadsheet refuses any other.
const LAST: (usize, usize) = (1_048_576, 16_384);

/// `AB12`: its row and its column, from 1.
fn place(address: &Value) -> Result<(usize, usize)> {
    if let Array(both) = address {
        if let [(_, Int(column)), (_, Int(row))] = both.as_slice() {
            if (1..=LAST.1 as i64).contains(column) && (1..=LAST.0 as i64).contains(row) {
                return Ok((*row as usize, *column as usize));
            }
        }
        return Err(format!("needs PHP (the cell {})", shown(address)).into());
    }
    let written = string(address)?.to_ascii_uppercase().replace('$', "");
    let (letters, digits) = written.split_at(written.find(|letter: char| !letter.is_ascii_uppercase()).unwrap_or(written.len()));
    match (column_of(letters), digits.parse::<usize>()) {
        // `A01` is another cell than `A1` for it.
        (Some(column), Ok(row)) if column <= LAST.1 && (1..=LAST.0).contains(&row) && !digits.starts_with(['+', '0']) => Ok((row, column)),
        _ => Err(format!("needs PHP (the cell {written:?})").into()),
    }
}

fn column_of(letters: &str) -> Option<usize> {
    let fits = (1..=3).contains(&letters.len()) && letters.bytes().all(|letter| letter.is_ascii_uppercase());
    fits.then(|| letters.bytes().fold(0, |all, letter| all * 26 + usize::from(letter - b'A') + 1))
}

fn letters_of(mut column: usize) -> String {
    let mut letters = Vec::new();
    while column > 0 {
        letters.push(b'A' + ((column - 1) % 26) as u8);
        column = (column - 1) / 26;
    }
    letters.iter().rev().map(|letter| *letter as char).collect()
}

fn address((row, column): (usize, usize)) -> String {
    format!("{}{row}", letters_of(column))
}

/// A number written in a text, as PHP's `0 + $text`.
fn number(written: &str) -> Option<Value> {
    let fits = written.bytes().all(|letter| letter.is_ascii_digit() || matches!(letter, b'+' | b'-' | b'.' | b'e' | b'E')) && written.bytes().any(|letter| letter.is_ascii_digit());
    if !fits {
        return None;
    }
    match written.parse::<i64>() {
        Ok(whole) => Some(Int(whole)),
        Err(_) => written.parse::<f64>().ok().filter(|number| number.is_finite()).map(Float),
    }
}

/// The value that the cell has after `setValue()`: a text that is a number becomes one.
fn bound(value: &Value) -> Result<(Value, Kind)> {
    let plain = |value: Value| Ok((value, Kind::Plain));
    Ok(match value {
        Int(whole) if (*whole as f64).abs() > FIFTEEN_NINES => return plain(text(&whole.to_string())),
        Null | Bool(_) | Int(_) | Float(_) => return plain(value.clone()),
        Text(bytes) => {
            let written = std::str::from_utf8(bytes).map_err(|_| "needs PHP (a cell with a text that isn't UTF-8)")?;
            if written.len() > 1 && written.starts_with('=') {
                return Ok((value.clone(), Kind::Formula));
            }
            if written.starts_with('#') || written.len() > 32_767 {
                return Err(format!("needs PHP (a cell with {})", shown(value)).into());
            }
            let digits = written.trim_start_matches(['+', '-']);
            let signs = written.len() - digits.len();
            let keeps_zeros = digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.");
            let exponent = digits.split_once(['e', 'E']).map(|(_, power)| power.trim_start_matches(['+', '-']));
            let wide = exponent.is_some_and(|power| power.is_empty() || power.len() > 4);
            match number(written).filter(|_| signs <= 1 && !keeps_zeros && !wide) {
                Some(found) if written.contains(['.', 'e', 'E']) || found.number().is_ok_and(|number| number.abs() <= FIFTEEN_NINES) => found,
                _ => text(&written.replace("\r\n", "\n").replace('\r', "\n")),
            }
        }
        _ => return Err(format!("needs PHP (a cell with {})", shown(value)).into()),
    })
    .and_then(plain)
}

fn write(index: usize, at: (usize, usize), value: &Value) -> Result<()> {
    let (value, kind) = bound(value)?;
    page(index, |page| {
        let styled = page.cells.get(&at).is_some_and(|cell| cell.styled);
        page.cells.insert(at, Cell { value, kind, styled });
    });
    Ok(())
}

/// What `getCell()` gives, which makes the cell when the sheet has none there.
fn cell_at(index: usize, at: (usize, usize)) -> Cell {
    page(index, |page| page.cells.entry(at).or_insert(Cell { value: Null, kind: Kind::Plain, styled: false }).clone())
}

fn given(cell: &Cell) -> Value {
    if cell.kind == Kind::Rich { object(RICH, vec![("text".into(), cell.value.clone())]) } else { cell.value.clone() }
}

fn shown_as(cell: &Cell) -> Result<Value> {
    Ok(match &cell.value {
        Null => text(""),
        Bool(value) => text(if *value { "TRUE" } else { "FALSE" }),
        // A text with the digits of a number is shown with the format too.
        value if cell.styled && !matches!(value, Text(letters) if std::str::from_utf8(letters).is_ok_and(|letters| number(letters.trim()).is_none())) => {
            return Err("needs PHP (a cell with a format of its own)".into());
        }
        value => text(&said_number(value)?),
    })
}

/// A value as a text. A newer PhpSpreadsheet shows a number with the digits that its part after the point has alone: 1234.56 is
/// 1234.55999999999995 for it, and nobody says here which version the project has.
fn said_number(value: &Value) -> Result<String> {
    let shown = string(value)?;
    if let Float(number) = value {
        let whole = number.abs().floor();
        let rest = string(&Float(number.abs() - whole))?;
        if let Some(digits) = rest.strip_prefix("0.").filter(|digits| !digits.contains('E') && !shown.contains('E')) {
            if shown.trim_start_matches('-') != format!("{whole}.{digits}") {
                return Err(format!("needs PHP (how PhpSpreadsheet shows {shown}, which depends on its version)").into());
            }
        }
    }
    Ok(shown)
}

fn worked_out(cell: &Cell) -> Result<()> {
    if cell.kind == Kind::Formula { Err(format!("needs PHP (the result of {})", shown(&cell.value)).into()) } else { Ok(()) }
}

/// The last row and the last column, with what the file says of empty ones.
fn edges(page: &Page, with_edge: bool) -> (usize, usize) {
    let start = if with_edge { page.edge } else { (1, 1) };
    page.cells.keys().fold((start.0.max(1), start.1.max(1)), |(row, column), at| (row.max(at.0), column.max(at.1)))
}

fn rows(index: usize, (from, to): ((usize, usize), (usize, usize)), rest: &[Value]) -> Result<Value> {
    let option = |at: usize, otherwise: bool| rest.get(at).map_or(otherwise, Value::truthy);
    let (none, works_out, formats, by_address) = (rest.first().cloned().unwrap_or(Null), option(1, true), option(2, true), option(3, false));
    if rest.len() > 4 {
        return Err("needs PHP (the rows of a spreadsheet with these options)".into());
    }
    let mut all = Vec::new();
    for row in from.0..=to.0 {
        let mut cells = Vec::new();
        for column in from.1..=to.1 {
            let value = match page(index, |page| page.cells.get(&(row, column)).cloned()) {
                Some(cell) if cell.value != Null => {
                    if works_out {
                        worked_out(&cell)?;
                    }
                    if formats { shown_as(&cell)? } else { cell.value }
                }
                _ => none.clone(),
            };
            cells.push((if by_address { text(&letters_of(column)) } else { Int((column - from.1) as i64) }, value));
        }
        all.push((Int(if by_address { row } else { row - from.0 } as i64), Array(cells)));
    }
    Ok(Array(all))
}

fn titled(wanted: &str) -> Result<()> {
    let refused = wanted.is_empty() || wanted.chars().count() > 31 || wanted.contains(['*', ':', '/', '\\', '?', '[', ']']) || wanted.starts_with('\'') || wanted.ends_with('\'');
    if refused { Err(format!("needs PHP (a sheet called {wanted:?})").into()) } else { Ok(()) }
}

/// Whether another sheet of the same file has this name.
fn is_twin(index: usize, title: &str) -> bool {
    WORKS.with_borrow(|works| {
        let pages = works.iter().find(|work| work.pages.contains(&index)).map(|work| work.pages.clone()).unwrap_or_default();
        pages.into_iter().any(|other| other != index && page(other, |page| page.title.to_lowercase() == title.to_lowercase()))
    })
}

fn named(book: usize, name: &Value) -> Result<Option<usize>> {
    let name = string(name)?.trim_matches('\'').to_lowercase();
    Ok(work(book, |work| work.pages.clone()).into_iter().find(|index| page(*index, |page| page.title.to_lowercase() == name)))
}

/// Whether it is the text with parts that a cell gives, which PHP casts to a plain one.
pub(super) fn is_rich(value: &Value) -> bool {
    plain_object(value).is_some_and(|(class, _)| class == RICH)
}

pub(super) fn construct(class: &str, args: &[Value]) -> Option<Value> {
    Some(match (class.trim_start_matches('\\'), args) {
        (BOOK, []) => new_work(vec![Page { title: "Worksheet".into(), ..Page::default() }], 0),
        (WRITER, [book]) => object(WRITER, vec![("book".into(), book.clone())]),
        (READER, []) => object(READER, vec![("plain".into(), Bool(false))]),
        (SPOUT, []) => object(SPOUT, vec![("path".into(), Null), ("book".into(), new_work(Vec::new(), 0)), ("row".into(), Int(0))]),
        (FAST, [] | [_]) => object(FAST, vec![("data".into(), args.first().cloned().unwrap_or(Null)), ("sheet".into(), Int(1)), ("headers".into(), Bool(true)), ("start".into(), Int(1)), ("limit".into(), Null), ("csv".into(), Array(Vec::new()))]),
        _ => return None,
    })
}

pub(super) fn static_call_of(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let is_xlsx = |format: &Value| matches!(format, Text(format) if format.as_slice() == b"Xlsx");
    Ok(Some(match (class.trim_start_matches('\\'), name, args) {
        (FACTORY, "createReader", [format]) if is_xlsx(format) => object(READER, vec![("plain".into(), Bool(false))]),
        (FACTORY, "createReaderForFile", [path]) => {
            Book::open(&string(path)?)?;
            object(READER, vec![("plain".into(), Bool(false))])
        }
        (FACTORY, "createWriter", [book, format]) if is_xlsx(format) => object(WRITER, vec![("book".into(), book.clone())]),
        (FACTORY, "load", [path]) => load(&string(path)?, false)?,
        // Without a style, which could give a number another look.
        (SPOUT_ROW, "fromValues", [] | [Array(_)] | [Array(_), Null]) => object(SPOUT_ROW, vec![("cells".into(), args.first().cloned().unwrap_or_else(|| Array(Vec::new())))]),
        (COORDINATE, "stringFromColumnIndex", [Int(column)]) if *column > 0 => text(&letters_of(*column as usize)),
        (COORDINATE, "columnIndexFromString", [letters]) => Int(column_of(&string(letters)?.to_ascii_uppercase()).ok_or_else(|| format!("needs PHP (the column {})", shown(letters)))? as i64),
        (FACTORY | COORDINATE, ..) => return Err(format!("needs PHP ({class}::{name}())").into()),
        _ => return Ok(None),
    }))
}

pub(super) fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    Ok(Some(match class.as_str() {
        BOOK => of_book(index_of(&properties, "index")?, name, args)?,
        SHEET => of_sheet(target, index_of(&properties, "index")?, name, args)?,
        SPOUT => spout(target, &properties, name, args)?,
        SPOUT_SHEET => match (name, args) {
            ("getName", []) => text(&page(index_of(&properties, "index")?, |page| page.title.clone())),
            ("setName", [title]) => {
                let title = string(title)?;
                titled(&title)?;
                let index = index_of(&properties, "index")?;
                if is_twin(index, &title) {
                    return Err(format!("needs PHP (two sheets called {title:?})").into());
                }
                page(index, |page| page.title = title);
                target.clone()
            }
            _ => return Err(unknown(SPOUT_SHEET, name)),
        },
        CELL => {
            let (index, at) = (index_of(&properties, "sheet")?, (index_of(&properties, "row")?, index_of(&properties, "column")?));
            let cell = cell_at(index, at);
            match (name, args) {
                ("getValue", []) => given(&cell),
                ("getCalculatedValue", []) => {
                    worked_out(&cell)?;
                    given(&cell)
                }
                ("getValueString", []) => text(&said_number(&cell.value)?),
                ("getFormattedValue", []) => {
                    worked_out(&cell)?;
                    shown_as(&cell)?
                }
                ("isFormula", []) => Bool(cell.kind == Kind::Formula),
                ("getCoordinate", []) => text(&address(at)),
                ("getColumn", []) => text(&letters_of(at.1)),
                ("getRow", []) => Int(at.0 as i64),
                ("getWorksheet", []) => sheet(index),
                ("setValue", [value]) => {
                    write(index, at, value)?;
                    target.clone()
                }
                _ => return Err(unknown(&class, name)),
            }
        }
        RICH => match (name, args) {
            ("getPlainText" | "__toString", []) => property(&properties, "text").clone(),
            _ => return Err(unknown(&class, name)),
        },
        READER => match (name, args) {
            ("setReadDataOnly", [plain]) => {
                super::set_property(target, "plain", Bool(plain.truthy()));
                target.clone()
            }
            ("load", [path]) => load(&string(path)?, property(&properties, "plain").truthy())?,
            ("listWorksheetNames", [path]) => listed(Book::open(&string(path)?)?.names()?.iter().map(|name| text(name)).collect()),
            ("canRead", [path]) => Bool(Book::open(&string(path)?).is_ok()),
            _ => return Err(unknown(&class, name)),
        },
        WRITER => match (name, args) {
            ("save", [path @ Text(_)]) => {
                let Some((_, book)) = plain_object(property(&properties, "book")) else { return Err("a spreadsheet to save".into()) };
                let (pages, active) = work(index_of(&book, "index")?, |work| (work.pages.clone(), work.active));
                let mut written = Vec::new();
                for index in pages {
                    written.push(page(index, |page| {
                        let cells = page.cells.iter().map(|(at, cell)| {
                            if cell.styled {
                                return Err("needs PHP (a cell that keeps its format)".into());
                            }
                            worked_out(cell).map(|()| (*at, cell.value.clone()))
                        });
                        cells.collect::<Result<Vec<_>>>().map(|cells| (page.title.clone(), cells))
                    })?);
                }
                save(path, &written, active, false)?;
                Null
            }
            _ => return Err(unknown(&class, name)),
        },
        FAST => fast(target, &properties, name, args)?,
        _ => return Ok(None),
    }))
}

fn of_book(book: usize, name: &str, args: &[Value]) -> Result<Value> {
    let pages = work(book, |work| work.pages.clone());
    Ok(match (name, args) {
        ("getActiveSheet", []) => sheet(*pages.get(work(book, |work| work.active)).ok_or("needs PHP (the sheet of a spreadsheet without sheets)")?),
        ("getActiveSheetIndex", []) if pages.is_empty() => Int(-1),
        ("getActiveSheetIndex", []) => Int(work(book, |work| work.active) as i64),
        ("getSheet", [Int(at)]) => sheet(*usize::try_from(*at).ok().and_then(|at| pages.get(at)).ok_or("needs PHP (a sheet that isn't there)")?),
        ("getSheetByName", [name]) => named(book, name)?.map_or(Null, sheet),
        ("getSheetByNameOrThrow", [name]) => sheet(named(book, name)?.ok_or_else(|| format!("needs PHP (the sheet {}, which isn't there)", shown(name)))?),
        ("sheetNameExists", [name]) => Bool(named(book, name)?.is_some()),
        ("getSheetNames", []) => listed(pages.iter().map(|index| text(&page(*index, |page| page.title.clone()))).collect()),
        ("getSheetCount", []) => Int(pages.len() as i64),
        ("getAllSheets" | "getWorksheetIterator", []) => listed(pages.into_iter().map(sheet).collect()),
        ("createSheet", []) => {
            // Each new one has the first name that is free.
            let mut title = "Worksheet".to_owned();
            let mut number = 0;
            while named(book, &text(&title))?.is_some() {
                number += 1;
                title = format!("Worksheet {number}");
            }
            let index = new_page(Page { title, ..Page::default() });
            work(book, |work| work.pages.push(index));
            sheet(index)
        }
        ("setActiveSheetIndex", [Int(at)]) if usize::try_from(*at).is_ok_and(|at| at < pages.len()) => {
            work(book, |work| work.active = *at as usize);
            sheet(pages[*at as usize])
        }
        ("garbageCollect", []) => Null,
        ("disconnectWorksheets", []) => {
            work(book, |work| work.pages.clear());
            Null
        }
        _ => return Err(unknown(BOOK, name)),
    })
}

fn of_sheet(target: &Value, index: usize, name: &str, args: &[Value]) -> Result<Value> {
    Ok(match (name, args) {
        ("getTitle", []) => text(&page(index, |page| page.title.clone())),
        ("setTitle", [title]) => {
            let title = string(title)?;
            titled(&title)?;
            if is_twin(index, &title) {
                return Err(format!("needs PHP (two sheets called {title:?})").into());
            }
            page(index, |page| page.title = title);
            target.clone()
        }
        ("setCellValue", [at, value]) => {
            write(index, place(at)?, value)?;
            target.clone()
        }
        ("setCellValueExplicit", [at, value, kind]) => {
            let (at, value) = match kind {
                Text(kind) if matches!(kind.as_slice(), b"s" | b"str" | b"inlineStr") => (place(at)?, text(&string(value)?)),
                Text(kind) if kind.as_slice() == b"n" && matches!(value, Int(_) | Float(_)) => (place(at)?, value.clone()),
                _ => return Err(format!("needs PHP (a cell of the type {})", shown(kind)).into()),
            };
            page(index, |page| page.cells.insert(at, Cell { value, kind: Kind::Plain, styled: false }));
            target.clone()
        }
        ("fromArray", [Array(source), rest @ ..]) if rest.len() <= 3 => {
            if !matches!(rest.first(), None | Some(Null)) {
                return Err("needs PHP (->fromArray() with a value for the empty cells)".into());
            }
            let start = rest.get(1).map_or(Ok((1, 1)), place)?;
            let strict = rest.get(2).is_some_and(Value::truthy);
            // One row may come without the list around it.
            let source = if matches!(source.last(), Some((_, Array(_)))) { source.iter().map(|(_, row)| row.clone()).collect() } else { vec![Array(source.clone())] };
            for (down, row) in source.iter().enumerate() {
                let Array(cells) = row else { return Err("needs PHP (->fromArray() with a row that is no array)".into()) };
                for (right, (_, value)) in cells.iter().enumerate() {
                    // `$value != null`: what PHP takes for nothing leaves no cell.
                    let nothing = *value == Null || !strict && matches!(value, Bool(false) | Int(0)) || !strict && matches!(value, Float(number) if *number == 0.0) || !strict && matches!(value, Text(letters) if letters.is_empty());
                    if !nothing {
                        write(index, (start.0 + down, start.1 + right), value)?;
                    }
                }
            }
            target.clone()
        }
        ("getCell", [at]) => {
            let at = place(at)?;
            cell_at(index, at);
            object(CELL, vec![("sheet".into(), Int(index as i64)), ("row".into(), Int(at.0 as i64)), ("column".into(), Int(at.1 as i64))])
        }
        ("cellExists", [at]) => {
            let at = place(at)?;
            Bool(page(index, |page| page.cells.contains_key(&at)))
        }
        ("getHighestRow", []) => Int(page(index, |page| edges(page, true)).0 as i64),
        ("getHighestColumn", []) => text(&letters_of(page(index, |page| edges(page, true)).1)),
        ("getHighestDataRow", []) => Int(page(index, |page| edges(page, false)).0 as i64),
        ("getHighestDataColumn", []) => text(&letters_of(page(index, |page| edges(page, false)).1)),
        ("toArray", rest) => rows(index, ((1, 1), page(index, |page| edges(page, true))), rest)?,
        ("rangeToArray", [range, rest @ ..]) => {
            let range = string(range)?;
            let (from, to) = range.split_once(':').unwrap_or((&range, &range));
            rows(index, (place(&text(from))?, place(&text(to))?), rest)?
        }
        _ => return Err(unknown(SHEET, name)),
    })
}

// --- The file ----------------------------------------------------------------------

fn load(path: &str, plain: bool) -> Result<Value> {
    let (pages, active) = Book::open(path)?.pages(plain)?;
    let pages = pages.into_iter().map(|(title, cells, edge)| {
        let cells = cells.into_iter().map(|(at, value, rich, styled)| {
            let is_formula = !rich && matches!(&value, Text(letters) if letters.starts_with(b"=\0"));
            let value = match value {
                Text(letters) if is_formula => Text([b"=", &letters[2..]].concat()),
                value => value,
            };
            (at, Cell { value, kind: if is_formula { Kind::Formula } else if rich { Kind::Rich } else { Kind::Plain }, styled })
        });
        Page { title, cells: cells.collect(), edge }
    });
    Ok(new_work(pages.collect(), active))
}

fn escaped(written: &str) -> Result<String> {
    if written.chars().any(|letter| letter < ' ' && !matches!(letter, '\n' | '\t' | '\r')) || written.contains("_x") {
        return Err("needs PHP (a cell with control characters)".into());
    }
    Ok(written.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\r', "&#13;"))
}

type Written = (String, Vec<((usize, usize), Value)>);

/// A file with these sheets, without styles. Its texts are in one list that the cells share, or `inline` as OpenSpout has
/// them, which PhpSpreadsheet reads as texts with parts.
fn save(path: &Value, pages: &[Written], active: usize, inline: bool) -> Result<()> {
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const KINDS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
    const TYPES: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let mut shared: Vec<String> = Vec::new();
    let mut known: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut uses = 0;
    let (mut types, mut links, mut sheets) = (String::new(), String::new(), String::new());
    let mut files: Vec<(String, String)> = Vec::new();
    for (at, (title, cells)) in pages.iter().enumerate() {
        let number = at + 1;
        types += &format!("<Override PartName=\"/xl/worksheets/sheet{number}.xml\" ContentType=\"{TYPES}.worksheet+xml\"/>");
        links += &format!("<Relationship Id=\"rId{number}\" Type=\"{KINDS}/worksheet\" Target=\"worksheets/sheet{number}.xml\"/>");
        sheets += &format!("<sheet name=\"{}\" sheetId=\"{number}\" r:id=\"rId{number}\"/>", escaped(title)?);
        let mut body = String::new();
        let mut row = 0;
        let mut widths: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        for (at, _) in cells {
            widths.entry(at.0).and_modify(|width| *width = at.1.max(*width)).or_insert(at.1);
        }
        for (at, value) in cells.iter().filter(|(_, value)| *value != Null && !matches!(value, Text(letters) if letters.is_empty())) {
            if at.0 != row {
                body += if row == 0 { "" } else { "</row>" };
                // OpenSpout says how wide each row is, and nothing of the sheet.
                let width = widths.get(&at.0).copied().unwrap_or(1);
                body += &if inline { format!("<row r=\"{}\" spans=\"1:{width}\">", at.0) } else { format!("<row r=\"{}\">", at.0) };
                row = at.0;
            }
            let place = address(*at);
            body += &match value {
                Bool(value) => format!("<c r=\"{place}\" t=\"b\"><v>{}</v></c>", i32::from(*value)),
                Int(_) | Float(_) => format!("<c r=\"{place}\"><v>{}</v></c>", string(value)?),
                value if inline => format!("<c r=\"{place}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", escaped(&string(value)?)?),
                value => {
                    let written = escaped(&string(value)?)?;
                    uses += 1;
                    let of = *known.entry(written.clone()).or_insert_with(|| {
                        shared.push(written);
                        shared.len() - 1
                    });
                    format!("<c r=\"{place}\" t=\"s\"><v>{of}</v></c>")
                }
            };
        }
        body += if row == 0 { "" } else { "</row>" };
        let last = cells.iter().fold((1, 1), |(row, column), (at, _)| (row.max(at.0), column.max(at.1)));
        let whole = if last == (1, 1) { "A1".to_owned() } else { format!("A1:{}", address(last)) };
        let dimension = if inline { String::new() } else { format!("<dimension ref=\"{whole}\"/>") };
        files.push((format!("xl/worksheets/sheet{number}.xml"), format!("<worksheet xmlns=\"{MAIN}\">{dimension}<sheetData>{body}</sheetData></worksheet>")));
    }
    let (strings, styles) = (pages.len() + 1, pages.len() + 2);
    links += &format!("<Relationship Id=\"rId{strings}\" Type=\"{KINDS}/sharedStrings\" Target=\"sharedStrings.xml\"/><Relationship Id=\"rId{styles}\" Type=\"{KINDS}/styles\" Target=\"styles.xml\"/>");
    types += &format!("<Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"{TYPES}.sharedStrings+xml\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"{TYPES}.styles+xml\"/>");
    let texts: String = shared.iter().map(|written| format!("<si><t xml:space=\"preserve\">{written}</t></si>")).collect();
    files.push(("xl/sharedStrings.xml".into(), format!("<sst xmlns=\"{MAIN}\" count=\"{uses}\" uniqueCount=\"{}\">{texts}</sst>", shared.len())));
    files.push(("xl/styles.xml".into(), format!("<styleSheet xmlns=\"{MAIN}\"><fonts count=\"1\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border/></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/></cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>")));
    files.push(("xl/workbook.xml".into(), format!("<workbook xmlns=\"{MAIN}\" xmlns:r=\"{KINDS}\"><bookViews><workbookView activeTab=\"{active}\"/></bookViews><sheets>{sheets}</sheets></workbook>")));
    files.push(("xl/_rels/workbook.xml.rels".into(), format!("<Relationships xmlns=\"{PACKAGE}/relationships\">{links}</Relationships>")));
    files.push(("_rels/.rels".into(), format!("<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"rId1\" Type=\"{KINDS}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>")));
    files.push(("[Content_Types].xml".into(), format!("<Types xmlns=\"{PACKAGE}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"{TYPES}.sheet.main+xml\"/>{types}</Types>")));
    // The types come first, where a program that reads the kind of the file looks for them.
    files.rotate_right(1);
    let entries: Vec<(Vec<u8>, Vec<u8>)> = files.into_iter().map(|(name, content)| (name.into_bytes(), format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{content}").into_bytes())).collect();
    super::write_file(path, &zipped(&entries)?, "the file of a spreadsheet,")
}

/// OpenSpout's writer: rows one after the other, each text as it was given.
fn spout(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    let of = |name: &str| property(properties, name);
    let book = plain_object(of("book")).ok_or("the sheets of a writer").and_then(|(_, book)| index_of(&book, "index").map_err(|_| "the sheets of a writer"))?;
    let open = *of("path") != Null;
    let add = || -> Result<usize> {
        let title = format!("Sheet{}", work(book, |work| work.pages.len()) + 1);
        if named(book, &text(&title))?.is_some() {
            return Err(format!("needs PHP (two sheets called {title:?})").into());
        }
        let made = new_page(Page { title, ..Page::default() });
        work(book, |work| work.pages.push(made));
        super::set_property(target, "row", Int(0));
        Ok(made)
    };
    let current = || work(book, |work| work.pages.last().copied()).ok_or("a writer without a sheet");
    let of_spout = |page: usize| object(SPOUT_SHEET, vec![("index".into(), Int(page as i64))]);
    let row = |row: &Value, at: usize| -> Result<()> {
        let Some((_, held)) = plain_object(row).filter(|(class, _)| class == SPOUT_ROW) else { return Err(unknown(SPOUT, name)) };
        let Array(cells) = property(&held, "cells") else { return Err(unknown(SPOUT, name)) };
        for (column, (_, value)) in cells.iter().enumerate() {
            let value = match value {
                // No cell, but a place in the width that the row says.
                Null => Null,
                Text(text) if text.is_empty() => Null,
                Text(text) if text.starts_with(b"=") => return Err("needs PHP (a formula in a row of OpenSpout)".into()),
                Text(_) | Int(_) | Float(_) | Bool(_) => value.clone(),
                _ => return Err(format!("needs PHP ({} in a row of OpenSpout)", shown(value)).into()),
            };
            page(current()?, |page| page.cells.insert((at, column + 1), Cell { value, kind: Kind::Plain, styled: false }));
        }
        super::set_property(target, "row", Int(at as i64));
        Ok(())
    };
    let written = int_of(of("row"))? as usize;
    Ok(match (name, args) {
        ("openToFile", [path]) if !open => {
            if !super::case_path(path, "->openToFile()")?.parent().is_some_and(std::path::Path::is_dir) {
                return Err(format!("needs PHP (->openToFile() of {}, in a folder that isn't there)", shown(path)).into());
            }
            super::set_property(target, "path", path.clone());
            add()?;
            Null
        }
        ("addRow", [one]) if open => {
            row(one, written + 1)?;
            target.clone()
        }
        ("addRows", [Array(all)]) if open => {
            for (at, (_, one)) in all.iter().enumerate() {
                row(one, written + 1 + at)?;
            }
            target.clone()
        }
        ("addNewSheetAndMakeItCurrent", []) if open => of_spout(add()?),
        ("getCurrentSheet", []) if open => of_spout(current()?),
        ("close", []) if !open => Null,
        ("close", []) => {
            let pages: Vec<Written> = work(book, |work| work.pages.clone()).into_iter().map(|index| page(index, |page| (page.title.clone(), page.cells.iter().map(|(at, cell)| (*at, cell.value.clone())).collect()))).collect();
            save(of("path"), &pages, 0, true)?;
            super::set_property(target, "path", Null);
            Null
        }
        _ => return Err(unknown(SPOUT, name)),
    })
}

// --- FastExcel ---------------------------------------------------------------------

fn fast(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    let of = |name: &str| property(properties, name);
    let set = |name: &str, value: Value| -> Result<Value> {
        super::set_property(target, name, value);
        Ok(target.clone())
    };
    Ok(match (name, args) {
        ("data", [data]) => set("data", data.clone())?,
        ("sheet", [number @ (Int(_) | Text(_))]) => set("sheet", number.clone())?,
        ("withoutHeaders", []) => set("headers", Bool(false))?,
        ("startRow", [row @ Int(_)]) => set("start", row.clone())?,
        ("limitRows", [rows @ (Int(_) | Null)]) => set("limit", rows.clone())?,
        ("configureCsv", given) if given.len() <= 4 => set("csv", listed(given.to_vec()))?,
        ("import", [path, rest @ ..]) if rest.len() <= 1 => {
            let path = string(path)?;
            let rows = match path.rsplit_once('.').map(|(_, kind)| kind) {
                Some("xlsx") => sheet_rows(&path, of("sheet"))?,
                Some("csv") => csv_rows(&path, of("csv"))?.into_iter().map(|row| row.into_iter().enumerate().collect()).collect(),
                // FastExcel looks into the file, which is a spreadsheet when it is a ZIP file.
                _ if std::fs::read(&path).is_ok_and(|bytes| bytes.starts_with(b"PK")) => sheet_rows(&path, of("sheet"))?,
                _ => return Err(format!("needs PHP (->import() of {path})").into()),
            };
            collected(imported(rows, properties, rest.first())?)?
        }
        ("export", [path @ Text(_), rest @ ..]) if rest.len() <= 1 => {
            export(path, of("data"), of("headers").truthy(), of("csv"), rest.first())?;
            std::fs::canonicalize(string(path)?).map_or_else(|_| path.clone(), |whole| text(&whole.to_string_lossy()))
        }
        _ => return Err(unknown(FAST, name)),
    })
}

fn collected(rows: Value) -> Result<Value> {
    super::php("collect($rows)", vec![rows])
}

fn sheet_rows(path: &str, wanted: &Value) -> Result<Vec<Vec<(usize, Value)>>> {
    let book = Book::open(path)?;
    let names = book.names()?;
    let index = match wanted {
        Int(number) => usize::try_from(*number - 1).ok().filter(|index| *index < names.len()),
        name => names.iter().position(|own| text(own) == *name),
    };
    let Some(index) = index else { return Ok(Vec::new()) };
    book.worked_out(index)
}

/// What `fgetcsv()` reads of each line, without the empty ones.
fn csv_rows(path: &str, options: &Value) -> Result<Vec<Vec<Value>>> {
    let Array(options) = options else { return Err("the options of a CSV".into()) };
    let option = |at: usize, otherwise: u8| match options.get(at).map(|(_, value)| value) {
        None => Ok(otherwise),
        Some(Text(letter)) if letter.len() == 1 => Ok(letter[0]),
        Some(other) => Err(format!("needs PHP (a CSV with {})", shown(other))),
    };
    let (delimiter, quote) = (option(0, b',')?, option(1, b'"')?);
    if options.get(2).is_some_and(|(_, name)| *name != text("UTF-8")) {
        return Err("needs PHP (a CSV that isn't in UTF-8)".into());
    }
    let bytes = std::fs::read(path).map_err(|_| format!("needs PHP ({path}, which isn't there)"))?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let (mut rows, mut row, mut cell) = (Vec::new(), Vec::new(), Vec::new());
    let (mut at, mut start) = (0, 0);
    // The end of a line, which is no part of its last cell.
    let ends = |at: usize| bytes[at..].iter().find(|letter| **letter != b'\r').is_none_or(|letter| *letter == b'\n');
    while at < bytes.len() {
        // A cell that starts with the quote, maybe after blanks, ends with it, and has two for each one of its own.
        let blanks = bytes[at..].iter().take_while(|letter| **letter != delimiter && matches!(letter, b' ' | b'\t' | b'\r' | 11 | 12)).count();
        if bytes.get(at + blanks) == Some(&quote) {
            at += blanks + 1;
            loop {
                match bytes.get(at) {
                    Some(letter) if *letter == quote && bytes.get(at + 1) == Some(&quote) => {
                        cell.push(quote);
                        at += 2;
                    }
                    Some(letter) if *letter == quote => {
                        at += 1;
                        break;
                    }
                    Some(letter) => {
                        cell.push(*letter);
                        at += 1;
                    }
                    None => return Err("needs PHP (a CSV with a quote that doesn't end)".into()),
                }
            }
            if !ends(at) && bytes[at] != delimiter {
                return Err("needs PHP (a CSV with letters after a quote)".into());
            }
        } else {
            while !ends(at) && bytes[at] != delimiter {
                cell.push(bytes[at]);
                at += 1;
            }
        }
        row.push(Text(std::mem::take(&mut cell)));
        if ends(at) {
            // A line without letters is no row.
            let is_blank = row.len() == 1 && at == start;
            at += bytes[at..].iter().take_while(|letter| **letter == b'\r').count();
            let row = std::mem::take(&mut row);
            if !is_blank {
                rows.push(row);
            }
            start = at + 1;
        } else if at + 1 == bytes.len() {
            // The delimiter is the last letter, and an empty cell follows it.
            row.push(text(""));
            rows.push(std::mem::take(&mut row));
        }
        at += 1;
    }
    Ok(rows)
}

fn imported(rows: Vec<Vec<(usize, Value)>>, properties: &[(String, Value)], callback: Option<&Value>) -> Result<Value> {
    let of = |name: &str| property(properties, name);
    let with_headers = of("headers").truthy();
    let start = if let Int(start) = of("start") { *start } else { 1 };
    let limit = if let Int(limit) = of("limit") { Some(*limit as usize) } else { None };
    let mut headers: Vec<Value> = Vec::new();
    let mut all = Vec::new();
    let mut count = 0;
    for (at, cells) in rows.into_iter().enumerate() {
        let number = at as i64 + 1;
        // The names take the cells by their order, and a row without names keeps the place that it has no cell for.
        let placed = Array(if headers.is_empty() { cells.iter().map(|(at, cell)| (Int(*at as i64), cell.clone())).collect() } else { Vec::new() });
        let mut row: Vec<Value> = cells.into_iter().map(|(_, cell)| cell).collect();
        if with_headers && number == start {
            headers = unique(&row)?;
            continue;
        }
        if number < if with_headers { start + 1 } else { start } {
            continue;
        }
        if with_headers {
            row.resize(headers.len(), Null);
        }
        let row = if headers.is_empty() { placed } else { super::php("array_combine($names, $row)", vec![listed(headers.clone()), listed(row)])? };
        match callback.filter(|callback| **callback != Null) {
            Some(callback) => {
                let made = super::invoke(callback, vec![row])?;
                if made.truthy() {
                    all.push(made);
                }
            }
            None => all.push(row),
        }
        count += 1;
        if limit.is_some_and(|limit| count >= limit) {
            break;
        }
    }
    Ok(listed(all))
}

/// An empty header has the name of its column, and one that is there already a number after it.
fn unique(row: &[Value]) -> Result<Vec<Value>> {
    let mut names: Vec<String> = Vec::new();
    for (at, header) in row.iter().enumerate() {
        let mut name = if *header == Null { String::new() } else { string(header)? };
        if name.is_empty() {
            name = format!("column_{}", at + 1);
        }
        let (base, mut suffix) = (name.clone(), 1);
        while names.contains(&name) {
            suffix += 1;
            name = format!("{base}_{suffix}");
        }
        names.push(name);
    }
    Ok(names.iter().map(|name| text(name)).collect())
}

fn export(path: &Value, data: &Value, with_headers: bool, csv: &Value, callback: Option<&Value>) -> Result<()> {
    let file = string(path)?;
    if !file.ends_with("xlsx") || !matches!(csv, Array(options) if options.is_empty()) {
        return Err(format!("needs PHP (->export() of {file})").into());
    }
    let data = super::php("collect($data)->all()", vec![data.clone()])?;
    let Array(items) = data else { return Err("needs PHP (->export() of these data)".into()) };
    let mut rows: Vec<Vec<(Value, Value)>> = Vec::new();
    let callback = callback.filter(|callback| **callback != Null);
    // Since its version 5.18 the function gets the key too, and the first row may be none. Before, that was an error.
    if callback.is_some_and(|callback| super::takes_one(callback) != Some(true)) {
        return Err("needs PHP (->export() with a function that may take more than the row: what it gets depends on the version of FastExcel)".into());
    }
    for (_, mut item) in items {
        if let Some(callback) = callback {
            item = super::invoke(callback, vec![item])?;
            if matches!(item, Null | Bool(false)) {
                if rows.is_empty() {
                    return Err("needs PHP (->export() without its first row, which depends on the version of FastExcel)".into());
                }
                continue;
            }
        }
        let Array(cells) = item else { return Err("needs PHP (->export() of rows that are no arrays)".into()) };
        rows.push(cells);
    }
    // FastExcel looks at the first row: with only texts, it leaves the others as they are.
    if rows.first().is_some_and(|first| first.iter().any(|(_, value)| !matches!(value, Text(_)))) {
        for row in &mut rows {
            row.retain_mut(|(_, value)| {
                if *value == Null {
                    *value = text("");
                }
                matches!(value, Text(_) | Int(_) | Float(_))
            });
        }
    }
    let mut lines: Vec<Vec<Value>> = Vec::new();
    if let Some(first) = rows.first().filter(|_| with_headers) {
        lines.push(first.iter().map(|(key, _)| key.clone()).collect());
    }
    lines.extend(rows.into_iter().map(|row| row.into_iter().map(|(_, value)| value).collect()));
    let mut cells = Vec::new();
    for (down, line) in lines.iter().enumerate() {
        for (right, value) in line.iter().enumerate() {
            match value {
                Null => cells.push(((down + 1, right + 1), Null)),
                Text(letters) if letters.is_empty() => cells.push(((down + 1, right + 1), Null)),
                Text(letters) if letters.starts_with(b"=") => return Err(format!("needs PHP (a cell with the formula {})", shown(value)).into()),
                // A date is a number there, and the steps have it as a text.
                Text(letters) if is_time(letters) => return Err(format!("needs PHP (a cell with {}, which may be a date)", shown(value)).into()),
                Bool(_) | Int(_) | Float(_) | Text(_) => cells.push(((down + 1, right + 1), value.clone())),
                _ => return Err(format!("needs PHP (a cell with {})", shown(value)).into()),
            }
        }
    }
    save(path, &[("Sheet1".into(), cells)], 0, true)
}

fn is_time(letters: &[u8]) -> bool {
    letters.len() >= 19 && letters.iter().take(19).enumerate().all(|(at, letter)| match at {
        4 | 7 => *letter == b'-',
        10 => *letter == b' ',
        13 | 16 => *letter == b':',
        _ => letter.is_ascii_digit(),
    })
}
