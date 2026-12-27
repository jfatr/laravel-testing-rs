//! `suite bisect CASE`: which earlier case makes one fail, and what it left behind. It repeats, on one
//! worker, what the worker of the failed case ran before it, with fewer cases each time.
use super::order::{self, Record, Sequence};
use super::{Build, Cases, Options, Suite, build, cases, execute, lock_output, read_json, workers};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Batch and case, by their names.
type Step = (String, String);

/// What the case did in a repetition.
#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    Passed,
    Failed,
}

/// One thing that a process has, as state.php describes it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Entry {
    text: String,
    /// Whether the earlier value can be given back, to see if that is what matters.
    back: bool,
    value: Option<String>,
}
type State = BTreeMap<String, Entry>;

/// The test file and the name of each case.
type Names = BTreeMap<Step, (String, String)>;

struct Bisect<'a> {
    suite: &'a mut Suite,
    o: Options,
    output: PathBuf,
    names: Names,
    victim: Step,
    folder: tempfile::TempDir,
    runs: usize,
    baseline: Option<End>,
}

pub fn run(suite: &mut Suite, o: Options) -> Result<()> {
    let home = suite.base.join(".laravel-test");
    let output = o.output.clone().unwrap_or_else(|| home.join("out"));
    let text = o.victim.clone().context("a case")?;
    // A concurrent run can prune old records while publishing its own.
    fs::create_dir_all(&output)?;
    let _lock = lock_output(&output, false)?;
    let paths = match &o.order {
        Some(path) => vec![path.clone()],
        None => order::records(&output)?,
    };
    ensure!(
        !paths.is_empty(),
        "No run has kept its order in {}: run the suite first, or give the record with --order",
        output.join("orders").display()
    );
    let (record, names, victim) = find(suite, &paths, &text)?;
    let label = |step: &Step| {
        let (file, name) = &names[step];
        format!("{file}: {name}")
    };
    println!("Case: {}", label(&victim));
    let failed = record.failed.contains(&victim);
    let (own, worker) = before(&record, &victim)?;
    println!(
        "{} in that run, after {} cases in its PHP process and {} in its worker",
        if failed { "It failed" } else { "It passed" },
        own.len(),
        worker.len()
    );
    // Only the binaries that the repetitions need.
    suite.batches.retain(|batch| {
        let name = order::batch_name(batch);
        name == victim.0 || worker.iter().any(|(batch, _)| *batch == name)
    });
    let output = output.join("bisect");
    fs::create_dir_all(&output)?;
    let output = output.canonicalize()?;
    let cache = o.cache.clone().unwrap_or_else(|| home.join("cache"));
    fs::create_dir_all(&cache)?;
    let cache = Some(cache.canonicalize()?);
    let _build = lock_output(&output, false)?;
    Build::prepare(suite, &output)?;
    build(
        suite,
        &output,
        o.jobs.unwrap_or_else(workers),
        cache.clone(),
        None,
        None,
    )?;
    let timeout = o.timeout;
    let mut bisect = Bisect {
        suite,
        o: Options {
            only: record.only.clone(),
            cases: Cases::new(),
            workers: Some(1),
            timings: None,
            failures: None,
            report: None,
            seed: Some(record.seed),
            timeout,
            cache,
            ..o
        },
        output,
        names,
        victim,
        folder: tempfile::tempdir()?,
        runs: 0,
        baseline: None,
    };
    let line = bisect.explain(failed, &own, &worker, &record)?;
    println!("{line}");
    Ok(())
}

// The newest run where a case with this text failed, or else the newest that has the case.
fn find(suite: &mut Suite, paths: &[PathBuf], text: &str) -> Result<(Record, Names, Step)> {
    let mut passed = None;
    let mut old = None;
    for path in paths {
        let record = match order::read(path) {
            Ok(record) => record,
            Err(error) => {
                old.get_or_insert(error);
                continue;
            }
        };
        let planned = suite.plan(&record.only, &record.cases);
        if planned.is_err() || order::batches(suite)? != record.batches {
            old.get_or_insert_with(|| {
                anyhow::anyhow!("The tests changed since the run of {}", path.display())
            });
            continue;
        }
        let mut names = BTreeMap::new();
        for batch in &suite.batches {
            for (file, name, rust) in cases(&read_json(&batch.join("report.json"))?) {
                names.insert(
                    (order::batch_name(batch), rust.to_string()),
                    (file.to_string(), name.to_string()),
                );
            }
        }
        let ran: Vec<Step> = record
            .workers
            .values()
            .flatten()
            .flat_map(|process| {
                let step = |case: &String| (process.batch.clone(), case.clone());
                process.cases.iter().map(step)
            })
            .collect();
        for failed in [true, false] {
            let found: Vec<&Step> = ran
                .iter()
                .filter(|step| {
                    if failed {
                        record.failed.contains(step)
                    } else {
                        record.passed.contains(*step)
                    }
                })
                .collect();
            match choose(&found, &names, text)? {
                Some(step) if failed => return Ok((record, names, step)),
                Some(step) if passed.is_none() => {
                    passed = Some((record, names, step));
                    break;
                }
                _ => {}
            }
        }
    }
    if let Some((record, names, step)) = passed {
        suite.plan(&record.only, &record.cases)?;
        return Ok((record, names, step));
    }
    let error = anyhow::anyhow!("No kept run has a case with \"{text}\" that used PHP");
    Err(match old {
        Some(old) => error.context(format!("{old:#}. Run the suite again")),
        None => error,
    })
}

// The case whose `file: name` is the text, or the only one that has it.
fn choose(steps: &[&Step], names: &Names, text: &str) -> Result<Option<Step>> {
    let label = |step: &Step| {
        names
            .get(step)
            .map(|(file, name)| format!("{file}: {name}"))
            .unwrap_or_default()
    };
    if let Some(step) = steps.iter().find(|step| label(step) == text) {
        return Ok(Some((*step).clone()));
    }
    let found: Vec<&&Step> = steps
        .iter()
        .filter(|step| label(step).contains(text))
        .collect();
    match found.as_slice() {
        [] => Ok(None),
        [step] => Ok(Some((**step).clone())),
        several => bail!(
            "{} cases have \"{text}\" in their name. Give all of one:\n- {}",
            several.len(),
            several
                .iter()
                .take(10)
                .map(|step| label(step))
                .collect::<Vec<_>>()
                .join("\n- ")
        ),
    }
}

// What ran before the case in its PHP process, and in all the processes of its worker, in order.
fn before(record: &Record, victim: &Step) -> Result<(Vec<Step>, Vec<Step>)> {
    for processes in record.workers.values() {
        let mut worker = Vec::new();
        for process in processes {
            let steps = process
                .cases
                .iter()
                .map(|case| (process.batch.clone(), case.clone()));
            let mut own: Vec<Step> = steps.collect();
            if let Some(place) = own.iter().position(|step| step == victim) {
                own.truncate(place);
                worker.extend(own.iter().cloned());
                return Ok((own, worker));
            }
            worker.append(&mut own);
        }
    }
    bail!("The record does not say what ran before the case")
}

// The cases of the other workers that were running when this one began, or began before it ended.
fn beside(record: &Record, victim: &Step) -> Vec<Step> {
    let mut found = Vec::new();
    let timeline = |processes: &Vec<order::Process>| -> Vec<(Step, u64)> {
        let of = |process: &order::Process| {
            let steps = process.cases.iter().zip(&process.at);
            let step = |(case, at): (&String, &u64)| ((process.batch.clone(), case.clone()), *at);
            steps.map(step).collect::<Vec<_>>()
        };
        processes.iter().flat_map(of).collect()
    };
    let lines: Vec<_> = record.workers.values().map(timeline).collect();
    let end = |line: &[(Step, u64)], place: usize| line.get(place + 1).map_or(u64::MAX, |x| x.1);
    let Some((from, to)) = lines.iter().find_map(|line| {
        let place = line.iter().position(|(step, _)| step == victim)?;
        Some((line[place].1, end(line, place)))
    }) else {
        return found;
    };
    for line in &lines {
        for (place, (step, at)) in line.iter().enumerate() {
            if step != victim && *at <= to && end(line, place) >= from && *at + 60_000 > from {
                found.push(step.clone());
            }
        }
    }
    // Its own worker ran one at a time.
    let own = lines
        .iter()
        .find(|line| line.iter().any(|(step, _)| step == victim));
    found.retain(|step| own.is_none_or(|line| !line.iter().any(|(other, _)| other == step)));
    found
}

/// The smallest part of `items`, in its order, for which `holds` is still true, one item less at a
/// time at the end: delta debugging (ddmin), the later items first since the last case is the likeliest.
fn smallest<T: Clone>(
    items: Vec<T>,
    mut holds: impl FnMut(&[T]) -> Result<bool>,
) -> Result<Vec<T>> {
    let mut items = items;
    let mut parts = 2;
    while items.len() > 1 {
        let size = items.len().div_ceil(parts);
        let mut next = None;
        for part in items.chunks(size).rev() {
            if holds(part)? {
                next = Some((part.to_vec(), 2));
                break;
            }
        }
        if next.is_none() && parts > 2 {
            for from in (0..items.len()).step_by(size) {
                let mut rest = items.clone();
                rest.drain(from..(from + size).min(items.len()));
                if holds(&rest)? {
                    next = Some((rest, (parts - 1).max(2)));
                    break;
                }
            }
        }
        match next {
            Some((fewer, split)) => (items, parts) = (fewer, split),
            None if parts >= items.len() => break,
            None => parts = (parts * 2).min(items.len()),
        }
    }
    Ok(items)
}

impl Bisect<'_> {
    fn label(&self, step: &Step) -> String {
        self.names.get(step).map_or_else(
            || format!("{} of {}", step.1, step.0),
            |(file, name)| format!("{file}: {name}"),
        )
    }

    // Run these cases and then the case, on one worker. `state`: what state.php does before it.
    fn after(&mut self, steps: &[Step], state: Option<&Path>) -> Result<End> {
        let end = self.repeat(steps, state)?;
        // A fresh worker may still see a committed row, a file, or a cache key.
        // Check the reverse search (a case that only passed in the suite) too.
        if let Some(alone) = self.baseline {
            let check = if steps.is_empty() {
                end
            } else if end == End::Failed || end != alone {
                self.repeat(&[], None)?
            } else {
                return Ok(end);
            };
            ensure!(
                check == alone,
                "{} changed alone from {alone:?} to {check:?} after a replay with {} preceding cases. State may outlive the PHP process, or the result may vary. Cannot identify a cause",
                self.label(&self.victim),
                steps.len()
            );
        }
        Ok(end)
    }

    fn repeat(&mut self, steps: &[Step], state: Option<&Path>) -> Result<End> {
        let mut sequence: Vec<(usize, Vec<String>)> = Vec::new();
        let place = |suite: &Suite, name: &str| {
            suite
                .batches
                .iter()
                .position(|batch| order::batch_name(batch) == name)
                .with_context(|| format!("The batch {name} is gone"))
        };
        for (batch, case) in steps.iter().chain([&self.victim]) {
            let index = place(self.suite, batch)?;
            match sequence.last_mut() {
                Some((last, cases)) if *last == index => cases.push(case.clone()),
                _ => sequence.push((index, vec![case.clone()])),
            }
        }
        // The runner takes each batch of the plan once: plan only those of the sequence.
        let batches: Vec<PathBuf> = sequence
            .iter()
            .map(|(index, _)| self.suite.batches[*index].clone())
            .collect();
        for (new, (index, _)) in sequence.iter_mut().enumerate() {
            *index = new;
        }
        let victim = (sequence.len() - 1, self.victim.1.clone());
        let all = std::mem::replace(&mut self.suite.batches, batches);
        let env: Vec<(&str, &Path)> = state.map(|path| ("UNIT_STATE", path)).into_iter().collect();
        let sequence = Sequence(sequence);
        let ran = execute(
            self.suite,
            &self.o,
            &self.output,
            false,
            Some(&sequence),
            &env,
        );
        self.suite.batches = all;
        self.runs += 1;
        let ran = ran?;
        let outcome = ran.outcome;
        let complete = ran.whole && (ran.success || !outcome.failed.is_empty());
        Ok(if complete && outcome.failed.contains(&victim) {
            End::Failed
        } else if complete && outcome.passed_case(victim.0, &victim.1) {
            End::Passed
        } else {
            // Nobody has seen why.
            let log = fs::read(ran.queue.path().join("cases.log")).unwrap_or_default();
            let log = String::from_utf8_lossy(&log);
            let lines: Vec<&str> = log.lines().filter(|line| !line.trim().is_empty()).collect();
            for line in &lines[lines.len().saturating_sub(5)..] {
                println!("    {}", line.chars().take(300).collect::<String>());
            }
            bail!(
                "{} gave no result or the replay was incomplete. Cannot continue bisect",
                self.label(&self.victim)
            )
        })
    }

    fn told(&mut self, what: &str, steps: &[Step]) -> Result<End> {
        let started = std::time::Instant::now();
        let end = self.after(steps, None)?;
        let said = match end {
            End::Passed => "passes",
            End::Failed => "fails",
        };
        println!(
            "  {what}: {said} ({:.1} s)",
            started.elapsed().as_secs_f64()
        );
        Ok(end)
    }

    // The line that answers.
    fn explain(
        &mut self,
        failed: bool,
        own: &[Step],
        worker: &[Step],
        record: &Record,
    ) -> Result<String> {
        let name = self.label(&self.victim.clone());
        let alone = self.told("alone", &[])?;
        let bad = if failed { End::Failed } else { End::Passed };
        if alone == bad {
            if !failed {
                return Ok(format!(
                    "{name} passed in that run and passes alone: there is nothing to find"
                ));
            }
            let seed = record.seed;
            for more in 1..=4 {
                self.o.seed = Some(seed.wrapping_add(more));
                if self.told(
                    &format!("alone, with --seed {}", seed.wrapping_add(more)),
                    &[],
                )? == End::Passed
                {
                    // The same seed again, or it is not the seed that decides.
                    self.o.seed = Some(seed);
                    let again = self.told(&format!("alone, with --seed {seed}"), &[])?;
                    return Ok(if again == End::Failed {
                        format!(
                            "{name} gave different results across seeds: with --seed {seed} it fails, and with --seed {} it passes",
                            seed.wrapping_add(more)
                        )
                    } else {
                        format!("{name} both failed and passed alone with the same seed")
                    });
                }
            }
            return Ok(format!(
                "{name} fails alone too. State from a previous run may remain"
            ));
        }
        self.baseline = Some(alone);
        let mut found = None;
        for (what, steps) in [("in its process", own), ("in its worker", worker)] {
            // The second list can be the first one.
            if steps.is_empty() || found.is_some() || what == "in its worker" && steps == own {
                continue;
            }
            // Without a seed that fixes the time, one more try.
            for _ in 0..2 {
                let count = steps.len();
                if self.told(&format!("after the {count} cases {what}"), steps)? == bad {
                    found = Some(steps.to_vec());
                    break;
                }
            }
        }
        let Some(steps) = found else {
            let mut text = format!(
                "{name} {} alone and after the {} cases of its worker, in their order: the recorded result did not repeat. Timing or concurrent cases may matter",
                if alone == End::Failed {
                    "fails"
                } else {
                    "passes"
                },
                worker.len()
            );
            for step in beside(record, &self.victim).iter().take(20) {
                text.push_str(&format!("\n- {}", self.label(step)));
            }
            return Ok(text);
        };
        let guilty = {
            let mut holds = |part: &[Step]| {
                let what = match part {
                    [one] => format!("after {}", self.label(one)),
                    several => format!("after {} cases", several.len()),
                };
                Ok(self.told(&what, part)? == bad)
            };
            smallest(steps.clone(), &mut holds)?
        };
        // The search ends with a list that it saw fail once. Look again at both ends.
        if self.told("again after those", &guilty)? != bad {
            return Ok(format!(
                "{name}: the reduced order gave different results. No cause confirmed"
            ));
        }
        let causes = self.causes(&guilty, &steps, alone)?;
        let others: Vec<String> = guilty.iter().map(|step| self.label(step)).collect();
        let others = others.join(" and ");
        let mut text = if failed {
            format!("{name} fails after {others}")
        } else {
            format!("{name} passes after {others}")
        };
        text.push_str(&causes);
        Ok(text)
    }

    fn picture(&self, run: usize) -> PathBuf {
        self.folder.path().join(format!("state-{run}.json"))
    }

    // The end of the case after these ones, and the picture before it. `restore`: the names that go
    // back to what they are in the picture `from`.
    fn state(&mut self, steps: &[Step], from: &Path, restore: &[String]) -> Result<(End, State)> {
        let save = self.picture(self.runs);
        let order = self.folder.path().join("order.json");
        let text = json!({"case": self.victim.1, "batch": self.victim.0, "save": save, "from": from, "restore": restore});
        fs::write(&order, serde_json::to_vec(&text)?)?;
        let end = self.after(steps, Some(&order))?;
        // The case can have ended before its picture.
        let state = match fs::read(&save) {
            Ok(text) => serde_json::from_slice(&text)?,
            Err(_) => State::new(),
        };
        Ok((end, state))
    }

    // What the guilty cases left that changes the end of the case: "because of X".
    fn causes(&mut self, guilty: &[Step], steps: &[Step], good: End) -> Result<String> {
        // Any case leaves something, such as the classes that it loads. Next to one that does no
        // harm, there is less to look at than next to a new process.
        let harmless = steps
            .iter()
            .rev()
            .filter(|step| !guilty.contains(step) && guilty.iter().any(|one| one.0 == step.0))
            .take(2)
            .cloned()
            .collect::<Vec<_>>();
        // Two pictures of a case that ends well: what is not the same in both does not matter.
        let nowhere = PathBuf::new();
        let mut clean: Vec<(PathBuf, State)> = Vec::new();
        let harmless = harmless.iter().map(std::slice::from_ref);
        for other in harmless.chain([&[][..], &[][..]]) {
            let path = self.picture(self.runs);
            let (end, state) = self.state(other, &nowhere, &[])?;
            if end == good && !state.is_empty() {
                clean.push((path, state));
            }
            if clean.len() == 2 {
                break;
            }
        }
        let (end, dirty) = self.state(guilty, &nowhere, &[])?;
        let Some((from, first)) = clean.first() else {
            return Ok(String::new());
        };
        if end == good || dirty.is_empty() {
            return Ok(String::new());
        }
        let mut changes = differences(first, &dirty);
        for (_, other) in &clean[1..] {
            let moves = differences(first, other);
            changes.retain(|change| !moves.iter().any(|other| other.name == change.name));
        }
        println!("  what is not as after another case: {}", changes.len());
        let undo: Vec<String> = changes
            .iter()
            .filter(|change| change.undo)
            .map(|change| change.name.clone())
            .collect();
        if !undo.is_empty() && self.state(guilty, from, &undo)?.0 == good {
            let causes = smallest(undo, |part| Ok(self.state(guilty, from, part)?.0 == good))?;
            let causes = changes
                .iter()
                .filter(|change| causes.contains(&change.name))
                .map(Change::to_string)
                .collect::<Vec<_>>();
            return Ok(format!(", because of {}", causes.join(" and ")));
        }
        // Given back, the others made no difference. What the guilty cases do not have is what
        // another one loaded. First, what outlives the process.
        let mut left: Vec<&Change> = changes
            .iter()
            .filter(|change| !change.undo && change.after.is_some())
            .collect();
        left.sort_by_key(|change| !outlives(&change.name));
        Ok(match left.as_slice() {
            [] => ". The cause was not found".into(),
            [one] => format!(", possible difference: {one}"),
            several => {
                let mut text = ". The cause can be one of these, not proved:".to_string();
                for change in several.iter().take(12) {
                    text.push_str(&format!("\n- {change}"));
                }
                text
            }
        })
    }
}

// Whether another PHP process would find it too.
fn outlives(name: &str) -> bool {
    ["rows of ", "sequence ", "file ", "Redis "]
        .iter()
        .any(|kind| name.starts_with(kind))
}

#[derive(Debug, PartialEq)]
struct Change {
    name: String,
    before: Option<String>,
    after: Option<String>,
    undo: bool,
}

impl std::fmt::Display for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let short = |text: &Option<String>| match text {
            None => "not set".to_string(),
            Some(text) if text.chars().count() > 80 => {
                format!("{}…", text.chars().take(80).collect::<String>())
            }
            Some(text) => text.clone(),
        };
        let (before, after) = (short(&self.before), short(&self.after));
        if before == after {
            return write!(f, "{}", self.name);
        }
        write!(f, "{} ({before} → {after})", self.name)
    }
}

fn differences(clean: &State, dirty: &State) -> Vec<Change> {
    let names: std::collections::BTreeSet<&String> = clean.keys().chain(dirty.keys()).collect();
    names
        .into_iter()
        .filter_map(|name| {
            let (before, after) = (clean.get(name), dirty.get(name));
            if before.map(|entry| &entry.text) == after.map(|entry| &entry.text) {
                return None;
            }
            Some(Change {
                name: name.clone(),
                before: before.map(|entry| entry.text.clone()),
                after: after.map(|entry| entry.text.clone()),
                // An object of another process cannot come here; what was not set can be unset.
                undo: before.or(after).is_some_and(|entry| entry.back)
                    && before.is_none_or(|entry| entry.value.is_some()),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Entry, State, differences, smallest};

    #[test]
    fn finds_the_smallest_list_that_still_fails() {
        let find = |guilty: &[u32], count: u32| {
            let mut runs = 0;
            let found = smallest((0..count).collect(), |part| {
                runs += 1;
                Ok(guilty.iter().all(|one| part.contains(one)))
            });
            (found.unwrap(), runs)
        };
        for one in 0..100 {
            let (found, runs) = find(&[one], 100);
            assert_eq!(found, [one]);
            assert!(runs <= 14, "{runs} runs for {one}");
        }
        assert_eq!(find(&[3, 77], 100).0, [3, 77]);
        assert_eq!(find(&[0, 1, 99], 100).0, [0, 1, 99]);
        assert_eq!(find(&[0], 1).0, [0]);
    }

    #[test]
    fn a_change_says_the_value_before_and_after() {
        let entry = |text: &str, value: bool| Entry {
            text: text.into(),
            back: true,
            value: value.then(String::new),
        };
        let clean = State::from([
            ("ini precision".into(), entry("'14'", true)),
            ("static A::$b".into(), entry("App\\C[]", false)),
            ("umask".into(), entry("18", true)),
        ]);
        let dirty = State::from([
            ("ini precision".into(), entry("'3'", true)),
            ("static A::$b".into(), entry("App\\D[]", false)),
            ("static A::$new".into(), entry("App\\D[]", false)),
            ("umask".into(), entry("18", true)),
        ]);
        let found: Vec<(String, bool)> = differences(&clean, &dirty)
            .iter()
            .map(|change| (change.to_string(), change.undo))
            .collect();
        assert_eq!(
            found,
            [
                ("ini precision ('14' → '3')".to_string(), true),
                ("static A::$b (App\\C[] → App\\D[])".to_string(), false),
                ("static A::$new (not set → App\\D[])".to_string(), true),
            ]
        );
    }
}
