//! Parse and format public BitTorrent tracker list text for aria2 `bt-tracker`.
//!
//! Lists may be newline-oriented (Motrix / ngosang style) or comma-separated
//! (AriaNg / `aria2.conf` `bt-tracker=...` style). Comments and blank lines are
//! ignored. The engine option value is a single comma-separated string.

/// Soft cap on accepted tracker lines after parse (settings + RPC size hygiene).
pub const MAX_TRACKER_LIST_ENTRIES: usize = 2_048;
/// Soft cap on a single tracker URI length.
pub const MAX_TRACKER_URI_LEN: usize = 2_048;
/// Soft cap on raw fetch/import body size (bytes of text).
pub const MAX_TRACKER_LIST_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Soft cap for persisted tracker list text (characters).
pub const MAX_TRACKER_LIST_TEXT_CHARS: usize = 2 * 1024 * 1024;
/// Soft cap for a custom tracker subscription URL.
pub const MAX_TRACKER_LIST_URL_CHARS: usize = 2_048;
/// Soft cap on the number of custom tracker subscription URLs.
pub const MAX_TRACKER_SUBSCRIPTION_URLS: usize = 16;

/// Validation error for custom HTTPS tracker subscription URLs.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum TrackerSubscriptionUrlError {
    #[error("subscription URL list is empty")]
    Empty,
    #[error("too many subscription URLs (max {MAX_TRACKER_SUBSCRIPTION_URLS})")]
    TooManyUrls,
    #[error("subscription URL is too long (max {MAX_TRACKER_LIST_URL_CHARS} characters)")]
    UrlTooLong,
    #[error("not a valid URL")]
    InvalidSyntax,
    #[error("only https URLs are allowed")]
    InsecureScheme,
    #[error("credentials in the URL are not allowed")]
    CredentialsNotAllowed,
    #[error("URL must include a host")]
    MissingHost,
}

/// Validate a single custom tracker subscription URL (`https:` without credentials).
pub fn validate_tracker_subscription_url(raw: &str) -> Result<String, TrackerSubscriptionUrlError> {
    let url = raw.trim();
    if url.is_empty() {
        return Err(TrackerSubscriptionUrlError::Empty);
    }
    if url.chars().count() > MAX_TRACKER_LIST_URL_CHARS {
        return Err(TrackerSubscriptionUrlError::UrlTooLong);
    }
    let parsed = url::Url::parse(url).map_err(|_| TrackerSubscriptionUrlError::InvalidSyntax)?;
    if parsed.scheme() != "https" {
        return Err(TrackerSubscriptionUrlError::InsecureScheme);
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(TrackerSubscriptionUrlError::CredentialsNotAllowed);
    }
    if parsed.host_str().is_none() {
        return Err(TrackerSubscriptionUrlError::MissingHost);
    }
    Ok(url.to_owned())
}

/// Parse newline-separated subscription URLs (ignoring empty lines and `#` comments)
/// into deduplicated order-preserving strings without validating each URL yet.
#[must_use]
pub fn parse_tracker_subscription_urls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if seen.insert(trimmed.to_owned()) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

/// Validate a slice of custom subscription URLs against count and URL rules.
pub fn validate_tracker_subscription_urls(
    urls: &[String],
) -> Result<(), TrackerSubscriptionUrlError> {
    let non_empty: Vec<&str> = urls
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if non_empty.is_empty() {
        return Err(TrackerSubscriptionUrlError::Empty);
    }
    if non_empty.len() > MAX_TRACKER_SUBSCRIPTION_URLS {
        return Err(TrackerSubscriptionUrlError::TooManyUrls);
    }
    for url in non_empty {
        validate_tracker_subscription_url(url)?;
    }
    Ok(())
}

/// Detailed tracker parse outcome including skipped/deduplicated counters.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ParsedTrackerList {
    pub trackers: Vec<String>,
    pub invalid_count: usize,
    pub duplicate_count: usize,
    pub truncated_count: usize,
}

/// Parse a tracker list body into ordered, de-duplicated announce URIs.
///
/// Rules:
/// - Ignore empty lines and `#` comments.
/// - Strip an optional leading `bt-tracker=` key when pasted from `aria2.conf`.
/// - Split each line by commas and whitespace (supports newline- and comma-separated lists).
/// - Accept `http://`, `https://`, and `udp://` schemes only.
/// - Drop entries that exceed [`MAX_TRACKER_URI_LEN`].
/// - De-duplicate while preserving first-seen order (case-sensitive).
/// - Stop accepting new entries once [`MAX_TRACKER_LIST_ENTRIES`] is reached.
#[must_use]
pub fn parse_tracker_list(text: &str) -> Vec<String> {
    parse_tracker_list_detailed(text).trackers
}

/// Parse a tracker list body and report invalid, duplicate, and truncated counts.
#[must_use]
pub fn parse_tracker_list_detailed(text: &str) -> ParsedTrackerList {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut invalid_count = 0usize;
    let mut duplicate_count = 0usize;
    let mut truncated_count = 0usize;

    for raw_line in text.lines() {
        let mut line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, rest)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("bt-tracker")
        {
            line = rest.trim();
        }
        for token in line.split(|c: char| c == ',' || c.is_whitespace()) {
            let trimmed = token.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.len() > MAX_TRACKER_URI_LEN || !is_allowed_tracker_uri(trimmed) {
                invalid_count = invalid_count.saturating_add(1);
                continue;
            }
            if !seen.insert(trimmed.to_owned()) {
                duplicate_count = duplicate_count.saturating_add(1);
                continue;
            }
            if out.len() >= MAX_TRACKER_LIST_ENTRIES {
                truncated_count = truncated_count.saturating_add(1);
                continue;
            }
            out.push(trimmed.to_owned());
        }
    }

    ParsedTrackerList {
        trackers: out,
        invalid_count,
        duplicate_count,
        truncated_count,
    }
}

/// Merge and deduplicate multiple tracker list bodies while preserving order.
#[must_use]
pub fn merge_tracker_lists<'a>(bodies: impl IntoIterator<Item = &'a str>) -> ParsedTrackerList {
    let mut combined = String::new();
    for body in bodies {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(body);
    }
    parse_tracker_list_detailed(&combined)
}

/// Format trackers for aria2's global `bt-tracker` option (comma-separated).
#[must_use]
pub fn format_bt_tracker_option(trackers: &[String]) -> String {
    trackers.join(",")
}

/// Rebuild a stable newline-separated list for settings persistence / UI.
#[must_use]
pub fn format_tracker_list_text(trackers: &[String]) -> String {
    trackers.join("\n")
}

fn is_allowed_tracker_uri(uri: &str) -> bool {
    let lower = uri.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("udp://"))
        && !uri.chars().any(|c| c.is_control() || c == ',' || c == ' ')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_skips_comments_blanks_and_invalid_lines() {
        let text = r#"
# curated list
https://tracker.example/announce

udp://open.tracker.example:80/announce
ftp://not-allowed.example/announce
not-a-uri
http://ok.example/announce
http://ok.example/announce
"#;
        let parsed = parse_tracker_list_detailed(text);
        assert_eq!(
            parsed.trackers,
            vec![
                "https://tracker.example/announce".to_owned(),
                "udp://open.tracker.example:80/announce".to_owned(),
                "http://ok.example/announce".to_owned(),
            ]
        );
        assert_eq!(parsed.invalid_count, 2);
        assert_eq!(parsed.duplicate_count, 1);
        assert_eq!(parsed.truncated_count, 0);
    }

    #[test]
    fn parse_supports_comma_separated_and_aria2_conf_prefix() {
        let text = "bt-tracker=https://a.example/announce, udp://b.example:80/announce,https://a.example/announce\nhttp://c.example/announce";
        let parsed = parse_tracker_list_detailed(text);
        assert_eq!(
            parsed.trackers,
            vec![
                "https://a.example/announce".to_owned(),
                "udp://b.example:80/announce".to_owned(),
                "http://c.example/announce".to_owned(),
            ]
        );
        assert_eq!(parsed.duplicate_count, 1);
        assert_eq!(parsed.invalid_count, 0);
    }

    #[test]
    fn merge_tracker_lists_combines_and_deduplicates() {
        let merged = merge_tracker_lists([
            "https://a.example/announce\nudp://b.example:80/announce\n",
            "udp://b.example:80/announce,https://c.example/announce\n",
        ]);
        assert_eq!(
            merged.trackers,
            vec![
                "https://a.example/announce".to_owned(),
                "udp://b.example:80/announce".to_owned(),
                "https://c.example/announce".to_owned(),
            ]
        );
        assert_eq!(merged.duplicate_count, 1);
    }

    #[test]
    fn format_bt_tracker_is_comma_separated() {
        let trackers = vec![
            "https://a.example/announce".to_owned(),
            "udp://b.example:80/announce".to_owned(),
        ];
        assert_eq!(
            format_bt_tracker_option(&trackers),
            "https://a.example/announce,udp://b.example:80/announce"
        );
        assert_eq!(
            format_tracker_list_text(&trackers),
            "https://a.example/announce\nudp://b.example:80/announce"
        );
    }

    #[test]
    fn parse_drops_overlong_and_counts_invalid_tokens() {
        let long = format!("https://x.example/{}", "a".repeat(MAX_TRACKER_URI_LEN));
        let bad = "ftp://a.example/announce";
        let text = format!("{long}\n{bad}\nhttps://ok.example/announce");
        let parsed = parse_tracker_list_detailed(&text);
        assert_eq!(
            parsed.trackers,
            vec!["https://ok.example/announce".to_owned()]
        );
        assert_eq!(parsed.invalid_count, 2);
    }

    #[test]
    fn parse_respects_entry_cap_and_counts_truncated() {
        let mut body = String::new();
        for i in 0..(MAX_TRACKER_LIST_ENTRIES + 10) {
            body.push_str(&format!("https://t{i}.example/announce\n"));
        }
        let parsed = parse_tracker_list_detailed(&body);
        assert_eq!(parsed.trackers.len(), MAX_TRACKER_LIST_ENTRIES);
        assert_eq!(parsed.truncated_count, 10);
    }
}
