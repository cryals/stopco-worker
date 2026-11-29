# Stopco Worker

Low-resource Rust worker for Stopco node, tunnel and proxy health. One binary runs the unified `worker` mode on all five nodes:

- RU-1, RU-2, PL-1, DE-1 and SE-1 collect metrics, proxy health and replicate state over a private mTLS full mesh;
- a majority-based leader election selects the highest-priority alive worker;
- WireGuard has redundant paths: RU-1/RU-2 connect to PL, SE and each other; PL and SE are directly connected; DE connects to PL and SE; listen ports are fixed (PL/DE 1984, RU-1 52918, RU-2 2860, SE 44906);
- only the leader runs Telegram alerts, the public bot and nightly Speedtests;
- if the leader disappears, another worker takes over automatically within about 15 seconds.

Legacy `agent` and `coordinator` modes remain available for compatibility.

## Commands

- `/start` — welcome and command list
- `/ping` — `🏓 Pong!`
- `/status` — CPU/RAM/disk, tunnels, Remnanode, front proxy and last Speedtest for every node
- `/speedtest` — list nodes
- `/speedtest SPB-1` or `/speedtest 139.100.232.95` — forced Ookla Speedtest

Nightly Speedtests run at 00:00 Europe/Moscow, sequentially.

## Security model

Internal traffic uses mutual TLS:

- private offline CA;
- unique client certificate/private key per node;
- each worker has its own server certificate pinned through the private CA and SAN equal to its WireGuard IP;
- each worker binds requests to the node's WireGuard source IP;
- WireGuard remains the outer network boundary;
- Telegram token and private keys are injected through systemd credentials, never stored in Git.

The bot is public by design, but returns status only. Commands are rate-limited and Speedtests are serialized.

## Build

```bash
cargo fmt --all -- --check
cargo check --all-targets
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
cargo build --release --target x86_64-unknown-linux-gnu
```

GitHub Actions builds a release tarball for tags `v*`.

## PKI

Generate a new PKI offline:

```bash
./deploy/generate-pki.sh /secure/path/stopco-pki
```

Keep `ca.key` offline. Deploy:

- every worker: `ca.pem`, its own `server-cert.pem`/`server-key.pem`, its own `client-cert.pem`/`client-key.pem`, and `telegram-token` for leader failover.

Certificates last 825 days; the CA lasts 3650 days.

## Install

Prerequisites: Linux x86_64, systemd, Docker, `/usr/local/bin/speedtest` (official Ookla CLI).

Unified worker (recommended):

```bash
sudo ./deploy/install.sh worker ./stopco-worker ./config.toml ./credentials
```

Legacy modes remain available with `agent` or `coordinator` as the first argument.

The credentials directory must contain the files listed above. The installer sets `0600` permissions, validates the unit and starts `stopco-worker.service`.

## Configuration

See `deploy/config.example.toml`. Important fields:

- `mode`: `worker` (recommended), `agent` or `coordinator`;
- `node_name`: local node key, for example `DE-1`;
- `coordinator_url`: retained for legacy mode compatibility;
- `listen_addr`: local WireGuard bind address, for example `10.8.0.1:8787`;
- `nodes[].wg_ip`: expected source IP for mTLS authorization and peer endpoint;
- `nodes[].priority`: lower value means preferred leader;
- `nodes[].tunnels[].proxy_contains`: substring used to map Xray Checker proxy names;
- `services`: Docker container, systemd unit or TCP target checks;
- `alert_chat_id`: Telegram chat for transition alerts.

## Operations

```bash
systemctl status stopco-worker
journalctl -u stopco-worker -f
curl --cacert ca.pem --cert client-cert.pem --key client-key.pem \
  https://10.8.0.1:8787/health
```

The `/health` endpoint also requires mTLS. Requests without a trusted client certificate are rejected during the TLS handshake.

## Design and plan

- `docs/superpowers/specs/2026-11-29-stopco-worker-design.md`
- `docs/implementation-plan.md`
