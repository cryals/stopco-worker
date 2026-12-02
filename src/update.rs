use crate::{
    config::{read_secret, Config, Mode},
    telegram::TelegramClient,
    tls::{self, AgentIdentity},
};
use anyhow::{bail, Context, Result};
use futures::StreamExt;
use reqwest::{Client, StatusCode};
use ring::signature::{UnparsedPublicKey, ED25519};
use rustls::pki_types::{pem::PemObject, SubjectPublicKeyInfoDer};
use serde::Deserialize;
use sha2::Digest;
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::time::sleep;
use tracing::info;

const RELEASE_API: &str = "https://api.github.com/repos/cryals/stopco-worker/releases/latest";
const BINARY_PATH: &str = "/usr/local/bin/stopco-worker";
const PREVIOUS_PATH: &str = "/usr/local/bin/stopco-worker.previous";
const PUBLIC_KEY_PATH: &str = "/etc/stopco-worker/release-signing.pub";
const MAX_RELEASE_BODY: usize = 1024 * 1024;
const MAX_BINARY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SIGNATURE_BYTES: u64 = 1024 * 1024;
const HEALTH_DEADLINE: Duration = Duration::from_secs(30);
const X86_64_BINARY_ASSET: &str = "stopco-worker";
const X86_64_SIGNATURE_ASSET: &str = "stopco-worker.sig";
const AARCH64_BINARY_ASSET: &str = "stopco-worker-aarch64-unknown-linux-gnu";
const AARCH64_SIGNATURE_ASSET: &str = "stopco-worker-aarch64-unknown-linux-gnu.sig";

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    major: u64,
    minor: u64,
    patch: u64,
}

impl Version {
    fn parse(value: &str) -> Result<Self> {
        let value = value.strip_prefix('v').unwrap_or(value);
        let mut parts = value.split('.');
        let major = parts.next().context("missing major version")?.parse()?;
        let minor = parts.next().context("missing minor version")?.parse()?;
        let patch = parts.next().context("missing patch version")?.parse()?;
        if parts.next().is_some() {
            bail!("invalid semantic version: {value}");
        }
        Ok(Self {
            major,
            minor,
            patch,
        })
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(state_dir: &Path) -> Result<Self> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = state_dir.join(format!("update-{}-{nonce}", std::process::id()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&path)
                .with_context(|| format!("create update directory {}", path.display()))?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&path)?;
        Ok(Self { path })
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub async fn run(config_path: &Path) -> Result<()> {
    let config = Config::load(config_path).context("load updater config")?;
    if !config.updates.enabled {
        info!(node = %config.node_name, "automatic updates disabled");
        return Ok(());
    }

    let jitter = jitter_secs(&config.node_name);
    info!(node = %config.node_name, jitter_secs = jitter, "update check scheduled");
    sleep(Duration::from_secs(jitter)).await;

    let client = Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .http1_only()
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let allowed = attempt.previous().len() < 3
                && attempt.url().scheme() == "https"
                && matches!(
                    attempt.url().host_str(),
                    Some(
                        "api.github.com"
                            | "github.com"
                            | "objects.githubusercontent.com"
                            | "release-assets.githubusercontent.com"
                    )
                );
            if allowed {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .context("build updater HTTP client")?;
    if let Err(error) = perform_update(&config, &client).await {
        notify_update(
            &config,
            &format!("❌ {} update failed: {error:#}.", config.node_name),
        )
        .await;
        return Err(error);
    }
    Ok(())
}

async fn perform_update(config: &Config, client: &Client) -> Result<()> {
    let release = fetch_latest_release(client).await?;
    if release.draft || release.prerelease {
        bail!("latest GitHub release is not stable");
    }
    let latest = Version::parse(&release.tag_name)?;
    let current = match binary_version(Path::new(BINARY_PATH)) {
        Ok(version) => Some(version),
        Err(error) => {
            tracing::warn!(error = %error, "installed binary version unavailable; continuing with signed update");
            None
        }
    };
    let current_order = current.unwrap_or(Version {
        major: 0,
        minor: 0,
        patch: 0,
    });
    if latest <= current_order {
        info!(node = %config.node_name, current = %current_order, latest = %latest, "already current");
        return Ok(());
    }
    let current_label = current
        .map(|version| version.to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let (binary_asset_name, signature_asset_name) =
        release_asset_names().context("unsupported CPU architecture for automatic updates")?;
    let binary_asset = release
        .assets
        .iter()
        .find(|asset| asset.name == binary_asset_name)
        .context("release binary asset missing")?;
    let signature_asset = release
        .assets
        .iter()
        .find(|asset| asset.name == signature_asset_name)
        .context("release signature asset missing")?;
    validate_asset_size(binary_asset, MAX_BINARY_BYTES)?;
    validate_asset_size(signature_asset, MAX_SIGNATURE_BYTES)?;

    let temp = TempDir::new(&config.state_dir)?;
    let binary_path = temp.path.join("stopco-worker");
    let signature_path = temp.path.join("stopco-worker.sig");
    download_asset(client, binary_asset, &binary_path, MAX_BINARY_BYTES).await?;
    download_asset(
        client,
        signature_asset,
        &signature_path,
        MAX_SIGNATURE_BYTES,
    )
    .await?;
    make_executable(&binary_path)?;
    verify_signature(&binary_path, &signature_path, Path::new(PUBLIC_KEY_PATH))?;
    validate_elf_architecture(&binary_path)?;
    let candidate = binary_version(&binary_path)?;
    if candidate != latest {
        bail!(
            "candidate version {candidate} does not match release tag {}",
            release.tag_name
        );
    }

    let binary = fs::read(&binary_path).context("read verified update binary")?;
    install_binary(&binary)?;
    info!(node = %config.node_name, from = %current_label, to = %latest, "update installed");
    if let Err(error) = restart_and_wait(config).await {
        let rollback = rollback_and_wait(config).await;
        match rollback {
            Ok(()) => bail!(
                "{} → {} health check failed: {error:#}; previous version restored",
                current_label,
                latest
            ),
            Err(rollback_error) => bail!(
                "{} → {} health check failed: {error:#}; rollback failed: {rollback_error:#}",
                current_label,
                latest
            ),
        }
    }
    notify_update(
        config,
        &format!(
            "✅ {} updated: {} → {}.",
            config.node_name, current_label, latest
        ),
    )
    .await;
    info!(node = %config.node_name, version = %latest, "update completed");
    Ok(())
}

fn validate_asset_size(asset: &GithubAsset, maximum: u64) -> Result<()> {
    if asset.size == 0 || asset.size > maximum {
        bail!(
            "release asset {} has invalid size {} bytes",
            asset.name,
            asset.size
        );
    }
    if !asset
        .browser_download_url
        .starts_with("https://github.com/")
    {
        bail!("release asset {} has an untrusted download URL", asset.name);
    }
    let expected = asset.digest.strip_prefix("sha256:").unwrap_or_default();
    if expected.len() != 64 || !expected.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("release asset {} has no valid SHA-256 digest", asset.name);
    }
    Ok(())
}

async fn fetch_latest_release(client: &Client) -> Result<GithubRelease> {
    let response = client
        .get(RELEASE_API)
        .header("User-Agent", "stopco-worker-updater")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context("fetch latest GitHub release")?;
    if response.status() != StatusCode::OK {
        bail!("GitHub release API returned {}", response.status());
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_RELEASE_BODY as u64)
    {
        bail!("GitHub release response too large");
    }
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("read GitHub release response")?;
        if bytes.len() + chunk.len() > MAX_RELEASE_BODY {
            bail!("GitHub release response too large");
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).context("decode GitHub release")
}

async fn download_asset(
    client: &Client,
    asset: &GithubAsset,
    target: &Path,
    maximum: u64,
) -> Result<()> {
    let response = client
        .get(&asset.browser_download_url)
        .header("User-Agent", "stopco-worker-updater")
        .send()
        .await
        .with_context(|| format!("download release asset {}", asset.name))?;
    if response.status() != StatusCode::OK {
        bail!(
            "release asset {} returned {}",
            asset.name,
            response.status()
        );
    }
    if response.content_length().is_some_and(|len| len > maximum) {
        bail!("release asset {} too large", asset.name);
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(target)
        .with_context(|| format!("create {}", target.display()))?;
    let mut stream = response.bytes_stream();
    let mut total = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("read release asset")?;
        total += chunk.len() as u64;
        if total > maximum {
            bail!("release asset {} exceeded size limit", asset.name);
        }
        file.write_all(&chunk).context("write release asset")?;
    }
    if total != asset.size {
        bail!(
            "release asset {} size mismatch: expected {}, got {total}",
            asset.name,
            asset.size
        );
    }
    file.sync_all().context("sync release asset")?;
    drop(file);
    verify_asset_digest(target, &asset.digest)
        .with_context(|| format!("verify release asset {} digest", asset.name))?;
    Ok(())
}

fn verify_asset_digest(path: &Path, expected: &str) -> Result<()> {
    let expected = expected.strip_prefix("sha256:").unwrap_or_default();
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let actual = hex::encode(sha2::Sha256::digest(&bytes));
    if !expected.eq_ignore_ascii_case(&actual) {
        bail!("SHA-256 digest mismatch");
    }
    Ok(())
}

fn release_asset_names() -> Option<(&'static str, &'static str)> {
    if cfg!(target_arch = "x86_64") {
        Some((X86_64_BINARY_ASSET, X86_64_SIGNATURE_ASSET))
    } else if cfg!(target_arch = "aarch64") {
        Some((AARCH64_BINARY_ASSET, AARCH64_SIGNATURE_ASSET))
    } else {
        None
    }
}

fn expected_elf_machine() -> Option<u16> {
    if cfg!(target_arch = "x86_64") {
        Some(0x003e)
    } else if cfg!(target_arch = "aarch64") {
        Some(0x00b7)
    } else {
        None
    }
}

fn validate_elf_architecture(path: &Path) -> Result<()> {
    let mut header = [0u8; 20];
    fs::File::open(path)
        .context("open update candidate")?
        .read_exact(&mut header)
        .context("read update candidate ELF header")?;
    validate_elf_header(&header)
}

fn validate_elf_header(header: &[u8]) -> Result<()> {
    let expected = expected_elf_machine().context("unsupported CPU architecture")?;
    validate_elf_header_for_machine(header, expected)
}

fn validate_elf_header_for_machine(header: &[u8], expected_machine: u16) -> Result<()> {
    if header.len() < 20 {
        bail!("update candidate ELF header is truncated");
    }
    if &header[..4] != b"\x7fELF" {
        bail!("update candidate is not an ELF binary");
    }
    if header[4] != 2 || header[5] != 1 {
        bail!("update candidate must be a 64-bit little-endian ELF binary");
    }
    let machine = u16::from_le_bytes([header[18], header[19]]);
    if machine != expected_machine {
        bail!("update candidate ELF architecture does not match the host");
    }
    Ok(())
}

fn make_executable(_path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(_path, fs::Permissions::from_mode(0o700))
            .with_context(|| format!("make {} executable", _path.display()))?;
    }
    Ok(())
}

fn verify_signature(binary: &Path, signature: &Path, public_key: &Path) -> Result<()> {
    info!(
        binary = %binary.display(),
        signature = %signature.display(),
        public_key = %public_key.display(),
        "verifying release signature"
    );
    let public_key_pem = fs::read(public_key).context("read release verification public key")?;
    let public_key_der = SubjectPublicKeyInfoDer::from_pem_slice(&public_key_pem)
        .context("parse release verification public key")?;
    let binary = fs::read(binary).context("read release binary for signature verification")?;
    let signature = fs::read(signature).context("read release signature")?;
    let raw_public_key = ed25519_raw_public_key(public_key_der.as_ref())?;
    UnparsedPublicKey::new(&ED25519, raw_public_key)
        .verify(&binary, &signature)
        .map_err(|_| anyhow::anyhow!("release signature verification failed"))
}

fn ed25519_raw_public_key(spki: &[u8]) -> Result<&[u8]> {
    const PREFIX: [u8; 12] = [
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    ];
    if spki.len() != 44 || !spki.starts_with(&PREFIX) {
        bail!("release verification public key is not an Ed25519 SPKI key");
    }
    Ok(&spki[PREFIX.len()..])
}

fn binary_version(binary: &Path) -> Result<Version> {
    let output = Command::new(binary)
        .arg("--version")
        .output()
        .with_context(|| format!("run {}", binary.display()))?;
    if !output.status.success() {
        bail!("{} failed to start", binary.display());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let version = text
        .split_whitespace()
        .nth(1)
        .context("update candidate version missing")?;
    Version::parse(version)
}

fn install_binary(binary: &[u8]) -> Result<()> {
    let target = Path::new(BINARY_PATH);
    let previous = stage_binary(Path::new(PREVIOUS_PATH), &fs::read(target)?)?;
    fs::rename(previous, PREVIOUS_PATH).context("preserve previous worker binary")?;
    sync_parent(Path::new(PREVIOUS_PATH))?;
    let staged = stage_binary(target, binary)?;
    if let Err(error) = fs::rename(&staged, target) {
        let _ = fs::remove_file(&staged);
        return Err(error).context("install update binary");
    }
    sync_parent(target)?;
    Ok(())
}

fn sync_parent(_path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        let parent = _path.parent().context("binary path has no parent")?;
        fs::File::open(parent)
            .and_then(|directory| directory.sync_all())
            .with_context(|| format!("sync {}", parent.display()))?;
    }
    Ok(())
}

fn stage_binary(target: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = target.with_file_name(format!(
        ".{}.{}.{nonce}.tmp",
        target.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o755);
    }
    let mut file = options
        .open(&temp)
        .with_context(|| format!("stage {}", temp.display()))?;
    file.write_all(bytes).context("write staged binary")?;
    file.sync_all().context("sync staged binary")?;
    drop(file);
    // The updater runs with UMask=0077, which also masks OpenOptions::mode.
    // The service runs as an unprivileged user, so the installed binary must
    // stay executable for it even when the updater's umask is restrictive.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temp, fs::Permissions::from_mode(0o755))
            .with_context(|| format!("set permissions on {}", temp.display()))?;
    }
    // On non-Unix targets OpenOptions::mode is ignored; nothing to do.
    #[cfg(not(unix))]
    let _ = &temp;
    Ok(temp)
}

fn rollback_binary() -> Result<()> {
    let previous = Path::new(PREVIOUS_PATH);
    if !previous.is_file() {
        bail!("previous worker binary is missing");
    }
    let bytes = fs::read(previous).context("read previous worker binary")?;
    let target = Path::new(BINARY_PATH);
    let staged = stage_binary(target, &bytes)?;
    if let Err(error) = fs::rename(&staged, target) {
        let _ = fs::remove_file(&staged);
        return Err(error).context("restore previous worker binary");
    }
    sync_parent(target)?;
    Ok(())
}

async fn restart_and_wait(config: &Config) -> Result<()> {
    let status = Command::new("systemctl")
        .args(["restart", "stopco-worker.service"])
        .status()
        .context("restart stopco-worker")?;
    if !status.success() {
        bail!("systemctl restart failed");
    }
    wait_until_healthy(config).await
}

async fn rollback_and_wait(config: &Config) -> Result<()> {
    rollback_binary()?;
    restart_and_wait(config).await
}

async fn wait_until_healthy(config: &Config) -> Result<()> {
    let health_client = if matches!(config.mode, Mode::Worker | Mode::Coordinator) {
        Some(build_health_client()?)
    } else {
        None
    };
    let deadline = Instant::now() + HEALTH_DEADLINE;
    loop {
        let active = Command::new("systemctl")
            .args(["is-active", "--quiet", "stopco-worker.service"])
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        let health = if let Some(client) = &health_client {
            client
                .get(format!("https://{}/health", config.listen_addr))
                .timeout(Duration::from_secs(3))
                .send()
                .await
                .map(|response| response.status().is_success())
                .unwrap_or(false)
        } else {
            true
        };
        if active && health {
            return Ok(());
        }
        if Instant::now() >= deadline {
            bail!("worker did not become healthy within 30 seconds");
        }
        sleep(Duration::from_secs(1)).await;
    }
}

fn build_health_client() -> Result<Client> {
    let directory = Path::new("/etc/stopco-worker/credentials");
    let identity = AgentIdentity {
        cert: fs::read(directory.join("client-cert.pem"))?,
        key: fs::read(directory.join("client-key.pem"))?,
        ca: fs::read(directory.join("ca.pem"))?,
    };
    tls::build_agent_client(
        Client::builder()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(5))
            .http1_only()
            .redirect(reqwest::redirect::Policy::none()),
        identity,
    )
}

async fn notify_update(config: &Config, message: &str) {
    let token = match read_secret("STOPCO_TELEGRAM_TOKEN", "telegram-token") {
        Ok(token) => token,
        Err(error) => {
            tracing::warn!(error = %error, "update notification credential unavailable");
            return;
        }
    };
    let client = match Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .http1_only()
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!(error = %error, "update notification client unavailable");
            return;
        }
    };
    let telegram = TelegramClient::new(client, token);
    if let Err(error) = telegram.send_message(config.alert_chat_id, message).await {
        tracing::warn!(error = %error, "update notification delivery failed");
    }
}

fn jitter_secs(node_name: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in node_name.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash % 841
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_versions_compare_numerically() {
        assert!(Version::parse("v0.10.0").unwrap() > Version::parse("0.9.9").unwrap());
        assert_eq!(
            Version::parse("1.2.3").unwrap(),
            Version::parse("v1.2.3").unwrap()
        );
        assert!(Version::parse("1.2").is_err());
        assert!(Version::parse("1.2.3-beta").is_err());
    }

    #[test]
    fn jitter_is_stable_and_bounded() {
        for node in ["RU-1", "RU-2", "PL-1", "DE-1", "SE-1", "RU-3"] {
            let first = jitter_secs(node);
            assert_eq!(first, jitter_secs(node));
            assert!(first < 841);
        }
    }

    #[test]
    fn release_asset_requires_https_github_and_bounded_size() {
        let mut asset = GithubAsset {
            name: "stopco-worker".to_string(),
            browser_download_url:
                "https://github.com/cryals/stopco-worker/releases/download/v0.5.0/stopco-worker"
                    .to_string(),
            size: 1024,
            digest: format!("sha256:{}", "11".repeat(32)),
        };
        assert!(validate_asset_size(&asset, MAX_BINARY_BYTES).is_ok());
        asset.size = MAX_BINARY_BYTES + 1;
        assert!(validate_asset_size(&asset, MAX_BINARY_BYTES).is_err());
        asset.size = 1024;
        asset.browser_download_url = "https://example.com/stopco-worker".to_string();
        assert!(validate_asset_size(&asset, MAX_BINARY_BYTES).is_err());
    }

    #[test]
    fn ed25519_spki_key_is_extracted() {
        let pem = include_bytes!("../deploy/release-signing.pub");
        let der = SubjectPublicKeyInfoDer::from_pem_slice(pem).expect("parse public key");
        let raw = ed25519_raw_public_key(der.as_ref()).expect("extract Ed25519 key");
        assert_eq!(raw.len(), 32);
        assert!(ed25519_raw_public_key(&[0u8; 44]).is_err());
    }

    #[test]
    fn asset_digest_detects_corruption() {
        let path = std::env::temp_dir().join(format!(
            "stopco-update-digest-test-{}-{}.bin",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::write(&path, b"verified release bytes").expect("write test asset");
        let digest = format!(
            "sha256:{}",
            hex::encode(sha2::Sha256::digest(b"verified release bytes"))
        );
        assert!(verify_asset_digest(&path, &digest).is_ok());
        assert!(verify_asset_digest(&path, &format!("sha256:{}", "00".repeat(32))).is_err());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn staged_binary_is_executable_for_the_service_user() {
        let target = std::env::temp_dir().join(format!(
            "stopco-update-stage-test-{}-{}/stopco-worker",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(target.parent().expect("test directory"))
            .expect("create test directory");
        let staged = stage_binary(&target, b"candidate").expect("stage binary");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&staged)
                .expect("stage metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(
                mode, 0o755,
                "service user must be able to execute the binary"
            );
        }
        assert_eq!(fs::read(&staged).expect("read staged binary"), b"candidate");
        let _ = fs::remove_file(&staged);
        let _ = fs::remove_dir_all(target.parent().expect("test directory"));
    }

    #[test]
    fn release_assets_match_the_host_architecture() {
        let (binary, signature) = release_asset_names().expect("supported release architecture");
        if cfg!(target_arch = "x86_64") {
            assert_eq!(binary, X86_64_BINARY_ASSET);
            assert_eq!(signature, X86_64_SIGNATURE_ASSET);
        } else if cfg!(target_arch = "aarch64") {
            assert_eq!(binary, AARCH64_BINARY_ASSET);
            assert_eq!(signature, AARCH64_SIGNATURE_ASSET);
        }
    }

    #[test]
    fn elf_header_requires_the_matching_64_bit_little_endian_machine() {
        let mut header = [0u8; 20];
        header[..4].copy_from_slice(b"\x7fELF");
        header[4] = 2;
        header[5] = 1;
        header[18..20].copy_from_slice(&0x003eu16.to_le_bytes());
        assert!(validate_elf_header_for_machine(&header, 0x003e).is_ok());
        assert!(validate_elf_header_for_machine(&header, 0x00b7).is_err());
        assert!(validate_elf_header_for_machine(&header[..19], 0x003e).is_err());

        header[18..20].copy_from_slice(&0x00b7u16.to_le_bytes());
        assert!(validate_elf_header_for_machine(&header, 0x00b7).is_ok());
        assert!(validate_elf_header_for_machine(&header, 0x003e).is_err());

        header[4] = 1;
        assert!(validate_elf_header_for_machine(&header, 0x00b7).is_err());
        header[4] = 2;
        header[5] = 2;
        assert!(validate_elf_header_for_machine(&header, 0x00b7).is_err());
    }
}
