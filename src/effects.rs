//! One append-only JSONL stream per PHP process. PHP writes under LOCK_EX.
use serde::Deserialize;
use std::{collections::HashMap, fs::File, io::Read, path::Path};

#[derive(Default, Deserialize)]
struct Row {
    status: u16,
    sent: HashMap<String, usize>,
    queued: HashMap<String, usize>,
    #[serde(default)]
    dispatched: Option<HashMap<String, usize>>,
    pushed: HashMap<String, usize>,
}

pub struct Recorder {
    file: File,
    totals: Row,
    buffer: Vec<u8>,
    rows: usize,
    event_rows: usize,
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
            event_rows: 0,
        }
    }

    pub fn count(&mut self, kind: &str, class: &str) -> usize {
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
                if let Some(events) = row.dispatched {
                    self.event_rows += 1;
                    let counts = self.totals.dispatched.get_or_insert_with(HashMap::new);
                    for (name, n) in events {
                        *counts.entry(name).or_default() += n;
                    }
                }
                self.rows += 1;
            }
        }
        assert!(self.rows > 0, "PHP bridge did not record any request");
        let map = match kind {
            "sent" => &self.totals.sent,
            "queued" => &self.totals.queued,
            "pushed" => &self.totals.pushed,
            "dispatched" => {
                assert_eq!(self.event_rows, self.rows, "PHP event capture unavailable");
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
