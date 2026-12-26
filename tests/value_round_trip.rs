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

// The class alone does not say which query, view or service failed.
#[test]
fn an_exception_says_the_first_line_of_its_message() {
    let error = ServiceException {
        binding: None,
        code: None,
        classes: list![text("PDOException"), text("Exception")],
        message: text("\nno such table: users\nin a second line"),
        exception: Null,
    };
    let text = error.to_string();
    assert!(
        text.contains("PDOException") && text.contains("no such table: users"),
        "{text}"
    );
    assert!(!text.contains("second line"), "{text}");
}
