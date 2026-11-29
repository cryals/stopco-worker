use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};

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
    pub term: u64,
    pub kind: CommandKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Gossip {
    pub node: String,
    pub priority: u8,
    pub term: u64,
    pub leader: Option<String>,
    pub telegram_offset: i64,
    pub timestamp: i64,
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
    pub result: Result<SpeedtestResult, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthState {
    Up,
    Down,
    Unknown,
}

pub fn now_timestamp() -> i64 {
    Utc::now().timestamp()
}

pub fn msk_time(timestamp: i64) -> DateTime<FixedOffset> {
    DateTime::<Utc>::from_timestamp(timestamp, 0)
        .unwrap_or_else(Utc::now)
        .with_timezone(&FixedOffset::east_opt(3 * 3600).expect("fixed offset"))
}
