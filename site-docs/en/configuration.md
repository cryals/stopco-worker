# Configuration

Configuration is loaded from TOML. Use `deploy/config.example.toml` as a starting point. The examples here use the documentation IP range `203.0.113.0/24`, the WireGuard example range `10.200.0.0/24`, and test Telegram chat IDs. Replace these values before installation.

## Core fields

| Field | Type | Description |
| --- | --- | --- |
| `mode` | `agent`, `coordinator`, `worker` | Use `worker` for the mesh |
| `node_name` | string | Local node key from `nodes` |
| `node_ip` | string | Public address shown in `/status` |
| `coordinator_url` | string | Compatibility with legacy coordinator mode |
| `listen_addr` | `IP:port` | Must use the local WireGuard IP |
| `public_api_url` | HTTPS URL | Xray Checker API |
| `alert_chat_id` | integer | Chat for transition alerts |
| `authorized_chat_ids` | integer array | Chats allowed to use `/status` and `/speedtest` |
| `authorized_user_ids` | integer array | Users allowed to use `/status` and `/speedtest`; checked separately in groups |
| `speedtest_daily_limit` | integer | Global quota for the Moscow calendar day |
| `state_dir` | path | Directory for election state and the latest Speedtest |
| `heartbeat_interval_secs` | integer | Heartbeat interval; minimum 5 seconds |
| `stale_after_secs` | integer | Stale heartbeat threshold |

## Nodes

```toml
[[nodes]]
name = "DE-1"
key = "DE-1"
ip = "203.0.113.14"
wg_ip = "10.200.0.1"
client_cert_sha256 = "4444444444444444444444444444444444444444444444444444444444444444"
priority = 10
flag = "🇩🇪"
front_proxy_label = "NGINX"
tunnels = [
  { label = "XHTTP", proxy_contains = "Frankfurt [XHTTP]" },
  { label = "HY2", proxy_contains = "Frankfurt [HYSTERIA2]" },
]
services = { remnanode = { kind = "process", target = "rw-core" }, front_proxy = { kind = "tcp", target = "127.0.0.1:443" } }
```

`client_cert_sha256` must be unique for every node. The example value is a placeholder, not a working certificate.

## Service checks

| Kind | Target | Check |
| --- | --- | --- |
| `process` | Process name | `pgrep -x` |
| `systemd` | Unit name | `systemctl is-active --quiet` |
| `tcp` | `IP:port` | Successful TCP connection |

Worker does not use the Docker CLI and has no access to the Docker socket. For a containerized remnanode, specify the `rw-core` process or a separate TCP check.

## Speedtest

```toml
[speedtest]
binary = "/usr/local/bin/speedtest"
nightly_msk = true
```

Nightly tests run sequentially at 00:00 Europe/Moscow. A forced test consumes the shared daily quota only after the command is successfully queued. If any nightly test fails, the leader sends one summary listing the affected nodes and errors.

## Automatic updates

```toml
[updates]
enabled = true
```

When `enabled = true`, a systemd timer runs `stopco-worker update` at 05:00 Europe/Moscow. Each node adds a deterministic jitter of 0 to 14 minutes so the mesh does not restart simultaneously. The updater accepts only stable `cryals/stopco-worker` releases, verifies the Ed25519 signature and version, preserves the previous binary, restarts the service, and checks mTLS `/health`. A failed update restores the previous version automatically.

When `enabled = false`, the timer exits without network access or system changes. The worker remains unprivileged; only the separate oneshot updater runs as root.

## Alerts

The leader sends one per-node incident summary, one recovery summary, and one reminder every 30 minutes while an incident remains active. Short transitions are throttled for five minutes, but a persistent outage is not lost: a reminder is still sent. Proxy API unavailability is a separate incident. Telegram transport is limited to one message per second and 20 messages per minute per chat, and `retry_after` is respected.

## Validation

At startup, Worker checks:

- that node keys and certificate fingerprints are unique;
- that the local node exists;
- that coordinator and public API URLs use HTTPS;
- that `listen_addr` matches the local WireGuard IP;
- that authorized chat and user lists are not empty;
- that heartbeat and stale intervals are positive;
- that the daily Speedtest quota is positive.

A configuration error stops the process before the mTLS listener opens.
