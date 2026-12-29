//! The elements of a page, and the steps on them that both engines have.
use crate::agent::{Page, View};
use laravel_browser::playwright_rs::{expect, protocol as pw};
use serde::de::DeserializeOwned;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long an assertion waits, as those of the page do.
const LIMIT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// A step of an element: what Playwright does with its locator, and what the direct engine does with
/// its selector.
macro_rules! step {
    ($at:expr, $action:expr, |$locator:ident| $playwright:expr, |$page:ident, $selector:ident| $direct:expr) => {{
        let at: &Locator = $at;
        match &at.view {
            View::Playwright(page) => {
                let $locator = page.playwright().locator(at.selector.as_str());
                let result = laravel_browser::run(async move { $playwright.await }).await;
                at.done($action, result)
            }
            #[cfg(unix)]
            View::Direct(tab) => {
                let $page = tab.page().playwright().page();
                let $selector = at.selector.as_str();
                let result = $direct.await;
                at.done($action, result)
            }
        }
    }};
}

/// A step of the whole page.
macro_rules! page_step {
    ($at:expr, $action:expr, |$page:ident| $step:expr) => {{
        let at: &Page = $at;
        match &at.view {
            View::Playwright(page) => {
                let $page = page.playwright().clone();
                let result = laravel_browser::run(async move { $step.await }).await;
                checked(&at.url(), $action, result)
            }
            #[cfg(unix)]
            View::Direct(tab) => {
                let $page = tab.page().playwright();
                let result = $step.await;
                checked(&at.url(), $action, result)
            }
        }
    }};
}

fn checked<T>(url: &str, action: &str, result: Result<T, impl Display>) -> T {
    result.unwrap_or_else(|error| panic!("{action} failed on {url}: {error}"))
}

/// A file that a page gave. See [`Locator::download`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    /// The name that the page or its server suggests. It is what they say, not a path to trust.
    pub name: String,
    /// What is in it.
    pub content: Vec<u8>,
}

/// What the last part of a selector finds, for the methods that make it narrower.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Last {
    Role,
    Text,
    Other,
}

/// The elements of a [`Page`] that a step finds when it runs.
///
/// A step waits until its element can take it, and an assertion until it holds. They panic when that
/// does not happen, and when they need one element and several match.
#[derive(Debug, Clone)]
pub struct Locator {
    view: View,
    selector: String,
    last: Last,
}

/// The ways of finding elements that a page and a locator share.
macro_rules! finders {
    ($type:ident) => {
        impl $type {
            /// The elements that a selector matches, such as `#save` or `text=Save`.
            pub fn locator(&self, selector: &str) -> Locator {
                self.find(selector.into(), Last::Other)
            }

            /// The elements of an ARIA role, such as `button`, `link`, `heading` or `status`. Follow it
            /// with [`named`](Locator::named) for one of them.
            ///
            /// # Panics
            /// Panics when `role` is not a word in lower case.
            pub fn get_by_role(&self, role: &str) -> Locator {
                assert!(
                    !role.is_empty() && role.bytes().all(|letter| letter.is_ascii_lowercase()),
                    "expected a role such as \"button\", not {role:?}"
                );
                self.find(format!("internal:role={role}"), Last::Role)
            }

            /// The fields whose label contains `text`.
            pub fn get_by_label(&self, text: &str) -> Locator {
                self.find(
                    format!("internal:label={}", quoted(text, false)),
                    Last::Text,
                )
            }

            /// The fields whose placeholder contains `text`.
            pub fn get_by_placeholder(&self, text: &str) -> Locator {
                let text = quoted(text, false);
                self.find(format!("internal:attr=[placeholder={text}]"), Last::Text)
            }

            /// The deepest elements that contain `text`.
            pub fn get_by_text(&self, text: &str) -> Locator {
                self.find(format!("internal:text={}", quoted(text, false)), Last::Text)
            }

            /// The elements whose `data-testid` is `id`.
            pub fn get_by_test_id(&self, id: &str) -> Locator {
                let id = quoted(id, true);
                self.find(format!("internal:testid=[data-testid={id}]"), Last::Other)
            }
        }
    };
}
finders!(Page);
finders!(Locator);

/// A text of a selector, which has to match whole and with its case when it is `exact`.
pub(crate) fn quoted(text: &str, exact: bool) -> String {
    let flag = if exact { 's' } else { 'i' };
    format!("{}{flag}", serde_json::Value::from(text))
}

impl Page {
    fn find(&self, selector: String, last: Last) -> Locator {
        Locator {
            view: self.view.clone(),
            selector,
            last,
        }
    }

    /// Load the page again.
    ///
    /// # Panics
    /// Panics when it does not load.
    pub async fn reload(&self) -> &Self {
        page_step!(self, "reload", |page| async {
            page.reload(None).await.map(drop)
        });
        self
    }

    /// Go back in the history.
    ///
    /// # Panics
    /// Panics when the page does not load.
    pub async fn back(&self) -> &Self {
        page_step!(self, "back", |page| async {
            page.go_back(None).await.map(drop)
        });
        self
    }

    /// Go forward in the history.
    ///
    /// # Panics
    /// Panics when the page does not load.
    pub async fn forward(&self) -> &Self {
        page_step!(self, "forward", |page| async {
            page.go_forward(None).await.map(drop)
        });
        self
    }

    /// The title of the document.
    ///
    /// # Panics
    /// Panics when it cannot be read.
    pub async fn title(&self) -> String {
        page_step!(self, "title", |page| page.title())
    }

    /// Run a script in the page, such as `"() => localStorage.length"`, and await its value.
    ///
    /// # Panics
    /// Panics when the script throws, or when its value is not a `T`.
    pub async fn evaluate<T: DeserializeOwned + Send + 'static>(&self, script: &str) -> T {
        let action = format!("evaluate({script:?})");
        let script = script.to_owned();
        page_step!(self, &action, |page| page.evaluate::<(), T>(&script, None))
    }
}

impl Locator {
    fn find(&self, selector: String, last: Last) -> Self {
        Self {
            view: self.view.clone(),
            selector: format!("{} >> {selector}", self.selector),
            last,
        }
    }

    fn done<T>(&self, action: &str, result: Result<T, impl Display>) -> T {
        result.unwrap_or_else(|error| {
            let (selector, url) = (&self.selector, self.view.url());
            panic!("{action} on {selector:?} failed on {url}: {error}")
        })
    }

    /// Those whose accessible name contains `name`, after [`get_by_role`](Self::get_by_role).
    ///
    /// # Panics
    /// Panics after anything else.
    #[must_use]
    pub fn named(&self, name: &str) -> Self {
        assert!(
            self.last == Last::Role,
            "named({name:?}) goes after get_by_role, not after {:?}",
            self.selector
        );
        // A selector of attributes reads only these two escapes.
        let name = name.replace('\\', "\\\\").replace('"', "\\\"");
        Self {
            view: self.view.clone(),
            selector: format!("{}[name=\"{name}\"i]", self.selector),
            last: Last::Text,
        }
    }

    /// Those whose text is the whole one that the last method asked for, with its case.
    ///
    /// # Panics
    /// Panics when the last method did not ask for a text.
    #[must_use]
    pub fn exact(&self) -> Self {
        assert!(
            self.last == Last::Text,
            "exact() goes after named, get_by_label, get_by_placeholder or get_by_text, not after {:?}",
            self.selector
        );
        let (text, end) = match self.selector.strip_suffix("i]") {
            Some(text) => (text, "s]"),
            None => (&self.selector[..self.selector.len() - 1], "s"),
        };
        Self {
            view: self.view.clone(),
            selector: format!("{text}{end}"),
            last: Last::Other,
        }
    }

    /// One of them, from 0, or from the end when it is negative.
    #[must_use]
    pub fn nth(&self, index: i32) -> Self {
        self.find(format!("nth={index}"), Last::Other)
    }

    /// The first one.
    #[must_use]
    pub fn first(&self) -> Self {
        self.nth(0)
    }

    /// The last one.
    #[must_use]
    pub fn last(&self) -> Self {
        self.nth(-1)
    }

    /// Click it.
    pub async fn click(&self) -> &Self {
        step!(self, "click", |at| at.click(None), |page, at| page
            .click(at));
        self
    }

    /// Click it twice.
    pub async fn double_click(&self) -> &Self {
        #[cfg(unix)]
        let twice = laravel_browser::direct::Click {
            count: 2,
            ..Default::default()
        };
        step!(self, "double_click", |at| at.dblclick(None), |page, at| {
            page.click_with(at, &twice)
        });
        self
    }

    /// Put the mouse over it.
    pub async fn hover(&self) -> &Self {
        step!(self, "hover", |at| at.hover(None), |page, at| page
            .hover(at));
        self
    }

    /// Give it the focus.
    pub async fn focus(&self) -> &Self {
        step!(self, "focus", |at| at.focus(), |page, at| page.focus(at));
        self
    }

    /// Replace the content of the field.
    pub async fn fill(&self, value: &str) -> &Self {
        let text = value.to_owned();
        step!(self, "fill", |at| at.fill(&text, None), |page, at| page
            .fill(at, value));
        self
    }

    /// Type in the field letter by letter, after what it has.
    pub async fn type_text(&self, text: &str) -> &Self {
        let keys = text.to_owned();
        step!(
            self,
            "type_text",
            |at| at.press_sequentially(&keys, None),
            |page, at| page.type_text(at, text)
        );
        self
    }

    /// Press a key on it, such as `Enter` or `Control+A`.
    pub async fn press_key(&self, key: &str) -> &Self {
        let keys = key.to_owned();
        step!(self, "press_key", |at| at.press(&keys, None), |page, at| {
            page.press_key(at, key)
        });
        self
    }

    /// Check the checkbox or the radio button.
    pub async fn check(&self) -> &Self {
        step!(self, "check", |at| at.check(None), |page, at| page
            .check(at));
        self
    }

    /// Uncheck the checkbox.
    pub async fn uncheck(&self) -> &Self {
        step!(self, "uncheck", |at| at.uncheck(None), |page, at| page
            .uncheck(at));
        self
    }

    /// Choose the option of the select that has this label.
    pub async fn select(&self, label: &str) -> &Self {
        let option = pw::SelectOption::Label(label.into());
        step!(
            self,
            "select",
            |at| at.select_option(option, None),
            |page, at| page.select(at, &[label])
        );
        self
    }

    /// Give files to the file input, in place of those it has. None clears it.
    pub async fn set_files(&self, files: &[impl AsRef<Path>]) -> &Self {
        let files: Vec<PathBuf> = files.iter().map(|file| file.as_ref().into()).collect();
        let given = files.clone();
        step!(
            self,
            "set_files",
            |at| async move {
                let given: Vec<&PathBuf> = given.iter().collect();
                at.set_input_files_multiple(&given, None).await
            },
            |page, at| page.set_input_files(at, &files)
        );
        self
    }

    /// Click it, and give the file that the page downloads.
    pub async fn download(&self) -> Download {
        let (name, content) = match &self.view {
            View::Playwright(page) => {
                let result = crate::download::download(page, &self.selector).await;
                self.done("download", result)
            }
            #[cfg(unix)]
            View::Direct(tab) => {
                let page = tab.page().playwright().page();
                let result = page.download(page.click(&self.selector)).await;
                let file = self.done("download", result);
                (file.name, file.content)
            }
        };
        Download { name, content }
    }

    /// Its text, as the page shows it.
    pub async fn text(&self) -> String {
        step!(self, "text", |at| at.inner_text(), |page, at| page.text(at))
    }

    /// The text of each one, without waiting for them.
    pub async fn texts(&self) -> Vec<String> {
        step!(self, "texts", |at| at.all_inner_texts(), |page, at| page
            .texts(at))
    }

    /// The value of the field.
    pub async fn value(&self) -> String {
        step!(self, "value", |at| at.input_value(None), |page, at| page
            .value(at))
    }

    /// The value of an attribute, or `None` without it.
    pub async fn attribute(&self, name: &str) -> Option<String> {
        let wanted = name.to_owned();
        step!(
            self,
            "attribute",
            |at| at.get_attribute(&wanted),
            |page, at| page.attribute(at, name)
        )
    }

    /// How many there are now.
    pub async fn count(&self) -> usize {
        step!(self, "count", |at| at.count(), |page, at| page.count(at))
    }

    /// Whether it is visible now.
    pub async fn is_visible(&self) -> bool {
        step!(self, "is_visible", |at| at.is_visible(), |page, at| page
            .is_visible(at))
    }

    /// Wait until it is visible.
    pub async fn assert_visible(&self) -> &Self {
        step!(
            self,
            "assert_visible",
            |at| wait(at).to_be_visible(),
            |page, at| page.assert_visibility(at, true)
        );
        self
    }

    /// Wait until it is hidden, or is not there.
    pub async fn assert_hidden(&self) -> &Self {
        step!(
            self,
            "assert_hidden",
            |at| wait(at).to_be_hidden(),
            |page, at| page.assert_visibility(at, false)
        );
        self
    }

    /// Wait until its text contains `text`.
    pub async fn assert_text(&self, text: &str) -> &Self {
        let action = format!("assert_text({text:?})");
        let wanted = text.to_owned();
        step!(
            self,
            &action,
            |at| wait(at).to_contain_text(&wanted),
            |page, at| page.assert_text(at, text)
        );
        self
    }

    /// Wait until the field has this value.
    pub async fn assert_value(&self, value: &str) -> &Self {
        let action = format!("assert_value({value:?})");
        let wanted = value.to_owned();
        step!(
            self,
            &action,
            |at| wait(at).to_have_value(&wanted),
            |page, at| page.assert_value(at, value)
        );
        self
    }

    /// Wait until there are this many.
    pub async fn assert_count(&self, count: usize) -> &Self {
        let action = format!("assert_count({count})");
        step!(
            self,
            &action,
            |at| wait(at).to_have_count(count),
            |page, at| page.assert_count(at, count)
        );
        self
    }

    /// Wait until it is enabled.
    pub async fn assert_enabled(&self) -> &Self {
        step!(
            self,
            "assert_enabled",
            |at| wait(at).to_be_enabled(),
            |page, at| page.assert_enabled(at, true)
        );
        self
    }

    /// Wait until it is disabled.
    pub async fn assert_disabled(&self) -> &Self {
        step!(
            self,
            "assert_disabled",
            |at| wait(at).to_be_disabled(),
            |page, at| page.assert_enabled(at, false)
        );
        self
    }

    /// Wait until it is checked.
    pub async fn assert_checked(&self) -> &Self {
        step!(
            self,
            "assert_checked",
            |at| wait(at).to_be_checked(),
            |page, at| page.assert_checked(at, true)
        );
        self
    }

    /// Wait until it is not checked.
    pub async fn assert_unchecked(&self) -> &Self {
        step!(
            self,
            "assert_unchecked",
            |at| wait(at).to_be_unchecked(),
            |page, at| page.assert_checked(at, false)
        );
        self
    }
}

fn wait(at: pw::Locator) -> laravel_browser::playwright_rs::Expectation {
    expect(at)
        .with_timeout(LIMIT)
        .with_poll_interval(POLL_INTERVAL)
}
