//! The application's clock. Eloquent stores dates as the clocks of `app.timezone` show them, without
//! saying so in the column, and laravel-rust reads such a column as if it were in UTC. A `Timestamp`
//! of a model therefore holds the stored text: `now_as_stored` writes one, and `moment_of` reads one.
use laravel::model::Faker;
use laravel::time::civil::{Date, Time};
use laravel::time::tz::{AmbiguousOffset, TimeZone};
use laravel::time::{Dates, Timestamp, ToSpan, ZonedDateTime};

const APP_TIMEZONE: &str = "APP_TIMEZONE_NAME";

/// The date with which a factory marks its rows, for their hook to complete them. No row keeps it.
pub const MARK: Timestamp = Timestamp::MIN;

fn zone() -> TimeZone {
    TimeZone::get(APP_TIMEZONE).unwrap_or(TimeZone::UTC)
}

/// `now()`: the current time in the application's timezone.
pub fn now() -> ZonedDateTime {
    laravel::now().timestamp().to_zoned_datetime(zone())
}

/// A date as Eloquent stores it.
pub fn stored(at: &ZonedDateTime) -> Timestamp {
    whole(finely(at))
}

/// The same with its fraction of a second, for a model whose `$dateFormat` has one.
pub fn finely(at: &ZonedDateTime) -> Timestamp {
    TimeZone::UTC.to_timestamp(at.datetime()).unwrap_or(at.timestamp())
}

/// Eloquent leaves the fraction out. The column would round it, to a second that has not come.
fn whole(at: Timestamp) -> Timestamp {
    let second = i64::try_from(at.as_nanosecond().div_euclid(1_000_000_000)).ok();
    second.and_then(|second| Timestamp::from_second(second).ok()).unwrap_or(at)
}

/// The current time as Eloquent stores it.
pub fn now_as_stored() -> Timestamp {
    stored(&now())
}

/// The moment that a stored date names. Of an hour that the clocks repeat PHP takes the second one only where
/// its offset is also the one at that time in UTC.
pub fn moment_of(stored: Timestamp) -> Option<Timestamp> {
    let time = zone().to_ambiguous_timestamp(TimeZone::UTC.to_datetime(stored));
    match time.offset() {
        AmbiguousOffset::Fold { after, .. } if zone().to_offset(stored) == after => time.later().ok(),
        _ => time.compatible().ok(),
    }
}

/// A date for a column that has a timezone.
pub fn instant(at: &ZonedDateTime) -> Timestamp {
    whole(at.timestamp())
}

/// The current time for such a column.
pub fn now_as_instant() -> Timestamp {
    whole(laravel::now().timestamp())
}

/// A day as Eloquent stores it in a column with a time.
pub fn midnight(day: Date) -> Timestamp {
    TimeZone::UTC.to_timestamp(day.to_datetime(Time::midnight())).expect("a date within range")
}

/// A date with a time as Eloquent shows it under a cast to `date`.
pub fn day(at: Timestamp) -> Timestamp {
    midnight(TimeZone::UTC.to_datetime(at).date())
}

pub fn start_of_day(at: ZonedDateTime) -> ZonedDateTime {
    at.start_of_day().expect("a date within range")
}

/// Carbon's `startOfWeek()`: a week starts on Monday.
pub fn start_of_week(at: ZonedDateTime) -> ZonedDateTime {
    let passed = i64::from(at.weekday().to_monday_zero_offset());
    start_of_day(at.minus(passed.days()))
}

/// Carbon's `addMonths()`: a month after January 31 is March 3.
pub fn overflowing(at: ZonedDateTime, months: i64) -> ZonedDateTime {
    let day = i64::from(at.day());
    let first = at.first_of_month().expect("a date within range");
    first.plus(months.months()).plus((day - 1).days())
}

/// `fake()->dateTimeBetween()`.
pub fn between(fake: &mut Faker, from: ZonedDateTime, to: ZonedDateTime) -> ZonedDateTime {
    fake.between(from.timestamp(), to.timestamp()).to_zoned_datetime(zone())
}

/// A date that PHP writes as text, which the column stores as it is.
pub fn read(text: &str) -> Timestamp {
    let text = text.trim().replacen(' ', "T", 1);
    // A clock with its offset keeps the clock, as Eloquent does.
    let day = text.find('T').unwrap_or(text.len());
    let text = match text[day..].find(['+', '-', 'Z']) {
        Some(offset) => &text[..day + offset],
        None => &text,
    };
    let full = if text.contains('T') { format!("{text}Z") } else { format!("{text}T00:00:00Z") };
    full.parse().expect("a date")
}

/// `Carbon::parse()` of a date without its timezone.
pub fn parse(text: &str) -> ZonedDateTime {
    moment_of(read(text)).expect("a date within range").to_zoned_datetime(zone())
}
