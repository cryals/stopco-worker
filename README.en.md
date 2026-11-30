# Stopco Worker

**Distributed node, tunnel and proxy health monitoring in Rust.**

Five independent workers, an mTLS full mesh, majority-vote leader election and automatic failover. One binary runs on every node without Docker socket access.

[![CI](https://img.shields.io/github/actions/workflow/status/cryals/stopco-worker/build.yml?branch=main&style=flat-square)](https://github.com/cryals/stopco-worker/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/cryals/stopco-worker?style=flat-square)](https://github.com/cryals/stopco-worker/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/cryals/stopco-worker/total?style=flat-square)](https://github.com/cryals/stopco-worker/releases)
[![License](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](LICENSE)
[![MSRV](https://img.shields.io/badge/MSRV-1.88-orange?style=flat-square)](https://www.rust-lang.org/)
[![Docs](https://img.shields.io/badge/docs-MkDocs-blue?style=flat-square)](https://cryals.github.io/stopco-worker/en/)

[Русский](README.md) · **English** · [Documentation](https://cryals.github.io/stopco-worker/en/) · [Releases](https://github.com/cryals/stopco-worker/releases)

## Features

| Mesh | Identity | Abuse control | Delivery |
| --- | --- | --- | --- |
| Majority vote, durable terms, leader lease and preemption | WireGuard IP plus client-certificate SHA-256 fingerprint | Authorized Speedtest chats, persistent quota, bounded queue | Ed25519-signed binary and tarball, installer verification |
| Heartbeat, gossip, commands and results on every node | Private CA and unique node certificates | Body caps, timeouts, connection and peer rate limits | Pinned Actions, `cargo audit`, `cargo deny`, protected secrets |
| Redundant WireGuard paths and failover after leader loss | Term fencing rejects stale commands | Unprivileged systemd user without Docker socket | Reproducible Linux x86_64 and ARM64 release builds |

## Quick start

Requirements: Rust 1.88+, Linux x86_64 or ARM64 with glibc 2.35+, Git, systemd, OpenSSL 3, and curl.

```bash
git clone https://github.com/cryals/stopco-worker.git
cd stopco-worker

cargo fmt --all -- --check
cargo check --all-targets --locked
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
cargo audit --deny warnings
cargo deny check advisories sources bans licenses
cargo build --release --locked --target x86_64-unknown-linux-gnu
```

Output: `target/x86_64-unknown-linux-gnu/release/stopco-worker`.

For ARM64, install `gcc-aarch64-linux-gnu`, add the Rust target, and build with `CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc cargo build --release --locked --target aarch64-unknown-linux-gnu`.

## Install

1. Create the PKI offline: `./deploy/generate-pki.sh /secure/path/stopco-pki`.
2. For the first node, copy `deploy/config.minimal.toml` to `config.toml`. The commented full example is `deploy/config.example.toml`.
3. Set the WireGuard IP and DER client-certificate SHA-256 fingerprint for every node.
4. Download a signed release binary and its `.sig` file.
5. Verify the signature:

```bash
openssl pkeyutl -verify -pubin -inkey deploy/release-signing.pub \
  -rawin -in stopco-worker -sigfile stopco-worker.sig
```

6. Validate the config: `./stopco-worker check --config config.toml`.
7. Install the worker:

```bash
sudo ./deploy/install.sh worker \
  ./stopco-worker ./config.toml ./credentials ./stopco-worker.sig
```

The installer creates the `stopco-worker` user, sets `0600` permissions, verifies signature/version/ELF, preserves the previous version, and rolls back after a failed health check. Docker is not required.

## Automatic updates

```toml
[updates]
enabled = true
```

The timer runs a signed update at 05:00 Moscow time with up to 14 minutes of jitter. The updater selects the x86-64 or ARM64 asset for the host, then verifies the Ed25519 signature, version, ELF architecture, and mTLS health. With `enabled = false`, the timer exits without network access or system changes. Manual run:

```bash
sudo /usr/local/bin/stopco-worker update --config /etc/stopco-worker/config.toml
```

## Add a node

Prepare a local directory with one config for every existing node, then run:

```bash
./stopco-worker node add \
  --pki-dir ./pki \
  --configs-dir ./mesh-configs \
  --key RU-3 --name SPB-3 \
  --public-ip 203.0.113.16 --wg-ip 10.8.0.8 \
  --priority 60 \
  --tunnel 'XHTTP=SPB3-XHTTP' \
  --telegram-token-file ./telegram-token \
  --output-dir ./join-RU-3
```

The command issues certificates, creates the fingerprint and join bundle, and updates every local config. Run `node sync` after editing tunnels or services. The full WireGuard, installation, verification and rollback procedure is in [Add a node](https://cryals.github.io/stopco-worker/en/adding-node/).

## Telegram

| Command | Description |
| --- | --- |
| `/start` | Command list |
| `/ping` | Bot health check |
| `/status` | CPU, RAM, disk, tunnels, services and the latest Speedtest; requires an authorized chat and user |
| `/speedtest` | Node list, restricted to authorized chats and users |
| `/speedtest <node>` | Forced Ookla Speedtest |

Nightly Speedtests run sequentially at 00:00 Europe/Moscow.

## Security

- The internal API listens only on the WireGuard address.
- mTLS validates the CA, source IP and the fingerprint of the specific node.
- Election terms and votes are persisted with fsync.
- Telegram tokens and private keys are loaded through systemd credentials.
- Forced Speedtests use cooldowns, a persistent daily quota and a bounded queue.
- Telegram transport has global/per-chat rate limits and respects `retry_after`.
- Release binaries and tarballs are signed with Ed25519; the installer is atomic and rolls back on failure.
- CI uses least-privilege tokens and pinned Actions; `main` is protected by PR/review/CI rules.

The private CA key, production configuration, tokens and operational bundles are not stored in this repository. Report vulnerabilities through [SECURITY.md](SECURITY.md).

## Documentation

| Section | Link |
| --- | --- |
| Architecture and leader election | [Architecture](https://cryals.github.io/stopco-worker/en/architecture/) |
| Build and first run | [Quick start](https://cryals.github.io/stopco-worker/en/quick-start/) |
| Simple setup | [Simple setup](https://cryals.github.io/stopco-worker/en/simple-setup/) |
| Add a node | [Add a node](https://cryals.github.io/stopco-worker/en/adding-node/) |
| Configuration and PKI | [Configuration](https://cryals.github.io/stopco-worker/en/configuration/) |
| Systemd, rollout and rollback | [Deployment](https://cryals.github.io/stopco-worker/en/deployment/) |
| Threat model and supply chain | [Security](https://cryals.github.io/stopco-worker/en/security/) |
| Telegram, logs and failover | [Operations](https://cryals.github.io/stopco-worker/en/operations/) |
| CPU, RAM, I/O and Speedtests | [Performance](https://cryals.github.io/stopco-worker/en/performance/) |
| mTLS endpoints | [Internal API](https://cryals.github.io/stopco-worker/en/api/) |
| Local development and releases | [Contributing](https://cryals.github.io/stopco-worker/en/contributing/) |

## Stack

Rust · Tokio · Axum · Hyper · rustls · WireGuard · systemd · Telegram Bot API · MkDocs Material

## License

[MIT](LICENSE) · Copyright © 2026 cryals
