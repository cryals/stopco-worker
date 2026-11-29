# Stopco Worker — design

Date: 2026-11-29  
Status: approved for implementation

## Goal

A low-resource Rust worker installed on RU-1, RU-2, PL-1, DE-1 and SE-1. Every node runs the same worker, collects and replicates health state, and participates in majority-based leader election. The elected leader runs the public Telegram bot, alerts and nightly Ookla Speedtests; any node can take over automatically.

## Architecture

```text
 RU-1 worker <---mTLS/gossip---> RU-2 worker
     |                              |
     +----------- PL-1 worker ------+
     |                              |
     +----------- DE-1 worker ------+
     |                              |
     +----------- SE-1 worker ------+

 leader (majority election) --> Telegram Bot API
 every worker ----------------> Xray Checker public API
 every worker <---replicated heartbeats/commands/results--->
```

- One binary, one unified `worker` mode; legacy `agent`/`coordinator` modes remain for compatibility.
- Every worker listens on its own WireGuard address using HTTPS with mutual TLS and has a unique server/client certificate pair.
- Every worker pushes heartbeats, gossip and command results to all peers; every worker polls commands from all peers and deduplicates command IDs.
- Leader is elected by majority vote with monotonic, persisted terms. Priority controls election backoff. Direct leader heartbeats refresh a 10-second lease; stale peers expire after 15 seconds. Commands and results carry the term and agents reject stale terms.
- Only the leader serves queued commands, sends alerts, polls Telegram and runs nightly Speedtests. Followers continue collecting and replicating state.
- WireGuard provides network isolation/encryption in depth with redundant paths: RU-1/RU-2 peer with PL, SE and each other; PL peers directly with SE; DE peers with PL and SE. Listen ports are fixed (PL/DE 1984, RU-1 52918, RU-2 2860, SE 44906). Loss of DE, PL or SE leaves the other four nodes connected and preserves quorum.
- mTLS provides cryptographic peer identity and source-IP binding.
- Telegram bot uses long polling. Public commands are read-only; forced Speedtests require an authorized chat and use per-chat cooldowns, a global daily quota, a bounded queue and a single execution slot.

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

- Every worker: target RSS below 20 MiB, no browser/runtime dependencies.
- Heartbeat/gossip/command traffic: under 2 KiB/s per node in steady state.
- systemd limits on every node: `MemoryMax=128M`, `CPUQuota=50%`.

## Deployment

- Binary: `/usr/local/bin/stopco-worker`.
- Config: `/etc/stopco-worker/config.toml`, mode `0600`, `mode = "worker"` on all nodes.
- Secrets/identity: `/etc/stopco-worker/credentials/telegram-token`, `server-cert.pem`, `server-key.pem`, `client-cert.pem`, `client-key.pem`, `ca.pem`, all mode `0600` and injected with systemd `LoadCredential=`.
- Each node has a unique server certificate whose SAN contains only that node's WireGuard IP.
- Unit: one hardened `stopco-worker.service` on every node, running as an unprivileged dedicated user without Docker socket access.
- Logs: journald, structured text, no tokens or full proxy configs.
- Installer supports `worker`, `coordinator` and `agent` roles and is idempotent.

## Security and failure behavior

- TLS verification stays enabled for Telegram and Xray Checker API requests.
- Internal coordinator HTTPS is bound to the WireGuard address only and requires mTLS.
- Private CA signs node certificates; each configured node is bound to a unique client-certificate SHA-256 fingerprint and source WG IP.
- CA private key is offline; node private keys never leave their node except protected deployment credentials.
- Request bodies are bounded; timeouts and bounded retries are applied.
- Public bot responses expose status only, never credentials or private configuration.
- If Telegram is unavailable, alerts are retried with bounded backoff and dropped only after the queue is full; health collection continues.
- If a node is unreachable, its last metrics remain visible with a stale warning.

## Threat model

| Asset | Entry point | Attacker capability | Control | Evidence |
|---|---|---|---|---|
| Internal status/control API | Every worker WG IP on port 8787 | Network access to WireGuard, no node key | mTLS, private CA, certificate fingerprint + source-IP binding, majority vote, term fencing | Requests without/invalid/wrong-node cert fail; followers do not issue commands; stale terms are rejected |
| Agent private key | Node credential store | Local root compromise | `0600`, systemd credentials, one key per node | Keys are distinct; revocation requires CA rotation/revocation list |
| Coordinator identity | Agent TLS client | Rogue server on WG | Private CA + server SAN pinning | Agent rejects unknown/self-signed server cert |
| Telegram bot token | Coordinator credential store | Local root compromise | `0600`, systemd credentials, no token in Git/logs | Secret scan and service inspection |
| Public status / forced test | Telegram bot | Any Telegram user | Read-only public commands, authorized Speedtest chats, bounded queue, cooldown/quota/semaphore | Negative authorization tests; no private config in output |

## Testing and delivery

- Unit tests: config parsing, proxy mapping, status formatting, stale/transition logic, command parsing, Speedtest JSON parsing.
- Integration tests: mock agent heartbeat/command server, mock Telegram API, mock Xray Checker API.
- Gates: `cargo fmt --check`, `cargo check --all-targets`, `cargo test --all-targets`, `cargo clippy --all-targets -- -D warnings`.
- GitHub Actions builds `x86_64-unknown-linux-gnu` release artifacts.
- Deployment proof: systemd active on all five nodes, every mTLS API reachable, `/ping`, `/status`, forced Speedtest, alert transition test, leader failover test with the preferred node stopped.

## Out of scope

- Historical metrics database, web dashboard, multi-tenant administration, automatic node repair, public exposure of the coordinator API.
