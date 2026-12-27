//! `--shard 2/3`: the second of three parts of the selected test files, whole files each.
//! Machines that see the same tests, and the same durations, make the same parts.
use super::{Suite, Timings, hex};
use crate::source;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// The part, from 1, and how many there are.
pub fn parse(spec: &str) -> Result<(usize, usize)> {
    let part = spec
        .split_once('/')
        .and_then(|(part, of)| Some((part.parse().ok()?, of.parse().ok()?)));
    let (part, of): (usize, usize) = part.context("--shard needs a part, such as 1/3")?;
    ensure!(
        (1..=of).contains(&part),
        "--shard {spec}: the parts are 1/{of} to {of}/{of}"
    );
    Ok((part, of))
}

/// The files of each part. The heaviest go first, each to the part with the least.
fn split(weights: BTreeMap<String, u64>, of: usize) -> Vec<Vec<String>> {
    let mut files: Vec<(Reverse<u64>, String)> = weights
        .into_iter()
        .map(|(file, weight)| (Reverse(weight), file))
        .collect();
    files.sort();
    let mut loads = vec![(0, 0); of];
    let mut parts = vec![Vec::new(); of];
    for (Reverse(weight), file) in files {
        let least = (0..of).min_by_key(|&index| loads[index]).unwrap_or(0);
        loads[least].0 += weight;
        loads[least].1 += 1;
        parts[least].push(file);
    }
    for part in &mut parts {
        part.sort();
    }
    parts
}

/// The test files of `only` in this part, and a name for the whole split: machines that print
/// another one could leave a file out. A file weighs the time of its cases in `history`, or their
/// number without one.
pub fn files(
    suite: &Suite,
    only: &[String],
    (part, of): (usize, usize),
    history: &Timings,
) -> Result<(Vec<String>, String)> {
    let manifest = source::read_manifest(&suite.tests)?;
    let excluded = suite.excluded()?;
    // One that is not translated goes too: its part says so.
    let mut files: BTreeSet<String> = suite.test_files(only)?.into_iter().collect();
    files.extend(
        manifest
            .keys()
            .filter(|file| source::selected(only, file))
            .cloned(),
    );
    let known: Vec<u64> = history
        .values()
        .flat_map(BTreeMap::values)
        .copied()
        .collect();
    let usual = known
        .iter()
        .sum::<u64>()
        .checked_div(known.len() as u64)
        .unwrap_or(1)
        .max(1);
    let weights = files.into_iter().map(|file| {
        let left_out = excluded.get(&file).map_or(&[][..], Vec::as_slice);
        let cases = manifest.get(&file).and_then(|row| row["cases"].as_array());
        let weight = cases
            .into_iter()
            .flatten()
            .filter_map(|case| case[1].as_str())
            .filter(|name| !source::excluded_case(name, left_out))
            .map(|name| {
                let known = history.get(&file).and_then(|times| times.get(name));
                known.copied().unwrap_or(usual)
            })
            .sum();
        (file, weight)
    });
    let mut parts = split(weights.collect(), of);
    let mut name = hex(&Sha256::digest(serde_json::to_vec(&parts)?));
    name.truncate(12);
    Ok((parts.swap_remove(part - 1), name))
}

#[cfg(test)]
mod tests {
    use super::{parse, split};
    use std::collections::BTreeMap;

    #[test]
    fn each_file_is_in_one_part_and_the_parts_weigh_the_same() {
        let weights: BTreeMap<String, u64> = [
            ("a", 9),
            ("b", 5),
            ("c", 4),
            ("d", 0),
            ("e", 0),
            ("f", 9),
            ("g", 0),
        ]
        .map(|(file, weight)| (file.to_string(), weight))
        .into();
        assert_eq!(
            split(weights, 3),
            [
                vec!["a".to_string(), "d".into(), "g".into()],
                vec!["e".into(), "f".into()],
                vec!["b".into(), "c".into()],
            ]
        );
        assert!(split(BTreeMap::new(), 2).iter().all(Vec::is_empty));
    }

    #[test]
    fn a_part_is_one_of_them() {
        assert_eq!(parse("2/3").unwrap(), (2, 3));
        for wrong in ["0/3", "4/3", "1", "a/b", "1/0", "-1/2"] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }
}
