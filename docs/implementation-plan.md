# Stopco Worker — implementation plan

## 1. Project skeleton and contracts

- [ ] Initialize Cargo project, Rust 2021 edition, Linux target.
- [ ] Add minimal dependencies: tokio, reqwest/rustls, serde, serde_json, toml, chrono, tracing, axum, tower-http.
- [ ] Define shared DTOs for heartbeat, command, speedtest result, proxy status and node configuration.
- [ ] Add configuration loader with credential-file support and validation.
- [ ] Add TLS module: offline CA, coordinator server cert/key, per-node client cert/key, mTLS client/server builders.

## 2. Agent mode

- [ ] Collect CPU, RAM and disk metrics from `/proc` and `statvfs`.
- [ ] Check Remnanode container and configured front-proxy service/container.
- [ ] Push heartbeat every 15 seconds with bounded retry.
- [ ] Poll command queue every 5 seconds.
- [ ] Execute Ookla Speedtest CLI, parse JSON and post result.
- [ ] Keep last successful Speedtest result in memory/local state for status.

## 3. Coordinator mode

- [ ] Bind mTLS internal API on DE WireGuard address and authorize node identity by certificate plus source WG IP.
- [ ] Accept heartbeats, track stale state and alert transitions.
- [ ] Poll Xray Checker public proxy API every 30 seconds.
- [ ] Map proxy names to node tunnels using configuration.
- [ ] Serve command queue and accept speedtest results.
- [ ] Schedule nightly Speedtests at 00:00 Europe/Moscow, sequentially.

## 4. Telegram bot

- [ ] Long-poll `getUpdates` with bounded timeout and retry.
- [ ] Implement `/start`, `/ping`, `/status`, `/speedtest`.
- [ ] Format status blocks exactly as approved.
- [ ] Add per-chat rate limiting and one global Speedtest slot.
- [ ] Send down/recovery/stale alerts with cooldown.

## 5. Quality gates

- [ ] Unit tests for parsing, mapping, formatting and state transitions.
- [ ] Mock integration tests for agent API, Telegram API and proxy API.
- [ ] Negative mTLS tests: missing cert, untrusted cert, wrong node/source IP, expired cert.
- [ ] Run fmt, check, test and clippy with warnings denied.

## 6. Packaging and deployment

- [ ] Add systemd units, installer, example config and README.
- [ ] Add GitHub Actions release build for Linux x86_64.
- [ ] Build binary and deploy coordinator to DE-1.
- [ ] Deploy agents to RU-1, RU-2, PL-1 and SE-1.
- [ ] Verify services, `/ping`, `/status`, forced Speedtest and alert transition.

## Stop condition

The task is complete when all five nodes report fresh heartbeats, all commands work, one forced Speedtest returns a valid result URL, and a simulated worker outage produces one Telegram alert followed by one recovery alert.
