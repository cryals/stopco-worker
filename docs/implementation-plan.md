# Stopco Worker — decentralized implementation plan

## 1. Unified worker and contracts

- [x] Initialize Cargo project and shared DTOs.
- [x] Add configuration loader and credential-file support.
- [ ] Add `worker` mode and per-node `priority`/`wg_ip` definitions.
- [ ] Add gossip DTO and peer runtime state.

## 2. mTLS full mesh

- [x] Private CA and unique client certificates.
- [ ] Issue a unique server certificate for every node with SAN = that node's WG IP.
- [ ] Every worker binds its own mTLS API.
- [ ] Agents trust the CA and verify each peer server certificate.
- [ ] Negative tests: missing/untrusted cert, wrong source IP, follower command rejection.

## 3. Replication and agent behavior

- [ ] Push heartbeats to all peer endpoints every 15 seconds.
- [ ] Poll commands from all peers every 5 seconds.
- [ ] Deduplicate command IDs and post results to all peers.
- [ ] Keep last Speedtest locally and include it in every heartbeat.

## 4. Leader election

- [ ] Gossip every 5 seconds with node key, priority, term and observed leader.
- [ ] Track peer liveness with a 15-second timeout.
- [ ] Elect the highest-priority alive node only with a reachable majority.
- [ ] Gate command serving, alerts, Telegram polling and nightly Speedtests on leadership.
- [ ] Reset alert state on leadership acquisition to avoid missed transitions.

## 5. Coordinator features on every worker

- [ ] Accept replicated heartbeats/results on every worker.
- [ ] Poll Xray Checker API on every worker.
- [ ] Run status formatting and health state machines everywhere.
- [ ] Telegram `/start`, `/ping`, `/status`, `/speedtest` only on leader.
- [ ] Nightly Speedtests at 00:00 Europe/Moscow only on leader.

## 6. Quality gates

- [ ] Unit tests for election, quorum, command dedupe, formatting and parsing.
- [ ] Integration tests for mTLS API, replication and leader transitions.
- [ ] Run fmt, check, test, clippy and cargo audit.

## 7. Packaging and deployment

- [ ] Unified hardened systemd unit and `worker` installer role.
- [ ] GitHub Actions release build for Linux x86_64.
- [ ] Deploy identical worker bundles to all five nodes.
- [ ] Verify all services, mTLS APIs, Telegram commands and forced Speedtest.
- [ ] Stop preferred leader, prove automatic failover and recovery.

## Stop condition

All five nodes run the same worker, replicate fresh state, and survive loss of any one node. The Telegram bot moves to another leader within 15 seconds, `/status` remains complete, and no duplicate alerts or Speedtests are produced.
