//! What Rust writes for PHP with `Value::encode` reads back as the same value with `Value::decode`.
// `not` is the name that Pest gives the method.
#![allow(dead_code, clippy::should_implement_trait)]
include!("../migration/unit/runtime.rs");

// SplitMix64: fixed seeds, so a failure repeats.
struct Rng(u64);
impl Rng {
    fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> usize {
        (self.bits() % n) as usize
    }
}

fn int(rng: &mut Rng) -> i64 {
    match rng.below(4) {
        0 => [i64::MIN, i64::MIN + 1, -1, 0, 1, i64::MAX][rng.below(6)],
        1 => rng.below(200) as i64 - 100,
        // every bit length
        _ => (rng.bits() as i64) >> rng.below(64),
    }
}

fn bytes(rng: &mut Rng) -> Vec<u8> {
    // around the limit of the `u` token
    let len = match rng.below(8) {
        0 => 0,
        1 => 510 + rng.below(5),
        _ => rng.below(24),
    };
    let printable = rng.below(2) == 0;
    (0..len)
        .map(|_| match printable {
            true => b'!' + rng.below(94) as u8,
            false => rng.bits() as u8,
        })
        .collect()
}

/// `depth` is how many arrays may still be nested.
fn value(rng: &mut Rng, depth: usize) -> Value {
    match rng.below(if depth == 0 { 6 } else { 9 }) {
        0 => Null,
        1 => Bool(rng.below(2) == 0),
        2 | 3 => Int(int(rng)),
        4 | 5 => Text(bytes(rng)),
        _ => Array(
            (0..rng.below(5))
                .map(|i| {
                    let key = match rng.below(3) {
                        0 => Text(bytes(rng)),
                        1 => value(rng, depth - 1),
                        _ => Int(i as i64),
                    };
                    (key, value(rng, depth - 1))
                })
                .collect(),
        ),
    }
}

/// decode (encode v ++ rest) = (v, rest), on the words that the callers split.
fn check(value: &Value) {
    let mut line = String::new();
    value.encode(&mut line);
    line.push_str("rest");
    let mut words = line.split(' ');
    let back = Value::decode(&mut words, 0).unwrap_or_else(|error| panic!("{error}: {value:?}"));
    assert_eq!(&back, value);
    assert_eq!(words.collect::<Vec<_>>(), ["rest"]);
}

fn nested(arrays: usize) -> Value {
    (0..arrays).fold(Int(7), |inner, _| Array(vec![(Int(0), inner)]))
}

#[test]
fn generated_values() {
    let mut rng = Rng(0x5eed);
    for _ in 0..20_000 {
        check(&value(&mut rng, 4));
    }
}

// The exact text that PHP reads.
#[test]
fn sample_line() {
    let list = Array(vec![(Int(0), Text(vec![255, 10]))]);
    let sample = Array(vec![
        (Int(0), Int(-5)),
        (text("k"), list),
        (Int(12), Bool(true)),
        (Null, text("")),
    ]);
    let mut line = String::new();
    sample.encode(&mut line);
    assert_eq!(line, "a4 i0 i-5 uk a1 i0 sff0a i12 t n s ");
    check(&sample);
}

#[test]
fn hex_of_every_byte_in_both_cases() {
    let all: Vec<u8> = (0..=255).collect();
    let mut hex = String::new();
    write_hex(&all, &mut hex);
    assert_eq!(read_hex(&hex).unwrap(), all);
    assert_eq!(read_hex(&hex.to_uppercase()).unwrap(), all);
    assert!(read_hex("0").is_err());
    assert!(read_hex("0g").is_err());
}

#[test]
fn nesting_limit() {
    check(&nested(64));
    let mut line = String::new();
    nested(65).encode(&mut line);
    assert!(Value::decode(&mut line.split(' '), 0).is_err());
}

// The tokens `b` and `p` for long, repeated texts.
#[test]
fn run_tokens() {
    let mut rng = Rng(0xb0b);
    for len in [1023, 1024, 1025, 65_535, 65_536, 65_537, 100_003] {
        check(&Text(vec![0; len]));
        for (start, period) in [(0, 2), (0, 7), (0, 1024), (512, 1), (512, 33)] {
            let head: Vec<u8> = (0..start).map(|_| rng.bits() as u8).collect();
            let block: Vec<u8> = (0..period).map(|_| rng.bits() as u8).collect();
            let bytes = head.iter().chain(block.iter().cycle()).take(len);
            check(&Text(bytes.copied().collect()));
        }
    }
}

#[test]
fn floats_and_handles() {
    let mut rng = Rng(0xf10a);
    for _ in 0..10_000 {
        let number = f64::from_bits(rng.bits());
        if !number.is_nan() {
            check(&Float(number));
        }
        check(&Object(rng.bits()));
        check(&Stream(rng.bits()));
    }
    // A callback goes to PHP only: decode has no token for it.
    let mut line = String::new();
    Callback(3).encode(&mut line);
    assert!(Value::decode(&mut line.split(' '), 0).is_err());
}

#[test]
fn lists_number_items_in_evaluation_order() {
    let mut values = [text("first"), Null].into_iter();
    let list = list![values.next().unwrap(), values.next().unwrap(), list![]];
    assert_eq!(
        list,
        Array(vec![
            (Int(0), text("first")),
            (Int(1), Null),
            (Int(2), Array(vec![])),
        ])
    );
    assert!(values.next().is_none());
}

#[test]
fn batch_diagnostics_omit_application_data() {
    let error = ServiceException {
        binding: Some(12),
        code: None,
        classes: list![text("RuntimeException")],
        message: text("private fixture detail"),
        exception: Null,
    };
    let expected = "ServiceException at PHP binding 12 (RuntimeException)";
    assert_eq!(error.to_string(), expected);
    assert_eq!(format!("{error:?}"), expected);
}

#[test]
fn suite_diagnostics_include_one_bounded_line() {
    let mut error = ServiceException {
        binding: None,
        code: None,
        classes: list![text("PDOException")],
        message: text("\n  no such table: users\rprivate second line"),
        exception: Null,
    };
    assert_eq!(
        suite_failure(&error),
        format!("{error}: no such table: users")
    );
    error.message = text(&"é".repeat(301));
    assert_eq!(
        suite_failure(&error),
        format!("{error}: {}…", "é".repeat(299))
    );
}

#[test]
fn the_standalone_driver_never_opts_into_suite_failure_details() {
    use std::{fs, path::Path, process::Command};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for file in ["runtime.rs", "batch.rs"] {
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("migration/unit")
                .join(file),
            dir.join(file),
        )
        .unwrap();
    }
    fs::write(
        dir.join("main.rs"),
        r#"
#![allow(dead_code, unused)]
include!("runtime.rs");
include!("batch.rs");
fn failing() -> Result<()> {
    Err(Box::new(ServiceException {
        binding: Some(12), code: None, classes: list![text("RuntimeException")],
        message: text("first detail\nsecond detail"), exception: Null,
    }))
}
fn main() -> Result<()> {
    if std::env::var_os("USE_SUITE").is_some() {
        run_suite_batch(&[("case_f0_0", false, failing)], &[])
    } else {
        run_batch(&[("case_f0_0", failing)], &[])
    }
}
"#,
    )
    .unwrap();
    assert!(
        Command::new("rustc")
            .current_dir(dir)
            .args(["--edition=2021", "main.rs"])
            .status()
            .unwrap()
            .success()
    );
    for (suite, details) in [(false, true), (true, false), (true, true)] {
        let mut cmd = Command::new(dir.join("main"));
        cmd.env("UNIT_REPORT_CASES", "1")
            .env("UNIT_SUITE_DETAILS", if details { "1" } else { "0" })
            .env_remove("UNIT_SUITE_QUEUE")
            .env_remove("USE_SUITE");
        if suite {
            cmd.env("USE_SUITE", "1");
        }
        let output = cmd.output().unwrap();
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success());
        assert!(
            log.contains("ServiceException at PHP binding 12 (RuntimeException)"),
            "{log}"
        );
        assert_eq!(log.contains("first detail"), suite && details, "{log}");
        assert!(!log.contains("second detail"), "{log}");
    }
}

/// A fixture over some limit, such as 100 MB of zeros, travels as what it repeats.
#[test]
fn long_repeated_texts_are_short_frames() {
    let size = 100 << 20;
    for text in [
        Text(vec![0; size]),
        Text(b"ab".iter().copied().cycle().take(size).collect()),
    ] {
        let mut line = String::new();
        text.encode(&mut line);
        assert!(line.len() < 100, "{} bytes", line.len());
        // assert_eq! would print both.
        assert!(Value::decode(&mut line.split(' '), 0).unwrap() == text);
    }
}
