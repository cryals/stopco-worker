# Security

Worker is designed for a network of trusted peers inside WireGuard. Consensus tolerates node failures, not Byzantine behavior: a compromised peer can interfere with leader election. The public Telegram bot is a separate surface and does not provide access to the internal API.

## Threat model

| Asset | Risk source | Control |
| --- | --- | --- |
| Internal API | Peer without a private key | mTLS, WireGuard, source IP, and fingerprint |
| Gossip and votes | Compromised node | Unique certificate, term, and durable vote |
| Commands/results | Stale or unsolicited data | Term fencing and active command check |
| Telegram token | Local root compromise | systemd credentials, `0600`, and no Git storage |
| Speedtest | Public user | Authorized chats, cooldown, quota, and bounded queue |
| Outbound API | Compromised endpoint | HTTPS, no redirects, body cap, and timeout |
| Release | Binary substitution | Ed25519 signature and installer verification |
| Host | RCE inside Worker | Unprivileged user, systemd sandbox, and no Docker socket |

## mTLS identity

The server validates the client certificate chain through the private CA. The handler then requires both:

1. the WireGuard source IP to match `nodes[].wg_ip`;
2. the leaf certificate's SHA-256 fingerprint to match `nodes[].client_cert_sha256`.

A CA-valid certificate alone is not enough to impersonate another node.

## Election safety

- The term is stored on disk and synced together with the parent directory.
- A node casts one vote per term.
- The leader lease is refreshed only by a direct leader heartbeat.
- Indirect gossip includes the timestamp of the last direct heartbeat and does not refresh the lease.
- Commands and results include the term.
- The local agent rejects commands from another or an outdated term.
- Gossip and votes with a term more than 300 seconds ahead of the current clock are rejected.
- Speedtest quota reports are accepted only from direct leader gossip.

## Telegram

`/start` and `/ping` are public. `/status` and `/speedtest` require both an allowed chat ID and user ID. An authorized group chat does not grant command access to every member.

Abuse controls:

- per-chat cooldown of 60 seconds;
- global daily quota;
- one concurrent Speedtest;
- quota persisted in election state and replicated through gossip;
- Telegram queue limited to 64 messages and 8 concurrent tasks;
- polling backs off without advancing the offset when the queue is full;
- transport limited to one message per second and 20 per minute per chat, with bounded chat state;
- commands limited globally to four per second with a one-second per-chat cooldown;
- HTTP 429 responses respect `retry_after`.

## Secrets

The repository may contain:

- the public CA certificate;
- public node certificates;
- the release verification public key;
- sanitized examples.

The following must remain outside the repository:

- the CA private key;
- client/server private keys;
- the Telegram token;
- production config and deployment bundles;
- operational logs containing private addresses.

## Supply chain

- GitHub Actions are pinned by commit SHA.
- The test job has only `contents: read`.
- Write permission is granted only to the separate release job.
- CI runs `cargo audit` and `cargo deny`.
- Release binaries and tarballs are signed with Ed25519.
- The installer verifies the signature and matching x86-64 or ARM64 ELF format before executing the candidate, then validates its version before changing the system.
- The installer preserves the previous binary/config/unit and rolls back after a failed health check.
- The root updater uses a pinned public key, restricted GitHub redirects, and strict size limits.
- The `main` branch requires pull requests, review, and CI checks; Actions are restricted to the workflows used here.

## v0.6.0 configuration audit

Audit results for defaults, `check`, installer preflight, and token setup: [security-audit-2026-11-30-config.md](https://github.com/cryals/stopco-worker/blob/main/docs/security-audit-2026-11-30-config.md). Findings were fixed in `v0.6.1`.

## v0.7.0 observability and ARM64 audit

Audit results for Prometheus exposure, ARM64 update assets, JSON logs, OTLP tracing, and W3C propagation: [security-audit-2026-11-30-v0.7.0.md](https://github.com/cryals/stopco-worker/blob/main/docs/security-audit-2026-11-30-v0.7.0.md). One medium-severity installer finding was fixed in `v0.7.1`.

## Reporting a vulnerability

Do not post tokens, keys, or production configs in an issue. Use the private channel described in [SECURITY.md](https://github.com/cryals/stopco-worker/blob/main/SECURITY.md) and include a minimal reproduction without secrets.
