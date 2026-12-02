use crate::models::SpeedtestResult;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::{fs, path::Path, time::Duration};
use tokio::{process::Command, time::timeout};

#[derive(Debug, Deserialize)]
struct SpeedtestOutput {
    timestamp: Option<String>,
    ping: Option<Ping>,
    download: Option<Transfer>,
    upload: Option<Transfer>,
    result: Option<ResultLink>,
}

#[derive(Debug, Deserialize)]
struct Ping {
    latency: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct Transfer {
    bandwidth: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct ResultLink {
    id: Option<String>,
    url: Option<String>,
}

pub async fn run(binary: &Path) -> Result<SpeedtestResult> {
    let output = timeout(
        Duration::from_secs(210),
        Command::new(binary)
            .args(["--accept-license", "--accept-gdpr", "--format=json"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("speedtest timeout")?
    .context("start speedtest")?;
    if !output.status.success() {
        anyhow::bail!("speedtest failed: {}", failure_reason(&output.stderr));
    }
    parse(&output.stdout)
}

/// librespeed prints multi-line configuration dumps on failure. Alerts only
/// need the first non-empty line, without control characters and bounded.
fn failure_reason(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text
        .lines()
        .map(|line| {
            line.trim()
                .chars()
                .filter(|character| !character.is_control())
                .collect::<String>()
        })
        .find(|line| !line.is_empty())
        .unwrap_or_else(|| "no error output".to_string());
    line.chars().take(200).collect()
}

fn parse(bytes: &[u8]) -> Result<SpeedtestResult> {
    let raw: SpeedtestOutput = serde_json::from_slice(bytes).context("parse speedtest JSON")?;
    let timestamp = raw
        .timestamp
        .as_deref()
        .and_then(|value| {
            time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339).ok()
        })
        .map(|value| value.unix_timestamp())
        .unwrap_or_else(crate::models::now_timestamp);
    let url = raw
        .result
        .as_ref()
        .and_then(|result| result.url.clone())
        .or_else(|| {
            raw.result
                .as_ref()
                .and_then(|result| result.id.clone())
                .map(|id| format!("https://www.speedtest.net/result/c/{id}"))
        })
        .context("speedtest result URL missing")?;
    Ok(SpeedtestResult {
        timestamp,
        url,
        download_mbps: raw
            .download
            .and_then(|value| value.bandwidth)
            .unwrap_or(0.0)
            * 8.0
            / 1_000_000.0,
        upload_mbps: raw.upload.and_then(|value| value.bandwidth).unwrap_or(0.0) * 8.0
            / 1_000_000.0,
        ping_ms: raw.ping.and_then(|value| value.latency).unwrap_or(0.0),
    })
}

pub fn load_last(path: &Path) -> Option<SpeedtestResult> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice::<SpeedtestResult>(&bytes)
        .ok()
        .filter(|result| result.validate().is_ok())
}

pub fn save_last(path: &Path, result: &SpeedtestResult) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(result)?)
        .with_context(|| format!("write {}", tmp.display()))?;
    fs::rename(tmp, path).with_context(|| format!("rename {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ookla_json() {
        let raw = br#"{
            "timestamp":"2026-11-29T17:00:00Z",
            "ping":{"latency":18.2},
            "download":{"bandwidth":106250000.0},
            "upload":{"bandwidth":90012500.0},
            "result":{"id":"abc","url":"https://www.speedtest.net/result/d/abc"}
        }"#;
        let result = parse(raw).unwrap();
        assert_eq!(result.download_mbps, 850.0);
        assert_eq!(result.upload_mbps, 720.1);
        assert_eq!(result.ping_ms, 18.2);
        assert!(result.url.ends_with("/abc"));
    }

    #[test]
    fn failure_reason_is_one_short_line() {
        let stderr = b"\n[error] Configuration - SSL connect error\nmore details\n";
        assert_eq!(
            failure_reason(stderr),
            "[error] Configuration - SSL connect error"
        );
        let long = "x".repeat(400);
        assert_eq!(failure_reason(long.as_bytes()).chars().count(), 200);
        assert_eq!(failure_reason(b""), "no error output");
    }
}
