use std::collections::HashMap;
use std::fs;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Span {
    pub file: u32,
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Function {
    pub name: String,
    pub spans: Vec<Span>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Binary {
    pub id: String,
    pub package: String,
    pub kind: String,
    pub packages: Vec<String>,
    pub opaque: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Unit {
    pub package: String,
    pub kind: String,
    pub binary: Option<u32>,
    pub files: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Test {
    pub binary: u32,
    pub name: String,
    pub functions: Vec<u32>,
    pub passed: bool,
    pub millis: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub js_gaps: Vec<String>,
    /// What the test read, as indexes of [`Map::reads`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<u32>,
}

/// The test name that stands for a whole binary whose harness cannot list or filter tests.
pub const OPAQUE_BINARY_TEST: &str = "*";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Map {
    pub format: u32,
    pub commit: String,
    pub created_at: u64,
    pub rustc: String,
    pub cargo_args: Vec<String>,
    pub files: Vec<String>,
    pub functions: Vec<Function>,
    pub binaries: Vec<Binary>,
    pub units: Vec<Unit>,
    pub tests: Vec<Test>,
    pub ignored: Vec<(u32, String)>,
    /// In a map of `suite test --tia-record`: the files its tests read, the folders they listed, which
    /// end with a slash, and `*` for any file. None: recorded before the map had them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reads: Option<Vec<String>>,
    /// The files, other than PHP code, that the application reads when it boots.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boot: Vec<String>,
}

pub struct Index<'a> {
    pub map: &'a Map,
    pub file_ids: HashMap<&'a str, u32>,
    units_by_file: Vec<Vec<usize>>,
    pub spans_by_file: Vec<Vec<(u32, u32, u32)>>,
    pub tests_by_function: Vec<Vec<u32>>,
    pub tests_by_file: Vec<Vec<u32>>,
}

impl Index<'_> {
    pub fn units_for(&self, file: u32) -> impl ExactSizeIterator<Item = &Unit> {
        self.units_by_file[file as usize]
            .iter()
            .map(|&id| &self.map.units[id])
    }
}

impl Map {
    /// Writes the map as JSON.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let written = (|| -> Result<()> {
            let file = fs::File::create(&temporary)
                .with_context(|| format!("creating {}", temporary.display()))?;
            let mut writer = BufWriter::new(file);
            serde_json::to_writer(&mut writer, self)?;
            writer
                .into_inner()
                .map_err(|error| error.into_error())?
                .sync_all()?;
            fs::rename(&temporary, path).with_context(|| format!("replacing {}", path.display()))
        })();
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written
    }

    /// Reads a map written by [`Map::save`].
    pub fn load(path: &Path) -> Result<Self> {
        let file = fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
        serde_json::from_reader(BufReader::new(file))
            .with_context(|| format!("parsing {}", path.display()))
    }

    /// Builds the lookup tables used by selection and `explain`.
    pub fn index(&self) -> Index<'_> {
        let mut spans_by_file = vec![Vec::new(); self.files.len()];
        for (id, function) in self.functions.iter().enumerate() {
            for span in &function.spans {
                spans_by_file[span.file as usize].push((span.start, span.end, id as u32));
            }
        }
        for spans in &mut spans_by_file {
            spans.sort_unstable();
        }
        let mut units_by_file = vec![Vec::new(); self.files.len()];
        for (id, unit) in self.units.iter().enumerate() {
            for &file in &unit.files {
                if let Some(units) = units_by_file.get_mut(file as usize)
                    && units.last() != Some(&id)
                {
                    units.push(id);
                }
            }
        }
        let mut tests_by_function = vec![Vec::new(); self.functions.len()];
        let mut tests_by_file = vec![Vec::new(); self.files.len()];
        for (test_id, test) in self.tests.iter().enumerate() {
            let test_id = test_id as u32;
            for &function in &test.functions {
                tests_by_function[function as usize].push(test_id);
                for span in &self.functions[function as usize].spans {
                    let tests = &mut tests_by_file[span.file as usize];
                    // Test IDs arrive in order, even when spans revisit a file.
                    if tests.last() != Some(&test_id) {
                        tests.push(test_id);
                    }
                }
            }
        }
        Index {
            map: self,
            file_ids: self
                .files
                .iter()
                .enumerate()
                .map(|(id, path)| (path.as_str(), id as u32))
                .collect(),
            units_by_file,
            spans_by_file,
            tests_by_function,
            tests_by_file,
        }
    }

    /// Returns `binary_id::test_name` for a test.
    pub fn test_label(&self, test: u32) -> String {
        let test = &self.tests[test as usize];
        format!("{} {}", self.binaries[test.binary as usize].id, test.name)
    }
}

/// Returns the file a map for `commit` is stored at inside `dir`.
pub fn path_for(dir: &Path, commit: &str) -> PathBuf {
    dir.join(format!("{commit}.json"))
}
