//! Multi-platform update discovery and installer verification.

use std::{
    collections::HashMap,
    env,
    io::{BufWriter, Write as _},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use ariadeck_application::DownloadProxyConfig;
use ariadeck_domain::MirrorRewriteRule;
use ariadeck_settings::{AppSettings, SystemProxyCredentialStore};
use gpui::{Context, Window};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use super::DesktopRoot;

const UPDATER_MANIFEST_URL: &str =
    "https://github.com/AirSodaz/AriaDeck/releases/latest/download/updater.json";
const RELEASE_API: &str = "https://api.github.com/repos/AirSodaz/AriaDeck/releases/latest";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_METADATA_BYTES: usize = 2 * 1024 * 1024;
const MAX_CHECKSUM_BYTES: usize = 1024 * 1024;
const MAX_SIGNATURE_BYTES: usize = 16 * 1024;
const MAX_INSTALLER_BYTES: usize = 512 * 1024 * 1024;
const UPDATE_PUBLIC_KEY: Option<&str> = option_env!("ARIADECK_UPDATE_PUBLIC_KEY");

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(crate) struct ManifestPlatform {
    pub(crate) signature: String,
    pub(crate) url: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(crate) struct UpdaterManifest {
    pub(crate) version: String,
    #[serde(default)]
    pub(crate) notes: String,
    #[serde(default)]
    pub(crate) pub_date: Option<String>,
    #[serde(default)]
    pub(crate) platforms: HashMap<String, ManifestPlatform>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(crate) struct ReleaseAsset {
    pub(crate) name: String,
    pub(crate) browser_download_url: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(crate) struct ReleaseInfo {
    pub(crate) tag_name: String,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) body: String,
    pub(crate) html_url: String,
    #[serde(default)]
    pub(crate) assets: Vec<ReleaseAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UpdateOffer {
    pub(crate) version: String,
    pub(crate) title: String,
    pub(crate) notes: String,
    pub(crate) release_url: String,
    pub(crate) package_url: Option<String>,
    pub(crate) signature_data: Option<String>,
    pub(crate) signature_url: Option<String>,
    pub(crate) checksums_url: Option<String>,
}

pub(crate) fn target_platform_key(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("windows", "x86_64") => Some("windows-x86_64"),
        ("windows", "aarch64") => Some("windows-aarch64"),
        ("macos", "aarch64") => Some("darwin-aarch64"),
        ("macos", "x86_64") => Some("darwin-x86_64"),
        ("linux", "x86_64") => Some("linux-x86_64"),
        _ => None,
    }
}

pub(crate) fn supports_updates(os: &str, arch: &str, channel: Option<&str>) -> bool {
    target_platform_key(os, arch).is_some() && channel == Some("release")
}

pub(crate) fn parse_updater_manifest(
    current_version: &str,
    os: &str,
    arch: &str,
    manifest: UpdaterManifest,
) -> Result<Option<UpdateOffer>, String> {
    let current = Version::parse(current_version)
        .map_err(|error| format!("Current app version is invalid: {error}"))?;
    let version = manifest
        .version
        .strip_prefix('v')
        .unwrap_or(&manifest.version);
    let latest = Version::parse(version)
        .map_err(|_| format!("Release tag is not a valid version: {}", manifest.version))?;
    if latest <= current {
        return Ok(None);
    }
    let release_url = format!("https://github.com/AirSodaz/AriaDeck/releases/tag/v{latest}");
    let release_url = validated_github_url(&release_url)?;

    let platform_key = target_platform_key(os, arch);
    let platform = platform_key.and_then(|key| manifest.platforms.get(key));

    let package_url = platform.map(|p| validated_github_url(&p.url)).transpose()?;
    let signature_data = platform.map(|p| p.signature.clone());

    Ok(Some(UpdateOffer {
        version: latest.to_string(),
        title: format!("AriaDeck {latest}"),
        notes: manifest.notes,
        release_url,
        package_url,
        signature_data,
        signature_url: None,
        checksums_url: None,
    }))
}

pub(crate) fn parse_github_release_offer(
    current_version: &str,
    os: &str,
    arch: &str,
    release: ReleaseInfo,
) -> Result<Option<UpdateOffer>, String> {
    let current = Version::parse(current_version)
        .map_err(|error| format!("Current app version is invalid: {error}"))?;
    let version = release
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&release.tag_name);
    let latest = Version::parse(version)
        .map_err(|_| format!("Release tag is not a valid version: {}", release.tag_name))?;
    let release_url = validated_github_url(&release.html_url)?;
    if latest <= current {
        return Ok(None);
    }

    let target_key = target_platform_key(os, arch);
    let package_asset = target_key.and_then(|key| match key {
        "windows-x86_64" => release
            .assets
            .iter()
            .find(|asset| asset.name.ends_with("x64-setup.exe")),
        "windows-aarch64" => release
            .assets
            .iter()
            .find(|asset| asset.name.ends_with("arm64-setup.exe")),
        "darwin-aarch64" => release
            .assets
            .iter()
            .find(|asset| asset.name.ends_with("aarch64.app.tar.gz")),
        "darwin-x86_64" => release
            .assets
            .iter()
            .find(|asset| asset.name.ends_with("x64.app.tar.gz")),
        "linux-x86_64" => release
            .assets
            .iter()
            .find(|asset| asset.name.ends_with("amd64.AppImage")),
        _ => None,
    });

    let signature_asset = package_asset.and_then(|package| {
        let sig_name = format!("{}.sig", package.name);
        let minisig_name = format!("{}.minisig", package.name);
        release
            .assets
            .iter()
            .find(|asset| asset.name == sig_name || asset.name == minisig_name)
    });

    let checksums = release
        .assets
        .iter()
        .find(|asset| asset.name == "SHA256SUMS.txt");

    Ok(Some(UpdateOffer {
        version: latest.to_string(),
        title: if release.name.trim().is_empty() {
            format!("AriaDeck {latest}")
        } else {
            release.name
        },
        notes: release.body,
        release_url,
        package_url: package_asset
            .map(|asset| validated_github_url(&asset.browser_download_url))
            .transpose()?,
        signature_data: None,
        signature_url: signature_asset
            .map(|asset| validated_github_url(&asset.browser_download_url))
            .transpose()?,
        checksums_url: checksums
            .map(|asset| validated_github_url(&asset.browser_download_url))
            .transpose()?,
    }))
}

#[cfg(test)]
pub(crate) fn parse_update_offer(
    current_version: &str,
    release: ReleaseInfo,
) -> Result<Option<UpdateOffer>, String> {
    parse_github_release_offer(current_version, "windows", "x86_64", release)
}

fn validated_github_url(value: &str) -> Result<String, String> {
    let url = url::Url::parse(value).map_err(|_| "Release contains an invalid URL.".to_owned())?;
    if url.scheme() != "https"
        || !matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "objects.githubusercontent.com"
                    | "release-assets.githubusercontent.com"
            )
        )
    {
        return Err("Release contains a URL outside GitHub's HTTPS domains.".into());
    }
    Ok(url.to_string())
}

#[derive(Clone, Debug, Default)]
pub(crate) struct UpdateNetworkConfig {
    pub(crate) proxy: Option<DownloadProxyConfig>,
    pub(crate) mirror_rules: Vec<MirrorRewriteRule>,
}

async fn resolve_update_network_config(
    settings: AppSettings,
) -> Result<UpdateNetworkConfig, String> {
    let mirror_rules = settings.mirror_rules.rules.clone();
    let proxy = tokio::task::spawn_blocking(move || {
        let credential_store = SystemProxyCredentialStore::default();
        super::settings_bridge::resolve_download_proxy_config_with_credentials(
            &settings,
            &credential_store,
        )
    })
    .await
    .map_err(|error| format!("Update network configuration task failed: {error}"))??;
    Ok(UpdateNetworkConfig {
        proxy: Some(proxy),
        mirror_rules,
    })
}

pub(crate) fn candidate_urls(original: &str, mirror_rules: &[MirrorRewriteRule]) -> Vec<String> {
    let rewritten = ariadeck_domain::rewrite_uri_with_rules(original, mirror_rules);
    if rewritten.was_rewritten() {
        vec![rewritten.rewritten, rewritten.original]
    } else {
        vec![original.to_owned()]
    }
}

pub(crate) async fn check_latest_release(
    current_version: &str,
    os: &str,
    arch: &str,
    network: &UpdateNetworkConfig,
) -> Result<Option<UpdateOffer>, String> {
    match fetch_and_parse_manifest(network).await {
        Ok(manifest) => parse_updater_manifest(current_version, os, arch, manifest),
        Err(manifest_err) => {
            tracing::info!(
                %manifest_err,
                "could not fetch updater manifest, falling back to GitHub releases API"
            );
            let release = fetch_and_parse_release_api(network).await?;
            parse_github_release_offer(current_version, os, arch, release)
        }
    }
}

async fn fetch_and_parse_manifest(
    network: &UpdateNetworkConfig,
) -> Result<UpdaterManifest, String> {
    fetch_and_validate_candidates(
        UPDATER_MANIFEST_URL,
        MAX_METADATA_BYTES,
        "Update manifest",
        &[("Accept", "application/json")],
        network,
        |bytes| {
            serde_json::from_slice::<UpdaterManifest>(&bytes)
                .map_err(|error| format!("Update manifest is invalid: {error}"))
        },
    )
    .await
}

async fn fetch_and_parse_release_api(network: &UpdateNetworkConfig) -> Result<ReleaseInfo, String> {
    fetch_and_validate_candidates(
        RELEASE_API,
        MAX_METADATA_BYTES,
        "Update metadata",
        &[("Accept", "application/vnd.github+json")],
        network,
        |bytes| {
            serde_json::from_slice::<ReleaseInfo>(&bytes)
                .map_err(|error| format!("Update metadata is invalid: {error}"))
        },
    )
    .await
}

async fn fetch_and_validate_candidates<T, V>(
    url: &str,
    limit: usize,
    label: &str,
    headers: &[(&str, &str)],
    network: &UpdateNetworkConfig,
    mut validate: V,
) -> Result<T, String>
where
    V: FnMut(Vec<u8>) -> Result<T, String>,
{
    let candidates = candidate_urls(url, &network.mirror_rules);
    let mut last_error = None;
    for (idx, candidate) in candidates.iter().enumerate() {
        let fetched = super::http::fetch_bounded_bytes_with_proxy(
            candidate,
            limit,
            REQUEST_TIMEOUT,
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
                        "mirrored update request failed; falling back to original GitHub URL"
                    );
                }
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| format!("{label} download failed.")))
}

async fn fetch_bounded(
    url: &str,
    limit: usize,
    label: &str,
    headers: &[(&str, &str)],
    network: &UpdateNetworkConfig,
) -> Result<Vec<u8>, String> {
    fetch_and_validate_candidates(url, limit, label, headers, network, Ok).await
}

async fn stream_download_and_verify_once<F>(
    candidate_url: &str,
    public_key: &str,
    signature_bytes: Vec<u8>,
    update_dir: &Path,
    proxy: Option<&DownloadProxyConfig>,
    on_progress: F,
) -> Result<(tempfile::NamedTempFile, String), String>
where
    F: FnMut(u64, Option<u64>),
{
    let update_dir_for_worker = update_dir.to_path_buf();
    let public_key_owned = public_key.to_owned();
    let (tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(16);
    let download_completed = Arc::new(AtomicBool::new(false));
    let completed_for_worker = Arc::clone(&download_completed);

    let verify_task = tokio::task::spawn_blocking(move || {
        prepare_update_dir(&update_dir_for_worker).map_err(StreamVerifyError::Other)?;
        stream_verify_to_tempfile_with_key(
            &public_key_owned,
            &signature_bytes,
            &update_dir_for_worker,
            rx,
            &completed_for_worker,
        )
    });

    let download_fut = async {
        let outcome = super::http::fetch_bounded_to_channel_with_proxy(
            candidate_url,
            MAX_INSTALLER_BYTES,
            Duration::from_secs(300),
            "Package",
            proxy,
            on_progress,
            tx,
        )
        .await;
        if outcome.is_ok() {
            download_completed.store(true, Ordering::Release);
        }
        outcome
    };

    let (download_res, verify_res) = tokio::join!(download_fut, verify_task);
    let verify_res =
        verify_res.map_err(|error| format!("Update verification task failed: {error}"));
    match (download_res, verify_res) {
        (Ok(()), Ok(Ok(verified))) => Ok(verified),
        (Err(download_err), Ok(Err(StreamVerifyError::Interrupted)) | Ok(Ok(_))) => {
            Err(download_err)
        }
        (_, Ok(Err(error))) => Err(error.into_message()),
        (_, Err(join_err)) => Err(join_err),
    }
}

async fn download_and_verify_candidates<F>(
    package_url: &str,
    public_key: &str,
    signature_bytes: &[u8],
    update_dir: &Path,
    network: &UpdateNetworkConfig,
    mut on_progress: F,
) -> Result<(tempfile::NamedTempFile, String), String>
where
    F: FnMut(u64, Option<u64>),
{
    let candidates = candidate_urls(package_url, &network.mirror_rules);
    let mut last_error = None;
    for (idx, candidate) in candidates.iter().enumerate() {
        if idx > 0 {
            on_progress(0, None);
        }
        match stream_download_and_verify_once(
            candidate,
            public_key,
            signature_bytes.to_vec(),
            update_dir,
            network.proxy.as_ref(),
            &mut on_progress,
        )
        .await
        {
            Ok(verified) => return Ok(verified),
            Err(error) => {
                if idx + 1 < candidates.len() {
                    tracing::warn!(
                        %error,
                        "mirrored update package download or verification failed; falling back to original GitHub URL"
                    );
                }
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| "Package download failed.".to_owned()))
}

pub(crate) async fn download_verified_package_to_dir<F>(
    offer: &UpdateOffer,
    update_dir: &Path,
    os: &str,
    arch: &str,
    network: &UpdateNetworkConfig,
    on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(u64, Option<u64>),
{
    let package_url = offer
        .package_url
        .as_deref()
        .ok_or_else(|| "This release has no download package for your platform.".to_owned())?;
    let public_key = UPDATE_PUBLIC_KEY
        .ok_or_else(|| "This build has no trusted update signing key.".to_owned())?;

    let signature_bytes = if let Some(sig_data) = &offer.signature_data {
        let bytes = sig_data.as_bytes().to_vec();
        // Fail fast on bad key/signature before streaming an installer payload.
        let _ = decode_minisign_inputs(public_key, &bytes)?;
        bytes
    } else if let Some(sig_url) = &offer.signature_url {
        fetch_and_validate_candidates(
            sig_url,
            MAX_SIGNATURE_BYTES,
            "Package signature",
            &[],
            network,
            |bytes| {
                let _ = decode_minisign_inputs(public_key, &bytes)?;
                Ok(bytes)
            },
        )
        .await?
    } else {
        return Err("This release has no package signature.".to_owned());
    };

    let version = offer.version.clone();
    let os_owned = os.to_owned();
    let arch_owned = arch.to_owned();

    let (temp_file, actual_sha256_hex) = download_and_verify_candidates(
        package_url,
        public_key,
        &signature_bytes,
        update_dir,
        network,
        on_progress,
    )
    .await?;

    if let Some(checksums_url) = &offer.checksums_url {
        let package_name = url::Url::parse(package_url)
            .ok()
            .and_then(|url| url.path_segments()?.next_back().map(str::to_owned));
        let checksums_bytes = fetch_bounded(
            checksums_url,
            MAX_CHECKSUM_BYTES,
            "Checksum file",
            &[],
            network,
        )
        .await;
        match (package_name, checksums_bytes) {
            (Some(name), Ok(checksums_bytes)) => {
                verify_sha256sum_hex(&checksums_bytes, &name, &actual_sha256_hex)?;
            }
            (_, Err(error)) => {
                tracing::warn!(%error, "optional SHA256SUMS fetch failed; relying on Minisign verification");
            }
            _ => {}
        }
    }

    let dest_path = package_destination_path(update_dir, &version, &os_owned, &arch_owned);
    tokio::task::spawn_blocking(move || {
        temp_file
            .persist(&dest_path)
            .map(|_| dest_path)
            .map_err(|error| format!("Could not save the verified package: {}", error.error))
    })
    .await
    .map_err(|error| format!("Package save task failed: {error}"))?
}

#[derive(Debug)]
enum StreamVerifyError {
    Interrupted,
    Other(String),
}

impl StreamVerifyError {
    fn into_message(self) -> String {
        match self {
            Self::Interrupted => "Package download was interrupted before completion.".to_owned(),
            Self::Other(msg) => msg,
        }
    }
}

fn stream_verify_to_tempfile_with_key(
    public_key: &str,
    signature_bytes: &[u8],
    update_dir: &Path,
    mut rx: tokio::sync::mpsc::Receiver<Vec<u8>>,
    download_completed: &AtomicBool,
) -> Result<(tempfile::NamedTempFile, String), StreamVerifyError> {
    let (public_key, signature) =
        decode_minisign_inputs(public_key, signature_bytes).map_err(StreamVerifyError::Other)?;
    let mut verifier = match public_key.verify_stream(&signature) {
        Ok(verifier) => Some(verifier),
        Err(minisign_verify::Error::UnsupportedLegacyMode) => None,
        Err(_) => {
            return Err(StreamVerifyError::Other(
                "Package signature verification failed.".to_owned(),
            ));
        }
    };

    let mut temp_file = tempfile::Builder::new()
        .prefix(".AriaDeck-update-")
        .suffix(".tmp")
        .tempfile_in(update_dir)
        .map_err(|error| {
            StreamVerifyError::Other(format!("Could not prepare update temp file: {error}"))
        })?;

    let mut hasher = Sha256::new();
    {
        let mut writer = BufWriter::new(temp_file.as_file_mut());
        while let Some(chunk) = rx.blocking_recv() {
            writer.write_all(&chunk).map_err(|error| {
                StreamVerifyError::Other(format!("Could not write the downloaded package: {error}"))
            })?;
            hasher.update(&chunk);
            if let Some(stream_verifier) = verifier.as_mut() {
                stream_verifier.update(&chunk);
            }
        }
        writer.flush().map_err(|error| {
            StreamVerifyError::Other(format!("Could not flush the downloaded package: {error}"))
        })?;
    }
    temp_file.as_file().sync_all().map_err(|error| {
        StreamVerifyError::Other(format!("Could not sync the downloaded package: {error}"))
    })?;

    if !download_completed.load(Ordering::Acquire) {
        return Err(StreamVerifyError::Interrupted);
    }

    if let Some(mut stream_verifier) = verifier {
        stream_verifier.finalize().map_err(|_| {
            StreamVerifyError::Other("Package signature verification failed.".to_owned())
        })?;
    } else {
        // Legacy non-prehashed signatures require reading from disk after EOF.
        let legacy_bytes = std::fs::read(temp_file.path()).map_err(|error| {
            StreamVerifyError::Other(format!(
                "Could not read the downloaded package for signature verification: {error}"
            ))
        })?;
        public_key
            .verify(&legacy_bytes, &signature, true)
            .map_err(|_| {
                StreamVerifyError::Other("Package signature verification failed.".to_owned())
            })?;
    }

    let actual_hex = sha256_bytes_hex(&hasher.finalize());
    Ok((temp_file, actual_hex))
}

#[cfg(test)]
fn verify_minisign(signature: &[u8], bytes: &[u8]) -> Result<(), String> {
    let public_key = UPDATE_PUBLIC_KEY
        .ok_or_else(|| "This build has no trusted update signing key.".to_owned())?;
    verify_minisign_with_key(public_key, signature, bytes)
}

#[cfg(test)]
fn verify_minisign_with_key(
    public_key: &str,
    signature: &[u8],
    bytes: &[u8],
) -> Result<(), String> {
    let (public_key, signature) = decode_minisign_inputs(public_key, signature)?;
    public_key
        .verify(bytes, &signature, true)
        .map_err(|_| "Package signature verification failed.".to_owned())
}

fn decode_minisign_inputs(
    public_key: &str,
    signature: &[u8],
) -> Result<(minisign_verify::PublicKey, minisign_verify::Signature), String> {
    let encoded_key = public_key
        .lines()
        .filter(|line| !line.starts_with("untrusted comment:"))
        .map(str::trim)
        .find(|line| !line.is_empty())
        .ok_or_else(|| "The trusted update signing key is invalid.".to_owned())?;
    let public_key = minisign_verify::PublicKey::from_base64(encoded_key)
        .map_err(|_| "The trusted update signing key is invalid.".to_owned())?;
    let signature_str = std::str::from_utf8(signature)
        .map_err(|_| "Package signature is not valid UTF-8.".to_owned())?;

    let decoded_bytes;
    let effective_sig_str = if !signature_str.starts_with("untrusted comment:") {
        use data_encoding::BASE64;
        let clean: String = signature_str
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if let Ok(bytes) = BASE64.decode(clean.as_bytes()) {
            decoded_bytes = bytes;
            std::str::from_utf8(&decoded_bytes)
                .map_err(|_| "Package signature Base64 payload is not valid UTF-8.".to_owned())?
        } else {
            signature_str
        }
    } else {
        signature_str
    };

    let signature = minisign_verify::Signature::decode(effective_sig_str)
        .map_err(|_| "Package signature is invalid.".to_owned())?;
    Ok((public_key, signature))
}

fn sha256_bytes_hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn verify_sha256sum_hex(
    checksums: &[u8],
    expected_name: &str,
    actual_hex: &str,
) -> Result<(), String> {
    let text = std::str::from_utf8(checksums)
        .map_err(|_| "Checksum file is not valid UTF-8.".to_owned())?;
    let expected = text
        .lines()
        .filter_map(|line| line.split_once("  "))
        .find_map(|(hash, name)| (name.trim_start_matches('*') == expected_name).then_some(hash));
    let expected =
        expected.ok_or_else(|| format!("Checksum file has no entry for {expected_name}."))?;
    if expected.len() != 64 || !expected.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Package checksum entry is invalid.".into());
    }
    if !actual_hex.eq_ignore_ascii_case(expected) {
        return Err("Package failed SHA-256 verification.".into());
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify_sha256sum(
    checksums: &[u8],
    expected_name: &str,
    bytes: &[u8],
) -> Result<(), String> {
    let actual_hex = sha256_bytes_hex(&Sha256::digest(bytes));
    verify_sha256sum_hex(checksums, expected_name, &actual_hex)
}

fn prepare_update_dir(directory: &Path) -> Result<(), String> {
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("Could not prepare the update directory: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn package_destination_path(directory: &Path, version: &str, os: &str, arch: &str) -> PathBuf {
    let target = target_platform_key(os, arch).unwrap_or("unknown");
    let ext = match os {
        "windows" => "exe",
        "macos" => "app.tar.gz",
        "linux" => "AppImage",
        _ => "bin",
    };
    directory.join(format!("AriaDeck_{version}_{target}.{ext}"))
}

#[derive(Default)]
pub(crate) struct UpdateController {
    offer: Option<UpdateOffer>,
    verified_installer: Option<PathBuf>,
    checking: bool,
    downloading: bool,
}

impl UpdateController {
    pub(crate) fn set_offer(&mut self, offer: Option<UpdateOffer>) {
        self.offer = offer;
    }

    pub(crate) fn offer(&self) -> Option<UpdateOffer> {
        self.offer.clone()
    }

    pub(crate) fn begin_check(&mut self) -> bool {
        if self.checking {
            return false;
        }
        self.checking = true;
        true
    }

    pub(crate) fn finish_check(&mut self) {
        self.checking = false;
    }

    pub(crate) fn begin_download(&mut self) -> bool {
        if self.downloading {
            return false;
        }
        self.downloading = true;
        true
    }

    pub(crate) fn finish_download(&mut self) {
        self.downloading = false;
    }

    pub(crate) fn set_verified_installer(&mut self, path: PathBuf) {
        self.verified_installer = Some(path);
    }

    pub(crate) fn verified_installer(&self) -> Option<&PathBuf> {
        self.verified_installer.as_ref()
    }

    pub(crate) fn clear_verified_installer(&mut self) {
        self.verified_installer = None;
    }
}

pub(crate) fn updates_supported() -> bool {
    supports_updates(
        std::env::consts::OS,
        std::env::consts::ARCH,
        option_env!("ARIADECK_BUILD_CHANNEL"),
    )
}

fn is_portable_install() -> bool {
    env::current_exe()
        .ok()
        .and_then(|executable| executable.parent().map(Path::to_path_buf))
        .is_some_and(|directory| directory.join(ariadeck_ipc::PORTABLE_MARKER_FILE).is_file())
}

pub(crate) fn is_read_only_update_install() -> bool {
    #[cfg(target_os = "linux")]
    {
        is_portable_install() || std::env::var_os("APPIMAGE").is_none()
    }
    #[cfg(not(target_os = "linux"))]
    {
        is_portable_install()
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn build_windows_update_command(
    package: &Path,
    executable: &Path,
) -> std::process::Command {
    build_windows_update_command_with_pid(package, executable, std::process::id())
}

#[cfg(target_os = "windows")]
pub(crate) fn build_windows_update_command_with_pid(
    package: &Path,
    executable: &Path,
    parent_pid: u32,
) -> std::process::Command {
    // Pass paths and PID strictly via environment variables and `-LiteralPath` /
    // `-FilePath` so characters like `&`, `%`, `^`, `;`, or quotes in user
    // directories can never break quoting or inject shell commands.
    let mut command = ariadeck_engine::console_free_command("powershell");
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            "$parentPid = 0; \
             if ([int]::TryParse($env:ARIADECK_UPDATE_PARENT_PID, [ref]$parentPid) -and $parentPid -gt 0) { \
                 Wait-Process -Id $parentPid -Timeout 15 -ErrorAction SilentlyContinue; \
             } else { \
                 Start-Sleep -Seconds 2; \
             }; \
             $pkg = $env:ARIADECK_UPDATE_PACKAGE; \
             $exe = $env:ARIADECK_UPDATE_EXECUTABLE; \
             if ($pkg -and (Test-Path -LiteralPath $pkg)) { \
                 Start-Process -FilePath $pkg -ArgumentList '/SILENT','/CLOSEAPPLICATIONS' -Wait; \
                 Remove-Item -LiteralPath $pkg -Force -ErrorAction SilentlyContinue; \
             }; \
             if ($exe -and (Test-Path -LiteralPath $exe)) { \
                 Start-Process -FilePath $exe; \
             }",
        ])
        .env("ARIADECK_UPDATE_PARENT_PID", parent_pid.to_string())
        .env("ARIADECK_UPDATE_PACKAGE", package)
        .env("ARIADECK_UPDATE_EXECUTABLE", executable);
    command
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn build_macos_update_command(
    bundle_path: &Path,
    staged_app: &Path,
    staging_dir: &Path,
    package: &Path,
    parent_pid: u32,
) -> std::process::Command {
    let mut command = std::process::Command::new("sh");
    command
        .args([
            "-c",
            r#"i=0; while kill -0 "$5" 2>/dev/null && [ "$i" -lt 30 ]; do sleep 0.5; i=$((i+1)); done
backup="${1}.previous.$$"
mv "$1" "$backup" || exit 1
if mv "$2" "$1"; then
    xattr -dr com.apple.quarantine "$1" 2>/dev/null || true
    rm -rf "$backup" "$3" "$4"
    open -n "$1"
else
    mv "$backup" "$1" 2>/dev/null || true
    rm -rf "$3" "$4"
    exit 1
fi"#,
            "updater",
        ])
        .arg(bundle_path)
        .arg(staged_app)
        .arg(staging_dir)
        .arg(package)
        .arg(parent_pid.to_string());
    command
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn build_linux_update_command(
    package: &Path,
    target: &Path,
    parent_pid: u32,
) -> std::process::Command {
    let mut command = std::process::Command::new("sh");
    command
        .args([
            "-c",
            r#"i=0; while kill -0 "$3" 2>/dev/null && [ "$i" -lt 30 ]; do sleep 0.5; i=$((i+1)); done
mv -f "$1" "$2" && chmod +x "$2" && "$2" &"#,
            "updater",
        ])
        .arg(package)
        .arg(target)
        .arg(parent_pid.to_string());
    command
}

fn launch_verified_update(package: PathBuf, executable: PathBuf) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        build_windows_update_command(&package, &executable)
            .spawn()
            .map_err(|error| format!("Could not start the update installer: {error}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let bundle_path = executable
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent);
        let Some(bundle_path) =
            bundle_path.filter(|p| p.extension().is_some_and(|ext| ext == "app"))
        else {
            return Err("In-app update on macOS requires running from an .app bundle.".into());
        };
        let staging_parent = package
            .parent()
            .ok_or_else(|| "Update package path has no parent directory.".to_owned())?;
        let staging_temp = tempfile::Builder::new()
            .prefix("AriaDeck-update-stage-")
            .tempdir_in(staging_parent)
            .map_err(|e| format!("Could not create macOS update staging directory: {e}"))?;
        let staging_dir = staging_temp.path().to_path_buf();

        let tar_status = std::process::Command::new("/usr/bin/tar")
            .args(["-xzf"])
            .arg(&package)
            .args(["-C"])
            .arg(&staging_dir)
            .status()
            .map_err(|e| format!("Could not unpack update package: {e}"))?;
        if !tar_status.success() {
            return Err("Unpacking update package failed.".into());
        }

        let staged_app = staging_dir.join("AriaDeck.app");
        if !staged_app.is_dir() {
            return Err("Unpacked update does not contain AriaDeck.app.".into());
        }

        let staging_dir = staging_temp.keep();
        build_macos_update_command(
            bundle_path,
            &staged_app,
            &staging_dir,
            &package,
            std::process::id(),
        )
        .spawn()
        .map_err(|e| format!("Could not spawn update helper: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        let _ = executable;
        use std::os::unix::fs::PermissionsExt;
        let appimage_target = std::env::var_os("APPIMAGE").map(PathBuf::from);
        let Some(target) = appimage_target else {
            return Err(
                "In-app update on Linux is supported only for AppImage installations.".into(),
            );
        };
        std::fs::set_permissions(&package, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Could not set executable permissions: {e}"))?;
        build_linux_update_command(&package, &target, std::process::id())
            .spawn()
            .map_err(|e| format!("Could not spawn update helper: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (package, executable);
        Err("Application updates are not supported on this platform.".into())
    }
}

impl DesktopRoot {
    pub(super) fn spawn_update_check(
        &mut self,
        request_id: ariadeck_ui::RequestId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.updates.begin_check() {
            self.workspace.update(cx, |shell, cx| {
                shell.set_update_check_result(
                    request_id,
                    Err("An update check is already in progress.".into()),
                    cx,
                );
            });
            return;
        }
        let version = env!("CARGO_PKG_VERSION").to_owned();
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;
        let settings = self.settings.clone();
        let runtime = self.runtime.handle().clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = match runtime
                .spawn(async move {
                    let network = resolve_update_network_config(settings).await?;
                    check_latest_release(&version, os, arch, &network).await
                })
                .await
            {
                Ok(result) => result,
                Err(error) => Err(format!("Update check worker failed: {error}")),
            };
            this.update_in(cx, |this, _window, cx| {
                this.updates.finish_check();
                let view_result = match result {
                    Ok(offer) => {
                        this.updates.set_offer(offer.clone());
                        Ok(offer.map(|offer| ariadeck_ui::UpdateOfferView {
                            version: offer.version,
                            title: offer.title,
                            notes: offer.notes,
                            release_url: offer.release_url,
                            installer_available: offer.package_url.is_some()
                                && (offer.signature_data.is_some()
                                    || offer.signature_url.is_some()),
                        }))
                    }
                    Err(error) => {
                        tracing::warn!(%error, "update check failed");
                        this.updates.set_offer(None);
                        Err(error)
                    }
                };
                this.workspace.update(cx, |shell, cx| {
                    shell.set_update_check_result(request_id, view_result, cx);
                });
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn spawn_update_download(
        &mut self,
        request_id: ariadeck_ui::RequestId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if is_read_only_update_install() {
            self.workspace.update(cx, |shell, cx| {
                shell.set_update_download_result(
                    request_id,
                    Err("In-app updates are disabled for portable or read-only installs.".into()),
                    cx,
                );
            });
            return;
        }
        let Some(offer) = self.updates.offer() else {
            self.workspace.update(cx, |shell, cx| {
                shell.set_update_download_result(
                    request_id,
                    Err("Update metadata is no longer available. Check again.".into()),
                    cx,
                );
            });
            return;
        };
        if !self.updates.begin_download() {
            self.workspace.update(cx, |shell, cx| {
                shell.set_update_download_result(
                    request_id,
                    Err("An update download is already in progress.".into()),
                    cx,
                );
            });
            return;
        }
        let version = offer.version.clone();
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;
        let settings = self.settings.clone();
        let runtime = self.runtime.handle().clone();
        // Stage verified update packages inside the user-private app data
        // directory rather than world-writable `/tmp`.
        let update_dir = self.data_dir.join("updates");
        cx.spawn_in(window, async move |this, cx| {
            let (progress_tx, mut progress_rx) =
                tokio::sync::mpsc::unbounded_channel::<(u64, Option<u64>)>();
            let offer_clone = offer.clone();
            let download_task = runtime.spawn(async move {
                let network = resolve_update_network_config(settings).await?;
                download_verified_package_to_dir(
                    &offer_clone,
                    &update_dir,
                    os,
                    arch,
                    &network,
                    move |downloaded, total| {
                        let _ = progress_tx.send((downloaded, total));
                    },
                )
                .await
            });

            while let Some((downloaded, total)) = progress_rx.recv().await {
                this.update_in(cx, |this, _window, cx| {
                    this.workspace.update(cx, |shell, cx| {
                        shell.set_update_download_progress(request_id, downloaded, total, cx);
                    });
                })
                .ok();
            }

            let result = match download_task.await {
                Ok(res) => res,
                Err(panic_err) => Err(format!("Download task panicked: {panic_err}")),
            };

            this.update_in(cx, |this, _window, cx| {
                this.updates.finish_download();
                let view_result = match result {
                    Ok(path) => {
                        this.updates.set_verified_installer(path);
                        Ok(version)
                    }
                    Err(error) => {
                        tracing::warn!(%error, "update package download failed");
                        Err(error)
                    }
                };
                this.workspace.update(cx, |shell, cx| {
                    shell.set_update_download_result(request_id, view_result, cx);
                });
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn install_verified_update(&mut self, cx: &mut Context<Self>) {
        let Some(installer) = self.updates.verified_installer().cloned() else {
            return;
        };
        let executable = match env::current_exe() {
            Ok(path) => path,
            Err(error) => {
                tracing::error!(%error, "cannot locate the running executable for update restart");
                self.workspace.update(cx, |shell, cx| {
                    shell.set_update_install_error(error.to_string(), cx);
                });
                return;
            }
        };
        let runtime = self.runtime.handle().clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn_blocking(move || launch_verified_update(installer, executable))
                .await
                .map_err(|error| format!("Update launch worker failed: {error}"))
                .and_then(|res| res);
            this.update(cx, |this, cx| match result {
                Ok(()) => {
                    this.updates.clear_verified_installer();
                    this.quit_application(cx);
                }
                Err(error) => {
                    tracing::error!(%error, "could not start the verified update installer");
                    this.workspace.update(cx, |shell, cx| {
                        shell.set_update_install_error(error, cx);
                    });
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> ReleaseInfo {
        ReleaseInfo {
            tag_name: tag.into(),
            name: String::new(),
            body: "Release notes".into(),
            html_url: format!("https://github.com/AirSodaz/AriaDeck/releases/tag/{tag}"),
            assets: vec![
                ReleaseAsset {
                    name: format!(
                        "AriaDeck-{}-windows-x64-setup.exe",
                        tag.trim_start_matches('v')
                    ),
                    browser_download_url: format!(
                        "https://github.com/AirSodaz/AriaDeck/releases/download/{tag}/AriaDeck-{}-windows-x64-setup.exe",
                        tag.trim_start_matches('v')
                    ),
                },
                ReleaseAsset {
                    name: format!(
                        "AriaDeck-{}-windows-x64-setup.exe.minisig",
                        tag.trim_start_matches('v')
                    ),
                    browser_download_url: format!(
                        "https://github.com/AirSodaz/AriaDeck/releases/download/{tag}/AriaDeck-{}-windows-x64-setup.exe.minisig",
                        tag.trim_start_matches('v')
                    ),
                },
                ReleaseAsset {
                    name: "SHA256SUMS.txt".into(),
                    browser_download_url: format!(
                        "https://github.com/AirSodaz/AriaDeck/releases/download/{tag}/SHA256SUMS.txt"
                    ),
                },
            ],
        }
    }

    #[test]
    fn identifies_newer_release_and_windows_assets() {
        let offer = parse_update_offer("0.2.0", release("v0.3.0"))
            .expect("valid release")
            .expect("newer release");
        assert_eq!(offer.version, "0.3.0");
        assert!(
            offer
                .package_url
                .as_deref()
                .unwrap_or_default()
                .ends_with("setup.exe")
        );
        assert!(offer.checksums_url.is_some());
        assert!(offer.signature_url.is_some());
    }

    #[test]
    fn parses_manifest_for_multiple_platforms() {
        let mut platforms = HashMap::new();
        platforms.insert(
            "darwin-aarch64".into(),
            ManifestPlatform {
                signature: "sig-mac-arm".into(),
                url: "https://github.com/AirSodaz/AriaDeck/releases/download/v0.3.0/AriaDeck_0.3.0_aarch64.app.tar.gz".into(),
            },
        );
        platforms.insert(
            "windows-x86_64".into(),
            ManifestPlatform {
                signature: "sig-win-x64".into(),
                url: "https://github.com/AirSodaz/AriaDeck/releases/download/v0.3.0/AriaDeck_0.3.0_x64-setup.exe".into(),
            },
        );
        platforms.insert(
            "linux-x86_64".into(),
            ManifestPlatform {
                signature: "sig-linux-x64".into(),
                url: "https://github.com/AirSodaz/AriaDeck/releases/download/v0.3.0/AriaDeck_0.3.0_amd64.AppImage".into(),
            },
        );

        let manifest = UpdaterManifest {
            version: "0.3.0".into(),
            notes: "Notes".into(),
            pub_date: None,
            platforms,
        };

        let mac_offer = parse_updater_manifest("0.2.0", "macos", "aarch64", manifest.clone())
            .expect("valid")
            .expect("offer");
        assert_eq!(mac_offer.version, "0.3.0");
        assert_eq!(
            mac_offer.package_url.as_deref(),
            Some(
                "https://github.com/AirSodaz/AriaDeck/releases/download/v0.3.0/AriaDeck_0.3.0_aarch64.app.tar.gz"
            )
        );
        assert_eq!(mac_offer.signature_data.as_deref(), Some("sig-mac-arm"));

        let win_offer = parse_updater_manifest("0.2.0", "windows", "x86_64", manifest.clone())
            .expect("valid")
            .expect("offer");
        assert_eq!(
            win_offer.package_url.as_deref(),
            Some(
                "https://github.com/AirSodaz/AriaDeck/releases/download/v0.3.0/AriaDeck_0.3.0_x64-setup.exe"
            )
        );

        let linux_offer = parse_updater_manifest("0.2.0", "linux", "x86_64", manifest)
            .expect("valid")
            .expect("offer");
        assert_eq!(
            linux_offer.package_url.as_deref(),
            Some(
                "https://github.com/AirSodaz/AriaDeck/releases/download/v0.3.0/AriaDeck_0.3.0_amd64.AppImage"
            )
        );
    }

    #[test]
    fn ignores_same_or_older_releases() {
        assert!(
            parse_update_offer("0.3.0", release("v0.3.0"))
                .expect("same version")
                .is_none()
        );
        assert!(
            parse_update_offer("0.3.0", release("v0.2.9"))
                .expect("older version")
                .is_none()
        );
    }

    #[test]
    fn rejects_invalid_versions_and_non_github_urls() {
        assert!(parse_update_offer("bad", release("v0.3.0")).is_err());
        let mut invalid = release("v0.3.0");
        invalid.html_url = "https://example.com/release".into();
        assert!(parse_update_offer("0.2.0", invalid).is_err());
    }

    #[test]
    fn target_platform_supports_expanded_platforms() {
        assert!(supports_updates("windows", "x86_64", Some("release")));
        assert!(supports_updates("windows", "aarch64", Some("release")));
        assert!(supports_updates("macos", "aarch64", Some("release")));
        assert!(supports_updates("macos", "x86_64", Some("release")));
        assert!(supports_updates("linux", "x86_64", Some("release")));

        assert!(!supports_updates("windows", "x86_64", Some("ci")));
        assert!(!supports_updates("windows", "x86_64", Some("dev")));
        assert!(!supports_updates("linux", "aarch64", Some("release")));
        assert!(!supports_updates("freebsd", "x86_64", Some("release")));
    }

    #[test]
    fn an_offer_without_required_installer_assets_cannot_be_installed() {
        let mut latest = release("v0.3.0");
        latest.assets.clear();
        let offer = parse_update_offer("0.2.0", latest)
            .expect("valid release metadata")
            .expect("newer version");
        assert!(offer.package_url.is_none());
        assert!(offer.signature_url.is_none());
        assert!(offer.signature_data.is_none());
        assert!(offer.checksums_url.is_none());
    }

    #[test]
    fn requires_matching_sha256_entry() {
        let bytes = b"installer";
        use sha2::{Digest as _, Sha256};
        let hash = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert!(
            verify_sha256sum(
                format!("{hash}  setup.exe\n").as_bytes(),
                "setup.exe",
                bytes
            )
            .is_ok()
        );
        assert!(verify_sha256sum(b"bad-hash  setup.exe\n", "setup.exe", bytes).is_err());
        assert!(verify_sha256sum(b"", "setup.exe", bytes).is_err());
    }

    #[test]
    fn rejects_invalid_minisign_inputs() {
        assert!(verify_minisign(b"not a signature", b"installer").is_err());
    }

    #[test]
    fn verifies_minisign_signature_and_rejects_modified_payload() {
        let public_key = "untrusted comment: minisign public key E7620F1842B4E81F\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
        let signature = br#"untrusted comment: signature from minisign secret key
RWQf6LRCGA9i59SLOFxz6NxvASXDJeRtuZykwQepbDEGt87ig1BNpWaVWuNrm73YiIiJbq71Wi+dP9eKL8OC351vwIasSSbXxwA=
trusted comment: timestamp:1555779966	file:test
QtKMXWyYcwdpZAlPF7tE2ENJkRd1ujvKjlj1m9RtHTBnZPa5WKU5uWRs5GoP5M/VqE81QFuMKI5k/SfNQUaOAA=="#;
        assert!(verify_minisign_with_key(public_key, signature, b"test").is_ok());
        assert!(verify_minisign_with_key(public_key, signature, b"tampered").is_err());
    }

    #[test]
    fn verifies_base64_encoded_signature_and_rejects_modified_payload() {
        let public_key = "untrusted comment: minisign public key E7620F1842B4E81F\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
        let signature = br#"untrusted comment: signature from minisign secret key
RWQf6LRCGA9i59SLOFxz6NxvASXDJeRtuZykwQepbDEGt87ig1BNpWaVWuNrm73YiIiJbq71Wi+dP9eKL8OC351vwIasSSbXxwA=
trusted comment: timestamp:1555779966	file:test
QtKMXWyYcwdpZAlPF7tE2ENJkRd1ujvKjlj1m9RtHTBnZPa5WKU5uWRs5GoP5M/VqE81QFuMKI5k/SfNQUaOAA=="#;
        let base64_sig = data_encoding::BASE64.encode(signature);
        assert!(verify_minisign_with_key(public_key, base64_sig.as_bytes(), b"test").is_ok());
        assert!(verify_minisign_with_key(public_key, base64_sig.as_bytes(), b"tampered").is_err());
    }

    #[test]
    fn macos_update_command_waits_for_pid_and_uses_backup_rollback() {
        let cmd = build_macos_update_command(
            Path::new("/Applications/AriaDeck.app"),
            Path::new("/tmp/stage/AriaDeck.app"),
            Path::new("/tmp/stage"),
            Path::new("/tmp/pkg.tar.gz"),
            4242,
        );
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let script = &args[1];
        assert!(script.contains("kill -0 \"$5\""), "must wait on parent PID");
        assert!(
            script.contains("backup=\"${1}.previous.$$\"")
                && script.contains("mv \"$backup\" \"$1\""),
            "must preserve backup and roll back if mv fails"
        );
        assert_eq!(args.last().map(String::as_str), Some("4242"));
    }

    #[test]
    fn linux_update_command_waits_for_pid_before_replacing_appimage() {
        let cmd = build_linux_update_command(
            Path::new("/tmp/AriaDeck-new.AppImage"),
            Path::new("/home/user/AriaDeck.AppImage"),
            9001,
        );
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let script = &args[1];
        assert!(script.contains("kill -0 \"$3\""), "must wait on parent PID");
        assert_eq!(args.last().map(String::as_str), Some("9001"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_update_command_passes_parent_pid_via_env() {
        let cmd = build_windows_update_command_with_pid(
            Path::new(r"C:\Temp\setup.exe"),
            Path::new(r"C:\Program Files\AriaDeck\ariadeck-desktop.exe"),
            1357,
        );
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(
            args.iter().any(|arg| arg.contains("Wait-Process")),
            "Windows update script must wait on parent PID"
        );
        let pid_env = cmd.get_envs().find_map(|(k, v)| {
            (k == "ARIADECK_UPDATE_PARENT_PID")
                .then(|| v.map(|val| val.to_string_lossy().into_owned()))
                .flatten()
        });
        assert_eq!(pid_env.as_deref(), Some("1357"));
    }

    #[test]
    fn update_controller_enforces_single_flight_and_keeps_verified_installer_until_cleared() {
        let mut controller = UpdateController::default();
        assert!(controller.begin_check());
        assert!(!controller.begin_check());
        controller.finish_check();
        assert!(controller.begin_check());

        assert!(controller.begin_download());
        assert!(!controller.begin_download());
        controller.finish_download();
        assert!(controller.begin_download());

        let pkg = PathBuf::from("AriaDeck_0.3.0.exe");
        controller.set_verified_installer(pkg.clone());
        assert_eq!(controller.verified_installer(), Some(&pkg));
        controller.clear_verified_installer();
        assert_eq!(controller.verified_installer(), None);
    }

    #[test]
    fn stream_verify_to_tempfile_handles_legacy_fallback_tamper_and_interruption() {
        let public_key = "untrusted comment: minisign public key E7620F1842B4E81F\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
        let signature = br#"untrusted comment: signature from minisign secret key
RWQf6LRCGA9i59SLOFxz6NxvASXDJeRtuZykwQepbDEGt87ig1BNpWaVWuNrm73YiIiJbq71Wi+dP9eKL8OC351vwIasSSbXxwA=
trusted comment: timestamp:1555779966	file:test
QtKMXWyYcwdpZAlPF7tE2ENJkRd1ujvKjlj1m9RtHTBnZPa5WKU5uWRs5GoP5M/VqE81QFuMKI5k/SfNQUaOAA=="#;
        let dir = tempfile::tempdir().expect("tempdir");

        // Valid streamed payload
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        tx.try_send(b"te".to_vec()).expect("send chunk 1");
        tx.try_send(b"st".to_vec()).expect("send chunk 2");
        drop(tx);
        let completed = AtomicBool::new(true);
        let (temp_file, digest) =
            stream_verify_to_tempfile_with_key(public_key, signature, dir.path(), rx, &completed)
                .expect("verified stream");
        assert_eq!(digest, sha256_bytes_hex(&Sha256::digest(b"test")));
        let final_path = dir.path().join("AriaDeck_verified.bin");
        temp_file.persist(&final_path).expect("persist");
        assert_eq!(std::fs::read(&final_path).expect("read"), b"test");

        // Interrupted download before completion must report Interrupted, not signature error.
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        tx.try_send(b"te".to_vec()).expect("send partial");
        drop(tx);
        let incomplete = AtomicBool::new(false);
        let err =
            stream_verify_to_tempfile_with_key(public_key, signature, dir.path(), rx, &incomplete)
                .expect_err("interrupted download must fail");
        assert!(matches!(err, StreamVerifyError::Interrupted));

        // Completed tampered payload must fail verification and leave no temp file.
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        tx.try_send(b"tampered".to_vec()).expect("send tampered");
        drop(tx);
        let err =
            stream_verify_to_tempfile_with_key(public_key, signature, dir.path(), rx, &completed)
                .expect_err("tampered payload must fail");
        assert!(matches!(err, StreamVerifyError::Other(_)));
        let remaining: Vec<_> = std::fs::read_dir(dir.path())
            .expect("readdir")
            .filter_map(Result::ok)
            .map(|e| e.file_name())
            .collect();
        assert_eq!(
            remaining,
            vec![std::ffi::OsString::from("AriaDeck_verified.bin")]
        );
    }

    #[test]
    fn candidate_urls_applies_enabled_mirror_with_original_fallback() {
        let original = "https://github.com/AirSodaz/AriaDeck/releases/latest/download/updater.json";
        let disabled = vec![MirrorRewriteRule {
            id: "r1".into(),
            name: "GH Mirror".into(),
            enabled: false,
            match_kind: ariadeck_domain::MirrorMatchKind::Prefix,
            pattern: "https://github.com/".into(),
            replacement: "https://mirror.example/https://github.com/".into(),
        }];
        assert_eq!(candidate_urls(original, &disabled), vec![original]);

        let enabled = vec![MirrorRewriteRule {
            id: "r1".into(),
            name: "GH Mirror".into(),
            enabled: true,
            match_kind: ariadeck_domain::MirrorMatchKind::Prefix,
            pattern: "https://github.com/".into(),
            replacement: "https://mirror.example/https://github.com/".into(),
        }];
        assert_eq!(
            candidate_urls(original, &enabled),
            vec![
                "https://mirror.example/https://github.com/AirSodaz/AriaDeck/releases/latest/download/updater.json",
                original,
            ]
        );
    }

    #[test]
    fn resolve_download_proxy_config_loads_manual_credentials_and_preserves_check_certificate() {
        use ariadeck_settings::{
            DownloadProxyMode as SettingsProxyMode, ProxyCredentialRef, ProxyCredentialStore as _,
        };
        use secrecy::ExposeSecret;

        let root = tempfile::tempdir().expect("tempdir");
        let creds = super::super::test_support::MemoryProxyCredentialStore::default();
        let cred_ref = ProxyCredentialRef::new();
        creds
            .save(cred_ref, &secrecy::SecretString::from("pw123"))
            .expect("save cred");

        let mut settings = AppSettings::new(root.path().join("dl"));
        settings.download_proxy.mode = SettingsProxyMode::Manual;
        settings.download_proxy.all_proxy = Some("127.0.0.1:7890".into());
        settings.download_proxy.username = Some("user".into());
        settings.download_proxy.credential = Some(cred_ref);
        settings.download_proxy.check_certificate = false;

        let resolved =
            super::super::settings_bridge::resolve_download_proxy_config_with_credentials(
                &settings, &creds,
            )
            .expect("manual proxy resolution");
        assert_eq!(
            resolved.mode,
            ariadeck_application::DownloadProxyMode::Manual
        );
        assert_eq!(resolved.all_proxy.as_deref(), Some("127.0.0.1:7890"));
        assert_eq!(resolved.username.as_deref(), Some("user"));
        assert_eq!(
            resolved.password.as_ref().map(ExposeSecret::expose_secret),
            Some("pw123")
        );
        assert!(!resolved.check_certificate);

        // Missing credential in store must return a clear error in Manual mode.
        creds.delete(cred_ref).expect("delete cred");
        let err = super::super::settings_bridge::resolve_download_proxy_config_with_credentials(
            &settings, &creds,
        )
        .expect_err("missing saved proxy password must fail");
        assert!(err.contains("missing from the system credential store"));

        // Disabled mode ignores stale credential ref but preserves check_certificate.
        settings.download_proxy.mode = SettingsProxyMode::Disabled;
        let disabled =
            super::super::settings_bridge::resolve_download_proxy_config_with_credentials(
                &settings, &creds,
            )
            .expect("disabled proxy resolution");
        assert_eq!(
            disabled.mode,
            ariadeck_application::DownloadProxyMode::Disabled
        );
        assert!(!disabled.check_certificate);
    }

    #[tokio::test]
    async fn download_and_verify_candidates_uses_mirror_and_falls_back_on_tamper_or_http_error() {
        use tokio::{
            io::{AsyncReadExt as _, AsyncWriteExt as _},
            net::TcpListener,
        };

        async fn serve_once(
            status: &'static str,
            body: &'static [u8],
        ) -> (String, Arc<AtomicBool>) {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind loopback");
            let addr = listener.local_addr().expect("addr");
            let hit = Arc::new(AtomicBool::new(false));
            let hit_server = Arc::clone(&hit);
            tokio::spawn(async move {
                if let Ok((mut stream, _)) = listener.accept().await {
                    hit_server.store(true, Ordering::Release);
                    let mut buf = [0u8; 1024];
                    let _ = stream.read(&mut buf).await;
                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes()).await;
                    let _ = stream.write_all(body).await;
                }
            });
            (format!("http://{addr}"), hit)
        }

        let public_key = "untrusted comment: minisign public key E7620F1842B4E81F\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
        let signature = br#"untrusted comment: signature from minisign secret key
RWQf6LRCGA9i59SLOFxz6NxvASXDJeRtuZykwQepbDEGt87ig1BNpWaVWuNrm73YiIiJbq71Wi+dP9eKL8OC351vwIasSSbXxwA=
trusted comment: timestamp:1555779966	file:test
QtKMXWyYcwdpZAlPF7tE2ENJkRd1ujvKjlj1m9RtHTBnZPa5WKU5uWRs5GoP5M/VqE81QFuMKI5k/SfNQUaOAA=="#;
        let dir = tempfile::tempdir().expect("tempdir");

        // Case 1: Mirror returns valid signed bytes; origin is not touched.
        let (mirror_base, mirror_hit) = serve_once("200 OK", b"test").await;
        let (origin_base, origin_hit) = serve_once("200 OK", b"test").await;
        let network = UpdateNetworkConfig {
            proxy: Some(DownloadProxyConfig::default()),
            mirror_rules: vec![MirrorRewriteRule {
                id: "m1".into(),
                name: "Test Mirror".into(),
                enabled: true,
                match_kind: ariadeck_domain::MirrorMatchKind::Prefix,
                pattern: format!("{origin_base}/"),
                replacement: format!("{mirror_base}/"),
            }],
        };
        let (temp, _) = download_and_verify_candidates(
            &format!("{origin_base}/setup.exe"),
            public_key,
            signature,
            dir.path(),
            &network,
            |_, _| {},
        )
        .await
        .expect("mirror download should succeed");
        assert_eq!(std::fs::read(temp.path()).expect("read"), b"test");
        assert!(mirror_hit.load(Ordering::Acquire));
        assert!(!origin_hit.load(Ordering::Acquire));

        // Case 2: Mirror serves tampered payload failing Minisign -> falls back to origin.
        let (bad_mirror_base, bad_mirror_hit) = serve_once("200 OK", b"tampered").await;
        let (good_origin_base, good_origin_hit) = serve_once("200 OK", b"test").await;
        let network = UpdateNetworkConfig {
            proxy: Some(DownloadProxyConfig::default()),
            mirror_rules: vec![MirrorRewriteRule {
                id: "m2".into(),
                name: "Tampered Mirror".into(),
                enabled: true,
                match_kind: ariadeck_domain::MirrorMatchKind::Prefix,
                pattern: format!("{good_origin_base}/"),
                replacement: format!("{bad_mirror_base}/"),
            }],
        };
        let mut progress_events = Vec::new();
        let (temp, _) = download_and_verify_candidates(
            &format!("{good_origin_base}/setup.exe"),
            public_key,
            signature,
            dir.path(),
            &network,
            |downloaded, total| progress_events.push((downloaded, total)),
        )
        .await
        .expect("tampered mirror must fall back to verified origin");
        assert_eq!(std::fs::read(temp.path()).expect("read"), b"test");
        assert!(bad_mirror_hit.load(Ordering::Acquire));
        assert!(good_origin_hit.load(Ordering::Acquire));
        assert!(
            progress_events.contains(&(0, None)),
            "progress must reset before fallback attempt"
        );

        // Case 3: Mirror returns HTTP 502 -> falls back to origin.
        let (err_mirror_base, err_mirror_hit) = serve_once("502 Bad Gateway", b"oops").await;
        let (ok_origin_base, ok_origin_hit) = serve_once("200 OK", b"test").await;
        let network = UpdateNetworkConfig {
            proxy: Some(DownloadProxyConfig::default()),
            mirror_rules: vec![MirrorRewriteRule {
                id: "m3".into(),
                name: "Broken Mirror".into(),
                enabled: true,
                match_kind: ariadeck_domain::MirrorMatchKind::Prefix,
                pattern: format!("{ok_origin_base}/"),
                replacement: format!("{err_mirror_base}/"),
            }],
        };
        let (temp, _) = download_and_verify_candidates(
            &format!("{ok_origin_base}/setup.exe"),
            public_key,
            signature,
            dir.path(),
            &network,
            |_, _| {},
        )
        .await
        .expect("HTTP error on mirror must fall back to origin");
        assert_eq!(std::fs::read(temp.path()).expect("read"), b"test");
        assert!(err_mirror_hit.load(Ordering::Acquire));
        assert!(ok_origin_hit.load(Ordering::Acquire));
    }
}
