use crate::{
    config::NodeDefinition,
    models::{msk_time, HealthState, Heartbeat, SpeedtestResult},
};

#[derive(Debug, Clone)]
pub struct TunnelView {
    pub label: String,
    pub state: HealthState,
}

#[derive(Debug, Clone)]
pub struct NodeView<'a> {
    pub definition: &'a NodeDefinition,
    pub heartbeat: Option<&'a Heartbeat>,
    pub stale: bool,
    pub wg_tunnels: Vec<TunnelView>,
    pub checker_tunnels: Vec<TunnelView>,
}

pub fn status(nodes: &[NodeView<'_>]) -> String {
    nodes
        .iter()
        .map(render_node)
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn render_node(node: &NodeView<'_>) -> String {
    let definition = node.definition;
    let mut warnings = Vec::new();
    let (cpu, ram, disk) = if let Some(heartbeat) = node.heartbeat {
        if heartbeat.metrics_available {
            (
                format!("{:.0}%", heartbeat.cpu_percent),
                format!(
                    "{}/{}",
                    format_gb(heartbeat.ram_used_bytes),
                    format_gb(heartbeat.ram_total_bytes)
                ),
                format!(
                    "{}/{}",
                    format_gb(heartbeat.disk_used_bytes),
                    format_gb(heartbeat.disk_total_bytes)
                ),
            )
        } else {
            ("n/a".to_string(), "n/a".to_string(), "n/a".to_string())
        }
    } else {
        warnings.push("worker down".to_string());
        ("n/a".to_string(), "n/a".to_string(), "n/a".to_string())
    };
    if node.stale {
        warnings.push("worker stale".to_string());
    }
    let wg_tunnels = node
        .wg_tunnels
        .iter()
        .map(|tunnel| {
            format!(
                "{} {}",
                tunnel.label,
                mark(
                    tunnel.state,
                    &mut warnings,
                    &format!("WG tunnel {}", tunnel.label)
                )
            )
        })
        .collect::<Vec<_>>()
        .join("﹒");
    let checker_tunnels = node
        .checker_tunnels
        .iter()
        .filter(|tunnel| tunnel.state != HealthState::Unknown)
        .map(|tunnel| {
            format!(
                "{} {}",
                tunnel.label,
                mark(
                    tunnel.state,
                    &mut warnings,
                    &format!("{} (xray-checker)", tunnel.label)
                )
            )
        })
        .collect::<Vec<_>>()
        .join("﹒");
    let checker_tunnels = if checker_tunnels.is_empty() {
        "n/a".to_string()
    } else {
        checker_tunnels
    };
    let (remnanode, front_proxy) = if let Some(heartbeat) = node.heartbeat {
        (
            service_mark(heartbeat.remnanode, "REMNANODE", &mut warnings),
            service_mark(
                heartbeat.front_proxy,
                &definition.front_proxy_label,
                &mut warnings,
            ),
        )
    } else {
        ("n/a".to_string(), "n/a".to_string())
    };
    let speedtest = node
        .heartbeat
        .and_then(|heartbeat| heartbeat.speedtest.as_ref())
        .map(render_speedtest)
        .unwrap_or_else(|| "never".to_string());
    let warning = if warnings.is_empty() {
        "✅ All checks healthy.".to_string()
    } else {
        format!("⚠️ {}.", warnings.join(", "))
    };
    format!(
        "╭ {}﹒{}﹒{}\n | CPU: {}﹒RAM: {}﹒DISK: {}\n | WG-TUNNELS: {}\n | XRAY-CHECKER: {}\n | REMNANODE: {}\n | {}: {}\n | SPEEDTEST {}\n╰ {}",
        definition.flag, definition.name, definition.ip, cpu, ram, disk, wg_tunnels, checker_tunnels, remnanode, definition.front_proxy_label, front_proxy, speedtest, warning
    )
}

fn service_mark(alive: bool, label: &str, warnings: &mut Vec<String>) -> String {
    if alive {
        format!("alive {}", mark(HealthState::Up, warnings, label))
    } else {
        format!("dead {}", mark(HealthState::Down, warnings, label))
    }
}

fn mark(state: HealthState, warnings: &mut Vec<String>, label: &str) -> String {
    match state {
        HealthState::Up => "✅".to_string(),
        HealthState::Down => {
            warnings.push(format!("{label} down"));
            "❌".to_string()
        }
        HealthState::Unknown => {
            warnings.push(format!("{label} unknown"));
            "❓".to_string()
        }
    }
}

fn render_speedtest(result: &SpeedtestResult) -> String {
    format!(
        "({})﹒{}﹒↓{:.0}Mbps ↑{:.0}Mbps {}ms",
        msk_time(result.timestamp)
            .format(time::macros::format_description!(
                "[day].[month].[year] [hour]:[minute]"
            ))
            .unwrap_or_else(|_| "invalid-time".to_string()),
        result.url,
        result.download_mbps,
        result.upload_mbps,
        result.ping_ms
    )
}

pub fn format_gb(bytes: u64) -> String {
    format!("{:.2}GB", bytes as f64 / 1_000_000_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{NodeDefinition, NodeServices, ServiceKind, ServiceSpec};

    fn definition() -> NodeDefinition {
        NodeDefinition {
            name: "SPB-1".to_string(),
            key: "RU-1".to_string(),
            ip: "203.0.113.11".to_string(),
            wg_ip: "10.8.0.6".to_string(),
            client_cert_sha256: "11".repeat(32),
            priority: 40,
            flag: "RU".to_string(),
            front_proxy_label: "NGINX".to_string(),
            tunnels: vec![],
            services: NodeServices {
                remnanode: ServiceSpec {
                    kind: ServiceKind::Process,
                    target: "rw-core".to_string(),
                },
                front_proxy: ServiceSpec {
                    kind: ServiceKind::Tcp,
                    target: "127.0.0.1:443".to_string(),
                },
            },
        }
    }

    #[test]
    fn renders_status_block() {
        let definition = definition();
        let view = NodeView {
            definition: &definition,
            heartbeat: None,
            stale: true,
            wg_tunnels: vec![TunnelView {
                label: "PL1".to_string(),
                state: HealthState::Up,
            }],
            checker_tunnels: vec![
                TunnelView {
                    label: "XHTTP".to_string(),
                    state: HealthState::Unknown,
                },
                TunnelView {
                    label: "HY2".to_string(),
                    state: HealthState::Up,
                },
            ],
        };
        let text = status(&[view]);
        assert!(text.contains("SPB-1"));
        assert!(text.contains("CPU: n/a"));
        assert!(text.contains("WG-TUNNELS: PL1 ✅"));
        assert!(text.contains("XRAY-CHECKER: HY2 ✅"));
        assert!(!text.contains("❓"));
        assert!(text.contains("worker down"));
    }
}
