//! What PHP's Faker makes and laravel-rust's does not.
use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::db::Builder;
use laravel::model::{Faker, FillValue, IntoCreate, Model, create, factory, model};

fn filled(fake: &mut Faker, pattern: &str, digits: &str, letters: &str) -> String {
    pattern
        .chars()
        .map(|mark| {
            if digits.contains(mark) {
                char::from(b'0' + fake.number::<u8>(0..=9))
            } else if letters.contains(mark) {
                char::from(b'a' + fake.number::<u8>(0..=25))
            } else {
                mark
            }
        })
        .collect()
}

/// `fake()->numerify()`: a digit for each `#`.
pub fn numerify(fake: &mut Faker, pattern: &str) -> String {
    filled(fake, pattern, "#", "")
}

/// `fake()->lexify()`: a letter for each `?`.
pub fn lexify(fake: &mut Faker, pattern: &str) -> String {
    filled(fake, pattern, "", "?")
}

/// `fake()->bothify()`: a digit for each `#` and a letter for each `?`.
pub fn bothify(fake: &mut Faker, pattern: &str) -> String {
    filled(fake, pattern, "#", "?")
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

/// The text of `pattern` whose marks, a digit for each `#` and a letter for each `?`, spell `number`.
pub fn shaped(pattern: &str, marks: &str, number: i64) -> String {
    let mut left = number;
    let mut text: Vec<char> = pattern
        .chars()
        .rev()
        .map(|mark| {
            if !marks.contains(mark) || !"#?".contains(mark) {
                return mark;
            }
            let base = if mark == '#' { 10 } else { 26 };
            let place = u8::try_from(left % base).unwrap_or(0);
            left /= base;
            char::from(place + if mark == '#' { b'0' } else { b'a' })
        })
        .collect();
    text.reverse();
    text.into_iter().collect()
}

/// PHP's `strip_tags()`: a `<` before a space is no tag.
pub fn without_tags(text: &str) -> String {
    let mut kept = String::new();
    let mut marks = text.chars().peekable();
    let (mut inside, mut quote) = (false, None);
    while let Some(mark) = marks.next() {
        if !inside {
            if mark == '<' && marks.peek().is_some_and(|next| !next.is_whitespace()) {
                inside = true;
            } else {
                kept.push(mark);
            }
        } else if let Some(open) = quote {
            if mark == open {
                quote = None;
            }
        } else if mark == '"' || mark == '\'' {
            quote = Some(mark);
        } else if mark == '>' {
            inside = false;
        }
    }
    kept
}

/// PHP's `round()`: a half goes away from zero.
pub fn rounded(number: f64, places: i32) -> f64 {
    let by = 10_f64.powi(places);
    // 1.005 * 100 is 100.49999999999999, and PHP rounds what it shows.
    let near = number * by;
    let near = if (near - near.round()).abs() < 1e-9 { near.round() } else { format!("{near:.9}").parse().unwrap_or(near) };
    near.round() / by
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
