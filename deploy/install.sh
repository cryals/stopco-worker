#!/usr/bin/env bash
set -euo pipefail

ROLE="${1:-}"
BINARY="${2:-}"
CONFIG="${3:-}"
CREDS="${4:-}"

if [[ "$ROLE" != "agent" && "$ROLE" != "coordinator" && "$ROLE" != "worker" ]]; then
  echo "Usage: $0 <agent|coordinator|worker> <binary> <config.toml> <credentials-dir>" >&2
  exit 1
fi
if [[ "$(id -u)" -ne 0 ]]; then
  echo "Run as root" >&2
  exit 1
fi
for file in "$BINARY" "$CONFIG"; do
  [[ -f "$file" ]] || { echo "Missing file: $file" >&2; exit 1; }
done
[[ -d "$CREDS" ]] || { echo "Missing credentials directory: $CREDS" >&2; exit 1; }

install -d -m 0755 /usr/local/bin
install -d -m 0700 /etc/stopco-worker /etc/stopco-worker/credentials /var/lib/stopco-worker
install -m 0755 "$BINARY" /usr/local/bin/stopco-worker
install -m 0600 "$CONFIG" /etc/stopco-worker/config.toml

required=(ca.pem client-cert.pem client-key.pem)
if [[ "$ROLE" == "coordinator" || "$ROLE" == "worker" ]]; then
  required+=(server-cert.pem server-key.pem telegram-token)
fi
for file in "${required[@]}"; do
  [[ -f "$CREDS/$file" ]] || { echo "Missing credential: $CREDS/$file" >&2; exit 1; }
  install -m 0600 "$CREDS/$file" "/etc/stopco-worker/credentials/$file"
done

install -m 0644 "$(dirname "$0")/stopco-worker-$ROLE.service" /etc/systemd/system/stopco-worker.service
systemd-analyze verify /etc/systemd/system/stopco-worker.service
systemctl daemon-reload
systemctl enable --now stopco-worker.service

if [[ ! -x /usr/local/bin/speedtest ]]; then
  echo "WARNING: /usr/local/bin/speedtest is missing; Speedtest commands will fail." >&2
fi
systemctl --no-pager --full status stopco-worker.service | head -20
