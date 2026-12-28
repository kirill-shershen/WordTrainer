//! Study day: from 04:00 to 04:00 local time.

use chrono::{Days, Duration, Local, NaiveDate, NaiveTime, TimeZone};

pub fn now() -> i64 {
    Local::now().timestamp_millis()
}

pub fn day_of(ms: i64) -> NaiveDate {
    let local = Local.timestamp_millis_opt(ms).unwrap().naive_local();
    (local - Duration::hours(4)).date()
}

/// Start of the study day, Unix, ms.
pub fn day_start(day: NaiveDate) -> i64 {
    let four = NaiveTime::from_hms_opt(4, 0, 0).unwrap();
    // If 04:00 is skipped because of a clock change, 05:00 is used.
    Local
        .from_local_datetime(&day.and_time(four))
        .earliest()
        .or_else(|| Local.from_local_datetime(&(day.and_time(four) + Duration::hours(1))).earliest())
        .unwrap()
        .timestamp_millis()
}

pub fn day_end(day: NaiveDate) -> i64 {
    day_start(day + Days::new(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn study_day_changes_at_four() {
        let day = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        let start = day_start(day);
        assert_eq!(day_of(start), day);
        assert_eq!(day_of(start - 1), day.pred_opt().unwrap());
        assert_eq!(day_of(day_end(day) - 1), day);
        assert_eq!(day_of(day_end(day)), day.succ_opt().unwrap());
    }
}
