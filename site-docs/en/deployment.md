# Deployment

The reference mesh contains five nodes, but the config supports other sizes. Quorum is calculated as `floor(total / 2) + 1`. Five nodes require three votes.

## Network layer

1. Configure WireGuard on every node.
2. Assign each node a unique `/32` in `AllowedIPs`.
3. Open `8787` only to WireGuard peers.
4. Do not publish the listener on `0.0.0.0`.
5. Add redundant links through PL and SE if DE may be blocked by the operator's network.

A public `IP:8787` listener is not required. The listener should look like this:

```text
LISTEN 10.200.0.1:8787
```

## systemd

The `deploy/stopco-worker-worker.service` unit includes:

- `User=stopco-worker` and `Group=stopco-worker`;
- empty `CapabilityBoundingSet` and `AmbientCapabilities`;
- `NoNewPrivileges=true`;
- `ProtectSystem=strict`, `ProtectHome=true`, and `PrivateTmp=true`;
- `RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6`;
- `SystemCallFilter=@system-service`;
- `TasksMax=96`, `MemoryMax=128M`, and `CPUQuota=50%`.

Credentials are loaded through `LoadCredential`. Config and credentials are owned by `stopco-worker` and have `0600` permissions.

## Host requirements

- Linux x86-64 or ARM64 with glibc 2.35 or newer and systemd;
- root access for installation;
- OpenSSL 3 and curl;
- a WireGuard `/32` for the node;
- outbound HTTPS to GitHub, Telegram, and the Xray Checker API;
- synchronized clocks, preferably through chrony or systemd-timesyncd.

## Step-by-step installation

1. Download the binary, signature, and release sources:

   ```bash
   case "$(uname -m)" in
     x86_64|amd64) asset=stopco-worker ;;
     aarch64|arm64) asset=stopco-worker-aarch64-unknown-linux-gnu ;;
     *) echo "Unsupported architecture: $(uname -m)" >&2; exit 1 ;;
   esac
   curl -fLo stopco-worker "https://github.com/cryals/stopco-worker/releases/latest/download/${asset}"
   curl -fLo stopco-worker.sig "https://github.com/cryals/stopco-worker/releases/latest/download/${asset}.sig"
   git clone https://github.com/cryals/stopco-worker.git
   cd stopco-worker
   git checkout "$(git describe --tags --abbrev=0)"
   ```

2. Verify the signature:

   ```bash
   openssl pkeyutl -verify -pubin -inkey deploy/release-signing.pub -rawin \
     -in stopco-worker -sigfile stopco-worker.sig
   ```

3. Prepare `config.toml` from `deploy/config.example.toml`. Fill in the node key/IP, WireGuard IP, certificate fingerprints, chat/user IDs, and `public_api_url`. Keep automatic updates enabled with:

   ```toml
   [updates]
   enabled = true
   ```

4. Prepare the credentials directory with `ca.pem`, `client-cert.pem`, `client-key.pem`, `server-cert.pem`, `server-key.pem`, and `telegram-token`. Private keys and the token must be `0600`.

5. Run the installer:

   ```bash
   sudo ./deploy/install.sh worker \
     ./stopco-worker ./config.toml ./credentials ./stopco-worker.sig
   ```

6. The installer detects x86-64 or ARM64 from `uname -m`, verifies the signature, version, and matching ELF machine, preserves the previous binary/config/unit, installs the worker, update service, and timer, then restarts and checks both `systemctl is-active` and mTLS `/health`. It rolls back on failure. The updater selects the release asset for the same architecture and validates the ELF header before executing the candidate.

7. Verify the timer and service:

   ```bash
   systemctl list-timers stopco-worker-update.timer
   systemctl status stopco-worker --no-pager
   journalctl -u stopco-worker -n 50 --no-pager
   ```

8. Repeat on the remaining nodes. For a gossip/commands protocol upgrade, stop all workers first, update them, and start them together. Do not mix incompatible versions.

## Disable automatic updates

```toml
[updates]
enabled = false
```

```bash
sudo systemctl restart stopco-worker
```

The timer may remain enabled: the oneshot service reads the config and exits without network access or system changes.

## Rollback

The installer and updater keep `/usr/local/bin/stopco-worker.previous`. For a manual rollback:

```bash
sudo systemctl stop stopco-worker
sudo install -m 0755 /usr/local/bin/stopco-worker.previous /usr/local/bin/stopco-worker
sudo systemctl start stopco-worker
systemctl is-active stopco-worker
```

Election state can be retained.

## Mesh verification

```bash
# On each node
systemctl is-active stopco-worker
systemctl is-enabled stopco-worker
sha256sum /usr/local/bin/stopco-worker
ss -ltnp | grep ':8787'

# From each node to every target
curl --cacert ca.pem --cert client-cert.pem --key client-key.pem \
  https://10.200.0.3:8787/health
```

To verify the identity boundary, also send an ingest request:

- own certificate and own `node`: `200`;
- another node's certificate with the source node's own IP: `403`;
- own certificate with another node's `node`: `403`;
- no certificate or an untrusted certificate: TLS error.

## Failover check

Stop the leader, wait for a new `became leader` event, then start the old node. The higher-priority node should reclaim leadership through preemption. After the test, all services should be active and enabled.
