use std::collections::HashSet;

pub use ariadeck_domain::{
    MAX_TRACKER_LIST_TEXT_CHARS, MAX_TRACKER_LIST_URL_CHARS, MAX_TRACKER_SUBSCRIPTION_URLS,
};
use ariadeck_domain::{TrackerSubscriptionUrlError, validate_tracker_subscription_urls};
use serde::{Deserialize, Serialize};

use crate::SettingsError;

/// Curated public tracker list URL (ngosang best list). Fetched only with
/// explicit user refresh or opt-in auto-refresh (D-041).
pub const CURATED_TRACKER_LIST_URL: &str =
    "https://cdn.jsdelivr.net/gh/ngosang/trackerslist@master/trackers_best.txt";

/// Built-in curated BitTorrent tracker subscription presets (Motrix style).
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackerListPreset {
    NgosangBest,
    NgosangAll,
    NgosangBestIp,
    Xiu2Best,
    Xiu2All,
    Xiu2Http,
}

impl TrackerListPreset {
    #[must_use]
    pub const fn all() -> [Self; 6] {
        [
            Self::NgosangBest,
            Self::NgosangAll,
            Self::NgosangBestIp,
            Self::Xiu2Best,
            Self::Xiu2All,
            Self::Xiu2Http,
        ]
    }

    #[must_use]
    pub const fn url(self) -> &'static str {
        match self {
            Self::NgosangBest => CURATED_TRACKER_LIST_URL,
            Self::NgosangAll => {
                "https://cdn.jsdelivr.net/gh/ngosang/trackerslist@master/trackers_all.txt"
            }
            Self::NgosangBestIp => {
                "https://cdn.jsdelivr.net/gh/ngosang/trackerslist@master/trackers_best_ip.txt"
            }
            Self::Xiu2Best => {
                "https://cdn.jsdelivr.net/gh/XIU2/TrackersListCollection@master/best.txt"
            }
            Self::Xiu2All => {
                "https://cdn.jsdelivr.net/gh/XIU2/TrackersListCollection@master/all.txt"
            }
            Self::Xiu2Http => {
                "https://cdn.jsdelivr.net/gh/XIU2/TrackersListCollection@master/http.txt"
            }
        }
    }
}

pub(crate) fn default_curated_presets() -> Vec<TrackerListPreset> {
    vec![TrackerListPreset::NgosangBest]
}

/// Where the extra tracker list is obtained from.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackerListSource {
    /// Built-in curated public preset(s).
    #[default]
    Curated,
    /// User-supplied HTTPS URL(s).
    Custom,
    /// Built-in curated preset(s) combined with user-supplied HTTPS URL(s).
    Both,
}

impl TrackerListSource {
    #[must_use]
    pub const fn uses_curated(self) -> bool {
        matches!(self, Self::Curated | Self::Both)
    }

    #[must_use]
    pub const fn uses_custom(self) -> bool {
        matches!(self, Self::Custom | Self::Both)
    }
}

/// Extra BitTorrent trackers applied as aria2 global `bt-tracker` (D1 / D-041).
///
/// Network fetch is opt-in: empty by default, no auto-refresh unless enabled,
/// and never fetched on first run without user action.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrackerListSettings {
    /// When true, push the parsed list to aria2 as `bt-tracker`.
    pub enabled: bool,
    /// Curated presets vs user HTTPS URLs vs both.
    pub source: TrackerListSource,
    /// Selected curated presets (defaults to `[NgosangBest]` for legacy configs).
    #[serde(default = "default_curated_presets")]
    pub curated_presets: Vec<TrackerListPreset>,
    /// Legacy single custom URL (kept for backward compatibility with older configs).
    pub custom_url: Option<String>,
    /// User-supplied HTTPS subscription URLs (one or more).
    #[serde(default)]
    pub custom_urls: Vec<String>,
    /// When true, refresh at most once per day while the app is running.
    pub auto_refresh: bool,
    /// Unix timestamp (seconds) of the last successful network refresh.
    pub last_refreshed_at: Option<i64>,
    /// Last applied / edited newline-separated tracker list body.
    pub list_text: String,
}

impl Default for TrackerListSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            source: TrackerListSource::default(),
            curated_presets: default_curated_presets(),
            custom_url: None,
            custom_urls: Vec::new(),
            auto_refresh: false,
            last_refreshed_at: None,
            list_text: String::new(),
        }
    }
}

impl TrackerListSettings {
    /// Effective deduplicated custom subscription URLs, falling back to legacy `custom_url`.
    #[must_use]
    pub fn effective_custom_urls(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let source_iter = if self.custom_urls.is_empty() {
            self.custom_url.as_slice()
        } else {
            self.custom_urls.as_slice()
        };
        for raw in source_iter {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
                out.push(trimmed.to_owned());
            }
        }
        out
    }

    pub fn validate(&self) -> Result<(), SettingsError> {
        if self.list_text.chars().count() > MAX_TRACKER_LIST_TEXT_CHARS {
            return Err(SettingsError::TrackerListTextTooLarge);
        }
        if self.source.uses_curated() && self.curated_presets.is_empty() {
            return Err(SettingsError::MissingCuratedTrackerPreset);
        }
        if self.source.uses_custom() {
            let urls = self.effective_custom_urls();
            validate_tracker_subscription_urls(&urls).map_err(|err| match err {
                TrackerSubscriptionUrlError::Empty => SettingsError::MissingCustomTrackerListUrl,
                TrackerSubscriptionUrlError::TooManyUrls => SettingsError::TooManyTrackerListUrls,
                TrackerSubscriptionUrlError::UrlTooLong => SettingsError::TrackerListUrlTooLong,
                TrackerSubscriptionUrlError::InvalidSyntax
                | TrackerSubscriptionUrlError::InsecureScheme
                | TrackerSubscriptionUrlError::CredentialsNotAllowed
                | TrackerSubscriptionUrlError::MissingHost => {
                    SettingsError::InvalidTrackerListUrl {
                        reason: err.to_string(),
                    }
                }
            })?;
        }
        Ok(())
    }

    /// Resolved deduplicated fetch URLs for the active source(s).
    #[must_use]
    pub fn fetch_urls(&self) -> Vec<String> {
        let mut urls = Vec::new();
        let mut seen = HashSet::new();
        if self.source.uses_curated() {
            for preset in &self.curated_presets {
                let url = preset.url();
                if seen.insert(url.to_owned()) {
                    urls.push(url.to_owned());
                }
            }
        }
        if self.source.uses_custom() {
            for url in self.effective_custom_urls() {
                if seen.insert(url.clone()) {
                    urls.push(url);
                }
            }
        }
        urls
    }
}
