mod agent;
mod config;
mod coordinator;
mod format;
mod metrics;
mod models;
mod services;
mod speedtest;
mod telegram;
mod tls;

use anyhow::{Context, Result};
use config::{read_secret, Config, Mode};
use coordinator::Coordinator;
use reqwest::Client;
use std::time::Duration;
use telegram::TelegramClient;
use tracing::info;

fn http_builder() -> reqwest::ClientBuilder {
    Client::builder()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(20))
        .http1_only()
        .redirect(reqwest::redirect::Policy::limited(3))
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let config_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/etc/stopco-worker/config.toml".to_string());
    let config = Config::load(&config_path)?;
    let _ = rustls::crypto::ring::default_provider().install_default();
    let builder = http_builder();

    match config.mode {
        Mode::Agent => {
            let identity = tls::load_agent_identity()?;
            let client = tls::build_agent_client(builder, identity)?;
            info!(node = %config.node_name, "starting agent");
            agent::Agent::new(config, client).run().await
        }
        Mode::Worker | Mode::Coordinator => {
            let public_client = http_builder().build().context("build public HTTP client")?;
            let internal_identity = tls::load_agent_identity()?;
            let internal_client = tls::build_agent_client(builder, internal_identity)?;
            let server_identity = tls::load_server_identity()?;
            let telegram_token = read_secret("STOPCO_TELEGRAM_TOKEN", "telegram-token")?;
            let telegram = TelegramClient::new(public_client.clone(), telegram_token);
            info!(node = %config.node_name, address = %config.listen_addr, "starting coordinator");
            std::sync::Arc::new(Coordinator::new(
                config,
                public_client,
                internal_client,
                server_identity,
                telegram,
            ))
            .run()
            .await
        }
    }
}
