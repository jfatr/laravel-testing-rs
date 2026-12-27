//! The order of a run: `--shuffle` and `--seed`, and the record of what each worker ran, one case
//! after another, that `suite bisect` reads.
use super::{Cases, Options, Outcome, Suite, cases, digest_text, read_json};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Batches by their index, and the cases to run of each, in order.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Sequence(pub Vec<(usize, Vec<String>)>);

impl Sequence {
    pub fn len(&self) -> usize {
        self.0.iter().map(|(_, cases)| cases.len()).sum()
    }

    // The pools read the cases of batch N in `cases-N`. Returns the order of the batches.
    pub fn write(&self, queue: &Path) -> Result<Vec<usize>> {
        for (index, cases) in &self.0 {
            fs::write(queue.join(format!("cases-{index}")), cases.join("\n"))?;
        }
        Ok(self.0.iter().map(|(index, _)| *index).collect())
    }
}

/// Short, since people copy it.
pub fn new_seed() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |now| now.as_nanos() as u64);
    Random(now ^ u64::from(std::process::id())).next() % 1_000_000
}

// SplitMix64: the same numbers for the same seed in every version of the tool.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for last in (1..items.len()).rev() {
            items.swap(last, (self.next() % (last as u64 + 1)) as usize);
        }
    }
}

/// Every batch and every case of the plan, in the order of this seed.
pub fn shuffled(suite: &Suite, seed: u64) -> Result<Sequence> {
    let mut random = Random(seed);
    let mut batches = Vec::new();
    for (index, batch) in suite.batches.iter().enumerate() {
        let report = read_json(&batch.join("report.json"))?;
        let mut names: Vec<String> = cases(&report).map(|(_, _, rust)| rust.into()).collect();
        random.shuffle(&mut names);
        batches.push((index, names));
    }
    random.shuffle(&mut batches);
    // A batch whose tests are all skipped has nothing to put in order, and runs as always.
    Ok(Sequence(batches))
}

/// The line that says how to repeat a run.
pub fn told(shuffle: bool, seed: u64, workers: usize) -> String {
    if shuffle {
        format!("Order: shuffled. To repeat it: --shuffle --seed {seed} --workers {workers}")
    } else {
        format!("Order: the longest first. Random numbers: --seed {seed}")
    }
}

/// What one PHP process of a worker ran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Process {
    pub batch: String,
    pub cases: Vec<String>,
    /// Milliseconds since 1970 at which each case began.
    pub at: Vec<u64>,
}

/// A run that ended, as `suite bisect` needs it.
#[derive(Debug, Serialize, Deserialize)]
pub struct Record {
    pub version: u32,
    pub seed: u64,
    /// The selection that the run planned its batches from.
    pub only: Vec<String>,
    pub cases: Cases,
    /// The cases of each batch have to be the same to repeat the run: their digest.
    pub batches: BTreeMap<String, String>,
    /// Each worker's processes, one after another. A worker has its own databases.
    pub workers: BTreeMap<usize, Vec<Process>>,
    /// Batch and case.
    pub failed: Vec<(String, String)>,
    // Starting a case does not imply it passed: it may have skipped or crashed.
    pub passed: BTreeSet<(String, String)>,
}

pub const VERSION: u32 = 2;
/// How many runs an output folder remembers: a run of one file must not hide the one that failed.
const KEPT: usize = 20;

pub fn batch_name(batch: &Path) -> String {
    batch
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// The digest of each batch of the plan.
pub fn batches(suite: &Suite) -> Result<BTreeMap<String, String>> {
    suite
        .batches
        .iter()
        .map(|batch| {
            let report = read_json(&batch.join("report.json"))?;
            let text: String = cases(&report)
                .map(|(file, name, rust)| format!("{file}\0{name}\0{rust}\n"))
                .collect();
            Ok((batch_name(batch), digest_text(&text)))
        })
        .collect()
}

pub fn keep(
    suite: &Suite,
    o: &Options,
    output: &Path,
    queue: &Path,
    seed: u64,
    outcome: &Outcome,
) -> Result<()> {
    let mut workers = BTreeMap::new();
    for entry in fs::read_dir(queue)? {
        let entry = entry?;
        if let Some(worker) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.strip_prefix("ran-")?.parse().ok())
        {
            workers.insert(worker, processes(&fs::read_to_string(entry.path())?));
        }
    }
    let record = Record {
        version: VERSION,
        seed,
        only: o.only.clone(),
        cases: o.cases.clone(),
        batches: batches(suite)?,
        workers,
        passed: outcome
            .times
            .iter()
            .flat_map(|(&index, cases)| {
                cases
                    .keys()
                    .filter(move |case| outcome.passed_case(index, case))
                    .map(move |case| (batch_name(&suite.batches[index]), case.clone()))
            })
            .collect(),
        failed: outcome
            .failed
            .iter()
            .map(|(index, case)| (batch_name(&suite.batches[*index]), case.clone()))
            .collect(),
    };
    let folder = output.join("orders");
    fs::create_dir_all(&folder)?;
    let new = super::temporary_output(&folder)?;
    serde_json::to_writer(new.as_file(), &record)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    // Two runs can end at once, and one of them drop what the other lists.
    new.persist(folder.join(format!("{now:015}-{}.json", std::process::id())))?;
    let records = records(output)?;
    for old in records.iter().skip(KEPT) {
        let _ = fs::remove_file(old);
    }
    Ok(())
}

// The lines `process batch case milliseconds` of one worker. The last one can be cut.
fn processes(text: &str) -> Vec<Process> {
    let mut found: Vec<(&str, Process)> = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        let [pid, batch, case, at] = words.as_slice() else {
            continue;
        };
        let Ok(at) = at.parse() else { continue };
        if !matches!(found.last(), Some((last, process)) if last == pid && process.batch == *batch)
        {
            let process = Process {
                batch: batch.to_string(),
                cases: Vec::new(),
                at: Vec::new(),
            };
            found.push((pid, process));
        }
        if let Some((_, process)) = found.last_mut() {
            process.cases.push(case.to_string());
            process.at.push(at);
        }
    }
    found.into_iter().map(|(_, process)| process).collect()
}

/// The records of an output folder, the newest first.
pub fn records(output: &Path) -> Result<Vec<PathBuf>> {
    let folder = output.join("orders");
    if !folder.is_dir() {
        return Ok(Vec::new());
    }
    let mut found: Vec<PathBuf> = fs::read_dir(folder)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|end| end == "json"))
        .collect();
    found.sort();
    found.reverse();
    Ok(found)
}

pub fn read(path: &Path) -> Result<Record> {
    let value = read_json(path).with_context(|| format!("Cannot read {}", path.display()))?;
    ensure!(
        value["version"] == VERSION,
        "{} is of another version of the tool: run the suite again",
        path.display()
    );
    serde_json::from_value(value).with_context(|| format!("Invalid {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{Random, processes, told};

    #[test]
    fn skipped_batch_has_no_order_lines() {
        let queue = tempfile::tempdir().unwrap();
        super::Sequence(vec![(0, vec![])])
            .write(queue.path())
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(queue.path().join("cases-0"))
                .unwrap()
                .lines()
                .count(),
            0
        );
    }

    #[test]
    fn a_seed_always_gives_the_same_order() {
        let order = |seed| {
            let mut items: Vec<u32> = (0..10).collect();
            Random(seed).shuffle(&mut items);
            items
        };
        // Written down: a seed copied from another version has to give the same order.
        assert_eq!(order(7), EXPECTED);
        assert_ne!(order(7), order(8));
        let mut sorted = order(8);
        sorted.sort_unstable();
        assert_eq!(sorted, (0..10).collect::<Vec<_>>());
        assert!(told(true, 7, 4).ends_with("--shuffle --seed 7 --workers 4"));
    }
    const EXPECTED: [u32; 10] = [8, 1, 5, 9, 0, 4, 3, 2, 6, 7];

    #[test]
    fn the_lines_of_a_worker_are_its_processes() {
        let text =
            "10 A case_f0_1 5\n10 A case_f0_2 6\n11 A case_f0_3 7\n11 B case_f0_1 8\n11 B case_f0";
        let found = processes(text);
        let short: Vec<(&str, usize)> = found
            .iter()
            .map(|process| (process.batch.as_str(), process.cases.len()))
            .collect();
        assert_eq!(short, [("A", 2), ("A", 1), ("B", 1)]);
        assert_eq!(found[0].at, [5, 6]);
    }
}
