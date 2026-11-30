# Adding a new node

A new node is added in two stages. First, the operator issues certificates offline and updates the local configs. Then, they configure WireGuard, install the worker, and restart the mesh. The CLI does not connect over SSH or modify production hosts automatically.

## Prerequisites

- A signed `stopco-worker` version `0.4.0` or later on the operator's workstation.
- OpenSSL 3 in `PATH`.
- An existing offline PKI directory containing `ca.pem` and `ca.key`.
- A local directory containing one TOML config for each current node.
- SSH access to the new node and the existing nodes.
- WireGuard on all nodes.
- A Telegram token file for the new node. You can copy it from the operator's protected storage.

The CA private key must remain on the offline workstation. It must not be included in the join bundle or Git.

## 1. Prepare the config directory

Create a protected local directory:

```bash
mkdir -p "$HOME/stopco-mesh/configs"
chmod 700 "$HOME/stopco-mesh" "$HOME/stopco-mesh/configs"
```

Copy the current config from each node. The filename must match the node key:

```bash
scp root@RU1_PUBLIC_IP:/etc/stopco-worker/config.toml \
  "$HOME/stopco-mesh/configs/RU-1.toml"
scp root@RU2_PUBLIC_IP:/etc/stopco-worker/config.toml \
  "$HOME/stopco-mesh/configs/RU-2.toml"
scp root@PL1_PUBLIC_IP:/etc/stopco-worker/config.toml \
  "$HOME/stopco-mesh/configs/PL-1.toml"
scp root@DE1_PUBLIC_IP:/etc/stopco-worker/config.toml \
  "$HOME/stopco-mesh/configs/DE-1.toml"
scp root@SE1_PUBLIC_IP:/etc/stopco-worker/config.toml \
  "$HOME/stopco-mesh/configs/SE-1.toml"
chmod 600 "$HOME/stopco-mesh/configs/"*.toml
```

Create a backup before enrollment:

```bash
BACKUP="$HOME/stopco-mesh/configs.backup-$(date +%Y%m%d%H%M%S)"
cp -a "$HOME/stopco-mesh/configs" "$BACKUP"
echo "$BACKUP"
```

All files must contain the same `[[nodes]]` list. The local `node_name`, `node_ip`, and `listen_addr` fields differ. Each filename must match its `node_name`, and the file set must cover every node key. If the set is incomplete or the configs differ, `node add` stops before modifying any files.

## 2. Choose the node parameters

| Parameter | Example | Rule |
| --- | --- | --- |
| `key` | `RU-3` | Unique ASCII letters, digits, `-`, or `_`; length 2-32 |
| `name` | `SPB-3` | Display name, 1-64 characters |
| `public_ip` | `203.0.113.16` | Unique IPv4 address for `/status` |
| `wg_ip` | `10.8.0.8` | Unique WireGuard IPv4 address for the new node |
| `priority` | `60` | Unique integer from 0-255; a lower value means higher priority |
| `flag` | `🇷🇺` | Flag for Telegram status |
| `front_proxy_label` | `NGINX` | Front proxy label |
| `tunnel` | `XHTTP=SPB3-XHTTP` | Repeatable `LABEL=PROXY_SUBSTRING` option |

With six nodes, quorum becomes `4 of 6`. Account for this when planning for failures.

## 3. Issue the node with one command

```bash
./stopco-worker node add \
  --pki-dir "$HOME/stopco-pki" \
  --configs-dir "$HOME/stopco-mesh/configs" \
  --key RU-3 \
  --name SPB-3 \
  --public-ip 203.0.113.16 \
  --wg-ip 10.8.0.8 \
  --priority 60 \
  --flag 🇷🇺 \
  --front-proxy-label NGINX \
  --tunnel 'XHTTP=SPB3-XHTTP' \
  --tunnel 'HY2=SPB3-HY2' \
  --telegram-token-file "$HOME/secure/telegram-token" \
  --output-dir "$HOME/stopco-mesh/join-RU-3"
```

The command prints three lines:

```text
config: .../configs/RU-3.toml
bundle: .../join-RU-3
fingerprint: <64 hex characters>
```

### What is created

In `configs-dir`:

- an updated TOML file for each existing node;
- a new `RU-3.toml` containing the new node's local settings.

In the join bundle:

```text
join-RU-3/
  config.toml
  node.json
  README.md
  credentials/
    ca.pem
    client-cert.pem
    client-key.pem
    server-cert.pem
    server-key.pem
    telegram-token
```

On Unix, private keys, the token, and configs receive mode `0600`. Public certificates receive mode `0644`.

The CLI also creates `pki/clients/RU-3/` with client and server certificates. The certificates are valid for 825 days. The client certificate receives the CN and DNS SAN `RU-3.stopco-worker.internal`; the server certificate receives the IP SAN `10.8.0.8`.

## 4. Adjust tunnels and services if needed

Edit the generated config:

```bash
${EDITOR:-vi} "$HOME/stopco-mesh/configs/RU-3.toml"
```

For example:

```toml
[[nodes]]
name = "SPB-3"
key = "RU-3"
ip = "203.0.113.16"
wg_ip = "10.8.0.8"
client_cert_sha256 = "<fingerprint from node add>"
priority = 60
flag = "🇷🇺"
front_proxy_label = "NGINX"
tunnels = [
  { label = "XHTTP", proxy_contains = "SPB3-XHTTP" },
  { label = "HY2", proxy_contains = "SPB3-HY2" },
]
services = { remnanode = { kind = "process", target = "rw-core" }, front_proxy = { kind = "tcp", target = "127.0.0.1:443" } }
```

After editing, synchronize the node list across all configs:

```bash
./stopco-worker node sync \
  --source "$HOME/stopco-mesh/configs/RU-3.toml" \
  --configs-dir "$HOME/stopco-mesh/configs"
```

`node sync` changes only `nodes`. Each node's local `node_name`, `node_ip`, `listen_addr`, state directory, and other settings are preserved.

!!! warning "Configs after sync"

    The join bundle is created during `node add`. If you change the new node's parameters after `node sync`, copy the current `configs/RU-3.toml` into the join bundle before installation:

    ```bash
    cp "$HOME/stopco-mesh/configs/RU-3.toml" \
      "$HOME/stopco-mesh/join-RU-3/config.toml"
    chmod 600 "$HOME/stopco-mesh/join-RU-3/config.toml"
    ```

## 5. Configure WireGuard

### New node

Create a WireGuard key on the new node:

```bash
umask 077
wg genkey | tee /etc/wireguard/private.key | wg pubkey > /etc/wireguard/public.key
```

Add the address `10.8.0.8/32` to the interface configuration. Choose an unused `ListenPort`, such as `51831`. For each existing peer, add a `[Peer]` section containing its public key and allowed network.

Example of a new peer on an existing node:

```ini
[Peer]
# RU-3 public key
PublicKey = RU3_WIREGUARD_PUBLIC_KEY
AllowedIPs = 10.8.0.8/32
```

Run `wg set` without fully restarting the interface, or persist the configuration with `wg-quick`. Verify:

```bash
sudo wg show
ping -c 3 10.8.0.8
```

### Existing nodes

Add the new node as a peer on all existing hosts. For a full mesh, set `AllowedIPs = 10.8.0.8/32` in every peer config.

Open TCP `8787` only to WireGuard peers. A public `IP:8787` listener is not needed.

```bash
sudo iptables -I INPUT -i wg0 -p tcp --dport 8787 \
  -s 10.8.0.0/24 -j ACCEPT
```

Save the rule in the persistent firewall configuration.

## 6. Install the worker on the new node

Copy the following to the new node:

- the signed `stopco-worker` binary;
- `stopco-worker.sig`;
- `deploy/install.sh`;
- `deploy/stopco-worker-worker.service`;
- `deploy/release-signing.pub`;
- the contents of the join bundle.

Then run:

```bash
sudo ./deploy/install.sh worker \
  ./stopco-worker \
  ./join-RU-3/config.toml \
  ./join-RU-3/credentials \
  ./stopco-worker.sig
```

The installer verifies the signature, creates the `stopco-worker` user, sets `0600` permissions, validates the unit, and restarts the service.

Verify the new node:

```bash
systemctl is-active stopco-worker
systemctl is-enabled stopco-worker
ss -ltnp | grep ':8787'
sudo -u stopco-worker sha256sum /usr/local/bin/stopco-worker
```

The listener must use only `10.8.0.8:8787`.

## 7. Update and restart the mesh

To ensure all nodes see the same membership:

```bash
# On each existing node
sudo systemctl stop stopco-worker
```

Copy the updated configs to their respective nodes:

```bash
scp "$HOME/stopco-mesh/configs/RU-1.toml" \
  root@RU1_PUBLIC_IP:/etc/stopco-worker/config.toml
# Repeat for RU-2, PL-1, DE-1, and SE-1
```

On each node, restore ownership and permissions:

```bash
sudo chown stopco-worker:stopco-worker /etc/stopco-worker/config.toml
sudo chmod 600 /etc/stopco-worker/config.toml
```

Start all workers:

```bash
sudo systemctl start stopco-worker
```

Wait for a new leader term:

```bash
journalctl -u stopco-worker --since '10 minutes ago' --no-pager \
  | grep -E 'started election|became leader|stepped down'
```

## 8. Verify the mesh

### systemd and listener

On each node:

```bash
systemctl is-active stopco-worker
systemctl is-enabled stopco-worker
ss -ltnp | grep ':8787'
```

### mTLS matrix

From each node, check `/health` on every target. Use the node's own client certificate:

```bash
curl --cacert /etc/stopco-worker/credentials/ca.pem \
  --cert /etc/stopco-worker/credentials/client-cert.pem \
  --key /etc/stopco-worker/credentials/client-key.pem \
  https://10.8.0.8:8787/health
```

Expected response: `ok`. A request without a client certificate must fail with a TLS error.

### Telegram

From an allowed chat, as an authorized user, send:

```text
/status
```

The new node must appear in the list. Check the tunnels, services, and latest Speedtest. To force a test, run:

```text
/speedtest RU-3
```

### Quorum and failover

After adding the sixth node:

- total workers: `6`;
- quorum: `4`;
- losing three nodes simultaneously stops leader election;
- losing one node must not affect normal operation.

Stop the leader and wait for `became leader` on another node. Then start the old node and verify that the higher-priority node can reclaim leadership.

## Rollback

**1. Stop all workers.**

**2. Restore the configs from the backup created before enrollment:**

```bash
rm -rf "$HOME/stopco-mesh/configs"
cp -a "$BACKUP" "$HOME/stopco-mesh/configs"
```

**3. Copy the restored configs to every existing node.**

**4. Remove the new node's WireGuard peer from the existing hosts.**

**5. Stop and remove the worker on the new node.**

**6. Start the existing workers.**

**7. Verify the mTLS matrix and `/status`.**

The new node's certificate can be considered disabled once its `client_cert_sha256` has been removed from all configs. The current model has no separate CRL or OCSP.

## Troubleshooting

| Error | Cause | Solution |
| --- | --- | --- |
| `node key already exists` | The key already exists in the mesh | Choose a unique key |
| `WireGuard IP already exists` | The address is already in use | Choose an unused IP |
| `node priority already exists` | The priority is not unique | Choose an unused priority |
| `node definitions differ` | The configs differ | Synchronize the `[[nodes]]` list before adding the node |
| `incomplete per-node config set` | One or more local configs are missing | Add a `<node-key>.toml` file for every node |
| `must be IPv4` | An IPv6 address was supplied | Enrollment uses IPv4; choose an IPv4 address |
| `output directory already exists` | The join bundle has already been created | Use a new directory or remove the old one after verification |
| `node PKI directory already exists` | Certificates have already been issued | Do not overwrite the PKI; restore the bundle or issue certificates for a new key |
| `OpenSSL failed` | OpenSSL 3 is missing or the CA is corrupted | Check `openssl version`, `ca.pem`, and `ca.key` |
| `403 Forbidden` | The source IP or fingerprint does not match | Check the WireGuard source IP and `client_cert_sha256` |
| `no quorum` | Fewer than four nodes are alive | Restore connectivity and worker services |
| `credentials/telegram-token missing` | The token was not provided during enrollment | Add the file before installation |
| New node is not visible in `/status` | The configs are not synchronized | Run `node sync`, copy the configs, and restart the mesh |

## Command reference

```text
stopco-worker --help
stopco-worker --version
stopco-worker run /etc/stopco-worker/config.toml
stopco-worker node add --help
stopco-worker node add [options]
stopco-worker node sync --source FILE --configs-dir DIR
```

The legacy invocation with a positional path also works:

```bash
stopco-worker /etc/stopco-worker/config.toml
```

## Security

- Do not commit `configs-dir`, the join bundle, or the PKI.
- Do not send `ca.key` over SSH.
- Verify the binary signature before installation.
- Use unique WireGuard `/32` peer addresses.
- Restrict `8787` to WireGuard peers.
- After removing a node, remove its fingerprint from all configs.
- Store the Telegram token only in systemd credentials.
