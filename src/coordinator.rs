use crate::{
    agent::Agent,
    config::{Config, NodeDefinition},
    format::{self, NodeView, TunnelView},
    models::{
        now_timestamp, Command, CommandKind, CommandResult, Gossip, HealthState, Heartbeat,
        ProxyApiResponse, ProxyInfo, SpeedtestResult,
    },
    telegram::TelegramClient,
    tls::{self, ServerIdentity},
};
use anyhow::{Context, Result};
use axum::{
    extract::{ConnectInfo, DefaultBodyLimit, Json, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use chrono::{Datelike, FixedOffset, NaiveDate};
use futures::future::join_all;
use reqwest::Client;
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    net::SocketAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::{oneshot, OwnedSemaphorePermit, RwLock, Semaphore};
use tower_http::{timeout::TimeoutLayer, trace::TraceLayer};
use tracing::{info, warn};

type Shared = Arc<Coordinator>;

#[derive(Default)]
struct NodeRuntime {
    heartbeat: Option<Heartbeat>,
    last_seen: Option<Instant>,
}

struct PeerRuntime {
    last_seen: Instant,
    telegram_offset: i64,
}

#[derive(Clone, Default)]
struct AlertState {
    worker_down: bool,
    remnanode_down: bool,
    front_proxy_down: bool,
    tunnels: HashMap<String, bool>,
}

struct ActiveCommand {
    node: String,
    created_at: Instant,
    waiter: oneshot::Sender<Result<SpeedtestResult, String>>,
    _permit: OwnedSemaphorePermit,
}

struct Inner {
    peers: HashMap<String, PeerRuntime>,
    leader: Option<String>,
    term: u64,
    leader_since: Option<Instant>,
    telegram_offset: i64,
    nodes: HashMap<String, NodeRuntime>,
    proxies: Vec<ProxyInfo>,
    proxy_api_ok: bool,
    proxy_updated_at: Option<Instant>,
    tunnel_down_counts: HashMap<String, u32>,
    commands: VecDeque<Command>,
    active_commands: HashMap<String, ActiveCommand>,
    alert_state: HashMap<String, AlertState>,
    last_alert: HashMap<String, Instant>,
    chat_last_command: HashMap<i64, Instant>,
    chat_last_speedtest: HashMap<i64, Instant>,
}

pub struct Coordinator {
    config: Config,
    client: Client,
    internal_client: Client,
    server_identity: ServerIdentity,
    telegram: TelegramClient,
    inner: RwLock<Inner>,
    is_leader: Arc<AtomicBool>,
    speedtest_slots: Arc<Semaphore>,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: String,
}

impl Coordinator {
    pub fn new(
        config: Config,
        client: Client,
        internal_client: Client,
        server_identity: ServerIdentity,
        telegram: TelegramClient,
    ) -> Self {
        Self {
            config,
            client,
            internal_client,
            server_identity,
            telegram,
            inner: RwLock::new(Inner {
                peers: HashMap::new(),
                leader: None,
                term: 0,
                leader_since: None,
                telegram_offset: 0,
                nodes: HashMap::new(),
                proxies: Vec::new(),
                proxy_api_ok: false,
                proxy_updated_at: None,
                tunnel_down_counts: HashMap::new(),
                commands: VecDeque::new(),
                active_commands: HashMap::new(),
                alert_state: HashMap::new(),
                last_alert: HashMap::new(),
                chat_last_command: HashMap::new(),
                chat_last_speedtest: HashMap::new(),
            }),
            is_leader: Arc::new(AtomicBool::new(false)),
            speedtest_slots: Arc::new(Semaphore::new(1)),
        }
    }

    pub async fn run(self: Arc<Self>) -> Result<()> {
        let config = self.config.clone();
        let client = self.internal_client.clone();
        let local_agent = tokio::spawn(async move { Agent::new(config, client).run().await });

        let server_state = self.clone();
        let server = tokio::spawn(async move { server_state.serve().await });
        let proxy_state = self.clone();
        let proxies = tokio::spawn(async move { proxy_state.proxy_loop().await });
        let monitor_state = self.clone();
        let monitor = tokio::spawn(async move { monitor_state.monitor_loop().await });
        let nightly_state = self.clone();
        let nightly = tokio::spawn(async move { nightly_state.nightly_loop().await });
        let telegram_state = self.clone();
        let telegram = tokio::spawn(async move { telegram_state.telegram_loop().await });
        let gossip_state = self.clone();
        let gossip = tokio::spawn(async move { gossip_state.gossip_loop().await });
        let election_state = self.clone();
        let election = tokio::spawn(async move { election_state.election_loop().await });

        tokio::select! {
            result = local_agent => result.context("local agent task")??,
            result = server => result.context("server task")??,
            result = proxies => result.context("proxy task")??,
            result = monitor => result.context("monitor task")??,
            result = nightly => result.context("nightly task")??,
            result = telegram => result.context("telegram task")??,
            result = gossip => result.context("gossip task")??,
            result = election => result.context("election task")??,
        }
        Ok(())
    }

    async fn serve(self: Arc<Self>) -> Result<()> {
        let listen_addr = self.config.listen_addr.clone();
        let server_identity = self.server_identity.clone();
        let app = Router::new()
            .route("/health", get(|| async { "ok" }))
            .route("/api/v1/ingest", post(ingest))
            .route("/api/v1/gossip", post(accept_gossip))
            .route("/api/v1/commands/{node}", get(next_command))
            .route("/api/v1/results", post(accept_result))
            .layer(DefaultBodyLimit::max(16 * 1024))
            .layer(TimeoutLayer::new(Duration::from_secs(15)))
            .layer(TraceLayer::new_for_http())
            .with_state(self);
        let socket_addr: SocketAddr = listen_addr
            .parse()
            .with_context(|| format!("parse listen address {listen_addr}"))?;
        let rustls_config = tls::build_server_config(server_identity)?;
        let tls_config = axum_server::tls_rustls::RustlsConfig::from_config(rustls_config);
        info!(address = %listen_addr, "coordinator mTLS API listening");
        axum_server::bind_rustls(socket_addr, tls_config)
            .serve(app.into_make_service_with_connect_info::<SocketAddr>())
            .await
            .context("coordinator API")?;
        Ok(())
    }

    async fn gossip_loop(self: Arc<Self>) -> Result<()> {
        let mut ticker = tokio::time::interval(Duration::from_secs(5));
        loop {
            ticker.tick().await;
            let gossip = {
                let inner = self.inner.read().await;
                Gossip {
                    node: self.config.node_name.clone(),
                    priority: self.config.local_node().priority,
                    term: inner.term,
                    leader: inner.leader.clone(),
                    telegram_offset: inner.telegram_offset,
                    timestamp: now_timestamp(),
                }
            };
            let client = self.internal_client.clone();
            let futures = self.config.peer_urls().into_iter().map(|(node, base)| {
                let client = client.clone();
                let gossip = gossip.clone();
                async move {
                    client
                        .post(format!("{base}/api/v1/gossip"))
                        .json(&gossip)
                        .timeout(Duration::from_secs(5))
                        .send()
                        .await
                        .map(|_| node)
                }
            });
            for result in join_all(futures).await {
                if let Err(error) = result {
                    tracing::warn!(error = %error, "gossip replication failed");
                }
            }
        }
    }

    async fn election_loop(self: Arc<Self>) -> Result<()> {
        let mut ticker = tokio::time::interval(Duration::from_secs(2));
        loop {
            ticker.tick().await;
            let mut inner = self.inner.write().await;
            let now = Instant::now();
            let alive = self
                .config
                .nodes
                .iter()
                .filter(|definition| {
                    definition.key == self.config.node_name
                        || inner
                            .peers
                            .get(&definition.key)
                            .map(|peer| {
                                now.duration_since(peer.last_seen) <= Duration::from_secs(15)
                            })
                            .unwrap_or(false)
                })
                .map(|definition| definition.key.clone())
                .collect::<HashSet<_>>();
            if !has_quorum(alive.len(), self.config.nodes.len()) {
                if inner.leader.take().is_some() {
                    info!(node = %self.config.node_name, "lost leader quorum");
                }
                relinquish_leadership(&mut inner);
                inner.leader_since = None;
                self.is_leader.store(false, Ordering::Release);
                continue;
            }
            let candidate = preferred_candidate(&self.config.nodes, &alive)
                .map(|definition| definition.key.clone())
                .expect("majority is non-empty");
            if candidate == self.config.node_name {
                if inner.leader.as_deref() != Some(self.config.node_name.as_str()) {
                    inner.term = inner.term.saturating_add(1);
                    inner.leader = Some(candidate);
                    inner.leader_since = Some(now);
                    inner.alert_state.clear();
                    inner.last_alert.clear();
                    inner.telegram_offset = inner
                        .peers
                        .values()
                        .map(|peer| peer.telegram_offset)
                        .max()
                        .unwrap_or(0);
                    self.is_leader.store(true, Ordering::Release);
                    info!(node = %self.config.node_name, term = inner.term, "became leader");
                }
            } else {
                if inner.leader.as_deref() != Some(candidate.as_str()) {
                    info!(node = %self.config.node_name, leader = %candidate, "leader observed");
                }
                inner.leader = Some(candidate);
                relinquish_leadership(&mut inner);
                inner.leader_since = None;
                self.is_leader.store(false, Ordering::Release);
            }
        }
    }

    async fn proxy_loop(self: Arc<Self>) -> Result<()> {
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        loop {
            ticker.tick().await;
            match self.fetch_proxies().await {
                Ok(proxies) => {
                    let count = proxies.len();
                    let mut inner = self.inner.write().await;
                    inner.proxies = proxies;
                    inner.proxy_api_ok = true;
                    inner.proxy_updated_at = Some(Instant::now());
                    for definition in &self.config.nodes {
                        for tunnel in &definition.tunnels {
                            let key = format!("{}:{}", definition.key, tunnel.label);
                            if self.tunnel_state(definition, tunnel, &inner) == HealthState::Down {
                                let count = inner.tunnel_down_counts.entry(key).or_insert(0);
                                *count = count.saturating_add(1);
                            } else {
                                inner.tunnel_down_counts.remove(&key);
                            }
                        }
                    }
                    info!(count, "proxy API refreshed");
                }
                Err(error) => {
                    warn!(error = %error, "proxy API poll failed");
                    self.inner.write().await.proxy_api_ok = false;
                }
            }
        }
    }

    async fn fetch_proxies(&self) -> Result<Vec<ProxyInfo>> {
        match tokio::time::timeout(Duration::from_secs(12), self.fetch_proxies_http()).await {
            Ok(Ok(proxies)) => Ok(proxies),
            Ok(Err(error)) => {
                warn!(error = %error, "reqwest proxy API failed; using curl fallback");
                self.fetch_proxies_curl().await
            }
            Err(_) => {
                warn!("reqwest proxy API timed out; using curl fallback");
                self.fetch_proxies_curl().await
            }
        }
    }

    async fn fetch_proxies_http(&self) -> Result<Vec<ProxyInfo>> {
        let response = self
            .client
            .get(&self.config.public_api_url)
            .timeout(Duration::from_secs(8))
            .send()
            .await
            .context("fetch proxy API")?;
        if !response.status().is_success() {
            anyhow::bail!("proxy API returned {}", response.status());
        }
        let body: ProxyApiResponse = response.json().await.context("decode proxy API")?;
        if !body.success {
            anyhow::bail!("proxy API success=false");
        }
        Ok(body.data)
    }

    async fn fetch_proxies_curl(&self) -> Result<Vec<ProxyInfo>> {
        let output = tokio::time::timeout(
            Duration::from_secs(10),
            tokio::process::Command::new("curl")
                .args(["-4", "-fsS", "--max-time", "8", &self.config.public_api_url])
                .output(),
        )
        .await
        .context("curl proxy API timeout")?
        .context("start curl proxy API")?;
        if !output.status.success() {
            anyhow::bail!(
                "curl proxy API failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let body: ProxyApiResponse =
            serde_json::from_slice(&output.stdout).context("decode curl proxy API")?;
        if !body.success {
            anyhow::bail!("curl proxy API success=false");
        }
        Ok(body.data)
    }

    async fn monitor_loop(self: Arc<Self>) -> Result<()> {
        let mut ticker = tokio::time::interval(Duration::from_secs(5));
        loop {
            ticker.tick().await;
            if !self.is_leader.load(Ordering::Acquire) {
                continue;
            }
            let events = {
                let mut inner = self.inner.write().await;
                let now = Instant::now();
                let alerting_enabled = inner
                    .leader_since
                    .map(|since| now.duration_since(since) > Duration::from_secs(30))
                    .unwrap_or(false);
                let mut events = Vec::new();
                for definition in &self.config.nodes {
                    let runtime = inner.nodes.get(&definition.key);
                    let heartbeat = runtime.and_then(|runtime| runtime.heartbeat.as_ref());
                    let stale = runtime
                        .and_then(|runtime| runtime.last_seen)
                        .map(|seen| {
                            now.duration_since(seen)
                                > Duration::from_secs(self.config.stale_after_secs)
                        })
                        .unwrap_or(true);
                    let worker_down = heartbeat.is_none() || stale;
                    let remnanode_down = heartbeat
                        .map(|heartbeat| !heartbeat.remnanode)
                        .unwrap_or(true);
                    let front_proxy_down = heartbeat
                        .map(|heartbeat| !heartbeat.front_proxy)
                        .unwrap_or(true);
                    let tunnels = definition
                        .tunnels
                        .iter()
                        .map(|tunnel| {
                            let state = self.tunnel_state(definition, tunnel, &inner);
                            let confirmed = match state {
                                HealthState::Down => {
                                    let count = inner
                                        .tunnel_down_counts
                                        .get(&format!("{}:{}", definition.key, tunnel.label))
                                        .copied()
                                        .unwrap_or(0);
                                    (count >= 2).then_some(true)
                                }
                                HealthState::Up => Some(false),
                                HealthState::Unknown => None,
                            };
                            (tunnel.label.clone(), confirmed)
                        })
                        .collect::<Vec<_>>();
                    if alerting_enabled {
                        let mut previous = inner
                            .alert_state
                            .get(&definition.key)
                            .cloned()
                            .unwrap_or_default();
                        collect_transition(
                            definition,
                            "worker",
                            worker_down,
                            &mut previous.worker_down,
                            &mut inner.last_alert,
                            &mut events,
                        );
                        collect_transition(
                            definition,
                            "remnanode",
                            remnanode_down,
                            &mut previous.remnanode_down,
                            &mut inner.last_alert,
                            &mut events,
                        );
                        collect_transition(
                            definition,
                            "front proxy",
                            front_proxy_down,
                            &mut previous.front_proxy_down,
                            &mut inner.last_alert,
                            &mut events,
                        );
                        for (label, confirmed) in tunnels {
                            let Some(down) = confirmed else { continue };
                            let was_down = previous.tunnels.entry(label.clone()).or_insert(false);
                            collect_transition(
                                definition,
                                &format!("{label} tunnel"),
                                down,
                                was_down,
                                &mut inner.last_alert,
                                &mut events,
                            );
                        }
                        inner.alert_state.insert(definition.key.clone(), previous);
                    }
                }
                let expired = inner
                    .active_commands
                    .iter()
                    .filter(|(_, command)| {
                        now.duration_since(command.created_at) > Duration::from_secs(300)
                    })
                    .map(|(id, _)| id.clone())
                    .collect::<Vec<_>>();
                for id in expired {
                    if let Some(command) = inner.active_commands.remove(&id) {
                        let _ = command
                            .waiter
                            .send(Err("speedtest command timed out".to_string()));
                    }
                }
                events
            };
            for event in events {
                if !self.is_leader.load(Ordering::Acquire) {
                    break;
                }
                match self
                    .telegram
                    .send_message(self.config.alert_chat_id, &event)
                    .await
                {
                    Ok(()) => info!(alert = %event, "alert delivered"),
                    Err(error) => warn!(error = %error, "alert delivery failed"),
                }
            }
        }
    }

    fn tunnel_state(
        &self,
        _definition: &NodeDefinition,
        tunnel: &crate::config::TunnelDefinition,
        inner: &Inner,
    ) -> HealthState {
        if !inner.proxy_api_ok
            || inner
                .proxy_updated_at
                .map(|updated| updated.elapsed() > Duration::from_secs(120))
                .unwrap_or(true)
        {
            return HealthState::Unknown;
        }
        let Some(proxy) = inner
            .proxies
            .iter()
            .find(|proxy| proxy.name.contains(&tunnel.proxy_contains))
        else {
            return HealthState::Unknown;
        };
        if now_timestamp().saturating_sub(proxy.last_check) > 120 {
            return HealthState::Unknown;
        }
        if proxy.online {
            HealthState::Up
        } else {
            HealthState::Down
        }
    }

    async fn status_text(&self) -> String {
        let inner = self.inner.read().await;
        let now = Instant::now();
        let mut views = Vec::with_capacity(self.config.nodes.len());
        for definition in &self.config.nodes {
            let runtime = inner.nodes.get(&definition.key);
            let stale = runtime
                .and_then(|runtime| runtime.last_seen)
                .map(|seen| {
                    now.duration_since(seen) > Duration::from_secs(self.config.stale_after_secs)
                })
                .unwrap_or(true);
            let tunnels = definition
                .tunnels
                .iter()
                .map(|tunnel| TunnelView {
                    label: tunnel.label.clone(),
                    state: self.tunnel_state(definition, tunnel, &inner),
                })
                .collect();
            views.push(NodeView {
                definition,
                heartbeat: runtime.and_then(|runtime| runtime.heartbeat.as_ref()),
                stale,
                tunnels,
            });
        }
        format::status(&views)
    }

    async fn telegram_loop(self: Arc<Self>) -> Result<()> {
        let permits = Arc::new(Semaphore::new(8));
        loop {
            if !self.is_leader.load(Ordering::Acquire) {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
            let poll_ready = self
                .inner
                .read()
                .await
                .leader_since
                .map(|since| since.elapsed() > Duration::from_secs(10))
                .unwrap_or(false);
            if !poll_ready {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
            let offset = self.inner.read().await.telegram_offset;
            match self.telegram.get_updates(offset).await {
                Ok(updates) => {
                    for update in updates {
                        let next_offset = {
                            let inner = self.inner.read().await;
                            inner.telegram_offset.max(update.update_id + 1)
                        };
                        self.inner.write().await.telegram_offset = next_offset;
                        let Some(message) = update.message else {
                            continue;
                        };
                        let state = self.clone();
                        let permits = permits.clone();
                        tokio::spawn(async move {
                            let Ok(permit) = permits.acquire_owned().await else {
                                return;
                            };
                            if let Err(error) = state.handle_message(message).await {
                                warn!(error = %error, "Telegram command failed");
                            }
                            drop(permit);
                        });
                    }
                }
                Err(error) => {
                    warn!(error = %error, "Telegram polling failed");
                    tokio::time::sleep(Duration::from_secs(3)).await;
                }
            }
        }
    }

    async fn handle_message(&self, message: crate::telegram::Message) -> Result<()> {
        let Some(text) = message.text else {
            return Ok(());
        };
        let text = text.trim();
        let command = text
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let chat_id = message.chat.id;
        {
            let mut inner = self.inner.write().await;
            let now = Instant::now();
            if inner
                .chat_last_command
                .get(&chat_id)
                .map(|last| now.duration_since(*last) < Duration::from_secs(1))
                .unwrap_or(false)
            {
                return Ok(());
            }
            inner.chat_last_command.insert(chat_id, now);
        }
        match command.as_str() {
            "/start" => {
                self.telegram
                    .send_message(
                        chat_id,
                        "Stopco Worker online.\n\n/status — status of all nodes\n/ping — pong\n/speedtest — list nodes\n/speedtest SPB-1 — force a Speedtest",
                    )
                    .await
            }
            "/ping" => self.telegram.send_message(chat_id, "🏓 Pong!").await,
            "/status" => {
                let status = self.status_text().await;
                self.telegram.send_message(chat_id, &status).await
            }
            "/speedtest" => self.handle_speedtest(chat_id, text).await,
            _ => self
                .telegram
                .send_message(chat_id, "Unknown command. Use /start to see available commands.")
                .await,
        }
    }

    async fn handle_speedtest(&self, chat_id: i64, text: &str) -> Result<()> {
        let argument = text.split_whitespace().nth(1);
        let Some(argument) = argument else {
            let list = self
                .config
                .nodes
                .iter()
                .map(|node| format!("{} — {}", node.name, node.ip))
                .collect::<Vec<_>>()
                .join("\n");
            return self
                .telegram
                .send_message(
                    chat_id,
                    &format!("Choose a node:\n{list}\n\nUsage: /speedtest SE-1"),
                )
                .await;
        };
        let Some(definition) = self.config.nodes.iter().find(|node| {
            node.name.eq_ignore_ascii_case(argument)
                || node.key.eq_ignore_ascii_case(argument)
                || node.ip == argument
        }) else {
            return self
                .telegram
                .send_message(chat_id, "Node not found. Use /speedtest to list nodes.")
                .await;
        };
        {
            let mut inner = self.inner.write().await;
            let now = Instant::now();
            if inner
                .chat_last_speedtest
                .get(&chat_id)
                .map(|last| now.duration_since(*last) < Duration::from_secs(60))
                .unwrap_or(false)
            {
                return self
                    .telegram
                    .send_message(chat_id, "Speedtest cooldown: 60 seconds.")
                    .await;
            }
            inner.chat_last_speedtest.insert(chat_id, now);
        }
        let receiver = match self.queue_speedtest(&definition.key).await {
            Ok(receiver) => receiver,
            Err(error) => {
                return self
                    .telegram
                    .send_message(chat_id, &format!("❌ {error}"))
                    .await;
            }
        };
        self.telegram
            .send_message(
                chat_id,
                &format!("⏳ Speedtest started for {}.", definition.name),
            )
            .await?;
        match tokio::time::timeout(Duration::from_secs(220), receiver).await {
            Ok(Ok(Ok(result))) => {
                self.telegram
                    .send_message(
                        chat_id,
                        &format!(
                            "✅ {} Speedtest\n↓ {:.0} Mbps﹒↑ {:.0} Mbps﹒{} ms\n{}",
                            definition.name,
                            result.download_mbps,
                            result.upload_mbps,
                            result.ping_ms,
                            result.url
                        ),
                    )
                    .await
            }
            Ok(Ok(Err(error))) => {
                self.telegram
                    .send_message(
                        chat_id,
                        &format!("❌ {} Speedtest failed: {error}", definition.name),
                    )
                    .await
            }
            Ok(Err(_)) => {
                self.telegram
                    .send_message(chat_id, "❌ Speedtest waiter closed.")
                    .await
            }
            Err(_) => {
                self.telegram
                    .send_message(chat_id, "❌ Speedtest timed out.")
                    .await
            }
        }
    }

    async fn queue_speedtest(
        &self,
        node: &str,
    ) -> Result<oneshot::Receiver<Result<SpeedtestResult, String>>> {
        if !self.is_leader.load(Ordering::Acquire) {
            anyhow::bail!("not leader");
        }
        {
            let inner = self.inner.read().await;
            if inner
                .active_commands
                .values()
                .any(|command| command.node == node)
            {
                anyhow::bail!("speedtest already running for {node}");
            }
        }
        let permit = self
            .speedtest_slots
            .clone()
            .acquire_owned()
            .await
            .context("speedtest semaphore")?;
        let mut inner = self.inner.write().await;
        if inner
            .active_commands
            .values()
            .any(|command| command.node == node)
        {
            anyhow::bail!("speedtest already running for {node}");
        }
        let id = format!("{node}-{}", now_timestamp());
        let (sender, receiver) = oneshot::channel();
        let term = inner.term;
        inner.commands.push_back(Command {
            id: id.clone(),
            node: node.to_string(),
            term,
            kind: CommandKind::Speedtest,
        });
        inner.active_commands.insert(
            id,
            ActiveCommand {
                node: node.to_string(),
                created_at: Instant::now(),
                waiter: sender,
                _permit: permit,
            },
        );
        Ok(receiver)
    }

    async fn nightly_loop(self: Arc<Self>) -> Result<()> {
        if !self.config.speedtest.nightly_msk {
            std::future::pending::<()>().await;
        }
        loop {
            let wait = seconds_to_next_midnight_msk();
            info!(seconds = wait, "next nightly Speedtest");
            tokio::time::sleep(Duration::from_secs(wait.max(1) as u64)).await;
            if !self.is_leader.load(Ordering::Acquire) {
                continue;
            }
            for definition in &self.config.nodes {
                match self.queue_speedtest(&definition.key).await {
                    Ok(receiver) => {
                        if let Err(error) =
                            tokio::time::timeout(Duration::from_secs(220), receiver).await
                        {
                            warn!(node = %definition.key, error = %error, "nightly Speedtest failed");
                        }
                    }
                    Err(error) => {
                        warn!(node = %definition.key, error = %error, "nightly Speedtest queue failed")
                    }
                }
            }
        }
    }
}

fn relinquish_leadership(inner: &mut Inner) {
    inner.commands.clear();
    for (_, command) in inner.active_commands.drain() {
        let _ = command.waiter.send(Err("leadership lost".to_string()));
    }
}

fn has_quorum(alive: usize, total: usize) -> bool {
    total > 0 && alive > total / 2
}

fn preferred_candidate<'a>(
    nodes: &'a [NodeDefinition],
    alive: &HashSet<String>,
) -> Option<&'a NodeDefinition> {
    nodes
        .iter()
        .filter(|node| alive.contains(&node.key))
        .min_by_key(|node| node.priority)
}

fn collect_transition(
    definition: &NodeDefinition,
    check: &str,
    down: bool,
    previous: &mut bool,
    last_alert: &mut HashMap<String, Instant>,
    events: &mut Vec<String>,
) {
    if down == *previous {
        return;
    }
    let key = format!("{}:{check}", definition.key);
    let now = Instant::now();
    if down
        && last_alert
            .get(&key)
            .map(|last| now.duration_since(*last) < Duration::from_secs(300))
            .unwrap_or(false)
    {
        *previous = down;
        return;
    }
    last_alert.insert(key, now);
    *previous = down;
    let status = if down { "down" } else { "recovered" };
    let icon = if down { "⚠️" } else { "✅" };
    events.push(format!(
        "{icon} {} ({}): {check} {status}.",
        definition.name, definition.ip
    ));
}

async fn accept_gossip(
    State(shared): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(gossip): Json<Gossip>,
) -> Response {
    if !authorized_node(&shared, &addr, &gossip.node) {
        return error_response(StatusCode::FORBIDDEN, "node identity mismatch");
    }
    let Some(definition) = shared
        .config
        .nodes
        .iter()
        .find(|node| node.key == gossip.node)
    else {
        return error_response(StatusCode::NOT_FOUND, "unknown node");
    };
    if definition.priority != gossip.priority {
        return error_response(StatusCode::FORBIDDEN, "priority mismatch");
    }
    let mut inner = shared.inner.write().await;
    inner.peers.insert(
        gossip.node,
        PeerRuntime {
            last_seen: Instant::now(),
            telegram_offset: gossip.telegram_offset,
        },
    );
    StatusCode::OK.into_response()
}

async fn ingest(
    State(shared): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(heartbeat): Json<Heartbeat>,
) -> Response {
    if !authorized_node(&shared, &addr, &heartbeat.node) {
        return error_response(StatusCode::FORBIDDEN, "node identity mismatch");
    }
    let mut inner = shared.inner.write().await;
    touch_peer(&mut inner, &heartbeat.node, &shared.config);
    let runtime = inner.nodes.entry(heartbeat.node.clone()).or_default();
    runtime.heartbeat = Some(heartbeat);
    runtime.last_seen = Some(Instant::now());
    StatusCode::OK.into_response()
}

async fn next_command(
    State(shared): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(node): Path<String>,
) -> Response {
    if !authorized_node(&shared, &addr, &node) {
        return error_response(StatusCode::FORBIDDEN, "node identity mismatch");
    }
    let mut inner = shared.inner.write().await;
    touch_peer(&mut inner, &node, &shared.config);
    if !shared.is_leader.load(Ordering::Acquire) {
        return StatusCode::NO_CONTENT.into_response();
    }
    let Some(index) = inner
        .commands
        .iter()
        .position(|command| command.node == node)
    else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let command = inner.commands.remove(index).expect("position checked");
    Json(command).into_response()
}

async fn accept_result(
    State(shared): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(payload): Json<CommandResult>,
) -> Response {
    if !authorized_node(&shared, &addr, &payload.node) {
        return error_response(StatusCode::FORBIDDEN, "node identity mismatch");
    }
    let mut inner = shared.inner.write().await;
    touch_peer(&mut inner, &payload.node, &shared.config);
    if inner
        .active_commands
        .get(&payload.command_id)
        .map(|command| command.node != payload.node)
        .unwrap_or(false)
    {
        return error_response(StatusCode::FORBIDDEN, "command owner mismatch");
    }
    if let Some(runtime) = inner.nodes.get_mut(&payload.node) {
        if let Ok(result) = &payload.result {
            if let Some(heartbeat) = runtime.heartbeat.as_mut() {
                heartbeat.speedtest = Some(result.clone());
            }
        }
    }
    if let Some(command) = inner.active_commands.remove(&payload.command_id) {
        let success = payload.result.is_ok();
        let _ = command.waiter.send(payload.result);
        info!(node = %payload.node, command_id = %payload.command_id, success, "speedtest result accepted");
    }
    StatusCode::OK.into_response()
}

fn touch_peer(inner: &mut Inner, node: &str, config: &Config) {
    if !config.nodes.iter().any(|definition| definition.key == node) {
        return;
    }
    let now = Instant::now();
    if let Some(peer) = inner.peers.get_mut(node) {
        peer.last_seen = now;
    } else {
        inner.peers.insert(
            node.to_string(),
            PeerRuntime {
                last_seen: now,
                telegram_offset: 0,
            },
        );
    }
}

fn authorized_node(shared: &Coordinator, addr: &SocketAddr, node: &str) -> bool {
    shared
        .config
        .nodes
        .iter()
        .find(|definition| definition.key == node)
        .and_then(|definition| definition.wg_ip.parse::<std::net::IpAddr>().ok())
        .map(|expected| normalize_ip(expected) == normalize_ip(addr.ip()))
        .unwrap_or(false)
}

fn normalize_ip(ip: std::net::IpAddr) -> std::net::IpAddr {
    match ip {
        std::net::IpAddr::V6(ip) => ip
            .to_ipv4_mapped()
            .map(std::net::IpAddr::V4)
            .unwrap_or(std::net::IpAddr::V6(ip)),
        other => other,
    }
}

fn error_response(status: StatusCode, error: &str) -> Response {
    (
        status,
        Json(ErrorBody {
            error: error.to_string(),
        }),
    )
        .into_response()
}

fn seconds_to_next_midnight_msk() -> i64 {
    let msk = FixedOffset::east_opt(3 * 3600).expect("fixed offset");
    let now = chrono::Utc::now().with_timezone(&msk);
    let next_date = now
        .date_naive()
        .succ_opt()
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(now.year() + 1, 1, 1).expect("date"));
    let next = next_date
        .and_hms_opt(0, 0, 0)
        .expect("midnight")
        .and_local_timezone(msk)
        .single()
        .expect("local time");
    next.timestamp() - now.timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_midnight_is_positive() {
        assert!(seconds_to_next_midnight_msk() > 0);
        assert!(seconds_to_next_midnight_msk() <= 86_400);
    }

    #[test]
    fn election_requires_majority_and_prefers_priority() {
        let config: crate::config::Config =
            toml::from_str(include_str!("../deploy/config.example.toml")).expect("parse config");
        assert!(!has_quorum(2, 5));
        assert!(has_quorum(3, 5));
        let alive = HashSet::from(["PL-1".to_string(), "DE-1".to_string(), "SE-1".to_string()]);
        let candidate = preferred_candidate(&config.nodes, &alive).expect("candidate");
        assert_eq!(candidate.key, "DE-1");
        let alive_without_de =
            HashSet::from(["PL-1".to_string(), "SE-1".to_string(), "RU-1".to_string()]);
        assert_eq!(
            preferred_candidate(&config.nodes, &alive_without_de)
                .expect("candidate")
                .key,
            "PL-1"
        );
    }

    #[test]
    fn ipv4_mapped_ipv6_is_normalized() {
        let mapped = std::net::IpAddr::V6("::ffff:10.8.0.6".parse().expect("ipv6"));
        assert_eq!(normalize_ip(mapped).to_string(), "10.8.0.6");
    }
}
