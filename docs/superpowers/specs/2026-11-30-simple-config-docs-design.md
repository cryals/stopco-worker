# Simple configuration and beginner documentation

Date: 2026-11-30  
Branch: `feat/simple-config-docs`

## Goal

A first-time user should configure Stopco Worker by editing a short, commented TOML file and checking it before installation. No interactive wizard, network auto-detection, custom CSS, or hidden security changes.

## Acceptance

1. Existing full configs remain valid and behave identically.
2. A minimal config can omit safe operational fields and derive local network values from its node definition.
3. `deploy/config.example.toml` explains required and optional fields in comments.
4. A minimal copyable config exists for a single-node setup.
5. `stopco-worker check --config <file>` validates without starting the service and prints actionable findings.
6. The installer validates the candidate config before replacing the binary, unit, config, or credentials.
7. RU and EN quick-start pages begin with downloading a signed release, not building from source.
8. A plain-language setup page explains every required field, Telegram IDs, fingerprints, defaults, and common mistakes.
9. Tests cover defaults, minimal config, legacy config compatibility, and CLI check output.

## Config defaults

| Field | Default or derivation |
| --- | --- |
| `mode` | `worker` |
| `node_ip` | Local node's `ip` |
| `coordinator_url` | `https://<local wg_ip>:8787` |
| `listen_addr` | `<local wg_ip>:8787` |
| `state_dir` | `/var/lib/stopco-worker` |
| `heartbeat_interval_secs` | `15` |
| `stale_after_secs` | `45` |
| `speedtest_daily_limit` | `20` |
| `speedtest.binary` | `/usr/local/bin/speedtest` |
| `speedtest.nightly_msk` | `true` |
| `updates.enabled` | `true` |
| Node `tunnels` | Empty list |
| Node `services` | `rw-core` process and local TCP `443` check |
| Node `flag` | `🛰️` |
| Node `front_proxy_label` | `NGINX` |

Required fields remain explicit: `node_name`, `public_api_url`, Telegram chat/user IDs, and each node's `key`, `ip`, `wg_ip`, `client_cert_sha256`, and `priority`.

## Check command

- Syntax: `stopco-worker check --config config.toml`.
- Loads and validates exactly the same config used by `run`.
- Prints `Configuration OK` plus a short summary: node, listen address, node count, update state, and Telegram authorization count.
- On failure, exits non-zero and lists field-specific problems with suggested fixes.
- Never opens a listener, contacts Telegram, or changes files.

## Documentation structure

- `quick-start`: release download, minimal config, check, install, first health check.
- `simple-setup`: ten plain-language steps, glossary, complete minimal example, Telegram ID help, fingerprint command, troubleshooting.
- `configuration`: remains the advanced reference, with a defaults table and links to the simple page.
- Source build moves to the end of quick-start or contributing documentation.

## Non-goals

- Interactive setup wizard.
- Automatic discovery of WireGuard peers, certificates, Telegram IDs, or service names.
- New config file format or migration.
- Changes to mesh protocol, security boundaries, updater behavior, or production configs.

## Verification

- Unit tests for default derivation and minimal/legacy parsing.
- Real-process tests for `check`, missing config, invalid config, and valid config.
- Installer preflight test or static shell validation.
- `cargo fmt`, check, tests, clippy, audit, cargo-deny, MkDocs strict.
- Review RU/EN pages for matching steps and plain-language errors.
