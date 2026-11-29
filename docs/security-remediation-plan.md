# Security remediation plan — 2026-11-29

## P0 — remote abuse and host compromise

- [ ] Restrict forced `/speedtest` to configured authorized chat IDs.
- [ ] Add global/daily Speedtest quotas, bounded queue, immediate busy response and nightly reservation.
- [ ] Bound Telegram task admission and rate-limit state; do not advance offsets before admission.
- [ ] Run worker as an unprivileged user without Docker socket access.
- [ ] Replace Docker CLI health checks with process/TCP probes.

## P1 — cluster integrity

- [ ] Add monotonic terms and fencing to leader election, commands and results.
- [ ] Accept Telegram offsets only from the elected leader in a valid term.
- [ ] Bind client certificate identity to the configured node identity as well as source WG IP.
- [ ] Require an active matching command before accepting a Speedtest result.
- [ ] Validate result URL, metrics and timestamp; cap status output.
- [ ] Add internal API connection/concurrency and per-peer rate controls.

## P2 — supply chain and resilience

- [ ] Bound outbound HTTP/curl bodies and proxy counts.
- [ ] Redact Telegram tokens from transport errors.
- [ ] Replace unmaintained `chrono` with a maintained time crate.
- [ ] Disable unused `axum-server` default features to drop transitive `rustls-pemfile`.
- [ ] Add `deny.toml`, Dependabot and CI audit/deny gates.
- [ ] Scope GitHub token permissions and pin third-party actions.
- [ ] Sign release artifacts and verify signatures during installation.

## Verification

- [ ] Unit tests for authorization, quotas, backpressure, offset validation, result validation, term fencing and cert identity.
- [ ] Negative mTLS tests: missing/untrusted/wrong-node certificate.
- [ ] Live failover and leader-fencing tests.
- [ ] Deploy identical signed release to all five nodes.
- [ ] Confirm services, mTLS, Telegram commands, alerts and Speedtest.
