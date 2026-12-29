//! The URLs that `wait_for_url` waits for, written as Playwright's globs.
use laravel_browser::Regex;

/// The expression of a glob: `*` stays in a segment, `**` crosses them, `{a,b}` is a choice and `\` takes
/// the next character as it is. None when its braces don't match.
pub fn matcher(glob: &str) -> Option<Regex> {
    let glob = &written(glob);

    let mut pattern = String::from("^");
    let mut is_choice = false;
    let mut before = None;
    let mut rest = glob.chars().peekable();
    while let Some(next) = rest.next() {
        let mut last = next;
        match next {
            '\\' => {
                last = rest.next().unwrap_or('\\');
                pattern.push_str(&escaped(last));
            }
            '*' => {
                let mut stars = 1;
                while rest.next_if_eq(&'*').is_some() {
                    stars += 1;
                }
                if stars == 1 {
                    pattern.push_str("[^/]*");
                } else if rest.next_if_eq(&'/').is_some() {
                    last = '/';
                    pattern.push_str(if before == Some('/') { "(.+/)?" } else { ".*/" });
                } else {
                    pattern.push_str(".*");
                }
            }
            '{' if is_choice => return None,
            '}' if !is_choice => return None,
            '{' | '}' => {
                is_choice = next == '{';
                pattern.push(if is_choice { '(' } else { ')' });
            }
            ',' if is_choice => pattern.push('|'),
            _ => pattern.push_str(&escaped(next)),
        }
        before = Some(last);
    }
    if is_choice {
        return None;
    }
    pattern.push('$');
    Regex::new(&pattern).ok()
}

/// Playwright writes the URL as the browser does, such as with a slash after the host. The segments that hold
/// a part of a glob wait outside meanwhile.
fn written(glob: &str) -> String {
    if glob.starts_with('*') {
        return glob.to_owned();
    }
    let mut kept = Vec::new();
    let mut keep = |part: &str, name: String| {
        if part.is_empty() {
            return String::new();
        }
        kept.push((name.clone(), part.to_owned()));
        name
    };
    let segments: Vec<_> = glob
        .split('/')
        .enumerate()
        .map(|(at, part)| {
            if at == 0 && part.ends_with(':') {
                if part.contains(['*', '{']) {
                    return keep(part, "http:".into());
                }
                return part.to_owned();
            }
            if !part.contains(['*', '?', '{', '}', '\\']) {
                return part.to_owned();
            }
            let (path, query) = part.split_at(part.find('?').unwrap_or(part.len()));
            keep(path, format!("$_{at}_$")) + &keep(query, format!("?$_{at}_$"))
        })
        .collect();
    let Ok(url) = reqwest::Url::parse(&segments.join("/")) else {
        return glob.to_owned();
    };
    let origin = url.origin().ascii_serialization();
    let mut written = String::from(url);
    for (name, part) in kept {
        let part = if origin.contains(&name) {
            part.to_lowercase()
        } else {
            part
        };
        written = written.replacen(&name, &part, 1);
    }
    written
}

fn escaped(letter: char) -> String {
    if letter.is_alphanumeric() || !letter.is_ascii() {
        letter.to_string()
    } else {
        format!("\\x{{{:x}}}", u32::from(letter))
    }
}

#[cfg(test)]
mod tests {
    use super::matcher;

    #[test]
    fn a_glob_matches_the_urls_that_playwright_matches() {
        let is = |glob: &str, url: &str| matcher(glob).unwrap().is_match(url);
        let home = "http://127.0.0.1:8000/home";
        assert!(is("**/home", home) && is(home, home) && is("http://127.0.0.1:8000/*", home));
        assert!(is("**/{home,account}", home) && is("**/home?tab=1", "http://a.test/home?tab=1"));
        assert!(
            is("http://a.test", "http://a.test/") && is("http://a.test/**/c", "http://a.test/c")
        );
        let account = "http://localhost:8080/account/settings";
        assert!(
            is("HTTP://LOCALHOST:8080/account/*", account) && is("*://localhost:8080/**", account)
        );
        assert!(is("http://a.test:80/*?tab=*", "http://a.test/home?tab=1"));
        assert!(is("http://*.Test/{home,account}", "http://a.test/home"));
        assert!(!is("**/home", "http://127.0.0.1:8000/home/2") && !is("/home", home));
        assert!(!is("**/home", "http://127.0.0.1:8000/home?tab=1"));
        assert!(!is("http://127.0.0.1:8000/*", "http://127.0.0.1:8000/a/b"));
        assert!(!is("**/ho.e", home) && !is("**/hom", home));
        assert!(
            matcher("**/{a").is_none() && matcher("a}").is_none() && matcher("{a{b}}").is_none()
        );
    }
}
