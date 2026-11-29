# Architecture

Stopco Worker runs in a single unified mode on every node. One binary collects local metrics, serves the mTLS API, replicates state, and participates in leader election.

## Components

| Component | Responsibility |
| --- | --- |
| Local agent | Heartbeat, process/TCP checks, and Speedtest commands |
| mTLS API | Gossip, votes, ingest, commands, and results |
| Election loop | Quorum, terms, leader lease, and preemption |
| Telegram loop | Long polling, bounded queue, commands, and alerts |
| Proxy loop | Xray Checker API, reqwest, and curl fallback |
| Monitor loop | Transition alerts, TTL cleanup, and command timeout |
| Nightly loop | Sequential Speedtests at 00:00 Moscow time |

## Mesh and WireGuard

The reference deployment contains five nodes: RU-1, RU-2, PL-1, DE-1, and SE-1. Each worker listens on `WG_IP:8787`. WireGuard remains the outer network boundary; mTLS verifies cryptographic identity within it.

Recommended topology:

```text
RU-1 <--> RU-2
  |        |
  +---+----+--> PL-1 <--> SE-1
      |
      +----> DE-1
```

For resilience when DE is blocked, add direct RU-1/RU-2 links to PL and SE, a RU-1-to-RU-2 link, and a PL-to-SE link. Listen ports in this documentation are examples; production values are kept in a private config.

## Leader election

1. Each worker gossips its term, leader, lease timestamp, Telegram offset, and Speedtest quota.
2. A direct leader heartbeat refreshes the lease. Followers do not refresh the lease from indirect gossip.
3. When the lease expires, a candidate advances the term and requests votes.
4. A node casts one vote per term. The vote is persisted to disk before the response is sent.
5. A candidate becomes leader after receiving 3 votes out of 5.
6. A higher term forces the old leader to stop handling commands and alerts.
7. A live, higher-priority node can initiate preemption and reclaim leadership.

`term` and `voted_for` are stored in `election.json`. The file and its parent directory are synced before atomic replacement so that a node cannot vote twice in the same term after a power failure.

## Commands and results

- The leader creates a command with `id`, `node`, `term`, and `kind`.
- The agent executes only commands for the current local term.
- The result is sent to all peers. Followers respond with `404`; the leader accepts it and acknowledges with `200`.
- The agent retries the result until it is acknowledged or a bounded deadline expires.
- Unknown, duplicate, and foreign commands are rejected.

## State data

| Data | Storage |
| --- | --- |
| Heartbeat | Memory of all workers |
| Gossip and lease | Memory, with a direct heartbeat every 2 seconds |
| Election term and vote | `election.json` in the state directory |
| Telegram offset | Replication with majority verification |
| Speedtest quota | Memory, gossip, and `election.json` |
| Latest Speedtest | Local JSON and heartbeat |

## Trust boundaries

- Public Telegram bot: read-only commands and authorized Speedtests only.
- WireGuard: network access is restricted to peers.
- mTLS API: private CA, source IP, and the fingerprint of the specific node are required.
- Outbound API: the URL comes from config, redirects are disabled, and the response body is capped.
- systemd: dedicated user, empty capability set, `ProtectSystem=strict`, and a 128 MB memory limit.

## Resources

The target for one worker is below 20 MiB RSS in steady state. `MemoryMax=128M` and `CPUQuota=50%` cap the worst case. TCP connections, HTTP requests, and Telegram tasks each have separate limits.
