use crate::{
    coordinator::Coordinator,
    models::{HealthState, Heartbeat},
};
use anyhow::{Context, Result};
use axum::{
    extract::State,
    response::IntoResponse,
    routing::{get, Router},
};
use std::{fmt::Write as _, net::SocketAddr, sync::Arc};
use tokio::net::TcpListener;

const CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

pub(crate) struct Snapshot {
    pub node_id: String,
    pub version: String,
    pub mode: String,
    pub leader: Option<String>,
    pub term: u64,
    pub proxy_api_up: bool,
    pub mesh_nodes_alive: usize,
    pub mesh_nodes_total: usize,
    pub nodes: Vec<NodeSnapshot>,
}

pub(crate) struct NodeSnapshot {
    pub node_id: String,
    pub up: bool,
    pub heartbeat: Option<Heartbeat>,
    pub tunnels: Vec<TunnelSnapshot>,
}

pub(crate) struct TunnelSnapshot {
    pub name: String,
    pub state: HealthState,
}

pub(crate) async fn serve(address: SocketAddr, shared: Arc<Coordinator>) -> Result<()> {
    let listener = TcpListener::bind(address)
        .await
        .context("bind Prometheus metrics listener")?;
    let app = Router::new()
        .route("/metrics", get(metrics_handler))
        .with_state(shared);
    axum::serve(listener, app)
        .await
        .context("serve Prometheus metrics")?;
    Ok(())
}

async fn metrics_handler(State(shared): State<Arc<Coordinator>>) -> impl IntoResponse {
    let snapshot = shared.prometheus_snapshot().await;
    ([("content-type", CONTENT_TYPE)], render(&snapshot))
}

pub(crate) fn render(snapshot: &Snapshot) -> String {
    let mut output = String::with_capacity(8192);
    macro_rules! line {
        ($($argument:tt)*) => {
            let _ = writeln!(output, $($argument)*);
        };
    }

    line!("# HELP stopco_worker_info Build information.");
    line!("# TYPE stopco_worker_info gauge");
    line!(
        "stopco_worker_info{{node_id=\"{}\",version=\"{}\",mode=\"{}\"}} 1",
        escape_label(&snapshot.node_id),
        escape_label(&snapshot.version),
        escape_label(&snapshot.mode)
    );
    line!("# HELP stopco_mesh_nodes_alive Number of mesh nodes with fresh heartbeats.");
    line!("# TYPE stopco_mesh_nodes_alive gauge");
    line!("stopco_mesh_nodes_alive {}", snapshot.mesh_nodes_alive);
    line!("# HELP stopco_mesh_nodes_total Number of configured mesh nodes.");
    line!("# TYPE stopco_mesh_nodes_total gauge");
    line!("stopco_mesh_nodes_total {}", snapshot.mesh_nodes_total);
    line!("# HELP stopco_proxy_api_up Whether the Proxy API snapshot is fresh.");
    line!("# TYPE stopco_proxy_api_up gauge");
    line!("stopco_proxy_api_up {}", u8::from(snapshot.proxy_api_up));
    line!("# HELP stopco_election_term Current election term.");
    line!("# TYPE stopco_election_term gauge");
    line!("stopco_election_term {}", snapshot.term);

    line!("# HELP stopco_node_info Static node information.");
    line!("# TYPE stopco_node_info gauge");
    for node in &snapshot.nodes {
        line!(
            "stopco_node_info{{node_id=\"{}\",is_leader=\"{}\"}} 1",
            escape_label(&node.node_id),
            snapshot.leader.as_deref() == Some(node.node_id.as_str())
        );
    }

    line!("# HELP stopco_node_up Whether the node heartbeat is fresh.");
    line!("# TYPE stopco_node_up gauge");
    for node in &snapshot.nodes {
        line!(
            "stopco_node_up{{node_id=\"{}\"}} {}",
            escape_label(&node.node_id),
            u8::from(node.up)
        );
    }

    line!("# HELP stopco_node_metrics_available Whether system metrics were collected.");
    line!("# TYPE stopco_node_metrics_available gauge");
    line!("# HELP stopco_cpu_usage_percent CPU usage percent.");
    line!("# TYPE stopco_cpu_usage_percent gauge");
    line!("# HELP stopco_memory_usage_bytes Memory usage bytes.");
    line!("# TYPE stopco_memory_usage_bytes gauge");
    line!("# HELP stopco_memory_total_bytes Memory total bytes.");
    line!("# TYPE stopco_memory_total_bytes gauge");
    line!("# HELP stopco_disk_usage_bytes Disk usage bytes.");
    line!("# TYPE stopco_disk_usage_bytes gauge");
    line!("# HELP stopco_disk_total_bytes Disk total bytes.");
    line!("# TYPE stopco_disk_total_bytes gauge");
    for node in &snapshot.nodes {
        let Some(heartbeat) = &node.heartbeat else {
            continue;
        };
        let node_id = escape_label(&node.node_id);
        line!(
            "stopco_node_metrics_available{{node_id=\"{node_id}\"}} {}",
            u8::from(heartbeat.metrics_available)
        );
        if heartbeat.metrics_available {
            line!(
                "stopco_cpu_usage_percent{{node_id=\"{node_id}\"}} {}",
                finite(heartbeat.cpu_percent as f64)
            );
            line!(
                "stopco_memory_usage_bytes{{node_id=\"{node_id}\"}} {}",
                heartbeat.ram_used_bytes
            );
            line!(
                "stopco_memory_total_bytes{{node_id=\"{node_id}\"}} {}",
                heartbeat.ram_total_bytes
            );
            line!(
                "stopco_disk_usage_bytes{{node_id=\"{node_id}\"}} {}",
                heartbeat.disk_used_bytes
            );
            line!(
                "stopco_disk_total_bytes{{node_id=\"{node_id}\"}} {}",
                heartbeat.disk_total_bytes
            );
        }
    }

    line!("# HELP stopco_service_status Service status: 1 up, 0 down.");
    line!("# TYPE stopco_service_status gauge");
    for node in &snapshot.nodes {
        let Some(heartbeat) = &node.heartbeat else {
            continue;
        };
        let node_id = escape_label(&node.node_id);
        line!(
            "stopco_service_status{{node_id=\"{node_id}\",service_name=\"remnanode\"}} {}",
            u8::from(heartbeat.remnanode)
        );
        line!(
            "stopco_service_status{{node_id=\"{node_id}\",service_name=\"front_proxy\"}} {}",
            u8::from(heartbeat.front_proxy)
        );
    }

    line!("# HELP stopco_network_tunnel_status Tunnel status: 1 up, 0 down, -1 unknown.");
    line!("# TYPE stopco_network_tunnel_status gauge");
    for node in &snapshot.nodes {
        for tunnel in &node.tunnels {
            let status = match tunnel.state {
                HealthState::Up => 1,
                HealthState::Down => 0,
                HealthState::Unknown => -1,
            };
            line!(
                "stopco_network_tunnel_status{{node_id=\"{}\",tunnel_name=\"{}\"}} {status}",
                escape_label(&node.node_id),
                escape_label(&tunnel.name)
            );
        }
    }

    line!("# HELP stopco_speedtest_download_mbps Last download Speedtest.");
    line!("# TYPE stopco_speedtest_download_mbps gauge");
    line!("# HELP stopco_speedtest_upload_mbps Last upload Speedtest.");
    line!("# TYPE stopco_speedtest_upload_mbps gauge");
    line!("# HELP stopco_speedtest_ping_ms Last Speedtest ping.");
    line!("# TYPE stopco_speedtest_ping_ms gauge");
    line!("# HELP stopco_speedtest_timestamp_seconds Last Speedtest Unix timestamp.");
    line!("# TYPE stopco_speedtest_timestamp_seconds gauge");
    for node in &snapshot.nodes {
        let Some(result) = node
            .heartbeat
            .as_ref()
            .and_then(|heartbeat| heartbeat.speedtest.as_ref())
        else {
            continue;
        };
        let node_id = escape_label(&node.node_id);
        line!(
            "stopco_speedtest_download_mbps{{node_id=\"{node_id}\"}} {}",
            finite(result.download_mbps)
        );
        line!(
            "stopco_speedtest_upload_mbps{{node_id=\"{node_id}\"}} {}",
            finite(result.upload_mbps)
        );
        line!(
            "stopco_speedtest_ping_ms{{node_id=\"{node_id}\"}} {}",
            finite(result.ping_ms)
        );
        line!(
            "stopco_speedtest_timestamp_seconds{{node_id=\"{node_id}\"}} {}",
            result.timestamp
        );
    }

    output
}

fn escape_label(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            _ => escaped.push(character),
        }
    }
    escaped
}

fn finite(value: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::SpeedtestResult;

    #[test]
    fn renders_bounded_mesh_service_tunnel_and_speedtest_metrics() {
        let heartbeat = Heartbeat {
            node: "RU-1".to_string(),
            ip: "203.0.113.11".to_string(),
            timestamp: 1_796_000_000,
            cpu_percent: 12.5,
            ram_used_bytes: 100,
            ram_total_bytes: 200,
            disk_used_bytes: 300,
            disk_total_bytes: 400,
            metrics_available: true,
            remnanode: true,
            front_proxy: false,
            speedtest: Some(SpeedtestResult {
                timestamp: 1_796_000_000,
                url: "https://www.speedtest.net/result/c/abc".to_string(),
                download_mbps: 1000.0,
                upload_mbps: 500.0,
                ping_ms: 5.0,
            }),
        };
        let snapshot = Snapshot {
            node_id: "DE-1".to_string(),
            version: "0.7.0".to_string(),
            mode: "worker".to_string(),
            leader: Some("DE-1".to_string()),
            term: 42,
            proxy_api_up: true,
            mesh_nodes_alive: 1,
            mesh_nodes_total: 1,
            nodes: vec![NodeSnapshot {
                node_id: "RU-1".to_string(),
                up: true,
                heartbeat: Some(heartbeat),
                tunnels: vec![TunnelSnapshot {
                    name: "XHTTP".to_string(),
                    state: HealthState::Unknown,
                }],
            }],
        };

        let text = render(&snapshot);
        for expected in [
            "stopco_worker_info{node_id=\"DE-1\",version=\"0.7.0\",mode=\"worker\"} 1",
            "stopco_node_info{node_id=\"RU-1\",is_leader=\"false\"} 1",
            "stopco_cpu_usage_percent{node_id=\"RU-1\"} 12.5",
            "stopco_service_status{node_id=\"RU-1\",service_name=\"front_proxy\"} 0",
            "stopco_network_tunnel_status{node_id=\"RU-1\",tunnel_name=\"XHTTP\"} -1",
            "stopco_speedtest_download_mbps{node_id=\"RU-1\"} 1000",
        ] {
            assert!(text.contains(expected), "missing {expected}");
        }
        assert!(!text.contains("speedtest.net"));
        assert!(!text.contains("203.0.113.11"));
    }

    #[test]
    fn escapes_label_values() {
        assert_eq!(escape_label("node\\\"\nname"), "node\\\\\\\"\\nname");
    }
}
