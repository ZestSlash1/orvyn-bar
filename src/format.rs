//! Turning numbers into the short text the bar shows.

/// Bytes per second as `640 K` or `3.2 M`.
pub fn rate(bytes: f64) -> String {
    let (mut v, mut unit) = (bytes.max(0.0) / 1024.0, 0);
    while v >= 1000.0 && unit < 2 {
        v /= 1024.0;
        unit += 1;
    }
    let digits = if v >= 100.0 || unit == 0 { 0 } else { 1 };
    format!("{v:.digits$} {}", ["K", "M", "G"][unit])
}

pub fn gb(bytes: u64, digits: usize) -> String {
    format!("{:.digits$}", bytes as f64 / (1u64 << 30) as f64)
}

pub fn uptime(minutes: u64) -> String {
    match minutes {
        m if m >= 1440 => format!("{} d {} h", m / 1440, m / 60 % 24),
        m if m >= 60 => format!("{} h {} min", m / 60, m % 60),
        m => format!("{m} min"),
    }
}

/// Seconds as `3:05` or `1:02:09`.
pub fn play_time(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

/// Days from Monday 0000-01-03 of the proleptic Gregorian calendar, so `% 7` is the weekday with Monday as 0.
fn day_number(year: i32, month: i32, day: i32) -> i64 {
    let y = (if month <= 2 { year - 1 } else { year }) as i64;
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * ((month as i64 + 9) % 12) + 2) / 5 + day as i64 - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year + 2
}

/// A month shifted by `by`, as (year, month).
pub fn shift_month(year: i32, month: i32, by: i32) -> (i32, i32) {
    let all = year * 12 + month - 1 + by;
    (all.div_euclid(12), all.rem_euclid(12) + 1)
}

/// How many blank days come before the 1st when weeks start on Monday, and how many days the month has.
pub fn month_shape(year: i32, month: i32) -> (i32, i32) {
    let first = day_number(year, month, 1);
    let (ny, nm) = shift_month(year, month, 1);
    (first.rem_euclid(7) as i32, (day_number(ny, nm, 1) - first) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates() {
        assert_eq!(rate(0.0), "0 K");
        assert_eq!(rate(68.0 * 1024.0), "68 K");
        assert_eq!(rate(12.5 * 1024.0 * 1024.0), "12.5 M");
        assert_eq!(rate(250.0 * 1024.0 * 1024.0), "250 M");
        assert_eq!(rate(-5.0), "0 K");
    }

    #[test]
    fn times() {
        assert_eq!(play_time(185.4), "3:05");
        assert_eq!(play_time(3729.0), "1:02:09");
        assert_eq!(uptime(59), "59 min");
        assert_eq!(uptime(61), "1 h 1 min");
        assert_eq!(uptime(6720), "4 d 16 h");
    }

    #[test]
    fn months() {
        // 1 January 2027 is a Friday; February 2028 is a leap month starting on a Tuesday.
        assert_eq!(month_shape(2027, 1), (4, 31));
        assert_eq!(month_shape(2028, 2), (1, 29));
        assert_eq!(month_shape(2026, 12), (1, 31));
        assert_eq!(month_shape(2000, 2), (1, 29));
        assert_eq!(shift_month(2026, 12, 1), (2027, 1));
        assert_eq!(shift_month(2026, 1, -1), (2025, 12));
    }
}
