# Operations

## Telegram commands

| Command | Access | Result |
| --- | --- | --- |
| `/start` | Public | Command list |
| `/ping` | Public | `Pong` |
| `/status` | Authorized user in an allowed chat | CPU, RAM, disk, tunnels, services, and the latest Speedtest |
| `/speedtest` | Authorized chat | Node list |
| `/speedtest <node>` | Authorized chat | Forced Ookla Speedtest |

Nightly Speedtests run automatically at 00:00 Moscow time and do not consume the forced-test quota.

## Logs

```bash
journalctl -u stopco-worker -f
journalctl -u stopco-worker --since '30 minutes ago' --no-pager
```

Useful events:

- `starting coordinator`;
- `coordinator mTLS API listening`;
- `started election`;
- `became leader`;
- `stepped down for newer term`;
- `proxy API refreshed`;
- `speedtest result accepted`;
- `alert delivered`.

Structured logs must not contain the Telegram token, a private key, or the full proxy config. JSON output and OTLP trace export are configured in [Logs and OpenTelemetry tracing](observability.md).

## Service state

```bash
systemctl show stopco-worker \
  -p User -p NoNewPrivileges -p ProtectSystem -p MemoryMax \
  -p ReadWritePaths -p MainPID

systemd-analyze security stopco-worker
stat -c '%a %U:%G' /etc/stopco-worker/config.toml
stat -c '%a %U:%G' /etc/stopco-worker/credentials/*
```

Expected: user `stopco-worker`, `0600` permissions, empty `ReadWritePaths`, and an exposure score around `1.9`.

## Election state

```bash
cat /var/lib/stopco-worker/election.json
```

The file contains `term`, `voted_for`, the day, and the current Speedtest quota. Do not edit it manually while the mesh is running.

## Resource measurement

The script reads the systemd cgroup every five seconds and writes CSV with CPU, RAM, tasks, and process I/O:

```bash
sudo ./scripts/measure-resources.sh 720 5 /root/stopco-worker-resources.csv
```

In `worker` mode, the agent and coordinator run as tasks in one process, so cgroup CPU is their combined cost. Separate `agent` and `coordinator` roles are measured independently. Run Speedtests sequentially through `/speedtest <node>` to distinguish orchestration from Ookla subprocess peaks.

### CSV columns

| Column | Meaning |
| --- | --- |
| `cpu_one_core_percent` | Percentage of one core; 100% is one fully used core |
| `cpu_host_percent` | The same CPU load relative to all host cores |
| `memory_current_bytes` | Current systemd cgroup memory |
| `memory_peak_bytes` | Peak cgroup memory |
| `tasks` | Processes/threads in the cgroup |
| `read_bytes_delta`, `write_bytes_delta` | Actual storage reads/writes by the main process during the interval |

## Diagnostics

### Internal requests return `403`

Check in this order:

1. The source IP is the node's expected WireGuard IP.
2. The client certificate was issued for this node.
3. The fingerprint in the config matches the DER certificate.
4. The node is not exceeding the burst limit of 8 requests per second.
5. The target and source configs are equally up to date.

```bash
openssl x509 -in client-cert.pem -outform DER | sha256sum
grep -E 'key =|client_cert_sha256' /etc/stopco-worker/config.toml
```

### `worker down` in `/status`

- Check `systemctl status stopco-worker`.
- Check the WireGuard interface and route to the peer.
- Check mTLS `/health` from the node itself.
- Check certificate validity and the node's clock.
- Look for `403`, TLS errors, or election churn in the journal.

### The leader changes too often

- Ensure the direct leader heartbeat refreshes `leader_seen_at`.
- Check WireGuard latency and packet loss.
- Synchronize time through NTP.
- Do not propagate stale indirect gossip as a direct heartbeat.
- Check that peers are not blocked by the rate limit.

### A Speedtest fails

- Check that `/usr/local/bin/speedtest` exists and has the correct permissions.
- Check outbound HTTPS and DNS.
- Check the Ookla CLI's stderr.
- Ensure the quota is not exhausted and no other test is running.
- Result retries stop after a bounded deadline; if the leader changes during the test, retry the command later.

## Alerts

Only the current leader sends alerts. Each node gets one summary containing every failed check. When the worker is unavailable, derived remnanode/front-proxy/tunnel errors are not duplicated. Recovery is sent as a separate message. A reminder arrives every 30 minutes while the incident remains active.

After two consecutive Proxy API failures, tunnels become `unknown` and the bot receives a separate incident. Nightly Speedtest failures are sent as one combined summary.

Transport is limited to one message per second and 20 messages per minute per chat. Commands have a global limit of four per second, a one-second per-chat cooldown, and at most 4096 chat states. Telegram 429 responses respect `retry_after`.

## Automatic updates

```bash
systemctl list-timers stopco-worker-update.timer
journalctl -u stopco-worker-update.service -f
/usr/local/bin/stopco-worker update --config /etc/stopco-worker/config.toml
```

A manual run uses the same jitter as the timer. The update verifies signature, version, and health. On failure, the previous binary is restored. Disable automatic updates with:

```toml
[updates]
enabled = false
```

Restart the worker after changing the config:

```bash
sudo systemctl restart stopco-worker
```

## Rollback

The installer and updater preserve the previous binary. For a manual rollback:

```bash
sudo systemctl stop stopco-worker
sudo install -m 0755 /usr/local/bin/stopco-worker.previous /usr/local/bin/stopco-worker
sudo systemctl start stopco-worker
```

Election state can be retained.
