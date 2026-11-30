# Node enrollment implementation plan

## 1. CLI contract

- [x] Add `clap` and a thin command parser in `main.rs`.
- [x] Preserve legacy positional config invocation and add `run`.
- [x] Add `--help` and `--version`.

## 2. Enrollment domain

- [x] Make config DTOs serializable and comparable where node definitions require equality.
- [x] Add `enroll.rs` for node validation, atomic config writes and OpenSSL certificate issuance.
- [x] Implement `node add` with PKI, configs-dir, node metadata, tunnels, token and join-bundle output.
- [x] Implement `node sync` for propagating edited node definitions while preserving local settings.
- [x] Refuse duplicate keys/IPs/fingerprints and non-empty output directories.

## 3. Tests

- [x] Unit tests for validation, config propagation and atomic output behavior.
- [x] Real-process tests for help/version, successful enrollment, sync and invalid arguments.
- [x] Verify Unix permissions and that the CA private key is absent from bundles.

## 4. Documentation

- [x] Add detailed RU and EN `adding-node` MkDocs pages.
- [x] Update navigation, README quick references and changelog.
- [x] Document WireGuard setup, restart order, verification, rollback and troubleshooting.

## 5. Release and verification

- [x] Run fmt, check, 35 tests, clippy, audit, cargo-deny and strict MkDocs build.
- [x] Publish signed `v0.4.0`.
- [x] Deploy the identical binary to all five nodes and verify service/mTLS health.
- [x] Confirm GitHub Pages publishes the new RU/EN guide.
