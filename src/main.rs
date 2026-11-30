mod agent;
mod config;
mod coordinator;
mod enroll;
mod format;
mod metrics;
mod models;
mod prometheus;
mod services;
mod speedtest;
mod telegram;
mod telemetry;
mod tls;
mod update;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use config::{read_secret, Config, Mode};
use coordinator::Coordinator;
use reqwest::Client;
use std::{path::PathBuf, process::ExitCode, time::Duration};
use telegram::TelegramClient;
use tracing::info;

#[derive(Parser)]
#[command(
    name = "stopco-worker",
    version,
    about = "Distributed node, tunnel and proxy health worker"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the worker with a TOML config (the default command)
    Run {
        /// Path to the TOML config
        #[arg(value_name = "CONFIG")]
        config: Option<PathBuf>,
    },
    /// Manage mesh node enrollment
    Node {
        #[command(subcommand)]
        command: NodeCommand,
    },
    /// Install the latest signed GitHub release
    Update {
        /// Path to the TOML config
        #[arg(long, value_name = "CONFIG")]
        config: PathBuf,
    },
    /// Validate a config without starting the worker
    Check {
        /// Path to the TOML config
        #[arg(long, value_name = "CONFIG")]
        config: PathBuf,
        /// Print only the effective listen address for installers
        #[arg(long)]
        print_listen_addr: bool,
    },
}

#[derive(Subcommand)]
enum NodeCommand {
    /// Issue node certificates and add the node to every local mesh config
    Add(Box<AddNodeArgs>),
    /// Copy node definitions from one config to every local mesh config
    Sync(SyncNodeArgs),
}

#[derive(Args)]
struct AddNodeArgs {
    /// Existing offline PKI directory containing ca.pem and ca.key
    #[arg(long, value_name = "DIR")]
    pki_dir: PathBuf,
    /// Directory containing one TOML config per existing node
    #[arg(long, value_name = "DIR")]
    configs_dir: PathBuf,
    /// Unique node key, for example RU-3
    #[arg(long)]
    key: String,
    /// Display name, for example SPB-3
    #[arg(long)]
    name: String,
    /// Public address shown in status
    #[arg(long)]
    public_ip: String,
    /// WireGuard address and mTLS listener IP
    #[arg(long)]
    wg_ip: String,
    /// Election priority; lower values are preferred
    #[arg(long)]
    priority: u8,
    /// Flag shown in Telegram status
    #[arg(long, default_value = "🛰️")]
    flag: String,
    /// Front proxy label shown in Telegram status
    #[arg(long, default_value = "NGINX")]
    front_proxy_label: String,
    /// Tunnel mapping in LABEL=PROXY_SUBSTRING form; repeatable
    #[arg(long = "tunnel", value_name = "LABEL=SUBSTRING", action = clap::ArgAction::Append)]
    tunnels: Vec<String>,
    /// Optional Telegram token file to copy into the join bundle
    #[arg(long, value_name = "FILE")]
    telegram_token_file: Option<PathBuf>,
    /// New join bundle directory; must not exist
    #[arg(long, value_name = "DIR")]
    output_dir: PathBuf,
}

#[derive(Args)]
struct SyncNodeArgs {
    /// Edited config whose node definitions should be propagated
    #[arg(long, value_name = "FILE")]
    source: PathBuf,
    /// Directory containing one TOML config per node
    #[arg(long, value_name = "DIR")]
    configs_dir: PathBuf,
}

fn main() -> ExitCode {
    let args = std::env::args_os().collect::<Vec<_>>();
    let first = args.get(1);
    let cli_mode = first.is_some_and(|value| {
        matches!(
            value.to_str(),
            Some("run" | "node" | "update" | "check" | "--help" | "-h" | "--version" | "-V")
        ) || value.to_string_lossy().starts_with('-')
    });

    let result = if cli_mode {
        match Cli::parse().command {
            Some(Command::Run { config }) => run_worker(config.unwrap_or_else(default_config_path)),
            Some(Command::Node { command }) => match command {
                NodeCommand::Add(args) => add_node(*args),
                NodeCommand::Sync(args) => sync_nodes(args),
            },
            Some(Command::Update { config }) => run_update(config),
            Some(Command::Check {
                config,
                print_listen_addr,
            }) => run_check(config, print_listen_addr),
            None => run_worker(default_config_path()),
        }
    } else {
        let config = first.map(PathBuf::from).unwrap_or_else(default_config_path);
        run_worker(config)
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn default_config_path() -> PathBuf {
    PathBuf::from("/etc/stopco-worker/config.toml")
}

fn run_update(config: PathBuf) -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("build updater runtime")?;
    runtime.block_on(update::run(&config))
}

fn run_check(config_path: PathBuf, print_listen_addr: bool) -> Result<()> {
    let config = Config::load(&config_path)?;
    if print_listen_addr {
        println!("{}", config.listen_addr);
        return Ok(());
    }
    println!("Configuration OK");
    println!("Node: {} ({})", config.node_name, config.node_ip);
    println!("Listen address: {}", config.listen_addr);
    if config.metrics.enabled {
        println!("Metrics address: {}", config.metrics.listen_addr);
    }
    println!(
        "Log format: {}",
        match config.observability.log_format {
            config::LogFormat::Text => "text",
            config::LogFormat::Json => "json",
        }
    );
    if !config.observability.otlp_endpoint.is_empty() {
        println!("OTLP endpoint: {}", config.observability.otlp_endpoint);
    }
    println!("Mesh nodes: {}", config.nodes.len());
    println!(
        "Automatic updates: {}",
        if config.updates.enabled {
            "enabled"
        } else {
            "disabled"
        }
    );
    println!(
        "Telegram access: {} chat(s), {} user(s)",
        config.authorized_chat_ids.len(),
        config.authorized_user_ids.len()
    );
    Ok(())
}

fn add_node(args: AddNodeArgs) -> Result<()> {
    let tunnels = args
        .tunnels
        .iter()
        .map(|value| {
            let (label, substring) = value
                .split_once('=')
                .with_context(|| format!("invalid tunnel '{value}'; expected LABEL=SUBSTRING"))?;
            Ok(crate::config::TunnelDefinition {
                label: label.trim().to_string(),
                proxy_contains: substring.trim().to_string(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let result = enroll::add_node(&enroll::AddNodeRequest {
        pki_dir: args.pki_dir,
        configs_dir: args.configs_dir,
        key: args.key,
        name: args.name,
        public_ip: args.public_ip,
        wg_ip: args.wg_ip,
        priority: args.priority,
        flag: args.flag,
        front_proxy_label: args.front_proxy_label,
        tunnels,
        telegram_token_file: args.telegram_token_file,
        output_dir: args.output_dir,
    })?;
    println!("config: {}", result.config_path.display());
    println!("bundle: {}", result.bundle_dir.display());
    println!("fingerprint: {}", result.fingerprint);
    Ok(())
}

fn sync_nodes(args: SyncNodeArgs) -> Result<()> {
    let paths = enroll::sync_nodes(&args.source, &args.configs_dir)?;
    println!("updated {} configs", paths.len());
    for path in paths {
        println!("{}", path.display());
    }
    Ok(())
}

fn http_builder() -> reqwest::ClientBuilder {
    Client::builder()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(20))
        .http1_only()
        .redirect(reqwest::redirect::Policy::none())
}

#[tokio::main]
async fn run_worker(config_path: PathBuf) -> Result<()> {
    let config = Config::load(&config_path)?;
    let _telemetry = telemetry::init(&config)?;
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
            )?)
            .run()
            .await
        }
    }
}
