# Changelog

Все заметные изменения проекта. Формат основан на Keep a Changelog и Semantic Versioning.

## [0.7.8] - 2026-12-03

### Changed

- `/status` now shows `WG-TUNNELS` with peer reachability from the node's own WG mesh, plus a separate `XRAY-CHECKER` line with proxy check results. Unknown checker states are omitted instead of printing `❓`.

## [0.7.7] - 2026-12-03

### Fixed

- Telegram offset advances past stale commands. Filtering old messages without acknowledging them left the poll loop stuck on the oldest queued update, so fresh `/status` commands were never read.

## [0.7.6] - 2026-12-03

### Fixed

- Leadership is restored on every gossip message once a quorum of peers agrees, not only on the first gossip after a restart. A restarted leader could otherwise keep `inner.leader` set while Telegram polling stayed stopped.

## [0.7.5] - 2026-12-03

### Fixed

- Restoring a restarted node's leadership from peer gossip now also sets the leader flag, so Telegram command polling starts again. Previously the node considered itself leader but never polled `/status` and other commands.
- Telegram offset restarts at 0 when leadership is acquired; commands queued while no leader was polling are ignored by message date instead of being skipped by a stale offset.

## [0.7.4] - 2026-12-03

### Fixed

- Removed the per-change "incident updated" alert. Flapping tunnel checks now reconcile silently; the leader sends one down alert per incident, one reminder every 30 minutes, and one recovery when the incident closes.

## [0.7.3] - 2026-12-03

### Fixed

- Signed updates install the worker binary with mode `0755` even under the updater's `UMask=0077`, so the unprivileged `stopco-worker` service can start after an update. The 0.7.2 updater left the binary at `0700` and broke the service on the first node that tried it.
- Proxy API unavailability reminders are now spaced 30 minutes apart instead of repeating every five minutes.
- A recovery suppressed by the five-minute throttle no longer removes its checks from the incident: the pending update is emitted when the throttle lifts instead of being lost.
- Speedtest failure reasons ignore lines that become empty after control characters are stripped.

## [0.7.2] - 2026-12-03

### Fixed

- Recovery alerts are sent only for checks whose down alert was actually delivered, so a throttled or never-announced outage can no longer produce a stream of "recovered" messages.
- `unknown` tunnel state no longer resolves an incident: an unavailable or stale Proxy API keeps the announced check open.
- Tunnel alerting is symmetric: two consecutive `up` samples are now required to clear an incident, matching the two `down` samples required to open one.
- Identical states no longer repeat "recovered" or "incident updated" messages, and the `still down` reminder fires once per 30 minutes instead of every five.
- Nightly Speedtest failures are condensed to one line and about 200 characters per node, and the summary fits one Telegram message instead of pasting raw multi-line librespeed stderr.

## [0.6.2] - 2026-11-30

### Fixed

- Local worker heartbeats are now posted to the local coordinator, so the leader sees its own CPU, RAM, disk, remnanode, front-proxy, and Speedtest state.
- Single-node worker mode now receives local heartbeats instead of having no heartbeat target.

## [0.6.1] - 2026-11-30

### Security

- Config errors escape terminal control characters before being printed.
- User-facing node labels, tunnel values, and service targets reject control characters.
- HTTPS URLs reject port 0.
- Setup guides create the Telegram token file with mode `0600` before pasting the token, avoiding shell-history exposure.

## [0.6.0] - 2026-11-30

### Added

- Safe config defaults for local network values, intervals, Speedtests, updates, node labels, tunnels, and service checks.
- Minimal single-node config at `deploy/config.minimal.toml` and a fully commented `deploy/config.example.toml`.
- `stopco-worker check --config` with actionable validation and `--print-listen-addr` for installers.
- Plain-language RU/EN simple-setup guides and release-first quick starts.

### Changed

- Installer validates the candidate config before changing the system and uses the effective derived listen address for health checks.
- Config validation rejects unsafe node keys, URL credentials, zero ports, invalid Telegram IDs, and stale thresholds below the heartbeat interval.

## [0.7.1] - 2026-11-30

### Security

- Installer validates the candidate ELF architecture before executing `--version` or `check`.

### Fixed

- Audit documentation records the v0.7.0 installer finding and its v0.7.1 regression proof.

## [0.7.0] - 2026-11-30

### Added

- Optional Prometheus `/metrics` endpoint in `worker` and `coordinator` modes, bound only to the local WireGuard IP.
- Bounded mesh, service, tunnel, system, election, Proxy API, and Speedtest metrics with RU/EN documentation.
- RU/EN performance guide with an 11-minute five-node CPU/RAM/I/O sample, sequential Ookla Speedtests, raw CSV data, and charts.
- Reproducible Linux benchmark comparing the custom metrics handler with `metrics-exporter-prometheus`.
- Native ARM64 release binaries, signed tarballs, architecture-aware installer validation, and architecture-aware automatic updates.
- Optional JSON logs and OTLP/gRPC trace export with W3C `traceparent` propagation across internal mesh requests.

### Fixed

- Installer validates Linux x86-64 ELF with standard `od`, removing the optional `readelf` dependency.
- Resource sampler resolves the systemd cgroup through `/proc/<MainPID>/cgroup`.

## [0.5.5] - 2026-11-30

### Fixed

- Downloaded update candidates are made executable before version validation and installation.

## [0.5.4] - 2026-11-30

### Fixed

- Native Ed25519 verification now extracts the raw 32-byte key from the validated SPKI wrapper before calling `ring`.

## [0.5.3] - 2026-11-30

### Fixed

- Updater now verifies the GitHub-provided SHA-256 digest of every release asset before signature verification.
- Updater verifies Ed25519 signatures natively with `ring`, avoiding OpenSSL subprocess behavior in the multi-threaded runtime.
- Updater can replace a missing, corrupted, or incompatible installed binary when the current version cannot be executed.

## [0.5.2] - 2026-11-30

### Fixed

- Release binaries are built on Ubuntu 22.04 and require no glibc newer than 2.35, matching DE-1 and SE-1.
- Release validation rejects binaries linked against glibc 2.36 or newer.
- Updater signature verification logs the exact public-key, binary, and signature paths before invoking OpenSSL.

## [0.5.1] - 2026-11-30

### Fixed

- Updater now sends a Telegram failure message for download, signature, validation, and installation errors, not only post-install health failures.
- Updater logs scheduled checks, installed versions, no-op checks, and completion through systemd journal.
- Installer rollback now handles first installation correctly when no previous binary, config, or unit exists.

## [0.5.0] - 2026-11-30

### Added

- Signed GitHub auto-update command and root systemd timer at 05:00 Europe/Moscow with deterministic per-node jitter.
- `[updates] enabled` configuration switch; disabled updates are a network-free no-op.
- Atomic update installation, previous-binary preservation, mTLS health check, automatic rollback, and Telegram result messages.
- Aggregated per-node incident/recovery alerts, 30-minute reminders, Proxy API incidents, and nightly Speedtest failure summaries.
- Telegram global/per-chat rate limiting, bounded command state, and `retry_after` handling.
- Dependency-free systemd cgroup resource sampler and RU/EN measurement instructions.

### Security

- `/status` and `/speedtest` now require both an authorized chat and user.
- Far-future election terms are rejected; Speedtest quota reports are accepted only from direct leader gossip.
- Pre-auth TLS handshakes are limited per WireGuard source IP.
- Disk metrics use a bounded timeout and failed metrics no longer stop heartbeats.
- Installer validates signature, version, and x86-64 ELF, preserves backups, and rolls back on failure.
- Enrollment rejects symlinked PKI paths and group/world-accessible CA private keys.
- GitHub Actions are restricted to pinned workflows; secret scanning, push protection, Dependabot security updates, and branch protection are enabled.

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

[Unreleased]: https://github.com/cryals/stopco-worker/compare/v0.7.1...HEAD
