# Operations

## Telegram commands

| Command | Access | Result |
| --- | --- | --- |
| `/start` | Public | Command list |
| `/ping` | Public | `Pong` |
| `/status` | Public | CPU, RAM, disk, tunnels, services, and the latest Speedtest |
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

Structured logs must not contain the Telegram token, a private key, or the full proxy config.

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

## Alerts and rollback

Alerts are sent only on down/recovered transitions. Before upgrading, save the binary, unit, config, and credentials. Election state can be retained during rollback.
