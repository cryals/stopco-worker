use crate::{
    agent::Agent,
    config::{Config, NodeDefinition, TunnelDefinition},
    format::{self, NodeView, TunnelView},
    models::{
        msk_time, now_timestamp, Command, CommandKind, CommandResult, Gossip, HealthState,
        Heartbeat, PeerIdentity, ProxyApiResponse, ProxyInfo, SpeedtestResult, VoteRequest,
        VoteResponse,
    },
    prometheus,
    telegram::TelegramClient,
    telemetry,
    tls::{self, ServerIdentity},
};
use anyhow::{Context, Result};
use axum::{
    extract::{ConnectInfo, DefaultBodyLimit, Extension, Json, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use futures::{future::join_all, StreamExt};
use hyper::server::conn::http1;
use hyper_util::{rt::tokio::TokioIo, service::TowerToHyperService};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    fs,
    io::Write,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex as StdMutex,
    },
    time::{Duration, Instant},
};
use time::{OffsetDateTime, UtcOffset};
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot, OwnedSemaphorePermit, RwLock, Semaphore},
    time::{interval, timeout},
};
use tokio_rustls::TlsAcceptor;
use tower::ServiceExt;
use tower_http::{timeout::TimeoutLayer, trace::TraceLayer};
use tower_service::Service;
use tracing::{info, warn, Instrument};

type Shared = Arc<Coordinator>;
const MAX_PROXY_BODY: usize = 1024 * 1024;
const LEADER_LEASE: Duration = Duration::from_secs(10);
const PEER_STALE: Duration = Duration::from_secs(12);
const ELECTION_TIMEOUT: Duration = Duration::from_secs(4);
const COMMAND_LEADER_GRACE: Duration = Duration::from_secs(5);
const COMMAND_GLOBAL_INTERVAL: Duration = Duration::from_millis(250);
const MAX_COMMAND_CHATS: usize = 4096;
const MAX_HANDSHAKES_PER_IP: usize = 4;
const DISK_ALERT_PERCENT: f64 = 90.0;
const DISK_CLEAR_PERCENT: f64 = 87.0;
const RAM_ALERT_PERCENT: f64 = 95.0;
const RAM_CLEAR_PERCENT: f64 = 92.0;
const RESOURCE_REMINDER: Duration = Duration::from_secs(6 * 60 * 60);
const ALERT_THROTTLE: Duration = Duration::from_secs(300);
const INCIDENT_REMINDER: Duration = Duration::from_secs(30 * 60);
const TUNNEL_CONFIRMATIONS: u32 = 2;
const NIGHTLY_REASON_LIMIT: usize = 200;
const TELEGRAM_MESSAGE_LIMIT: usize = 4096;

#[derive(Debug, Default, Serialize, Deserialize)]
struct ElectionRecord {
    term: u64,
    voted_for: Option<String>,
    #[serde(default)]
    speedtest_day: i64,
    #[serde(default)]
    speedtest_daily_count: u32,
}

#[derive(Default)]
struct NodeRuntime {
    heartbeat: Option<Heartbeat>,
    last_seen: Option<Instant>,
}

struct PeerRuntime {
    last_seen: Instant,
    leader: Option<String>,
    #[allow(dead_code)]
    leader_term: Option<u64>,
    #[allow(dead_code)]
    telegram_offset: i64,
    speedtest_day: i64,
    speedtest_daily_count: u32,
}

#[derive(Clone, Default)]
struct AlertState {
    worker_down: bool,
    remnanode_down: bool,
    front_proxy_down: bool,
    tunnels: HashMap<String, HealthState>,
}

#[derive(Default)]
struct ResourceState {
    disk_high: bool,
    ram_high: bool,
    last_notified: Option<Instant>,
}

impl AlertState {
    fn down_checks(&self) -> Vec<String> {
        let mut checks = Vec::new();
        if self.worker_down {
            checks.push("worker".to_string());
        }
        if self.remnanode_down {
            checks.push("remnanode".to_string());
        }
        if self.front_proxy_down {
            checks.push("front proxy".to_string());
        }
        checks.extend(
            self.tunnels
                .iter()
                .filter(|(_, state)| **state == HealthState::Down)
                .map(|(label, _)| format!("{label} tunnel")),
        );
        checks.sort();
        checks
    }

    fn unknown_checks(&self) -> Vec<String> {
        let mut checks = self
            .tunnels
            .iter()
            .filter(|(_, state)| **state == HealthState::Unknown)
            .map(|(label, _)| format!("{label} tunnel"))
            .collect::<Vec<_>>();
        checks.sort();
        checks
    }
}

#[derive(Clone, Default)]
struct IncidentRecord {
    announced: BTreeSet<String>,
    started_at: Option<Instant>,
    last_notified: Option<Instant>,
}

struct ActiveCommand {
    node: String,
    term: u64,
    created_at: Instant,
    waiter: oneshot::Sender<Result<SpeedtestResult, String>>,
    _permit: OwnedSemaphorePermit,
}

struct HandshakePermit {
    counts: Arc<StdMutex<HashMap<IpAddr, usize>>>,
    ip: IpAddr,
}

impl Drop for HandshakePermit {
    fn drop(&mut self) {
        let mut counts = self
            .counts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(count) = counts.get_mut(&self.ip) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                counts.remove(&self.ip);
            }
        }
    }
}

#[derive(Default)]
struct Inner {
    peers: HashMap<String, PeerRuntime>,
    leader: Option<String>,
    leader_term: Option<u64>,
    leader_since: Option<Instant>,
    leader_seen_at: Option<i64>,
    leader_offset_hint: Option<(String, u64, i64)>,
    term: u64,
    voted_for: Option<String>,
    votes: HashMap<String, u64>,
    election_started: Option<Instant>,
    election_eligible_at: Option<Instant>,
    telegram_offset: i64,
    nodes: HashMap<String, NodeRuntime>,
    proxies: Vec<ProxyInfo>,
    proxy_api_ok: bool,
    proxy_updated_at: Option<Instant>,
    tunnel_down_counts: HashMap<String, u32>,
    tunnel_up_counts: HashMap<String, u32>,
    proxy_failures: u32,
    proxy_was_down: bool,
    proxy_down_since: Option<Instant>,
    proxy_last_notified: Option<Instant>,
    proxy_announced: bool,
    commands: VecDeque<Command>,
    active_commands: HashMap<String, ActiveCommand>,
    incidents: HashMap<String, IncidentRecord>,
    resources: HashMap<String, ResourceState>,
    chat_last_command: HashMap<i64, Instant>,
    last_command_global: Option<Instant>,
    chat_last_speedtest: HashMap<i64, Instant>,
    peer_request_times: HashMap<String, VecDeque<Instant>>,
    speedtest_day: i64,
    speedtest_daily_count: u32,
}

pub struct Coordinator {
    config: Config,
    client: Client,
    internal_client: Client,
    server_identity: ServerIdentity,
    telegram: TelegramClient,
    inner: RwLock<Inner>,
    is_leader: Arc<AtomicBool>,
    current_term: Arc<AtomicU64>,
    speedtest_slots: Arc<Semaphore>,
    connection_slots: Arc<Semaphore>,
    handshake_counts: Arc<StdMutex<HashMap<IpAddr, usize>>>,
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
    ) -> Result<Self> {
        let election_path = config.state_dir.join("election.json");
        let election = load_election_record(&election_path)?;
        let current_term = Arc::new(AtomicU64::new(election.term));
        let speedtest_day = current_msk_day();
        let speedtest_daily_count = if election.speedtest_day == speedtest_day {
            election.speedtest_daily_count
        } else {
            0
        };
        Ok(Self {
            config,
            client,
            internal_client,
            server_identity,
            telegram,
            inner: RwLock::new(Inner {
                peers: HashMap::new(),
                leader: None,
                leader_term: None,
                leader_since: None,
                leader_seen_at: None,
                leader_offset_hint: None,
                term: election.term,
                voted_for: election.voted_for,
                votes: HashMap::new(),
                election_started: None,
                election_eligible_at: None,
                telegram_offset: 0,
                nodes: HashMap::new(),
                proxies: Vec::new(),
                proxy_api_ok: false,
                proxy_updated_at: None,
                tunnel_down_counts: HashMap::new(),
                tunnel_up_counts: HashMap::new(),
                proxy_failures: 0,
                proxy_was_down: false,
                proxy_down_since: None,
                proxy_last_notified: None,
                proxy_announced: false,
                commands: VecDeque::new(),
                active_commands: HashMap::new(),
                incidents: HashMap::new(),
                resources: HashMap::new(),
                chat_last_command: HashMap::new(),
                last_command_global: None,
                chat_last_speedtest: HashMap::new(),
                peer_request_times: HashMap::new(),
                speedtest_day,
                speedtest_daily_count,
            }),
            is_leader: Arc::new(AtomicBool::new(false)),
            current_term,
            speedtest_slots: Arc::new(Semaphore::new(1)),
            connection_slots: Arc::new(Semaphore::new(32)),
            handshake_counts: Arc::new(StdMutex::new(HashMap::new())),
        })
    }

    pub async fn run(self: Arc<Self>) -> Result<()> {
        let config = self.config.clone();
        let client = self.internal_client.clone();
        let current_term = self.current_term.clone();
        let local_agent =
            tokio::spawn(async move { Agent::with_term(config, client, current_term).run().await });

        let server_state = self.clone();
        let server = tokio::spawn(async move { server_state.serve().await });
        let metrics_state = self.clone();
        let metrics = tokio::spawn(async move {
            if metrics_state.config.metrics.enabled {
                metrics_state.serve_metrics().await
            } else {
                std::future::pending::<()>().await;
                Ok(())
            }
        });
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
            result = metrics => result.context("metrics task")??,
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
        let listen_addr: SocketAddr = self
            .config
            .listen_addr
            .parse()
            .context("parse listen address")?;
        let rustls_config = tls::build_server_config(self.server_identity.clone())?;
        let acceptor = TlsAcceptor::from(rustls_config);
        let listener = TcpListener::bind(listen_addr)
            .await
            .context("bind coordinator API")?;
        let app = Router::new()
            .route("/health", get(|| async { "ok" }))
            .route("/api/v1/ingest", post(ingest))
            .route("/api/v1/gossip", post(accept_gossip))
            .route("/api/v1/vote", post(accept_vote))
            .route("/api/v1/commands/{node}", get(next_command))
            .route("/api/v1/results", post(accept_result))
            .layer(DefaultBodyLimit::max(16 * 1024))
            .layer(TimeoutLayer::with_status_code(
                StatusCode::SERVICE_UNAVAILABLE,
                Duration::from_secs(15),
            ))
            .layer(TraceLayer::new_for_http())
            .layer(tower::limit::ConcurrencyLimitLayer::new(64))
            .layer(axum::middleware::from_fn(telemetry::trace_request))
            .with_state(self.clone());
        info!(address = %listen_addr, "coordinator mTLS API listening");

        loop {
            let (stream, addr) = listener
                .accept()
                .await
                .context("accept worker connection")?;
            let Ok(_permit) = self.connection_slots.clone().try_acquire_owned() else {
                continue;
            };
            let Some(handshake_permit) =
                Self::try_acquire_handshake(&self.handshake_counts, addr.ip())
            else {
                continue;
            };
            let acceptor = acceptor.clone();
            let app = app.clone();
            tokio::spawn(async move {
                let tls = match timeout(Duration::from_secs(10), acceptor.accept(stream)).await {
                    Ok(Ok(stream)) => stream,
                    _ => return,
                };
                drop(handshake_permit);
                let Some(cert) = tls
                    .get_ref()
                    .1
                    .peer_certificates()
                    .and_then(|certificates| certificates.first())
                else {
                    return;
                };
                let peer = PeerIdentity {
                    cert_sha256: hex::encode(Sha256::digest(cert.as_ref())),
                };
                let mut make = app.into_make_service_with_connect_info::<SocketAddr>();
                let service = make.call(addr).await.expect("infallible router service");
                let service = service.map_request(
                    move |mut request: hyper::Request<hyper::body::Incoming>| {
                        request.extensions_mut().insert(peer.clone());
                        request
                    },
                );
                let _ = http1::Builder::new()
                    .keep_alive(false)
                    .serve_connection(TokioIo::new(tls), TowerToHyperService::new(service))
                    .await;
            });
        }
    }

    async fn serve_metrics(self: Arc<Self>) -> Result<()> {
        let address: SocketAddr = self
            .config
            .metrics
            .listen_addr
            .parse()
            .context("parse metrics listen address")?;
        prometheus::serve(address, self.clone()).await
    }

    pub(crate) async fn prometheus_snapshot(&self) -> prometheus::Snapshot {
        let inner = self.inner.read().await;
        let now = Instant::now();
        let stale_after = Duration::from_secs(self.config.stale_after_secs);
        let mut mesh_nodes_alive = 0;
        let mut nodes = Vec::with_capacity(self.config.nodes.len());
        for definition in &self.config.nodes {
            let runtime = inner.nodes.get(&definition.key);
            let local = definition.key == self.config.node_name;
            let up = local
                || runtime
                    .and_then(|runtime| runtime.last_seen)
                    .is_some_and(|seen| now.duration_since(seen) <= stale_after);
            if up {
                mesh_nodes_alive += 1;
            }
            let tunnels = definition
                .tunnels
                .iter()
                .map(|tunnel| prometheus::TunnelSnapshot {
                    name: tunnel.label.clone(),
                    state: self.tunnel_state(definition, tunnel, &inner),
                })
                .collect();
            nodes.push(prometheus::NodeSnapshot {
                node_id: definition.key.clone(),
                up,
                heartbeat: runtime
                    .and_then(|runtime| runtime.heartbeat.as_ref())
                    .cloned(),
                tunnels,
            });
        }
        let proxy_api_up = inner.proxy_api_ok
            && inner
                .proxy_updated_at
                .is_some_and(|updated| now.duration_since(updated) <= Duration::from_secs(120));
        prometheus::Snapshot {
            node_id: self.config.node_name.clone(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            mode: format!("{:?}", self.config.mode).to_ascii_lowercase(),
            leader: inner.leader.clone(),
            term: inner.term,
            proxy_api_up,
            mesh_nodes_alive,
            mesh_nodes_total: self.config.nodes.len(),
            nodes,
        }
    }

    fn try_acquire_handshake(
        counts: &Arc<StdMutex<HashMap<IpAddr, usize>>>,
        ip: IpAddr,
    ) -> Option<HandshakePermit> {
        let mut guard = counts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let count = guard.entry(ip).or_default();
        if *count >= MAX_HANDSHAKES_PER_IP {
            return None;
        }
        *count += 1;
        Some(HandshakePermit {
            counts: Arc::clone(counts),
            ip,
        })
    }

    async fn gossip_loop(self: Arc<Self>) -> Result<()> {
        let mut ticker = interval(Duration::from_secs(2));
        loop {
            ticker.tick().await;
            let day = current_msk_day();
            {
                let mut inner = self.inner.write().await;
                if inner.speedtest_day != day {
                    inner.speedtest_day = day;
                    inner.speedtest_daily_count = 0;
                }
                if inner.leader.as_deref() == Some(self.config.node_name.as_str()) {
                    inner.leader_seen_at = Some(now_timestamp());
                }
            }
            let gossip = {
                let inner = self.inner.read().await;
                Gossip {
                    node: self.config.node_name.clone(),
                    priority: self.config.local_node().priority,
                    term: inner.term,
                    leader: inner.leader.clone(),
                    leader_term: inner.leader_term,
                    leader_seen_at: inner.leader_seen_at,
                    telegram_offset: inner.telegram_offset,
                    speedtest_day: inner.speedtest_day,
                    speedtest_daily_count: inner.speedtest_daily_count,
                    timestamp: now_timestamp(),
                }
            };
            let client = self.internal_client.clone();
            let futures = self.config.peer_urls().into_iter().map(|(node, base)| {
                let client = client.clone();
                let gossip = gossip.clone();
                let span =
                    tracing::info_span!("gossip_replicate", node = %node, otel.kind = "client");
                async move {
                    let request = telemetry::inject_trace_context(
                        client.post(format!("{base}/api/v1/gossip")).json(&gossip),
                    );
                    request
                        .timeout(Duration::from_secs(5))
                        .send()
                        .await
                        .map(|_| node)
                }
                .instrument(span)
            });
            for result in join_all(futures).await {
                if let Err(error) = result {
                    warn!(error = %error, "gossip replication failed");
                }
            }
        }
    }

    async fn election_loop(self: Arc<Self>) -> Result<()> {
        let mut ticker = interval(Duration::from_secs(1));
        let mut last_state_log = Instant::now();
        loop {
            ticker.tick().await;
            let election = {
                let mut inner = self.inner.write().await;
                let now = Instant::now();
                if now.duration_since(last_state_log) >= Duration::from_secs(30) {
                    info!(
                        node = %self.config.node_name,
                        alive = self.config.nodes.iter().filter(|definition| {
                            definition.key == self.config.node_name
                                || inner.peers.get(&definition.key)
                                    .map(|peer| now.duration_since(peer.last_seen) <= PEER_STALE)
                                    .unwrap_or(false)
                        }).count(),
                        leader = %inner.leader.as_deref().unwrap_or("none"),
                        term = inner.term,
                        leader_seen_at = ?inner.leader_seen_at,
                        eligible_in_secs = inner.election_eligible_at
                            .map(|at| at.saturating_duration_since(now).as_secs()),
                        election_running = inner.election_started.is_some(),
                        "election state"
                    );
                    last_state_log = now;
                }
                let alive = self
                    .config
                    .nodes
                    .iter()
                    .filter(|definition| {
                        definition.key == self.config.node_name
                            || inner
                                .peers
                                .get(&definition.key)
                                .map(|peer| now.duration_since(peer.last_seen) <= PEER_STALE)
                                .unwrap_or(false)
                    })
                    .collect::<Vec<_>>();
                if !has_quorum(alive.len(), self.config.nodes.len()) {
                    if inner.leader.take().is_some() {
                        info!(node = %self.config.node_name, "lost leader quorum");
                    }
                    relinquish_leadership(&mut inner);
                    inner.leader_term = None;
                    inner.leader_since = None;
                    inner.leader_seen_at = None;
                    inner.votes.clear();
                    inner.election_started = None;
                    inner
                        .election_eligible_at
                        .get_or_insert(now + self.election_delay());
                    self.is_leader.store(false, Ordering::Release);
                    None
                } else if inner.leader.as_deref() == Some(self.config.node_name.as_str()) {
                    None
                } else {
                    let preferred = alive.iter().min_by_key(|node| node.priority).copied();
                    let leader_priority = inner
                        .leader
                        .as_ref()
                        .and_then(|leader| {
                            self.config.nodes.iter().find(|node| node.key == *leader)
                        })
                        .map(|node| node.priority);
                    let preempt = leader_priority
                        .map(|priority| should_preempt(self.config.local_node().priority, priority))
                        .unwrap_or(false);
                    let now_timestamp = now_timestamp();
                    let leader_lease_valid = inner.leader.is_some()
                        && leader_lease_valid(inner.leader_seen_at, now_timestamp);
                    if leader_lease_valid && !preempt {
                        inner.election_eligible_at = None;
                        inner.election_started = None;
                        None
                    } else {
                        if preempt && inner.election_eligible_at.is_none() {
                            info!(
                                node = %self.config.node_name,
                                leader = %inner.leader.as_deref().unwrap_or("none"),
                                term = inner.term,
                                "preemption scheduled"
                            );
                        }
                        inner.election_eligible_at.get_or_insert(
                            now + campaign_delay(
                                self.config.local_node().priority,
                                preferred.map(|node| node.priority),
                            ),
                        );
                        let eligible = inner
                            .election_eligible_at
                            .map(|at| now >= at)
                            .unwrap_or(false);
                        let retry = inner
                            .election_started
                            .map(|started| now.duration_since(started) >= ELECTION_TIMEOUT)
                            .unwrap_or(true);
                        if eligible && retry {
                            Some(self.start_election(&mut inner, now)?)
                        } else {
                            None
                        }
                    }
                }
            };
            if let Some(term) = election {
                self.request_votes(term).await?;
            }
        }
    }

    fn election_delay(&self) -> Duration {
        Duration::from_secs(u64::from((self.config.local_node().priority / 10).max(1)))
    }

    fn start_election(&self, inner: &mut Inner, now: Instant) -> Result<u64> {
        let term = inner.term.saturating_add(1).max(now_timestamp() as u64);
        self.advance_term(inner, term)?;
        inner.voted_for = Some(self.config.node_name.clone());
        inner.votes.insert(self.config.node_name.clone(), term);
        inner.election_started = Some(now);
        inner.election_eligible_at = None;
        self.persist_election(inner)?;
        info!(node = %self.config.node_name, term, "started election");
        Ok(term)
    }

    async fn request_votes(&self, term: u64) -> Result<()> {
        let request = VoteRequest {
            term,
            candidate: self.config.node_name.clone(),
            timestamp: now_timestamp(),
        };
        let client = self.internal_client.clone();
        let futures = self.config.peer_urls().into_iter().map(|(node, base)| {
            let client = client.clone();
            let request = request.clone();
            let span = tracing::info_span!("vote_request", node = %node, otel.kind = "client");
            async move {
                let request = telemetry::inject_trace_context(
                    client.post(format!("{base}/api/v1/vote")).json(&request),
                );
                let response = request
                    .timeout(Duration::from_secs(3))
                    .send()
                    .await
                    .with_context(|| format!("send vote request to {node}"))?;
                if !response.status().is_success() {
                    anyhow::bail!("vote request to {node} returned {}", response.status());
                }
                let body: VoteResponse = response
                    .json()
                    .await
                    .with_context(|| format!("decode vote response from {node}"))?;
                Ok((node, body))
            }
            .instrument(span)
        });
        let responses = join_all(futures).await;
        let mut inner = self.inner.write().await;
        if inner.term != term || inner.voted_for.as_deref() != Some(self.config.node_name.as_str())
        {
            return Ok(());
        }
        for response in responses.into_iter().flatten() {
            let (node, vote) = response;
            if vote.term > term {
                self.advance_term(&mut inner, vote.term)?;
                return Ok(());
            }
            if vote.term == term && vote.granted {
                inner.votes.insert(node, term);
            }
        }
        info!(node = %self.config.node_name, term, votes = inner.votes.len(), "election vote result");
        if has_quorum(inner.votes.len(), self.config.nodes.len()) {
            self.become_leader(&mut inner, Instant::now())?;
        }
        Ok(())
    }

    fn advance_term(&self, inner: &mut Inner, term: u64) -> Result<()> {
        if term <= inner.term {
            return Ok(());
        }
        let was_leader = inner.leader.as_deref() == Some(self.config.node_name.as_str());
        relinquish_leadership(inner);
        inner.term = term;
        inner.voted_for = None;
        inner.votes.clear();
        inner.leader = None;
        inner.leader_term = None;
        inner.leader_since = None;
        inner.leader_seen_at = None;
        inner.election_started = None;
        inner.election_eligible_at = Some(Instant::now() + self.election_delay());
        self.is_leader.store(false, Ordering::Release);
        self.current_term.store(term, Ordering::Release);
        self.persist_election(inner)?;
        if was_leader {
            info!(node = %self.config.node_name, term, "stepped down for newer term");
        }
        Ok(())
    }

    fn become_leader(&self, inner: &mut Inner, now: Instant) -> Result<()> {
        let term = inner.term;
        let day = current_msk_day();
        if inner.speedtest_day != day {
            inner.speedtest_day = day;
            inner.speedtest_daily_count = 0;
        }
        inner.speedtest_daily_count =
            replicated_speedtest_count(inner).min(self.config.speedtest_daily_limit);
        // Start polling from the beginning of Telegram's update window. A stale
        // replicated offset can silently skip every pending command; old updates
        // are filtered by message date in telegram_loop instead.
        inner.telegram_offset = 0;
        inner.leader = Some(self.config.node_name.clone());
        inner.leader_term = Some(term);
        inner.leader_since = Some(now);
        inner.leader_seen_at = Some(now_timestamp());
        inner.leader_offset_hint =
            Some((self.config.node_name.clone(), term, inner.telegram_offset));
        inner.votes.clear();
        inner.election_started = None;
        inner.election_eligible_at = None;
        inner.incidents.clear();
        inner.proxy_was_down = false;
        inner.proxy_down_since = None;
        inner.proxy_last_notified = None;
        inner.proxy_announced = false;
        self.persist_election(inner)?;
        self.is_leader.store(true, Ordering::Release);
        info!(node = %self.config.node_name, term, "became leader");
        Ok(())
    }

    fn persist_election(&self, inner: &Inner) -> Result<()> {
        save_election_record(
            &self.config.state_dir.join("election.json"),
            &ElectionRecord {
                term: inner.term,
                voted_for: inner.voted_for.clone(),
                speedtest_day: inner.speedtest_day,
                speedtest_daily_count: inner.speedtest_daily_count,
            },
        )
    }

    async fn proxy_loop(self: Arc<Self>) -> Result<()> {
        let mut ticker = interval(Duration::from_secs(30));
        loop {
            ticker.tick().await;
            match self.fetch_proxies().await {
                Ok(proxies) => {
                    let count = proxies.len();
                    let mut inner = self.inner.write().await;
                    inner.proxies = proxies;
                    inner.proxy_api_ok = true;
                    inner.proxy_updated_at = Some(Instant::now());
                    inner.proxy_failures = 0;
                    let mut samples = Vec::new();
                    for definition in &self.config.nodes {
                        for tunnel in &definition.tunnels {
                            samples.push((
                                format!("{}:{}", definition.key, tunnel.label),
                                self.tunnel_state(definition, tunnel, &inner),
                            ));
                        }
                    }
                    let Inner {
                        tunnel_down_counts,
                        tunnel_up_counts,
                        ..
                    } = &mut *inner;
                    for (key, state) in samples {
                        track_tunnel_sample(tunnel_down_counts, tunnel_up_counts, &key, state);
                    }
                    info!(count, "proxy API refreshed");
                }
                Err(error) => {
                    warn!(error = %error, "proxy API poll failed");
                    let mut inner = self.inner.write().await;
                    inner.proxy_api_ok = false;
                    inner.proxy_failures = inner.proxy_failures.saturating_add(1);
                    // Every tunnel sample is unknown while the API is down, so
                    // confirmation streaks must start over.
                    inner.tunnel_down_counts.clear();
                    inner.tunnel_up_counts.clear();
                }
            }
        }
    }

    async fn fetch_proxies(&self) -> Result<Vec<ProxyInfo>> {
        match timeout(Duration::from_secs(12), self.fetch_proxies_http()).await {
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
        if response
            .content_length()
            .is_some_and(|len| len > MAX_PROXY_BODY as u64)
        {
            anyhow::bail!("proxy API response too large");
        }
        let mut bytes = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("read proxy API")?;
            if bytes.len() + chunk.len() > MAX_PROXY_BODY {
                anyhow::bail!("proxy API response too large");
            }
            bytes.extend_from_slice(&chunk);
        }
        parse_proxy_response(&bytes)
    }

    async fn fetch_proxies_curl(&self) -> Result<Vec<ProxyInfo>> {
        let output = timeout(
            Duration::from_secs(10),
            tokio::process::Command::new("curl")
                .args([
                    "-4",
                    "-fsS",
                    "--max-time",
                    "8",
                    "--max-filesize",
                    "1048576",
                    &self.config.public_api_url,
                ])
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
        parse_proxy_response(&output.stdout)
    }

    async fn monitor_loop(self: Arc<Self>) -> Result<()> {
        let mut ticker = interval(Duration::from_secs(5));
        loop {
            ticker.tick().await;
            if !self.is_leader.load(Ordering::Acquire) {
                continue;
            }
            let events = {
                let mut inner = self.inner.write().await;
                let now = Instant::now();
                inner
                    .chat_last_command
                    .retain(|_, seen| now.duration_since(*seen) < Duration::from_secs(3600));
                inner
                    .chat_last_speedtest
                    .retain(|_, seen| now.duration_since(*seen) < Duration::from_secs(86_400));
                let alerting_enabled = inner
                    .leader_since
                    .map(|since| now.duration_since(since) > Duration::from_secs(30))
                    .unwrap_or(false);
                let mut events = Vec::new();
                if alerting_enabled {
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
                        let tunnels = definition
                            .tunnels
                            .iter()
                            .map(|tunnel| {
                                let key = format!("{}:{}", definition.key, tunnel.label);
                                let state = if worker_down {
                                    HealthState::Unknown
                                } else {
                                    self.tunnel_state(definition, tunnel, &inner)
                                };
                                (
                                    tunnel.label.clone(),
                                    confirmed_tunnel_state(
                                        state,
                                        inner.tunnel_up_counts.get(&key).copied().unwrap_or(0),
                                        inner.tunnel_down_counts.get(&key).copied().unwrap_or(0),
                                    ),
                                )
                            })
                            .collect();
                        let current = AlertState {
                            worker_down,
                            remnanode_down: !worker_down
                                && heartbeat.is_some_and(|heartbeat| !heartbeat.remnanode),
                            front_proxy_down: !worker_down
                                && heartbeat.is_some_and(|heartbeat| !heartbeat.front_proxy),
                            tunnels,
                        };
                        let record = inner.incidents.entry(definition.key.clone()).or_default();
                        if let Some(event) = update_incident(definition, record, current, now) {
                            events.push(event);
                        }
                    }

                    for definition in &self.config.nodes {
                        let heartbeat = inner
                            .nodes
                            .get(&definition.key)
                            .filter(|runtime| {
                                runtime.last_seen.is_some_and(|seen| {
                                    now.duration_since(seen)
                                        <= Duration::from_secs(self.config.stale_after_secs)
                                })
                            })
                            .and_then(|runtime| runtime.heartbeat.clone());
                        let Some(heartbeat) = heartbeat else {
                            continue;
                        };
                        let state = inner.resources.entry(definition.key.clone()).or_default();
                        events.extend(resource_events(definition, &heartbeat, state, now));
                    }

                    let proxy_down = inner.proxy_failures >= 2
                        && inner
                            .proxy_updated_at
                            .map(|updated| updated.elapsed() > Duration::from_secs(120))
                            .unwrap_or(true);
                    if proxy_down != inner.proxy_was_down {
                        if proxy_down {
                            inner.proxy_down_since = Some(now);
                        }
                        let throttle_ready = inner
                            .proxy_last_notified
                            .map(|last| now.duration_since(last) >= ALERT_THROTTLE)
                            .unwrap_or(true);
                        if proxy_down {
                            if throttle_ready {
                                events.push(
                                    "⚠️ Proxy API: health data unavailable; tunnel checks are unknown."
                                        .to_string(),
                                );
                                inner.proxy_last_notified = Some(now);
                                inner.proxy_announced = true;
                            }
                        } else if inner.proxy_announced {
                            events.push("✅ Proxy API recovered.".to_string());
                            inner.proxy_last_notified = Some(now);
                            inner.proxy_announced = false;
                        }
                        inner.proxy_was_down = proxy_down;
                        if !proxy_down {
                            inner.proxy_down_since = None;
                        }
                    } else if proxy_down {
                        let reminder = inner
                            .proxy_down_since
                            .is_some_and(|since| now.duration_since(since) >= INCIDENT_REMINDER);
                        let reminder_ready = inner
                            .proxy_last_notified
                            .map(|last| now.duration_since(last) >= INCIDENT_REMINDER)
                            .unwrap_or(true);
                        if reminder && reminder_ready {
                            events.push(
                                "⚠️ Proxy API still unavailable; tunnel checks remain unknown."
                                    .to_string(),
                            );
                            inner.proxy_last_notified = Some(now);
                            inner.proxy_announced = true;
                        }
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
        tunnel: &TunnelDefinition,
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
            let tunnels = self
                .config
                .nodes
                .iter()
                .filter(|peer| peer.key != definition.key)
                .map(|peer| {
                    let reachable = inner
                        .peers
                        .get(&peer.key)
                        .map(|runtime| {
                            now.duration_since(runtime.last_seen)
                                <= Duration::from_secs(self.config.stale_after_secs)
                        })
                        .unwrap_or(false);
                    TunnelView {
                        label: peer.name.replace('-', ""),
                        state: if reachable {
                            HealthState::Up
                        } else {
                            HealthState::Down
                        },
                    }
                })
                .collect();
            let checker_tunnels = definition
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
                wg_tunnels: tunnels,
                checker_tunnels,
            });
        }
        format::status(&views)
    }

    async fn telegram_loop(self: Arc<Self>) -> Result<()> {
        let (sender, mut receiver) = mpsc::channel(64);
        let worker_permits = Arc::new(Semaphore::new(8));
        let worker_state = self.clone();
        tokio::spawn(async move {
            while let Some(message) = receiver.recv().await {
                let Ok(permit) = worker_permits.clone().acquire_owned().await else {
                    continue;
                };
                let state = worker_state.clone();
                tokio::spawn(async move {
                    if let Err(error) = state.handle_message(message).await {
                        warn!(error = %error, "Telegram command failed");
                    }
                    drop(permit);
                });
            }
        });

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
                    let now_ts = OffsetDateTime::now_utc().unix_timestamp();
                    for update in updates {
                        // Always acknowledge the update. An offset that restarts
                        // at 0 replays the Telegram window; stale messages are
                        // dropped below, but the offset must still move past
                        // them or the poll loop gets stuck on the oldest one.
                        let next_offset = {
                            let inner = self.inner.read().await;
                            telegram_next_offset(inner.telegram_offset, update.update_id)
                        };
                        self.inner.write().await.telegram_offset = next_offset;
                        if let Some(message) = update.message {
                            if now_ts - message.date > 300 {
                                continue;
                            }
                            if sender.try_send(message).is_err() {
                                tokio::time::sleep(Duration::from_secs(5)).await;
                                break;
                            }
                        }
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
        let user_id = message.from.as_ref().map(|user| user.id);
        {
            let mut inner = self.inner.write().await;
            let now = Instant::now();
            if !command_admission_allowed(&inner, chat_id, now) {
                return Ok(());
            }
            inner.chat_last_command.insert(chat_id, now);
            inner.last_command_global = Some(now);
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
                if !authorized_command(&self.config, user_id, chat_id) {
                    return self
                        .telegram
                        .send_message(chat_id, "Status is restricted to authorized users.")
                        .await;
                }
                let status = self.status_text().await;
                self.telegram.send_message(chat_id, &status).await
            }
            "/speedtest" => self.handle_speedtest(chat_id, user_id, text).await,
            _ => self
                .telegram
                .send_message(chat_id, "Unknown command. Use /start to see available commands.")
                .await,
        }
    }

    async fn handle_speedtest(&self, chat_id: i64, user_id: Option<i64>, text: &str) -> Result<()> {
        if !authorized_command(&self.config, user_id, chat_id) {
            return self
                .telegram
                .send_message(chat_id, "Speedtest is restricted to authorized users.")
                .await;
        }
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
        let Ok(permit) = self.speedtest_slots.clone().try_acquire_owned() else {
            return self
                .telegram
                .send_message(chat_id, "Speedtest is already running. Try again later.")
                .await;
        };
        let admission = {
            let mut inner = self.inner.write().await;
            let now = Instant::now();
            if inner
                .chat_last_speedtest
                .get(&chat_id)
                .map(|last| now.duration_since(*last) < Duration::from_secs(60))
                .unwrap_or(false)
            {
                Err("Speedtest cooldown: 60 seconds.".to_string())
            } else {
                let day = current_msk_day();
                let previous_day = inner.speedtest_day;
                let previous_count = inner.speedtest_daily_count;
                if inner.speedtest_day != day {
                    inner.speedtest_day = day;
                    inner.speedtest_daily_count = 0;
                }
                if inner.speedtest_daily_count >= self.config.speedtest_daily_limit {
                    Err("Daily Speedtest quota reached.".to_string())
                } else if let Err(error) = self.validate_speedtest_slot(&inner, &definition.key) {
                    Err(error.to_string())
                } else {
                    inner.chat_last_speedtest.insert(chat_id, now);
                    inner.speedtest_daily_count = inner.speedtest_daily_count.saturating_add(1);
                    if let Err(error) = self.persist_election(&inner) {
                        inner.chat_last_speedtest.remove(&chat_id);
                        inner.speedtest_day = previous_day;
                        inner.speedtest_daily_count = previous_count;
                        Err(format!("state persistence failed: {error}"))
                    } else {
                        Ok(self.enqueue_speedtest(&mut inner, &definition.key, permit))
                    }
                }
            }
        };
        let receiver = match admission {
            Ok(receiver) => receiver,
            Err(message) => {
                return self.telegram.send_message(chat_id, &message).await;
            }
        };
        self.telegram
            .send_message(
                chat_id,
                &format!("⏳ Speedtest started for {}.", definition.name),
            )
            .await?;
        match timeout(Duration::from_secs(220), receiver).await {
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
                        &format!(
                            "❌ {} Speedtest failed: {}",
                            definition.name,
                            one_line_reason(&error, NIGHTLY_REASON_LIMIT)
                        ),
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

    fn validate_speedtest_slot(&self, inner: &Inner, node: &str) -> Result<()> {
        if inner.leader.as_deref() != Some(self.config.node_name.as_str()) {
            anyhow::bail!("not leader");
        }
        if inner
            .active_commands
            .values()
            .any(|command| command.node == node)
        {
            anyhow::bail!("speedtest already running for {node}");
        }
        Ok(())
    }

    fn enqueue_speedtest(
        &self,
        inner: &mut Inner,
        node: &str,
        permit: OwnedSemaphorePermit,
    ) -> oneshot::Receiver<Result<SpeedtestResult, String>> {
        let id = format!("{node}-{}-{}", inner.term, now_timestamp());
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
                term,
                created_at: Instant::now(),
                waiter: sender,
                _permit: permit,
            },
        );
        receiver
    }

    async fn queue_speedtest(
        &self,
        node: &str,
        permit: OwnedSemaphorePermit,
    ) -> Result<oneshot::Receiver<Result<SpeedtestResult, String>>> {
        let mut inner = self.inner.write().await;
        self.validate_speedtest_slot(&inner, node)?;
        Ok(self.enqueue_speedtest(&mut inner, node, permit))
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
            let mut failures = Vec::new();
            let mut completed = 0;
            for definition in &self.config.nodes {
                if !self.is_leader.load(Ordering::Acquire) {
                    break;
                }
                let Ok(permit) = timeout(
                    Duration::from_secs(300),
                    self.speedtest_slots.clone().acquire_owned(),
                )
                .await
                .context("nightly Speedtest slot")?
                else {
                    warn!(node = %definition.key, "nightly Speedtest slot busy");
                    failures.push(format!("{}: slot busy", definition.key));
                    continue;
                };
                if let Ok(receiver) = self.queue_speedtest(&definition.key, permit).await {
                    match timeout(Duration::from_secs(220), receiver).await {
                        Ok(Ok(Ok(_))) => completed += 1,
                        Ok(Ok(Err(error))) => failures.push(format!("{}: {error}", definition.key)),
                        Ok(Err(_)) => failures.push(format!("{}: waiter closed", definition.key)),
                        Err(_) => failures.push(format!("{}: timed out", definition.key)),
                    }
                }
            }
            if !failures.is_empty() && self.is_leader.load(Ordering::Acquire) {
                let message = nightly_summary(completed, self.config.nodes.len(), &failures);
                if let Err(error) = self
                    .telegram
                    .send_message(self.config.alert_chat_id, &message)
                    .await
                {
                    warn!(error = %error, "nightly Speedtest alert delivery failed");
                }
            }
        }
    }

    async fn authorize_node(&self, addr: &SocketAddr, peer: &PeerIdentity, node: &str) -> bool {
        let Some(definition) = self
            .config
            .nodes
            .iter()
            .find(|definition| definition.key == node)
        else {
            return false;
        };
        if !node_identity_matches(definition, addr, peer) {
            return false;
        }
        let mut inner = self.inner.write().await;
        let requests = inner
            .peer_request_times
            .entry(node.to_string())
            .or_default();
        peer_request_allowed(requests, Instant::now())
    }
}

fn load_election_record(path: &PathBuf) -> Result<ElectionRecord> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).context("parse election state"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(ElectionRecord::default()),
        Err(error) => Err(error).with_context(|| format!("read election state {}", path.display())),
    }
}

fn save_election_record(path: &PathBuf, record: &ElectionRecord) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    let bytes = serde_json::to_vec(record).context("encode election state")?;
    #[cfg(windows)]
    {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(path)
            .with_context(|| format!("write {}", path.display()))?;
        file.write_all(&bytes)?;
        file.sync_all()
            .with_context(|| format!("sync {}", path.display()))
    }
    #[cfg(not(windows))]
    {
        let tmp = path.with_extension("tmp");
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&tmp)
            .with_context(|| format!("write {}", tmp.display()))?;
        file.write_all(&bytes)?;
        file.sync_all()
            .with_context(|| format!("sync {}", tmp.display()))?;
        drop(file);
        fs::rename(&tmp, path).with_context(|| format!("replace {}", path.display()))?;
        let directory =
            fs::File::open(parent).with_context(|| format!("open {}", parent.display()))?;
        directory
            .sync_all()
            .with_context(|| format!("sync directory {}", parent.display()))
    }
}

fn apply_quota_report(inner: &mut Inner, day: i64, count: u32, limit: u32) -> bool {
    let today = current_msk_day();
    if day == today {
        let previous = inner.speedtest_daily_count;
        inner.speedtest_day = today;
        inner.speedtest_daily_count = previous.max(count.min(limit));
        inner.speedtest_daily_count > previous
    } else if inner.speedtest_day != today {
        inner.speedtest_day = today;
        inner.speedtest_daily_count = 0;
        true
    } else {
        false
    }
}

fn replicated_speedtest_count(inner: &Inner) -> u32 {
    inner
        .peers
        .values()
        .filter(|peer| peer.speedtest_day == inner.speedtest_day)
        .map(|peer| peer.speedtest_daily_count)
        .fold(inner.speedtest_daily_count, u32::max)
}

fn parse_proxy_response(bytes: &[u8]) -> Result<Vec<ProxyInfo>> {
    let body: ProxyApiResponse = serde_json::from_slice(bytes).context("decode proxy API")?;
    if !body.success {
        anyhow::bail!("proxy API success=false");
    }
    if body.data.len() > 1000 {
        anyhow::bail!("too many proxies");
    }
    for proxy in &body.data {
        if proxy.name.len() > 512 || proxy.stable_id.len() > 128 || proxy.group_name.len() > 128 {
            anyhow::bail!("proxy API string too long");
        }
    }
    Ok(body.data)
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

fn track_tunnel_sample(
    down_counts: &mut HashMap<String, u32>,
    up_counts: &mut HashMap<String, u32>,
    key: &str,
    state: HealthState,
) {
    match state {
        HealthState::Down => {
            up_counts.remove(key);
            let count = down_counts.entry(key.to_string()).or_insert(0);
            *count = count.saturating_add(1);
        }
        HealthState::Up => {
            down_counts.remove(key);
            let count = up_counts.entry(key.to_string()).or_insert(0);
            *count = count.saturating_add(1);
        }
        HealthState::Unknown => {
            down_counts.remove(key);
            up_counts.remove(key);
        }
    }
}

/// A tunnel only changes its alert state after two consecutive samples agree.
/// One healthy sample is not enough to clear an incident, and one failed sample
/// is not enough to open one.
fn confirmed_tunnel_state(state: HealthState, up_samples: u32, down_samples: u32) -> HealthState {
    match state {
        HealthState::Up if up_samples >= TUNNEL_CONFIRMATIONS => HealthState::Up,
        HealthState::Down if down_samples >= TUNNEL_CONFIRMATIONS => HealthState::Down,
        _ => HealthState::Unknown,
    }
}

fn telegram_next_offset(current: i64, update_id: i64) -> i64 {
    current.max(update_id.saturating_add(1))
}

fn gossip_claims_local_leadership(config: &Config, gossip: &Gossip) -> bool {
    gossip.leader.as_deref() == Some(config.node_name.as_str())
}

fn peers_claiming_local_leadership(inner: &Inner, config: &Config) -> usize {
    inner
        .peers
        .values()
        .filter(|peer| peer.leader.as_deref() == Some(config.node_name.as_str()))
        .count()
}

fn update_incident(
    definition: &NodeDefinition,
    record: &mut IncidentRecord,
    current: AlertState,
    now: Instant,
) -> Option<String> {
    let previous = record.announced.iter().cloned().collect::<Vec<_>>();
    let current_down = current.down_checks();
    let current_unknown = current.unknown_checks();
    let mut open = current_down.iter().cloned().collect::<BTreeSet<_>>();
    open.extend(current_unknown.iter().cloned());

    // Reconcile silently. A check that recovered is dropped, a freshly failed
    // check is added, and neither produces a message on its own: tunnel checks
    // flap on every proxy poll, and announcing each change was the spam source.
    record.announced.retain(|check| open.contains(check));
    record.announced.extend(current_down.iter().cloned());

    if record.announced.is_empty() {
        if previous.is_empty() {
            return None;
        }
        record.started_at = None;
        record.last_notified = Some(now);
        return Some(format!(
            "✅ {} ({}) recovered: {}.",
            definition.name,
            definition.ip,
            previous.join(", ")
        ));
    }

    let first_announcement = previous.is_empty();
    if record.started_at.is_none() {
        record.started_at = Some(now);
    }
    if first_announcement {
        record.last_notified = Some(now);
        return Some(format!(
            "⚠️ {} ({}): down — {}.",
            definition.name,
            definition.ip,
            current_down.join(", ")
        ));
    }

    let reminder_due = record
        .last_notified
        .map(|last| now.duration_since(last) >= INCIDENT_REMINDER)
        .unwrap_or(true);
    if !reminder_due {
        return None;
    }
    record.last_notified = Some(now);
    let minutes = record
        .started_at
        .map(|since| now.duration_since(since).as_secs() / 60)
        .unwrap_or(0);
    let checks = record
        .announced
        .iter()
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "⚠️ {} ({}): still down for {minutes}m — {}.",
        definition.name, definition.ip, checks
    ))
}

fn one_line_reason(text: &str, limit: usize) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("unknown error");
    let cleaned = line
        .chars()
        .filter(|character| !character.is_control())
        .collect::<String>();
    truncate_chars(&cleaned, limit)
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut truncated = text
        .chars()
        .take(limit.saturating_sub(1))
        .collect::<String>();
    truncated.push('…');
    truncated
}

fn nightly_summary(completed: usize, total: usize, failures: &[String]) -> String {
    let header = format!("⚠️ Nightly Speedtest: {completed}/{total} completed; failures — ");
    let mut body = String::new();
    for (index, failure) in failures.iter().enumerate() {
        let reason = one_line_reason(failure, NIGHTLY_REASON_LIMIT);
        let separator = if index == 0 { "" } else { "; " };
        let projected = header.chars().count()
            + body.chars().count()
            + separator.chars().count()
            + reason.chars().count()
            + 1;
        if projected > TELEGRAM_MESSAGE_LIMIT {
            let suffix = format!("{separator}… +{} more", failures.len() - index);
            let budget = TELEGRAM_MESSAGE_LIMIT
                .saturating_sub(header.chars().count() + suffix.chars().count() + 1);
            body = truncate_chars(&body, budget);
            body.push_str(&suffix);
            break;
        }
        body.push_str(separator);
        body.push_str(&reason);
    }
    format!("{header}{body}.")
}

fn resource_percent(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        used as f64 * 100.0 / total as f64
    }
}

fn resource_events(
    definition: &NodeDefinition,
    heartbeat: &Heartbeat,
    state: &mut ResourceState,
    now: Instant,
) -> Vec<String> {
    if !heartbeat.metrics_available {
        return Vec::new();
    }
    let disk = resource_percent(heartbeat.disk_used_bytes, heartbeat.disk_total_bytes);
    let ram = resource_percent(heartbeat.ram_used_bytes, heartbeat.ram_total_bytes);
    let mut events = Vec::new();

    if !state.disk_high && disk >= DISK_ALERT_PERCENT {
        state.disk_high = true;
        events.push(disk_warning(definition, heartbeat, disk));
    } else if state.disk_high && disk <= DISK_CLEAR_PERCENT {
        state.disk_high = false;
        events.push(format!(
            "✅ {} ({}): disk back to normal ({disk:.0}%).",
            definition.name, definition.ip
        ));
    }

    if !state.ram_high && ram >= RAM_ALERT_PERCENT {
        state.ram_high = true;
        events.push(ram_warning(definition, heartbeat, ram));
    } else if state.ram_high && ram <= RAM_CLEAR_PERCENT {
        state.ram_high = false;
        events.push(format!(
            "✅ {} ({}): memory back to normal ({ram:.0}%).",
            definition.name, definition.ip
        ));
    }

    let sustained = state.disk_high || state.ram_high;
    let reminder_due = state
        .last_notified
        .map(|last| now.duration_since(last) >= RESOURCE_REMINDER)
        .unwrap_or(true);
    if sustained && events.is_empty() && reminder_due {
        if state.disk_high {
            events.push(disk_warning(definition, heartbeat, disk));
        }
        if state.ram_high {
            events.push(ram_warning(definition, heartbeat, ram));
        }
    }
    if !events.is_empty() {
        state.last_notified = Some(now);
    }
    events
}

fn disk_warning(definition: &NodeDefinition, heartbeat: &Heartbeat, percent: f64) -> String {
    format!(
        "⚠️ {} ({}): disk {:.0}% used ({}/{}) — free space low.",
        definition.name,
        definition.ip,
        percent,
        format::format_gb(heartbeat.disk_used_bytes),
        format::format_gb(heartbeat.disk_total_bytes)
    )
}

fn ram_warning(definition: &NodeDefinition, heartbeat: &Heartbeat, percent: f64) -> String {
    format!(
        "⚠️ {} ({}): memory {:.0}% used ({}/{}) — memory pressure high.",
        definition.name,
        definition.ip,
        percent,
        format::format_gb(heartbeat.ram_used_bytes),
        format::format_gb(heartbeat.ram_total_bytes)
    )
}

async fn accept_gossip(
    State(shared): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Extension(peer): Extension<PeerIdentity>,
    Json(gossip): Json<Gossip>,
) -> Response {
    if !shared.authorize_node(&addr, &peer, &gossip.node).await {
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
    let valid_leader = gossip.leader.as_ref().is_some_and(|leader| {
        shared.config.nodes.iter().any(|node| node.key == *leader)
            && gossip.leader_term == Some(gossip.term)
            && gossip.leader_seen_at.is_some()
    });
    if definition.priority != gossip.priority
        || (gossip.leader.is_some() && !valid_leader)
        || (gossip.leader.is_none() && gossip.leader_term.is_some())
        || (gossip.leader.is_none() && gossip.leader_seen_at.is_some())
        || gossip
            .leader_seen_at
            .is_some_and(|seen| seen.abs_diff(now_timestamp()) > 300)
        || gossip.telegram_offset < 0
        || gossip.telegram_offset > i64::MAX / 2
        || gossip.timestamp.abs_diff(now_timestamp()) > 300
        || !plausible_term(gossip.term)
    {
        return error_response(StatusCode::FORBIDDEN, "invalid gossip");
    }
    let mut inner = shared.inner.write().await;
    if gossip.term < inner.term {
        return error_response(StatusCode::CONFLICT, "stale gossip term");
    }
    if gossip.term > inner.term {
        if let Err(error) = shared.advance_term(&mut inner, gossip.term) {
            warn!(error = %error, "persist election term failed");
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "election state unavailable",
            );
        }
    }
    let now = Instant::now();
    inner.peers.insert(
        gossip.node.clone(),
        PeerRuntime {
            last_seen: now,
            leader: gossip.leader.clone(),
            leader_term: gossip.leader_term,
            telegram_offset: gossip.telegram_offset,
            speedtest_day: gossip.speedtest_day,
            speedtest_daily_count: gossip.speedtest_daily_count,
        },
    );
    let direct_leader = gossip.leader.as_deref() == Some(gossip.node.as_str()) && valid_leader;
    let previous_quota_day = inner.speedtest_day;
    let previous_quota_count = inner.speedtest_daily_count;
    if direct_leader
        && apply_quota_report(
            &mut inner,
            gossip.speedtest_day,
            gossip.speedtest_daily_count,
            shared.config.speedtest_daily_limit,
        )
    {
        if let Err(error) = shared.persist_election(&inner) {
            inner.speedtest_day = previous_quota_day;
            inner.speedtest_daily_count = previous_quota_count;
            warn!(error = %error, "persist replicated quota failed");
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "election state unavailable",
            );
        }
    }

    if direct_leader {
        if inner.leader.as_deref() == Some(shared.config.node_name.as_str()) {
            return error_response(StatusCode::CONFLICT, "different leader in same term");
        }
        relinquish_leadership(&mut inner);
        inner.leader = gossip.leader.clone();
        inner.leader_term = gossip.leader_term;
        inner.leader_since = Some(now);
        inner.leader_seen_at = gossip.leader_seen_at;
        inner.leader_offset_hint = Some((
            gossip.leader.clone().expect("valid leader"),
            gossip.term,
            gossip.telegram_offset,
        ));
        inner.telegram_offset = gossip.telegram_offset;
        let leader_priority = shared
            .config
            .nodes
            .iter()
            .find(|node| Some(node.key.as_str()) == gossip.leader.as_deref())
            .map(|node| node.priority);
        if !leader_priority
            .map(|priority| should_preempt(shared.config.local_node().priority, priority))
            .unwrap_or(false)
        {
            inner.election_started = None;
            inner.election_eligible_at = None;
        }
        shared.is_leader.store(false, Ordering::Release);
    } else if inner.leader.is_none() && valid_leader {
        inner.leader = gossip.leader.clone();
        inner.leader_term = gossip.leader_term;
        inner.leader_since = None;
        inner.leader_seen_at = gossip.leader_seen_at;
        inner.leader_offset_hint = Some((
            gossip.leader.clone().expect("valid leader"),
            gossip.term,
            gossip.telegram_offset,
        ));
        inner.telegram_offset = gossip.telegram_offset;
    }
    // After a restart the persisted term still says this node leads, but
    // is_leader starts false. Peers report us as leader in gossip; once a
    // quorum agrees, restore the flag so Telegram command polling starts.
    if gossip_claims_local_leadership(&shared.config, &gossip)
        && has_quorum(
            peers_claiming_local_leadership(&inner, &shared.config),
            shared.config.nodes.len(),
        )
        && !shared.is_leader.load(Ordering::Acquire)
        && inner.term == gossip.term
    {
        if let Err(error) = shared.become_leader(&mut inner, Instant::now()) {
            warn!(error = %error, "restore local leadership failed");
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "election state unavailable",
            );
        }
    }
    StatusCode::OK.into_response()
}

async fn accept_vote(
    State(shared): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Extension(peer): Extension<PeerIdentity>,
    Json(request): Json<VoteRequest>,
) -> Response {
    if !shared
        .authorize_node(&addr, &peer, &request.candidate)
        .await
    {
        return error_response(StatusCode::FORBIDDEN, "candidate identity mismatch");
    }
    if request.timestamp.abs_diff(now_timestamp()) > 300 || !plausible_term(request.term) {
        return error_response(StatusCode::FORBIDDEN, "invalid vote timestamp or term");
    }
    let mut inner = shared.inner.write().await;
    if request.term < inner.term {
        return Json(VoteResponse {
            term: inner.term,
            granted: false,
        })
        .into_response();
    }
    if request.term > inner.term {
        if let Err(error) = shared.advance_term(&mut inner, request.term) {
            warn!(error = %error, "persist vote term failed");
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "election state unavailable",
            );
        }
    }
    let already_voted = inner.voted_for.as_deref();
    let granted = already_voted.is_none()
        || already_voted == Some(request.candidate.as_str()) && inner.leader.is_none();
    if granted {
        inner.voted_for = Some(request.candidate);
        inner.election_started = None;
        inner.election_eligible_at = None;
        if let Err(error) = shared.persist_election(&inner) {
            warn!(error = %error, "persist vote failed");
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "election state unavailable",
            );
        }
    }
    if granted {
        info!(node = %shared.config.node_name, candidate = %inner.voted_for.as_deref().unwrap_or_default(), term = inner.term, "vote granted");
    }
    Json(VoteResponse {
        term: inner.term,
        granted,
    })
    .into_response()
}

async fn ingest(
    State(shared): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Extension(peer): Extension<PeerIdentity>,
    Json(heartbeat): Json<Heartbeat>,
) -> Response {
    if !shared.authorize_node(&addr, &peer, &heartbeat.node).await {
        return error_response(StatusCode::FORBIDDEN, "node identity mismatch");
    }
    let Some(definition) = shared
        .config
        .nodes
        .iter()
        .find(|node| node.key == heartbeat.node)
    else {
        return error_response(StatusCode::FORBIDDEN, "unknown node");
    };
    if heartbeat.ip != definition.ip
        || heartbeat.timestamp.abs_diff(now_timestamp()) > 300
        || !heartbeat.cpu_percent.is_finite()
        || !(0.0..=100.0).contains(&heartbeat.cpu_percent)
        || heartbeat.ram_used_bytes > heartbeat.ram_total_bytes
        || heartbeat.disk_used_bytes > heartbeat.disk_total_bytes
        || heartbeat.metrics_available
            && (heartbeat.ram_total_bytes == 0 || heartbeat.disk_total_bytes == 0)
        || !heartbeat.metrics_available
            && (heartbeat.ram_used_bytes != 0
                || heartbeat.ram_total_bytes != 0
                || heartbeat.disk_used_bytes != 0
                || heartbeat.disk_total_bytes != 0)
    {
        return error_response(StatusCode::FORBIDDEN, "invalid heartbeat");
    }
    if heartbeat
        .speedtest
        .as_ref()
        .is_some_and(|result| result.validate().is_err())
    {
        return error_response(StatusCode::FORBIDDEN, "invalid speedtest result");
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
    Extension(peer): Extension<PeerIdentity>,
    Path(node): Path<String>,
) -> Response {
    if !shared.authorize_node(&addr, &peer, &node).await {
        return error_response(StatusCode::FORBIDDEN, "node identity mismatch");
    }
    if !shared.is_leader.load(Ordering::Acquire) {
        return StatusCode::NO_CONTENT.into_response();
    }
    let mut inner = shared.inner.write().await;
    if inner.leader.as_deref() != Some(shared.config.node_name.as_str())
        || inner
            .leader_since
            .map(|since| since.elapsed() < COMMAND_LEADER_GRACE)
            .unwrap_or(true)
    {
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
    Extension(peer): Extension<PeerIdentity>,
    Json(payload): Json<CommandResult>,
) -> Response {
    if !shared.authorize_node(&addr, &peer, &payload.node).await {
        return error_response(StatusCode::FORBIDDEN, "node identity mismatch");
    }
    let mut inner = shared.inner.write().await;
    let Some(command) = inner.active_commands.get(&payload.command_id) else {
        return error_response(StatusCode::NOT_FOUND, "unknown command");
    };
    if command.node != payload.node || command.term != payload.term {
        return error_response(StatusCode::FORBIDDEN, "command term or owner mismatch");
    }
    if let Ok(result) = &payload.result {
        if result.validate().is_err() {
            return error_response(StatusCode::FORBIDDEN, "invalid speedtest result");
        }
    } else if payload
        .result
        .as_ref()
        .err()
        .is_some_and(|error| error.len() > 500)
    {
        return error_response(StatusCode::FORBIDDEN, "error result too long");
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
        info!(node = %payload.node, command_id = %payload.command_id, term = payload.term, success, "speedtest result accepted");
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
                leader: None,
                leader_term: None,
                telegram_offset: 0,
                speedtest_day: current_msk_day(),
                speedtest_daily_count: 0,
            },
        );
    }
}

fn peer_request_allowed(requests: &mut VecDeque<Instant>, now: Instant) -> bool {
    while requests
        .front()
        .map(|request| now.duration_since(*request) >= Duration::from_secs(1))
        .unwrap_or(false)
    {
        requests.pop_front();
    }
    if requests.len() >= 8 {
        return false;
    }
    requests.push_back(now);
    true
}

fn authorized_command(config: &Config, user_id: Option<i64>, chat_id: i64) -> bool {
    config.authorized_chat_ids.contains(&chat_id)
        && user_id.is_some_and(|id| config.authorized_user_ids.contains(&id))
}

fn command_admission_allowed(inner: &Inner, chat_id: i64, now: Instant) -> bool {
    if inner
        .last_command_global
        .is_some_and(|last| now.duration_since(last) < COMMAND_GLOBAL_INTERVAL)
    {
        return false;
    }
    if inner
        .chat_last_command
        .get(&chat_id)
        .is_some_and(|last| now.duration_since(*last) < Duration::from_secs(1))
    {
        return false;
    }
    inner.chat_last_command.contains_key(&chat_id)
        || inner.chat_last_command.len() < MAX_COMMAND_CHATS
}

fn node_identity_matches(
    definition: &NodeDefinition,
    addr: &SocketAddr,
    peer: &PeerIdentity,
) -> bool {
    let source_matches = definition
        .wg_ip
        .parse::<std::net::IpAddr>()
        .map(|expected| normalize_ip(expected) == normalize_ip(addr.ip()))
        .unwrap_or(false);
    source_matches
        && definition
            .client_cert_sha256
            .eq_ignore_ascii_case(&peer.cert_sha256)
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

fn should_preempt(local_priority: u8, leader_priority: u8) -> bool {
    local_priority < leader_priority
}

fn campaign_delay(local_priority: u8, preferred_priority: Option<u8>) -> Duration {
    let local = Duration::from_secs(u64::from((local_priority / 10).max(1)));
    let fallback = preferred_priority
        .map(|preferred| preferred.saturating_sub(local_priority) / 10)
        .unwrap_or(0);
    local + Duration::from_secs(u64::from(fallback) * 2)
}

fn leader_lease_valid(seen_at: Option<i64>, now: i64) -> bool {
    seen_at
        .map(|seen| seen <= now + 300 && now.saturating_sub(seen) < LEADER_LEASE.as_secs() as i64)
        .unwrap_or(false)
}

fn plausible_term(term: u64) -> bool {
    let now = now_timestamp().max(0) as u64;
    term <= now.saturating_add(300)
}

fn current_msk_day() -> i64 {
    i64::from(msk_time(now_timestamp()).date().to_julian_day())
}

fn seconds_to_next_midnight_msk() -> i64 {
    let msk = UtcOffset::from_hms(3, 0, 0).expect("fixed offset");
    let now = OffsetDateTime::now_utc().to_offset(msk);
    let next_date = now.date().next_day().expect("next date");
    let next = next_date.midnight().assume_offset(msk);
    (next - now).whole_seconds()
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
    fn higher_priority_node_can_preempt() {
        assert!(should_preempt(20, 30));
        assert!(!should_preempt(30, 20));
        assert!(!should_preempt(20, 20));
    }

    #[test]
    fn preferred_candidate_gets_an_election_head_start() {
        let preferred = campaign_delay(20, Some(20));
        let next = campaign_delay(30, Some(20));
        let last = campaign_delay(40, Some(20));
        assert!(next > preferred);
        assert!(last > next);
    }

    #[test]
    fn election_requires_majority() {
        assert!(!has_quorum(2, 5));
        assert!(has_quorum(3, 5));
    }

    #[test]
    fn peer_rate_limit_allows_bursts_and_rejects_floods() {
        let now = Instant::now();
        let mut requests = VecDeque::new();
        for _ in 0..8 {
            assert!(peer_request_allowed(&mut requests, now));
        }
        assert!(!peer_request_allowed(&mut requests, now));
        assert!(peer_request_allowed(
            &mut requests,
            now + Duration::from_secs(1)
        ));
    }

    #[test]
    fn node_identity_requires_both_certificate_and_source_ip() {
        let config: Config =
            toml::from_str(include_str!("../deploy/config.example.toml")).expect("parse config");
        let definition = config.local_node();
        let peer = PeerIdentity {
            cert_sha256: definition.client_cert_sha256.clone(),
        };
        let right_addr = format!("{}:8787", definition.wg_ip)
            .parse()
            .expect("socket");
        assert!(node_identity_matches(definition, &right_addr, &peer));

        let wrong_cert = PeerIdentity {
            cert_sha256: "ff".repeat(32),
        };
        assert!(!node_identity_matches(definition, &right_addr, &wrong_cert));

        let wrong_addr = "10.8.0.99:8787".parse().expect("socket");
        assert!(!node_identity_matches(definition, &wrong_addr, &peer));
    }

    #[test]
    fn leader_lease_uses_last_leader_heartbeat_timestamp() {
        let now = now_timestamp();
        assert!(leader_lease_valid(Some(now - 2), now));
        assert!(!leader_lease_valid(Some(now - 11), now));
        assert!(!leader_lease_valid(Some(now + 301), now));
        assert!(!leader_lease_valid(None, now));
    }

    #[test]
    fn quota_reports_preserve_highest_count_for_today() {
        let today = current_msk_day();
        let mut inner = Inner {
            speedtest_day: today,
            speedtest_daily_count: 3,
            ..Inner::default()
        };
        apply_quota_report(&mut inner, today, 7, 20);
        apply_quota_report(&mut inner, today, 2, 20);
        apply_quota_report(&mut inner, today + 1, 20, 20);
        assert_eq!(inner.speedtest_daily_count, 7);
    }

    #[test]
    fn election_record_roundtrip_preserves_term_vote_and_quota() {
        let path = std::env::temp_dir().join(format!(
            "stopco-election-test-{}-{}.json",
            std::process::id(),
            now_timestamp()
        ));
        let record = ElectionRecord {
            term: 42,
            voted_for: Some("DE-1".to_string()),
            speedtest_day: current_msk_day(),
            speedtest_daily_count: 9,
        };
        save_election_record(&path, &record).expect("save election record");
        let loaded = load_election_record(&path).expect("load election record");
        assert_eq!(loaded.term, 42);
        assert_eq!(loaded.voted_for.as_deref(), Some("DE-1"));
        assert_eq!(loaded.speedtest_day, record.speedtest_day);
        assert_eq!(loaded.speedtest_daily_count, 9);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn ipv4_mapped_ipv6_is_normalized() {
        let mapped = std::net::IpAddr::V6("::ffff:10.8.0.6".parse().expect("ipv6"));
        assert_eq!(normalize_ip(mapped).to_string(), "10.8.0.6");
    }

    #[test]
    fn privileged_commands_require_both_chat_and_user() {
        let mut config: Config =
            toml::from_str(include_str!("../deploy/config.example.toml")).expect("parse config");
        config.authorized_chat_ids = vec![-100123];
        config.authorized_user_ids = vec![42];
        assert!(authorized_command(&config, Some(42), -100123));
        assert!(!authorized_command(&config, Some(43), -100123));
        assert!(!authorized_command(&config, None, -100123));
        assert!(!authorized_command(&config, Some(42), -100124));
    }

    #[test]
    fn telegram_offset_advances_past_stale_updates() {
        assert_eq!(telegram_next_offset(0, 30978001), 30978002);
        assert_eq!(telegram_next_offset(30978002, 30978001), 30978002);
        assert_eq!(telegram_next_offset(0, i64::MAX), i64::MAX);
    }

    #[test]
    fn gossip_about_local_leader_restores_telegram_polling() {
        let config = test_config();
        let mut gossip = Gossip {
            node: "PL-1".to_string(),
            priority: 10,
            term: 7,
            leader: Some(config.local_node().key.clone()),
            leader_term: Some(7),
            leader_seen_at: Some(now_timestamp()),
            telegram_offset: 0,
            speedtest_day: current_msk_day(),
            speedtest_daily_count: 0,
            timestamp: now_timestamp(),
        };
        assert!(gossip_claims_local_leadership(&config, &gossip));
        gossip.leader = Some("PL-1".to_string());
        assert!(!gossip_claims_local_leadership(&config, &gossip));

        let mut inner = Inner::default();
        for node in ["RU-1", "RU-2", "PL-1"] {
            inner.peers.insert(
                node.to_string(),
                PeerRuntime {
                    last_seen: Instant::now(),
                    leader: Some(config.local_node().key.clone()),
                    leader_term: Some(7),
                    telegram_offset: 0,
                    speedtest_day: current_msk_day(),
                    speedtest_daily_count: 0,
                },
            );
        }
        assert_eq!(peers_claiming_local_leadership(&inner, &config), 3);
        assert!(has_quorum(3, config.nodes.len()));
    }

    #[test]
    fn command_admission_is_globally_and_per_chat_bounded() {
        let now = Instant::now();
        let mut inner = Inner::default();
        assert!(command_admission_allowed(&inner, 1, now));
        inner.chat_last_command.insert(1, now);
        inner.last_command_global = Some(now);
        assert!(!command_admission_allowed(&inner, 2, now));
        assert!(command_admission_allowed(
            &inner,
            2,
            now + Duration::from_millis(251)
        ));
        inner.last_command_global = None;
        assert!(!command_admission_allowed(
            &inner,
            1,
            now + Duration::from_millis(251)
        ));
        assert!(command_admission_allowed(
            &inner,
            1,
            now + Duration::from_secs(1)
        ));
    }

    #[test]
    fn flapping_incident_is_throttled_but_never_lost() {
        let config: Config =
            toml::from_str(include_str!("../deploy/config.example.toml")).expect("parse config");
        let definition = config.local_node();
        let now = Instant::now();
        let mut record = IncidentRecord::default();
        let down = AlertState {
            worker_down: true,
            ..AlertState::default()
        };
        assert!(update_incident(definition, &mut record, down.clone(), now).is_some());
        assert!(update_incident(
            definition,
            &mut record,
            AlertState::default(),
            now + Duration::from_secs(1)
        )
        .is_some());
        assert!(update_incident(
            definition,
            &mut record,
            down.clone(),
            now + Duration::from_secs(2)
        )
        .expect("new incident")
        .contains("down — worker"));
        assert!(update_incident(
            definition,
            &mut record,
            down.clone(),
            now + Duration::from_secs(1800)
        )
        .is_none());
        let reminder = update_incident(
            definition,
            &mut record,
            down,
            now + Duration::from_secs(1802),
        )
        .expect("persistent incident reminder");
        assert!(reminder.contains("still down"));
    }

    #[test]
    fn disk_pressure_alerts_once_with_hysteresis() {
        let config: Config =
            toml::from_str(include_str!("../deploy/config.example.toml")).expect("parse config");
        let definition = config.local_node();
        let now = Instant::now();
        let mut state = ResourceState::default();

        let healthy = sample(850, 1000, 100, 1000);
        assert!(resource_events(definition, &healthy, &mut state, now).is_empty());

        let high = sample(930, 1000, 100, 1000);
        let first = resource_events(definition, &high, &mut state, now);
        assert_eq!(first.len(), 1);
        assert!(first[0].contains("disk 93%"));

        assert!(
            resource_events(definition, &high, &mut state, now + Duration::from_secs(60))
                .is_empty()
        );

        let reminder = resource_events(
            definition,
            &high,
            &mut state,
            now + RESOURCE_REMINDER + Duration::from_secs(1),
        );
        assert_eq!(reminder.len(), 1);

        let settling = sample(880, 1000, 100, 1000);
        assert!(
            resource_events(definition, &settling, &mut state, now + RESOURCE_REMINDER).is_empty()
        );

        let normal = sample(800, 1000, 100, 1000);
        let recovered =
            resource_events(definition, &normal, &mut state, now + RESOURCE_REMINDER * 2);
        assert_eq!(recovered.len(), 1);
        assert!(recovered[0].contains("back to normal"));
    }

    #[test]
    fn memory_pressure_is_reported_separately_from_disk() {
        let config: Config =
            toml::from_str(include_str!("../deploy/config.example.toml")).expect("parse config");
        let definition = config.local_node();
        let now = Instant::now();
        let mut state = ResourceState::default();

        let events = resource_events(definition, &sample(100, 1000, 980, 1000), &mut state, now);
        assert_eq!(events.len(), 1);
        assert!(events[0].contains("memory 98%"));

        let events = resource_events(
            definition,
            &sample(100, 1000, 900, 1000),
            &mut state,
            now + Duration::from_secs(30),
        );
        assert_eq!(events.len(), 1);
        assert!(events[0].contains("memory back to normal"));
    }

    #[test]
    fn missing_metrics_do_not_alert() {
        let config: Config =
            toml::from_str(include_str!("../deploy/config.example.toml")).expect("parse config");
        let definition = config.local_node();
        let mut state = ResourceState::default();
        let mut heartbeat = sample(0, 0, 0, 0);
        heartbeat.metrics_available = false;
        assert!(resource_events(definition, &heartbeat, &mut state, Instant::now()).is_empty());
    }

    fn sample(disk_used: u64, disk_total: u64, ram_used: u64, ram_total: u64) -> Heartbeat {
        Heartbeat {
            node: "DE-1".to_string(),
            ip: "177.1.187.72".to_string(),
            timestamp: now_timestamp(),
            cpu_percent: 10.0,
            ram_used_bytes: ram_used,
            ram_total_bytes: ram_total,
            disk_used_bytes: disk_used,
            disk_total_bytes: disk_total,
            metrics_available: true,
            remnanode: true,
            front_proxy: true,
            speedtest: None,
        }
    }

    #[test]
    fn far_future_terms_are_rejected() {
        let now = now_timestamp().max(0) as u64;
        assert!(plausible_term(now));
        assert!(plausible_term(now + 300));
        assert!(!plausible_term(now + 301));
        assert!(!plausible_term(u64::MAX));
    }

    #[test]
    fn handshake_limit_is_per_source_and_released() {
        let counts = Arc::new(StdMutex::new(HashMap::new()));
        let ip = "10.8.0.1".parse().expect("ip");
        let permits = (0..MAX_HANDSHAKES_PER_IP)
            .map(|_| Coordinator::try_acquire_handshake(&counts, ip).expect("handshake slot"))
            .collect::<Vec<_>>();
        assert!(Coordinator::try_acquire_handshake(&counts, ip).is_none());
        assert!(
            Coordinator::try_acquire_handshake(&counts, "10.8.0.2".parse().expect("ip")).is_some()
        );
        drop(permits);
        assert!(Coordinator::try_acquire_handshake(&counts, ip).is_some());
    }

    fn tunnel_alert(label: &str, state: HealthState) -> AlertState {
        AlertState {
            tunnels: HashMap::from([(label.to_string(), state)]),
            ..AlertState::default()
        }
    }

    fn test_config() -> Config {
        toml::from_str(include_str!("../deploy/config.example.toml")).expect("parse config")
    }

    #[test]
    fn recovered_check_can_announce_a_new_down() {
        let config = test_config();
        let definition = config.local_node();
        let now = Instant::now();
        let mut record = IncidentRecord::default();
        let down = tunnel_alert("XHTTP", HealthState::Down);
        let up = tunnel_alert("XHTTP", HealthState::Up);

        let first =
            update_incident(definition, &mut record, down.clone(), now).expect("down alert");
        assert!(first.contains("down — XHTTP tunnel"));
        let recovery = update_incident(
            definition,
            &mut record,
            up.clone(),
            now + Duration::from_secs(5),
        )
        .expect("recovery alert");
        assert!(recovery.contains("recovered: XHTTP tunnel"));
        assert!(
            update_incident(definition, &mut record, up, now + Duration::from_secs(10)).is_none()
        );
        let second = update_incident(definition, &mut record, down, now + Duration::from_secs(15))
            .expect("second down alert");
        assert!(second.contains("down — XHTTP tunnel"));
    }

    #[test]
    fn flapping_checks_do_not_repeat_incident_updates() {
        let config = test_config();
        let definition = config.local_node();
        let now = Instant::now();
        let mut record = IncidentRecord::default();
        let both_down = AlertState {
            tunnels: HashMap::from([
                ("XHTTP".to_string(), HealthState::Down),
                ("HY2".to_string(), HealthState::Down),
            ]),
            ..AlertState::default()
        };

        let first =
            update_incident(definition, &mut record, both_down.clone(), now).expect("down alert");
        assert!(first.contains("XHTTP tunnel") && first.contains("HY2 tunnel"));

        let one_down = tunnel_alert("HY2", HealthState::Down);
        assert!(update_incident(
            definition,
            &mut record,
            one_down,
            now + Duration::from_secs(60)
        )
        .is_none());
        assert_eq!(record.announced.len(), 1);
        assert!(update_incident(
            definition,
            &mut record,
            both_down,
            now + Duration::from_secs(120)
        )
        .is_none());

        let recovery = update_incident(
            definition,
            &mut record,
            AlertState::default(),
            now + Duration::from_secs(180),
        )
        .expect("recovery alert");
        assert!(recovery.contains("recovered: HY2 tunnel, XHTTP tunnel"));
        assert!(record.announced.is_empty());
    }

    #[test]
    fn unknown_does_not_recover_and_recovery_is_sent_once() {
        let config = test_config();
        let definition = config.local_node();
        let now = Instant::now();
        let mut record = IncidentRecord::default();
        let down = tunnel_alert("XHTTP", HealthState::Down);
        let unknown = tunnel_alert("XHTTP", HealthState::Unknown);
        let up = tunnel_alert("XHTTP", HealthState::Up);

        let first = update_incident(definition, &mut record, down, now).expect("down alert");
        assert!(first.contains("down — XHTTP tunnel"));
        assert!(update_incident(
            definition,
            &mut record,
            unknown.clone(),
            now + Duration::from_secs(5)
        )
        .is_none());
        assert_eq!(record.announced.len(), 1);
        assert!(update_incident(
            definition,
            &mut record,
            unknown,
            now + Duration::from_secs(10)
        )
        .is_none());
        assert_eq!(record.announced.len(), 1);

        let recovery = update_incident(
            definition,
            &mut record,
            up.clone(),
            now + Duration::from_secs(15),
        )
        .expect("recovery alert");
        assert!(recovery.contains("recovered: XHTTP tunnel"));
        assert!(record.announced.is_empty());
        assert!(
            update_incident(definition, &mut record, up, now + Duration::from_secs(20)).is_none()
        );
    }

    #[test]
    fn identical_state_does_not_repeat_alerts() {
        let config = test_config();
        let definition = config.local_node();
        let now = Instant::now();
        let mut record = IncidentRecord::default();
        let down = AlertState {
            worker_down: true,
            tunnels: HashMap::from([("XHTTP".to_string(), HealthState::Down)]),
            ..AlertState::default()
        };

        assert!(update_incident(definition, &mut record, down.clone(), now).is_some());
        for step in 1..6 {
            assert!(update_incident(
                definition,
                &mut record,
                down.clone(),
                now + Duration::from_secs(step * 60)
            )
            .is_none());
        }

        let second = AlertState {
            remnanode_down: true,
            ..down
        };
        assert!(update_incident(
            definition,
            &mut record,
            second.clone(),
            now + Duration::from_secs(360),
        )
        .is_none());

        let reminder = update_incident(
            definition,
            &mut record,
            second,
            now + Duration::from_secs(1801),
        )
        .expect("reminder");
        assert!(reminder.contains("still down for 30m"));
        assert!(reminder.contains("XHTTP tunnel") && reminder.contains("remnanode"));
    }

    #[test]
    fn recovery_requires_two_consecutive_up_samples() {
        let mut down_counts = HashMap::new();
        let mut up_counts = HashMap::new();
        let key = "DE-1:XHTTP";

        track_tunnel_sample(&mut down_counts, &mut up_counts, key, HealthState::Up);
        assert_eq!(
            confirmed_tunnel_state(HealthState::Up, up_counts[key], 0),
            HealthState::Unknown
        );
        track_tunnel_sample(&mut down_counts, &mut up_counts, key, HealthState::Up);
        assert_eq!(
            confirmed_tunnel_state(HealthState::Up, up_counts[key], 0),
            HealthState::Up
        );

        track_tunnel_sample(&mut down_counts, &mut up_counts, key, HealthState::Down);
        assert_eq!(up_counts.get(key).copied().unwrap_or(0), 0);
        assert_eq!(
            confirmed_tunnel_state(HealthState::Down, 0, down_counts[key]),
            HealthState::Unknown
        );
        track_tunnel_sample(&mut down_counts, &mut up_counts, key, HealthState::Down);
        assert_eq!(
            confirmed_tunnel_state(HealthState::Down, 0, down_counts[key]),
            HealthState::Down
        );

        track_tunnel_sample(&mut down_counts, &mut up_counts, key, HealthState::Unknown);
        assert!(down_counts.is_empty() && up_counts.is_empty());
    }

    #[test]
    fn reminder_repeats_every_thirty_minutes() {
        let config = test_config();
        let definition = config.local_node();
        let now = Instant::now();
        let mut record = IncidentRecord::default();
        let down = tunnel_alert("HY2", HealthState::Down);

        assert!(update_incident(definition, &mut record, down.clone(), now).is_some());
        assert!(update_incident(
            definition,
            &mut record,
            down.clone(),
            now + Duration::from_secs(600)
        )
        .is_none());
        let reminder = update_incident(
            definition,
            &mut record,
            down.clone(),
            now + Duration::from_secs(1801),
        )
        .expect("first reminder");
        assert!(reminder.contains("still down for 30m — HY2 tunnel"));
        assert!(update_incident(
            definition,
            &mut record,
            down.clone(),
            now + Duration::from_secs(1802)
        )
        .is_none());
        let second = update_incident(
            definition,
            &mut record,
            down,
            now + Duration::from_secs(3602),
        )
        .expect("second reminder");
        assert!(second.contains("still down for 60m — HY2 tunnel"));
    }

    #[test]
    fn nightly_summary_is_one_bounded_message() {
        let failure = format!(
            "DE-1: speedtest failed: [error] {}\nsecond line",
            "x".repeat(500)
        );
        let failures = (0..40).map(|_| failure.clone()).collect::<Vec<_>>();
        let message = nightly_summary(0, 40, &failures);
        assert!(message.chars().count() <= TELEGRAM_MESSAGE_LIMIT);
        assert!(message.contains("… +"));
        assert!(!message.contains('\n'));

        let single = nightly_summary(4, 5, &["DE-1: timed out".to_string()]);
        assert_eq!(
            single,
            "⚠️ Nightly Speedtest: 4/5 completed; failures — DE-1: timed out."
        );
    }
}
