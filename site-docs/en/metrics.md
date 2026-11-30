# Prometheus metrics

Prometheus metrics are disabled by default. Enable them on each `worker` or `coordinator` node that Prometheus should scrape.

## Enable

```toml
[metrics]
enabled = true
listen_addr = "10.8.0.1:9090"
```

`listen_addr` is optional. When omitted, Worker uses `<local wg_ip>:9090`. The address must use the local node's WireGuard IP, must use a non-zero port, and must differ from the mTLS `listen_addr`.

The metrics listener does not use mTLS or HTTP authentication. Its security boundary is the WireGuard network. Do not publish port 9090 to the internet or forward it through a public reverse proxy.

Validate the effective address before restarting:

```bash
./stopco-worker check --config config.toml
```

The command prints `Metrics address: 10.8.0.1:9090` when metrics are enabled.

## Scrape

From another node on the WireGuard network:

```bash
curl --fail http://10.8.0.1:9090/metrics
```

Example Prometheus job:

```yaml
scrape_configs:
  - job_name: stopco-worker
    metrics_path: /metrics
    static_configs:
      - targets: ["10.8.0.1:9090"]
```

Run Prometheus on the same private network or route the scrape through WireGuard. A public target defeats the listener restriction.

## Metric families

| Family | Meaning |
| --- | --- |
| `stopco_worker_info` | Local node key, Worker version, and mode |
| `stopco_mesh_nodes_alive` | Configured nodes with a fresh heartbeat; the local process counts as alive |
| `stopco_mesh_nodes_total` | Number of configured mesh nodes |
| `stopco_proxy_api_up` | Proxy API snapshot is present and no older than 120 seconds |
| `stopco_election_term` | Current election term on the scraped node |
| `stopco_node_info` | One series per configured node; `is_leader` marks the current leader |
| `stopco_node_up` | `1` for a fresh heartbeat, `0` for a stale or missing heartbeat |
| `stopco_node_metrics_available` | Whether the last heartbeat contained system metrics |
| `stopco_cpu_usage_percent` | CPU usage from the last heartbeat |
| `stopco_memory_usage_bytes`, `stopco_memory_total_bytes` | Memory usage and total from the last heartbeat |
| `stopco_disk_usage_bytes`, `stopco_disk_total_bytes` | Disk usage and total from the last heartbeat |
| `stopco_service_status` | `remnanode` and `front_proxy` checks; `1` up, `0` down |
| `stopco_network_tunnel_status` | Tunnel state; `1` up, `0` down, `-1` unknown |
| `stopco_speedtest_download_mbps` | Last successful download result |
| `stopco_speedtest_upload_mbps` | Last successful upload result |
| `stopco_speedtest_ping_ms` | Last successful ping result |
| `stopco_speedtest_timestamp_seconds` | Unix timestamp of the last successful result |

System metric series are omitted when the last heartbeat has no system metrics. Service series are omitted when no heartbeat exists. Tunnel series remain present with `-1` while Proxy API data is unavailable or stale. Speedtest series are omitted until a node has a valid result.

Labels are limited to the configured node key, service name, and tunnel label. Worker does not expose node IP addresses, Speedtest URLs, Telegram chat IDs, credentials, or request bodies as metric labels.

## Operations

If the endpoint does not respond:

1. Run `stopco-worker check` and confirm that metrics are enabled for the local WireGuard IP.
2. Check the listener with `ss -lntp | grep 9090` on the node.
3. Curl the WireGuard address from a second mesh node.
4. Check `journalctl -u stopco-worker.service` for a bind error. A metrics listener failure stops the Worker instead of leaving a silently broken scrape target.

The handler implementation and the comparison with `metrics-exporter-prometheus` are documented in [Performance](performance.md#prometheus-handler-benchmark).
