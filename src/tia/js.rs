use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;
use sourcemap::DecodedMap;

pub const COVERAGE_DIR_ENV: &str = "LARAVEL_TIA_JS_COVERAGE_DIR";
pub const SOURCES_DIR_ENV: &str = "LARAVEL_TIA_JS_SOURCES_DIR";
const URL_PREFIXES: &[&str] = &[
    "webpack://",
    "turbopack://",
    "file://",
    "webpack-internal:///",
];
const PATH_PREFIXES: &[&str] = &["[project]/", "_N_E/", "./", "/"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsFunction {
    pub key: String,
    pub name: String,
    pub file: String,
    pub start: u32,
    pub end: u32,
    pub executed: bool,
}

#[derive(Deserialize)]
struct Script {
    #[serde(default)]
    url: String,
    source: String,
    functions: Vec<ScriptFunction>,
}

#[derive(Deserialize)]
struct ScriptFunction {
    name: String,
    ranges: Vec<[i64; 3]>,
}

#[derive(Deserialize)]
struct SourceFile<'a> {
    #[serde(borrow)]
    source: Cow<'a, str>,
    map: Option<String>,
}

struct LoadedSource {
    line_starts: Vec<u32>,
    /// Line starts counting only LF, kept when they differ from `line_starts`: source map
    /// generators disagree on whether a lone CR, U+2028 or U+2029 starts a generated line.
    lf_line_starts: Option<Vec<u32>>,
    map: Option<DecodedMap>,
}

pub struct Resolver {
    repo: PathBuf,
    tracked: Vec<String>,
    by_name: HashMap<String, Vec<usize>>,
    cache: HashMap<String, Option<String>>,
}

impl Resolver {
    /// Builds a resolver over the repository's tracked files.
    pub fn new(repo: &Path, tracked: Vec<String>) -> Self {
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, path) in tracked.iter().enumerate() {
            let name = path.rsplit('/').next().unwrap_or(path).to_string();
            by_name.entry(name).or_default().push(index);
        }
        Self {
            repo: repo.to_path_buf(),
            tracked,
            by_name,
            cache: HashMap::new(),
        }
    }

    /// Maps a source-map source or an Istanbul path to a tracked, repository-relative file.
    pub fn resolve(&mut self, source: &str) -> Option<String> {
        if let Some(cached) = self.cache.get(source) {
            return cached.clone();
        }
        let resolved = self.resolve_uncached(source);
        self.cache.insert(source.to_string(), resolved.clone());
        resolved
    }

    fn resolve_uncached(&self, source: &str) -> Option<String> {
        let mut path = source.split(['?', '#']).next()?;
        for prefix in URL_PREFIXES {
            if let Some(rest) = path.strip_prefix(prefix) {
                path = rest;
            }
        }
        if let Ok(relative) = Path::new(path).strip_prefix(&self.repo) {
            let relative = relative.to_string_lossy().replace('\\', "/");
            let name = relative.rsplit('/').next()?;
            return self
                .by_name
                .get(name)?
                .iter()
                .any(|&index| self.tracked[index] == relative)
                .then_some(relative);
        }
        let mut stripped = path;
        loop {
            let before = stripped;
            for prefix in PATH_PREFIXES {
                stripped = stripped.strip_prefix(prefix).unwrap_or(stripped);
            }
            if stripped == before {
                break;
            }
        }
        if stripped.contains("node_modules/") || stripped.is_empty() {
            return None;
        }
        let name = stripped.rsplit('/').next()?;
        let mut candidates = self
            .by_name
            .get(name)?
            .iter()
            .map(|&index| &self.tracked[index])
            .filter(|tracked| {
                tracked
                    .strip_suffix(stripped)
                    .is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('/'))
            });
        let first = candidates.next()?;
        candidates.next().is_none().then(|| first.clone())
    }
}

#[derive(Default)]
pub struct TestCoverage {
    pub functions: Vec<JsFunction>,
    pub gaps: Vec<String>,
}

/// Reads the V8 and Istanbul coverage one test wrote, mapped to repository files, and the gaps the browser reported.
pub fn read_test_coverage(
    dir: &Path,
    sources: &Path,
    resolver: &mut Resolver,
    cache: &mut SourceCache,
) -> TestCoverage {
    let mut coverage = TestCoverage::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return coverage;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            coverage.gaps.push(format!("{name} could not be read"));
            continue;
        };
        if name.starts_with("v8-") {
            match serde_json::from_str::<Vec<Script>>(&text) {
                Ok(scripts) => {
                    for script in scripts {
                        match v8_functions(&script, sources, resolver, cache) {
                            Ok((functions, gap)) => {
                                coverage.functions.extend(functions);
                                coverage.gaps.extend(gap);
                            }
                            Err(gap) => coverage.gaps.push(gap),
                        }
                    }
                }
                Err(error) => coverage
                    .gaps
                    .push(format!("{name} does not parse: {error}")),
            }
        } else if name.starts_with("istanbul-") {
            match serde_json::from_str::<Value>(&text) {
                Ok(value) => read_istanbul(&value, resolver, &mut coverage),
                Err(error) => coverage
                    .gaps
                    .push(format!("{name} does not parse: {error}")),
            }
        } else if name.starts_with("incomplete-") {
            let reason = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|marker| marker["reason"].as_str().map(str::to_string))
                .unwrap_or_else(|| "the browser reported incomplete coverage".to_string());
            coverage.gaps.push(reason);
        }
    }
    coverage.gaps.sort();
    coverage.gaps.dedup();
    coverage
}

#[derive(Default)]
pub struct SourceCache {
    loaded: HashMap<String, Result<LoadedSource, String>>,
}

impl SourceCache {
    fn get(&mut self, sources: &Path, key: &str) -> Result<&LoadedSource, &str> {
        self.loaded
            .entry(key.to_string())
            .or_insert_with(|| load_source(&sources.join(format!("{key}.json"))))
            .as_ref()
            .map_err(String::as_str)
    }
}

/// Reads a saved script and its source map (JSON text or a `data:` URL); a script saved without a map loads without one.
fn load_source(path: &Path) -> Result<LoadedSource, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("was not saved: {error}"))?;
    let file: SourceFile<'_> =
        serde_json::from_str(&text).map_err(|error| format!("does not parse: {error}"))?;
    let map = file
        .map
        .as_deref()
        .map(|map| {
            if map.starts_with("data:") {
                sourcemap::decode_data_url(map)
            } else {
                sourcemap::decode_slice(map.as_bytes())
            }
            .map_err(|error| format!("has a source map that does not decode: {error}"))
        })
        .transpose()?;
    // Unmapped scripts never reach position(), so they need no UTF-16 index.
    let (line_starts, lf_line_starts) = if map.is_some() {
        line_starts(&file.source)
    } else {
        (Vec::new(), None)
    };
    Ok(LoadedSource {
        line_starts,
        lf_line_starts,
        map,
    })
}

/// Returns the UTF-16 offset each line of `source` starts at, as V8 counts offsets, counting every
/// JavaScript line terminator; then, when they differ, the line starts counting LF alone (CRLF gives
/// the same starts under both), the convention of generators such as webpack-sources and magic-string.
fn line_starts(source: &str) -> (Vec<u32>, Option<Vec<u32>>) {
    let mut starts = vec![0];
    let mut lf_starts = vec![0];
    let mut offset = 0u32;
    let mut chars = source.chars().peekable();
    while let Some(character) = chars.next() {
        offset += character.len_utf16() as u32;
        // A CRLF occupies two V8 code units but starts just one new line.
        let crlf = character == '\r' && chars.next_if_eq(&'\n').is_some();
        if crlf {
            offset += 1;
        }
        if matches!(character, '\r' | '\n' | '\u{2028}' | '\u{2029}') {
            starts.push(offset);
        }
        if character == '\n' || crlf {
            lf_starts.push(offset);
        }
    }
    let lf_starts = (lf_starts != starts).then_some(lf_starts);
    (starts, lf_starts)
}

fn position(line_starts: &[u32], offset: u32) -> (u32, u32) {
    let line = line_starts
        .partition_point(|&start| start <= offset)
        .saturating_sub(1);
    (line as u32, offset - line_starts[line])
}

/// Maps a script's functions to repository files. `Err` when the whole script cannot be read; otherwise
/// the functions that mapped, and a gap when some function maps differently under the two line-break
/// conventions source map generators use (that function is left out).
fn v8_functions(
    script: &Script,
    sources: &Path,
    resolver: &mut Resolver,
    cache: &mut SourceCache,
) -> Result<(Vec<JsFunction>, Option<String>), String> {
    let loaded = cache
        .get(sources, &script.source)
        .map_err(|reason| format!("the source of {} {reason}", script.url))?;
    let Some(map) = &loaded.map else {
        return Ok((Vec::new(), None));
    };
    let mut functions = Vec::new();
    let mut gap = None;
    for function in &script.functions {
        let Some(&[start, end, count]) = function.ranges.first() else {
            continue;
        };
        let located = locate(map, &loaded.line_starts, resolver, start, end);
        if let Some(lf_line_starts) = &loaded.lf_line_starts
            && locate(map, lf_line_starts, resolver, start, end) != located
        {
            gap = Some(format!(
                "the source of {} has line breaks its source map may count differently (CR, U+2028 or U+2029)",
                script.url
            ));
            continue;
        }
        let Some((file, first, last)) = located else {
            continue;
        };
        let name = if function.name.is_empty() {
            "(anonymous)".to_string()
        } else {
            function.name.clone()
        };
        functions.push(JsFunction {
            key: format!("js {file}:{first}-{last} {name}"),
            name,
            file,
            start: first,
            end: last,
            executed: count > 0,
        });
    }
    Ok((functions, gap))
}

/// Maps a V8 function range to the repository file and original lines it covers, reading generated
/// lines from `line_starts`; `None` when it maps outside one tracked file.
fn locate(
    map: &DecodedMap,
    line_starts: &[u32],
    resolver: &mut Resolver,
    start: i64,
    end: i64,
) -> Option<(String, u32, u32)> {
    let original = |offset: i64| {
        let (line, column) = position(line_starts, offset.max(0) as u32);
        let token = map.lookup_token(line, column)?;
        Some((token.get_source()?, token.get_src_line() + 1))
    };
    let (start_source, start_line) = original(start)?;
    let (end_source, end_line) = original((end - 1).max(start))?;
    if start_source != end_source {
        return None;
    }
    let file = resolver.resolve(start_source)?;
    Some((file, start_line.min(end_line), start_line.max(end_line)))
}

fn read_istanbul(coverage: &Value, resolver: &mut Resolver, result: &mut TestCoverage) {
    let Some(files) = coverage.as_object() else {
        result
            .gaps
            .push("Istanbul coverage is not an object".into());
        return;
    };
    for (path, data) in files {
        let source = data["path"].as_str().unwrap_or(path);
        let Some(file) = resolver.resolve(source) else {
            continue;
        };
        let Some(map) = data["fnMap"].as_object() else {
            result
                .gaps
                .push(format!("missing Istanbul function map for {file}"));
            continue;
        };
        let mut incomplete = false;
        for (id, function) in map {
            let location = if function["loc"].is_object() {
                &function["loc"]
            } else {
                &function["decl"]
            };
            let (Some(start), Some(end), Some(count)) = (
                location["start"]["line"].as_u64(),
                location["end"]["line"].as_u64(),
                data["f"][id].as_u64(),
            ) else {
                incomplete = true;
                continue;
            };
            if start == 0 || end < start || end > u64::from(u32::MAX) {
                incomplete = true;
                continue;
            };
            let name = function["name"]
                .as_str()
                .unwrap_or("(anonymous)")
                .to_string();
            result.functions.push(JsFunction {
                key: format!("js {file}:{start}-{end} {name}"),
                name,
                file: file.clone(),
                start: start as u32,
                end: end as u32,
                executed: count > 0,
            });
        }
        match data["f"].as_object() {
            Some(counters) if counters.keys().all(|id| map.contains_key(id)) => {}
            _ => incomplete = true,
        }
        if incomplete {
            result
                .gaps
                .push(format!("incomplete Istanbul function data for {file}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolver() -> Resolver {
        Resolver::new(
            Path::new("/repo"),
            vec![
                "frontend/src/components/Card.tsx".into(),
                "frontend/src/pages/index.tsx".into(),
                "other/Card.tsx".into(),
            ],
        )
    }

    #[test]
    fn only_absolute_paths_disambiguate_an_exact_match_with_a_nested_copy() {
        let mut resolver = Resolver::new(
            Path::new("/repo"),
            vec![
                "src/app.ts".into(),
                "nested/src/app.ts".into(),
                "other/mysrc/view.ts".into(),
            ],
        );
        assert_eq!(resolver.resolve("src/app.ts"), None);
        assert_eq!(
            resolver.resolve("file:///repo/src/app.ts?v=2").as_deref(),
            Some("src/app.ts")
        );
        assert_eq!(resolver.resolve("/repo/missing/app.ts"), None);
        assert_eq!(resolver.resolve("src/view.ts"), None);
    }

    #[test]
    fn resolves_bundler_sources_to_tracked_files() {
        let mut resolver = resolver();
        assert_eq!(
            resolver
                .resolve("turbopack:///[project]/frontend/src/pages/index.tsx")
                .as_deref(),
            Some("frontend/src/pages/index.tsx")
        );
        assert_eq!(
            resolver
                .resolve("webpack://_N_E/./src/pages/index.tsx?abc")
                .as_deref(),
            Some("frontend/src/pages/index.tsx")
        );
        assert_eq!(
            resolver
                .resolve("file:///repo/frontend/src/components/Card.tsx")
                .as_deref(),
            Some("frontend/src/components/Card.tsx")
        );
        assert_eq!(
            resolver.resolve("src/components/Card.tsx").as_deref(),
            Some("frontend/src/components/Card.tsx")
        );
        assert_eq!(resolver.resolve("Card.tsx"), None);
        assert_eq!(
            resolver.resolve("[project]/node_modules/react/index.js"),
            None
        );
    }

    #[test]
    fn javascript_line_breaks_keep_utf16_offsets() {
        let (lines, lf_lines) = line_starts("😀\r\nα\rβ\u{2028}γ\u{2029}\n");
        assert_eq!(lines, [0, 4, 6, 8, 10, 11]);
        assert_eq!(lf_lines, Some(vec![0, 4, 11]));
        assert_eq!(line_starts("a\r\nb\nc"), (vec![0, 3, 5], None));
        assert_eq!(position(&lines, 2), (0, 2));
        assert_eq!(position(&lines, 9), (3, 1));
    }

    #[test]
    fn functions_after_an_ambiguous_line_break_are_gaps() {
        // esbuild counts U+2028 as a generated line break; webpack-sources and magic-string do not.
        for (generated, map, name, range) in [
            (
                "// 😀\u{2028}function b(){return 2}",
                "AAAA;AAKA",
                "b",
                [6, 28, 1],
            ),
            (
                "/*\u{2028}*/\nfunction a(){}\nfunction b(){}",
                "AAAA;AACA;AACA",
                "a",
                [6, 20, 1],
            ),
        ] {
            let (functions, gap) = v8_functions(
                &v8_script(name, range),
                v8_sources(generated, map).path(),
                &mut resolver(),
                &mut SourceCache::default(),
            )
            .unwrap();
            assert!(functions.is_empty());
            assert!(gap.unwrap().contains("http://x/a.js"));
        }
    }

    #[test]
    fn functions_unaffected_by_an_ambiguous_line_break_still_map() {
        for (generated, range) in [
            ("function a(){}\n/*\u{2028}*/", [0, 14, 1]),
            ("function x(){}\r\nfunction a(){}", [16, 30, 1]),
        ] {
            let map = "AAAA;AACA";
            let (functions, gap) = v8_functions(
                &v8_script("a", range),
                v8_sources(generated, map).path(),
                &mut resolver(),
                &mut SourceCache::default(),
            )
            .unwrap();
            assert_eq!(gap, None);
            assert_eq!(functions.len(), 1);
            let expected = if generated.contains('\r') { 2 } else { 1 };
            assert_eq!((functions[0].start, functions[0].end), (expected, expected));
        }
    }

    fn v8_sources(generated: &str, mappings: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let map = serde_json::json!({
            "version": 3,
            "sources": ["src/pages/index.tsx"],
            "names": [],
            "mappings": mappings,
        });
        std::fs::write(
            dir.path().join("k.json"),
            serde_json::json!({"source": generated, "map": map.to_string()}).to_string(),
        )
        .unwrap();
        dir
    }

    fn v8_script(name: &str, range: [i64; 3]) -> Script {
        Script {
            url: "http://x/a.js".into(),
            source: "k".into(),
            functions: vec![ScriptFunction {
                name: name.into(),
                ranges: vec![range],
            }],
        }
    }

    #[test]
    fn maps_v8_offsets_through_the_source_map() {
        let dir = tempfile::tempdir().unwrap();
        let generated = "function a(){return 1}\nfunction b(){return 2}\n";
        let map =
            r#"{"version":3,"sources":["src/pages/index.tsx"],"names":[],"mappings":"AAAA;AAKA"}"#;
        std::fs::write(
            dir.path().join("k.json"),
            serde_json::json!({ "url": "http://x/a.js", "source": generated, "map": map })
                .to_string(),
        )
        .unwrap();
        let script = Script {
            url: "http://x/a.js".into(),
            source: "k".into(),
            functions: vec![
                ScriptFunction {
                    name: "a".into(),
                    ranges: vec![[0, 22, 1]],
                },
                ScriptFunction {
                    name: "b".into(),
                    ranges: vec![[23, 45, 0]],
                },
            ],
        };
        let (functions, gap) = v8_functions(
            &script,
            dir.path(),
            &mut resolver(),
            &mut SourceCache::default(),
        )
        .unwrap();
        assert_eq!(gap, None);
        assert_eq!(functions.len(), 2);
        assert_eq!(
            (
                functions[0].file.as_str(),
                functions[0].start,
                functions[0].end,
                functions[0].executed
            ),
            ("frontend/src/pages/index.tsx", 1, 1, true)
        );
        assert_eq!((functions[1].start, functions[1].executed), (6, false));
    }

    #[test]
    fn a_lost_source_or_an_undecodable_map_is_a_gap_and_a_script_without_a_map_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let save = |key: &str, content: String| {
            std::fs::write(dir.path().join(format!("{key}.json")), content).unwrap()
        };
        save("truncated", "{\"url\": \"http://x/a.js\", \"sou".into());
        save(
            "bad-map",
            serde_json::json!({ "url": "http://x/b.js", "source": "f()", "map": "{" }).to_string(),
        );
        save(
            "bad-inline",
            serde_json::json!({
                "url": "http://x/c.js",
                "source": "f()",
                "map": "data:application/json;base64,!!!"
            })
            .to_string(),
        );
        save(
            "no-map",
            serde_json::json!({
                "url": "http://x/d.js",
                "source": "const m = \"sourceMappingURL=data:x\";",
                "map": null
            })
            .to_string(),
        );
        save(
            "data-map",
            serde_json::json!({
                "url": "http://x/e.js",
                "source": "f()",
                "map": "data:application/json;base64,eyJ2ZXJzaW9uIjozLCJzb3VyY2VzIjpbXSwibmFtZXMiOltdLCJtYXBwaW5ncyI6IiJ9"
            })
            .to_string(),
        );
        let script = |key: &str| Script {
            url: format!("http://x/{key}.js"),
            source: key.into(),
            functions: Vec::new(),
        };
        let mut cache = SourceCache::default();
        for key in ["missing", "truncated", "bad-map", "bad-inline"] {
            let gap =
                v8_functions(&script(key), dir.path(), &mut resolver(), &mut cache).expect_err(key);
            assert!(gap.contains(&format!("http://x/{key}.js")), "{gap}");
        }
        assert!(
            cache
                .get(dir.path(), "no-map")
                .unwrap()
                .line_starts
                .is_empty()
        );
        assert_eq!(cache.get(dir.path(), "data-map").unwrap().line_starts, [0]);
        for key in ["no-map", "data-map"] {
            let (functions, gap) =
                v8_functions(&script(key), dir.path(), &mut resolver(), &mut cache).expect(key);
            assert!(functions.is_empty(), "{key}");
            assert_eq!(gap, None, "{key}");
        }
    }

    #[test]
    fn missing_istanbul_counters_are_gaps_but_zero_is_valid() {
        let dir = tempfile::tempdir().unwrap();
        let loc = serde_json::json!({"start":{"line":3},"end":{"line":4}});
        let data = serde_json::json!({
            "src/components/Card.tsx": {
                "fnMap": {"0":{"name":"never","loc":loc}, "1":{"name":"lost","loc":loc}},
                "f":{"0":0}
            }
        });
        std::fs::write(dir.path().join("istanbul-1.json"), data.to_string()).unwrap();
        let result = read_test_coverage(
            dir.path(),
            dir.path(),
            &mut resolver(),
            &mut SourceCache::default(),
        );
        assert_eq!(result.gaps.len(), 1);
        assert!(result.gaps[0].contains("Card.tsx"));
        assert_eq!(result.functions.len(), 1);
        assert_eq!(result.functions[0].name, "never");
        assert!(!result.functions[0].executed);
    }

    #[test]
    fn invalid_istanbul_locations_are_not_truncated_or_treated_as_complete() {
        for (start, end) in [(0, 1), (4, 3), (1, u64::from(u32::MAX) + 1)] {
            let data = serde_json::json!({"src/components/Card.tsx":{
                "fnMap":{"0":{"loc":{"start":{"line":start},"end":{"line":end}}}},
                "f":{"0":1}
            }});
            let mut result = TestCoverage::default();
            read_istanbul(&data, &mut resolver(), &mut result);
            assert!(result.functions.is_empty());
            assert_eq!(result.gaps.len(), 1);
        }
    }

    #[test]
    fn orphan_or_missing_istanbul_counters_are_gaps() {
        for data in [
            serde_json::json!({"src/components/Card.tsx":{"fnMap":{},"f":{"0":1}}}),
            serde_json::json!({"src/components/Card.tsx":{"fnMap":{}}}),
        ] {
            let mut result = TestCoverage::default();
            read_istanbul(&data, &mut resolver(), &mut result);
            assert!(result.functions.is_empty());
            assert_eq!(result.gaps.len(), 1);
            assert!(result.gaps[0].contains("Card.tsx"));
        }
    }

    #[test]
    fn non_object_istanbul_coverage_is_a_gap() {
        let mut result = TestCoverage::default();
        read_istanbul(&serde_json::json!([1, 2]), &mut resolver(), &mut result);
        assert!(result.functions.is_empty());
        assert_eq!(result.gaps, vec!["Istanbul coverage is not an object"]);
    }

    #[test]
    fn missing_istanbul_function_map_is_a_gap_only_for_tracked_files() {
        let mut result = TestCoverage::default();
        let data = serde_json::json!({"src/components/Card.tsx":{"f":{}}});
        read_istanbul(&data, &mut resolver(), &mut result);
        assert_eq!(result.gaps.len(), 1);
        assert!(result.gaps[0].contains("missing Istanbul function map"));
        assert!(result.gaps[0].contains("Card.tsx"));

        let mut result = TestCoverage::default();
        let data = serde_json::json!({"/elsewhere/lib.js":{"f":{}}});
        read_istanbul(&data, &mut resolver(), &mut result);
        assert!(result.gaps.is_empty());
    }

    #[test]
    fn reads_istanbul_function_maps() {
        let coverage = serde_json::json!({
            "/repo/frontend/src/components/Card.tsx": {
                "path": "/repo/frontend/src/components/Card.tsx",
                "fnMap": { "0": { "name": "Card", "loc": { "start": { "line": 3 }, "end": { "line": 9 } } } },
                "f": { "0": 2 }
            }
        });
        let mut result = TestCoverage::default();
        read_istanbul(&coverage, &mut resolver(), &mut result);
        assert!(result.gaps.is_empty());
        let functions = result.functions;
        assert_eq!(functions.len(), 1);
        assert_eq!(
            (functions[0].start, functions[0].end, functions[0].executed),
            (3, 9, true)
        );
    }

    #[test]
    fn an_ambiguous_function_keeps_the_other_functions_of_its_script() {
        let sources = v8_sources("function a(){}\u{2028}function b(){}", "AAAA;AAKA");
        let coverage = tempfile::tempdir().unwrap();
        std::fs::write(
            coverage.path().join("v8-1.json"),
            serde_json::json!([{
                "url": "http://x/a.js",
                "source": "k",
                "functions": [
                    {"name": "a", "ranges": [[0, 14, 1]]},
                    {"name": "b", "ranges": [[15, 29, 1]]},
                ],
            }])
            .to_string(),
        )
        .unwrap();
        let read = read_test_coverage(
            coverage.path(),
            sources.path(),
            &mut resolver(),
            &mut SourceCache::default(),
        );
        assert_eq!(read.gaps.len(), 1);
        let mapped: Vec<_> = read
            .functions
            .iter()
            .map(|f| (f.name.as_str(), f.start, f.end))
            .collect();
        assert_eq!(mapped, [("a", 1, 1)]);
    }
}
