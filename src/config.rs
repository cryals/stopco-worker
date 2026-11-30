use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Agent,
    Coordinator,
    #[default]
    Worker,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub mode: Mode,
    pub node_name: String,
    #[serde(default)]
    pub node_ip: String,
    #[serde(default)]
    pub coordinator_url: String,
    #[serde(default)]
    pub listen_addr: String,
    pub public_api_url: String,
    pub alert_chat_id: i64,
    pub authorized_chat_ids: Vec<i64>,
    #[serde(default)]
    pub authorized_user_ids: Vec<i64>,
    #[serde(default = "default_speedtest_daily_limit")]
    pub speedtest_daily_limit: u32,
    #[serde(default = "default_state_dir")]
    pub state_dir: PathBuf,
    #[serde(default = "default_heartbeat_interval")]
    pub heartbeat_interval_secs: u64,
    #[serde(default = "default_stale_after")]
    pub stale_after_secs: u64,
    pub nodes: Vec<NodeDefinition>,
    #[serde(default)]
    pub speedtest: SpeedtestConfig,
    #[serde(default)]
    pub updates: UpdatesConfig,
    #[serde(default)]
    pub metrics: MetricsConfig,
    #[serde(default)]
    pub observability: ObservabilityConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeDefinition {
    #[serde(default)]
    pub name: String,
    pub key: String,
    pub ip: String,
    pub wg_ip: String,
    pub client_cert_sha256: String,
    pub priority: u8,
    #[serde(default = "default_flag")]
    pub flag: String,
    #[serde(default = "default_front_proxy_label")]
    pub front_proxy_label: String,
    #[serde(default)]
    pub tunnels: Vec<TunnelDefinition>,
    #[serde(default)]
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

impl Default for NodeServices {
    fn default() -> Self {
        Self {
            remnanode: ServiceSpec {
                kind: ServiceKind::Process,
                target: "rw-core".to_string(),
            },
            front_proxy: ServiceSpec {
                kind: ServiceKind::Tcp,
                target: "127.0.0.1:443".to_string(),
            },
        }
    }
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
    #[serde(default = "default_speedtest_binary")]
    pub binary: PathBuf,
    #[serde(default = "default_speedtest_nightly")]
    pub nightly_msk: bool,
}

impl Default for SpeedtestConfig {
    fn default() -> Self {
        Self {
            binary: default_speedtest_binary(),
            nightly_msk: default_speedtest_nightly(),
        }
    }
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MetricsConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub listen_addr: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    #[default]
    Text,
    Json,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObservabilityConfig {
    #[serde(default)]
    pub log_format: LogFormat,
    #[serde(default)]
    pub otlp_endpoint: String,
}

fn default_speedtest_daily_limit() -> u32 {
    20
}

fn default_state_dir() -> PathBuf {
    PathBuf::from("/var/lib/stopco-worker")
}

fn default_heartbeat_interval() -> u64 {
    15
}

fn default_stale_after() -> u64 {
    45
}

fn default_flag() -> String {
    "🛰️".to_string()
}

fn default_front_proxy_label() -> String {
    "NGINX".to_string()
}

fn default_speedtest_binary() -> PathBuf {
    PathBuf::from("/usr/local/bin/speedtest")
}

fn default_speedtest_nightly() -> bool {
    true
}

fn default_updates_enabled() -> bool {
    true
}

impl Config {
    pub fn parse(text: &str) -> Result<Self> {
        let mut config: Self = toml::from_str(text).context("parse TOML config")?;
        config.apply_defaults()?;
        config.validate()?;
        Ok(config)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text =
            fs::read_to_string(path).with_context(|| format!("read config {}", path.display()))?;
        Self::parse(&text)
            .with_context(|| format!("load config {}", path.display()))
            .map_err(|error| anyhow::anyhow!(terminal_safe(&format!("{error:#}"))))
    }

    fn apply_defaults(&mut self) -> Result<()> {
        if self.node_name.trim().is_empty() {
            bail!("node_name is required. Set it to one of the keys in [[nodes]].");
        }
        let local = self
            .nodes
            .iter()
            .find(|node| node.key == self.node_name)
            .with_context(|| {
                format!(
                    "node_name '{}' is not present in [[nodes]]. Available keys: {}.",
                    self.node_name,
                    self.nodes
                        .iter()
                        .map(|node| node.key.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?;
        if self.node_ip.trim().is_empty() {
            self.node_ip = local.ip.clone();
        }
        if self.coordinator_url.trim().is_empty() {
            self.coordinator_url = format!("https://{}:8787", local.wg_ip);
        }
        if self.listen_addr.trim().is_empty() {
            self.listen_addr = format!("{}:8787", local.wg_ip);
        }
        if self.metrics.enabled && self.metrics.listen_addr.trim().is_empty() {
            self.metrics.listen_addr = format!("{}:9090", local.wg_ip);
        }
        for node in &mut self.nodes {
            if node.name.trim().is_empty() {
                node.name = node.key.clone();
            }
            if node.flag.trim().is_empty() {
                node.flag = default_flag();
            }
            if node.front_proxy_label.trim().is_empty() {
                node.front_proxy_label = default_front_proxy_label();
            }
        }
        Ok(())
    }

    pub fn validation_errors(&self) -> Vec<String> {
        let mut errors = Vec::new();
        if self.nodes.is_empty() {
            errors.push("At least one [[nodes]] block is required.".to_string());
        }
        let mut keys = std::collections::HashSet::new();
        let mut certificates = std::collections::HashSet::new();
        let mut wireguard_ips = std::collections::HashSet::new();
        let mut public_ips = std::collections::HashSet::new();
        let mut priorities = std::collections::HashSet::new();
        for node in &self.nodes {
            if !valid_node_key(&node.key) {
                errors.push(format!(
                    "Node key '{}' must be 2-32 ASCII letters, digits, '-' or '_', and cannot start with '-'.",
                    node.key
                ));
            }
            if !keys.insert(node.key.clone()) {
                errors.push(format!(
                    "Node key '{}' is duplicated. Every node needs a unique key.",
                    node.key
                ));
            }
            if let Err(error) = node.wg_ip.parse::<std::net::Ipv4Addr>() {
                errors.push(format!(
                    "wg_ip for {} must be an IPv4 address such as 10.8.0.1. {error}",
                    node.key
                ));
            }
            if let Err(error) = node.ip.parse::<std::net::Ipv4Addr>() {
                errors.push(format!(
                    "ip for {} must be a public IPv4 address such as 203.0.113.10. {error}",
                    node.key
                ));
            }
            if !wireguard_ips.insert(node.wg_ip.clone()) {
                errors.push(format!(
                    "WireGuard IP {} is used by more than one node.",
                    node.wg_ip
                ));
            }
            if !public_ips.insert(node.ip.clone()) {
                errors.push(format!(
                    "Public IP {} is used by more than one node.",
                    node.ip
                ));
            }
            if !priorities.insert(node.priority) {
                errors.push(format!(
                    "Priority {} is used by more than one node. Use a unique priority for election order.",
                    node.priority
                ));
            }
            if node.client_cert_sha256.len() != 64
                || !node
                    .client_cert_sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                errors.push(format!(
                    "client_cert_sha256 for {} must contain exactly 64 hexadecimal characters. Calculate it with: openssl x509 -in client-cert.pem -outform DER | sha256sum",
                    node.key
                ));
            }
            if !certificates.insert(node.client_cert_sha256.to_ascii_lowercase()) {
                errors.push(format!(
                    "Client certificate for {} is duplicated.",
                    node.key
                ));
            }
            if node.name.trim().is_empty()
                || node.name.trim().len() > 64
                || node.name.chars().any(char::is_control)
            {
                errors.push(format!(
                    "Node name for {} must contain 1-64 characters without control characters.",
                    node.key
                ));
            }
            if node.flag.trim().is_empty()
                || node.flag.len() > 16
                || node.flag.chars().any(char::is_control)
            {
                errors.push(format!(
                    "Flag for {} must contain 1-16 bytes without control characters.",
                    node.key
                ));
            }
            if node.front_proxy_label.trim().is_empty()
                || node.front_proxy_label.trim().len() > 32
                || node.front_proxy_label.chars().any(char::is_control)
            {
                errors.push(format!(
                    "front_proxy_label for {} must contain 1-32 characters without control characters.",
                    node.key
                ));
            }
            let mut tunnel_labels = std::collections::HashSet::new();
            for tunnel in &node.tunnels {
                if tunnel.label.trim().is_empty()
                    || tunnel.label.trim().len() > 32
                    || tunnel.proxy_contains.trim().is_empty()
                    || tunnel.proxy_contains.trim().len() > 128
                    || tunnel.label.chars().any(char::is_control)
                    || tunnel.proxy_contains.chars().any(char::is_control)
                    || !tunnel_labels.insert(tunnel.label.trim().to_string())
                {
                    errors.push(format!(
                        "Tunnel '{}' for {} needs a unique 1-32 character label and a 1-128 character proxy_contains value.",
                        tunnel.label, node.key
                    ));
                }
            }
            for (label, service) in [
                ("remnanode", &node.services.remnanode),
                ("front_proxy", &node.services.front_proxy),
            ] {
                if service.target.trim().is_empty() || service.target.chars().any(char::is_control)
                {
                    errors.push(format!(
                        "services.{label}.target for {} must be non-empty and contain no control characters.",
                        node.key
                    ));
                }
            }
        }
        if self.authorized_chat_ids.is_empty() {
            errors.push("authorized_chat_ids is empty. Add the Telegram chat ID that may use /status and /speedtest.".to_string());
        }
        if self.authorized_user_ids.is_empty() {
            errors.push("authorized_user_ids is empty. Add the Telegram user ID that may use /status and /speedtest.".to_string());
        }
        if self.authorized_chat_ids.contains(&0) {
            errors.push(
                "authorized_chat_ids cannot contain 0. Use a real Telegram chat ID.".to_string(),
            );
        }
        if self.authorized_user_ids.iter().any(|id| *id <= 0) {
            errors.push("authorized_user_ids must contain positive Telegram user IDs.".to_string());
        }
        if self.alert_chat_id == 0 {
            errors.push(
                "alert_chat_id cannot be 0. Set the chat where alerts should be sent.".to_string(),
            );
        }
        if self.speedtest_daily_limit == 0 {
            errors.push("speedtest_daily_limit must be greater than 0.".to_string());
        }
        if self.state_dir.as_os_str().is_empty() {
            errors.push("state_dir cannot be empty.".to_string());
        }
        if !keys.contains(&self.node_name) {
            errors.push(format!(
                "node_name '{}' is not present in [[nodes]]. Available keys: {}.",
                self.node_name,
                self.nodes
                    .iter()
                    .map(|node| node.key.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if let Err(error) = self.node_ip.parse::<std::net::Ipv4Addr>() {
            errors.push(format!("node_ip must be an IPv4 address. {error}"));
        }
        if !valid_https_url(&self.coordinator_url) {
            errors.push(
                "coordinator_url must be a valid HTTPS URL without embedded credentials."
                    .to_string(),
            );
        }
        if !valid_https_url(&self.public_api_url) {
            errors.push(
                "public_api_url must be a valid HTTPS URL without embedded credentials."
                    .to_string(),
            );
        }
        if matches!(self.mode, Mode::Coordinator | Mode::Worker) {
            match self.listen_addr.parse::<std::net::SocketAddr>() {
                Ok(address) => {
                    if address.port() == 0 {
                        errors.push(
                            "listen_addr cannot use port 0. Use a real port such as 8787."
                                .to_string(),
                        );
                    }
                    if let Some(local) = self.nodes.iter().find(|node| node.key == self.node_name) {
                        if address.ip().to_string() != local.wg_ip {
                            errors.push(format!(
                                "listen_addr must use the local WireGuard IP {}. Remove listen_addr to use the default automatically.",
                                local.wg_ip
                            ));
                        }
                    }
                }
                Err(error) => {
                    errors.push(format!("listen_addr must look like 10.8.0.1:8787. {error}"))
                }
            }
        }
        if self.metrics.enabled {
            if matches!(self.mode, Mode::Agent) {
                errors
                    .push("metrics are only supported in worker or coordinator mode.".to_string());
            }
            match self.metrics.listen_addr.parse::<std::net::SocketAddr>() {
                Ok(address) => {
                    if address.port() == 0 {
                        errors.push(
                            "metrics.listen_addr cannot use port 0. Use a real port such as 9090."
                                .to_string(),
                        );
                    }
                    if let Some(local) = self.nodes.iter().find(|node| node.key == self.node_name) {
                        if address.ip().to_string() != local.wg_ip {
                            errors.push(format!(
                                "metrics.listen_addr must use the local WireGuard IP {}.",
                                local.wg_ip
                            ));
                        }
                    }
                    if self.listen_addr.parse::<std::net::SocketAddr>().ok() == Some(address) {
                        errors.push(
                            "metrics.listen_addr must differ from the mTLS listen_addr."
                                .to_string(),
                        );
                    }
                }
                Err(error) => errors.push(format!(
                    "metrics.listen_addr must look like 10.8.0.1:9090. {error}"
                )),
            }
        }
        if !self.observability.otlp_endpoint.is_empty()
            && !valid_otlp_endpoint(&self.observability.otlp_endpoint)
        {
            errors.push(
                "observability.otlp_endpoint must be an HTTP(S) base URL without credentials, query, fragment, or path."
                    .to_string(),
            );
        }
        if self.heartbeat_interval_secs == 0 || self.stale_after_secs == 0 {
            errors.push(
                "heartbeat_interval_secs and stale_after_secs must be greater than 0.".to_string(),
            );
        } else if self.stale_after_secs < self.heartbeat_interval_secs {
            errors.push(
                "stale_after_secs must be at least heartbeat_interval_secs, otherwise healthy nodes may be marked stale."
                    .to_string(),
            );
        }
        errors
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(error) = self.validation_errors().first() {
            bail!("{error}");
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

fn valid_node_key(key: &str) -> bool {
    key.len() >= 2
        && key.len() <= 32
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        && !key.starts_with('-')
}

fn valid_https_url(value: &str) -> bool {
    reqwest::Url::parse(value)
        .map(|url| {
            url.scheme() == "https"
                && url.host_str().is_some()
                && url.port() != Some(0)
                && url.username().is_empty()
                && url.password().is_none()
        })
        .unwrap_or(false)
}

fn valid_otlp_endpoint(value: &str) -> bool {
    reqwest::Url::parse(value)
        .map(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some()
                && url.port() != Some(0)
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && matches!(url.path(), "" | "/")
        })
        .unwrap_or(false)
}

fn terminal_safe(value: &str) -> String {
    let mut output = String::new();
    for character in value.chars().take(2048) {
        if character.is_control() {
            output.push_str(&format!("\\u{{{:x}}}", character as u32));
        } else {
            output.push(character);
        }
    }
    if value.chars().count() > 2048 {
        output.push_str("...");
    }
    output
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
        let config = Config::parse(include_str!("../deploy/config.example.toml"))
            .expect("parse example config");
        assert_eq!(config.nodes.len(), 5);
        assert_eq!(config.local_node().key, "DE-1");
    }

    #[test]
    fn minimal_config_uses_defaults() {
        let config = Config::parse(include_str!("../deploy/config.minimal.toml"))
            .expect("parse minimal config");
        assert_eq!(config.mode, Mode::Worker);
        assert_eq!(config.node_ip, "203.0.113.10");
        assert_eq!(config.coordinator_url, "https://10.8.0.1:8787");
        assert_eq!(config.listen_addr, "10.8.0.1:8787");
        assert_eq!(config.heartbeat_interval_secs, 15);
        assert_eq!(config.stale_after_secs, 45);
        assert_eq!(config.speedtest_daily_limit, 20);
        assert!(config.updates.enabled);
        assert!(!config.metrics.enabled);
        assert!(config.metrics.listen_addr.is_empty());
        assert_eq!(config.observability.log_format, LogFormat::Text);
        assert!(config.observability.otlp_endpoint.is_empty());
        assert!(config.speedtest.nightly_msk);
        assert_eq!(config.local_node().name, "HOME-1");
        assert_eq!(config.local_node().flag, "🛰️");
        assert_eq!(config.local_node().front_proxy_label, "NGINX");
        assert!(config.local_node().tunnels.is_empty());
        assert_eq!(config.local_node().services.remnanode.target, "rw-core");
        assert_eq!(
            config.local_node().services.front_proxy.target,
            "127.0.0.1:443"
        );
    }

    #[test]
    fn legacy_full_config_keeps_explicit_values() {
        let config = Config::parse(include_str!("../deploy/config.example.toml"))
            .expect("parse legacy config");
        assert_eq!(config.node_ip, "203.0.113.14");
        assert_eq!(config.coordinator_url, "https://10.8.0.1:8787");
        assert_eq!(config.listen_addr, "10.8.0.1:8787");
        assert_eq!(config.local_node().name, "DE-1");
    }

    #[test]
    fn rejects_public_listener() {
        let text = include_str!("../deploy/config.example.toml").replace(
            "listen_addr = \"10.8.0.1:8787\"",
            "listen_addr = \"0.0.0.0:8787\"",
        );
        let config = Config::parse(&text).expect_err("public listener must fail");
        assert!(config.to_string().contains("local WireGuard IP"));
    }

    #[test]
    fn rejects_ipv6_node_addresses() {
        let text = include_str!("../deploy/config.example.toml")
            .replace("wg_ip = \"10.8.0.5\"", "wg_ip = \"fd00::5\"");
        let error = Config::parse(&text).expect_err("IPv6 must fail");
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
            assert!(
                Config::parse(&base.replace(from, to)).is_err(),
                "replacement {from} -> {to}"
            );
        }
    }

    #[test]
    fn rejects_duplicate_certificate_identity() {
        let text = include_str!("../deploy/config.example.toml").replace(
            "2222222222222222222222222222222222222222222222222222222222222222",
            "1111111111111111111111111111111111111111111111111111111111111111",
        );
        assert!(Config::parse(&text).is_err());
    }

    #[test]
    fn rejects_path_like_node_keys() {
        let text = include_str!("../deploy/config.minimal.toml")
            .replace("node_name = \"HOME-1\"", "node_name = \"../../tmp\"")
            .replace("key = \"HOME-1\"", "key = \"../../tmp\"");
        let error = Config::parse(&text).expect_err("unsafe node key must fail");
        assert!(error.to_string().contains("Node key"));
    }

    #[test]
    fn terminal_errors_escape_control_characters() {
        let safe = terminal_safe("node\u{1b}[31m\nforged");
        assert!(safe.contains("\\u{1b}"));
        assert!(safe.contains("\\u{a}"));
        assert!(!safe.contains('\u{1b}'));
        assert!(!safe.contains('\n'));
    }

    #[test]
    fn rejects_control_characters_in_user_facing_fields() {
        let text = include_str!("../deploy/config.minimal.toml").replace(
            "key = \"HOME-1\"",
            "name = \"HOME\\u001b[31m\"\nkey = \"HOME-1\"",
        );
        assert!(Config::parse(&text).is_err());
    }

    #[test]
    fn rejects_https_urls_with_port_zero() {
        let text = include_str!("../deploy/config.minimal.toml").replace(
            "https://xray.example.com/api",
            "https://xray.example.com:0/api",
        );
        assert!(Config::parse(&text).is_err());
    }

    #[test]
    fn rejects_https_urls_with_embedded_credentials() {
        let text = include_str!("../deploy/config.minimal.toml").replace(
            "https://xray.example.com/api",
            "https://user:pass@xray.example.com/api",
        );
        let error = Config::parse(&text).expect_err("URL credentials must fail");
        assert!(error.to_string().contains("without embedded credentials"));
    }

    #[test]
    fn metrics_listener_defaults_to_local_wireguard() {
        let text = include_str!("../deploy/config.minimal.toml")
            .replace("[[nodes]]", "[metrics]\nenabled = true\n\n[[nodes]]");
        let config = Config::parse(&text).expect("parse metrics config");
        assert!(config.metrics.enabled);
        assert_eq!(config.metrics.listen_addr, "10.8.0.1:9090");
    }

    #[test]
    fn rejects_metrics_listener_outside_wireguard() {
        let text = include_str!("../deploy/config.minimal.toml").replace(
            "[[nodes]]",
            "[metrics]\nenabled = true\nlisten_addr = \"0.0.0.0:9090\"\n\n[[nodes]]",
        );
        let error = Config::parse(&text).expect_err("public metrics listener must fail");
        assert!(error.to_string().contains("metrics.listen_addr must use"));
    }

    #[test]
    fn rejects_metrics_listener_on_mtls_port() {
        let text = include_str!("../deploy/config.minimal.toml").replace(
            "[[nodes]]",
            "[metrics]\nenabled = true\nlisten_addr = \"10.8.0.1:8787\"\n\n[[nodes]]",
        );
        let error = Config::parse(&text).expect_err("shared listener must fail");
        assert!(error.to_string().contains("must differ"));
    }

    #[test]
    fn rejects_metrics_in_legacy_agent_mode() {
        let text = include_str!("../deploy/config.minimal.toml").replace(
            "[[nodes]]",
            "mode = \"agent\"\n[metrics]\nenabled = true\n\n[[nodes]]",
        );
        let error = Config::parse(&text).expect_err("agent metrics must fail");
        assert!(error.to_string().contains("only supported"));
    }

    #[test]
    fn accepts_json_logs_and_otlp_base_url() {
        let text = include_str!("../deploy/config.minimal.toml").replace(
            "[[nodes]]",
            "[observability]\nlog_format = \"json\"\notlp_endpoint = \"http://10.8.0.1:4318\"\n\n[[nodes]]",
        );
        let config = Config::parse(&text).expect("parse observability config");
        assert_eq!(config.observability.log_format, LogFormat::Json);
        assert_eq!(config.observability.otlp_endpoint, "http://10.8.0.1:4318");
    }

    #[test]
    fn rejects_unsafe_otlp_endpoints() {
        for endpoint in [
            "ftp://collector:4318",
            "http://user:pass@collector:4318",
            "http://collector:0",
            "http://collector:4318/v1/traces",
            "http://collector:4318?token=secret",
            "http://collector:4318#fragment",
        ] {
            let insertion = format!(
                "[observability]\notlp_endpoint = \"{endpoint}\"\n\n[[nodes]]"
            );
            let text = include_str!("../deploy/config.minimal.toml")
                .replace("[[nodes]]", &insertion);
            assert!(
                Config::parse(&text).is_err(),
                "endpoint must be rejected: {endpoint}"
            );
        }
    }
}
