use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Agent,
    Coordinator,
    Worker,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub mode: Mode,
    pub node_name: String,
    pub node_ip: String,
    pub coordinator_url: String,
    pub listen_addr: String,
    pub public_api_url: String,
    pub alert_chat_id: i64,
    pub authorized_chat_ids: Vec<i64>,
    #[serde(default)]
    pub authorized_user_ids: Vec<i64>,
    pub speedtest_daily_limit: u32,
    pub state_dir: PathBuf,
    pub heartbeat_interval_secs: u64,
    pub stale_after_secs: u64,
    pub nodes: Vec<NodeDefinition>,
    pub speedtest: SpeedtestConfig,
    #[serde(default)]
    pub updates: UpdatesConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeDefinition {
    pub name: String,
    pub key: String,
    pub ip: String,
    pub wg_ip: String,
    pub client_cert_sha256: String,
    pub priority: u8,
    pub flag: String,
    pub front_proxy_label: String,
    pub tunnels: Vec<TunnelDefinition>,
    pub services: NodeServices,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelDefinition {
    pub label: String,
    pub proxy_contains: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeServices {
    pub remnanode: ServiceSpec,
    pub front_proxy: ServiceSpec,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServiceSpec {
    pub kind: ServiceKind,
    pub target: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServiceKind {
    Process,
    Systemd,
    Tcp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeedtestConfig {
    pub binary: PathBuf,
    pub nightly_msk: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdatesConfig {
    #[serde(default = "default_updates_enabled")]
    pub enabled: bool,
}

impl Default for UpdatesConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

fn default_updates_enabled() -> bool {
    true
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            fs::read_to_string(path).with_context(|| format!("read config {}", path.display()))?;
        let config: Self =
            toml::from_str(&text).with_context(|| format!("parse config {}", path.display()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        if self.nodes.is_empty() {
            anyhow::bail!("at least one node definition is required");
        }
        let mut keys = std::collections::HashSet::new();
        let mut certificates = std::collections::HashSet::new();
        let mut wireguard_ips = std::collections::HashSet::new();
        let mut public_ips = std::collections::HashSet::new();
        let mut priorities = std::collections::HashSet::new();
        for node in &self.nodes {
            if !keys.insert(node.key.clone()) {
                anyhow::bail!("duplicate node key {}", node.key);
            }
            node.wg_ip
                .parse::<std::net::Ipv4Addr>()
                .with_context(|| format!("wg_ip must be IPv4 for {}", node.key))?;
            node.ip
                .parse::<std::net::Ipv4Addr>()
                .with_context(|| format!("public ip must be IPv4 for {}", node.key))?;
            if !wireguard_ips.insert(node.wg_ip.clone()) {
                anyhow::bail!("duplicate WireGuard IP for {}", node.key);
            }
            if !public_ips.insert(node.ip.clone()) {
                anyhow::bail!("duplicate public IP for {}", node.key);
            }
            if !priorities.insert(node.priority) {
                anyhow::bail!("duplicate node priority for {}", node.key);
            }
            if node.client_cert_sha256.len() != 64
                || !node
                    .client_cert_sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                anyhow::bail!("invalid client_cert_sha256 for {}", node.key);
            }
            if !certificates.insert(node.client_cert_sha256.to_ascii_lowercase()) {
                anyhow::bail!("duplicate client certificate for {}", node.key);
            }
        }
        if self.authorized_chat_ids.is_empty() {
            anyhow::bail!("at least one authorized chat is required");
        }
        if self.authorized_user_ids.is_empty() {
            anyhow::bail!("at least one authorized user is required");
        }
        if self.speedtest_daily_limit == 0 {
            anyhow::bail!("speedtest_daily_limit must be positive");
        }
        if !keys.contains(&self.node_name) {
            anyhow::bail!("node_name {} is not present in nodes", self.node_name);
        }
        if !self.coordinator_url.starts_with("https://") {
            anyhow::bail!("coordinator_url must use https");
        }
        if !self.public_api_url.starts_with("https://") {
            anyhow::bail!("public_api_url must use https");
        }
        if matches!(self.mode, Mode::Coordinator | Mode::Worker) {
            let listen_addr = self
                .listen_addr
                .parse::<std::net::SocketAddr>()
                .with_context(|| "invalid listen_addr")?;
            let local = self.local_node();
            if listen_addr.ip().to_string() != local.wg_ip {
                anyhow::bail!("listen_addr must use the local WireGuard address");
            }
        }
        if self.heartbeat_interval_secs == 0 || self.stale_after_secs == 0 {
            anyhow::bail!("heartbeat and stale intervals must be positive");
        }
        Ok(())
    }

    pub fn local_node(&self) -> &NodeDefinition {
        self.nodes
            .iter()
            .find(|node| node.key == self.node_name)
            .expect("validated node_name")
    }

    pub fn peer_urls(&self) -> Vec<(String, String)> {
        self.nodes
            .iter()
            .filter(|node| node.key != self.node_name)
            .map(|node| (node.key.clone(), format!("https://{}:8787", node.wg_ip)))
            .collect()
    }
}

pub fn read_secret(env_name: &str, file_name: &str) -> Result<String> {
    if let Ok(value) = std::env::var(env_name) {
        let value = value.trim().to_string();
        if !value.is_empty() {
            return Ok(value);
        }
    }
    let dir = std::env::var("CREDENTIALS_DIRECTORY").context("CREDENTIALS_DIRECTORY is not set")?;
    let path = PathBuf::from(dir).join(file_name);
    let value = fs::read_to_string(&path)
        .with_context(|| format!("read credential {}", path.display()))?
        .trim()
        .to_string();
    if value.is_empty() {
        anyhow::bail!("credential {} is empty", path.display());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_is_valid() {
        let config: Config = toml::from_str(include_str!("../deploy/config.example.toml"))
            .expect("parse example config");
        config.validate().expect("validate example config");
        assert_eq!(config.nodes.len(), 5);
        assert_eq!(config.local_node().key, "DE-1");
    }

    #[test]
    fn rejects_public_listener() {
        let text = include_str!("../deploy/config.example.toml").replace(
            "listen_addr = \"10.8.0.1:8787\"",
            "listen_addr = \"0.0.0.0:8787\"",
        );
        let config: Config = toml::from_str(&text).expect("parse config");
        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_ipv6_node_addresses() {
        let text = include_str!("../deploy/config.example.toml")
            .replace("wg_ip = \"10.8.0.5\"", "wg_ip = \"fd00::5\"");
        let config: Config = toml::from_str(&text).expect("parse config");
        let error = config.validate().expect_err("IPv6 must fail");
        assert!(error.to_string().contains("IPv4"));
    }

    #[test]
    fn rejects_duplicate_network_and_priority_values() {
        let base = include_str!("../deploy/config.example.toml");
        for (from, to) in [
            ("wg_ip = \"10.8.0.5\"", "wg_ip = \"10.8.0.6\""),
            ("ip = \"203.0.113.12\"", "ip = \"203.0.113.11\""),
            ("priority = 50", "priority = 40"),
        ] {
            let config: Config = toml::from_str(&base.replace(from, to)).expect("parse config");
            assert!(config.validate().is_err(), "replacement {from} -> {to}");
        }
    }

    #[test]
    fn rejects_duplicate_certificate_identity() {
        let text = include_str!("../deploy/config.example.toml").replace(
            "2222222222222222222222222222222222222222222222222222222222222222",
            "1111111111111111111111111111111111111111111111111111111111111111",
        );
        let config: Config = toml::from_str(&text).expect("parse config");
        assert!(config.validate().is_err());
    }
}
