//! Playwright's own locators, that the page of Pest gives with `page()->locator()`.
use base64::Engine as _;

use super::value::{Js, quoted};
use super::visit::{
    Answer, Failure, Visit, arg, by_text, failed, fields, flag, in_quotes, lacks, milliseconds,
    say, text, written,
};

impl Visit {
    /// `locate()` of `page.cjs`.
    pub(super) async fn locate(&mut self, steps: &Js, method: &str, args: &[Js]) -> Answer {
        let one = selector(steps)?;
        let page = self.page()?;
        let first = arg(args, 0);
        let last = args.last().unwrap_or(&Js::Undefined);
        let name = format!("locator.{method}");
        match method {
            "click" | "dblclick" => {
                let mut click = self.click_of(last)?;
                if method == "dblclick" {
                    if click.count != 1 {
                        return lacks("a double click with clickCount");
                    }
                    click.count = 2;
                }
                say(&name, page.click_with(&one, &click).await)?;
            }
            "hover" | "check" | "uncheck" | "clear" | "focus" | "scrollIntoViewIfNeeded" => {
                self.only_limit(last)?;
                let done = match method {
                    "hover" => page.hover(&one).await,
                    "check" => page.check(&one).await,
                    "uncheck" => page.uncheck(&one).await,
                    "clear" => page.fill(&one, "").await,
                    "focus" => page.focus(&one).await,
                    _ => {
                        self.attached(&one, &name).await?;
                        page.scroll_into_view(&one).await
                    }
                };
                say(&name, done)?;
            }
            "innerText" => return written(say(&name, page.text(&one).await)?),
            "innerHTML" => return written(say(&name, page.inner_html(&one).await)?),
            "inputValue" => return written(say(&name, page.value(&one).await)?),
            "textContent" => return written(say(&name, page.text_content(&one).await)?),
            "isEnabled" => return truth(say(&name, page.is_enabled(&one).await)?),
            "isDisabled" => return truth(!say(&name, page.is_enabled(&one).await)?),
            "isEditable" => return truth(say(&name, page.is_editable(&one).await)?),
            "isChecked" => return truth(say(&name, page.is_checked(&one).await)?),
            "isVisible" => return truth(say(&name, page.is_visible(&one).await)?),
            "isHidden" => return truth(!say(&name, page.is_visible(&one).await)?),
            "count" => return Ok(Some(say(&name, page.count(&one).await)?.to_string())),
            "allInnerTexts" => return list(&say(&name, page.texts(&one).await)?),
            "allTextContents" => return list(&say(&name, page.text_contents(&one).await)?),
            "boundingBox" => {
                self.attached(&one, &name).await?;
                let place = say(&name, page.bounding_box(&one).await)?;
                let place = place.map_or(Js::Null, |place| {
                    let side = |name: &str, side| (name.to_owned(), Js::Number(side));
                    Js::Map(vec![
                        side("x", place.x),
                        side("y", place.y),
                        side("width", place.width),
                        side("height", place.height),
                    ])
                });
                return place.json().or_else(failed);
            }
            "getAttribute" => {
                let value = say(&name, page.attribute(&one, text(first)?).await)?;
                return value.map_or_else(|| Ok(Some("null".into())), written);
            }
            "fill" => {
                self.only_limit(arg(args, 1))?;
                say(&name, page.fill(&one, &first.string()).await)?;
            }
            "press" => {
                self.only_limit(arg(args, 1))?;
                say(&name, page.press_key(&one, &first.string()).await)?;
            }
            "type" => {
                self.only_limit(arg(args, 1))?;
                say(
                    "locator.pressSequentially",
                    page.type_text(&one, &first.string()).await,
                )?;
            }
            "selectOption" => {
                let choices: Vec<String> = first.items().iter().map(Js::string).collect();
                let choices: Vec<&str> = choices.iter().map(String::as_str).collect();
                say(&name, page.select(&one, &choices).await)?;
            }
            "setInputFiles" => {
                let files = self.files(first)?;
                say(&name, page.set_input_files(&one, &files).await)?;
            }
            "waitFor" => {
                let (state, _) = self.presence(first)?;
                say(&name, page.wait_for(&one, state, true).await)?;
            }
            "dragTo" => {
                self.only_limit(arg(args, 1))?;
                say(&name, page.drag(&one, &selector(first)?).await)?;
            }
            "screenshot" => {
                let one = format!("{one} >> nth=0");
                let shot = match picture(first)? {
                    Some(quality) => page.jpeg_element(&one, quality).await,
                    None => page.screenshot_element(&one).await,
                };
                let shot = base64::engine::general_purpose::STANDARD.encode(say(&name, shot)?);
                return written(shot);
            }
            "evaluateAll" | "tap" | "selectText" => return lacks(name),
            _ => {
                return Err(Failure::Refused(format!(
                    "Unknown locator operation: {method}"
                )));
            }
        }
        Ok(None)
    }

    /// The options of a step that has only its limit here.
    fn only_limit(&self, options: &Js) -> Answer<()> {
        for (name, value) in fields(options)? {
            if name != "timeout" {
                return lacks(format!("a step with {name}"));
            }
            self.page()?.set_timeout(milliseconds(value)?);
        }
        Ok(())
    }

    /// Playwright waits for the element, and then reads it as it is.
    async fn attached(&self, one: &str, name: &str) -> Answer<()> {
        let there = laravel_browser::direct::Presence::Attached;
        say(name, self.page()?.wait_for(one, there, true).await)
    }
}

/// The quality of a JPEG, or `None` for a PNG.
fn picture(options: &Js) -> Answer<Option<u8>> {
    let (mut is_jpeg, mut quality) = (false, None);
    for (name, value) in fields(options)? {
        match (name.as_str(), value) {
            ("type", Js::Text(kind)) if kind == "jpeg" || kind == "png" => is_jpeg = kind == "jpeg",
            ("quality", Js::Number(value))
                if (0.0..=100.0).contains(value) && value.fract() == 0.0 =>
            {
                quality = Some(*value as u8);
            }
            // What it does by itself.
            ("animations", Js::Text(kind)) if kind == "allow" => {}
            ("caret", Js::Text(kind)) if kind == "hide" => {}
            ("scale", Js::Text(kind)) if kind == "device" => {}
            _ => return lacks(format!("a picture with {name}")),
        }
    }
    match (is_jpeg, quality) {
        (true, quality) => Ok(Some(quality.unwrap_or(80))),
        (false, None) => Ok(None),
        (false, Some(_)) => failed("options.quality is unsupported for the png screenshots"),
    }
}

/// The selector that Playwright makes of the steps to a locator.
fn selector(steps: &Js) -> Answer<String> {
    let mut parts = Vec::new();
    for step in steps.list() {
        let (name, given) = (text(arg(step.list(), 0))?, arg(step.list(), 1).list());
        let first = arg(given, 0);
        match name {
            "locator" => {
                if !fields(arg(given, 1))?.is_empty() {
                    return lacks("a locator with options");
                }
                parts.push(text(first)?.to_owned());
            }
            "first" => parts.push("nth=0".into()),
            "last" => parts.push("nth=-1".into()),
            "nth" => match first {
                Js::Number(at) if at.fract() == 0.0 => {
                    parts.push(format!("nth={}", first.string()))
                }
                _ => return lacks("an nth() that is no whole number"),
            },
            "getByText" | "getByLabel" => {
                let selector = by_text(text(first)?, exact(arg(given, 1))?);
                parts.push(if name == "getByLabel" {
                    selector.replacen("internal:text=", "internal:label=", 1)
                } else {
                    selector
                });
            }
            "getByPlaceholder" | "getByAltText" | "getByTitle" => {
                let attribute = match name {
                    "getByPlaceholder" => "placeholder",
                    "getByAltText" => "alt",
                    _ => "title",
                };
                let kind = if exact(arg(given, 1))? { 's' } else { 'i' };
                let value = in_quotes(text(first)?);
                parts.push(format!("internal:attr=[{attribute}={value}{kind}]"));
            }
            "getByTestId" => {
                let id = in_quotes(text(first)?);
                parts.push(format!("internal:testid=[data-testid={id}s]"));
            }
            "getByRole" => parts.push(role(text(first)?, arg(given, 1))?),
            "filter" => {
                for (name, value) in fields(first)? {
                    match (name.as_str(), value) {
                        ("hasText", Js::Text(text)) if !text.is_empty() => {
                            parts.push(format!("internal:has-text={}i", quoted(text)));
                        }
                        ("hasNotText", Js::Text(text)) if !text.is_empty() => {
                            parts.push(format!("internal:has-not-text={}i", quoted(text)));
                        }
                        ("visible", Js::Bool(value)) => parts.push(format!("visible={value}")),
                        _ => return lacks(format!("a filter with {name}")),
                    }
                }
            }
            _ => return lacks(format!("the locator {name}")),
        }
    }
    Ok(parts.join(" >> "))
}

fn exact(options: &Js) -> Answer<bool> {
    let mut exact = false;
    for (name, value) in fields(options)? {
        match (name.as_str(), flag(value)) {
            ("exact", Some(value)) => exact = value,
            _ => return lacks(format!("a locator with {name}")),
        }
    }
    Ok(exact)
}

/// The attributes come in the order that Playwright writes them.
fn role(role: &str, options: &Js) -> Answer<String> {
    let mut selector = format!("internal:role={role}");
    let mut left: Vec<_> = fields(options)?
        .iter()
        .filter(|(name, _)| name != "exact")
        .collect();
    let is_exact = fields(options)?
        .iter()
        .any(|(name, value)| name == "exact" && value.is_true());
    for (known, written) in [
        ("checked", "checked"),
        ("disabled", "disabled"),
        ("selected", "selected"),
        ("expanded", "expanded"),
        ("includeHidden", "include-hidden"),
        ("level", "level"),
        ("name", "name"),
        ("pressed", "pressed"),
    ] {
        let Some(at) = left.iter().position(|(name, _)| name == known) else {
            continue;
        };
        let (_, value) = left.remove(at);
        let value = match value {
            Js::Text(name) if known == "name" => {
                format!("{}{}", in_quotes(name), if is_exact { 's' } else { 'i' })
            }
            Js::Bool(_) | Js::Number(_) if known != "name" => value.string(),
            Js::Text(value) if value == "mixed" => value.clone(),
            _ => return lacks(format!("a role with {known}")),
        };
        selector.push_str(&format!("[{written}={value}]"));
    }
    if let Some((name, _)) = left.first() {
        return lacks(format!("a role with {name}"));
    }
    Ok(selector)
}

fn truth(value: bool) -> Answer {
    Ok(Some(value.to_string()))
}

fn list(texts: &[String]) -> Answer {
    Ok(Some(serde_json::json!(texts).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locator_is_the_selector_that_playwright_writes() {
        let of = |steps: &str| selector(&serde_json::from_str(steps).unwrap()).ok();
        assert_eq!(
            of(r##"[["locator",["#a"]],["getByText",["b \"c\"",{"exact":false}]],["first",[]]]"##)
                .as_deref(),
            Some(r##"#a >> internal:text="b \"c\""i >> nth=0"##)
        );
        assert_eq!(
            of(r#"[["getByRole",["button",{"name":"Save","exact":true,"disabled":false}]],["nth",[2]]]"#)
                .as_deref(),
            Some(r#"internal:role=button[disabled=false][name="Save"s] >> nth=2"#)
        );
        assert_eq!(
            of(r#"[["getByLabel",["Name",{"exact":true}]],["filter",[{"hasText":"x"}]]]"#)
                .as_deref(),
            Some(r#"internal:label="Name"s >> internal:has-text="x"i"#)
        );
        assert_eq!(of(r#"[["filter",[{"has":[]}]]]"#), None);
    }
}
