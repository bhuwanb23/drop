use chrono::{DateTime, Utc};

mod planning;
mod primitives;
mod verification;

pub(super) fn fixed_time() -> DateTime<Utc> {
    DateTime::from_timestamp(0, 0).unwrap()
}
