use anyhow::{Context, Result};
use serde::Deserialize;
use std::{fs, path::PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Agent,
    Coordinator,
    Worker,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub mode: Mode,
    pub node_name: String,
    pub node_ip: String,
    pub coordinator_url: String,
    pub listen_addr: String,
    pub public_api_url: String,
    pub alert_chat_id: i64,
    pub state_dir: PathBuf,
    pub heartbeat_interval_secs: u64,
    pub stale_after_secs: u64,
    pub nodes: Vec<NodeDefinition>,
    pub speedtest: SpeedtestConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NodeDefinition {
    pub name: String,
    pub key: String,
    pub ip: String,
    pub wg_ip: String,
    pub priority: u8,
    pub flag: String,
    pub front_proxy_label: String,
    pub tunnels: Vec<TunnelDefinition>,
    pub services: NodeServices,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TunnelDefinition {
    pub label: String,
    pub proxy_contains: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NodeServices {
    pub remnanode: ServiceSpec,
    pub front_proxy: ServiceSpec,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServiceSpec {
    pub kind: ServiceKind,
    pub target: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServiceKind {
    Docker,
    Systemd,
    Tcp,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SpeedtestConfig {
    pub binary: PathBuf,
    pub nightly_msk: bool,
}

impl Config {
    pub fn load(path: &str) -> Result<Self> {
        let text = fs::read_to_string(path).with_context(|| format!("read config {path}"))?;
        let config: Self = toml::from_str(&text).with_context(|| format!("parse config {path}"))?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        if self.nodes.is_empty() {
            anyhow::bail!("at least one node definition is required");
        }
        let mut keys = std::collections::HashSet::new();
        for node in &self.nodes {
            if !keys.insert(node.key.clone()) {
                anyhow::bail!("duplicate node key {}", node.key);
            }
            node.wg_ip
                .parse::<std::net::IpAddr>()
                .with_context(|| format!("invalid wg_ip for {}", node.key))?;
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
            self.listen_addr
                .parse::<std::net::SocketAddr>()
                .with_context(|| "invalid listen_addr")?;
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
}
