use crate::{
    config::Config,
    metrics,
    models::{now_timestamp, Command, CommandKind, CommandResult, Heartbeat},
    services, speedtest,
};
use anyhow::{Context, Result};
use futures::future::join_all;
use reqwest::{Client, StatusCode};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::interval;

#[derive(Clone)]
pub struct Agent {
    config: Config,
    client: Client,
    last_speedtest_path: PathBuf,
    last_command_id: Arc<Mutex<Option<String>>>,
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
            last_command_id: Arc::new(Mutex::new(None)),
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
            if let Err(error) = self.post_heartbeat_all(&heartbeat).await {
                tracing::warn!(node = %self.config.node_name, error = %error, "heartbeat replication failed");
            }
            last_speedtest = speedtest::load_last(&self.last_speedtest_path).or(last_speedtest);
        }
    }

    async fn post_heartbeat_all(&self, heartbeat: &Heartbeat) -> Result<()> {
        let peers = self.config.peer_urls();
        if peers.is_empty() {
            return Ok(());
        }
        let futures = peers.into_iter().map(|(node, base)| async move {
            let result = self
                .client
                .post(format!("{base}/api/v1/ingest"))
                .json(heartbeat)
                .timeout(Duration::from_secs(6))
                .send()
                .await;
            match result {
                Ok(response) if response.status() == StatusCode::OK => Ok(node),
                Ok(response) => Err(format!("{node}: HTTP {}", response.status())),
                Err(error) => Err(format!("{node}: {error}")),
            }
        });
        let results = join_all(futures).await;
        let failures = results
            .into_iter()
            .filter_map(Result::err)
            .collect::<Vec<_>>();
        if failures.len() == self.config.nodes.len() - 1 {
            anyhow::bail!("all peers failed: {}", failures.join("; "));
        }
        Ok(())
    }

    async fn command_loop(self) -> Result<()> {
        let mut ticker = interval(Duration::from_secs(5));
        loop {
            ticker.tick().await;
            let Some(command) = self.poll_command().await else {
                continue;
            };
            {
                let mut last = self.last_command_id.lock().expect("command mutex");
                if last.as_deref() == Some(command.id.as_str()) {
                    continue;
                }
                *last = Some(command.id.clone());
            }
            self.execute(command).await;
        }
    }

    async fn poll_command(&self) -> Option<Command> {
        let futures = self
            .config
            .peer_urls()
            .into_iter()
            .map(|(node, base)| async move {
                let response = self
                    .client
                    .get(format!("{base}/api/v1/commands/{}", self.config.node_name))
                    .timeout(Duration::from_secs(6))
                    .send()
                    .await;
                match response {
                    Ok(response) if response.status() == StatusCode::NO_CONTENT => Ok(None),
                    Ok(response) if response.status().is_success() => response
                        .json::<Command>()
                        .await
                        .map(Some)
                        .map_err(|error| format!("{node}: {error}")),
                    Ok(response) => Err(format!("{node}: HTTP {}", response.status())),
                    Err(error) => Err(format!("{node}: {error}")),
                }
            });
        for result in join_all(futures).await {
            match result {
                Ok(Some(command)) => return Some(command),
                Ok(None) => {}
                Err(error) => tracing::warn!(error = %error, "command poll failed"),
            }
        }
        None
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
        let futures = self.config.peer_urls().into_iter().map(|(node, base)| {
            let payload = payload.clone();
            async move {
                self.client
                    .post(format!("{base}/api/v1/results"))
                    .json(&payload)
                    .timeout(Duration::from_secs(6))
                    .send()
                    .await
                    .map(|_| node)
            }
        });
        for result in join_all(futures).await {
            if let Err(error) = result {
                tracing::warn!(error = %error, "speedtest result replication failed");
            }
        }
    }
}
