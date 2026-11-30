# Development and releases

## Local development

```bash
git clone https://github.com/cryals/stopco-worker.git
cd stopco-worker

cargo fmt --all -- --check
cargo check --all-targets --locked
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
cargo audit --deny warnings
cargo deny check advisories sources bans licenses
```

MSRV: Rust 1.88. Primary CI uses pinned Rust 1.100.0.

## Documentation

The site is built with MkDocs Material. Dependencies are pinned in `requirements-docs.txt`.

```bash
python -m pip install -r requirements-docs.txt
mkdocs serve
mkdocs build --strict --site-dir site
```

Local address: `http://127.0.0.1:8000`.

Sources are in `site-docs/ru` and `site-docs/en`. Both language versions must have the same structure and technical facts.

## Structure

```text
src/
  agent.rs          Local checks and Speedtest execution
  coordinator.rs    Mesh API, election, Telegram, and quotas
  config.rs         TOML validation
  format.rs         Telegram status rendering
  metrics.rs        Linux metrics collection
  models.rs         Wire contracts and validation
  services.rs       Process, systemd, and TCP checks
  speedtest.rs      Ookla CLI adapter
  telegram.rs       Bounded Telegram transport
  telemetry.rs      JSON logs, OTLP export, and W3C propagation
  tls.rs            mTLS client/server identity

deploy/             PKI generator, installer, and systemd units
site-docs/          Bilingual MkDocs source
```

## Pull request

1. Open an issue for a substantial change.
2. Keep the diff minimal and place it in the existing layer.
3. Add a regression test for new behavior.
4. Update the documentation and changelog.
5. Run all gates locally.
6. Do not add tokens, private keys, or production config.

Learn more: [CONTRIBUTING.md](https://github.com/cryals/stopco-worker/blob/main/CONTRIBUTING.md).

## Release

1. Update `version` in `Cargo.toml`.
2. Update `CHANGELOG.md`.
3. Run the gates and update the documentation.
4. Create an annotated tag `vX.Y.Z`.
5. Pushing the tag triggers the test and release jobs.
6. Verify the binary and tarball signatures.
7. Deploy the same hash on every node.

The release job builds `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu` on Ubuntu 22.04. It validates both ELF headers, runs both binaries through the native CPU or QEMU, checks the glibc ceiling, and signs each raw binary, tarball, and `SHA256SUMS`. The existing `stopco-worker` and `stopco-worker.sig` assets remain the x86-64 update path. ARM64 uses `stopco-worker-aarch64-unknown-linux-gnu` and its `.sig`; the updater selects them automatically.

```bash
git tag -a v0.3.2 -m "stopco-worker v0.3.2"
git push origin v0.3.2
```

The release job obtains `RELEASE_SIGNING_KEY` from GitHub Secrets. The private key is not stored in the repository or printed to logs.

## License

The code is distributed under the MIT license. See [LICENSE](https://github.com/cryals/stopco-worker/blob/main/LICENSE).
