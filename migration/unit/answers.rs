// What the facades compute from the answers of the application, without asking it: the text of a page, the fragments of
// a JSON, the rows of a table, the values of a session. Compiled inside backend.rs, so that tests/php_functions.rs
// compares it with PHP.

pub fn list_of(items: impl IntoIterator<Item = Value>) -> Value {
    Array(items.into_iter().enumerate().map(|(index, item)| (Int(index as i64), item)).collect())
}

/// `Arr::wrap()`.
pub fn wrapped(value: &Value) -> Vec<Value> {
    match value {
        Null => Vec::new(),
        Array(items) => items.iter().map(|(_, item)| item.clone()).collect(),
        other => vec![other.clone()],
    }
}

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend((data.len() as u64 * 8).to_be_bytes());
    for block in message.chunks(64) {
        let mut w = [0u32; 80];
        for (word, bytes) in w.iter_mut().zip(block.chunks(4)) {
            *word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        for at in 16..80 {
            w[at] = (w[at - 3] ^ w[at - 8] ^ w[at - 14] ^ w[at - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (at, word) in w.iter().enumerate() {
            let (f, k) = match at {
                0..20 => (b & c | !b & d, 0x5A82_7999),
                20..40 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..60 => (b & c | b & d | c & d, 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*word);
            (a, b, c, d, e) = (next, a, b.rotate_left(30), c, d);
        }
        for (sum, part) in h.iter_mut().zip([a, b, c, d, e]) {
            *sum = sum.wrapping_add(part);
        }
    }
    let mut out = [0; 20];
    for (bytes, word) in out.chunks_mut(4).zip(h) {
        bytes.copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Laravel's CookieValuePrefix: what an encrypted cookie begins with, so that its value is of no other cookie.
pub fn cookie_prefix(name: &str) -> Result<String> {
    let key = crate::php_env::APP_KEY.ok_or("needs PHP (the PHP tests set no APP_KEY to encrypt with)")?;
    let mut block = match key.strip_prefix("base64:") {
        Some(encoded) => base64_decode(encoded.as_bytes(), false).ok_or("the APP_KEY of the PHP tests")?,
        None => key.as_bytes().to_vec(),
    };
    if block.len() > 64 {
        block = sha1(&block).to_vec();
    }
    block.resize(64, 0);
    let inner: Vec<u8> = block.iter().map(|byte| byte ^ 0x36).chain(format!("{name}v2").bytes()).collect();
    let outer: Vec<u8> = block.iter().map(|byte| byte ^ 0x5c).chain(sha1(&inner)).collect();
    Ok(format!("{}|", hex(&sha1(&outer))))
}

/// PHP's unserialize() of what has no objects.
pub fn unserialize(data: &[u8]) -> Option<Value> {
    fn until<'a>(data: &mut &'a [u8], end: u8) -> Option<&'a [u8]> {
        let at = data.iter().position(|byte| *byte == end)?;
        let (found, rest) = data.split_at(at);
        *data = &rest[1..];
        Some(found)
    }
    fn number(data: &mut &[u8], end: u8) -> Option<usize> {
        std::str::from_utf8(until(data, end)?).ok()?.parse().ok()
    }
    fn next(data: &mut &[u8], depth: usize) -> Option<Value> {
        if depth > 64 {
            return None;
        }
        if data.starts_with(b"N;") {
            *data = &data[2..];
            return Some(Null);
        }
        let kind = *data.first()?;
        *data = data.strip_prefix(&[kind, b':'])?;
        Some(match kind {
            b'b' => Bool(until(data, b';')? == b"1"),
            b'i' => Int(std::str::from_utf8(until(data, b';')?).ok()?.parse().ok()?),
            b'd' => match until(data, b';')? {
                b"INF" => Float(f64::INFINITY),
                b"-INF" => Float(f64::NEG_INFINITY),
                b"NAN" => Float(f64::NAN),
                number => Float(std::str::from_utf8(number).ok()?.parse().ok()?),
            },
            b's' => {
                let length = number(data, b':')?;
                let bytes = data.get(1..length.checked_add(1)?)?.to_vec();
                *data = data.get(length + 1..)?.strip_prefix(b"\";")?;
                Text(bytes)
            }
            b'a' => {
                let count = number(data, b':')?;
                *data = data.strip_prefix(b"{")?;
                let mut items = Vec::new();
                for _ in 0..count {
                    items.push((next(data, depth + 1)?, next(data, depth + 1)?));
                }
                *data = data.strip_prefix(b"}")?;
                Array(items)
            }
            _ => return None,
        })
    }
    let mut rest = data;
    next(&mut rest, 0).filter(|_| rest.is_empty())
}

/// A float as serialize() and var_export() write it, with the digits that tell it from any other: `echo` rounds it.
fn all_digits(number: f64) -> String {
    let scientific = format!("{number:e}");
    let Some((digits, exponent)) = scientific.split_once('e') else { return scientific };
    match exponent.parse::<i32>() {
        Ok(exponent) if !(-4..17).contains(&exponent) => {
            let sign = if exponent < 0 { "-" } else { "+" };
            format!("{digits}{}E{sign}{}", if digits.contains('.') { "" } else { ".0" }, exponent.abs())
        }
        _ => format!("{number}"),
    }
}

/// PHP's var_export() of what has no objects, with this many spaces before it.
pub fn exported(value: &Value, indent: usize) -> Result<Vec<u8>> {
    let quoted = |text: &[u8]| {
        let mut out = vec![b'\''];
        for byte in text {
            match byte {
                b'\\' | b'\'' => out.extend([b'\\', *byte]),
                0 => out.extend(b"' . \"\\0\" . '"),
                byte => out.push(*byte),
            }
        }
        out.push(b'\'');
        out
    };
    Ok(match value {
        Null => b"NULL".to_vec(),
        Bool(value) => value.to_string().into_bytes(),
        // The lowest number has no way to be written as one.
        Int(i64::MIN) => b"-9223372036854775807-1".to_vec(),
        Int(number) => number.to_string().into_bytes(),
        Float(number) if number.is_nan() => b"NAN".to_vec(),
        Float(number) if number.is_infinite() => if *number < 0.0 { b"-INF".to_vec() } else { b"INF".to_vec() },
        Float(number) => {
            let digits = all_digits(*number);
            if digits.contains(['.', 'E']) { digits } else { format!("{digits}.0") }.into_bytes()
        }
        Text(text) => quoted(text),
        Array(items) => {
            let margin = " ".repeat(indent);
            let mut out = b"array (\n".to_vec();
            for (key, item) in items {
                let key = match key {
                    Text(key) => quoted(key),
                    key => exported(key, 0)?,
                };
                out.extend([margin.as_bytes(), b"  ", &key, b" => "].concat());
                if matches!(item, Array(_)) {
                    out.extend(format!("\n{margin}  ").into_bytes());
                }
                out.extend(exported(item, indent + 2)?);
                out.extend(b",\n");
            }
            out.extend([margin.as_bytes(), b")"].concat());
            out
        }
        _ => return Err("needs PHP (var_export() of an object)".into()),
    })
}

/// PHP's serialize() of what has no objects.
pub fn serialize(value: &Value) -> Result<Vec<u8>> {
    Ok(match value {
        Null => b"N;".to_vec(),
        Bool(value) => format!("b:{};", u8::from(*value)).into_bytes(),
        Int(number) => format!("i:{number};").into_bytes(),
        Float(number) if number.is_nan() => b"d:NAN;".to_vec(),
        Float(number) if number.is_infinite() => format!("d:{}INF;", if *number < 0.0 { "-" } else { "" }).into_bytes(),
        Float(number) => format!("d:{};", all_digits(*number)).into_bytes(),
        Text(bytes) => [format!("s:{}:\"", bytes.len()).as_bytes(), bytes, b"\";"].concat(),
        Array(items) => {
            let mut all = format!("a:{}:{{", items.len()).into_bytes();
            for (key, item) in items {
                all.extend(serialize(key)?);
                all.extend(serialize(item)?);
            }
            all.push(b'}');
            all
        }
        other => return Err(format!("needs PHP (serialize() of {})", shown(other)).into()),
    })
}

/// PHP's order of the values that JSON has, for `Arr::sortRecursive()`. None where PHP 8 compares in another way.
pub fn php_order(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    Some(match (a, b) {
        (Text(a_text), Text(b_text)) if !(a.numeric() && b.numeric()) => a_text.cmp(b_text),
        (Null, Null) => std::cmp::Ordering::Equal,
        (Null | Bool(_), _) | (_, Null | Bool(_)) if !matches!((a, b), (Null, Text(_)) | (Text(_), Null)) => a.truthy().cmp(&b.truthy()),
        (Null, Text(b)) => b"".as_slice().cmp(b),
        (Text(a), Null) => a.as_slice().cmp(b""),
        (Array(a), Array(b)) => {
            if a.len() != b.len() {
                return Some(a.len().cmp(&b.len()));
            }
            for (key, value) in a {
                let other = b.iter().find(|(other, _)| other == key)?;
                match php_order(value, &other.1)? {
                    std::cmp::Ordering::Equal => {}
                    order => return Some(order),
                }
            }
            std::cmp::Ordering::Equal
        }
        (Array(_), _) => std::cmp::Ordering::Greater,
        (_, Array(_)) => std::cmp::Ordering::Less,
        (Int(a), Int(b)) => a.cmp(b),
        _ if a.numeric() && b.numeric() => {
            // A text of digits too long for a float compares in another way.
            let number = |value: &Value| if let Text(bytes) = value { std::str::from_utf8(bytes).ok()?.trim().parse::<f64>().ok().filter(|number| number.abs() <= (1_i64 << 53) as f64) } else { value.number().ok() };
            number(a)?.partial_cmp(&number(b)?)?
        }
        // A number and a text that is none: as texts.
        _ => string(a).ok()?.into_bytes().cmp(&string(b).ok()?.into_bytes()),
    })
}

pub fn sorted(value: &Value) -> Result<Value> {
    let Array(items) = value else { return Ok(value.clone()) };
    let list = value.is_list();
    let mut items = items.iter().map(|(key, item)| Ok((key.clone(), sorted(item)?))).collect::<Result<Vec<_>>>()?;
    let side = |item: &(Value, Value)| if list { item.1.clone() } else { item.0.clone() };
    // "9" < "10" < "2b" < "9": what PHP gives of these depends on how it sorts.
    let texts: Vec<bool> = items.iter().map(side).filter(|value| matches!(value, Text(_))).map(|value| value.numeric()).collect();
    let mut unknown = texts.contains(&true) && texts.contains(&false);
    if !unknown {
        items.sort_by(|a, b| {
            php_order(&side(a), &side(b)).unwrap_or_else(|| {
                unknown = true;
                std::cmp::Ordering::Equal
            })
        });
    }
    if unknown {
        return Err("needs PHP (the order of values of several types)".into());
    }
    Ok(if list { list_of(items.into_iter().map(|(_, item)| item)) } else { Array(items) })
}

/// Whether the body has each fragment, as Laravel looks for the JSON of its key and value.
pub fn fragments(body: &Value, wanted: &[(Value, Value)]) -> Result<Vec<(String, bool)>> {
    let written = |value: &Value| -> Result<String> {
        let mut out = String::new();
        php_json(value, JSON_UNESCAPED_UNICODE, &mut out)?;
        Ok(out)
    };
    let body = match body {
        Array(_) => sorted(body)?,
        Null => list![],
        other => list![other.clone()],
    };
    let actual = written(&body)?;
    array_items(sorted(&Array(wanted.to_vec()))?)
        .into_iter()
        .map(|(key, value)| {
            let pair = written(&Array(vec![(key, value)]))?;
            let needle = &pair[1..pair.len() - 1];
            Ok((needle.to_owned(), ["]", "}", ","].iter().any(|end| actual.contains(&format!("{needle}{end}")))))
        })
        .collect()
}

/// `Illuminate\Testing\Constraints\SeeInHtml`: the text without its tags, and one space where it has several.
pub fn text_of_html(html: &str) -> Result<String> {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let tag = &rest[at..];
        // PHP keeps a < that a space follows.
        if tag[1..].starts_with(char::is_whitespace) {
            out.push('<');
            rest = &tag[1..];
            continue;
        }
        if tag.starts_with("<!--") {
            rest = tag.find("-->").map_or("", |end| &tag[end + 3..]);
            continue;
        }
        let (mut quote, mut inner) = (None, 0);
        let end = tag.char_indices().skip(1).find(|(at, letter)| match (quote, letter) {
            // A < inside of a tag takes the next > for itself.
            (None, '<') => {
                inner += i32::from(!tag[at + 1..].starts_with(char::is_whitespace));
                false
            }
            (_, '>') if inner > 0 => {
                inner -= 1;
                false
            }
            (None, '>') => true,
            (None, '"' | '\'') => {
                quote = Some(*letter);
                false
            }
            (Some(open), letter) if open == *letter => {
                quote = None;
                false
            }
            _ => false,
        });
        if inner > 0 || tag[1..end.map_or(tag.len(), |(end, _)| end)].contains("<!") {
            return Err("needs PHP (the text of a page with a tag that doesn't end)".into());
        }
        rest = end.map_or("", |(end, _)| &tag[end + 1..]);
    }
    out.push_str(rest);
    decoded(&out)
}

/// html_entity_decode() of a page.
pub fn decoded(html: &str) -> Result<String> {
    let mut decoded = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        let name = rest.find(';').filter(|end| *end <= 10).map(|end| &rest[1..end]);
        let letter = match name {
            Some("amp") => Some('&'),
            Some("lt") => Some('<'),
            Some("gt") => Some('>'),
            Some("quot") => Some('"'),
            Some("apos") => Some('\''),
            Some("nbsp") => Some('\u{a0}'),
            Some(name) if name.starts_with('#') => match name[1..].strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => name[1..].parse().ok(),
            }
            .and_then(char::from_u32),
            Some(name) if !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric()) => return Err(format!("needs PHP (the entity &{name}; of a page)").into()),
            _ => None,
        };
        match (letter, name) {
            (Some(letter), Some(name)) => {
                decoded.push(letter);
                rest = &rest[name.len() + 2..];
            }
            _ => {
                decoded.push('&');
                rest = &rest[1..];
            }
        }
    }
    decoded.push_str(rest);
    let trimmed = decoded.trim_matches([' ', '\n', '\r', '\t', '\u{b}', '\0']);
    let mut line = String::new();
    let mut space = false;
    for letter in trimmed.chars() {
        // `\s` of a pattern with /u, which has the spaces of Unicode.
        if letter.is_whitespace() {
            space = true;
            continue;
        }
        if std::mem::take(&mut space) {
            line.push(' ');
        }
        line.push(letter);
    }
    if space {
        line.push(' ');
    }
    Ok(line)
}

/// Whether the output has the rows of a table, its header first. Laravel compares the lines of Symfony's table and
/// laravel-rust draws its own frame, so their cells are what both have.
pub fn missing_row(output: &str, headers: &Value, rows: &Value) -> Result<Option<Vec<String>>> {
    // The rows of each table: another one starts at its frame, or after a line of something else.
    let mut tables: Vec<Vec<Vec<String>>> = vec![Vec::new()];
    for line in output.lines() {
        let line = line.trim();
        let cells: Option<Vec<&str>> = if let Some(line) = line.strip_prefix('│') {
            line.strip_suffix('│').map(|line| line.split(['┆', '│']).collect())
        } else {
            line.strip_prefix('|').and_then(|line| line.strip_suffix('|')).map(|line| line.split('|').collect())
        };
        match cells {
            Some(cells) => tables.last_mut().ok_or("a table")?.push(cells.into_iter().map(|cell| cell.trim().to_owned()).collect()),
            None if line.starts_with(['├', '+', '╞']) => {}
            None => tables.push(Vec::new()),
        }
    }
    let row = |cells: &Value| -> Result<Vec<String>> {
        wrapped(cells)
            .iter()
            .map(|cell| {
                let cell = string(cell).map_err(|_| "needs PHP (a cell of a table that is no text)")?;
                if cell.contains(['\n', '|', '│', '┆', '<']) { Err(format!("needs PHP (the cell {cell:?} of a table)").into()) } else { Ok(cell.trim().to_owned()) }
            })
            .collect()
    };
    let wanted = std::iter::once(row(headers))
        .filter(|header| header.as_ref().is_ok_and(|header| !header.is_empty()) || header.is_err())
        .chain(wrapped(rows).iter().map(row))
        .collect::<Result<Vec<_>>>()?;
    // Laravel expects each line once, after the one before; a line that it doesn't expect is no failure.
    let has = |table: &Vec<Vec<String>>| {
        let mut printed = table.iter();
        let times = |rows: &Vec<Vec<String>>, row: &Vec<String>| rows.iter().filter(|other| *other == row).count();
        wanted.iter().all(|row| printed.any(|other| other == row) && times(table, row) == times(&wanted, row))
    };
    if tables.iter().any(has) {
        return Ok(None);
    }
    // The first that no table has or, when all are there, the first of a table in another order.
    let absent = wanted.iter().find(|row| !tables.iter().flatten().any(|printed| printed == *row));
    Ok(absent.or(wanted.first()).cloned())
}

/// The items of a list as PostgreSQL writes it: `{7,8}`, `{"a b",c}`. None: one with lists or null in it.
pub fn list_items(list: &str) -> Option<Vec<String>> {
    let mut left = list.strip_prefix('{')?.strip_suffix('}')?;
    let mut found = Vec::new();
    while !left.is_empty() {
        let mut item = String::new();
        if let Some(quoted) = left.strip_prefix('"') {
            let mut letters = quoted.char_indices();
            loop {
                match letters.next()? {
                    (at, '"') => {
                        left = &quoted[at + 1..];
                        break;
                    }
                    (_, '\\') => item.push(letters.next()?.1),
                    (_, letter) => item.push(letter),
                }
            }
        } else {
            let end = left.find(',').unwrap_or(left.len());
            item.push_str(&left[..end]);
            if item.contains(['{', '}']) || item.eq_ignore_ascii_case("null") {
                return None;
            }
            left = &left[end..];
        }
        found.push(item);
        left = if left.is_empty() { left } else { left.strip_prefix(',')? };
    }
    Some(found)
}

/// `= any (?)` as `in (?, ?)` for each list of this size; a value that isn't one has none.
pub fn spread_marks(sql: &str, sizes: &[Option<usize>]) -> String {
    // One that uses a value twice has more marks than values.
    if sql.matches('?').count() != sizes.len() {
        return sql.to_owned();
    }
    let mut parts = sql.split('?');
    let mut out = parts.next().unwrap_or_default().to_owned();
    for (part, size) in parts.zip(sizes) {
        let start = size.and_then(|_| out.to_ascii_lowercase().trim_end_matches('(').trim_end().strip_suffix("= any").map(str::len));
        match (size, start) {
            (Some(size), Some(start)) => {
                out.truncate(start);
                out.push_str(&format!("in ({}", vec!["?"; *size].join(", ")));
            }
            _ => out.push('?'),
        }
        out.push_str(part);
    }
    out
}

/// SQL as Laravel's query builder writes it, which is what a test looks for: `insert into "posts"` of an
/// `INSERT INTO posts` that the application wrote.
pub fn as_built(sql: &str) -> String {
    const WORDS: [&str; 48] = [
        "select", "from", "where", "insert", "into", "values", "update", "set", "delete", "join", "inner", "left", "right", "on", "and", "or", "not", "in", "is", "null", "exists", "order", "group", "by", "having", "limit", "offset", "asc",
        "desc", "as", "returning", "for", "share", "skip", "locked", "nowait", "between", "like", "ilike", "union", "all", "distinct", "conflict", "do", "nothing", "using", "case", "when",
    ];
    let mut out = String::new();
    let mut rest = sql.trim_start();
    // Whether the next name is of a table.
    let mut table = false;
    while let Some(first) = rest.chars().next() {
        let quoted = matches!(first, '"' | '\'' | '`');
        let end = if quoted {
            rest[1..].find(first).map_or(rest.len(), |end| end + 2)
        } else if first.is_alphanumeric() || first == '_' {
            rest.find(|letter: char| !(letter.is_alphanumeric() || letter == '_')).unwrap_or(rest.len())
        } else if first.is_whitespace() {
            rest.find(|letter: char| !letter.is_whitespace()).unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        let (part, after) = rest.split_at(end);
        rest = after;
        if first.is_whitespace() {
            out.push(' ');
            continue;
        }
        let lower = part.to_ascii_lowercase();
        if first == '`' {
            out.push_str(&part.replace('`', "\""));
            table = false;
        } else if WORDS.contains(&lower.as_str()) {
            out.push_str(&lower);
            // `for update`, `do update set` name no table.
            table = matches!(lower.as_str(), "from" | "into" | "join") || lower == "update" && !out.trim_end_matches("update").trim_end().ends_with(['r', 'o']);
        } else if table && !quoted && first.is_alphabetic() {
            out.push_str(&format!("\"{part}\""));
            // The table of a schema: "tenant"."posts".
            table = rest.starts_with('.');
        } else {
            out.push_str(part);
            table = table && part == ".";
        }
    }
    named_as_built(&out)
}

/// Whether the select list ends in `null::text as ` or `'' as `, whose name is of no column: the query reads none there.
fn names_a_literal(sql: &str) -> bool {
    let Some(sql) = sql.trim_end().strip_suffix("as") else { return false };
    let value = sql.trim_end().rsplit([',', '(']).next().unwrap_or_default().trim();
    let value = value.strip_prefix("select ").unwrap_or(value);
    let value = value.split_once("::").map_or(value, |(value, _)| value);
    value.eq_ignore_ascii_case("null") || value.len() > 1 && value.starts_with('\'') && value.ends_with('\'') || value.parse::<f64>().is_ok()
}

/// The columns and the bindings as the builder writes them: `"id" = ?` of an `id = CAST($1 AS uuid)`. An expression
/// that the application wrote stays, with its names quoted.
fn named_as_built(sql: &str) -> String {
    // Those of a query that are no names. The ones that may be a column too are told by the word before them.
    const WORDS: [&str; 87] = [
        "select", "from", "where", "insert", "into", "values", "update", "set", "delete", "join", "inner", "left", "right", "on", "and", "or", "not", "in", "is", "null", "exists", "order", "group", "by", "having", "limit", "offset", "asc",
        "desc", "as", "returning", "for", "share", "skip", "locked", "nowait", "between", "like", "ilike", "union", "all", "distinct", "conflict", "do", "nothing", "using", "case", "when", "then", "else", "end", "with", "recursive", "true",
        "false", "interval", "over", "partition", "filter", "lateral", "nulls", "cross", "full", "outer", "only", "of", "no", "default", "any", "some", "rows", "preceding", "following", "unbounded", "current", "current_timestamp",
        "current_date", "at", "zone", "escape", "within", "ordinality", "except", "intersect", "similar", "epoch", "array",
    ];
    if !["select ", "insert ", "update ", "delete ", "with "].iter().any(|start| sql.get(..start.len()).is_some_and(|head| head.eq_ignore_ascii_case(start))) {
        return sql.to_owned();
    }
    let mut out = String::new();
    let mut rest = sql;
    // The word before, and whether each open parenthesis is the one of a cast.
    let (mut before, mut casts) = (String::new(), Vec::new());
    while let Some(first) = rest.chars().next() {
        let binding = |text: &str| text.strip_prefix('$').map(|number| 1 + number.len() - number.trim_start_matches(|digit: char| digit.is_ascii_digit()).len()).filter(|length| *length > 1);
        if let Some(length) = binding(rest) {
            out.push('?');
            rest = &rest[length..];
            before.clear();
            continue;
        }
        if matches!(first, '"' | '\'') {
            let end = rest[1..].find(first).map_or(rest.len(), |end| end + 2);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            before.clear();
            continue;
        }
        if !(first.is_alphabetic() || first == '_') {
            match first {
                '(' => casts.push(before == "cast"),
                ')' => drop(casts.pop()),
                _ => {}
            }
            if first != ' ' {
                before.clear();
            }
            // A number has no name in it.
            let end = if first.is_numeric() { rest.find(|letter: char| !(letter.is_alphanumeric() || letter == '_')).unwrap_or(rest.len()) } else { first.len_utf8() };
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let end = rest.find(|letter: char| !(letter.is_alphanumeric() || letter == '_')).unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        let lower = word.to_ascii_lowercase();
        rest = after;
        // The cast of a whole binding, which the builder leaves to the database.
        let of_binding = after.strip_prefix('(').filter(|_| lower == "cast").and_then(|inside| {
            let (kind, after) = inside[binding(inside)?..].strip_prefix(" as ")?.split_once(')')?;
            (!kind.contains('(')).then_some(after)
        });
        if let Some(after) = of_binding {
            out.push('?');
            rest = after;
            before.clear();
            continue;
        }
        let dotted = out.ends_with('.') || after.starts_with('.');
        let is_word = WORDS.contains(&lower.as_str()) || matches!((before.as_str(), lower.as_str()), ("no", "key") | ("nulls", "first" | "last") | ("at", "time") | ("current", "row"));
        let is_type = out.ends_with("::") || before == "as" && casts.last() == Some(&true) || after.trim_start().starts_with('\'');
        if before == "no" && lower == "key" {
            // `for no key update` is one of the builder's locks.
            out.truncate(out.len() - "no ".len());
            out.push_str("no key");
        } else if after.starts_with('(') || !dotted && is_word || is_type || before == "as" && names_a_literal(&out) {
            out.push_str(word);
        } else {
            out.push_str(&format!("\"{word}\""));
        }
        before = lower;
    }
    out
}

/// The statuses that Symfony's Response names, of which tests use these.
pub fn status(class: &str, name: &str) -> Option<i64> {
    if class.trim_start_matches('\\') != "Symfony\\Component\\HttpFoundation\\Response" && class.trim_start_matches('\\') != "Illuminate\\Http\\Response" {
        return None;
    }
    Some(match name.strip_prefix("HTTP_")? {
        "OK" => 200,
        "CREATED" => 201,
        "ACCEPTED" => 202,
        "NO_CONTENT" => 204,
        "MOVED_PERMANENTLY" => 301,
        "FOUND" => 302,
        "SEE_OTHER" => 303,
        "NOT_MODIFIED" => 304,
        "TEMPORARY_REDIRECT" => 307,
        "BAD_REQUEST" => 400,
        "UNAUTHORIZED" => 401,
        "PAYMENT_REQUIRED" => 402,
        "FORBIDDEN" => 403,
        "NOT_FOUND" => 404,
        "METHOD_NOT_ALLOWED" => 405,
        "NOT_ACCEPTABLE" => 406,
        "REQUEST_TIMEOUT" => 408,
        "CONFLICT" => 409,
        "GONE" => 410,
        "REQUEST_ENTITY_TOO_LARGE" => 413,
        "UNSUPPORTED_MEDIA_TYPE" => 415,
        "UNPROCESSABLE_ENTITY" => 422,
        "LOCKED" => 423,
        "TOO_MANY_REQUESTS" => 429,
        "INTERNAL_SERVER_ERROR" => 500,
        "NOT_IMPLEMENTED" => 501,
        "BAD_GATEWAY" => 502,
        "SERVICE_UNAVAILABLE" => 503,
        "GATEWAY_TIMEOUT" => 504,
        _ => return None,
    })
}

/// Whether an error of this Rust type is the exception of PHP. None when no name tells it: an error without a type of
/// its own, or one of a crate, which PHP throws as something else.
pub fn is_exception(rust: &str, class: &str) -> Option<bool> {
    let name = rust.split('<').next().unwrap_or(rust).rsplit("::").next().unwrap_or(rust);
    let bare = |name: &str| name.trim_end_matches("Exception").trim_end_matches("Error").to_ascii_lowercase();
    if bare(name) == bare(short(class)) {
        return Some(true);
    }
    // One type per exception: an error of the application with another name is another exception.
    let own = |name: &str| !["laravel", "anyhow", "std", "core", "alloc", "sqlx", "reqwest"].iter().any(|root| name == *root || name.starts_with(&format!("{root}::")) || name.starts_with(&format!("{root}_")));
    (own(rust) && rust.contains("::")).then_some(false)
}

/// The entities of HTML 4.01, each before its letter.
const ENTITIES: &str = "quot \" amp & lt < gt > nbsp \u{a0} iexcl ¡ cent ¢ pound £ curren ¤ yen ¥ brvbar ¦ sect § uml ¨ copy © \
    ordf ª laquo « not ¬ shy \u{ad} reg ® macr ¯ deg ° plusmn ± sup2 ² sup3 ³ acute ´ micro µ para ¶ middot · \
    cedil ¸ sup1 ¹ ordm º raquo » frac14 ¼ frac12 ½ frac34 ¾ iquest ¿ Agrave À Aacute Á Acirc Â Atilde Ã \
    Auml Ä Aring Å AElig Æ Ccedil Ç Egrave È Eacute É Ecirc Ê Euml Ë Igrave Ì Iacute Í Icirc Î Iuml Ï ETH Ð \
    Ntilde Ñ Ograve Ò Oacute Ó Ocirc Ô Otilde Õ Ouml Ö times × Oslash Ø Ugrave Ù Uacute Ú Ucirc Û Uuml Ü \
    Yacute Ý THORN Þ szlig ß agrave à aacute á acirc â atilde ã auml ä aring å aelig æ ccedil ç egrave è \
    eacute é ecirc ê euml ë igrave ì iacute í icirc î iuml ï eth ð ntilde ñ ograve ò oacute ó ocirc ô \
    otilde õ ouml ö divide ÷ oslash ø ugrave ù uacute ú ucirc û uuml ü yacute ý thorn þ yuml ÿ OElig Œ \
    oelig œ Scaron Š scaron š Yuml Ÿ fnof ƒ circ ˆ tilde ˜ Alpha Α Beta Β Gamma Γ Delta Δ Epsilon Ε Zeta Ζ \
    Eta Η Theta Θ Iota Ι Kappa Κ Lambda Λ Mu Μ Nu Ν Xi Ξ Omicron Ο Pi Π Rho Ρ Sigma Σ Tau Τ Upsilon Υ Phi Φ \
    Chi Χ Psi Ψ Omega Ω alpha α beta β gamma γ delta δ epsilon ε zeta ζ eta η theta θ iota ι kappa κ lambda λ \
    mu μ nu ν xi ξ omicron ο pi π rho ρ sigmaf ς sigma σ tau τ upsilon υ phi φ chi χ psi ψ omega ω thetasym ϑ \
    upsih ϒ piv ϖ ensp \u{2002} emsp \u{2003} thinsp \u{2009} zwnj \u{200c} zwj \u{200d} lrm \u{200e} \
    rlm \u{200f} ndash – mdash — lsquo ‘ rsquo ’ sbquo ‚ ldquo “ rdquo ” bdquo „ dagger † Dagger ‡ bull • \
    hellip … permil ‰ prime ′ Prime ″ lsaquo ‹ rsaquo › oline ‾ frasl ⁄ euro € image ℑ weierp ℘ real ℜ \
    trade ™ alefsym ℵ larr ← uarr ↑ rarr → darr ↓ harr ↔ crarr ↵ lArr ⇐ uArr ⇑ rArr ⇒ dArr ⇓ hArr ⇔ forall ∀ \
    part ∂ exist ∃ empty ∅ nabla ∇ isin ∈ notin ∉ ni ∋ prod ∏ sum ∑ minus − lowast ∗ radic √ prop ∝ infin ∞ \
    ang ∠ and ∧ or ∨ cap ∩ cup ∪ int ∫ there4 ∴ sim ∼ cong ≅ asymp ≈ ne ≠ equiv ≡ le ≤ ge ≥ sub ⊂ sup ⊃ \
    nsub ⊄ sube ⊆ supe ⊇ oplus ⊕ otimes ⊗ perp ⊥ sdot ⋅ lceil ⌈ rceil ⌉ lfloor ⌊ rfloor ⌋ lang 〈 rang 〉 loz ◊ \
    spades ♠ clubs ♣ hearts ♥ diams ♦";

/// `html_entity_decode()` with the flags that it has by default, of HTML 4.01. A name that this doesn't have needs PHP.
pub fn entities_decoded(html: &str) -> Result<String> {
    let mut decoded = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(';').filter(|end| *end > 1 && rest[1..*end].bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'#'));
        let Some(end) = end else {
            decoded.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let number = match name.strip_prefix('#') {
            Some(number) => match number.strip_prefix(['x', 'X']) {
                Some(digits) => u32::from_str_radix(digits, 16).ok(),
                None => number.parse().ok(),
            },
            None => None,
        };
        match (name, number.and_then(char::from_u32)) {
            // The control characters, which HTML 4.01 has no entity for.
            (_, Some(letter)) if !letter.is_control() || matches!(letter, '\t' | '\n' | '\r') => decoded.push(letter),
            // HTML 4.01 doesn't have this one.
            ("apos", _) => decoded.push_str("&apos;"),
            _ if name.starts_with('#') => decoded.push_str(&rest[..=end]),
            _ => {
                let mut words = ENTITIES.split(' ');
                match words.by_ref().step_by(2).position(|known| known == name).and_then(|at| ENTITIES.split(' ').nth(at * 2 + 1)) {
                    Some(letter) => decoded.push_str(letter),
                    None => decoded.push_str(&rest[..=end]),
                }
            }
        }
        rest = &rest[end + 1..];
    }
    decoded.push_str(rest);
    Ok(decoded)
}
