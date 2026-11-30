# Quick start

The clearest path with explanations is [Simple setup](simple-setup.md). This page is short: commands only, for an experienced user.

## 1. Download the release

```bash
VERSION=v0.7.0
case "$(uname -m)" in
  x86_64|amd64) asset=stopco-worker ;;
  aarch64|arm64) asset=stopco-worker-aarch64-unknown-linux-gnu ;;
  *) echo "Unsupported architecture: $(uname -m)" >&2; exit 1 ;;
esac
curl -fLo stopco-worker "https://github.com/cryals/stopco-worker/releases/download/${VERSION}/${asset}"
curl -fLo stopco-worker.sig "https://github.com/cryals/stopco-worker/releases/download/${VERSION}/${asset}.sig"
chmod +x stopco-worker

git clone https://github.com/cryals/stopco-worker.git
cd stopco-worker
git checkout "$VERSION"
cd ..
```

Verify the signature:

```bash
openssl pkeyutl -verify -pubin \
  -inkey stopco-worker/deploy/release-signing.pub -rawin \
  -in stopco-worker -sigfile stopco-worker.sig
```

## 2. Create PKI

```bash
./stopco-worker/deploy/generate-pki.sh /root/stopco-pki
```

Keep `ca.key` offline. Only public certificates and the release verification public key belong in Git.

## 3. Fill in the config

For the first node:

```bash
cp stopco-worker/deploy/config.minimal.toml config.toml
nano config.toml
```

Replace the example IPs, Telegram IDs, and fingerprint. Calculate the fingerprint with:

```bash
openssl x509 -in /root/stopco-pki/clients/HOME-1/client-cert.pem \
  -outform DER | sha256sum
```

The commented full example is `deploy/config.example.toml`.

## 4. Check the config

```bash
./stopco-worker check --config config.toml
```

The command does not start the service. It validates fields, derives defaults, and prints an actionable error when something is wrong.

## 5. Install

Prepare `credentials/HOME-1` using [Simple setup](simple-setup.md#step-8-prepare-credentials), then:

```bash
sudo ./stopco-worker/deploy/install.sh worker \
  ./stopco-worker ./config.toml ./credentials/HOME-1 ./stopco-worker.sig
```

The installer validates the binary and config before changing the system, creates the user, sets `0600`, and starts the service and update timer.

## 6. Check the service

```bash
systemctl status stopco-worker --no-pager
systemctl list-timers stopco-worker-update.timer --no-pager
journalctl -u stopco-worker -n 30 --no-pager
```

Expected lines:

```text
starting coordinator
coordinator mTLS API listening
proxy API refreshed
```

## Build from source

This is optional. Releases already contain a ready binary.

You need Rust 1.88+, Cargo, Git, and a Linux toolchain with a linker for your target. Releases support x86_64 and ARM64.

```bash
cargo fmt --all -- --check
cargo check --all-targets --locked
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked --target x86_64-unknown-linux-gnu
```

Output:

```text
target/x86_64-unknown-linux-gnu/release/stopco-worker
```
