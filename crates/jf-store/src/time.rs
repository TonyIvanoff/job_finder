//! Timestamps as stored in the database (spec §2.3): ISO-8601 local time with
//! seconds and no offset, e.g. `2026-12-07T14:05:09` — the old app's
//! `datetime.now().isoformat(timespec="seconds")`. Strings of this one fixed
//! format sort chronologically, so they compare directly.

use chrono::{Local, NaiveDateTime};

/// The stored timestamp format.
const FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

/// Format a local date-time as a stored timestamp (sub-seconds dropped).
pub fn to_iso(t: NaiveDateTime) -> String {
    t.format(FORMAT).to_string()
}

/// Parse a stored timestamp; `None` if it is not in the stored format.
pub fn from_iso(s: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s, FORMAT).ok()
}

/// The current local time as a stored timestamp. Engine code takes time from
/// its `Clock`; this is for the store's own bookkeeping and the real clock.
pub fn now_iso() -> String {
    to_iso(Local::now().naive_local())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use chrono::{NaiveDate, Timelike};

    /// Format, round trip, sub-second truncation and bad input.
    #[test]
    fn iso_round_trip() {
        let t = NaiveDate::from_ymd_opt(2026, 1, 2)
            .unwrap()
            .and_hms_milli_opt(3, 4, 5, 678)
            .unwrap();
        let s = to_iso(t);
        assert_eq!(s, "2026-01-02T03:04:05");
        assert_eq!(from_iso(&s), t.with_nanosecond(0));
        assert_eq!(from_iso("2026-01-02 03:04:05"), None);
        assert_eq!(from_iso(""), None);
    }

    /// `now_iso` has the stored shape, and stored strings sort in time order.
    #[test]
    fn now_shape_and_ordering() {
        let now = now_iso();
        assert_eq!(now.len(), 19);
        assert!(from_iso(&now).is_some());
        assert!("2026-09-30T23:59:59" < "2026-10-01T00:00:00");
    }
}
