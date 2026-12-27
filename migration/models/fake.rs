//! What PHP's Faker makes and laravel-rust's does not.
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
pub struct Kept<T>(Arc<Mutex<Option<T>>>);

impl<T> Clone for Kept<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T: Clone> Kept<T> {
    /// The value, unless a test or a state gave the column another one: this one cannot know it.
    pub fn get(&self, missing: &'static str) -> laravel::Result<T> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone().ok_or_else(|| laravel::Error::msg(missing))
    }
}

/// A column's value, and what the columns computed from it read.
pub fn shared<T: Clone + Send + 'static>(value: impl FillValue<T>) -> (Later<T>, Kept<T>) {
    let kept = Kept(Arc::new(Mutex::new(None)));
    let (inside, value) = (kept.clone(), value.fill());
    let given = later(async move {
        let value = value.await?;
        *inside.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(value.clone());
        Ok(value)
    });
    (given, kept)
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
