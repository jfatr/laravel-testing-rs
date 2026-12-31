// The texts of spatie/laravel-translatable: a column keeps one for each language, as JSON. Compiled inside backend.rs.

/// How the package looks for a language that has no text: the one of its settings, and then any.
pub struct Fallback {
    pub locale: Option<String>,
    pub any: bool,
}

fn filled(value: &Value) -> bool {
    !matches!(value, Null) && *value != text("")
}

/// `getTranslations($column)`: those that have a text.
pub fn all(stored: &Value) -> Result<Vec<(Value, Value)>> {
    let read = match stored {
        Null => return Ok(Vec::new()),
        Text(json) => parse_json(json).ok_or("translations that are not JSON")?,
        read => read.clone(),
    };
    match read {
        Null => Ok(Vec::new()),
        Array(texts) => Ok(texts.into_iter().filter(|(_, value)| filled(value)).collect()),
        other => Err(format!("translations that are {}", shown(&other)).into()),
    }
}

/// `getTranslation($column, $locale)`; without `fallback`, only of this language.
pub fn one(stored: &Value, locale: &str, fallback: Option<&Fallback>) -> Result<Value> {
    let texts = all(stored)?;
    if *stored == Null {
        return Ok(Null);
    }
    let of = |locale: &str| texts.iter().find(|(known, _)| *known == text(locale)).map(|(_, value)| value.clone());
    let found = of(locale).or_else(|| {
        let fallback = fallback?;
        fallback.locale.as_deref().and_then(of).or_else(|| texts.first().filter(|_| fallback.any).map(|(_, value)| value.clone()))
    });
    Ok(found.unwrap_or_else(|| text("")))
}

/// What the column stores after `$model->column = $value`: the texts of an array by language, or the one of `locale`.
pub fn set(stored: &Value, locale: &str, value: &Value) -> Result<Value> {
    let given = match value {
        Array(texts) if texts.is_empty() => return Ok(text("[]")),
        Array(texts) if !texts.iter().enumerate().all(|(index, (key, _))| *key == Int(index as i64)) => texts.clone(),
        value => vec![(text(locale), value.clone())],
    };
    let mut kept = stored.clone();
    for (locale, value) in given {
        let mut texts = Array(all(&kept)?);
        texts.put(locale, value)?;
        kept = texts;
    }
    let mut json = String::new();
    encode_json(&kept, &mut json)?;
    Ok(text(&json))
}
