# Signed updates, aggregated alerts, and performance evidence

Date: 2026-11-30  
Target release: `v0.5.0`

## Goals

1. Update every node from signed GitHub releases at 05:00 Europe/Moscow without giving the running worker privileges.
2. Allow automatic updates to be disabled in the existing TOML configuration.
3. Replace per-check Telegram messages with useful per-node incident summaries, recovery messages, bounded reminders, and transport rate limiting.
4. Measure the real resource cost of the worker over at least ten minutes, including forced Speedtests.
5. Publish repeatable RU/EN installation, update, alert, measurement, and rollback documentation with real evidence.

## Approved architecture

### Signed updater

- Add `stopco-worker update --config /etc/stopco-worker/config.toml`.
- Install a root-owned systemd service and persistent timer. The timer fires at `05:00 Europe/Moscow`; the updater applies a deterministic 0-14 minute per-node jitter.
- Add `[updates] enabled = true` to the existing configuration. When false, the updater exits successfully without network access or service changes.
- The updater accepts only stable, non-draft, non-prerelease GitHub releases for `cryals/stopco-worker` and the existing `x86_64-unknown-linux-gnu` target.
- Download the binary and detached Ed25519 signature over HTTPS with strict size limits and redirects restricted to GitHub's API, release, and asset CDN hosts. Verify the GitHub-provided SHA-256 digest of each asset, then verify the signature natively with `ring` and the pinned `deploy/release-signing.pub` key before installation.
- Build Linux x86_64 releases on Ubuntu 22.04 and reject binaries requiring glibc newer than 2.35.
- Validate the candidate with `--version`, compare semantic versions, preserve the previous binary, replace atomically, restart `stopco-worker.service`, and require a healthy service plus successful mTLS `/health` before success.
- On any failure, restore the previous binary, restart the service, and report the rollback result. Never install an unsigned or older binary.
- Send one concise post-update success/failure Telegram message per node. Jitter prevents simultaneous restarts and message bursts.

### Alerts

- Only the elected leader sends alerts and polls Telegram, preserving the current single-writer model.
- Aggregate transitions by node. A dead worker suppresses derived remnanode/front-proxy messages until heartbeats resume.
- Send one incident summary, one recovery summary, and at most one reminder every 30 minutes for an unresolved incident.
- Add a proxy-API incident after repeated failed refreshes and a single aggregated nightly Speedtest failure summary.
- Limit Telegram transport globally to one send per second and per chat to 20 messages per minute. Respect Telegram `retry_after` on HTTP 429.
- Keep existing command authorization, Speedtest quotas, and per-chat command cooldowns.

### Measurement

- Add a dependency-free Linux shell sampler for the systemd cgroup. It records CPU time, one-core and host CPU percentages, current/peak memory, tasks, and process I/O every five seconds.
- Current production `worker` mode runs the agent and coordinator as tasks in one process, so cgroup CPU is the combined cost. Legacy separate `agent`/`coordinator` deployments remain independently measurable.
- Run a 10-12 minute production sample on all five nodes. Trigger forced Speedtests sequentially through the leader so the measurement includes orchestration and Ookla subprocess cost.
- Publish raw methodology, timestamps, per-node results, cgroup limits, and observed peaks. Do not infer process-only network bytes from namespace-wide counters.

### Documentation and screenshots

- Extend the standard MkDocs Material RU/EN configuration, deployment, operations, and quick-start pages.
- Document exact installation, timer behavior, disable/rollback commands, alert semantics, anti-spam limits, and the measurement command.
- Add real measurement charts and a screenshot of the published documentation when browser capture is available. Do not present generated mockups as production screenshots.

## Security and failure invariants

- The long-running worker remains unprivileged with no write access to its binary or systemd units.
- The root updater executes only a root-owned binary and installs only signature-verified release assets.
- `ca.key`, credentials, tokens, and private keys never enter logs, release notes, documentation, or updater messages.
- Update failure must leave a verified previous binary running or clearly report that rollback also failed.
- Alert delivery failure must not crash health monitoring or block elections.
- Disabled updates must be a true no-op.
- Measurements and screenshots must not expose credentials, private addresses, or Telegram tokens.

## Verification

- Unit tests for semantic version ordering, release selection, jitter bounds, alert aggregation/reminders, and Telegram rate-state behavior.
- Real-process tests for disabled updates and CLI help/version behavior.
- `cargo fmt --check`, `cargo check --all-targets --locked`, `cargo test --all-targets --locked`, and `cargo clippy --all-targets --locked -- -D warnings`.
- `cargo audit --deny warnings`, `cargo deny check advisories sources bans licenses`, and `mkdocs build --strict`.
- Static systemd unit verification on a Linux target; live timer and rollback checks on production nodes.
- Signed `v0.5.0` release verification, identical binary hashes on all five nodes, 25/25 mTLS, no internal 403s, failover, Telegram alerts, and the resource sample.
- Docker is not used on this Windows workstation.
