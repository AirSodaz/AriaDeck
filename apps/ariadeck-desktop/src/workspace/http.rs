//! Shared bounded HTTP fetch helpers for desktop network actions (updates,
//! verified core download, tracker list refresh).
//!
//! All helpers reuse a single [`reqwest::Client`] (preserving TLS root setup
//! and connection pools), reject HTTPS -> HTTP redirect downgrades, and enforce
//! response size limits while streaming chunks rather than relying solely on
//! `Content-Length`.

use std::{
    path::Path,
    sync::{Once, OnceLock},
    time::Duration,
};

use ariadeck_application::{DownloadProxyConfig, DownloadProxyMode};
use ariadeck_domain::MirrorRewriteRule;
use ariadeck_settings::{AppSettings, SystemProxyCredentialStore};
use secrecy::ExposeSecret;

use super::ProxyPasswordUpdate;

pub(crate) const USER_AGENT: &str = concat!("AriaDeck/", env!("CARGO_PKG_VERSION"));
const MAX_REDIRECT_HOPS: usize = 5;

static INIT_RUSTLS_PROVIDER: Once = Once::new();
static SHARED_HTTP_CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
static SHARED_DIRECT_HTTP_CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();

/// Install `ring` as the process-level `rustls` crypto provider before
/// constructing any `reqwest::Client` (`rustls-no-provider` requires one).
fn ensure_rustls_provider() {
    INIT_RUSTLS_PROVIDER.call_once(|| {
        // Workspace TLS (including tokio-tungstenite) standardizes on `ring` to
        // avoid pulling `aws-lc-sys` native build dependencies; rustls 0.23.48
        // deprecated `ring::default_provider` due to lacking post-quantum KX.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

fn is_https_to_http_downgrade(previous_schemes: &[&str], next_scheme: &str) -> bool {
    previous_schemes.contains(&"https") && next_scheme == "http"
}

fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= MAX_REDIRECT_HOPS {
            return attempt.error("too many redirects");
        }
        let previous_schemes: Vec<&str> = attempt
            .previous()
            .iter()
            .map(reqwest::Url::scheme)
            .collect();
        if is_https_to_http_downgrade(&previous_schemes, attempt.url().scheme()) {
            return attempt.error("refused HTTPS to HTTP redirect downgrade");
        }
        attempt.follow()
    })
}

fn shared_http_client(label: &str) -> Result<&'static reqwest::Client, String> {
    let client = SHARED_HTTP_CLIENT.get_or_init(|| {
        ensure_rustls_provider();
        reqwest::Client::builder()
            .redirect(redirect_policy())
            .user_agent(USER_AGENT)
            .build()
            .map_err(|error| error.to_string())
    });
    client
        .as_ref()
        .map_err(|error| format!("Could not initialize {label} download: {error}"))
}

fn shared_direct_http_client(label: &str) -> Result<&'static reqwest::Client, String> {
    let client = SHARED_DIRECT_HTTP_CLIENT.get_or_init(|| {
        ensure_rustls_provider();
        reqwest::Client::builder()
            .no_proxy()
            .redirect(redirect_policy())
            .user_agent(USER_AGENT)
            .build()
            .map_err(|error| error.to_string())
    });
    client
        .as_ref()
        .map_err(|error| format!("Could not initialize {label} download: {error}"))
}

enum StreamSizeRule {
    Max(usize),
    Exact(u64),
}

enum StreamSink<'a> {
    Vec(&'a mut Vec<u8>),
    Channel(&'a tokio::sync::mpsc::Sender<Vec<u8>>),
}

struct StreamFetchRequest<'a> {
    url: &'a str,
    size_rule: StreamSizeRule,
    timeout: Duration,
    label: &'a str,
    headers: &'a [(&'a str, &'a str)],
    proxy: Option<&'a DownloadProxyConfig>,
}

async fn fetch_stream_with_sink<F>(
    req: StreamFetchRequest<'_>,
    mut on_progress: Option<F>,
    mut sink: StreamSink<'_>,
) -> Result<(), String>
where
    F: FnMut(u64, Option<u64>),
{
    let StreamFetchRequest {
        url,
        size_rule,
        timeout,
        label,
        headers,
        proxy,
    } = req;
    let client = match proxy {
        Some(cfg) => build_http_client(label, Some(cfg))?,
        None => shared_http_client(label)?.clone(),
    };
    let mut request = client.get(url).timeout(timeout);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut response = request
        .send()
        .await
        .map_err(|error| format!("{label} download failed: {error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "{label} download failed with HTTP {}.",
            response.status()
        ));
    }

    let total_bytes = response.content_length();
    let max_bytes = match size_rule {
        StreamSizeRule::Max(limit) => {
            if total_bytes.is_some_and(|size| size > limit as u64) {
                return Err(format!("{label} download is too large."));
            }
            limit
        }
        StreamSizeRule::Exact(expected_bytes) => {
            if let Some(len) = total_bytes
                && len != expected_bytes
            {
                return Err(format!(
                    "{label} download has an unexpected size ({len} bytes, expected {expected_bytes})."
                ));
            }
            usize::try_from(expected_bytes)
                .map_err(|_| format!("{label} expected size exceeds addressable memory."))?
        }
    };

    let mut received_bytes = 0usize;
    let mut last_progress_report = 0u64;
    if let Some(callback) = on_progress.as_mut() {
        callback(0, total_bytes);
    }

    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("{label} download failed: {error}"))?
    {
        if received_bytes.saturating_add(chunk.len()) > max_bytes {
            return match size_rule {
                StreamSizeRule::Max(_) => Err(format!("{label} download is too large.")),
                StreamSizeRule::Exact(expected_bytes) => Err(format!(
                    "{label} download has an unexpected size (exceeded {expected_bytes} bytes)."
                )),
            };
        }
        received_bytes += chunk.len();
        match &mut sink {
            StreamSink::Vec(bytes) => bytes.extend_from_slice(&chunk),
            StreamSink::Channel(tx) => {
                tx.send(chunk.to_vec())
                    .await
                    .map_err(|_| format!("{label} download consumer stopped unexpectedly."))?;
            }
        }
        if let Some(callback) = on_progress.as_mut() {
            let current_len = received_bytes as u64;
            if current_len.saturating_sub(last_progress_report) >= 256 * 1024
                || total_bytes == Some(current_len)
            {
                last_progress_report = current_len;
                callback(current_len, total_bytes);
            }
        }
    }

    if let StreamSizeRule::Exact(expected_bytes) = size_rule
        && received_bytes as u64 != expected_bytes
    {
        return Err(format!(
            "{label} download has an unexpected size ({received_bytes} bytes, expected {expected_bytes})."
        ));
    }

    Ok(())
}

async fn fetch_stream_bytes<F>(
    req: StreamFetchRequest<'_>,
    on_progress: Option<F>,
) -> Result<Vec<u8>, String>
where
    F: FnMut(u64, Option<u64>),
{
    let mut bytes = Vec::new();
    fetch_stream_with_sink(req, on_progress, StreamSink::Vec(&mut bytes)).await?;
    Ok(bytes)
}

/// Stream chunks up to `max_bytes` into a bounded channel without buffering
/// the entire payload in memory.
pub(crate) async fn fetch_bounded_to_channel_with_proxy<F>(
    url: &str,
    max_bytes: usize,
    timeout: Duration,
    label: &str,
    proxy: Option<&DownloadProxyConfig>,
    on_progress: F,
    tx: tokio::sync::mpsc::Sender<Vec<u8>>,
) -> Result<(), String>
where
    F: FnMut(u64, Option<u64>),
{
    fetch_stream_with_sink(
        StreamFetchRequest {
            url,
            size_rule: StreamSizeRule::Max(max_bytes),
            timeout,
            label,
            headers: &[],
            proxy,
        },
        Some(on_progress),
        StreamSink::Channel(&tx),
    )
    .await
}

/// Fetch `url` into memory while enforcing a hard upper bound of `max_bytes`,
/// optionally routing through the configured download proxy and TLS settings.
pub(crate) async fn fetch_bounded_bytes_with_proxy(
    url: &str,
    max_bytes: usize,
    timeout: Duration,
    label: &str,
    headers: &[(&str, &str)],
    proxy: Option<&DownloadProxyConfig>,
) -> Result<Vec<u8>, String> {
    fetch_stream_bytes::<fn(u64, Option<u64>)>(
        StreamFetchRequest {
            url,
            size_rule: StreamSizeRule::Max(max_bytes),
            timeout,
            label,
            headers,
            proxy,
        },
        None,
    )
    .await
}

/// Fetch `url` into memory while enforcing a hard upper bound of `max_bytes`.
#[cfg(test)]
pub(crate) async fn fetch_bounded_bytes(
    url: &str,
    max_bytes: usize,
    timeout: Duration,
    label: &str,
    headers: &[(&str, &str)],
) -> Result<Vec<u8>, String> {
    fetch_bounded_bytes_with_proxy(url, max_bytes, timeout, label, headers, None).await
}

/// Unified outbound HTTP network settings (download proxy, TLS verification,
/// and URL mirror rewrite rules) shared by app updates, in-app aria2 core
/// downloads, tracker list refreshes, and URL metadata probes.
#[derive(Clone, Debug, Default)]
pub(crate) struct OutboundNetworkConfig {
    pub(crate) proxy: Option<DownloadProxyConfig>,
    pub(crate) mirror_rules: Vec<MirrorRewriteRule>,
}

impl OutboundNetworkConfig {
    /// Resolve `AppSettings` into an [`OutboundNetworkConfig`], querying OS
    /// system proxy settings and manual proxy credentials on a blocking thread.
    pub(crate) async fn resolve_from_settings(settings: AppSettings) -> Result<Self, String> {
        Self::resolve_from_settings_with_password_override(settings, None).await
    }

    /// Resolve `AppSettings` into an [`OutboundNetworkConfig`], optionally
    /// overriding the manual proxy password in memory without touching the
    /// OS credential store.
    pub(crate) async fn resolve_from_settings_with_password_override(
        settings: AppSettings,
        password_override: Option<ProxyPasswordUpdate>,
    ) -> Result<Self, String> {
        let mirror_rules = settings.mirror_rules.rules.clone();
        let proxy = tokio::task::spawn_blocking(move || match password_override {
            None | Some(ProxyPasswordUpdate::Unchanged) => {
                let credential_store = SystemProxyCredentialStore::default();
                super::settings_bridge::resolve_download_proxy_config_with_credentials(
                    &settings,
                    &credential_store,
                )
            }
            Some(ProxyPasswordUpdate::Clear | ProxyPasswordUpdate::Detach) => {
                super::settings_bridge::map_download_proxy_config(&settings, None)
            }
            Some(ProxyPasswordUpdate::Set(password)) => {
                super::settings_bridge::map_download_proxy_config(&settings, Some(password))
            }
        })
        .await
        .map_err(|error| format!("Network configuration task failed: {error}"))??;
        Ok(Self {
            proxy: Some(proxy),
            mirror_rules,
        })
    }

    /// Return candidate URLs for `original`: if an enabled mirror rewrite rule
    /// matches, try the rewritten URL first and fall back to `original`.
    pub(crate) fn candidate_urls(&self, original: &str) -> Vec<String> {
        candidate_urls(original, &self.mirror_rules)
    }
}

pub(crate) fn candidate_urls(original: &str, mirror_rules: &[MirrorRewriteRule]) -> Vec<String> {
    let rewritten = ariadeck_domain::rewrite_uri_with_rules(original, mirror_rules);
    if rewritten.was_rewritten() {
        vec![rewritten.rewritten, rewritten.original]
    } else {
        vec![original.to_owned()]
    }
}

/// Fetch `url` into memory while enforcing a hard upper bound of `max_bytes`,
/// routing through `network` (proxy + mirror rewrite rules with fallback to the
/// original URL on network or validation failure).
pub(crate) async fn fetch_bounded_with_network<T, V>(
    url: &str,
    max_bytes: usize,
    timeout: Duration,
    label: &str,
    headers: &[(&str, &str)],
    network: &OutboundNetworkConfig,
    mut validate: V,
) -> Result<T, String>
where
    V: FnMut(Vec<u8>) -> Result<T, String>,
{
    let candidates = network.candidate_urls(url);
    let mut last_error = None;
    for (idx, candidate) in candidates.iter().enumerate() {
        let fetched = fetch_bounded_bytes_with_proxy(
            candidate,
            max_bytes,
            timeout,
            label,
            headers,
            network.proxy.as_ref(),
        )
        .await;
        match fetched.and_then(&mut validate) {
            Ok(value) => return Ok(value),
            Err(error) => {
                if idx + 1 < candidates.len() {
                    tracing::warn!(
                        %error,
                        label,
                        "mirrored request failed; falling back to original URL"
                    );
                }
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| format!("{label} download failed.")))
}

/// Fetch `url` into memory with an exact expected byte length, optionally
/// routing through the configured download proxy and TLS settings.
pub(crate) async fn fetch_exact_bytes_with_proxy(
    url: &str,
    expected_bytes: u64,
    timeout: Duration,
    label: &str,
    proxy: Option<&DownloadProxyConfig>,
) -> Result<Vec<u8>, String> {
    fetch_stream_bytes::<fn(u64, Option<u64>)>(
        StreamFetchRequest {
            url,
            size_rule: StreamSizeRule::Exact(expected_bytes),
            timeout,
            label,
            headers: &[],
            proxy,
        },
        None,
    )
    .await
}

/// Fetch `url` into memory with an exact expected byte length and validation
/// callback (e.g. pinned SHA-256 verification), routing through `network`
/// (proxy + mirror rewrite rules with automatic fallback to the original URL on
/// network, size, or validation failure).
pub(crate) async fn fetch_exact_with_network<V>(
    url: &str,
    expected_bytes: u64,
    timeout: Duration,
    label: &str,
    network: &OutboundNetworkConfig,
    mut validate: V,
) -> Result<Vec<u8>, String>
where
    V: FnMut(&[u8]) -> Result<(), String>,
{
    let candidates = network.candidate_urls(url);
    let mut last_error = None;
    for (idx, candidate) in candidates.iter().enumerate() {
        let fetched = fetch_exact_bytes_with_proxy(
            candidate,
            expected_bytes,
            timeout,
            label,
            network.proxy.as_ref(),
        )
        .await;
        match fetched.and_then(|bytes| {
            validate(&bytes)?;
            Ok(bytes)
        }) {
            Ok(bytes) => return Ok(bytes),
            Err(error) => {
                if idx + 1 < candidates.len() {
                    tracing::warn!(
                        %error,
                        label,
                        "mirrored exact download or verification failed; falling back to original URL"
                    );
                }
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| format!("{label} download failed.")))
}

/// Fetch `url` into memory, rejecting early if the response exceeds or differs
/// from `expected_bytes` even when `Content-Length` is omitted (chunked).
#[cfg(test)]
pub(crate) async fn fetch_exact_bytes(
    url: &str,
    expected_bytes: u64,
    timeout: Duration,
    label: &str,
) -> Result<Vec<u8>, String> {
    fetch_exact_bytes_with_proxy(url, expected_bytes, timeout, label, None).await
}

/// Metadata resolved by a lightweight pre-add / relink HTTP probe.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct UrlProbeResult {
    pub(crate) final_url: String,
    pub(crate) file_name: Option<String>,
    pub(crate) total_bytes: Option<u64>,
    pub(crate) etag: Option<String>,
    pub(crate) accept_ranges: bool,
    pub(crate) status_code: u16,
}

fn normalize_reqwest_proxy_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(parsed) = reqwest::Url::parse(trimmed) {
        if parsed.scheme() == "https" {
            let host = parsed.host_str().unwrap_or("");
            if !host.is_empty() {
                let port = parsed
                    .port_or_known_default()
                    .map(|p| format!(":{p}"))
                    .unwrap_or_default();
                return format!("http://{host}{port}");
            }
        }
        return trimmed.to_owned();
    }
    if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("http://{trimmed}")
    }
}

pub(crate) fn build_http_client(
    label: &str,
    proxy: Option<&DownloadProxyConfig>,
) -> Result<reqwest::Client, String> {
    let Some(proxy) = proxy else {
        return shared_direct_http_client(label).cloned();
    };
    if proxy.mode == DownloadProxyMode::Disabled {
        if proxy.check_certificate {
            return shared_direct_http_client(label).cloned();
        }
        ensure_rustls_provider();
        return reqwest::Client::builder()
            .no_proxy()
            .redirect(redirect_policy())
            .user_agent(USER_AGENT)
            .danger_accept_invalid_certs(true)
            .build()
            .map_err(|error| format!("Could not initialize {label} HTTP client: {error}"));
    }

    ensure_rustls_provider();
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .redirect(redirect_policy())
        .user_agent(USER_AGENT);
    if !proxy.check_certificate {
        builder = builder.danger_accept_invalid_certs(true);
    }

    let no_proxy = (!proxy.no_proxy.is_empty())
        .then(|| reqwest::NoProxy::from_string(&proxy.no_proxy.join(",")))
        .flatten();
    let apply_auth = |mut req_proxy: reqwest::Proxy| -> reqwest::Proxy {
        if let Some(user) = proxy.username.as_deref().filter(|u| !u.is_empty()) {
            let pass = proxy
                .password
                .as_ref()
                .map(ExposeSecret::expose_secret)
                .unwrap_or("");
            req_proxy = req_proxy.basic_auth(user, pass);
        }
        if let Some(ref bypass) = no_proxy {
            req_proxy = req_proxy.no_proxy(Some(bypass.clone()));
        }
        req_proxy
    };

    let effective_http = proxy
        .http_proxy
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .or_else(|| {
            proxy
                .all_proxy
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
        });
    let effective_https = proxy
        .https_proxy
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .or_else(|| {
            proxy
                .all_proxy
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
        });

    let mut configured = false;
    match (effective_http, effective_https) {
        (Some(http), Some(https)) if http == https => {
            let normalized = normalize_reqwest_proxy_url(http);
            let p =
                reqwest::Proxy::all(&normalized).map_err(|e| format!("Invalid proxy URL: {e}"))?;
            builder = builder.proxy(apply_auth(p));
            configured = true;
        }
        (http, https) => {
            if let Some(http) = http {
                let normalized = normalize_reqwest_proxy_url(http);
                let p = reqwest::Proxy::http(&normalized)
                    .map_err(|e| format!("Invalid HTTP proxy URL: {e}"))?;
                builder = builder.proxy(apply_auth(p));
                configured = true;
            }
            if let Some(https) = https {
                let normalized = normalize_reqwest_proxy_url(https);
                let p = reqwest::Proxy::https(&normalized)
                    .map_err(|e| format!("Invalid HTTPS proxy URL: {e}"))?;
                builder = builder.proxy(apply_auth(p));
                configured = true;
            }
        }
    }
    if !configured && proxy.check_certificate {
        return shared_direct_http_client(label).cloned();
    }
    builder
        .build()
        .map_err(|error| format!("Could not initialize {label} HTTP client: {error}"))
}

/// Probe an HTTP(S) URL with `HEAD` (falling back to `GET` + `Range: bytes=0-0`
/// when servers reject `HEAD` or omit filename/size) to discover final URL,
/// sanitized filename, total byte size, and ETag.
pub(crate) async fn probe_download_url(
    url: &str,
    headers: &[(String, String)],
    proxy: Option<&DownloadProxyConfig>,
    timeout: Duration,
) -> Result<UrlProbeResult, String> {
    let parsed =
        reqwest::Url::parse(url.trim()).map_err(|error| format!("Invalid URL: {error}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!(
            "HTTP probe supports only http:// and https:// URLs (got {}).",
            parsed.scheme()
        ));
    }
    let client = build_http_client("probe", proxy)?;
    let send = |method: reqwest::Method, range_zero: bool| {
        let mut req = client.request(method, parsed.clone()).timeout(timeout);
        for (name, value) in headers {
            if name.eq_ignore_ascii_case("cookie") || name.eq_ignore_ascii_case("authorization") {
                continue;
            }
            req = req.header(name.as_str(), value.as_str());
        }
        if range_zero {
            req = req.header(reqwest::header::RANGE, "bytes=0-0");
        }
        req.send()
    };

    let head_resp = send(reqwest::Method::HEAD, false)
        .await
        .map_err(|error| format!("Probe request failed: {error}"))?;
    let head_status = head_resp.status();
    let head_result = extract_probe_from_response(&head_resp);

    let needs_range_fallback = matches!(head_status.as_u16(), 403 | 405 | 501)
        || (head_status.is_success()
            && head_result.file_name.is_none()
            && head_result.total_bytes.is_none());

    if !needs_range_fallback {
        if !head_status.is_success() {
            return Err(format!("Probe returned HTTP {head_status}."));
        }
        return Ok(finalize_probe(head_result));
    }

    let range_resp = match send(reqwest::Method::GET, true).await {
        Ok(resp) => resp,
        Err(_) if head_status.is_success() => return Ok(finalize_probe(head_result)),
        Err(error) => return Err(format!("Probe request failed: {error}")),
    };
    let range_status = range_resp.status();
    if !range_status.is_success() {
        if head_status.is_success() {
            return Ok(finalize_probe(head_result));
        }
        return Err(format!("Probe returned HTTP {range_status}."));
    }
    Ok(finalize_probe(extract_probe_from_response(&range_resp)))
}

fn extract_probe_from_response(response: &reqwest::Response) -> UrlProbeResult {
    let status = response.status();
    let status_code = status.as_u16();
    let final_url = response.url().to_string();
    let headers = response.headers();

    let disposition_name = headers
        .get(reqwest::header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_disposition_filename);

    let total_bytes = if status == reqwest::StatusCode::PARTIAL_CONTENT {
        headers
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range_total)
    } else {
        response.content_length()
    };

    let etag = headers
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let accept_ranges = status == reqwest::StatusCode::PARTIAL_CONTENT
        || headers
            .get(reqwest::header::ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("bytes"));

    UrlProbeResult {
        final_url,
        file_name: disposition_name,
        total_bytes,
        etag,
        accept_ranges,
        status_code,
    }
}

fn finalize_probe(mut result: UrlProbeResult) -> UrlProbeResult {
    if result.file_name.is_none() {
        result.file_name = ariadeck_domain::filename_hint_from_source(&result.final_url)
            .and_then(|name| sanitize_probe_filename(&name));
    }
    result
}

fn parse_content_range_total(value: &str) -> Option<u64> {
    let (_, total) = value.trim().rsplit_once('/')?;
    let total = total.trim();
    if total == "*" {
        return None;
    }
    total.parse::<u64>().ok()
}

fn parse_content_disposition_filename(header: &str) -> Option<String> {
    // Prefer RFC 5987 `filename*=` over `filename=`.
    let mut plain_candidate = None;
    for part in header.split(';') {
        let part = part.trim();
        let Some((key, val)) = part.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let val = val.trim().trim_matches('"');
        if key == "filename*" {
            let encoded = val.split_once("''").map(|(_, rest)| rest).unwrap_or(val);
            let decoded = percent_decode_utf8(encoded);
            if let Some(safe) = sanitize_probe_filename(&decoded) {
                return Some(safe);
            }
        } else if key == "filename" && plain_candidate.is_none() {
            plain_candidate = sanitize_probe_filename(val);
        }
    }
    plain_candidate
}

fn sanitize_probe_filename(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let name = Path::new(trimmed)
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::trim)?;
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    Some(name.to_owned())
}

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&input[i + 1..i + 3], 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        net::TcpListener,
    };

    async fn serve_chunked(chunks: Vec<Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut req_buf = [0u8; 1024];
                let _ = stream.read(&mut req_buf).await;
                let header =
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
                if stream.write_all(header).await.is_err() {
                    return;
                }
                for chunk in chunks {
                    let prefix = format!("{:x}\r\n", chunk.len());
                    if stream.write_all(prefix.as_bytes()).await.is_err() {
                        return;
                    }
                    if stream.write_all(&chunk).await.is_err() {
                        return;
                    }
                    if stream.write_all(b"\r\n").await.is_err() {
                        return;
                    }
                }
                let _ = stream.write_all(b"0\r\n\r\n").await;
            }
        });
        format!("http://{addr}/payload")
    }

    async fn serve_redirect_loop(hops: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        tokio::spawn(async move {
            for hop in 0..=hops {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut req_buf = [0u8; 1024];
                let _ = stream.read(&mut req_buf).await;
                let next = hop + 1;
                let response = format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://{addr}/hop-{next}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        format!("http://{addr}/hop-0")
    }

    #[test]
    fn redirect_downgrade_check_rejects_https_to_http_and_allows_https_to_https() {
        assert!(is_https_to_http_downgrade(&["https"], "http"));
        assert!(is_https_to_http_downgrade(&["http", "https"], "http"));
        assert!(!is_https_to_http_downgrade(&["https"], "https"));
        assert!(!is_https_to_http_downgrade(&["http"], "https"));
        assert!(!is_https_to_http_downgrade(&["http"], "http"));
    }

    #[tokio::test]
    async fn fetch_bounded_bytes_enforces_redirect_hop_limit() {
        let url = serve_redirect_loop(MAX_REDIRECT_HOPS + 2).await;
        let err = fetch_bounded_bytes(&url, 1024, Duration::from_secs(5), "Redirect", &[])
            .await
            .expect_err("excessive redirects must fail");
        assert!(
            err.contains("too many redirects") || err.contains("download failed"),
            "unexpected redirect error: {err}"
        );
    }

    #[tokio::test]
    async fn fetch_bounded_bytes_rejects_oversized_chunked_response() {
        let url = serve_chunked(vec![vec![b'a'; 64], vec![b'b'; 64]]).await;
        let err = fetch_bounded_bytes(&url, 100, Duration::from_secs(5), "Test", &[])
            .await
            .expect_err("oversized chunked body must fail");
        assert!(err.contains("too large"), "unexpected error: {err}");
    }

    #[tokio::test]
    async fn fetch_exact_bytes_rejects_oversized_chunked_response() {
        let url = serve_chunked(vec![vec![b'x'; 32], vec![b'y'; 32]]).await;
        let err = fetch_exact_bytes(&url, 40, Duration::from_secs(5), "Archive")
            .await
            .expect_err("oversized chunked exact fetch must fail");
        assert!(err.contains("unexpected size"), "unexpected error: {err}");
    }

    #[tokio::test]
    async fn fetch_exact_bytes_accepts_exact_chunked_response() {
        let url = serve_chunked(vec![b"hello ".to_vec(), b"world".to_vec()]).await;
        let bytes = fetch_exact_bytes(&url, 11, Duration::from_secs(5), "Archive")
            .await
            .expect("exact chunked response should succeed");
        assert_eq!(bytes, b"hello world");
    }

    #[tokio::test]
    async fn probe_download_url_falls_back_from_405_to_range_get_and_parses_rfc5987() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        tokio::spawn(async move {
            for _ in 0..2 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let resp = if req.starts_with("HEAD ") {
                    "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_owned()
                } else {
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/4096\r\nContent-Length: 1\r\nContent-Disposition: attachment; filename=\"fallback.bin\"; filename*=UTF-8''release%20pack.zip\r\nETag: \"v1\"\r\nConnection: close\r\n\r\nx"
                        .to_owned()
                };
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let res = probe_download_url(
            &format!("http://{addr}/download.aspx?id=42"),
            &[("Referer".into(), "https://example.test/".into())],
            None,
            Duration::from_secs(5),
        )
        .await
        .expect("probe should succeed via range fallback");
        assert_eq!(res.file_name.as_deref(), Some("release pack.zip"));
        assert_eq!(res.total_bytes, Some(4096));
        assert_eq!(res.etag.as_deref(), Some("\"v1\""));
        assert!(res.accept_ranges);
    }

    #[tokio::test]
    async fn probe_download_url_ignores_proxy_fields_when_mode_is_disabled() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
            let resp = "HTTP/1.1 200 OK\r\nETag: \"direct\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(resp.as_bytes()).await;
        });

        let disabled_proxy = DownloadProxyConfig {
            mode: DownloadProxyMode::Disabled,
            all_proxy: Some("http://127.0.0.1:1".into()),
            ..DownloadProxyConfig::default()
        };
        let res = probe_download_url(
            &format!("http://{addr}/direct.bin"),
            &[],
            Some(&disabled_proxy),
            Duration::from_secs(5),
        )
        .await
        .expect("disabled proxy mode must bypass configured proxy and connect directly");
        assert_eq!(res.status_code, 200);
        assert_eq!(res.file_name.as_deref(), Some("direct.bin"));
        assert_eq!(res.etag.as_deref(), Some("\"direct\""));
    }

    #[tokio::test]
    async fn fetch_bounded_bytes_with_proxy_routes_bare_hostport_with_basic_auth_and_prefers_http_slot()
     {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback proxy");
        let addr = listener.local_addr().expect("proxy addr");
        let captured = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let captured_server = std::sync::Arc::clone(&captured);
        tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            *captured_server.lock().expect("lock") =
                String::from_utf8_lossy(&buf[..n]).into_owned();
            let resp = "HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\nvia-proxy";
            let _ = stream.write_all(resp.as_bytes()).await;
        });

        let proxy = DownloadProxyConfig {
            mode: DownloadProxyMode::Manual,
            // Simulate Windows registry dual layout where `all_proxy` is socks5 but `http_proxy` is HTTP.
            all_proxy: Some("socks5://127.0.0.1:1".into()),
            http_proxy: Some(format!("127.0.0.1:{}", addr.port())),
            username: Some("alice".into()),
            password: Some(secrecy::SecretString::from("s3cr3t")),
            check_certificate: true,
            ..DownloadProxyConfig::default()
        };
        let bytes = fetch_bounded_bytes_with_proxy(
            "http://example.invalid/updater.json",
            1024,
            Duration::from_secs(5),
            "ProxyTest",
            &[("Accept", "application/json")],
            Some(&proxy),
        )
        .await
        .expect("fetch via manual proxy must succeed");
        assert_eq!(bytes, b"via-proxy");

        let req = captured.lock().expect("lock").clone();
        assert!(
            req.starts_with("GET http://example.invalid/updater.json HTTP/1.1"),
            "proxy request must carry full target URL, got: {req}"
        );
        let expected_auth = format!(
            "proxy-authorization: Basic {}",
            data_encoding::BASE64.encode(b"alice:s3cr3t")
        );
        assert!(
            req.to_ascii_lowercase()
                .contains(&expected_auth.to_ascii_lowercase()),
            "proxy request must include Basic Proxy-Authorization header, got: {req}"
        );
    }

    #[tokio::test]
    async fn fetch_bounded_bytes_with_proxy_respects_no_proxy_bypass() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind direct loopback");
        let addr = listener.local_addr().expect("direct addr");
        tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
            let resp = "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\ndirect";
            let _ = stream.write_all(resp.as_bytes()).await;
        });

        let proxy = DownloadProxyConfig {
            mode: DownloadProxyMode::Manual,
            all_proxy: Some("http://127.0.0.1:1".into()),
            no_proxy: vec!["127.0.0.1".into()],
            check_certificate: true,
            ..DownloadProxyConfig::default()
        };
        let bytes = fetch_bounded_bytes_with_proxy(
            &format!("http://{addr}/bypass"),
            1024,
            Duration::from_secs(5),
            "BypassTest",
            &[],
            Some(&proxy),
        )
        .await
        .expect("no_proxy host must bypass unreachable proxy");
        assert_eq!(bytes, b"direct");
    }

    #[test]
    fn normalize_reqwest_proxy_url_rewrites_https_and_preserves_socks() {
        assert_eq!(
            normalize_reqwest_proxy_url("https://127.0.0.1:7890"),
            "http://127.0.0.1:7890"
        );
        assert_eq!(
            normalize_reqwest_proxy_url("127.0.0.1:7890"),
            "http://127.0.0.1:7890"
        );
        assert_eq!(
            normalize_reqwest_proxy_url("socks5://127.0.0.1:7891"),
            "socks5://127.0.0.1:7891"
        );
        assert_eq!(
            normalize_reqwest_proxy_url("socks4://127.0.0.1:1080"),
            "socks4://127.0.0.1:1080"
        );
    }

    #[test]
    fn build_http_client_accepts_socks5_and_https_manual_proxies() {
        let socks_proxy = DownloadProxyConfig {
            mode: DownloadProxyMode::Manual,
            all_proxy: Some("socks5://127.0.0.1:1080".into()),
            check_certificate: true,
            ..DownloadProxyConfig::default()
        };
        build_http_client("SocksTest", Some(&socks_proxy))
            .expect("reqwest with socks feature must build socks5 client");

        let https_proxy = DownloadProxyConfig {
            mode: DownloadProxyMode::Manual,
            all_proxy: Some("https://127.0.0.1:7890".into()),
            check_certificate: true,
            ..DownloadProxyConfig::default()
        };
        build_http_client("HttpsProxyTest", Some(&https_proxy))
            .expect("normalized https proxy URL must build client");
    }
}
