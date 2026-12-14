//! Tracker list network refresh (D1 / D-041).
//!
//! Fetch is explicit (Refresh now) or opt-in auto-refresh. Defaults never
//! download on first run. Network requests use the shared
//! [`super::http::OutboundNetworkConfig`] (proxy, TLS verification, and mirror
//! rewrite rules with fallback to the original URL).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ariadeck_domain::{MAX_TRACKER_LIST_BODY_BYTES, format_tracker_list_text, parse_tracker_list};
use ariadeck_settings::{AppSettings, JsonSettingsStore, TrackerListSettings};
use tokio::sync::mpsc;

use super::{
    engine_setup::default_download_dir,
    http::{OutboundNetworkConfig, fetch_bounded_with_network},
    persistence::{PersistenceCommand, TrackerRefreshCommit},
};

/// Auto-refresh interval when enabled (once per day).
pub(crate) const TRACKER_AUTO_REFRESH_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug)]
pub(crate) struct TrackerListRefreshRequest {
    pub(crate) request_id: ariadeck_ui::RequestId,
    /// When true, only refresh if auto_refresh is on and the interval elapsed.
    pub(crate) auto: bool,
    /// Optional form snapshot for manual refresh (source/url/enabled/auto).
    pub(crate) draft: Option<TrackerListSettings>,
}

#[derive(Clone, Debug)]
pub(crate) struct TrackerListRefreshResult {
    pub(crate) request_id: ariadeck_ui::RequestId,
    pub(crate) settings: Option<AppSettings>,
    pub(crate) tracker_count: usize,
    pub(crate) result: Result<(), String>,
    pub(crate) auto: bool,
}

pub(crate) async fn fetch_tracker_list_body_with_network(
    url: &str,
    network: &OutboundNetworkConfig,
) -> Result<String, String> {
    fetch_bounded_with_network(
        url,
        MAX_TRACKER_LIST_BODY_BYTES,
        FETCH_TIMEOUT,
        "Tracker list",
        &[],
        network,
        |bytes| {
            String::from_utf8(bytes)
                .map_err(|_| "Tracker list response is not valid UTF-8.".to_owned())
        },
    )
    .await
}

pub(crate) fn refresh_tracker_list_settings(
    current: &TrackerListSettings,
    body: &str,
) -> Result<(TrackerListSettings, usize), String> {
    current.validate().map_err(|error| error.to_string())?;
    let trackers = parse_tracker_list(body);
    if trackers.is_empty() {
        return Err("Tracker list contained no valid announce URLs.".into());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut next = current.clone();
    next.list_text = format_tracker_list_text(&trackers);
    next.last_refreshed_at = Some(now);
    next.validate().map_err(|error| error.to_string())?;
    Ok((next, trackers.len()))
}

fn should_auto_refresh(settings: &TrackerListSettings, now: i64) -> bool {
    if !settings.auto_refresh || !settings.enabled {
        return false;
    }
    match settings.last_refreshed_at {
        None => true,
        Some(last) => now.saturating_sub(last) >= TRACKER_AUTO_REFRESH_INTERVAL.as_secs() as i64,
    }
}

enum TrackerFetchOutcome {
    Commit(TrackerRefreshCommit),
    Immediate(Box<TrackerListRefreshResult>),
}

async fn load_settings_without_keyring(store: JsonSettingsStore) -> Result<AppSettings, String> {
    tokio::task::spawn_blocking(move || {
        let defaults = AppSettings::new(default_download_dir());
        store
            .load_or_initialize(&defaults)
            .map(|loaded| loaded.settings)
            .map_err(|error| format!("Could not load settings: {error}"))
    })
    .await
    .map_err(|error| format!("settings load task failed: {error}"))?
}

async fn fetch_and_prepare_tracker_refresh(
    store: JsonSettingsStore,
    request: TrackerListRefreshRequest,
) -> TrackerFetchOutcome {
    let mut settings = match load_settings_without_keyring(store).await {
        Ok(settings) => settings,
        Err(error) => {
            return TrackerFetchOutcome::Immediate(Box::new(TrackerListRefreshResult {
                request_id: request.request_id,
                settings: None,
                tracker_count: 0,
                result: Err(error),
                auto: request.auto,
            }));
        }
    };

    if let Some(draft) = request.draft.as_ref() {
        // Manual refresh uses the form snapshot so Save is not required first.
        settings.tracker_list.enabled = draft.enabled;
        settings.tracker_list.source = draft.source;
        settings.tracker_list.custom_url = draft.custom_url.clone();
        settings.tracker_list.auto_refresh = draft.auto_refresh;
        // Keep last list_text/timestamp until fetch succeeds.
    }

    if request.auto {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        if !should_auto_refresh(&settings.tracker_list, now) {
            let tracker_count = parse_tracker_list(&settings.tracker_list.list_text).len();
            return TrackerFetchOutcome::Immediate(Box::new(TrackerListRefreshResult {
                request_id: request.request_id,
                settings: Some(settings),
                tracker_count,
                result: Ok(()),
                auto: true,
            }));
        }
    }

    if let Err(error) = settings.tracker_list.validate() {
        return TrackerFetchOutcome::Immediate(Box::new(TrackerListRefreshResult {
            request_id: request.request_id,
            settings: Some(settings),
            tracker_count: 0,
            result: Err(error.to_string()),
            auto: request.auto,
        }));
    }

    let Some(url) = settings.tracker_list.fetch_url().map(str::to_owned) else {
        return TrackerFetchOutcome::Immediate(Box::new(TrackerListRefreshResult {
            request_id: request.request_id,
            settings: Some(settings),
            tracker_count: 0,
            result: Err("Tracker list URL is not configured.".into()),
            auto: request.auto,
        }));
    };

    let network = match OutboundNetworkConfig::resolve_from_settings(settings.clone()).await {
        Ok(network) => network,
        Err(error) => {
            let tracker_count = parse_tracker_list(&settings.tracker_list.list_text).len();
            return TrackerFetchOutcome::Immediate(Box::new(TrackerListRefreshResult {
                request_id: request.request_id,
                settings: Some(settings),
                tracker_count,
                result: Err(error),
                auto: request.auto,
            }));
        }
    };

    let body = match fetch_tracker_list_body_with_network(&url, &network).await {
        Ok(body) => body,
        Err(error) => {
            let tracker_count = parse_tracker_list(&settings.tracker_list.list_text).len();
            return TrackerFetchOutcome::Immediate(Box::new(TrackerListRefreshResult {
                request_id: request.request_id,
                settings: Some(settings),
                tracker_count,
                result: Err(error),
                auto: request.auto,
            }));
        }
    };

    let (next_list, count) = match refresh_tracker_list_settings(&settings.tracker_list, &body) {
        Ok(pair) => pair,
        Err(error) => {
            return TrackerFetchOutcome::Immediate(Box::new(TrackerListRefreshResult {
                request_id: request.request_id,
                settings: Some(settings),
                tracker_count: 0,
                result: Err(error),
                auto: request.auto,
            }));
        }
    };

    TrackerFetchOutcome::Commit(TrackerRefreshCommit {
        request_id: request.request_id,
        auto: request.auto,
        draft: request.draft,
        next_list,
        tracker_count: count,
    })
}

pub(crate) fn spawn_tracker_list_refresh_bridge(
    runtime: tokio::runtime::Handle,
    store: JsonSettingsStore,
    persistence: mpsc::UnboundedSender<PersistenceCommand>,
    mut requests: mpsc::UnboundedReceiver<TrackerListRefreshRequest>,
    results: mpsc::UnboundedSender<TrackerListRefreshResult>,
) -> tokio::task::JoinHandle<()> {
    // Network fetch stays off the ordered persistence worker so slow HTTP calls
    // never stall user settings saves; successful refreshes commit through the
    // persistence worker to dual-write settings.json + active environment.json.
    runtime.spawn(async move {
        while let Some(request) = requests.recv().await {
            let store = store.clone();
            match fetch_and_prepare_tracker_refresh(store, request).await {
                TrackerFetchOutcome::Commit(commit) => {
                    if persistence
                        .send(PersistenceCommand::CommitTrackerRefresh(commit))
                        .is_err()
                    {
                        break;
                    }
                }
                TrackerFetchOutcome::Immediate(result) => {
                    if results.send(*result).is_err() {
                        break;
                    }
                }
            }
        }
    })
}

/// Background auto-refresh tick (checks every hour; refresh logic enforces 24h).
pub(crate) fn spawn_tracker_list_auto_refresh(
    runtime: tokio::runtime::Handle,
    requests: mpsc::UnboundedSender<TrackerListRefreshRequest>,
) -> tokio::task::JoinHandle<()> {
    runtime.spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60 * 60));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // Skip the immediate first tick; wait one period so startup reapply wins.
        interval.tick().await;
        loop {
            interval.tick().await;
            let request = TrackerListRefreshRequest {
                request_id: ariadeck_ui::RequestId::from_u64(0),
                auto: true,
                draft: None,
            };
            if requests.send(request).is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ariadeck_settings::TrackerListSource;

    #[test]
    fn refresh_updates_list_text_and_timestamp() {
        let current = TrackerListSettings {
            enabled: true,
            source: TrackerListSource::Curated,
            custom_url: None,
            auto_refresh: false,
            last_refreshed_at: None,
            list_text: String::new(),
        };
        let body = "# comment\nhttps://a.example/announce\nudp://b.example:80/announce\n";
        let (next, count) = refresh_tracker_list_settings(&current, body).expect("refresh");
        assert_eq!(count, 2);
        assert!(next.list_text.contains("https://a.example/announce"));
        assert!(next.last_refreshed_at.is_some());
    }

    #[test]
    fn auto_refresh_requires_interval() {
        let mut settings = TrackerListSettings {
            enabled: true,
            auto_refresh: true,
            last_refreshed_at: Some(1_700_000_000),
            ..TrackerListSettings::default()
        };
        assert!(!should_auto_refresh(&settings, 1_700_000_000 + 60));
        assert!(should_auto_refresh(
            &settings,
            1_700_000_000 + TRACKER_AUTO_REFRESH_INTERVAL.as_secs() as i64
        ));
        settings.auto_refresh = false;
        assert!(!should_auto_refresh(
            &settings,
            1_700_000_000 + TRACKER_AUTO_REFRESH_INTERVAL.as_secs() as i64
        ));
    }

    #[test]
    fn aborting_tracker_background_tasks_releases_persistence_channel_immediately() {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = JsonSettingsStore::new(dir.path().join("settings.json"));
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let (persistence_tx, mut persistence_rx) = mpsc::unbounded_channel::<PersistenceCommand>();
        let (req_tx, req_rx) = mpsc::unbounded_channel::<TrackerListRefreshRequest>();
        let (res_tx, _res_rx) = mpsc::unbounded_channel::<TrackerListRefreshResult>();

        let bridge = spawn_tracker_list_refresh_bridge(
            runtime.handle().clone(),
            store,
            persistence_tx.clone(),
            req_rx,
            res_tx,
        );
        let auto = spawn_tracker_list_auto_refresh(runtime.handle().clone(), req_tx.clone());

        bridge.abort();
        auto.abort();
        drop(req_tx);
        drop(persistence_tx);

        runtime.block_on(async {
            let _ = bridge.await;
            let _ = auto.await;
            let closed = tokio::time::timeout(Duration::from_millis(200), persistence_rx.recv())
                .await
                .expect("persistence channel must close immediately");
            assert!(closed.is_none(), "no commands should be queued");
        });
    }

    #[tokio::test]
    async fn fetch_tracker_list_body_with_network_applies_mirror_fallback_and_proxy() {
        use ariadeck_application::{DownloadProxyConfig, DownloadProxyMode};
        use ariadeck_domain::{MirrorMatchKind, MirrorRewriteRule};
        use tokio::{
            io::{AsyncReadExt as _, AsyncWriteExt as _},
            net::TcpListener,
        };

        async fn serve_once(status: &'static str, body: &'static str) -> String {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind loopback");
            let addr = listener.local_addr().expect("addr");
            tokio::spawn(async move {
                if let Ok((mut stream, _)) = listener.accept().await {
                    let mut buf = [0u8; 1024];
                    let _ = stream.read(&mut buf).await;
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                }
            });
            format!("http://{addr}")
        }

        // Broken mirror falls back to origin URL.
        let mirror_base = serve_once("502 Bad Gateway", "bad").await;
        let origin_base = serve_once("200 OK", "https://tracker.example/announce\n").await;
        let network = OutboundNetworkConfig {
            proxy: Some(DownloadProxyConfig::default()),
            mirror_rules: vec![MirrorRewriteRule {
                id: "m-tracker".into(),
                name: "Tracker Mirror".into(),
                enabled: true,
                match_kind: MirrorMatchKind::Prefix,
                pattern: format!("{origin_base}/"),
                replacement: format!("{mirror_base}/"),
            }],
        };
        let body =
            fetch_tracker_list_body_with_network(&format!("{origin_base}/list.txt"), &network)
                .await
                .expect("broken mirror must fall back to origin");
        assert_eq!(body.trim(), "https://tracker.example/announce");

        // Manual proxy routes tracker fetch through proxy.
        let proxy_base = serve_once("200 OK", "udp://proxy.tracker:80/announce\n").await;
        let proxy_network = OutboundNetworkConfig {
            proxy: Some(DownloadProxyConfig {
                mode: DownloadProxyMode::Manual,
                all_proxy: Some(proxy_base.trim_start_matches("http://").to_owned()),
                check_certificate: true,
                ..DownloadProxyConfig::default()
            }),
            mirror_rules: Vec::new(),
        };
        let proxied =
            fetch_tracker_list_body_with_network("http://trackers.invalid/all.txt", &proxy_network)
                .await
                .expect("tracker fetch via manual proxy must succeed");
        assert_eq!(proxied.trim(), "udp://proxy.tracker:80/announce");
    }
}
