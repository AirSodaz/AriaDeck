//! Tracker list network refresh (D1 / D-041).
//!
//! Fetch is explicit (Refresh now) or opt-in auto-refresh. Defaults never
//! download on first run. Network requests use the shared
//! [`super::http::OutboundNetworkConfig`] (proxy, TLS verification, and mirror
//! rewrite rules with fallback to the original URL).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ariadeck_domain::{
    MAX_TRACKER_LIST_BODY_BYTES, format_tracker_list_text, merge_tracker_lists, parse_tracker_list,
};
use ariadeck_settings::{
    AppSettings, DownloadProxySettings, JsonSettingsStore, MirrorRewriteSettings,
    TrackerListSettings,
};
use tokio::sync::mpsc;

use super::{
    ProxyPasswordUpdate,
    engine_setup::default_download_dir,
    http::{OutboundNetworkConfig, fetch_bounded_with_network},
    persistence::{PersistenceCommand, TrackerRefreshCommit},
};

/// Auto-refresh interval when enabled (once per day).
pub(crate) const TRACKER_AUTO_REFRESH_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const TRACKER_STARTUP_AUTO_REFRESH_DELAY: Duration = Duration::from_secs(15);
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone)]
pub(crate) struct TrackerRefreshNetworkOverride {
    pub(crate) download_proxy: DownloadProxySettings,
    pub(crate) proxy_password: ProxyPasswordUpdate,
    pub(crate) mirror_rules: MirrorRewriteSettings,
}

impl std::fmt::Debug for TrackerRefreshNetworkOverride {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrackerRefreshNetworkOverride")
            .field("download_proxy_mode", &self.download_proxy.mode)
            .field(
                "proxy_password",
                match &self.proxy_password {
                    ProxyPasswordUpdate::Unchanged => &"Unchanged",
                    ProxyPasswordUpdate::Detach => &"Detach",
                    ProxyPasswordUpdate::Clear => &"Clear",
                    ProxyPasswordUpdate::Set(_) => &"Set([REDACTED])",
                },
            )
            .field("mirror_rule_count", &self.mirror_rules.rules.len())
            .finish()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct TrackerListRefreshRequest {
    pub(crate) request_id: ariadeck_ui::RequestId,
    /// When true, only refresh if auto_refresh is on and the interval elapsed.
    pub(crate) auto: bool,
    /// Optional form snapshot for manual refresh (source/presets/urls/enabled/auto).
    pub(crate) draft: Option<TrackerListSettings>,
    /// Optional unsaved Network tab proxy/mirror snapshot for manual refresh.
    pub(crate) network_override: Option<TrackerRefreshNetworkOverride>,
}

#[derive(Clone, Debug)]
pub(crate) struct TrackerListRefreshResult {
    pub(crate) request_id: ariadeck_ui::RequestId,
    pub(crate) settings: Option<AppSettings>,
    pub(crate) tracker_count: usize,
    pub(crate) failed_sources: usize,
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

pub(crate) fn refresh_tracker_list_settings_from_bodies(
    current: &TrackerListSettings,
    bodies: &[String],
) -> Result<(TrackerListSettings, usize), String> {
    current.validate().map_err(|error| error.to_string())?;
    let merged = merge_tracker_lists(bodies.iter().map(String::as_str));
    if merged.trackers.is_empty() {
        return Err("Tracker list contained no valid announce URLs.".into());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut next = current.clone();
    next.list_text = format_tracker_list_text(&merged.trackers);
    next.last_refreshed_at = Some(now);
    next.validate().map_err(|error| error.to_string())?;
    Ok((next, merged.trackers.len()))
}

#[cfg(test)]
pub(crate) fn refresh_tracker_list_settings(
    current: &TrackerListSettings,
    body: &str,
) -> Result<(TrackerListSettings, usize), String> {
    refresh_tracker_list_settings_from_bodies(current, &[body.to_owned()])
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
    Commit(Box<TrackerRefreshCommit>),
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
                failed_sources: 0,
                result: Err(error),
                auto: request.auto,
            }));
        }
    };

    if let Some(draft) = request.draft.as_ref() {
        // Manual refresh uses the form snapshot so Save is not required first.
        settings.tracker_list.enabled = draft.enabled;
        settings.tracker_list.source = draft.source;
        settings.tracker_list.curated_presets = draft.curated_presets.clone();
        settings.tracker_list.custom_url = draft.custom_url.clone();
        settings.tracker_list.custom_urls = draft.custom_urls.clone();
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
                failed_sources: 0,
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
            failed_sources: 0,
            result: Err(error.to_string()),
            auto: request.auto,
        }));
    }

    let urls = settings.tracker_list.fetch_urls();
    if urls.is_empty() {
        return TrackerFetchOutcome::Immediate(Box::new(TrackerListRefreshResult {
            request_id: request.request_id,
            settings: Some(settings),
            tracker_count: 0,
            failed_sources: 0,
            result: Err("Tracker list URL is not configured.".into()),
            auto: request.auto,
        }));
    }

    let network = if let Some(override_cfg) = request.network_override {
        let mut net_settings = settings.clone();
        let existing_credential = net_settings.download_proxy.credential;
        net_settings.download_proxy = override_cfg.download_proxy;
        net_settings.download_proxy.credential = match &override_cfg.proxy_password {
            ProxyPasswordUpdate::Unchanged => existing_credential,
            ProxyPasswordUpdate::Detach | ProxyPasswordUpdate::Clear => None,
            ProxyPasswordUpdate::Set(_) => existing_credential,
        };
        net_settings.mirror_rules = override_cfg.mirror_rules;
        OutboundNetworkConfig::resolve_from_settings_with_password_override(
            net_settings,
            Some(override_cfg.proxy_password),
        )
        .await
    } else {
        OutboundNetworkConfig::resolve_from_settings(settings.clone()).await
    };
    let network = match network {
        Ok(network) => network,
        Err(error) => {
            let tracker_count = parse_tracker_list(&settings.tracker_list.list_text).len();
            return TrackerFetchOutcome::Immediate(Box::new(TrackerListRefreshResult {
                request_id: request.request_id,
                settings: Some(settings),
                tracker_count,
                failed_sources: 0,
                result: Err(error),
                auto: request.auto,
            }));
        }
    };

    let mut handles = Vec::with_capacity(urls.len());
    for url in urls {
        let network = network.clone();
        handles.push(tokio::spawn(async move {
            fetch_tracker_list_body_with_network(&url, &network).await
        }));
    }
    let mut bodies = Vec::new();
    let mut errors = Vec::new();
    for handle in handles {
        match handle.await {
            Ok(Ok(body)) => bodies.push(body),
            Ok(Err(error)) => errors.push(error),
            Err(error) => errors.push(format!("Tracker fetch task failed: {error}")),
        }
    }

    if bodies.is_empty() {
        let tracker_count = parse_tracker_list(&settings.tracker_list.list_text).len();
        let error = errors
            .into_iter()
            .next()
            .unwrap_or_else(|| "Tracker list download failed.".into());
        return TrackerFetchOutcome::Immediate(Box::new(TrackerListRefreshResult {
            request_id: request.request_id,
            settings: Some(settings),
            tracker_count,
            failed_sources: 0,
            result: Err(error),
            auto: request.auto,
        }));
    }

    let (next_list, count) =
        match refresh_tracker_list_settings_from_bodies(&settings.tracker_list, &bodies) {
            Ok(pair) => pair,
            Err(error) => {
                return TrackerFetchOutcome::Immediate(Box::new(TrackerListRefreshResult {
                    request_id: request.request_id,
                    settings: Some(settings),
                    tracker_count: 0,
                    failed_sources: 0,
                    result: Err(error),
                    auto: request.auto,
                }));
            }
        };

    TrackerFetchOutcome::Commit(Box::new(TrackerRefreshCommit {
        request_id: request.request_id,
        auto: request.auto,
        draft: request.draft,
        next_list,
        tracker_count: count,
        failed_sources: errors.len(),
    }))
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

/// Background auto-refresh tick (checks briefly after startup and then every hour;
/// refresh logic enforces the 24h interval and opt-in `auto_refresh`).
pub(crate) fn spawn_tracker_list_auto_refresh(
    runtime: tokio::runtime::Handle,
    requests: mpsc::UnboundedSender<TrackerListRefreshRequest>,
) -> tokio::task::JoinHandle<()> {
    runtime.spawn(async move {
        tokio::time::sleep(TRACKER_STARTUP_AUTO_REFRESH_DELAY).await;
        let startup_request = TrackerListRefreshRequest {
            request_id: ariadeck_ui::RequestId::from_u64(0),
            auto: true,
            draft: None,
            network_override: None,
        };
        if requests.send(startup_request).is_err() {
            return;
        }
        let mut interval = tokio::time::interval(Duration::from_secs(60 * 60));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        interval.tick().await;
        loop {
            interval.tick().await;
            let request = TrackerListRefreshRequest {
                request_id: ariadeck_ui::RequestId::from_u64(0),
                auto: true,
                draft: None,
                network_override: None,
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
    use ariadeck_settings::{TrackerListPreset, TrackerListSource};

    #[test]
    fn refresh_updates_list_text_and_timestamp() {
        let current = TrackerListSettings {
            enabled: true,
            source: TrackerListSource::Curated,
            curated_presets: vec![TrackerListPreset::NgosangBest],
            custom_url: None,
            custom_urls: Vec::new(),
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
    fn refresh_merges_multiple_bodies_and_deduplicates() {
        let current = TrackerListSettings {
            enabled: true,
            source: TrackerListSource::Both,
            curated_presets: vec![TrackerListPreset::NgosangBest, TrackerListPreset::Xiu2Best],
            custom_url: None,
            custom_urls: vec!["https://custom.example/list.txt".into()],
            auto_refresh: false,
            last_refreshed_at: None,
            list_text: String::new(),
        };
        let bodies = vec![
            "https://a.example/announce\nudp://shared.example:80/announce\n".to_owned(),
            "udp://shared.example:80/announce,https://b.example/announce\n".to_owned(),
        ];
        let (next, count) =
            refresh_tracker_list_settings_from_bodies(&current, &bodies).expect("multi refresh");
        assert_eq!(count, 3);
        assert_eq!(
            next.list_text,
            "https://a.example/announce\nudp://shared.example:80/announce\nhttps://b.example/announce"
        );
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

    #[tokio::test]
    async fn fetch_and_prepare_uses_unsaved_proxy_override_and_survives_partial_source_failure() {
        use ariadeck_domain::{MirrorMatchKind, MirrorRewriteRule};
        use tokio::{
            io::{AsyncReadExt as _, AsyncWriteExt as _},
            net::TcpListener,
        };

        let dir = tempfile::tempdir().expect("temp dir");
        let store = JsonSettingsStore::new(dir.path().join("settings.json"));
        let mut seeded = AppSettings::new(dir.path().join("downloads"));
        // Disk settings have proxy disabled, while UI passes an unsaved manual proxy override.
        seeded.download_proxy.mode = ariadeck_settings::DownloadProxyMode::Disabled;
        store.save(&seeded).expect("seed settings");

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback proxy");
        let proxy_addr = listener.local_addr().expect("proxy addr");
        tokio::spawn(async move {
            // Serve requests: good.txt succeeds (200), bad.txt fails (502, plus origin fallback fails).
            for _ in 0..4 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let resp = if req.contains("/good.txt") {
                    "HTTP/1.1 200 OK\r\nContent-Length: 28\r\nConnection: close\r\n\r\nhttps://ok.tracker/announce\n"
                } else {
                    "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 3\r\nConnection: close\r\n\r\nbad"
                };
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let draft = TrackerListSettings {
            enabled: true,
            source: TrackerListSource::Custom,
            custom_urls: vec![
                "https://trackers.invalid/good.txt".into(),
                "https://trackers.invalid/bad.txt".into(),
            ],
            ..TrackerListSettings::default()
        };
        let mut override_proxy = seeded.download_proxy.clone();
        override_proxy.mode = ariadeck_settings::DownloadProxyMode::Manual;
        override_proxy.all_proxy = Some(format!("http://{proxy_addr}"));
        let mut override_mirrors = seeded.mirror_rules.clone();
        override_mirrors.rules.push(MirrorRewriteRule {
            id: "test-mirror".into(),
            name: "Test Mirror".into(),
            enabled: true,
            match_kind: MirrorMatchKind::Prefix,
            pattern: "https://trackers.invalid/".into(),
            replacement: "http://trackers.local/".into(),
        });
        let request = TrackerListRefreshRequest {
            request_id: ariadeck_ui::RequestId::from_u64(42),
            auto: false,
            draft: Some(draft),
            network_override: Some(TrackerRefreshNetworkOverride {
                download_proxy: override_proxy,
                proxy_password: ProxyPasswordUpdate::Unchanged,
                mirror_rules: override_mirrors,
            }),
        };

        match fetch_and_prepare_tracker_refresh(store, request).await {
            TrackerFetchOutcome::Commit(commit) => {
                assert_eq!(commit.tracker_count, 1);
                assert_eq!(commit.failed_sources, 1);
                assert_eq!(commit.next_list.list_text, "https://ok.tracker/announce");
            }
            TrackerFetchOutcome::Immediate(res) => {
                panic!(
                    "expected partial-success commit, got immediate: {:?}",
                    res.result
                );
            }
        }
    }
}
