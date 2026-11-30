# Changelog

Все заметные изменения проекта. Формат основан на Keep a Changelog и Semantic Versioning.

## [0.4.0] - 2026-11-30

### Added

- `stopco-worker node add` issues node certificates, computes the client fingerprint, creates a join bundle and updates every local per-node config.
- `stopco-worker node sync` propagates edited node definitions while preserving local settings.
- Explicit `run` subcommand, `--help` and `--version`; legacy positional config invocation remains supported.
- Detailed RU and EN node-enrollment guides in MkDocs.
- Real-process CLI tests for enrollment, config sync, permissions and error handling.

### Security

- Enrollment refuses duplicate keys, WireGuard IPs, public IPs, priorities and existing output paths.
- Config writes are staged, synced and atomically replaced with rollback on failure.
- Enrollment is serialized with exclusive config/PKI locks and rejects incomplete per-node config sets.
- Private temporary files and join directories are created with restrictive permissions before secret bytes are written.
- The CA private key is never copied into a join bundle.

## [0.3.6] - 2026-11-30

### Fixed

- Direct leader heartbeats no longer reset a pending preemption timer on a higher-priority node.

### Added

- Regression test for priority-based preemption.

## [0.3.5] - 2026-11-30

### Fixed

- Any live node with a higher priority can now schedule leader preemption without depending on the preferred-candidate calculation.

### Added

- A log entry when leader preemption is scheduled.

## [0.3.4] - 2026-11-30

### Added

- Periodic election state diagnostics with alive count, leader, term, lease timestamp and eligibility delay.

## [0.3.3] - 2026-11-30

### Fixed

- Preferred leader candidates now receive a deterministic election head start with fallback for lower-priority candidates.
- Peer liveness timeout reduced from 15 to 12 seconds.
- Election logs now include vote grants and vote totals.

### Added

- Regression test for priority-based election backoff.

## [0.3.2] - 2026-11-30

### Added

- Bilingual RU/EN MkDocs Material documentation.
- GitHub Pages workflow and public repository metadata.
- Dependabot updates for Rust dependencies and GitHub Actions.
- Regression test for the internal API peer burst limit.

### Changed

- Internal API rate control now uses a bounded sliding window of 8 requests per second per node.
- `sha2`, `toml` and `tower-http` updated.
- `actions/checkout`, `Swatinem/rust-cache` and `softprops/action-gh-release` updated and pinned by commit SHA.
- Public examples use documentation IP ranges and placeholder chat IDs.

### Security

- Durable election state uses file and directory fsync.
- Speedtest quota is persisted and replicated across failover.
- Speedtest errors are bounded by UTF-8 bytes.
- Quota state rolls back when persistence fails.

## [0.3.1] - 2026-11-29

### Fixed

- Legitimate heartbeat, gossip and command bursts no longer collide with a 50 ms rate limit.
- Election heartbeats refresh the leader lease timestamp.
- Indirect gossip cannot extend a stale leader lease.
- Telegram queue overflow applies backoff.
- Speedtest results retry until leader acknowledgement.

## [0.3.0] - 2026-11-29

### Added

- Majority voting, durable terms and leader leases.
- Certificate-fingerprint plus WireGuard source-IP authorization.
- Authorized Speedtest chats and persistent daily quotas.
- Bounded Telegram queue, API concurrency limits and outbound body caps.
- Ed25519 release signing and installer verification.
- Unprivileged systemd units without Docker socket access.
- `deny.toml`, Dependabot and supply-chain CI gates.

### Changed

- Replaced `chrono` with `time`.
- Removed `axum-server` and transitive `rustls-pemfile`.
- Replaced Docker health checks with process, systemd and TCP probes.

## [0.2.5] - 2026-11-29

### Added

- Unified worker mode on RU-1, RU-2, PL-1, DE-1 and SE-1.
- mTLS full mesh, redundant WireGuard paths and leader failover.
- Telegram status, alerts and nightly Speedtests.

[Unreleased]: https://github.com/cryals/stopco-worker/compare/v0.4.0...HEAD
