# Node enrollment implementation plan

## 1. CLI contract

- [ ] Add `clap` and a thin command parser in `main.rs`.
- [ ] Preserve legacy positional config invocation and add `run`.
- [ ] Add `--help` and `--version`.

## 2. Enrollment domain

- [ ] Make config DTOs serializable and comparable where node definitions require equality.
- [ ] Add `enroll.rs` for node validation, atomic config writes and OpenSSL certificate issuance.
- [ ] Implement `node add` with PKI, configs-dir, node metadata, tunnels, token and join-bundle output.
- [ ] Implement `node sync` for propagating edited node definitions while preserving local settings.
- [ ] Refuse duplicate keys/IPs/fingerprints and non-empty output directories.

## 3. Tests

- [ ] Unit tests for validation, config propagation and atomic output behavior.
- [ ] Real-process tests for help/version, successful enrollment, sync and invalid arguments.
- [ ] Verify Unix permissions and that the CA private key is absent from bundles.

## 4. Documentation

- [ ] Add detailed RU and EN `adding-node` MkDocs pages.
- [ ] Update navigation, README quick references and changelog.
- [ ] Document WireGuard setup, restart order, verification, rollback and troubleshooting.

## 5. Release and verification

- [ ] Run fmt, check, tests, clippy, audit, cargo-deny and strict MkDocs build.
- [ ] Publish signed `v0.4.0`.
- [ ] Deploy the identical binary to all five nodes and verify service/mTLS health.
- [ ] Confirm GitHub Pages publishes the new guide.
