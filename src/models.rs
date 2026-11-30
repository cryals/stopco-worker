use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, UtcOffset};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Heartbeat {
    pub node: String,
    pub ip: String,
    pub timestamp: i64,
    pub cpu_percent: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub disk_used_bytes: u64,
    pub disk_total_bytes: u64,
    #[serde(default = "default_metrics_available")]
    pub metrics_available: bool,
    pub remnanode: bool,
    pub front_proxy: bool,
    #[serde(default)]
    pub speedtest: Option<SpeedtestResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeedtestResult {
    pub timestamp: i64,
    pub url: String,
    pub download_mbps: f64,
    pub upload_mbps: f64,
    pub ping_ms: f64,
}

impl SpeedtestResult {
    pub fn validate(&self) -> Result<()> {
        let now = now_timestamp();
        if self.timestamp > now + 300 || self.timestamp < now - 60 * 60 * 24 * 30 {
            bail!("speedtest timestamp out of range");
        }
        let url =
            reqwest::Url::parse(&self.url).map_err(|_| anyhow::anyhow!("invalid speedtest URL"))?;
        if self.url.len() > 300
            || url.scheme() != "https"
            || url.host_str() != Some("www.speedtest.net")
            || !url.path().starts_with("/result/")
            || url.username() != ""
            || url.password().is_some()
            || url.port().is_some()
        {
            bail!("invalid speedtest URL");
        }
        for value in [self.download_mbps, self.upload_mbps, self.ping_ms] {
            if !value.is_finite() || !(0.0..=10_000_000.0).contains(&value) {
                bail!("invalid speedtest metric");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyInfo {
    #[serde(rename = "stableId")]
    pub stable_id: String,
    pub name: String,
    #[serde(rename = "groupName")]
    pub group_name: String,
    pub online: bool,
    #[serde(rename = "latencyMs")]
    pub latency_ms: u64,
    #[serde(rename = "lastCheck")]
    pub last_check: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyApiResponse {
    pub success: bool,
    pub data: Vec<ProxyInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Command {
    pub id: String,
    pub node: String,
    #[serde(default)]
    pub term: u64,
    pub kind: CommandKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Gossip {
    pub node: String,
    pub priority: u8,
    pub term: u64,
    pub leader: Option<String>,
    #[serde(default)]
    pub leader_term: Option<u64>,
    #[serde(default)]
    pub leader_seen_at: Option<i64>,
    pub telegram_offset: i64,
    #[serde(default)]
    pub speedtest_day: i64,
    #[serde(default)]
    pub speedtest_daily_count: u32,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoteRequest {
    pub term: u64,
    pub candidate: String,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoteResponse {
    pub term: u64,
    pub granted: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CommandKind {
    Speedtest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandResult {
    pub command_id: String,
    pub node: String,
    #[serde(default)]
    pub term: u64,
    pub result: Result<SpeedtestResult, String>,
}

#[derive(Debug, Clone)]
pub struct PeerIdentity {
    pub cert_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthState {
    Up,
    Down,
    Unknown,
}

fn default_metrics_available() -> bool {
    true
}

pub fn now_timestamp() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

pub fn msk_time(timestamp: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(timestamp)
        .unwrap_or_else(|_| OffsetDateTime::now_utc())
        .to_offset(UtcOffset::from_hms(3, 0, 0).expect("fixed offset"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_speedtest_result() {
        let result = SpeedtestResult {
            timestamp: now_timestamp(),
            url: "https://www.speedtest.net/result/c/abc".to_string(),
            download_mbps: 100.0,
            upload_mbps: 50.0,
            ping_ms: 10.0,
        };
        assert!(result.validate().is_ok());
    }

    #[test]
    fn rejects_non_finite_metrics() {
        let result = SpeedtestResult {
            timestamp: now_timestamp(),
            url: "https://www.speedtest.net/result/c/abc".to_string(),
            download_mbps: f64::NAN,
            upload_mbps: 50.0,
            ping_ms: 10.0,
        };
        assert!(result.validate().is_err());
    }

    #[test]
    fn rejects_untrusted_speedtest_url() {
        let result = SpeedtestResult {
            timestamp: now_timestamp(),
            url: "https://example.com/result/c/abc".to_string(),
            download_mbps: 100.0,
            upload_mbps: 50.0,
            ping_ms: 10.0,
        };
        assert!(result.validate().is_err());
    }
}
