# Internal API

The API is available only on the WireGuard listener and requires mTLS. TLS without a trusted client certificate fails. The handler also verifies the node's source IP and fingerprint.

Base address:

```text
https://<wg-ip>:8787
```

## Endpoints

| Method | Path | Purpose | Success |
| --- | --- | --- | --- |
| `GET` | `/health` | TLS and availability check | `200 ok` |
| `POST` | `/api/v1/gossip` | Term, leader, lease, offset, and quota | `200` |
| `POST` | `/api/v1/vote` | One vote per term | `200` + JSON |
| `POST` | `/api/v1/ingest` | Node heartbeat | `200` |
| `GET` | `/api/v1/commands/{node}` | Command for the agent | `200` + JSON or `204` |
| `POST` | `/api/v1/results` | Result of an active command | `200` |

## Gossip

```json
{
  "node": "RU-1",
  "priority": 40,
  "term": 1795986817,
  "leader": "DE-1",
  "leader_term": 1795986817,
  "leader_seen_at": 1795987000,
  "telegram_offset": 1200,
  "speedtest_day": 2461375,
  "speedtest_daily_count": 3,
  "timestamp": 1795987002
}
```

`leader_seen_at`, offset, and quota are checked for valid ranges and consistency. A stale term returns `409`.

## Vote

```json
{
  "term": 1795986817,
  "candidate": "DE-1",
  "timestamp": 1795987000
}
```

Response:

```json
{
  "term": 1795986817,
  "granted": true
}
```

The vote is persisted before the response is sent. Repeating the same candidate request in the same term is idempotent.

## Heartbeat

```json
{
  "node": "RU-1",
  "ip": "203.0.113.11",
  "timestamp": 1795987000,
  "cpu_percent": 12.4,
  "ram_used_bytes": 536870912,
  "ram_total_bytes": 2147483648,
  "disk_used_bytes": 1200000000,
  "disk_total_bytes": 5000000000,
  "remnanode": true,
  "front_proxy": true,
  "speedtest": {
    "timestamp": 1795900000,
    "url": "https://www.speedtest.net/result/c/abc",
    "download_mbps": 850.2,
    "upload_mbps": 720.1,
    "ping_ms": 18.2
  }
}
```

CPU, memory, disk, and timestamp values are validated. The Speedtest URL must point to `https://www.speedtest.net/result/...`, and metrics must be finite and non-negative.

## Command

```json
{
  "id": "SE-1-1795986817-1795987000",
  "node": "SE-1",
  "term": 1795986817,
  "kind": "speedtest"
}
```

The leader returns a command only after the leader grace period. Followers respond with `204`.

## Result

```json
{
  "command_id": "SE-1-1795986817-1795987000",
  "node": "SE-1",
  "term": 1795986817,
  "result": {
    "timestamp": 1795987210,
    "url": "https://www.speedtest.net/result/c/abc",
    "download_mbps": 850.2,
    "upload_mbps": 720.1,
    "ping_ms": 18.2
  }
}
```

Errors are serialized as `Err` with a maximum of 500 UTF-8 bytes. An unknown `command_id` returns `404`. Another node or term returns `403`.

## Limits

- Request body: 16 KiB.
- Request timeout: 15 seconds.
- TLS handshake timeout: 10 seconds.
- Concurrent connections: 32.
- Concurrent HTTP services: 64.
- Peer burst: 8 requests in a sliding second.
- Keep-alive is disabled; the connection permit is released after the response.
