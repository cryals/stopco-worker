# Stopco Worker — decentralized implementation plan

## 1. Unified worker and contracts

- [x] Initialize Cargo project and shared DTOs.
- [x] Add configuration loader and credential-file support.
- [x] Add `worker` mode and per-node `priority`/`wg_ip` definitions.
- [x] Add gossip DTO and peer runtime state.

## 2. mTLS full mesh

- [x] Private CA and unique client certificates.
- [x] Issue a unique server certificate for every node with SAN = that node's WG IP.
- [x] Every worker binds its own mTLS API.
- [x] Agents trust the CA and verify each peer server certificate.
- [x] Negative tests: missing/untrusted cert, wrong source IP, follower command rejection.

## 3. Replication and agent behavior

- [x] Push heartbeats to all peer endpoints every 15 seconds.
- [x] Poll commands from all peers every 5 seconds.
- [x] Deduplicate command IDs and post results to all peers.
- [x] Keep last Speedtest locally and include it in every heartbeat.

## 4. Leader election

- [x] Gossip every 5 seconds with node key, priority, term and observed leader.
- [x] Track peer liveness with a 12-second timeout.
- [x] Elect the highest-priority alive node only with a reachable majority.
- [x] Gate command serving, alerts, Telegram polling and nightly Speedtests on leadership.
- [x] Reset alert state on leadership acquisition to avoid missed transitions.
- [x] Release queued Speedtest permits on leader stepdown.
- [x] Avoid Telegram polling conflicts with short poll and leader grace period.

## 5. Coordinator features on every worker

- [x] Accept replicated heartbeats/results on every worker.
- [x] Poll Xray Checker API on every worker with bounded reqwest + curl fallback.
- [x] Run status formatting and health state machines everywhere.
- [x] Telegram `/start`, `/ping`, `/status`, `/speedtest` only on leader.
- [x] Nightly Speedtests at 00:00 Europe/Moscow only on leader.

## 6. Quality gates

- [x] Unit tests for majority voting, quorum, term/offset invariants, certificate/source binding, command/result validation, formatting and parsing.
- [x] Integration checks for mTLS API, replication and leader transitions.
- [x] Run fmt, check, 35 tests and clippy with warnings denied.
- [x] Run cargo audit and cargo-deny; no vulnerabilities or unmaintained warnings remain.

## 7. Packaging and deployment

- [x] Unified hardened systemd unit and `worker` installer role.
- [x] GitHub Actions release builds for Linux x86_64 and ARM64 with glibc 2.35 compatibility.
- [x] Add safe config defaults, a minimal config, actionable `check`, and plain-language RU/EN setup guides.
- [x] Deploy identical signed worker bundles to all five nodes.
- [x] Verify real GitHub auto-update, native signature/digest checks, atomic install, health, timer and no-op behavior.
- [x] Measure 11 minutes of CPU/RAM/I/O on all five nodes with five successful sequential Ookla Speedtests.
- [x] Verify all services, 25/25 mTLS paths and failover DE -> PL -> SE -> PL -> DE.
- [x] Add redundant WireGuard paths through SE and direct RU-1 <-> RU-2.
- [x] Verify controlled loss of DE, PL and SE: remaining four nodes retain connectivity and quorum.
- [x] Verify alert down/recovery transitions.
- [x] User-side `/status` confirmation and direct Ookla Speedtest on SE-1.
- [ ] Re-confirm forced Telegram `/speedtest SE-1` from an authorized user client.

## Stop condition

All five nodes run the same worker, replicate fresh state, and survive loss of any one node. The Telegram bot moves to another leader within about 30 seconds, `/status` remains complete, and no duplicate alerts or Speedtests are produced.
