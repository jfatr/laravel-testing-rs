//! One append-only JSONL stream per PHP process. PHP writes under LOCK_EX.
use serde::Deserialize;
use std::{collections::HashMap, fs::File, io::Read, path::Path};

#[derive(Default, Deserialize)]
struct Row {
    status: u16,
    http_count: Option<usize>,
    sent: HashMap<String, usize>,
    queued: HashMap<String, usize>,
    #[serde(default)]
    bus: HashMap<String, usize>,
    #[serde(default)]
    dispatched: Option<HashMap<String, usize>>,
    #[serde(default)]
    sent_to: Option<HashMap<String, HashMap<String, usize>>>,
    #[serde(default)]
    queued_to: Option<HashMap<String, HashMap<String, usize>>>,
    pushed: HashMap<String, usize>,
}

pub struct Recorder {
    file: File,
    totals: Row,
    buffer: Vec<u8>,
    rows: usize,
    http_rows: usize,
    event_rows: usize,
    address_rows: [usize; 2],
    bus_support: HashMap<String, usize>,
    event_support: HashMap<String, usize>,
}

impl Recorder {
    pub fn create(path: &Path) -> Self {
        let file = File::options()
            .create_new(true)
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        Self {
            file,
            totals: Row::default(),
            buffer: Vec::new(),
            rows: 0,
            http_rows: 0,
            event_rows: 0,
            address_rows: [0; 2],
            bus_support: HashMap::new(),
            event_support: HashMap::new(),
        }
    }

    pub fn recipient(&mut self, queued: bool, class: &str, address: &str) -> usize {
        self.count(if queued { "queued" } else { "sent" }, class);
        assert_eq!(
            self.address_rows[queued as usize], self.rows,
            "PHP recipient capture unavailable"
        );
        let groups = if queued {
            &self.totals.queued_to
        } else {
            &self.totals.sent_to
        };
        groups
            .as_ref()
            .unwrap()
            .get(class)
            .and_then(|g| g.get(address))
            .copied()
            .unwrap_or_default()
    }

    fn refresh(&mut self) {
        // Retain the file cursor across assertions. Release the OS lock before decoding.
        self.buffer.clear();
        self.file.lock_shared().unwrap();
        let read = self.file.read_to_end(&mut self.buffer);
        self.file.unlock().unwrap();
        if read.unwrap() != 0 {
            assert_eq!(
                self.buffer.last(),
                Some(&b'\n'),
                "incomplete PHP effects record"
            );
            for line in self.buffer.split_inclusive(|b| *b == b'\n') {
                let row: Row = serde_json::from_slice(line).expect("invalid PHP effects record");
                assert!(
                    (100..500).contains(&row.status),
                    "PHP server error: {}",
                    row.status
                );
                for (map, additions) in [
                    (&mut self.totals.sent, row.sent),
                    (&mut self.totals.queued, row.queued),
                    (&mut self.totals.pushed, row.pushed),
                ] {
                    for (name, n) in additions {
                        *map.entry(name).or_default() += n;
                    }
                }
                for (i, (dst, src)) in [
                    (&mut self.totals.sent_to, row.sent_to),
                    (&mut self.totals.queued_to, row.queued_to),
                ]
                .into_iter()
                .enumerate()
                {
                    if let Some(groups) = src {
                        self.address_rows[i] += 1;
                        let totals = dst.get_or_insert_with(HashMap::new);
                        for (class, addresses) in groups {
                            let group = totals.entry(class).or_default();
                            for (address, count) in addresses {
                                *group.entry(address).or_default() += count;
                            }
                        }
                    }
                }
                for (name, n) in row.bus {
                    *self.bus_support.entry(name.clone()).or_default() += 1;
                    *self.totals.bus.entry(name).or_default() += n;
                }
                if let Some(count) = row.http_count {
                    self.http_rows += 1;
                    *self.totals.http_count.get_or_insert(0) += count;
                }
                if let Some(events) = row.dispatched {
                    self.event_rows += 1;
                    let counts = self.totals.dispatched.get_or_insert_with(HashMap::new);
                    for (name, n) in events {
                        *self.event_support.entry(name.clone()).or_default() += 1;
                        *counts.entry(name).or_default() += n;
                    }
                }
                self.rows += 1;
            }
        }
        assert!(self.rows > 0, "PHP bridge did not record any request");
    }

    pub fn http_total(&mut self) -> usize {
        self.refresh();
        assert_eq!(self.http_rows, self.rows, "PHP HTTP capture unavailable");
        self.totals.http_count.expect("missing HTTP count")
    }

    pub fn mail_total(&mut self, queued: bool) -> usize {
        self.refresh();
        let counts = if queued {
            &self.totals.queued
        } else {
            &self.totals.sent
        };
        counts.values().sum()
    }

    pub fn count(&mut self, kind: &str, class: &str) -> usize {
        self.refresh();
        let map = match kind {
            "sent" => &self.totals.sent,
            "queued" => &self.totals.queued,
            "pushed" => &self.totals.pushed,
            "bus" => {
                assert_eq!(
                    self.bus_support.get(class),
                    Some(&self.rows),
                    "bus job not tracked: {class}"
                );
                &self.totals.bus
            }
            "dispatched" => {
                assert_eq!(self.event_rows, self.rows, "PHP event capture unavailable");
                assert_eq!(
                    self.event_support.get(class),
                    Some(&self.rows),
                    "event not tracked: {class}"
                );
                self.totals.dispatched.as_ref().unwrap()
            }
            _ => unreachable!(),
        };
        map.get(class).copied().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn only_counts_new_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        let mut recorder = Recorder::create(&path);
        let mut writer = File::options().append(true).open(path).unwrap();
        for n in 1..=100 {
            writeln!(
                writer,
                "{}",
                r#"{"status":200,"sent":{"Mail":1},"queued":{},"pushed":{"Pdf":2}}"#
            )
            .unwrap();
            assert_eq!(recorder.count("sent", "Mail"), n);
            assert_eq!(recorder.count("queued", "Mail"), 0);
            assert_eq!(recorder.count("pushed", "Pdf"), 2 * n);
            assert_eq!(recorder.rows, n);
            assert!(recorder.buffer.is_empty());
        }
    }
    #[test]
    #[should_panic(expected = "PHP HTTP capture unavailable")]
    fn incomplete_http_capture_is_not_zero() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        let mut reader = Recorder::create(&path);
        let mut writer = File::options().append(true).open(path).unwrap();
        for count in ["0", "2", "null"] {
            writeln!(
                writer,
                r#"{{"status":200,"sent":{{}},"queued":{{}},"pushed":{{}},"http_count":{count}}}"#
            )
            .unwrap();
            let total = reader.http_total();
            assert_eq!(total, reader.http_total());
            assert_eq!(total, count.parse::<usize>().unwrap());
        }
    }

    #[test]
    #[should_panic(expected = "bus job not tracked")]
    fn incomplete_bus_plan_cannot_satisfy_zero_count() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        let mut reader = Recorder::create(&path);
        let mut writer = File::options().append(true).open(path).unwrap();
        for jobs in [r#"{"Issue":0}"#, r#"{"Other":1}"#] {
            writeln!(
                writer,
                r#"{{"status":200,"sent":{{}},"queued":{{}},"pushed":{{}},"bus":{jobs}}}"#
            )
            .unwrap();
        }
        reader.count("bus", "Issue");
    }

    #[test]
    #[should_panic(expected = "did not record")]
    fn missing_bridge_is_not_zero() {
        let dir = tempfile::tempdir().unwrap();
        Recorder::create(&dir.path().join("log")).count("sent", "Mail");
    }

    #[test]
    #[should_panic(expected = "PHP event capture unavailable")]
    fn unavailable_events_are_not_zero() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        let mut reader = Recorder::create(&path);
        writeln!(
            File::options().append(true).open(path).unwrap(),
            "{}",
            r#"{"status":200,"sent":{},"queued":{},"pushed":{}}"#
        )
        .unwrap();
        reader.count("dispatched", "Issued");
    }
}

#[test]
#[should_panic(expected = "event not tracked")]
fn untracked_event_cannot_pass_a_zero_assertion() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log");
    let mut reader = Recorder::create(&path);
    writeln!(
        File::options().append(true).open(path).unwrap(),
        "{}",
        r#"{"status":200,"sent":{},"queued":{},"pushed":{},"dispatched":{"Tracked":0}}"#
    )
    .unwrap();
    reader.count("dispatched", "Other");
}
