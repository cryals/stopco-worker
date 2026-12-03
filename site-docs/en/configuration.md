# Configuration

Configuration is loaded from TOML. Use `deploy/config.example.toml` as a starting point. The examples here use the documentation IP range `203.0.113.0/24`, the WireGuard example range `10.200.0.0/24`, and test Telegram chat IDs. Replace these values before installation.

If this is your first setup, start with [Simple setup](simple-setup.md). It contains a ready minimal file and an explanation of every field.

Validate before installation:

```bash
./stopco-worker check --config config.toml
```

## Core fields

| Field | Type | Description |
| --- | --- | --- |
| `mode` | `agent`, `coordinator`, `worker` | Defaults to `worker`; may be omitted |
| `node_name` | string | Required local node key from `nodes` |
| `node_ip` | string | Defaults to the local node's `ip` |
| `coordinator_url` | string | Defaults to `https://<local wg_ip>:8787` |
| `listen_addr` | `IP:port` | Defaults to `<local wg_ip>:8787` |
| `public_api_url` | HTTPS URL | Xray Checker API |
| `alert_chat_id` | integer | Chat for transition alerts |
| `authorized_chat_ids` | integer array | Chats allowed to use `/status` and `/speedtest` |
| `authorized_user_ids` | integer array | Users allowed to use `/status` and `/speedtest`; checked separately in groups |
| `speedtest_daily_limit` | integer | Defaults to 20; global quota for the Moscow calendar day |
| `state_dir` | path | Defaults to `/var/lib/stopco-worker` |
| `heartbeat_interval_secs` | integer | Defaults to 15 seconds |
| `stale_after_secs` | integer | Defaults to 45 seconds; cannot be lower than heartbeat |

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

`name`, `flag`, `front_proxy_label`, `tunnels`, and `services` may be omitted. Name defaults to `key`, flag to `🛰️`, label to `NGINX`, tunnels to an empty list, and services to a `rw-core` process check plus TCP `127.0.0.1:443`.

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

## Prometheus metrics

```toml
[metrics]
enabled = true
listen_addr = "10.8.0.1:9090"
```

Metrics are disabled by default. The listener is available only in `worker` or `coordinator` mode, binds to the local WireGuard IP, and does not use mTLS. See [Prometheus metrics](metrics.md) for the scrape contract, metric families, and security boundary.

## Logs and tracing

```toml
[observability]
log_format = "json"
otlp_endpoint = "http://10.8.0.1:4317"
```

Text logs and no OTLP exporter are the defaults. The endpoint is optional and must be an HTTP(S) OTLP/gRPC base URL without credentials, query, fragment, or path. See [Logs and OpenTelemetry tracing](observability.md) for propagation, privacy, and collector setup.

## Automatic updates

```toml
[updates]
enabled = true
```

When `enabled = true`, a systemd timer runs `stopco-worker update` at 05:00 Europe/Moscow. Each node adds a deterministic jitter of 0 to 14 minutes so the mesh does not restart simultaneously. The updater accepts only stable `cryals/stopco-worker` releases, verifies the Ed25519 signature and version, preserves the previous binary, restarts the service, and checks mTLS `/health`. A failed update restores the previous version automatically.

When `enabled = false`, the timer exits without network access or system changes. The worker remains unprivileged; only the separate oneshot updater runs as root.

## Alerts

The leader sends one per-node incident summary, one recovery summary, and one reminder every 30 minutes while an incident remains active. A recovery is only reported for checks whose down alert was actually delivered; tunnel checks additionally require two consecutive healthy proxy polls. Unknown Proxy API data keeps an incident open instead of resolving it. Flapping checks are reconciled silently: there is no per-change alert, and a persistent outage is reported once every 30 minutes. Proxy API unavailability is a separate incident. Nightly Speedtest failures are reduced to one short line per node and one Telegram-sized message. Telegram transport is limited to one message per second and 20 messages per minute per chat, and `retry_after` is respected.

## Defaults

| Field | Value |
| --- | --- |
| `mode` | `worker` |
| `node_ip` | Local node's `ip` |
| `coordinator_url` | `https://<wg_ip>:8787` |
| `listen_addr` | `<wg_ip>:8787` |
| `state_dir` | `/var/lib/stopco-worker` |
| `heartbeat_interval_secs` | `15` |
| `stale_after_secs` | `45` |
| `speedtest_daily_limit` | `20` |
| `speedtest` | `/usr/local/bin/speedtest`, nightly `true` |
| `metrics.enabled` | `false` |
| `metrics.listen_addr` | `<wg_ip>:9090` when enabled |
| `observability.log_format` | `text` |
| `observability.otlp_endpoint` | Empty, OTLP export disabled |
| `updates.enabled` | `true` |
| Node `name` | `key` |
| Node `flag` | `🛰️` |
| Node `front_proxy_label` | `NGINX` |
| Node `tunnels` | `[]` |
| Node `services` | `rw-core` process + TCP `127.0.0.1:443` |

Minimal example: `deploy/config.minimal.toml`. Commented full example: `deploy/config.example.toml`.

## Validation

When loading the config, Worker checks:

- that node keys use a safe format and contain no path-like values;
- that node keys, IPs, priorities, and certificate fingerprints are unique;
- that the local node exists;
- that public and WireGuard addresses are IPv4;
- that coordinator and public API URLs use HTTPS without embedded credentials;
- that `listen_addr` matches the local WireGuard IP and uses a non-zero port;
- that enabled metrics use the local WireGuard IP, a non-zero port, and a different port from mTLS;
- that metrics are not enabled in legacy `agent` mode;
- that the OTLP endpoint is an HTTP(S) base URL without credentials, query, fragment, or path;
- that authorized chat and user lists are not empty;
- that heartbeat and stale intervals are positive and stale is not lower than heartbeat;
- that the daily Speedtest quota is positive.

A configuration error stops the process before the mTLS listener opens.
