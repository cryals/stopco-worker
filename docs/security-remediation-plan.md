# Security remediation plan — 2026-11-29

Status: code remediation complete; release and five-node verification pending.

## P0 — remote abuse and host compromise

- [x] Restrict forced `/speedtest` to configured authorized chat IDs.
- [x] Add global/daily Speedtest quotas with atomic admission and restart/failover persistence, bounded queue, immediate busy response and nightly priority.
- [x] Bound Telegram task admission and rate-limit state; do not advance offsets before admission.
- [x] Run worker as an unprivileged user without Docker socket access.
- [x] Replace Docker CLI health checks with process/TCP probes.

## P1 — cluster integrity

- [x] Add fsynced, persisted monotonic terms, majority voting and timestamped leader leases.
- [x] Fence commands/results by term; unified workers reject stale local terms and retry results until leader acknowledgement.
- [x] Accept Telegram offsets only through a replicated majority leader offset.
- [x] Bind client certificate identity to the configured node identity as well as source WG IP.
- [x] Require an active matching command before accepting a Speedtest result.
- [x] Validate result URL, metrics and timestamp; validate heartbeat identity/metrics; cap status output.
- [x] Add internal API connection/concurrency and per-peer rate controls.

## P2 — supply chain and resilience

- [x] Bound outbound HTTP/curl bodies and proxy counts.
- [x] Redact Telegram tokens from transport errors.
- [x] Replace unmaintained `chrono` with maintained `time`.
- [x] Remove `axum-server` and transitive `rustls-pemfile`; use a ring-only rustls stack.
- [x] Add `deny.toml`, Dependabot and CI audit/deny gates.
- [x] Scope GitHub token permissions and pin third-party actions/toolchain.
- [x] Sign release binary/tarball and verify the binary signature during installation.

## Verification

- [x] Unit tests for certificate/source binding, offset majority, result validation, config exposure and token redaction.
- [x] `cargo fmt`, `check`, `test` (23 tests), `clippy -D warnings`.
- [x] `cargo audit --deny warnings`: no vulnerabilities or unmaintained warnings.
- [x] `cargo deny check advisories sources bans licenses`: policy passes; duplicate-version warnings remain for transitive `base64`, `syn` and Windows-only `windows-sys`.
- [x] Negative live mTLS tests: missing/untrusted/wrong-node certificate.
- [x] Live failover and leader-fencing tests: DE -> PL -> SE -> PL -> DE.
- [x] Deploy identical signed `v0.3.6` release to all five nodes.
- [x] Confirm services, 25/25 mTLS paths, Telegram alerts and direct SE-1 Speedtest.
- [ ] Re-confirm forced Telegram `/speedtest SE-1` from an authorized user client.
