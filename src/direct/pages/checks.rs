//! The checks of a page: what each compares, and its message, as in `page.cjs`.
use reqwest::Url;

use laravel_browser::Regex;

use super::value::Js;
use super::visit::{Answer, Failure, Visit, by_text, failed, lacks, say, text};

/// The parts of an address by the names that JavaScript gives them.
struct Address(Url);

impl Address {
    fn read(url: &str) -> Answer<Self> {
        Url::parse(url)
            .map(Self)
            .or_else(|error| failed(format!("Invalid URL {url}: {error}")))
    }

    fn path(&self) -> &str {
        self.0.path()
    }

    fn port(&self) -> String {
        self.0
            .port()
            .map(|port| port.to_string())
            .unwrap_or_default()
    }

    fn host(&self) -> &str {
        self.0.host_str().unwrap_or_default()
    }

    /// Without its sign, which an empty one doesn't have.
    fn fragment(&self) -> &str {
        self.0.fragment().unwrap_or_default()
    }

    fn origin(&self) -> String {
        self.0.origin().ascii_serialization()
    }

    /// The names that PHP's `parse_str()` gives, with the last value of each. A bracketed one is a list.
    fn query(&self) -> Vec<(String, Js)> {
        let mut found: Vec<(String, Js)> = Vec::new();
        for (raw, value) in self.0.query_pairs() {
            let name = raw
                .trim_start_matches(' ')
                .split('\0')
                .next()
                .unwrap_or_default();
            let bracket = name.find('[').filter(|at| *at > 0);
            let nested = bracket.filter(|at| name[at + 1..].contains(']'));
            let key = nested
                .map_or(name, |at| &name[..at])
                .replace([' ', '.', '['], "_");
            if key.is_empty() {
                continue;
            }
            let value = Js::Text(value.into_owned());
            let known = found.iter().position(|(name, _)| *name == key);
            let value = match (nested, known.map(|at| &mut found[at].1)) {
                (Some(_), Some(Js::List(items))) => {
                    items.push(value);
                    continue;
                }
                (Some(_), _) => Js::List(vec![value]),
                (None, _) => value,
            };
            match known {
                Some(at) => found[at].1 = value,
                None => found.push((key, value)),
            }
        }
        found
    }
}

/// `*` stands for anything, as in Pest, and the rest is literal.
fn matches(pattern: &Js, actual: &str) -> Answer<bool> {
    let parts: Vec<String> = text(pattern)?.split('*').map(regex_literal).collect();
    let pattern = format!("^{}\n?$", parts.join("[^\n]*"));
    match Regex::new(&pattern) {
        Ok(pattern) => Ok(pattern.is_match(actual)),
        Err(error) => failed(error.to_string()),
    }
}

fn regex_literal(text: &str) -> String {
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || !letter.is_ascii();
    text.chars()
        .map(|letter| match letter {
            letter if is_plain(letter) => letter.to_string(),
            letter => format!("\\x{{{:x}}}", u32::from(letter)),
        })
        .collect()
}

fn check(holds: bool, message: impl FnOnce() -> String) -> Answer<()> {
    if holds { Ok(()) } else { failed(message()) }
}

/// The text of a check that PHP would refuse if it were empty.
fn part(wanted: &Js) -> Answer<&str> {
    text(wanted)
}

impl Visit {
    pub(super) async fn check(&mut self, method: &str, a: &Js, b: &Js, c: &Js) -> Answer<()> {
        let none = Js::Undefined;
        let shown = a.string();
        let url = self.url().unwrap_or_default();
        match method {
            "assertPathIs" => {
                let at = Address::read(&url)?;
                check(matches(a, at.path())?, || {
                    format!(
                        "Actual path [{}] does not equal expected path [{shown}].",
                        at.path()
                    )
                })
            }
            "assertPathIsNot" => {
                let at = Address::read(&url)?;
                check(a.text() != Some(at.path()), || {
                    format!("Path [{shown}] should not equal the actual value.")
                })
            }
            "assertPathBeginsWith" | "assertPathEndsWith" | "assertPathContains" => {
                let at = Address::read(&url)?;
                let wanted = part(a)?;
                let (holds, what) = match method {
                    "assertPathBeginsWith" => (
                        !wanted.is_empty() && at.path().starts_with(wanted),
                        "begin with",
                    ),
                    "assertPathEndsWith" => (
                        !wanted.is_empty() && at.path().ends_with(wanted),
                        "end with",
                    ),
                    _ => (at.path().contains(wanted), "contain"),
                };
                check(holds, || {
                    format!("Actual path [{}] does not {what} [{shown}].", at.path())
                })
            }
            "assertUrlIs" => {
                let at = Address::read(&url)?;
                let actual = if part(a)?.starts_with('/') {
                    at.path().to_owned()
                } else {
                    format!("{}{}", at.origin(), at.path())
                        .trim_end_matches('/')
                        .to_owned()
                };
                check(matches(a, &actual)?, || {
                    format!("Actual URL [{actual}] does not equal expected URL [{shown}].")
                })
            }
            "assertSchemeIs" => {
                let at = Address::read(&url)?;
                check(matches(a, at.0.scheme())?, || {
                    format!("Unexpected scheme [{}:].", at.0.scheme())
                })
            }
            "assertSchemeIsNot" => {
                let at = Address::read(&url)?;
                check(a.text() != Some(at.0.scheme()), || {
                    format!("Unexpected scheme [{shown}].")
                })
            }
            "assertHostIs" => {
                let at = Address::read(&url)?;
                check(matches(a, at.host())?, || {
                    format!(
                        "Actual host [{}] does not equal expected host [{shown}].",
                        at.host()
                    )
                })
            }
            "assertHostIsNot" => {
                let at = Address::read(&url)?;
                check(a.text() != Some(at.host()), || {
                    format!("Unexpected host [{shown}].")
                })
            }
            "assertPortIs" | "assertPortIsNot" => {
                let port = Address::read(&url)?.port();
                let actual = if port.is_empty() { "80" } else { &port };
                if method == "assertPortIsNot" {
                    return check(a.text() != Some(actual), || {
                        format!("Unexpected port [{shown}].")
                    });
                }
                check(matches(a, actual)?, || {
                    format!("Actual port [{port}] does not equal expected port [{shown}].")
                })
            }
            "assertFragmentIs" | "assertFragmentBeginsWith" | "assertFragmentIsNot" => {
                let at = Address::read(&url)?;
                let actual = at.fragment();
                let sign = if actual.is_empty() { "" } else { "#" };
                match method {
                    "assertFragmentIs" => check(matches(a, actual)?, || {
                        format!(
                            "Actual fragment [{sign}{actual}] does not equal expected fragment [{shown}]."
                        )
                    }),
                    "assertFragmentBeginsWith" => {
                        let wanted = part(a)?;
                        check(!wanted.is_empty() && actual.starts_with(wanted), || {
                            format!(
                                "Actual fragment [{sign}{actual}] does not begin with [{shown}]."
                            )
                        })
                    }
                    _ => check(a.text() != Some(actual), || {
                        format!("Unexpected fragment [{shown}].")
                    }),
                }
            }
            "assertQueryStringHas" | "assertQueryStringMissing" => {
                let query = Address::read(&url)?.query();
                let found = query.iter().find(|(name, _)| a.text() == Some(name));
                if method == "assertQueryStringMissing" {
                    return check(found.is_none(), || {
                        format!("Found unexpected query string parameter [{shown}] in [{url}].")
                    });
                }
                let Some((_, found)) = found else {
                    return failed(format!(
                        "Did not see expected query string parameter [{shown}] in [{url}]."
                    ));
                };
                // JavaScript's ===, for which a list is only itself.
                let holds = b.is_missing() || (found.text().is_some() && found.text() == b.text());
                check(holds, || {
                    format!(
                        "Query string parameter [{shown}] had value [{}], but expected [{}].",
                        found.string(),
                        b.string()
                    )
                })
            }

            "assertTitle" | "assertTitleContains" => {
                let title = say("page.title", self.page()?.title().await)?;
                if method == "assertTitle" {
                    return check(title == shown, || {
                        format!("Expected page title to be [{shown}] but found [{title}].")
                    });
                }
                check(title.contains(&shown), || {
                    format!("Expected page title to contain [{shown}] but found [{title}].")
                })
            }
            "assertSee" | "waitForText" => {
                check(self.is_seen(&by_text(&shown, false)).await?, || {
                    format!("Expected to see text [{shown}], but it was not found or not visible.")
                })
            }
            "assertDontSee" => check(!self.is_seen(&by_text(&shown, false)).await?, || {
                format!("Expected not to see text [{shown}], but it was found.")
            }),
            "assertSeeIn" => {
                let inside = self.inside(a, b).await?;
                check(self.is_seen(&inside).await?, || {
                    format!(
                        "Expected to see text [{}] within element [{shown}], but it was not found or not visible.",
                        b.string()
                    )
                })
            }
            "assertDontSeeIn" => {
                let inside = self.inside(a, b).await?;
                check(self.size(&inside).await? == 0, || {
                    format!(
                        "Expected not to see text [{}] within element [{shown}], but it was found.",
                        b.string()
                    )
                })
            }
            "assertSeeAnythingIn" | "assertSeeNothingIn" => {
                let found = self.find(a, &none).await?;
                let text = say(
                    "locator.textContent",
                    self.page()?.text_content(&found.one).await,
                )?;
                let is_empty = text.is_empty() || text == "0";
                if method == "assertSeeNothingIn" {
                    return check(is_empty, || {
                        format!(
                            "Expected element [{shown}] to be empty, but it contained [{text}]."
                        )
                    });
                }
                check(!is_empty, || {
                    format!("Expected element [{shown}] to contain some text, but it was empty.")
                })
            }
            "assertCount" => {
                let found = self.find(a, &none).await?;
                let total = self.size(&found.every).await?.min(100);
                let holds = *b == Js::Number(total as f64);
                check(holds, || {
                    format!(
                        "Expected to find {} elements matching [{shown}], but found {total}.",
                        b.string()
                    )
                })
            }
            "assertPresent" => check(self.is_present(a).await?, || {
                format!(
                    "Expected element [{shown}] to be present in the DOM, but it was not found."
                )
            }),
            "assertNotPresent" => check(!self.is_present(a).await?, || {
                format!(
                    "Expected element [{shown}] not to be present in the DOM, but it was found."
                )
            }),
            "assertDontSeeLink" => check(!self.is_present(a).await?, || {
                format!("Expected not to see link [{shown}], but it was found.")
            }),
            "assertVisible" | "assertMissing" | "assertSeeLink" => {
                let found = self.find(a, &none).await?;
                let is_visible = say(
                    "locator.isVisible",
                    self.page()?.is_visible(&found.one).await,
                )?;
                match method {
                    "assertVisible" => check(is_visible, || {
                        format!("Expected element [{shown}] to be visible, but it was not.")
                    }),
                    "assertMissing" => check(!is_visible, || {
                        format!("Expected element [{shown}] not to be visible, but it was.")
                    }),
                    _ => check(is_visible, || {
                        format!(
                            "Expected to see link [{shown}], but it was not found or not visible."
                        )
                    }),
                }
            }
            "assertEnabled" | "assertButtonEnabled" | "assertDisabled" | "assertButtonDisabled" => {
                let found = self.find(a, &none).await?;
                let is_enabled = say(
                    "locator.isEnabled",
                    self.page()?.is_enabled(&found.one).await,
                )?;
                if method.ends_with("Enabled") {
                    return check(is_enabled, || {
                        format!("Expected [{shown}] to be enabled, but it was disabled.")
                    });
                }
                check(!is_enabled, || {
                    format!("Expected [{shown}] to be disabled, but it was enabled.")
                })
            }
            "assertFocused" | "assertNotFocused" => {
                let found = self.find(a, &none).await?;
                let focused = say(
                    "locator.evaluateAll",
                    self.page()?.is_focused(&found.every).await,
                )?;
                check(focused == (method == "assertFocused"), || {
                    let not = if focused { "not " } else { "" };
                    format!("Expected element [{shown}] {not}to be focused.")
                })
            }
            "assertChecked" | "assertRadioSelected" => check(self.is_checked(a, b).await?, || {
                format!("Expected [{shown}] to be checked, but it was not.")
            }),
            "assertNotChecked" => check(!self.is_checked(a, b).await?, || {
                format!("Expected [{shown}] not to be checked, but it was.")
            }),
            "assertRadioNotSelected" => {
                if !b.is_missing() {
                    return check(!self.is_checked(a, b).await?, || {
                        format!("Expected [{shown}] not to be selected, but it was.")
                    });
                }
                let radios = self.find(a, &none).await?.every;
                for at in 0..self.size(&radios).await?.min(100) {
                    let one = format!("{radios} >> nth={at}");
                    let is_checked = say("locator.isChecked", self.page()?.is_checked(&one).await)?;
                    check(!is_checked, || {
                        format!("Expected no radio button of [{shown}] to be selected.")
                    })?;
                }
                Ok(())
            }
            "assertIndeterminate" => {
                let found = self.find(a, b).await?;
                let page = self.page()?;
                let is_checked = say("locator.isChecked", page.is_checked(&found.one).await)?;
                check(!is_checked, || {
                    format!("Expected [{shown}] not to be checked, but it was.")
                })?;
                let holds = say("locator.evaluate", page.is_indeterminate(&found.one).await)?;
                check(holds, || {
                    format!("Expected [{shown}] to be indeterminate, but it was not.")
                })
            }
            "assertSelected" | "assertValue" => {
                let value = self.input(a).await?;
                check(value == b.string(), || {
                    format!(
                        "Expected [{shown}] to have value [{}], but found [{value}].",
                        b.string()
                    )
                })
            }
            "assertNotSelected" | "assertValueIsNot" => {
                let value = self.input(a).await?;
                check(value != b.string(), || {
                    format!(
                        "Expected [{shown}] not to have value [{}], but it did.",
                        b.string()
                    )
                })
            }
            "assertAriaAttribute" | "assertDataAttribute" | "assertAttribute" => {
                let prefix = match method {
                    "assertAriaAttribute" => "aria-",
                    "assertDataAttribute" => "data-",
                    _ => "",
                };
                let name = format!("{prefix}{}", b.string());
                let value = self.attribute(a, &name).await?;
                check(value.as_deref() == Some(&c.string()), || {
                    format!(
                        "Expected element [{shown}] to have attribute [{name}] with value [{}], but found [{}].",
                        c.string(),
                        value.as_deref().unwrap_or("null")
                    )
                })
            }
            "assertAttributeMissing" => {
                let value = self.attribute(a, text(b)?).await?;
                check(value.is_none(), || {
                    format!(
                        "Expected element [{shown}] not to have attribute [{}], but it had value [{}].",
                        b.string(),
                        value.as_deref().unwrap_or_default()
                    )
                })
            }
            "assertAttributeContains" | "assertAttributeDoesntContain" => {
                let value = self.attribute(a, text(b)?).await?;
                let has = value
                    .as_ref()
                    .is_some_and(|value| value.contains(&c.string()));
                let name = b.string();
                if method == "assertAttributeContains" {
                    return check(has, || {
                        let value = value.as_deref().unwrap_or("null");
                        format!(
                            "Expected attribute [{name}] of element [{shown}] to contain [{}], but found [{value}].",
                            c.string()
                        )
                    });
                }
                check(!has, || {
                    format!(
                        "Expected attribute [{name}] of element [{shown}] not to contain [{}].",
                        c.string()
                    )
                })
            }
            "assertSourceHas" | "assertSourceMissing" => {
                let source = say("page.content", self.page()?.content().await)?;
                let has = source.contains(&shown);
                if method == "assertSourceHas" {
                    return check(has, || {
                        format!("Expected page source to contain [{shown}], but it was not found.")
                    });
                }
                check(!has, || {
                    format!("Expected page source not to contain [{shown}], but it was found.")
                })
            }
            "assertSourceInHas" | "assertSourceInMissing" => {
                let found = self.find(a, &none).await?;
                let source = say(
                    "locator.innerHTML",
                    self.page()?.inner_html(&found.one).await,
                )?;
                let (has, wanted) = (source.contains(&b.string()), b.string());
                if method == "assertSourceInHas" {
                    return check(has, || {
                        format!(
                            "Expected the source of [{shown}] to contain [{wanted}], but it was not found."
                        )
                    });
                }
                check(!has, || {
                    format!(
                        "Expected the source of [{shown}] not to contain [{wanted}], but it was found."
                    )
                })
            }
            "assertScript" => {
                let source = text(a)?;
                let compares = ["==", "!=", ">", "<", "&&", "||"]
                    .iter()
                    .any(|one| source.contains(one));
                let source = if compares
                    || source.starts_with("return ")
                    || source.starts_with("function")
                {
                    source.to_owned()
                } else {
                    format!("function() {{ return {source}; }}")
                };
                let value = self.evaluate(&source).await?;
                let value = value.or(&Js::Null);
                let show = |value: &Js| match value.json() {
                    Ok(Some(value)) => value,
                    _ => value.string(),
                };
                check(value.is_same(b).or_else(failed)?, || {
                    format!(
                        "Expected JavaScript expression [{shown}] to evaluate to {}, but got {}.",
                        show(b),
                        show(value)
                    )
                })
            }
            "assertNoJavaScriptErrors" | "assertNoConsoleLogs" | "assertNoSmoke" => {
                let (kinds, what): (&[&str], _) = match method {
                    "assertNoJavaScriptErrors" => (&["error"], "JavaScript errors"),
                    "assertNoConsoleLogs" => (&["log"], "console logs"),
                    _ => (&["log", "error"], "console logs or JavaScript errors"),
                };
                let found = self.said(kinds).await?;
                check(found.is_empty(), || {
                    format!(
                        "Expected no {what}, but found {}: {}",
                        found.len(),
                        found.join(", ")
                    )
                })
            }
            "assertNoBrokenImages" | "assertNoMissingImages" => {
                self.wait_until(&Js::Undefined).await?;
                let found = self
                    .evaluate("() => Array.from(document.images).filter(image => image.complete && image.naturalWidth === 0).map(image => image.src)")
                    .await?;
                let found: Vec<String> = found.list().iter().map(Js::string).collect();
                check(found.is_empty(), || {
                    format!(
                        "Expected no broken images, but found {}: {}",
                        found.len(),
                        found.join(", ")
                    )
                })
            }
            "assertNoAccessibilityIssues" => self.is_accessible(a).await,
            _ => Err(Failure::Refused(format!(
                "Unknown browser operation: {method}"
            ))),
        }
    }

    /// Pest looks only at the first hundred matches, hidden ones included.
    async fn is_seen(&self, selector: &str) -> Answer<bool> {
        say(
            "locator.isVisible",
            self.page()?.is_any_visible(selector).await,
        )
    }

    async fn size(&self, selector: &str) -> Answer<usize> {
        say("locator.evaluateAll", self.page()?.count(selector).await)
    }

    async fn inside(&self, selector: &Js, wanted: &Js) -> Answer<String> {
        let every = self.find(selector, &Js::Undefined).await?.every;
        Ok(format!("{every} >> {}", by_text(&wanted.string(), false)))
    }

    /// Presence alone is independent of which match wins.
    async fn is_present(&self, selector: &Js) -> Answer<bool> {
        let is_plain = |letter: char| letter.is_ascii_alphanumeric() || " _-".contains(letter);
        if let Some(name) = selector.text()
            && !name.is_empty()
            && name.chars().all(is_plain)
        {
            let text = super::value::quoted(&by_text(name, true));
            let every = format!("[id=\"{name}\"], [name=\"{name}\"] >> internal:or={text}");
            return Ok(self.size(&every).await? > 0);
        }
        let every = self.find(selector, &Js::Undefined).await?.every;
        Ok(self.size(&every).await? > 0)
    }

    async fn is_checked(&self, selector: &Js, value: &Js) -> Answer<bool> {
        let found = self.find(selector, value).await?;
        say(
            "locator.isChecked",
            self.page()?.is_checked(&found.one).await,
        )
    }

    /// Runs the script of axe in the page, and gives each issue with its level and its elements.
    async fn violations(&mut self, axe: &str) -> Answer<Js> {
        match self.page()?.evaluate_everywhere(axe).await {
            Err(laravel_browser::direct::Error::Selector(message)) => return lacks(message),
            done => say("frame.evaluate", done)?,
        }
        self.evaluate("() => window.axe.run().then(result => result.violations.map(({id, impact, nodes}) => [id, impact, nodes.map(node => node.target.join(' ')).join(', ')]))")
            .await
    }

    /// The issues that the script of axe finds, up to a level.
    async fn is_accessible(&mut self, level: &Js) -> Answer<()> {
        const LEVELS: [&str; 4] = ["critical", "serious", "moderate", "minor"];
        let refused = |message: &str| Err(Failure::Refused(message.into()));
        let last = match level.or(&Js::Number(1.0)) {
            Js::Number(level) => {
                (0..LEVELS.len()).find(|at| at.to_string() == Js::Number(*level).string())
            }
            _ => None,
        };
        let Some(last) = last else {
            return refused("The accessibility issue level must be between 0 and 3");
        };
        let Some(file) = self.axe() else {
            return refused("Missing axe.min.js: set PEST_BROWSER_AXE_PATH");
        };
        self.wait_until(&Js::Text("networkidle".into())).await?;
        let axe = std::fs::read_to_string(file).or_else(|error| failed(error.to_string()))?;
        let axe = format!(
            "typeof window.axe === 'undefined' && void globalThis.eval({})",
            super::value::quoted(&axe)
        );
        // On a large page it takes longer than a step, and Playwright gives it no limit. PHP waits for three minutes.
        let step = self.now;
        self.wait_for(170_000.0);
        let found = self.violations(&axe).await;
        self.wait_for(step);
        let found = found?;
        let issues: Vec<String> = (found.list().iter())
            .map(|issue| {
                let one = |at: usize| issue.list().get(at).map(Js::string).unwrap_or_default();
                (one(0), one(1), one(2))
            })
            // One without an impact counts.
            .filter(|(_, impact, _)| {
                LEVELS
                    .iter()
                    .position(|one| one == impact)
                    .is_none_or(|at| at <= last)
            })
            .map(|(id, impact, targets)| format!("{id} ({impact}) {targets}"))
            .collect();
        check(issues.is_empty(), || {
            format!("Accessibility issues: {}", issues.join("; "))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_star_stands_for_anything_in_a_line() {
        let is = |pattern: &str, actual: &str| matches(&Js::Text(pattern.into()), actual).unwrap();
        assert!(is("/f*m", "/form") && is("/a.b", "/a.b") && is("/a", "/a\n") && is("*", ""));
        assert!(!is("/a.b", "/axb") && !is("/f*m", "/form/2") && !is("/f*m", "/f\nm"));
        assert!(matches(&Js::Number(80.0), "80").is_err());
    }

    #[test]
    fn a_query_has_the_names_of_php() {
        let query = |url: &str| Address::read(url).unwrap().query();
        let text = |text: &str| Js::Text(text.into());
        assert_eq!(
            query("http://a.test/?a.b=1&list[]=1&list[]=2&x=1&x=2&%20s=3&[c]=4&d[e=5&=6"),
            [
                ("a_b".into(), text("1")),
                ("list".into(), Js::List(vec![text("1"), text("2")])),
                ("x".into(), text("2")),
                ("s".into(), text("3")),
                ("_c]".into(), text("4")),
                ("d_e".into(), text("5")),
            ]
        );
    }
}
