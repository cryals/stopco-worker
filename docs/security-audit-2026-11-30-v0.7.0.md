# Security audit: v0.7.0 observability and ARM64 release

Date: 30 November 2026

Scope: the v0.7.0 diff for Prometheus metrics, ARM64 release/update/install handling, JSON logs, OTLP tracing, and W3C trace propagation.

## Summary

One medium-severity defense-in-depth finding was identified and fixed in v0.7.1. No critical or high-severity finding remained in the reviewed paths.

## Findings

### MEDIUM: installer executed the candidate before validating its ELF architecture

Location: `deploy/install.sh`, candidate version block preceding the ELF header check.

Condition: the installer verified the Ed25519 signature, then ran `<candidate> --version` before checking the ELF class, byte order, and machine type.

Impact: a signed but incompatible or malformed candidate could be executed before the architecture rejection. The signature check still prevented unsigned code execution, so this is defense in depth rather than a signature bypass.

Fix in v0.7.1: architecture detection and ELF header validation now run before the first candidate execution. The existing signature and version checks remain in place.

Proof: shell syntax validation plus a temporary signed test candidate that was rejected without creating its execution marker.

## Controls reviewed

- Prometheus listener validation requires the local WireGuard IP, a non-zero port, and a port different from mTLS.
- `/metrics` has no authentication by design and is not exposed publicly; the WireGuard network is the trust boundary.
- Metric labels are bounded to configured node keys, service names, and tunnel labels; label values are escaped.
- Metrics do not expose node IPs, Speedtest URLs, Telegram chat IDs, credentials, request bodies, or full proxy configurations.
- OTLP endpoints reject credentials, query strings, fragments, paths, zero ports, and non-HTTP(S) schemes.
- Internal spans record method and node key only. Trace context is injected only into mesh requests, not Telegram, Proxy API, Ookla, GitHub, or Prometheus traffic.
- ARM64 updater assets are selected by compile-time architecture; the updater validates the ELF header before executing a downloaded candidate.
- Release CI builds both architectures on Ubuntu 22.04, validates ELF headers and glibc requirements, runs the ARM64 binary under QEMU, and signs raw binaries, tarballs, and `SHA256SUMS`.
- Existing mTLS identity checks, peer rate limits, Telegram token redaction, and signed-update rollback remain unchanged.

## Residual risks

- The OpenTelemetry Rust trace exporter is still marked beta upstream.
- HTTP OTLP is allowed for trusted private networks. Plain HTTP to a public collector would expose trace metadata and should not be used.
- `RUST_LOG=debug` increases telemetry volume and can enable lower-level HTTP diagnostics. Production should remain at `info`.
- The metrics endpoint intentionally has no mTLS. A firewall or routing change that exposes port 9090 outside WireGuard would invalidate its security model.

## Evidence

- v0.7.0 CI test job: `cargo fmt`, `cargo check`, 61 unit tests, 12 CLI tests, `cargo clippy -D warnings`, `cargo audit --deny warnings`, `cargo deny check advisories sources bans licenses`, and `mkdocs build --strict`.
- Server-side Linux gate repeated the Rust checks on DE-1.
- Benchmark raw data: `site-docs/assets/measurements/metrics-benchmark.json`.
