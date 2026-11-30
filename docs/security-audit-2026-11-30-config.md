# Security audit: v0.6.0 configuration simplification

Date: 2026-11-30  
Audited commit: `793a877`  
Fixes released in: `v0.6.1`

## Scope

- New config defaults and validation in `src/config.rs`.
- `stopco-worker check` and installer preflight.
- Minimal/commented config examples.
- RU/EN first-run documentation and Telegram token handling.
- Dependency advisories, Git history secret scan, and GitHub branch protection.

## Findings

### Medium: config errors could print terminal control characters

A crafted TOML value could place escape sequences in an error message printed by `check` or the installer.

Fix: all config-load errors pass through `terminal_safe`, which escapes control characters and bounds output length. Regression test: `terminal_errors_escape_control_characters`.

### Low: user-facing config fields accepted control characters

Node names, flags, proxy labels, tunnel values, and service targets could contain terminal or Telegram control characters.

Fix: validation rejects control characters in these fields. Regression test: `rejects_control_characters_in_user_facing_fields`.

### Low: HTTPS URLs accepted port 0

`coordinator_url` and `public_api_url` accepted syntactically valid but unusable port 0 URLs.

Fix: URL validation rejects port 0. Regression test: `rejects_https_urls_with_port_zero`.

### Medium: token setup example exposed secrets to shell history and default umask

The guide created `telegram-token` with a literal token in the shell command before applying `chmod 600`.

Fix: the guide creates an empty `0600` file with `install`, then pastes the token in an editor. The token never appears in shell history and the file is private from creation.

## Verified controls

- Node keys reject path-like values.
- URLs reject embedded credentials.
- Listener must use the local WireGuard IP and a non-zero port.
- Installer validates the signed candidate config before system changes.
- Existing full production configs pass `check` on all five nodes.
- `cargo audit --deny warnings`: no known vulnerabilities.
- `cargo deny`: advisories, bans, licenses, and sources pass.
- Git history scan: no private-key, Telegram-token, GitHub-token, or AWS-key patterns.
- `main` protection: required `test`, one approving review, admin enforcement, no force-push/delete.

## Residual risks

- Config files remain trusted operator input. SSRF protections are not a substitute for controlling who can edit `/etc/stopco-worker/config.toml`.
- The Telegram ID helper mentioned in the guide is a third-party bot. Users are warned not to send secrets to it.
- No live attack traffic was sent to production during this audit.
