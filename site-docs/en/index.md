# Stopco Worker

[![CI](https://img.shields.io/github/actions/workflow/status/cryals/stopco-worker/build.yml?branch=main&style=flat-square)](https://github.com/cryals/stopco-worker/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/cryals/stopco-worker?style=flat-square)](https://github.com/cryals/stopco-worker/releases/latest)
[![License](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](https://github.com/cryals/stopco-worker/blob/main/LICENSE)
[![MSRV](https://img.shields.io/badge/MSRV-1.88-orange?style=flat-square)](https://www.rust-lang.org/)

Stopco Worker monitors nodes, tunnels and proxies in a distributed network. Every worker collects local metrics, participates in an mTLS mesh and takes part in leader election. If the leader is unavailable, another node obtains a quorum and continues operating.

## Features

- Heartbeat, gossip, commands and results on every node.
- Majority voting, durable terms, leader leases and preemption.
- WireGuard source IP and client-certificate SHA-256 fingerprint authorization.
- Telegram commands `/start`, `/ping`, `/status` and restricted `/speedtest`.
- Nightly Ookla Speedtests at 00:00 Europe/Moscow.
- Unprivileged systemd service without Docker socket access.
- Ed25519-signed releases, SHA-256 digests, and automatic updates at 05:00 Moscow time with rollback.
- Aggregated Telegram alerts, reminders, and rate limits.
- One-command node enrollment with certificates, fingerprint and a join bundle.

## Quick start

```bash
git clone https://github.com/cryals/stopco-worker.git
cd stopco-worker

cargo build --release --locked --target x86_64-unknown-linux-gnu
```

Installation requires Linux x86_64 or ARM64 with glibc 2.35+, systemd, OpenSSL 3, WireGuard and the official Ookla CLI. See [build and quick start](quick-start.md) for the full procedure.

## Mesh

![Five Stopco Worker nodes connected by mTLS links, with DE-1 as leader](../assets/mesh.svg)

## Documentation

| Section | Content |
| --- | --- |
| [Architecture](architecture.md) | Mesh, leader election, replication and trust boundaries |
| [Build and quick start](quick-start.md) | Short installation commands |
| [Simple setup](simple-setup.md) | Step-by-step first-run guide |
| [Configuration](configuration.md) | TOML fields, fingerprints and service checks |
| [Deployment](deployment.md) | Systemd, rollout, rollback and failover |
| [Security](security.md) | Threat model, secrets and supply chain |
| [Operations](operations.md) | Telegram, logs and diagnostics |
| [Prometheus metrics](metrics.md) | WireGuard-only scrape endpoint and metric families |
| [Logs and tracing](observability.md) | JSON logs, OTLP/gRPC export, and W3C trace propagation |
| [Performance](performance.md) | CPU, RAM, I/O, Speedtests and raw data |
| [Internal API](api.md) | mTLS endpoints and contracts |
| [Development and releases](contributing.md) | Local checks, documentation site and signed releases |

!!! note "Public bot"

    `/start` and `/ping` are public. `/status` and `/speedtest` require both an allowed chat ID and user ID.
