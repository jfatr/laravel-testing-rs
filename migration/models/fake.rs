//! What PHP's Faker makes and laravel-rust's does not.
use std::pin::Pin;

use laravel::db::Builder;
use laravel::model::{Faker, FillValue, Model};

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

/// The text without those characters.
pub fn without(text: &str, gone: &str) -> String {
    text.chars().filter(|mark| !gone.contains(*mark)).collect()
}

/// A value that a create reads from a row when it runs, and refuses to run without.
pub struct Found<T>(Pin<Box<dyn Future<Output = laravel::Result<T>> + Send>>);

pub fn found<M: Model, T: Send + 'static>(query: Builder<M>, value: fn(&M) -> T, missing: &'static str) -> Found<T> {
    Found(Box::pin(async move {
        let row = query.first().await?;
        row.as_ref().map(value).ok_or_else(|| laravel::Error::msg(missing))
    }))
}

impl<T: Send + 'static> FillValue<T> for Found<T> {
    fn fill(self) -> impl Future<Output = laravel::Result<T>> + Send + 'static {
        self.0
    }
}

impl<T: Send + 'static> FillValue<Option<T>> for Found<T> {
    fn fill(self) -> impl Future<Output = laravel::Result<Option<T>>> + Send + 'static {
        async { self.0.await.map(Some) }
    }
}
