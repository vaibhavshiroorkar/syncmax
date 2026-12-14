//! UTC calendar parts from nanosecond timestamps, for names a person reads
//! (history files, conflict copies). No time-zone data: names use UTC.

/// (year, month, day, hour, minute, second) in UTC.
pub fn utc_parts(ns: i64) -> (i64, u32, u32, u32, u32, u32) {
    let secs = ns.div_euclid(1_000_000_000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Howard Hinnant's days-to-civil algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (
        year,
        month,
        day,
        (rem / 3600) as u32,
        (rem % 3600 / 60) as u32,
        (rem % 60) as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dates() {
        assert_eq!(utc_parts(0), (1970, 1, 1, 0, 0, 0));
        // 2026-12-14 10:32:05 UTC
        assert_eq!(
            utc_parts(1_797_244_325 * 1_000_000_000),
            (2026, 12, 14, 10, 32, 5)
        );
        assert_eq!(
            utc_parts(951_782_400 * 1_000_000_000),
            (2000, 2, 29, 0, 0, 0)
        );
    }
}
