//! What PHP's Faker makes and laravel-rust's does not.
use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::db::Builder;
use laravel::model::{Faker, FillValue, IntoCreate, Model, create, factory, model};

fn filled(fake: &mut Faker, pattern: &str, digits: &str, letters: &str) -> String {
    pattern
        .chars()
        .map(|mark| {
            // Either of them.
            let mark = if mark == '*' && !digits.is_empty() && !letters.is_empty() {
                if fake.boolean(50) { '#' } else { '?' }
            } else {
                mark
            };
            if digits.contains(mark) {
                char::from(b'0' + fake.number::<u8>(u8::from(mark == '%')..=9))
            } else if letters.contains(mark) {
                char::from(b'a' + fake.number::<u8>(0..=25))
            } else {
                mark
            }
        })
        .collect()
}

/// `fake()->numerify()`: a digit for each `#`, and one that is no zero for each `%`.
pub fn numerify(fake: &mut Faker, pattern: &str) -> String {
    filled(fake, pattern, "#%", "")
}

/// `fake()->lexify()`: a letter for each `?`.
pub fn lexify(fake: &mut Faker, pattern: &str) -> String {
    filled(fake, pattern, "", "?")
}

/// `fake()->bothify()`: a digit for each `#` or `%`, a letter for each `?` and either for each `*`.
pub fn bothify(fake: &mut Faker, pattern: &str) -> String {
    filled(fake, pattern, "#%", "?")
}

/// As many random hexadecimal digits.
pub fn hex(fake: &mut Faker, length: usize) -> String {
    (0..length).map(|_| char::from(b"0123456789abcdef"[usize::from(fake.number::<u8>(0..=15))])).collect()
}

/// As many characters of `marks`.
pub fn among(fake: &mut Faker, marks: &str, length: usize) -> String {
    let marks: Vec<char> = marks.chars().collect();
    (0..length).map(|_| *fake.pick(&marks)).collect()
}

/// `fake()->sentence($words)`.
pub fn sentence(fake: &mut Faker, words: usize) -> String {
    let text = fake.words(words.max(1));
    let mut marks = text.chars();
    marks.next().map(|first| first.to_uppercase().chain(marks).collect::<String>()).unwrap_or_default() + "."
}

/// `fake()->text($length)`: words of at most `length` characters, and different each time when `unique`.
pub fn lorem(fake: &mut Faker, length: usize, unique: bool) -> String {
    let mut text = if unique { fake.unique().alphanumeric(length.clamp(1, 8)) } else { fake.word() };
    loop {
        let word = fake.word();
        if text.chars().count() + word.chars().count() + 2 > length {
            break;
        }
        text = format!("{text} {word}");
    }
    text.chars().take(length).collect()
}

/// A number in as many digits of `base`; those of 26 are letters.
pub fn digits(number: i64, length: usize, base: i64) -> String {
    let marks: &[u8] = if base == 26 { b"abcdefghijklmnopqrstuvwxyz" } else { b"0123456789abcdef" };
    let mut left = number;
    let mut text: Vec<char> = (0..length)
        .map(|_| {
            let mark = usize::try_from(left % base).unwrap_or(0);
            left /= base;
            char::from(marks[mark])
        })
        .collect();
    text.reverse();
    text.into_iter().collect()
}

/// The text of `pattern` whose `marks` spell `number`: a digit for `#`, one that is no zero for `%`, a letter for `?` and
/// either for `*`.
pub fn shaped(pattern: &str, marks: &str, number: i64) -> String {
    let mut left = number;
    let mut text: Vec<char> = pattern
        .chars()
        .rev()
        .map(|mark| {
            let known: &[u8] = match mark {
                _ if !marks.contains(mark) => return mark,
                '#' => b"0123456789",
                '%' => b"123456789",
                '?' => b"abcdefghijklmnopqrstuvwxyz",
                _ => b"0123456789abcdefghijklmnopqrstuvwxyz",
            };
            let base = i64::try_from(known.len()).unwrap_or(1);
            let place = usize::try_from(left % base).unwrap_or(0);
            left /= base;
            char::from(known[place])
        })
        .collect();
    text.reverse();
    text.into_iter().collect()
}

/// What PHP takes for a space.
const SPACES: [char; 6] = [' ', '\t', '\n', '\r', '\x0b', '\x0c'];

/// PHP's `strip_tags()`: a `<` before a space is no tag, and each `<` in a tag asks for a `>` of its own.
pub fn without_tags(text: &str) -> String {
    let mut kept = String::new();
    let mut rest = text;
    let (mut inside, mut depth, mut quote) = (false, 0_usize, None);
    while let Some(mark) = rest.chars().next() {
        rest = &rest[mark.len_utf8()..];
        if mark == '<' && rest.starts_with(['!', '?']) {
            if !inside && rest.starts_with("!--") {
                rest = rest.split_once("-->").map_or("", |(_, after)| after);
                continue;
            }
            let doctype = rest.get(..8).is_some_and(|name| name.eq_ignore_ascii_case("!doctype"));
            assert!(!inside && doctype, "strip_tags() of this text needs PHP");
        }
        let opens = mark == '<' && !rest.starts_with(SPACES);
        match mark {
            '\0' => {}
            _ if !inside && opens => inside = true,
            _ if !inside => kept.push(mark),
            '>' if depth > 0 => depth -= 1,
            _ if quote == Some(mark) => quote = None,
            _ if quote.is_some() => {}
            _ if opens => depth += 1,
            '>' => inside = false,
            '"' | '\'' => quote = Some(mark),
            _ => {}
        }
    }
    kept
}

/// PHP's `substr()`: its places are bytes, and may be out of the text.
pub fn cut(text: &str, from: i64, length: Option<i64>) -> String {
    let size = i64::try_from(text.len()).unwrap_or(i64::MAX);
    let start = if from < 0 { (size + from).max(0) } else { from.min(size) };
    let end = match length {
        None => size,
        Some(length) if length < 0 => (size + length).max(start),
        Some(length) => start.saturating_add(length).min(size),
    };
    let at = |place: i64| usize::try_from(place).unwrap_or_default();
    String::from_utf8(text.as_bytes()[at(start)..at(end)].to_vec()).expect("substr() that cuts a character in two needs PHP")
}

/// PHP's `(int)` of a text: the number that it begins with.
pub fn whole(text: &str) -> i64 {
    let text = text.trim_start_matches(SPACES);
    let digits = |from: usize| from + text.bytes().skip(from).take_while(u8::is_ascii_digit).count();
    let mut end = digits(usize::from(text.starts_with(['+', '-'])));
    if text[end..].starts_with('.') {
        end = digits(end + 1);
    }
    if text[end..].starts_with(['e', 'E']) {
        let power = end + 1 + usize::from(text[end + 1..].starts_with(['+', '-']));
        if digits(power) > power {
            end = digits(power);
        }
    }
    let number = &text[..end];
    number.parse().unwrap_or_else(|_| number.parse::<f64>().ok().filter(|number| number.is_finite()).map_or(0, |number| number as i64))
}

/// `round()` of PHP 8.4: a half goes away from zero. 1.005 * 100 is 100.49999999999999, so it asks whether the
/// number itself reaches the one in the middle.
pub fn rounded(number: f64, places: i32) -> f64 {
    let by = 10_f64.powi(places.abs());
    let up = |value: f64| if places < 0 { value / by } else { value * by };
    let down = |value: f64| if places < 0 { value * by } else { value / by };
    let near = up(number);
    if !near.is_finite() || near.abs() >= 1e16 {
        return number;
    }
    let whole = near.trunc().abs();
    let whole = if number.abs() >= down(whole + 0.5) { whole + 1.0 } else { whole };
    down(whole).copysign(number)
}

/// PHP's `number_format()`.
pub fn grouped(number: f64, places: i32, point: &str, between: &str) -> String {
    let number = rounded(number, places);
    let text = format!("{:.*}", usize::try_from(places).unwrap_or(0), number.abs());
    let (whole, rest) = text.split_once('.').unwrap_or((&text, ""));
    let mut shown = String::new();
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at) % 3 == 0 {
            shown.push_str(between);
        }
        shown.push(digit);
    }
    let sign = if number < 0.0 { "-" } else { "" };
    if rest.is_empty() { format!("{sign}{shown}") } else { format!("{sign}{shown}{point}{rest}") }
}

/// A number as PHP writes it in a query: with 14 digits.
pub fn shown(number: f64) -> f64 {
    format!("{number:.13e}").parse().unwrap_or(number)
}

/// A decimal in PHP's arithmetic.
pub fn real(decimal: &laravel::numeric::Decimal) -> f64 {
    decimal.to_string().parse().unwrap_or(0.0)
}

/// The text that PHP keeps for a case of an enum.
pub fn text(case: &impl serde::Serialize) -> String {
    match serde_json::json!(case) {
        serde_json::Value::String(text) => text,
        other => other.to_string(),
    }
}

/// PHP's `md5($text)`.
pub fn md5(text: &str) -> String {
    const TURNS: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let mut message = text.as_bytes().to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend((text.len() as u64 * 8).to_le_bytes());
    let mut state = [0x6745_2301_u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    for block in message.chunks_exact(64) {
        let word = |at: usize| u32::from_le_bytes([block[at * 4], block[at * 4 + 1], block[at * 4 + 2], block[at * 4 + 3]]);
        let [mut a, mut b, mut c, mut d] = state;
        for step in 0..64_usize {
            let (mixed, at) = match step / 16 {
                0 => ((b & c) | (!b & d), step),
                1 => ((d & b) | (!d & c), (5 * step + 1) % 16),
                2 => (b ^ c ^ d, (3 * step + 5) % 16),
                _ => (c ^ (b | !d), 7 * step % 16),
            };
            let constant = (((step + 1) as f64).sin().abs() * 4_294_967_296.0) as u32;
            let turned = a.wrapping_add(mixed).wrapping_add(constant).wrapping_add(word(at)).rotate_left(TURNS[step / 16][step % 4]);
            (a, b, c, d) = (d, b.wrapping_add(turned), b, c);
        }
        for (kept, new) in state.iter_mut().zip([a, b, c, d]) {
            *kept = kept.wrapping_add(new);
        }
    }
    state.iter().flat_map(|part| part.to_le_bytes()).map(|byte| format!("{byte:02x}")).collect()
}

/// PHP's `hash('sha256', $text)`.
pub fn sha256(text: &str) -> String {
    // The first 32 bits of the fractional part of a root of each prime, as its definition says.
    let primes: Vec<u32> = (2_u32..312).filter(|n| (2..*n).all(|divisor| n % divisor != 0)).collect();
    let fraction = |prime: u32, cube: bool| -> u32 {
        // Whole numbers: the root of prime * 2^64 (or 2^96) without its whole part.
        let (mut low, mut high) = (0_u128, 1_u128 << 36);
        while high - low > 1 {
            let middle = (low + high) / 2;
            let fits = if cube {
                // middle^3 <= prime << 96, compared by its parts to stay within 128 bits.
                middle * middle <= ((u128::from(prime) << 96) / middle.max(1))
            } else {
                middle * middle <= u128::from(prime) << 64
            };
            if fits { low = middle } else { high = middle }
        }
        (low & 0xffff_ffff) as u32
    };
    let rounds: Vec<u32> = primes.iter().take(64).map(|prime| fraction(*prime, true)).collect();
    let mut state: Vec<u32> = primes.iter().take(8).map(|prime| fraction(*prime, false)).collect();
    let mut message = text.as_bytes().to_vec();
    let bits = (message.len() as u64) * 8;
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend(bits.to_be_bytes());
    for block in message.chunks_exact(64) {
        let mut words: Vec<u32> = block.chunks_exact(4).map(|four| u32::from_be_bytes([four[0], four[1], four[2], four[3]])).collect();
        for at in 16..64 {
            let (early, late) = (words[at - 15], words[at - 2]);
            let first = early.rotate_right(7) ^ early.rotate_right(18) ^ (early >> 3);
            let second = late.rotate_right(17) ^ late.rotate_right(19) ^ (late >> 10);
            words.push(words[at - 16].wrapping_add(first).wrapping_add(words[at - 7]).wrapping_add(second));
        }
        let mut turn = state.clone();
        for at in 0..64 {
            let (a, e) = (turn[0], turn[4]);
            let first = (e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25))
                .wrapping_add((e & turn[5]) ^ (!e & turn[6]))
                .wrapping_add(turn[7])
                .wrapping_add(rounds[at])
                .wrapping_add(words[at]);
            let second = (a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22))
                .wrapping_add((a & turn[1]) ^ (a & turn[2]) ^ (turn[1] & turn[2]));
            turn = vec![first.wrapping_add(second), a, turn[1], turn[2], turn[3].wrapping_add(first), e, turn[5], turn[6]];
        }
        for (kept, new) in state.iter_mut().zip(turn) {
            *kept = kept.wrapping_add(new);
        }
    }
    state.iter().map(|word| format!("{word:08x}")).collect()
}

/// The text without those characters.
pub fn without(text: &str, gone: &str) -> String {
    text.chars().filter(|mark| !gone.contains(*mark)).collect()
}

/// A value that a create waits for: a row that it asks for, or that it creates.
pub struct Later<T>(Pin<Box<dyn Future<Output = laravel::Result<T>> + Send>>);

pub fn later<T>(value: impl Future<Output = laravel::Result<T>> + Send + 'static) -> Later<T> {
    Later(Box::pin(value))
}

/// A column of the first row of a query, which has to be there.
pub fn found<M: Model, T: Send + 'static>(query: Builder<M>, value: fn(&M) -> T, missing: &'static str) -> Later<T> {
    later(async move {
        let row = query.first().await?;
        row.as_ref().map(value).ok_or_else(|| laravel::Error::msg(missing))
    })
}

impl<T: Send + 'static> FillValue<T> for Later<T> {
    fn fill(self) -> impl Future<Output = laravel::Result<T>> + Send + 'static {
        self.0
    }
}

impl<T: Send + 'static> FillValue<Option<T>> for Later<T> {
    fn fill(self) -> impl Future<Output = laravel::Result<Option<T>>> + Send + 'static {
        async { self.0.await.map(Some) }
    }
}

/// What a column of a definition ends up with, for the columns that are computed from it.
pub struct Kept<T>(Arc<Mutex<Slot<T>>>);

struct Slot<T> {
    value: Option<T>,
    waiting: Option<Pin<Box<dyn Future<Output = laravel::Result<T>> + Send>>>,
    /// Whether the row took another value for the column: a test, or a state that keeps none here.
    gone: bool,
    /// What a later state gives to the column.
    newer: Option<Kept<T>>,
}

impl<T> Clone for Kept<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Kept<T> {
    fn slot(&self) -> std::sync::MutexGuard<'_, Slot<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn newest(&self) -> Self {
        let mut one = self.clone();
        loop {
            let next = one.slot().newer.clone();
            match next {
                Some(newer) => one = newer,
                None => return one,
            }
        }
    }
}

impl<T: Clone> Kept<T> {
    /// The value that the row ends up with, unless a test gave the column another one: this one cannot know it.
    pub async fn get(&self, missing: &'static str) -> laravel::Result<T> {
        let newest = self.newest();
        if newest.slot().gone {
            return Err(laravel::Error::msg(missing));
        }
        newest.so_far().await
    }

    /// The value that this definition or state gave, whatever comes after it.
    pub async fn so_far(&self) -> laravel::Result<T> {
        let waiting = self.slot().waiting.take();
        if let Some(waiting) = waiting {
            let value = waiting.await?;
            self.slot().value = Some(value);
        }
        let value = self.slot().value.clone();
        value.ok_or_else(|| laravel::Error::msg("a column of a factory that is computed from itself"))
    }
}

/// Tells the columns that are computed from this one that the row does not take its value.
struct Given<T>(Kept<T>, bool);

impl<T> Given<T> {
    fn done(&mut self) {
        self.1 = true;
    }
}

impl<T> Drop for Given<T> {
    fn drop(&mut self) {
        if !self.1 {
            self.0.slot().gone = true;
        }
    }
}

/// A column's value, and what the columns computed from it read.
pub fn shared<T: Clone + Send + 'static>(value: impl FillValue<T>) -> (Later<T>, Kept<T>) {
    let kept = Kept(Arc::new(Mutex::new(Slot { value: None, waiting: Some(Box::pin(value.fill())), gone: false, newer: None })));
    let mut given = Given(kept.clone(), false);
    let value = later(async move {
        let value = given.0.so_far().await?;
        given.done();
        Ok(value)
    });
    (value, kept)
}

/// A row that a definition makes once, for all the columns that read it.
pub fn row<T: Clone + Send + 'static>(value: impl Future<Output = laravel::Result<T>> + Send + 'static) -> Kept<T> {
    Kept(Arc::new(Mutex::new(Slot { value: None, waiting: Some(Box::pin(value)), gone: false, newer: None })))
}

thread_local! {
    /// What the last definition or state gave to the columns that a later state reads. A factory builds
    /// a row at once: its definition and then its states, on one thread.
    static LEFT: RefCell<HashMap<&'static str, Box<dyn Any>>> = RefCell::new(HashMap::new());
}

/// Keeps a column of a new row for the states of its factory.
pub fn begin<T: 'static>(column: &'static str, kept: &Kept<T>) {
    LEFT.with_borrow_mut(|left| left.insert(column, Box::new(kept.clone())));
}

/// Keeps what a state gives to that column for the ones after it, and for what is computed from it.
pub fn leave<T: 'static>(column: &'static str, kept: &Kept<T>) {
    let before = LEFT.with_borrow(|left| left.get(column).and_then(|kept| kept.downcast_ref::<Kept<T>>()).cloned());
    if let Some(before) = before {
        before.slot().newer = Some(kept.clone());
    }
    begin(column, kept);
}

/// What the row has for that column so far.
pub fn left<T: 'static>(column: &'static str) -> Kept<T> {
    LEFT.with_borrow(|left| left.get(column).and_then(|kept| kept.downcast_ref::<Kept<T>>()).cloned())
        .expect("a definition gives the columns that its states read")
}

thread_local! {
    /// The computed columns that a state gave to the row that is being made.
    static GAVE: RefCell<HashSet<&'static str>> = RefCell::new(HashSet::new());
}

/// A definition computes that column: a new row.
pub fn anew(column: &'static str) {
    GAVE.with_borrow_mut(|gave| gave.remove(column));
}

/// A state gives that column, which nothing computes again.
pub fn give(column: &'static str) {
    GAVE.with_borrow_mut(|gave| gave.insert(column));
}

/// Whether a state gave that column.
pub fn gave(column: &'static str) -> bool {
    GAVE.with_borrow(|gave| gave.contains(column))
}

/// The rows that a callback of a factory changed. PHP's callbacks share the object of a row, and here each has a copy.
static CHANGED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// A callback changes that row.
pub fn change(model: &str, key: &impl std::fmt::Debug) {
    CHANGED.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default().insert(format!("{model} {key:?}"));
}

/// Whether a callback changed that row.
pub fn changed(model: &str, key: &impl std::fmt::Debug) -> bool {
    CHANGED.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|rows| rows.contains(&format!("{model} {key:?}")))
}

/// A model without a table, whose factory lends the application's Faker.
#[model]
pub struct Nobody {
    pub id: i64,
}

#[factory(Nobody)]
pub struct NobodyFactory;

impl NobodyFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Nobody> {
        create!(Nobody {})
    }
}

/// A value of Faker outside the definition of a factory.
pub fn faker<T: Send + 'static>(value: impl Fn(&mut Faker) -> T + Send + Sync + 'static) -> T {
    let kept = Arc::new(Mutex::new(None));
    let inside = Arc::clone(&kept);
    // The factory builds this create, which nobody awaits: no row is written.
    drop(
        Nobody::factory()
            .state(move |row, fake| {
                *inside.lock().unwrap_or_else(PoisonError::into_inner) = Some(value(fake));
                row
            })
            .create(),
    );
    kept.lock().unwrap_or_else(PoisonError::into_inner).take().expect("the factory builds its create at once")
}
