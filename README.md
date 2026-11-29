# Stopco Worker

Low-resource Rust worker for Stopco node, tunnel and proxy health. One binary runs in two modes:

- `agent` on RU-1, RU-2, PL-1 and SE-1;
- `coordinator` on DE-1, which also collects local DE metrics.

The coordinator exposes a private mTLS API over WireGuard, polls the public Xray Checker API, sends Telegram alerts and runs the public status bot.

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
- coordinator server certificate pinned through the private CA and SAN `10.8.0.1`;
- coordinator additionally binds each request to the node's WireGuard source IP;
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

- coordinator: `ca.pem`, `server-cert.pem`, `server-key.pem`, DE-1 client certificate/key, Telegram token;
- each agent: `ca.pem` and that node's client certificate/key.

Certificates last 825 days; the CA lasts 3650 days.

## Install

Prerequisites: Linux x86_64, systemd, Docker, `/usr/local/bin/speedtest` (official Ookla CLI).

Agent:

```bash
sudo ./deploy/install.sh agent ./stopco-worker ./config.toml ./credentials
```

Coordinator:

```bash
sudo ./deploy/install.sh coordinator ./stopco-worker ./config.toml ./credentials
```

The credentials directory must contain the files listed above. The installer sets `0600` permissions, validates the unit and starts `stopco-worker.service`.

## Configuration

See `deploy/config.example.toml`. Important fields:

- `mode`: `agent` or `coordinator`;
- `node_name`: local node key, for example `DE-1`;
- `coordinator_url`: `https://10.8.0.1:8787`;
- `listen_addr`: coordinator WireGuard bind address;
- `nodes[].wg_ip`: expected source IP for mTLS authorization;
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
