# Stopco Worker — design

Date: 2026-11-29  
Status: approved for implementation

## Goal

A low-resource Rust worker installed on RU-1, RU-2, PL-1, DE-1 and SE-1. DE-1 also runs the coordinator and public Telegram bot. The system reports node resources, local services, end-to-end tunnels/proxies, sends transition alerts, and runs on-demand or nightly Ookla Speedtests.

## Architecture

```text
RU-1 agent ----\
RU-2 agent -----\
PL-1 agent ------+--> POST heartbeats over WireGuard --> DE-1 coordinator
SE-1 agent ----/                                         |-- Telegram Bot API
                                                            |-- Xray Checker public API
                                                            |-- command queue / speedtest results
```

- One binary, two modes: `agent` and `coordinator`.
- Coordinator listens only on the DE WireGuard address (`10.8.0.1:8787`).
- Agents push a heartbeat every 15 seconds and poll for commands every 5 seconds.
- WireGuard encrypts internal traffic; a shared bearer token authenticates agent endpoints.
- Telegram bot uses long polling. No administrator allowlist; per-chat rate limits and a global speedtest semaphore prevent abuse.

## Data contract

### Agent heartbeat

`POST /api/v1/ingest`

```json
{
  "node": "RU-1",
  "ip": "139.100.232.95",
  "timestamp": 1795962000,
  "cpu_percent": 12.4,
  "ram_used_bytes": 536870912,
  "ram_total_bytes": 2147483648,
  "disk_used_bytes": 1200000000,
  "disk_total_bytes": 5000000000,
  "remnanode": true,
  "front_proxy": true,
  "speedtest": {
    "timestamp": 1795900000,
    "url": "https://www.speedtest.net/result/d/...",
    "download_mbps": 850.2,
    "upload_mbps": 720.1,
    "ping_ms": 18.2
  }
}
```

### Commands and results

- `GET /api/v1/commands/{node}` returns `204` or one JSON command.
- `POST /api/v1/results` stores a speedtest result and wakes the waiting Telegram request.
- Only `speedtest` commands are supported in v1.

### Proxy API

`GET https://xray.stopco.ru/api/v1/public/proxies` returns `success` and `data[]` with `stableId`, `name`, `online`, `latencyMs`, `lastCheck`. No authentication is required. The coordinator polls every 30 seconds.

Proxy names are mapped in configuration:

- RU-1 tunnels: `[SPB1-PL1]`, `[SPB1-DE1]`, `[SPB1-SE1]`.
- RU-2 tunnels: `[SPB2-PL1]`, `[SPB2-DE1]`, `[SPB2-SE1]`.
- PL-1: `Варшава [XHTTP]`, `Варшава [HYSTERIA2]`.
- DE-1: `Франкфурт [XHTTP]`, `Франкфурт [HYSTERIA2]`.
- SE-1: `Стокгольм [XHTTP]`, `Стокгольм [HYSTERIA2]`.

## Health and alerts

- Worker stale after 45 seconds without a valid heartbeat.
- Tunnel/service down after two consecutive failed checks.
- Proxy API data older than 120 seconds is `unknown`, not `down`.
- Alerts fire only on state transitions: down, recovered, stale, restored.
- Alert cooldown: 5 minutes per node/check.
- `/status` shows current state even when data is stale.

## Telegram commands

- `/start` — short welcome and command list.
- `/ping` — `🏓 Pong!`
- `/status` — one formatted block per node with CPU/RAM/disk, tunnels, Remnanode, front proxy, last Speedtest URL.
- `/speedtest` — numbered node list and usage hint.
- `/speedtest {name-or-ip}` — queues a forced test, replies when the result is ready.
- Nightly at `00:00 Europe/Moscow`: coordinator queues one Speedtest per node sequentially.

Status format:

```text
╭ 🇷🇺﹒SPB-1﹒139.100.232.95
 | CPU: 12%﹒RAM: 0.5/2GB﹒DISK: 1.12/5GB
 | TUNNELS: PL-1 ✅﹒DE-1 ✅﹒SE-1 ❌
 | REMNANODE: alive ✅
 | NGINX: alive ✅
 | SPEEDTEST (29.11.26 17:18)﹒https://www.speedtest.net/result/d/...
╰ ⚠️ SE-1 Tunnel down.
```

## Resource budget

- Agents: target RSS below 20 MiB, one Tokio worker, no browser/runtime dependencies.
- Coordinator: target RSS below 60 MiB, two Tokio workers.
- Heartbeat/command traffic: under 1 KiB/s per agent.
- systemd limits: agents `MemoryMax=64M`, coordinator `MemoryMax=128M`, `CPUQuota=50%`.

## Deployment

- Binary: `/usr/local/bin/stopco-worker`.
- Config: `/etc/stopco-worker/config.toml`, mode `0600`.
- Secrets: `/etc/stopco-worker/credentials/telegram-token` and `agent-token`, mode `0600`, injected with systemd `LoadCredential=`.
- Units: `stopco-worker.service`; coordinator mode only on DE-1.
- Logs: journald, structured text, no tokens or full proxy configs.
- Installer supports `coordinator` and `agent` roles and is idempotent.

## Security and failure behavior

- TLS verification stays enabled for Telegram and Xray Checker API requests.
- Internal coordinator HTTP is bound to the WireGuard address only.
- Bearer token comparison is constant-time.
- Request bodies are bounded; timeouts and bounded retries are applied.
- Public bot responses expose status only, never credentials or private configuration.
- If Telegram is unavailable, alerts are retried with bounded backoff and dropped only after the queue is full; health collection continues.
- If a node is unreachable, its last metrics remain visible with a stale warning.

## Testing and delivery

- Unit tests: config parsing, proxy mapping, status formatting, stale/transition logic, command parsing, Speedtest JSON parsing.
- Integration tests: mock agent heartbeat/command server, mock Telegram API, mock Xray Checker API.
- Gates: `cargo fmt --check`, `cargo check --all-targets`, `cargo test --all-targets`, `cargo clippy --all-targets -- -D warnings`.
- GitHub Actions builds `x86_64-unknown-linux-gnu` release artifacts.
- Deployment proof: systemd active on all five nodes, coordinator reachable over WG, `/ping`, `/status`, forced Speedtest, alert transition test.

## Out of scope

- Historical metrics database, web dashboard, multi-tenant administration, automatic node repair, public exposure of the coordinator API.
