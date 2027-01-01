use crate::process::Start;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub removed: Vec<String>,
    pub added: Vec<String>,
    pub in_string: bool,
}

impl Hunk {
    /// Returns true when every removed and added line is blank or a line comment, and none of them lies inside a string literal.
    pub fn is_comment_only(&self) -> bool {
        !self.in_string && self.looks_like_comments()
    }

    fn looks_like_comments(&self) -> bool {
        self.removed.iter().chain(&self.added).all(|line| {
            let trimmed = line.trim();
            trimmed.is_empty()
                || (trimmed.starts_with("//")
                    && !trimmed.starts_with("///")
                    && !trimmed.starts_with("//!"))
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Deleted,
    Modified,
}

#[derive(Debug, Clone)]
pub struct FileChange {
    pub path: String,
    pub kind: ChangeKind,
    pub hunks: Vec<Hunk>,
}

/// Runs git in `repo` and returns its trimmed stdout.
pub fn git(repo: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .answer()
        .with_context(|| format!("running git {}", args.join(" ")))?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string())
}

/// Returns the top-level directory of the repository containing `dir`.
pub fn toplevel(dir: &Path) -> Result<PathBuf> {
    Ok(PathBuf::from(git(dir, &["rev-parse", "--show-toplevel"])?))
}

/// Resolves a revision to a full commit id, or `None` when it does not exist locally.
pub fn resolve(repo: &Path, rev: &str) -> Option<String> {
    git(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{rev}^{{commit}}"),
        ],
    )
    .ok()
}

/// Returns the merge base of two revisions.
pub fn merge_base(repo: &Path, a: &str, b: &str) -> Result<String> {
    git(repo, &["merge-base", a, b])
}

/// Lists up to `limit` ancestors of `rev`, newest first, `rev` included.
pub fn ancestors(repo: &Path, rev: &str, limit: usize) -> Result<Vec<String>> {
    Ok(
        git(repo, &["rev-list", &format!("--max-count={limit}"), rev])?
            .lines()
            .map(str::to_string)
            .collect(),
    )
}

/// Returns true when tracked files differ from HEAD or untracked files other than raw profiles exist.
pub fn is_dirty(repo: &Path) -> Result<bool> {
    Ok(
        git(repo, &["status", "--porcelain", "--untracked-files=all"])?
            .lines()
            .any(|line| {
                !line.strip_prefix("?? ").is_some_and(|path| {
                    is_profile_artifact(&unquote(path).unwrap_or_else(|| path.to_string()))
                })
            }),
    )
}

/// Returns true for a raw coverage profile, which instrumented processes leave as untracked files.
pub fn is_profile_artifact(path: &str) -> bool {
    path.ends_with(".profraw")
}

/// Diffs the working tree (staged and unstaged) and untracked files against `commit`.
pub fn changes_since(repo: &Path, commit: &str) -> Result<Vec<FileChange>> {
    let diff = git(
        repo,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-renames",
            "--no-ext-diff",
            "--no-color",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "-U0",
            commit,
            "--",
        ],
    )?;
    let mut changes = parse_diff(&diff);
    for change in &mut changes {
        mark_string_hunks(repo, commit, change);
    }
    let untracked = git(
        repo,
        &[
            "-c",
            "core.quotePath=false",
            "ls-files",
            "-z",
            "--others",
            "--exclude-standard",
        ],
    )?;
    changes.extend(
        untracked
            .split('\0')
            .filter(|path| !path.is_empty() && !is_profile_artifact(path))
            .map(|path| FileChange {
                path: path.to_string(),
                kind: ChangeKind::Added,
                hunks: Vec::new(),
            }),
    );
    Ok(changes)
}

/// Parses `git diff -U0` output into per-file changes.
pub fn parse_diff(diff: &str) -> Vec<FileChange> {
    let mut changes: Vec<FileChange> = Vec::new();
    let mut old_path: Option<String> = None;
    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            old_path = None;
            changes.push(FileChange {
                path: String::new(),
                kind: ChangeKind::Modified,
                hunks: Vec::new(),
            });
            if let Some(rest) = line.strip_prefix("diff --git ")
                && let Some(path) = git_paths(rest)
            {
                changes.last_mut().unwrap().path = path;
            }
            continue;
        }
        let Some(change) = changes.last_mut() else {
            continue;
        };
        if let Some(path) = line.strip_prefix("--- ") {
            let path = header_path(path);
            if path == "/dev/null" {
                change.kind = ChangeKind::Added;
            } else {
                old_path = path.strip_prefix("a/").map(str::to_string);
            }
        } else if let Some(path) = line.strip_prefix("+++ ") {
            let path = header_path(path);
            if path == "/dev/null" {
                change.kind = ChangeKind::Deleted;
                if let Some(old) = old_path.take() {
                    change.path = old;
                }
            } else if let Some(new) = path.strip_prefix("b/") {
                change.path = new.to_string();
            }
        } else if let Some(header) = line.strip_prefix("@@ -") {
            let mut ranges = header.split_whitespace();
            let (old_start, old_count) = hunk_range(ranges.next().unwrap_or("0"));
            let (new_start, _) = hunk_range(
                ranges
                    .next()
                    .and_then(|r| r.strip_prefix('+'))
                    .unwrap_or("0"),
            );
            change.hunks.push(Hunk {
                old_start,
                old_count,
                new_start,
                ..Hunk::default()
            });
        } else if let Some(hunk) = change.hunks.last_mut() {
            if let Some(text) = line.strip_prefix('-') {
                hunk.removed.push(text.to_string());
            } else if let Some(text) = line.strip_prefix('+') {
                hunk.added.push(text.to_string());
            }
        }
    }
    changes.retain(|change| !change.path.is_empty());
    changes
}

fn hunk_range(range: &str) -> (u32, u32) {
    match range.split_once(',') {
        Some((start, count)) => (start.parse().unwrap_or(0), count.parse().unwrap_or(1)),
        None => (range.parse().unwrap_or(0), 1),
    }
}

/// Reads a `---`/`+++` header path: drops the tab git appends to names with spaces and unquotes C-quoted names.
fn header_path(raw: &str) -> String {
    let raw = raw.strip_suffix('\t').unwrap_or(raw);
    unquote(raw).unwrap_or_else(|| raw.to_string())
}

/// Reads the old path of a `diff --git a/<old> b/<new>` line, quoted or not.
fn git_paths(rest: &str) -> Option<String> {
    if rest.starts_with('"') {
        let end = closing_quote(rest)?;
        return unquote(&rest[..=end])?
            .strip_prefix("a/")
            .map(str::to_string);
    }
    let (path, _) = rest.strip_prefix("a/")?.split_once(" b/")?;
    Some(path.to_string())
}

fn closing_quote(quoted: &str) -> Option<usize> {
    let mut escaped = false;
    for (index, character) in quoted.char_indices().skip(1) {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return Some(index),
            _ => {}
        }
    }
    None
}

/// Decodes a path git wrote between double quotes with C escapes; `None` when it is not quoted.
pub fn unquote(quoted: &str) -> Option<String> {
    let inner = quoted.strip_prefix('"')?.strip_suffix('"')?;
    let mut bytes = Vec::new();
    let mut chars = inner.bytes().peekable();
    while let Some(byte) = chars.next() {
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        match chars.next()? {
            b'n' => bytes.push(b'\n'),
            b't' => bytes.push(b'\t'),
            b'r' => bytes.push(b'\r'),
            b'a' => bytes.push(7),
            b'b' => bytes.push(8),
            b'f' => bytes.push(12),
            b'v' => bytes.push(11),
            digit @ b'0'..=b'7' => {
                let mut value = u32::from(digit - b'0');
                for _ in 0..2 {
                    let next = *chars.peek()?;
                    if !(b'0'..=b'7').contains(&next) {
                        break;
                    }
                    value = value * 8 + u32::from(next - b'0');
                    chars.next();
                }
                bytes.push(value as u8);
            }
            other => bytes.push(other),
        }
    }
    String::from_utf8(bytes).ok()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lexeme {
    Code,
    LineComment,
    BlockComment(u32),
    Quoted(u8),
    Raw(usize),
}

/// Returns, for each line of the Rust `source` (index 0 is line 1), whether it starts inside a string literal or a block comment.
pub fn lines_in_strings(source: &str) -> Vec<bool> {
    let bytes = source.as_bytes();
    let mut lines = vec![false];
    let mut state = Lexeme::Code;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        let next = bytes.get(index + 1).copied();
        match state {
            Lexeme::Code => match byte {
                b'/' if next == Some(b'/') => state = Lexeme::LineComment,
                b'/' if next == Some(b'*') => {
                    state = Lexeme::BlockComment(1);
                    index += 1;
                }
                b'"' => state = Lexeme::Quoted(b'"'),
                b'\'' => index = skip_char_literal(bytes, index),
                b'r' | b'b' if starts_raw_string(bytes, index) => {
                    let start = index + usize::from(byte == b'b') + 1;
                    let hashes = bytes[start..].iter().take_while(|&&b| b == b'#').count();
                    state = Lexeme::Raw(hashes);
                    index = start + hashes;
                }
                _ => {}
            },
            Lexeme::LineComment => {
                if byte == b'\n' {
                    state = Lexeme::Code;
                }
            }
            Lexeme::BlockComment(depth) => {
                if byte == b'*' && next == Some(b'/') {
                    state = if depth == 1 {
                        Lexeme::Code
                    } else {
                        Lexeme::BlockComment(depth - 1)
                    };
                    index += 1;
                } else if byte == b'/' && next == Some(b'*') {
                    state = Lexeme::BlockComment(depth + 1);
                    index += 1;
                }
            }
            Lexeme::Quoted(quote) => {
                if byte == b'\\' && next != Some(b'\n') {
                    index += 1;
                } else if byte == quote {
                    state = Lexeme::Code;
                }
            }
            Lexeme::Raw(hashes) => {
                if byte == b'"'
                    && bytes[index + 1..]
                        .iter()
                        .take(hashes)
                        .filter(|&&b| b == b'#')
                        .count()
                        == hashes
                {
                    state = Lexeme::Code;
                    index += hashes;
                }
            }
        }
        if bytes.get(index) == Some(&b'\n') {
            lines.push(matches!(
                state,
                Lexeme::Quoted(_) | Lexeme::Raw(_) | Lexeme::BlockComment(_)
            ));
        }
        index += 1;
    }
    lines
}

fn starts_raw_string(bytes: &[u8], index: usize) -> bool {
    if index > 0 && (bytes[index - 1].is_ascii_alphanumeric() || bytes[index - 1] == b'_') {
        return false;
    }
    let mut cursor = index;
    if bytes[cursor] == b'b' {
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b'r') {
        return false;
    }
    cursor += 1;
    while bytes.get(cursor) == Some(&b'#') {
        cursor += 1;
    }
    bytes.get(cursor) == Some(&b'"')
}

fn skip_char_literal(bytes: &[u8], index: usize) -> usize {
    match (bytes.get(index + 1), bytes.get(index + 2)) {
        (Some(b'\\'), _) => bytes[index + 2..]
            .iter()
            .position(|&b| b == b'\'')
            .map_or(index, |end| index + 2 + end),
        (Some(_), Some(b'\'')) => index + 2,
        _ => index,
    }
}

/// Marks the hunks whose changed lines start inside a string literal, in the old or the new version of the file.
fn mark_string_hunks(repo: &Path, commit: &str, change: &mut FileChange) {
    let extension = Path::new(&change.path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    if extension != "rs" {
        for hunk in &mut change.hunks {
            hunk.in_string = true;
        }
        return;
    }
    if !change.hunks.iter().any(Hunk::looks_like_comments) {
        return;
    }
    let old = git(repo, &["show", &format!("{commit}:{}", change.path)])
        .map(|source| lines_in_strings(&source))
        .unwrap_or_default();
    let new = std::fs::read_to_string(repo.join(&change.path))
        .map(|source| lines_in_strings(&source))
        .unwrap_or_default();
    let starts_in_string = |lines: &[bool], start: u32, count: usize| {
        (0..count).any(|offset| {
            (start as usize + offset)
                .checked_sub(1)
                .is_some_and(|line| lines.get(line).copied().unwrap_or(false))
        })
    };
    for hunk in &mut change.hunks {
        hunk.in_string = starts_in_string(&old, hunk.old_start, hunk.removed.len())
            || starts_in_string(&new, hunk.new_start, hunk.added.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/src/lib.rs b/src/lib.rs
index 1..2 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -3,2 +3,2 @@ fn a() {
-    let x = 1;
-    let y = 2;
+    let x = 3;
+    let y = 4;
@@ -10,0 +11 @@ fn b() {
+    // note
diff --git a/old.rs b/old.rs
deleted file mode 100644
--- a/old.rs
+++ /dev/null
@@ -1 +0,0 @@
-fn gone() {}
diff --git a/new.txt b/new.txt
new file mode 100644
--- /dev/null
+++ b/new.txt
@@ -0,0 +1 @@
+hello
";

    #[test]
    fn parses_modified_deleted_and_added_files() {
        let changes = parse_diff(DIFF);
        assert_eq!(changes.len(), 3);
        assert_eq!(changes[0].path, "src/lib.rs");
        assert_eq!(changes[0].kind, ChangeKind::Modified);
        assert_eq!(changes[0].hunks[0].old_start, 3);
        assert_eq!(changes[0].hunks[0].old_count, 2);
        assert_eq!(changes[0].hunks[1].old_start, 10);
        assert_eq!(changes[0].hunks[1].old_count, 0);
        assert!(changes[0].hunks[1].is_comment_only());
        assert!(!changes[0].hunks[0].is_comment_only());
        assert_eq!(changes[1].path, "old.rs");
        assert_eq!(changes[1].kind, ChangeKind::Deleted);
        assert_eq!(changes[1].hunks[0].old_count, 1);
        assert_eq!(changes[2].path, "new.txt");
        assert_eq!(changes[2].kind, ChangeKind::Added);
    }

    #[test]
    fn doc_comments_are_not_comment_only() {
        let hunk = Hunk {
            old_start: 1,
            old_count: 1,
            removed: vec!["/// ```".into()],
            added: vec!["/// ```rust".into()],
            ..Hunk::default()
        };
        assert!(!hunk.is_comment_only());
    }

    #[test]
    fn reads_paths_with_spaces_and_quoted_paths() {
        let diff = "diff --git a/src/my module.rs b/src/my module.rs\n--- a/src/my module.rs\t\n+++ b/src/my module.rs\t\n@@ -2 +2 @@\n-a\n+b\ndiff --git \"a/tests/caf\\303\\251 \\\"x\\\".js\" \"b/tests/caf\\303\\251 \\\"x\\\".js\"\n--- \"a/tests/caf\\303\\251 \\\"x\\\".js\"\n+++ \"b/tests/caf\\303\\251 \\\"x\\\".js\"\n@@ -1 +1 @@\n-a\n+b\n";
        let changes = parse_diff(diff);
        assert_eq!(changes[0].path, "src/my module.rs");
        assert_eq!(changes[0].hunks[0].new_start, 2);
        assert_eq!(changes[1].path, "tests/caf\u{e9} \"x\".js");
    }

    #[test]
    fn finds_lines_that_start_inside_string_literals() {
        let rust = "fn a() {\n    let s = r#\"\n// inside\n\"#;\n    // outside\n    let c = '\"';\n    let t = \"a\\\n// inside too\";\n}\n";
        let lines = lines_in_strings(rust);
        assert!(lines[2]);
        assert!(!lines[4]);
        assert!(lines[7]);
        assert!(!lines[8]);
        let doc = "/**\n// old\n*/\nstruct Cli;\n";
        let lines = lines_in_strings(doc);
        assert!(lines[1]);
        assert!(!lines[3]);
    }

    #[test]
    fn a_comment_looking_line_inside_a_string_is_not_comment_only() {
        let hunk = Hunk {
            old_start: 3,
            old_count: 1,
            new_start: 3,
            removed: vec!["// old".into()],
            added: vec!["// new".into()],
            in_string: true,
        };
        assert!(!hunk.is_comment_only());
    }

    #[test]
    fn untracked_paths_keep_their_bytes_and_raw_profiles_are_not_changes() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        git(repo, &["init", "-q"]).unwrap();
        git(
            repo,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "base",
            ],
        )
        .unwrap();
        std::fs::write(repo.join("café module.js"), "f()").unwrap();
        std::fs::write(repo.join("default_1.profraw"), "").unwrap();
        let changes = changes_since(repo, "HEAD").unwrap();
        let paths: Vec<&str> = changes.iter().map(|change| change.path.as_str()).collect();
        assert_eq!(paths, ["café module.js"]);
        std::fs::remove_file(repo.join("café module.js")).unwrap();
        assert!(!is_dirty(repo).unwrap());
    }

    #[test]
    fn no_hunk_of_a_javascript_file_is_comment_only() {
        let comment = Hunk {
            old_start: 2,
            old_count: 1,
            new_start: 2,
            removed: vec!["// old".into()],
            added: vec!["// new".into()],
            ..Hunk::default()
        };
        let mut change = FileChange {
            path: "web/app.js".into(),
            kind: ChangeKind::Modified,
            hunks: vec![comment],
        };
        mark_string_hunks(Path::new("/nonexistent"), "HEAD", &mut change);
        assert!(!change.hunks[0].is_comment_only());
    }
}
