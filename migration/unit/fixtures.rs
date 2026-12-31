// What a test makes for itself besides its rows: files and folders of its temporary folder, and tables that no migration
// has. Compiled inside backend.rs, as steps.rs.

const BLUEPRINT: &str = "Illuminate\\Database\\Schema\\Blueprint";
const COLUMN: &str = "Illuminate\\Database\\Schema\\ColumnDefinition";
const ZIP: &str = "ZipArchive";
const ENCRYPTER: &str = "Illuminate\\Encryption\\Encrypter";
const STRINGS: &str = "Illuminate\\Support\\Str";
const FINDER: &str = "Symfony\\Component\\Process\\ExecutableFinder";

pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let native = |rest: &[Value]| static_call("TemporaryFiles", "nativeWrite", std::iter::once(text(name)).chain(rest.iter().cloned()).collect());
    let exists = |path: &Value| -> Result<bool> { Ok(std::fs::symlink_metadata(string(path)?).is_ok()) };
    Ok(Some(match (name, args) {
        ("mkdir", [path, ..]) => {
            // PHP warns and makes nothing; what the folder has inside stays.
            if exists(path)? { Bool(false) } else { native(args)? }
        }
        // Of a file that isn't there PHP only says no, wherever it would be.
        ("unlink" | "rmdir", [path]) => {
            if exists(path)? { native(args)? } else { Bool(false) }
        }
        ("touch", [_]) | ("rename" | "copy", [_, _]) => native(args)?,
        ("is_link", [path]) => Bool(std::path::Path::new(&string(path)?).is_symlink()),
        // What it makes is the link.
        ("symlink", [to, link]) => native(&[link.clone(), to.clone()])?,
        // unlink() of a link that the test made, by the adapter's name: anything else is a mistake of the test.
        ("removeTestingLink", [path]) => {
            if !std::path::Path::new(&string(path)?).is_symlink() {
                return Err("Expected test symlink".into());
            }
            static_call("TemporaryFiles", "nativeWrite", vec![text("unlink"), path.clone()])?
        }
        // `str()` without a text: what calls the functions of Str.
        ("str", []) => object(STRINGS, Vec::new()),
        ("glob", [pattern]) => {
            let found = paths(&string(pattern)?)?;
            list_of(found.iter().map(|path| text(path)))
        }
        _ => return Ok(None),
    }))
}

/// `glob()` without flags: the paths that exist, in the order of their bytes.
fn paths(pattern: &str) -> Result<Vec<String>> {
    if pattern.contains(['[', '\\']) {
        return Err(format!("glob('{pattern}')").into());
    }
    let mut found = vec![if pattern.starts_with('/') { "/".to_owned() } else { String::new() }];
    for part in pattern.split('/').filter(|part| !part.is_empty()) {
        let mut next = Vec::new();
        for folder in &found {
            let within = |name: &str| if folder.is_empty() || folder.ends_with('/') { format!("{folder}{name}") } else { format!("{folder}/{name}") };
            if !part.contains(['*', '?']) {
                next.push(within(part));
                continue;
            }
            let Ok(entries) = std::fs::read_dir(if folder.is_empty() { "." } else { folder }) else { continue };
            for entry in entries {
                let name = entry?.file_name().to_string_lossy().into_owned();
                // A hidden one only by its dot.
                if (!name.starts_with('.') || part.starts_with('.')) && fits(part.as_bytes(), name.as_bytes()) {
                    next.push(within(&name));
                }
            }
        }
        found = next;
    }
    found.retain(|path| std::fs::symlink_metadata(path).is_ok());
    found.sort();
    Ok(found)
}

fn fits(pattern: &[u8], name: &[u8]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some((b'*', rest)) => (0..=name.len()).any(|at| fits(rest, &name[at..])),
        Some((b'?', rest)) => !name.is_empty() && fits(rest, &name[1..]),
        Some((letter, rest)) => name.first() == Some(letter) && fits(rest, &name[1..]),
    }
}

pub fn construct(class: &str, args: &[Value]) -> Option<Value> {
    match class.trim_start_matches('\\') {
        FINDER if args.is_empty() => Some(object(FINDER, Vec::new())),
        ENCRYPTER if matches!(args, [Text(_)] | [Text(_), Text(_)]) => {
            let cipher = args.get(1).cloned().unwrap_or_else(|| text("aes-128-cbc"));
            Some(object(ENCRYPTER, vec![("key".into(), args[0].clone()), ("cipher".into(), cipher)]))
        }
        ZIP if args.is_empty() => Some(object(ZIP, vec![("path".into(), Null), ("entries".into(), Null)])),
        _ => None,
    }
}

/// A new ZIP file with these entries, stored without compression, which any reader takes.
fn zipped(entries: &[(Value, Value)]) -> Result<Vec<u8>> {
    let size = |bytes: &[u8]| u32::try_from(bytes.len()).map_err(|_| "a ZIP file that large");
    let (mut file, mut index) = (Vec::new(), Vec::new());
    for (_, entry) in entries {
        let (Text(name), Text(content)) = (entry.get(&Int(0))?, entry.get(&Int(1))?) else { return Err("an entry of a ZIP file".into()) };
        let at = size(&file)?;
        // Version 2.0, names in UTF-8, stored, and 1 January 1980, the first day that the format has.
        let mut said = vec![20, 0, 0, 8, 0, 0, 0, 0, 33, 0];
        said.extend(crc32(&content).to_le_bytes());
        said.extend([size(&content)?.to_le_bytes(), size(&content)?.to_le_bytes()].concat());
        said.extend(u16::try_from(name.len())?.to_le_bytes());
        said.extend([0, 0]);
        file.extend(b"PK\x03\x04");
        file.extend(&said);
        file.extend(&name);
        file.extend(&content);
        index.extend(b"PK\x01\x02\x14\0");
        index.extend(&said);
        index.extend([0; 10]);
        index.extend(at.to_le_bytes());
        index.extend(&name);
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

pub fn static_call_of(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if !cfg!(not(php_application)) || short(class) != "Schema" {
        return Ok(None);
    }
    match (name, args) {
        ("create", [table, function @ Callback(_)]) => {
            let table = string(table)?;
            let blueprint = object(BLUEPRINT, vec![("columns".into(), list![]), ("indexes".into(), list![])]);
            invoke(function, vec![blueprint.clone()])?;
            for sql in statements(&table, &blueprint)? {
                run(&sql, "Schema::create()")?;
            }
            super::data::forget_columns(&table);
        }
        ("drop" | "dropIfExists", [table]) => {
            let table = string(table)?;
            run(&format!("drop table {}{}", if name == "drop" { "" } else { "if exists " }, quoted(&table)?), "Schema::drop()")?;
            super::data::forget_columns(&table);
        }
        _ => return Ok(None),
    }
    Ok(Some(Null))
}

fn run(sql: &str, who: &str) -> Result<()> {
    let connection = super::data::connection()?;
    wait(connection.query(laravel::db::AssertSqlSafe(sql.to_owned())).unprepared()).map_err(|error| format!("{who}: {error:#}"))?;
    Ok(())
}

fn quoted(name: &str) -> Result<String> {
    if name.is_empty() || name.contains(['"', '\0', '.']) {
        return Err(format!("a table or a column named {name}").into());
    }
    Ok(format!("\"{name}\""))
}

pub fn method_of(target: &Value, class: &str, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    match class {
        FINDER => match (name, args) {
            ("find", [program, rest @ ..]) if rest.len() <= 1 => {
                let program = string(program)?;
                let folders = std::env::var_os("PATH").unwrap_or_default();
                let found = std::env::split_paths(&folders).map(|folder| folder.join(&program)).find(|path| runs(path));
                Ok(Some(found.map_or_else(|| rest.first().cloned().unwrap_or(Null), |path| text(&path.display().to_string()))))
            }
            _ => Ok(None),
        },
        ENCRYPTER => {
            let Text(key) = property(properties, "key") else { return Err("the key of an encrypter".into()) };
            let encrypter = || super::encrypter_of(key.as_slice(), &string(property(properties, "cipher"))?);
            let value = match (name, args) {
                ("encryptString", [value]) => text(&encrypter()?.encrypt_string(&string(value)?).map_err(|error| error.to_string())?),
                ("decryptString", [value]) => text(&encrypter()?.decrypt_string(&string(value)?).map_err(|error| format!("DecryptException: {error}"))?),
                ("getKey", []) => property(properties, "key").clone(),
                _ => return Err(format!("needs PHP (->{name}() of an encrypter)").into()),
            };
            Ok(Some(value))
        }
        ZIP => {
            let value = match (name, args) {
                ("open", [path, flags @ ..]) if flags.len() <= 1 => {
                    let flags = flags.first().map_or(Ok(0), int_of)?;
                    let there = std::fs::metadata(string(path)?).is_ok_and(|file| file.len() > 0);
                    let reads = there && matches!(flags, 0 | 16);
                    if reads {
                        super::spreadsheets::Zip::open(&string(path)?)?;
                    } else if !matches!(flags, 1 | 8 | 9) || there && flags & 8 == 0 {
                        return Err("needs PHP (ZipArchive::open() of a file to add to)".into());
                    }
                    set_property(target, "path", path.clone());
                    set_property(target, "entries", if reads { Null } else { list![] });
                    Bool(true)
                }
                ("getFromName", [name]) if *property(properties, "path") != Null && *property(properties, "entries") == Null => {
                    super::spreadsheets::Zip::open(&string(property(properties, "path"))?)?.read(&string(name)?)?.map_or(Bool(false), Text)
                }
                ("close", []) if *property(properties, "path") != Null && *property(properties, "entries") == Null => {
                    set_property(target, "path", Null);
                    Bool(true)
                }
                ("addFromString", [name @ Text(_), content @ Text(_)]) if *property(properties, "path") != Null && *property(properties, "entries") != Null => {
                    let mut entries = property(properties, "entries").clone();
                    entries.push_item(list![name.clone(), content.clone()])?;
                    set_property(target, "entries", entries);
                    Bool(true)
                }
                ("close", []) if *property(properties, "path") != Null => {
                    let written = zipped(&array_items(property(properties, "entries").clone()))?;
                    super::php("file_put_contents($path, $content)", vec![property(properties, "path").clone(), Text(written)])?;
                    set_property(target, "path", Null);
                    Bool(true)
                }
                _ => return Err(format!("needs PHP (ZipArchive->{name}())").into()),
            };
            Ok(Some(value))
        }
        STRINGS => static_call("Str", name, args.to_vec()).map(Some),
        BLUEPRINT => blueprint(target, properties, name, args).map(Some),
        COLUMN => {
            let value = match (name, args) {
                ("nullable" | "unique" | "index" | "primary", []) => Bool(true),
                ("nullable", [value @ Bool(_)]) => value.clone(),
                ("default", [value @ (Text(_) | Int(_) | Bool(_))]) => value.clone(),
                ("useCurrent", []) => Bool(true),
                ("unsigned", []) => return Ok(Some(target.clone())),
                _ => return Err(format!("needs PHP (->{name}() of a column of a table that the test makes)").into()),
            };
            set_property(target, name, value);
            Ok(Some(target.clone()))
        }
        _ => Ok(None),
    }
}

fn runs(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
}

/// `$table->string('name', 50)`: the type is the one that Laravel's grammar of PostgreSQL gives.
fn blueprint(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    let columns = property(properties, "columns").clone();
    let add = |mut columns: Value, column: &str, kind: &str, more: &[(&str, Value)]| -> Result<(Value, Value)> {
        let mut parts = vec![("name".to_owned(), text(column)), ("type".to_owned(), text(kind))];
        parts.extend(["nullable", "unique", "index", "primary", "default", "useCurrent"].map(|part| (part.to_owned(), more.iter().find(|(name, _)| *name == part).map_or(Null, |(_, value)| value.clone()))));
        let made = object(COLUMN, parts);
        columns.push_item(made.clone())?;
        Ok((columns, made))
    };
    let number = |at: usize, other: i64| args.get(at).map_or(Ok(other), int_of);
    let kind = match name {
        "id" | "bigIncrements" => "bigserial".to_owned(),
        "increments" => "serial".to_owned(),
        "string" => format!("varchar({})", number(1, 255)?),
        "char" => format!("char({})", number(1, 255)?),
        "text" | "mediumText" | "longText" => "text".to_owned(),
        "tinyInteger" | "unsignedTinyInteger" | "smallInteger" | "unsignedSmallInteger" => "smallint".to_owned(),
        "integer" | "unsignedInteger" | "mediumInteger" | "unsignedMediumInteger" => "integer".to_owned(),
        "bigInteger" | "unsignedBigInteger" | "foreignId" => "bigint".to_owned(),
        "boolean" | "json" | "jsonb" | "date" => name.to_owned(),
        "uuid" | "foreignUuid" => "uuid".to_owned(),
        "decimal" => format!("decimal({}, {})", number(1, 8)?, number(2, 2)?),
        "timestamp" | "dateTime" => format!("timestamp({}) without time zone", number(1, 0)?),
        "timestampTz" | "dateTimeTz" => format!("timestamp({}) with time zone", number(1, 0)?),
        "timestamps" | "softDeletes" if args.is_empty() => {
            let mut columns = columns;
            for column in if name == "timestamps" { &["created_at", "updated_at"][..] } else { &["deleted_at"][..] } {
                columns = add(columns, column, "timestamp(0) without time zone", &[("nullable", Bool(true))])?.0;
            }
            set_property(target, "columns", columns);
            return Ok(Null);
        }
        "index" | "unique" | "primary" if args.len() == 1 => {
            let mut indexes = property(properties, "indexes").clone();
            let over = if let Array(_) = &args[0] { args[0].clone() } else { list![args[0].clone()] };
            indexes.push_item(list![name, over])?;
            set_property(target, "indexes", indexes);
            return Ok(Null);
        }
        _ => return Err(format!("needs PHP ($table->{name}() of a table that the test makes)").into()),
    };
    let column = match args.first() {
        Some(column) => string(column)?,
        None if name == "id" || name == "uuid" => name.to_owned(),
        None => return Err(format!("$table->{name}() without a name").into()),
    };
    let key: &[(&str, Value)] = if kind.ends_with("serial") { &[("primary", Bool(true))] } else { &[] };
    let (columns, made) = add(columns, &column, &kind, key)?;
    set_property(target, "columns", columns);
    Ok(made)
}

fn statements(table: &str, blueprint: &Value) -> Result<Vec<String>> {
    let (_, properties) = plain_object(blueprint).ok_or("a table")?;
    let mut columns = Vec::new();
    let mut indexes: Vec<(String, Vec<String>)> = Vec::new();
    for (_, column) in array_items(property(&properties, "columns").clone()) {
        let (_, column) = plain_object(&column).ok_or("a column")?;
        let name = string(property(&column, "name"))?;
        let mut sql = format!("{} {}", quoted(&name)?, string(property(&column, "type"))?);
        sql += if property(&column, "nullable").truthy() { " null" } else { " not null" };
        match property(&column, "default") {
            Null if property(&column, "useCurrent").truthy() => sql += " default CURRENT_TIMESTAMP",
            Null => {}
            value => {
                let written = if let Bool(value) = value { i64::from(*value).to_string() } else { string(value)? };
                sql += &format!(" default '{}'", written.replace('\'', "''"));
            }
        }
        columns.push(sql);
        for kind in ["primary", "unique", "index"] {
            if property(&column, kind).truthy() {
                indexes.push((kind.to_owned(), vec![name.clone()]));
            }
        }
    }
    for (_, index) in array_items(property(&properties, "indexes").clone()) {
        let parts = array_items(index);
        let over = array_items(parts[1].1.clone()).iter().map(|(_, column)| string(column)).collect::<Result<_>>()?;
        indexes.push((string(&parts[0].1)?, over));
    }
    let of = quoted(table)?;
    let mut all = vec![format!("create table {of} ({})", columns.join(", "))];
    for (kind, over) in indexes {
        let named = quoted(&format!("{table}_{}_{kind}", over.join("_")).to_lowercase().replace(['-', '.'], "_"))?;
        let over = over.iter().map(|column| quoted(column)).collect::<Result<Vec<_>>>()?.join(", ");
        all.push(match kind.as_str() {
            "primary" => format!("alter table {of} add primary key ({over})"),
            "unique" => format!("alter table {of} add constraint {named} unique ({over})"),
            _ => format!("create index {named} on {of} ({over})"),
        });
    }
    Ok(all)
}
