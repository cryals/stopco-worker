# Stopco Worker

Low-resource Rust worker for Stopco node, tunnel and proxy health. One binary runs the unified `worker` mode on all five nodes:

- RU-1, RU-2, PL-1, DE-1 and SE-1 collect metrics, proxy health and replicate state over a private mTLS full mesh;
- a majority-vote leader election uses monotonic terms and command fencing;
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
- each worker binds requests to both the node's WireGuard source IP and the SHA-256 fingerprint of its client certificate;
- WireGuard remains the outer network boundary;
- Telegram token and private keys are injected through systemd credentials, never stored in Git.

The bot is public by design for `/start`, `/ping` and `/status`. Forced Speedtests require an authorized chat, have per-chat/global quotas that persist across restart and failover, and are serialized. Telegram work uses a bounded queue, and outbound response bodies are capped.

## Build

```bash
cargo fmt --all -- --check
cargo check --all-targets
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
cargo audit --deny warnings
cargo deny check advisories sources bans licenses
cargo build --release --locked --target x86_64-unknown-linux-gnu
```

GitHub Actions builds and signs release artifacts for tags `v*`. CI pins actions by commit SHA, limits token permissions and runs dependency audits.

## PKI

Generate a new PKI offline:

```bash
./deploy/generate-pki.sh /secure/path/stopco-pki
```

Keep `ca.key` offline. Deploy:

- every worker: `ca.pem`, its own `server-cert.pem`/`server-key.pem`, its own `client-cert.pem`/`client-key.pem`, and `telegram-token` for leader failover.

Certificates last 825 days; the CA lasts 3650 days.

## Install

Prerequisites: Linux x86_64, systemd, OpenSSL 3, `/usr/local/bin/speedtest` (official Ookla CLI). Docker access is not required.

Unified worker (recommended):

```bash
sudo ./deploy/install.sh worker ./stopco-worker ./config.toml ./credentials ./stopco-worker.sig
```

Legacy modes remain available with `agent` or `coordinator` as the first argument.

The credentials directory must contain the files listed above. The installer verifies the binary signature, creates an unprivileged `stopco-worker` user, sets `0600` permissions, validates the unit and starts `stopco-worker.service` without Docker socket access.

## Configuration

See `deploy/config.example.toml`. Important fields:

- `mode`: `worker` (recommended), `agent` or `coordinator`;
- `node_name`: local node key, for example `DE-1`;
- `coordinator_url`: retained for legacy mode compatibility;
- `listen_addr`: local WireGuard bind address, for example `10.8.0.1:8787`;
- `nodes[].wg_ip`: expected source IP for mTLS authorization and peer endpoint;
- `nodes[].client_cert_sha256`: SHA-256 fingerprint of that node's DER client certificate (`openssl x509 -in client-cert.pem -outform DER | sha256sum`);
- `nodes[].priority`: lower value means preferred leader;
- `nodes[].tunnels[].proxy_contains`: substring used to map Xray Checker proxy names;
- `services`: process name, systemd unit or TCP target checks;
- `authorized_chat_ids`: chats allowed to force Speedtests;
- `speedtest_daily_limit`: global forced-Speedtest quota per Moscow day;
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
