use metrics::gauge;
use metrics_exporter_prometheus::PrometheusBuilder;
use std::{net::SocketAddr, time::Duration};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    PrometheusBuilder::new()
        .with_http_listener("127.0.0.1:19101".parse::<SocketAddr>()?)
        .install()?;

    gauge!("stopco_node_info", "version" => "0.6.1", "node_id" => "BENCH", "is_leader" => "true").set(1.0);
    gauge!("stopco_cpu_usage_percent", "core" => "0").set(0.0);
    gauge!("stopco_memory_usage_bytes").set(0.0);
    gauge!("stopco_network_tunnel_status", "tunnel_name" => "XHTTP").set(1.0);
    gauge!("stopco_network_tunnel_status", "tunnel_name" => "HY2").set(0.0);
    gauge!("stopco_service_status", "service_name" => "remnanode").set(1.0);
    gauge!("stopco_service_status", "service_name" => "front_proxy").set(1.0);
    gauge!("stopco_election_term").set(0.0);
    gauge!("stopco_speedtest_download_mbps").set(0.0);
    gauge!("stopco_speedtest_upload_mbps").set(0.0);

    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    let mut value = 0u64;
    loop {
        ticker.tick().await;
        value = value.wrapping_add(1);
        gauge!("stopco_node_info", "version" => "0.6.1", "node_id" => "BENCH", "is_leader" => "true")
            .set(if value % 2 == 0 { 1.0 } else { 0.0 });
        gauge!("stopco_cpu_usage_percent", "core" => "0").set((100 + value % 900) as f64 / 1000.0);
        gauge!("stopco_memory_usage_bytes").set((2_500_000_000 + value % 1_000_000) as f64);
        gauge!("stopco_election_term").set((1_796_000_000 + value) as f64);
        gauge!("stopco_speedtest_download_mbps").set((7_000_000 + value % 100_000) as f64 / 1000.0);
        gauge!("stopco_speedtest_upload_mbps").set((3_000_000 + value % 100_000) as f64 / 1000.0);
    }
}
