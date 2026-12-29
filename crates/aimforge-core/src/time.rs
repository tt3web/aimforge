//! Clock and id helpers. No external crates: `SystemTime` → ISO-8601 UTC
//! (`YYYY-MM-DDTHH:MM:SS.sssZ`, the same shape `Date#toISOString` produces)
//! and unique session/scan ids.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Milliseconds since the Unix epoch (f64, sub-millisecond precision).
pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// Current UTC time as `YYYY-MM-DDTHH:MM:SS.sssZ`.
pub fn iso_now() -> String {
    iso_from_ms(now_ms())
}

/// Converts Unix epoch milliseconds to `YYYY-MM-DDTHH:MM:SS.sssZ`.
pub fn iso_from_ms(ms: f64) -> String {
    let total = if ms.is_finite() && ms > 0.0 { ms as i64 } else { 0 };
    let days = total.div_euclid(86_400_000);
    let rem = total.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        year,
        month,
        day,
        rem / 3_600_000,
        (rem / 60_000) % 60,
        (rem / 1_000) % 60,
        rem % 1_000
    )
}

/// Howard Hinnant's `civil_from_days`: days since 1970-01-01 → (y, m, d).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Unique, sortable id: `<prefix>_<hex millis><4 hex counter>`.
pub fn uid(prefix: &str) -> String {
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed) & 0xffff;
    format!("{prefix}_{:x}{:04x}", now_ms() as u64, seq)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_epoch_and_known_dates() {
        assert_eq!(iso_from_ms(0.0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_from_ms(1_700_000_000_000.0), "2023-11-14T22:13:20.000Z");
        assert_eq!(iso_from_ms(951_782_400_500.0), "2000-02-29T00:00:00.500Z");
    }

    #[test]
    fn uid_is_prefixed_and_unique() {
        let a = uid("ses");
        let b = uid("ses");
        assert!(a.starts_with("ses_"));
        assert_ne!(a, b);
    }
}
