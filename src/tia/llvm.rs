use crate::process::Start;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

pub struct Tools {
    pub profdata: PathBuf,
    pub cov: PathBuf,
}

/// Finds `llvm-profdata` and `llvm-cov` matching the LLVM version of the active rustc.
pub fn find_tools() -> Result<Tools> {
    if let (Ok(profdata), Ok(cov)) = (std::env::var("LLVM_PROFDATA"), std::env::var("LLVM_COV")) {
        return Ok(Tools {
            profdata: profdata.into(),
            cov: cov.into(),
        });
    }
    let mut dirs = Vec::new();
    if let Some(sysroot) = rustc(&["--print", "sysroot"]) {
        let host = rustc_field("host").unwrap_or_default();
        dirs.push(
            PathBuf::from(sysroot.trim())
                .join("lib/rustlib")
                .join(host)
                .join("bin"),
        );
    }
    if let Some(major) =
        rustc_field("LLVM version").and_then(|v| v.split('.').next().map(str::to_string))
    {
        for prefix in ["/opt/homebrew/opt", "/usr/local/opt"] {
            dirs.push(PathBuf::from(prefix).join(format!("llvm@{major}/bin")));
        }
        dirs.push(PathBuf::from(format!("/usr/lib/llvm-{major}/bin")));
    }
    for dir in dirs {
        let (profdata, cov) = (dir.join("llvm-profdata"), dir.join("llvm-cov"));
        if profdata.exists() && cov.exists() {
            return Ok(Tools { profdata, cov });
        }
    }
    bail!(
        "llvm-profdata/llvm-cov matching rustc's LLVM not found: install the llvm-tools rustup component or set LLVM_PROFDATA and LLVM_COV"
    )
}

fn rustc(args: &[&str]) -> Option<String> {
    let output = Command::new("rustc").args(args).answer().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Returns a field of `rustc -vV`, such as `host` or `LLVM version`.
pub fn rustc_field(field: &str) -> Option<String> {
    rustc(&["-vV"])?.lines().find_map(|line| {
        line.strip_prefix(field)?
            .strip_prefix(": ")
            .map(str::to_string)
    })
}

impl Tools {
    /// Merges raw profiles into one indexed profile.
    pub fn merge(&self, inputs: &[PathBuf], output: &Path) -> Result<()> {
        let list = output.with_extension("inputs");
        std::fs::write(
            &list,
            inputs
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("\n"),
        )?;
        let status = Command::new(&self.profdata)
            .args(["merge", "-sparse", "-f"])
            .arg(&list)
            .arg("-o")
            .arg(output)
            .finish()
            .context("running llvm-profdata merge")?;
        let _ = std::fs::remove_file(&list);
        if !status.success() {
            bail!("llvm-profdata merge failed");
        }
        Ok(())
    }

    /// Returns the names of the functions a profile executed at least once.
    pub fn covered_functions(&self, profile: &Path) -> Result<Vec<String>> {
        let output = Command::new(&self.profdata)
            .args(["show", "--covered", "--all-functions"])
            .arg(profile)
            .answer_with(Stdio::null())
            .context("running llvm-profdata show")?;
        if !output.status.success() {
            bail!("llvm-profdata show failed for {}", profile.display());
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with(' ') && !line.contains(": "))
            .map(str::to_string)
            .collect())
    }

    /// Exports the coverage mapping of `objects` and returns every function with its regions.
    pub fn export_functions(
        &self,
        objects: &[PathBuf],
        profile: &Path,
    ) -> Result<Vec<ExportFunction>> {
        let (first, rest) = objects.split_first().context("no objects to export")?;
        let mut command = Command::new(&self.cov);
        command.arg("export").arg("-format=text").arg(first);
        for object in rest {
            command.arg("-object").arg(object);
        }
        let mut child = command
            .arg("-instr-profile")
            .arg(profile)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .launch()
            .context("running llvm-cov export")?;
        let export: Export = serde_json::from_reader(BufReader::with_capacity(
            1 << 20,
            child.stdout.take().unwrap(),
        ))
        .context("parsing llvm-cov export")?;
        if !child.wait()?.success() {
            bail!("llvm-cov export failed");
        }
        Ok(export
            .data
            .into_iter()
            .flat_map(|data| data.functions)
            .collect())
    }
}

#[derive(Deserialize)]
struct Export {
    data: Vec<ExportData>,
}

#[derive(Deserialize)]
struct ExportData {
    functions: Vec<ExportFunction>,
}

#[derive(Deserialize)]
pub struct ExportFunction {
    pub name: String,
    pub regions: Vec<Vec<u64>>,
    pub filenames: Vec<String>,
}

impl ExportFunction {
    /// Returns `(filename index, first line, last line)` per file the function's regions touch.
    pub fn line_spans(&self) -> Vec<(usize, u32, u32)> {
        let mut spans: Vec<(usize, u32, u32)> = Vec::new();
        for region in &self.regions {
            let [line_start, _, line_end, _, _, file_id, ..] = region[..] else {
                continue;
            };
            let (file, start, end) = (file_id as usize, line_start as u32, line_end as u32);
            match spans.iter_mut().find(|span| span.0 == file) {
                Some(span) => {
                    span.1 = span.1.min(start);
                    span.2 = span.2.max(end);
                }
                None => spans.push((file, start, end)),
            }
        }
        spans
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_group_regions_by_file() {
        let function = ExportFunction {
            name: "f".into(),
            regions: vec![
                vec![10, 1, 12, 2, 1, 0, 0, 0],
                vec![3, 1, 4, 9, 0, 1, 0, 0],
                vec![8, 5, 20, 1, 0, 0, 0, 0],
            ],
            filenames: vec!["a.rs".into(), "m.rs".into()],
        };
        assert_eq!(function.line_spans(), vec![(0, 8, 20), (1, 3, 4)]);
    }
}
