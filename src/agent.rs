use crate::{
    config::{Config, Mode},
    metrics,
    models::{now_timestamp, Command, CommandKind, CommandResult, Heartbeat},
    services, speedtest, telemetry,
};
use anyhow::{Context, Result};
use futures::future::join_all;
use reqwest::{Client, StatusCode};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::time::interval;
use tracing::Instrument;

#[derive(Clone)]
pub struct Agent {
    config: Config,
    client: Client,
    last_speedtest_path: PathBuf,
    last_command_key: Arc<Mutex<Option<(u64, String)>>>,
    highest_term: Arc<AtomicU64>,
    current_term: Arc<AtomicU64>,
}

impl Agent {
    pub fn new(config: Config, client: Client) -> Self {
        Self::with_term(config, client, Arc::new(AtomicU64::new(0)))
    }

    pub fn with_term(config: Config, client: Client, current_term: Arc<AtomicU64>) -> Self {
        let last_speedtest_path = config
            .state_dir
            .join(format!("last-speedtest-{}.json", config.node_name));
        Self {
            config,
            client,
            last_speedtest_path,
            last_command_key: Arc::new(Mutex::new(None)),
            highest_term: Arc::new(AtomicU64::new(0)),
            current_term,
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
            let (
                cpu_percent,
                ram_used_bytes,
                ram_total_bytes,
                disk_used_bytes,
                disk_total_bytes,
                metrics_available,
            ) = match metrics::collect().await {
                Ok(metrics) => (
                    metrics.cpu_percent,
                    metrics.ram_used_bytes,
                    metrics.ram_total_bytes,
                    metrics.disk_used_bytes,
                    metrics.disk_total_bytes,
                    true,
                ),
                Err(error) => {
                    tracing::warn!(node = %self.config.node_name, error = %error, "metrics collection failed");
                    (0.0, 0, 0, 0, 0, false)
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
                cpu_percent,
                ram_used_bytes,
                ram_total_bytes,
                disk_used_bytes,
                disk_total_bytes,
                metrics_available,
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
        let targets = self.heartbeat_targets();
        if targets.is_empty() {
            return Ok(());
        }
        let targets_len = targets.len();
        let futures = targets.into_iter().map(|(node, base)| {
            let span = tracing::info_span!("heartbeat_replicate", node = %node, otel.kind = "client");
            async move {
                let request = telemetry::inject_trace_context(
                    self.client
                        .post(format!("{base}/api/v1/ingest"))
                        .json(heartbeat),
                );
                let result = request.timeout(Duration::from_secs(6)).send().await;
                match result {
                    Ok(response) if response.status() == StatusCode::OK => Ok(node),
                    Ok(response) => Err(format!("{node}: HTTP {}", response.status())),
                    Err(error) => Err(format!("{node}: {error}")),
                }
            }
            .instrument(span)
        });
        let results = join_all(futures).await;
        let failures = results
            .into_iter()
            .filter_map(Result::err)
            .collect::<Vec<_>>();
        if failures.len() == targets_len {
            anyhow::bail!("all heartbeat targets failed: {}", failures.join("; "));
        }
        Ok(())
    }

    fn heartbeat_targets(&self) -> Vec<(String, String)> {
        let mut targets = self.config.peer_urls();
        if matches!(self.config.mode, Mode::Worker | Mode::Coordinator) {
            targets.push((
                self.config.node_name.clone(),
                format!("https://{}", self.config.listen_addr),
            ));
        }
        targets
    }

    async fn command_loop(self) -> Result<()> {
        let mut ticker = interval(Duration::from_secs(5));
        loop {
            ticker.tick().await;
            let Some(command) = self.poll_command().await else {
                continue;
            };
            let local_term = self.current_term.load(Ordering::Acquire);
            if command.node != self.config.node_name
                || command.term < self.highest_term.load(Ordering::Acquire)
                || (local_term > 0 && command.term != local_term)
            {
                continue;
            }
            if local_term == 0 {
                self.current_term.store(command.term, Ordering::Release);
            }
            self.highest_term.store(command.term, Ordering::Release);
            {
                let mut last = self.last_command_key.lock().expect("command mutex");
                let key = (command.term, command.id.clone());
                if last.as_ref() == Some(&key) {
                    continue;
                }
                *last = Some(key);
            }
            self.execute(command).await;
        }
    }

    async fn poll_command(&self) -> Option<Command> {
        let futures = self
            .config
            .peer_urls()
            .into_iter()
            .map(|(node, base)| {
                let span = tracing::info_span!("command_poll", node = %node, otel.kind = "client");
                async move {
                    let request = telemetry::inject_trace_context(
                        self.client.get(format!(
                            "{base}/api/v1/commands/{}",
                            self.config.node_name
                        )),
                    );
                    let response = request.timeout(Duration::from_secs(6)).send().await;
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
                }
                .instrument(span)
            });
        let mut best: Option<Command> = None;
        for result in join_all(futures).await {
            match result {
                Ok(Some(command)) => {
                    if best
                        .as_ref()
                        .map(|current| command.term > current.term)
                        .unwrap_or(true)
                    {
                        best = Some(command);
                    }
                }
                Ok(None) => {}
                Err(error) => tracing::warn!(error = %error, "command poll failed"),
            }
        }
        best
    }

    async fn execute(&self, command: Command) {
        let result = match command.kind {
            CommandKind::Speedtest => match speedtest::run(&self.config.speedtest.binary).await {
                Ok(result) => {
                    if let Err(error) = result.validate() {
                        Err(bounded_error(&error.to_string()))
                    } else {
                        if let Err(error) = speedtest::save_last(&self.last_speedtest_path, &result)
                        {
                            tracing::warn!(node = %self.config.node_name, error = %error, "save speedtest failed");
                        }
                        Ok(result)
                    }
                }
                Err(error) => Err(bounded_error(&error.to_string())),
            },
        };
        let payload = CommandResult {
            command_id: command.id,
            node: command.node,
            term: command.term,
            result,
        };
        let deadline = Instant::now() + Duration::from_secs(240);
        loop {
            let futures = self.config.peer_urls().into_iter().map(|(node, base)| {
                let payload = payload.clone();
                let span = tracing::info_span!("speedtest_result", node = %node, otel.kind = "client");
                async move {
                    let request = telemetry::inject_trace_context(
                        self.client
                            .post(format!("{base}/api/v1/results"))
                            .json(&payload),
                    );
                    let response = request
                        .timeout(Duration::from_secs(6))
                        .send()
                        .await
                        .with_context(|| format!("send speedtest result to {node}"))?;
                    Ok::<_, anyhow::Error>((node, response.status()))
                }
                .instrument(span)
            });
            let mut acknowledged = false;
            for result in join_all(futures).await {
                match result {
                    Ok((_, status)) if status == StatusCode::OK => acknowledged = true,
                    Ok((_, status)) if status == StatusCode::NOT_FOUND => {}
                    Ok((node, status)) => {
                        tracing::warn!(node = %node, status = %status, "speedtest result rejected");
                    }
                    Err(error) => {
                        tracing::warn!(error = %error, "speedtest result replication failed");
                    }
                }
            }
            if acknowledged || Instant::now() >= deadline {
                if !acknowledged {
                    tracing::warn!(node = %self.config.node_name, "speedtest result was not acknowledged");
                }
                return;
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }
}

fn bounded_error(message: &str) -> String {
    if message.len() <= 500 {
        return message.to_string();
    }
    let mut end = 500;
    while !message.is_char_boundary(end) {
        end -= 1;
    }
    message[..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speedtest_errors_are_bounded_by_utf8_bytes() {
        let message = "ошибка".repeat(200);
        let bounded = bounded_error(&message);
        assert!(bounded.len() <= 500);
        assert!(message.starts_with(&bounded));
    }

    #[test]
    fn worker_heartbeats_include_its_local_coordinator() {
        let config = Config::parse(include_str!("../deploy/config.example.toml"))
            .expect("parse worker config");
        let agent = Agent::new(config, Client::new());
        let targets = agent.heartbeat_targets();
        assert_eq!(targets.len(), 5);
        assert!(targets.contains(&("DE-1".to_string(), "https://10.8.0.1:8787".to_string())));
    }

    #[test]
    fn single_node_worker_still_has_one_heartbeat_target() {
        let config = Config::parse(include_str!("../deploy/config.minimal.toml"))
            .expect("parse minimal config");
        let agent = Agent::new(config, Client::new());
        assert_eq!(agent.heartbeat_targets().len(), 1);
    }

    #[test]
    fn legacy_agent_does_not_send_heartbeats_to_itself() {
        let text = format!(
            "mode = \"agent\"\n{}",
            include_str!("../deploy/config.example.toml")
        );
        let config = Config::parse(&text).expect("parse agent config");
        let agent = Agent::new(config, Client::new());
        assert_eq!(agent.heartbeat_targets().len(), 4);
        assert!(agent
            .heartbeat_targets()
            .iter()
            .all(|(node, _)| node != "DE-1"));
    }
}
