use axum::{routing::get, Router};
use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Duration,
};
use tokio::net::TcpListener;

static CPU: AtomicU64 = AtomicU64::new(0);
static MEMORY: AtomicU64 = AtomicU64::new(0);
static TERM: AtomicU64 = AtomicU64::new(0);
static DOWNLOAD: AtomicU64 = AtomicU64::new(0);
static UPLOAD: AtomicU64 = AtomicU64::new(0);
static LEADER: AtomicBool = AtomicBool::new(true);

async fn metrics() -> impl axum::response::IntoResponse {
    let cpu = CPU.load(Ordering::Relaxed) as f64 / 1000.0;
    let memory = MEMORY.load(Ordering::Relaxed);
    let term = TERM.load(Ordering::Relaxed);
    let download = DOWNLOAD.load(Ordering::Relaxed) as f64 / 1000.0;
    let upload = UPLOAD.load(Ordering::Relaxed) as f64 / 1000.0;
    let leader = if LEADER.load(Ordering::Relaxed) { 1 } else { 0 };
    let body = format!(
        "# HELP stopco_node_info Static node information.\n\
         # TYPE stopco_node_info gauge\n\
         stopco_node_info{{version=\"0.6.1\",node_id=\"BENCH\",is_leader=\"{leader}\"}} 1\n\
         # HELP stopco_cpu_usage_percent CPU usage percent.\n\
         # TYPE stopco_cpu_usage_percent gauge\n\
         stopco_cpu_usage_percent{{core=\"0\"}} {cpu}\n\
         # HELP stopco_memory_usage_bytes Memory usage bytes.\n\
         # TYPE stopco_memory_usage_bytes gauge\n\
         stopco_memory_usage_bytes {memory}\n\
         # HELP stopco_network_tunnel_status Tunnel status.\n\
         # TYPE stopco_network_tunnel_status gauge\n\
         stopco_network_tunnel_status{{tunnel_name=\"XHTTP\"}} 1\n\
         stopco_network_tunnel_status{{tunnel_name=\"HY2\"}} 0\n\
         # HELP stopco_service_status Service status.\n\
         # TYPE stopco_service_status gauge\n\
         stopco_service_status{{service_name=\"remnanode\"}} 1\n\
         stopco_service_status{{service_name=\"front_proxy\"}} 1\n\
         # HELP stopco_election_term Current election term.\n\
         # TYPE stopco_election_term gauge\n\
         stopco_election_term {term}\n\
         # HELP stopco_speedtest_download_mbps Last download Speedtest.\n\
         # TYPE stopco_speedtest_download_mbps gauge\n\
         stopco_speedtest_download_mbps {download}\n\
         # HELP stopco_speedtest_upload_mbps Last upload Speedtest.\n\
         # TYPE stopco_speedtest_upload_mbps gauge\n\
         stopco_speedtest_upload_mbps {upload}\n"
    );
    (
        [("content-type", "text/plain; version=0.0.4; charset=utf-8")],
        body,
    )
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tokio::spawn(async {
        let mut ticker = tokio::time::interval(Duration::from_secs(1));
        let mut value = 0u64;
        loop {
            ticker.tick().await;
            value = value.wrapping_add(1);
            CPU.store(100 + value % 900, Ordering::Relaxed);
            MEMORY.store(2_500_000_000 + value % 1_000_000, Ordering::Relaxed);
            TERM.store(1_796_000_000 + value, Ordering::Relaxed);
            DOWNLOAD.store(7_000_000 + value % 100_000, Ordering::Relaxed);
            UPLOAD.store(3_000_000 + value % 100_000, Ordering::Relaxed);
            LEADER.store(value.is_multiple_of(2), Ordering::Relaxed);
        }
    });
    let app = Router::new().route("/metrics", get(metrics));
    let listener = TcpListener::bind("127.0.0.1:19100").await?;
    axum::serve(listener, app).await?;
    Ok(())
}
