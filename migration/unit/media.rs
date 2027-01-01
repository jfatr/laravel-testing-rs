// The files that spatie/laravel-medialibrary keeps for the models: their rows and what is in their disk. Compiled inside
// backend.rs, as packages.rs. What the application says in PHP of its files (the class of their places, their collections)
// comes in `MEDIA`, written by browser-app.php.
use super::answers::property as of;
use super::data::has_own;

const ADDER: &str = "Spatie\\MediaLibrary\\MediaCollections\\FileAdder";

/// The extensions that the package takes in no part of a name.
const REFUSED: [&str; 23] = [
    "php", "php3", "php4", "php5", "php6", "php7", "php8", "phtml", "phtm", "pht", "phps", "phar", "shtml", "shtm", "stm", "htaccess", "htpasswd", "cgi", "pl", "asp", "aspx", "jsp", "jspx",
];

type Files = (&'static str, &'static str, &'static [(&'static str, &'static str, &'static str, i64, &'static [&'static str])], &'static [&'static str], &'static str, &'static str, &'static str);

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if let Some((class, properties)) = plain_object(target) {
        return if class == ADDER { adder(target, &properties, name, args).map(Some) } else { Ok(None) };
    }
    let Some(found) = model(target) else { return Ok(None) };
    if let Some(files) = crate::app_facts::MEDIA.iter().find(|entry| entry.0 == found.class) {
        return if has_own(info(&found.class)?, name) { Ok(None) } else { of_model(target, files, name, args) };
    }
    if crate::app_facts::MEDIA.iter().any(|entry| entry.1 == found.class) && !has_own(info(&found.class)?, name) {
        return of_file(target, name, args);
    }
    Ok(None)
}

/// A method of a model that has files.
fn of_model(model: &Value, files: &'static Files, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let collection = || args.first().cloned().unwrap_or_else(|| text("default"));
    let adding = |content: Vec<u8>, file: Value, name: Value, path: Value| {
        object(ADDER, vec![
            ("model".into(), model.clone()),
            ("content".into(), Text(content)),
            ("file".into(), file),
            ("name".into(), name),
            ("path".into(), path),
            ("properties".into(), list![]),
            ("order".into(), Null),
        ])
    };
    let part = |path: &Value, part: &str| php(&format!("pathinfo($path, {part})"), vec![path.clone()]);
    Ok(Some(match (name, args) {
        // The name of its temporary file, which nobody chooses.
        ("addMediaFromString", [content]) => adding(bytes_of(content)?, text("text.txt"), php("'media-library'.Str::random(6)", Vec::new())?, Null),
        ("addMedia", [path @ Text(_)]) => {
            let content = std::fs::read(string(path)?).map_err(|error| format!("needs PHP (the file {}: {error})", shown(path)))?;
            adding(content, part(path, "PATHINFO_BASENAME")?, part(path, "PATHINFO_FILENAME")?, path.clone())
        }
        ("addMedia", [file]) if plain_object(file).is_some() => {
            let called = php("$file->getClientOriginalName()", vec![file.clone()])?;
            adding(bytes_of(&php("$file->get()", vec![file.clone()])?)?, called.clone(), part(&called, "PATHINFO_FILENAME")?, Null)
        }
        ("getMedia", rest) if rest.len() <= 2 => {
            let kept = php(
                "$model->media->filter(fn ($file) => $collection === '*' || $file->collection_name === $collection)->sortBy('order_column')->values()",
                vec![model.clone(), collection()],
            )?;
            match rest.get(1) {
                None => kept,
                Some(filter @ Callback(_)) => php("$files->filter($filter)", vec![kept, filter.clone()])?,
                Some(Array(wanted)) if wanted.is_empty() => kept,
                Some(wanted) => php(
                    "$files->filter(fn ($file) => collect($wanted)->every(fn ($value, $key) => $file->getCustomProperty($key) === $value))",
                    vec![kept, wanted.clone()],
                )?,
            }
        }
        ("getFirstMedia", rest) if rest.len() <= 2 => php("$files->first()", vec![asked(model, files, "getMedia", args)?])?,
        ("getLastMedia", rest) if rest.len() <= 2 => php("$files->last()", vec![asked(model, files, "getMedia", args)?])?,
        ("hasMedia", rest) if rest.len() <= 2 => Bool(int_of(&php("$files->count()", vec![asked(model, files, "getMedia", args)?])?)? > 0),
        ("getFirstMediaUrl" | "getFirstMediaPath", rest) if rest.len() <= 1 => {
            let first = asked(model, files, "getFirstMedia", args)?;
            if first == Null {
                return Err(format!("needs PHP (->{name}() of a collection without files)").into());
            }
            of_file(&first, if name == "getFirstMediaUrl" { "getUrl" } else { "getPath" }, &[])?.ok_or("a file")?
        }
        ("clearMediaCollection", rest) if rest.len() <= 1 => {
            php("$files->each(fn ($file) => $file->delete())", vec![asked(model, files, "getMedia", args)?])?;
            php("$model->unsetRelation('media')", vec![model.clone()])?;
            model.clone()
        }
        ("deleteMedia", [file]) => {
            let found = php("$model->media->find($file instanceof \\Illuminate\\Database\\Eloquent\\Model ? $file->getKey() : $file)", vec![model.clone(), file.clone()])?;
            if found == Null {
                return Err("needs PHP (->deleteMedia() of a file that the model doesn't have)".into());
            }
            php("$file->delete()", vec![found])?;
            Null
        }
        (name, _) if name.contains("Media") && !matches!(name, "media" | "getMediaModel") => return Err(format!("needs PHP (->{name}() of the files of {})", short(files.0)).into()),
        _ => return Ok(None),
    }))
}

fn asked(model: &Value, files: &'static Files, name: &str, args: &[Value]) -> Result<Value> {
    of_model(model, files, name, args)?.ok_or_else(|| format!("->{name}()").into())
}

/// `->usingFileName()` and the others, until the file goes to its collection.
fn adder(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    let with = |changed: &str, value: Value| {
        object(ADDER, properties.iter().map(|(name, before)| (name.clone(), if name == changed { value.clone() } else { before.clone() })).collect())
    };
    match (name, args) {
        ("usingFileName" | "setFileName", [file]) => Ok(with("file", file.clone())),
        ("usingName" | "setName", [name]) => Ok(with("name", name.clone())),
        ("withCustomProperties", [properties]) => Ok(with("properties", properties.clone())),
        ("setOrder", [order]) => Ok(with("order", order.clone())),
        ("preservingOriginal", [] | [Bool(true)]) => Ok(with("path", Null)),
        ("preservingOriginal", [Bool(false)]) => Ok(target.clone()),
        ("toMediaCollection" | "toMediaLibrary", rest) if rest.len() <= 2 => added(properties, rest),
        _ => Err(format!("needs PHP (->{name}() of a file that is added)").into()),
    }
}

fn added(given: &[(String, Value)], args: &[Value]) -> Result<Value> {
    let owner = of(given, "model");
    let class = model(owner).ok_or("expected a model")?.class;
    let files = crate::app_facts::MEDIA.iter().find(|entry| entry.0 == class).ok_or("a model with files")?;
    let &(_, kept_as, collections, converted, _, _, why) = files;
    if !why.is_empty() {
        return Err(format!("needs PHP (a file of {}: {why})", short(&class)).into());
    }
    if php("$model->exists", vec![owner.clone()])? != Bool(true) {
        return Err("needs PHP (a file of a model that is not saved)".into());
    }
    let Some(&(disk, disk_of_derived, most, _)) = crate::app_facts::MEDIA_SETTINGS.first() else { return Err("needs PHP (the package of files)".into()) };
    let configured = |key: &str, fact: &str| match php("config($key)", vec![text(key)]) {
        Ok(Text(named)) => Text(named),
        _ => text(fact),
    };
    let collection = args.first().map_or_else(|| Ok("default".to_owned()), string)?;
    let known = collections.iter().find(|(name, ..)| *name == collection);
    let own = |disk: &'static str| (!disk.is_empty()).then(|| text(disk));
    let disk = match args.get(1).filter(|disk| **disk != text("")) {
        Some(disk) => disk.clone(),
        None => known.and_then(|known| own(known.1)).unwrap_or_else(|| configured("media-library.disk_name", disk)),
    };
    let derived = known.and_then(|known| own(known.2)).or_else(|| Some(configured("media-library.conversions_disk_name", disk_of_derived)).filter(|disk| *disk != text(""))).unwrap_or_else(|| disk.clone());
    let content = bytes_of(of(given, "content"))?;
    if content.len() as i64 > most {
        return Err("needs PHP (a file that is too big for the package)".into());
    }
    let mime = kind_of(&content)?;
    if known.is_some_and(|known| !known.4.is_empty() && !known.4.contains(&mime)) {
        return Err(format!("needs PHP (a file of the type {mime}, which the collection {collection} refuses with an exception)").into());
    }
    if converted.contains(&if known.is_some() { collection.as_str() } else { "*" }) && !(mime.starts_with("text/") || matches!(mime, "application/json" | "application/zip" | "application/x-empty")) {
        return Err(format!("needs PHP (what is made of a file of the collection {collection})").into());
    }
    let order = match of(given, "order") {
        Null => int_of(&php("(int) $model->media()->max('order_column')", vec![owner.clone()])?)? + 1,
        order => int_of(order)?,
    };
    let file = php(
        "$model->media()->create(['uuid' => (string) Str::uuid(), 'name' => $name, 'file_name' => $file, 'disk' => $disk, 'conversions_disk' => $derived, 'collection_name' => $collection, 'mime_type' => $mime, 'size' => $size, 'order_column' => $order, 'custom_properties' => $properties, 'generated_conversions' => [], 'responsive_images' => [], 'manipulations' => []])",
        vec![owner.clone(), of(given, "name").clone(), text(&safe(&string(of(given, "file"))?)?), disk.clone(), derived, text(&collection), text(mime), Int(content.len() as i64), Int(order), of(given, "properties").clone()],
    )?;
    if model(&file).is_none_or(|file| file.class != kept_as) {
        return Err("expected the row of a file".into());
    }
    php("Storage::disk($disk)->put($path, $content)", vec![disk, text(&place(&file)?), Text(content)])?;
    if let path @ Text(_) = of(given, "path") {
        std::fs::remove_file(string(path)?).ok();
    }
    // A collection that keeps some lets go of the oldest ones.
    if let Some(most) = known.map(|known| known.3).filter(|most| *most > 0) {
        php(
            "$model->media()->where('collection_name', $collection)->where('id', '!=', $file->id)->orderByDesc('id')->get()->slice($rest)->each(fn ($old) => $old->delete())",
            vec![owner.clone(), text(&collection), file.clone(), Int(most - 1)],
        )?;
    }
    Ok(file)
}

/// A method of the row of a file.
fn of_file(file: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let disk = || attribute(file, "disk");
    Ok(Some(match (name, args) {
        ("getPathRelativeToRoot", []) => text(&place(file)?),
        ("getPath", []) => php("Storage::disk($disk)->path($path)", vec![disk()?, text(&place(file)?)])?,
        ("getUrl", []) if crate::app_facts::MEDIA_SETTINGS.first().is_some_and(|settings| settings.3) => php("Storage::disk($disk)->url($path)", vec![disk()?, text(&place(file)?)])?,
        ("getCustomProperty", [property]) => php("Arr::get($file->custom_properties, $property)", vec![file.clone(), property.clone()])?,
        ("getCustomProperty", [property, default]) => php("Arr::get($file->custom_properties, $property, $default)", vec![file.clone(), property.clone(), default.clone()])?,
        ("hasCustomProperty", [property]) => php("Arr::has($file->custom_properties, $property)", vec![file.clone(), property.clone()])?,
        // Its file goes with its row, which the evaluator deletes next: one that is only marked as deleted keeps it.
        ("delete", []) if super::data::soft_deletes(info(&model(file).ok_or("expected a model")?.class)?) => return Ok(None),
        ("delete" | "forceDelete", []) => {
            let place = place(file)?;
            let folder = place.rsplit_once('/').map(|(folder, _)| folder).ok_or("needs PHP (a file without a folder of its own)")?;
            // The folder may have the files of others.
            let named = attribute(file, "file_name")?;
            let files = || php("Storage::disk($disk)->allFiles($folder)", vec![disk()?, text(folder)]).map(array_items);
            for (_, path) in files()? {
                if string(&path)?.rsplit('/').next() == Some(string(&named)?.as_str()) {
                    php("Storage::disk($disk)->delete($path)", vec![disk()?, path])?;
                }
            }
            if files()?.is_empty() {
                php("Storage::disk($disk)->deleteDirectory($folder)", vec![disk()?, text(folder)])?;
            }
            return Ok(None);
        }
        ("getPathRelativeToRoot" | "getPath" | "getUrl" | "getFullUrl" | "getTemporaryUrl" | "stream" | "copy" | "move", _) => return Err(format!("needs PHP (->{name}() of a file)").into()),
        _ => return Ok(None),
    }))
}

/// Where the file is in its disk.
fn place(file: &Value) -> Result<String> {
    let kept_as = model(file).ok_or("expected a model")?.class;
    let has = |column: &str| attribute(file, column).is_ok_and(|value| value != Null);
    let columns = |place: &str| place.split('{').skip(1).filter_map(|rest| rest.split_once('}').map(|(column, _)| column.to_owned())).collect::<Vec<_>>();
    let collection = string(&attribute(file, "collection_name")?)?;
    let mut places: Vec<&str> = crate::app_facts::MEDIA.iter().filter(|entry| entry.1 == kept_as).map(|entry| if collection == "default" { entry.4 } else { entry.5 }).filter(|place| columns(place).iter().all(|column| has(column))).collect();
    places.dedup();
    places.sort_unstable();
    places.dedup();
    let [place] = places.as_slice() else { return Err("needs PHP (the place of a file)".into()) };
    let mut path = (*place).to_owned();
    for column in columns(place) {
        path = path.replace(&format!("{{{column}}}"), &string(&attribute(file, &column)?)?);
    }
    Ok(path + &string(&attribute(file, "file_name")?)?)
}

/// `FileAdder::defaultSanitizer()`.
fn safe(name: &str) -> Result<String> {
    let name: String = name.chars().filter(|letter| !letter.is_control()).map(|letter| if letter.is_whitespace() || matches!(letter, '#' | '/' | '\\') { '-' } else { letter }).collect();
    if name.to_lowercase().split('.').skip(1).any(|part| REFUSED.contains(&part)) {
        return Err(format!("needs PHP (a file called {name}, which the package refuses with an exception)").into());
    }
    Ok(name)
}

/// Whether these are lines of plain words with a semicolon between them, as many in each one: PHP knows a CSV only by its
/// commas. The first word is none of the marks that a format begins with.
fn is_table(words: &str) -> bool {
    let fields = |line: &str| line.split(';').count();
    let mut lines = words.lines().peekable();
    let Some(first) = lines.peek().copied() else { return false };
    let begins = first.split(';').next().unwrap_or_default();
    begins.chars().count() > 3
        && begins.chars().all(char::is_alphanumeric)
        && begins.starts_with(char::is_alphabetic)
        && fields(first) > 1
        && lines.all(|line| fields(line) == fields(first) && line.split(';').all(|field| !field.is_empty() && field.chars().all(|letter| letter.is_alphanumeric() || " .-".contains(letter))))
}

/// What PHP says that these bytes are, for those of which there is no doubt.
fn kind_of(content: &[u8]) -> Result<&'static str> {
    let starts = |start: &[u8]| content.starts_with(start);
    Ok(match std::str::from_utf8(content) {
        _ if content.is_empty() => "application/x-empty",
        _ if starts(b"%PDF-") => "application/pdf",
        _ if starts(b"\x89PNG\r\n\x1a\n") => "image/png",
        _ if starts(b"\xff\xd8\xff") => "image/jpeg",
        _ if starts(b"GIF8") => "image/gif",
        // A document of an office is one too, and PHP tells them apart by what comes next.
        _ if starts(b"PK\x03\x04") && !content.windows(5).any(|name| name == b"word/" || name == b"_rels" || name == b"[Cont") && content.len() > 64 => "application/zip",
        // A certificate, or one with its key (PKCS#12), in DER: a sequence as long as it says. PHP knows no type for it.
        _ if matches!(content, [0x30, 0x82, high, low, rest @ ..] if rest.len() == usize::from(*high) << 8 | usize::from(*low)) => "application/octet-stream",
        Ok(words) if words.starts_with("<?xml") => "text/xml",
        Ok(words) if words.starts_with(['{', '[']) && parse_json(content).is_some() => "application/json",
        Ok(words) if words.starts_with("-----BEGIN ") => {
            let first = words.lines().next().unwrap_or_default();
            let known = crate::factories::PEM_TYPES.iter().find(|(line, kind)| *line == first && !kind.is_empty());
            known.ok_or("needs PHP (the type of what is in a file)")?.1
        }
        Ok(words) if is_table(words) => "text/plain",
        // Lines with commas may be a CSV, which one line never is.
        Ok(words) if words.starts_with(|letter: char| letter.is_alphanumeric()) && !words.contains(['<', '{', '\0', ';']) && !(words.contains(',') && words.trim_end().contains('\n')) => "text/plain",
        _ => return Err("needs PHP (the type of what is in a file)".into()),
    })
}
