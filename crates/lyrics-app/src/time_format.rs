use chrono::{DateTime, Datelike, Duration, Local, SecondsFormat, TimeZone, Timelike, Utc};
use lyrics_core::module::{ClockWallTime, parse_target_clock_time};

/// Returns the current UTC timestamp rounded to whole seconds in ISO 8601 Zulu format
/// (`YYYY-MM-DDTHH:MM:SSZ`, without fractional seconds) for clean file storage.
pub(crate) fn utc_now_rfc3339_secs() -> String {
    utc_rfc3339_secs(Utc::now())
}

/// Formats a UTC timestamp rounded to whole seconds in ISO 8601 Zulu format
/// (`YYYY-MM-DDTHH:MM:SSZ`, without fractional seconds).
pub(crate) fn utc_rfc3339_secs(dt: DateTime<Utc>) -> String {
    round_to_whole_seconds(dt).to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Returns the current local date & wall-clock time of the presentation machine.
pub(crate) fn local_clock_wall_time() -> ClockWallTime {
    let now = Local::now();
    ClockWallTime {
        year: now.year(),
        month: now.month(),
        day: now.day(),
        hour: now.hour(),
        minute: now.minute(),
        second: now.second(),
    }
}

/// Resolves a local target wall-clock string (`HH:MM` or `HH:MM:SS`) against today's local date
/// on the presentation machine, returning `(target_utc, remaining_seconds)` (where `remaining_seconds <= 0`
/// means the target time has already passed).
pub(crate) fn resolve_target_time_today(target_time: &str) -> Option<(DateTime<Utc>, i64)> {
    let (h, m, s) = parse_target_clock_time(target_time)?;
    let local_now = Local::now();
    let naive_target = local_now.date_naive().and_hms_opt(h, m, s)?;
    let local_target = Local
        .from_local_datetime(&naive_target)
        .earliest()
        .or_else(|| Local.from_local_datetime(&naive_target).latest())?;
    let target_utc = local_target.with_timezone(&Utc);
    let remaining_secs = (target_utc - Utc::now()).num_seconds();
    Some((target_utc, remaining_secs))
}

/// Returns whole remaining seconds until an RFC3339 `target_iso` timestamp (clamped at `0` once expired).
pub(crate) fn remaining_seconds_until_iso(target_iso: &str, now: DateTime<Utc>) -> i64 {
    let Ok(target) = DateTime::parse_from_rfc3339(target_iso) else {
        return 0;
    };
    (target.with_timezone(&Utc) - now).num_seconds().max(0)
}

/// Formats an ISO 8601 / RFC 3339 timestamp for display using the operating system's
/// local timezone and locale conventions, without milliseconds.
pub(crate) fn format_local_timestamp(timestamp: &str) -> String {
    let locale = detect_os_time_locale();
    format_local_timestamp_for_locale(timestamp, locale.as_deref())
}

/// Formats an ISO 8601 / RFC 3339 timestamp as a compact local date according to the
/// operating system's locale conventions.
pub(crate) fn format_local_date(timestamp: &str) -> String {
    let locale = detect_os_time_locale();
    format_local_date_for_locale(timestamp, locale.as_deref())
}

fn round_to_whole_seconds<Tz: TimeZone>(dt: DateTime<Tz>) -> DateTime<Tz> {
    let nanos = dt.timestamp_subsec_nanos();
    let truncated = dt - Duration::nanoseconds(i64::from(nanos));
    if nanos >= 500_000_000 {
        truncated + Duration::seconds(1)
    } else {
        truncated
    }
}

fn detect_os_time_locale() -> Option<String> {
    #[cfg(unix)]
    {
        for var in ["LC_TIME", "LC_ALL", "LANG"] {
            if let Ok(value) = std::env::var(var) {
                let cleaned = normalize_locale_tag(&value);
                if !cleaned.is_empty() && !cleaned.eq_ignore_ascii_case("c") && !cleaned.eq_ignore_ascii_case("posix") {
                    return Some(cleaned);
                }
            }
        }
    }
    sys_locale::get_locale().map(|loc| normalize_locale_tag(&loc))
}

fn normalize_locale_tag(raw: &str) -> String {
    let base = raw
        .trim()
        .split(['.', '@'])
        .next()
        .unwrap_or("")
        .replace('_', "-");
    base
}

fn format_local_timestamp_for_locale(timestamp: &str, locale: Option<&str>) -> String {
    let trimmed = timestamp.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) else {
        return trimmed.to_owned();
    };
    let local = round_to_whole_seconds(parsed.with_timezone(&Local));
    format_datetime_for_locale(&local, locale)
}

fn format_local_date_for_locale(timestamp: &str, locale: Option<&str>) -> String {
    let trimmed = timestamp.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) else {
        return trimmed.chars().take(10).collect();
    };
    let local = round_to_whole_seconds(parsed.with_timezone(&Local));
    local.format(date_pattern_for_locale(locale)).to_string()
}

fn format_datetime_for_locale<Tz: TimeZone>(dt: &DateTime<Tz>, locale: Option<&str>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    dt.format(datetime_pattern_for_locale(locale)).to_string()
}

fn datetime_pattern_for_locale(locale: Option<&str>) -> &'static str {
    let lower = locale.unwrap_or("").to_ascii_lowercase();
    let mut parts = lower.split('-');
    let lang = parts.next().unwrap_or("");
    let region = parts.next().unwrap_or("");

    if matches!((lang, region), ("en", "us" | "ph")) {
        "%m/%d/%Y %I:%M:%S %p"
    } else if matches!((lang, region), ("en", "ca"))
        || matches!(lang, "sv" | "ja" | "zh" | "ko" | "lt" | "hu")
    {
        "%Y-%m-%d %H:%M:%S"
    } else if matches!(
        lang,
        "de" | "ru" | "pl" | "cs" | "sk" | "no" | "nb" | "nn" | "fi" | "et" | "lv" | "hr"
            | "sl" | "sr" | "tr" | "uk" | "bg"
    ) || matches!(region, "de" | "at" | "ch")
    {
        "%d.%m.%Y %H:%M:%S"
    } else if matches!(
        lang,
        "en" | "fr" | "it" | "es" | "pt" | "nl" | "da" | "el" | "ro" | "ca" | "eu" | "gl"
    ) {
        "%d/%m/%Y %H:%M:%S"
    } else {
        "%Y-%m-%d %H:%M:%S"
    }
}

fn date_pattern_for_locale(locale: Option<&str>) -> &'static str {
    let lower = locale.unwrap_or("").to_ascii_lowercase();
    let mut parts = lower.split('-');
    let lang = parts.next().unwrap_or("");
    let region = parts.next().unwrap_or("");

    if matches!((lang, region), ("en", "us" | "ph")) {
        "%m/%d/%Y"
    } else if matches!((lang, region), ("en", "ca"))
        || matches!(lang, "sv" | "ja" | "zh" | "ko" | "lt" | "hu")
    {
        "%Y-%m-%d"
    } else if matches!(
        lang,
        "de" | "ru" | "pl" | "cs" | "sk" | "no" | "nb" | "nn" | "fi" | "et" | "lv" | "hr"
            | "sl" | "sr" | "tr" | "uk" | "bg"
    ) || matches!(region, "de" | "at" | "ch")
    {
        "%d.%m.%Y"
    } else if matches!(
        lang,
        "en" | "fr" | "it" | "es" | "pt" | "nl" | "da" | "el" | "ro" | "ca" | "eu" | "gl"
    ) {
        "%d/%m/%Y"
    } else {
        "%Y-%m-%d"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_rfc3339_secs_rounds_subseconds_and_omits_milliseconds() {
        let low = DateTime::parse_from_rfc3339("2026-12-27T15:14:22.499Z")
            .unwrap()
            .with_timezone(&Utc);
        let high = DateTime::parse_from_rfc3339("2026-12-27T15:14:22.500Z")
            .unwrap()
            .with_timezone(&Utc);

        assert_eq!(utc_rfc3339_secs(low), "2026-12-27T15:14:22Z");
        assert_eq!(utc_rfc3339_secs(high), "2026-12-27T15:14:23Z");
    }

    #[test]
    fn formats_datetime_according_to_os_locale_without_milliseconds() {
        let dt = DateTime::parse_from_rfc3339("2026-12-27T16:14:22+01:00").unwrap();
        assert_eq!(
            format_datetime_for_locale(&dt, Some("de-DE")),
            "27.12.2026 16:14:22"
        );
        assert_eq!(
            format_datetime_for_locale(&dt, Some("en-US")),
            "12/27/2026 04:14:22 PM"
        );
        assert_eq!(
            format_datetime_for_locale(&dt, Some("fr-FR")),
            "27/12/2026 16:14:22"
        );
        assert_eq!(
            format_datetime_for_locale(&dt, Some("ja-JP")),
            "2026-12-27 16:14:22"
        );
    }

    #[test]
    fn normalizes_posix_locale_tags() {
        assert_eq!(normalize_locale_tag("de_DE.UTF-8"), "de-DE");
        assert_eq!(normalize_locale_tag("en_US.UTF-8@euro"), "en-US");
    }
}
