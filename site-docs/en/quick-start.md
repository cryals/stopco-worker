# Build and quick start

## Requirements

- Rust 1.88 or newer.
- Cargo and Git.
- A Linux toolchain with a linker for Linux x86_64 release builds.
- OpenSSL 3 and systemd for installation.
- WireGuard for the mesh network.
- The official Ookla CLI at `/usr/local/bin/speedtest` if Speedtests are required.

## Build

```bash
git clone https://github.com/cryals/stopco-worker.git
cd stopco-worker

cargo fmt --all -- --check
cargo check --all-targets --locked
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked --target x86_64-unknown-linux-gnu
```

The resulting binary is located here:

```text
target/x86_64-unknown-linux-gnu/release/stopco-worker
```

## Verify the release

Releases are published on [GitHub Releases](https://github.com/cryals/stopco-worker/releases). The binary and tarball each have a separate `.sig` file.

```bash
openssl pkeyutl -verify -pubin \
  -inkey deploy/release-signing.pub -rawin \
  -in stopco-worker -sigfile stopco-worker.sig
```

The installer performs this check itself. Do not install an unsigned binary.

## PKI

Create a private CA offline:

```bash
./deploy/generate-pki.sh /secure/path/stopco-pki
```

The script creates:

- `ca.pem` and `ca.key`;
- a client/server certificate and key for each node;
- a SAN containing the node's WireGuard IP;
- a client CN and DNS SAN containing the node key.

Keep `ca.key` offline. Only `ca.pem`, public certificates, and the release verification public key belong in Git.

## Configuration

Copy the example and replace the documentation values:

```bash
cp deploy/config.example.toml config.toml
```

For each node, set:

- its own `node_name`, `node_ip`, and `listen_addr`;
- the shared peer list and each peer's WireGuard IP;
- the SHA-256 fingerprint of each peer's DER client certificate;
- priority, tunnel labels, and service checks;
- `authorized_chat_ids`, `authorized_user_ids`, and `speedtest_daily_limit`;
- `[updates] enabled = true` for signed automatic updates.

Calculate the fingerprint with:

```bash
openssl x509 -in client-cert.pem -outform DER | sha256sum
```

## Installation

Prepare the credentials directory:

```text
credentials/
  ca.pem
  client-cert.pem
  client-key.pem
  server-cert.pem
  server-key.pem
  telegram-token
```

Run the installer:

```bash
sudo ./deploy/install.sh worker \
  ./stopco-worker ./config.toml ./credentials ./stopco-worker.sig
```

The installer creates the `stopco-worker` user, validates the unit, sets `0600` permissions, and restarts the service.

## First check

```bash
systemctl status stopco-worker
journalctl -u stopco-worker -f

curl --cacert credentials/ca.pem \
  --cert credentials/client-cert.pem \
  --key credentials/client-key.pem \
  https://10.200.0.1:8787/health
```

Expected response: `ok`. A request without a client certificate must fail with a TLS error.

Once the mesh is running, add another node with `stopco-worker node add`. The full procedure is in [Add a node](adding-node.md).
