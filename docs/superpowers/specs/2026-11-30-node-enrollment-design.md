# Node enrollment design

Date: 2026-11-30  
Status: approved for implementation

## Goal

Add a new worker to an existing Stopco mesh with one offline CLI command and a short, repeatable deployment procedure. The operator keeps control of WireGuard and SSH; the tool never connects to production hosts.

## Command contract

```text
stopco-worker node add
  --pki-dir <existing-pki>
  --configs-dir <per-node-configs>
  --key <node-key>
  --name <display-name>
  --public-ip <public-ip>
  --wg-ip <wireguard-ip>
  --priority <0-255>
  [--flag <emoji>]
  [--front-proxy-label <label>]
  [--tunnel <label=proxy-substring>]...
  [--telegram-token-file <path>]
  --output-dir <join-bundle>

stopco-worker node sync
  --source <edited-config>
  --configs-dir <per-node-configs>
```

Existing invocation with a positional config path remains supported. `stopco-worker run <config>` is the explicit equivalent. `--help` and `--version` are available.

## Enrollment output

The command creates:

- a new per-node TOML config in `configs-dir`;
- updated copies of every existing per-node config with the same node definitions;
- a join bundle containing the new config, public CA, node client/server certificates and keys, optional Telegram token, `node.json` and a short deployment guide;
- a client-certificate SHA-256 fingerprint used by every peer.

The CA private key never leaves the PKI directory and is never copied into a bundle.

## Config ownership

`configs-dir` is the operator's protected source of truth. Each file keeps its local `node_name`, `node_ip`, `listen_addr` and credentials-independent settings. Node definitions are identical across files.

After editing tunnels or service checks in the generated node config, `node sync` copies the source node list to every config while preserving each file's local settings.

## PKI

The CLI uses the installed OpenSSL 3 binary and the existing offline CA. It issues:

- a client certificate with CN and DNS SAN `<key>.stopco-worker.internal`;
- a server certificate with IP SAN `<wg-ip>` and the same DNS SAN;
- EC P-256 keys, 825-day validity;
- `0600` private keys and token, `0644` public certificates on Unix.

## Safety

- Reject duplicate node keys, WireGuard IPs, certificate fingerprints and existing output paths.
- Validate every config before writing.
- Write configs atomically and sync file contents before rename.
- Never print private keys or token contents.
- Do not perform SSH, WireGuard mutation, service restart or remote deployment automatically.

## Documentation

Add matching RU and EN MkDocs pages covering planning, enrollment, WireGuard, installation, sync, restart order, verification, rollback and troubleshooting. Keep the standard MkDocs Material theme and GitHub Pages workflow.

## Acceptance

- A real process test creates a test CA, enrolls a node, verifies bundle permissions and checks that every config contains the same node definitions.
- `node sync` preserves local settings and propagates edited definitions.
- Invalid keys, duplicate IPs and unsafe output paths fail without partial config writes.
- `--help`, `--version`, legacy config invocation and error exit codes are verified.
- Documentation builds strictly and is published through GitHub Pages.
