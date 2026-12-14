pub fn format_date(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp_millis(timestamp).unwrap()
        .format("%Y-%m-%d %H:%M:%S%.3f").to_string()
}

pub fn parse_date(text: &str) -> Option<i64> {
    if let Ok(date) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(date.timestamp_millis());
    }
    for format in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f"] {
        if let Ok(date) = chrono::NaiveDateTime::parse_from_str(text, format) {
            return Some(date.and_utc().timestamp_millis());
        }
    }
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?
        .and_hms_opt(0, 0, 0).map(|date| date.and_utc().timestamp_millis())
}
