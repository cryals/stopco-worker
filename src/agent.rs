use crate::{
    config::Config,
    metrics,
    models::{now_timestamp, Command, CommandKind, CommandResult, Heartbeat},
    services, speedtest,
};
use anyhow::{Context, Result};
use reqwest::{Client, StatusCode};
use std::{path::PathBuf, time::Duration};
use tokio::time::interval;

#[derive(Clone)]
pub struct Agent {
    config: Config,
    client: Client,
    last_speedtest_path: PathBuf,
}

impl Agent {
    pub fn new(config: Config, client: Client) -> Self {
        let last_speedtest_path = config
            .state_dir
            .join(format!("last-speedtest-{}.json", config.node_name));
        Self {
            config,
            client,
            last_speedtest_path,
        }
    }

    pub async fn run(self) -> Result<()> {
        let heartbeat = tokio::spawn(self.clone().heartbeat_loop());
        let commands = tokio::spawn(self.clone().command_loop());
        tokio::select! {
            result = heartbeat => result.context("heartbeat task")??,
            result = commands => result.context("command task")??,
        }
        Ok(())
    }

    async fn heartbeat_loop(self) -> Result<()> {
        let mut ticker = interval(Duration::from_secs(
            self.config.heartbeat_interval_secs.max(5),
        ));
        let mut last_speedtest = speedtest::load_last(&self.last_speedtest_path);
        loop {
            ticker.tick().await;
            let node = self.config.local_node();
            let metrics = match metrics::collect().await {
                Ok(metrics) => metrics,
                Err(error) => {
                    tracing::warn!(node = %self.config.node_name, error = %error, "metrics collection failed");
                    continue;
                }
            };
            let (remnanode, front_proxy) = tokio::join!(
                services::check(&node.services.remnanode),
                services::check(&node.services.front_proxy),
            );
            let heartbeat = Heartbeat {
                node: self.config.node_name.clone(),
                ip: self.config.node_ip.clone(),
                timestamp: now_timestamp(),
                cpu_percent: metrics.cpu_percent,
                ram_used_bytes: metrics.ram_used_bytes,
                ram_total_bytes: metrics.ram_total_bytes,
                disk_used_bytes: metrics.disk_used_bytes,
                disk_total_bytes: metrics.disk_total_bytes,
                remnanode,
                front_proxy,
                speedtest: last_speedtest.clone(),
            };
            if let Err(error) = self.post_heartbeat(&heartbeat).await {
                tracing::warn!(node = %self.config.node_name, error = %error, "heartbeat post failed");
            }
            last_speedtest = speedtest::load_last(&self.last_speedtest_path).or(last_speedtest);
        }
    }

    async fn post_heartbeat(&self, heartbeat: &Heartbeat) -> Result<()> {
        let url = format!(
            "{}/api/v1/ingest",
            self.config.coordinator_url.trim_end_matches('/')
        );
        let response = self
            .client
            .post(url)
            .json(heartbeat)
            .timeout(Duration::from_secs(8))
            .send()
            .await
            .context("send heartbeat")?;
        if response.status() != StatusCode::OK {
            anyhow::bail!("heartbeat returned {}", response.status());
        }
        Ok(())
    }

    async fn command_loop(self) -> Result<()> {
        let mut ticker = interval(Duration::from_secs(5));
        loop {
            ticker.tick().await;
            let url = format!(
                "{}/api/v1/commands/{}",
                self.config.coordinator_url.trim_end_matches('/'),
                self.config.node_name
            );
            let response = match self
                .client
                .get(url)
                .timeout(Duration::from_secs(8))
                .send()
                .await
            {
                Ok(response) => response,
                Err(error) => {
                    tracing::warn!(node = %self.config.node_name, error = %error, "command poll failed");
                    continue;
                }
            };
            if response.status() == StatusCode::NO_CONTENT {
                continue;
            }
            if !response.status().is_success() {
                tracing::warn!(node = %self.config.node_name, status = %response.status(), "command poll returned error");
                continue;
            }
            let command: Command = match response.json().await {
                Ok(command) => command,
                Err(error) => {
                    tracing::warn!(node = %self.config.node_name, error = %error, "invalid command payload");
                    continue;
                }
            };
            self.execute(command).await;
        }
    }

    async fn execute(&self, command: Command) {
        let result = match command.kind {
            CommandKind::Speedtest => match speedtest::run(&self.config.speedtest.binary).await {
                Ok(result) => {
                    if let Err(error) = speedtest::save_last(&self.last_speedtest_path, &result) {
                        tracing::warn!(node = %self.config.node_name, error = %error, "save speedtest failed");
                    }
                    Ok(result)
                }
                Err(error) => Err(error.to_string()),
            },
        };
        let payload = CommandResult {
            command_id: command.id,
            node: command.node,
            result,
        };
        let url = format!(
            "{}/api/v1/results",
            self.config.coordinator_url.trim_end_matches('/')
        );
        if let Err(error) = self
            .client
            .post(url)
            .json(&payload)
            .timeout(Duration::from_secs(8))
            .send()
            .await
        {
            tracing::warn!(error = %error, "speedtest result post failed");
        }
    }
}
