#!/usr/bin/env bash
set -euo pipefail

ROLE="${1:-}"
BINARY="${2:-}"
CONFIG="${3:-}"
CREDS="${4:-}"
SIGNATURE="${5:-}"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PUBLIC_KEY="$SCRIPT_DIR/release-signing.pub"

if [[ "$ROLE" != "agent" && "$ROLE" != "coordinator" && "$ROLE" != "worker" ]]; then
  echo "Usage: $0 <agent|coordinator|worker> <binary> <config.toml> <credentials-dir> <signature>" >&2
  exit 1
fi
if [[ "$(id -u)" -ne 0 ]]; then
  echo "Run as root" >&2
  exit 1
fi
for file in "$BINARY" "$CONFIG" "$SIGNATURE" "$PUBLIC_KEY"; do
  [[ -f "$file" ]] || { echo "Missing file: $file" >&2; exit 1; }
done
[[ -d "$CREDS" ]] || { echo "Missing credentials directory: $CREDS" >&2; exit 1; }

openssl pkeyutl -verify -pubin -inkey "$PUBLIC_KEY" -rawin \
  -in "$BINARY" -sigfile "$SIGNATURE" >/dev/null

if ! id stopco-worker >/dev/null 2>&1; then
  useradd --system --home-dir /var/lib/stopco-worker --shell /usr/sbin/nologin stopco-worker
fi

install -d -m 0755 /usr/local/bin /etc/stopco-worker
install -d -o stopco-worker -g stopco-worker -m 0700 \
  /etc/stopco-worker/credentials /var/lib/stopco-worker
chown -R stopco-worker:stopco-worker /var/lib/stopco-worker
install -m 0755 "$BINARY" /usr/local/bin/stopco-worker
install -o stopco-worker -g stopco-worker -m 0600 "$CONFIG" /etc/stopco-worker/config.toml

required=(ca.pem client-cert.pem client-key.pem)
if [[ "$ROLE" == "coordinator" || "$ROLE" == "worker" ]]; then
  required+=(server-cert.pem server-key.pem telegram-token)
fi
for file in "${required[@]}"; do
  [[ -f "$CREDS/$file" ]] || { echo "Missing credential: $CREDS/$file" >&2; exit 1; }
  install -o stopco-worker -g stopco-worker -m 0600 "$CREDS/$file" "/etc/stopco-worker/credentials/$file"
done

install -m 0644 "$SCRIPT_DIR/stopco-worker-$ROLE.service" /etc/systemd/system/stopco-worker.service
systemd-analyze verify /etc/systemd/system/stopco-worker.service
systemctl daemon-reload
systemctl enable stopco-worker.service
systemctl restart stopco-worker.service

if [[ ! -x /usr/local/bin/speedtest ]]; then
  echo "WARNING: /usr/local/bin/speedtest is missing; Speedtest commands will fail." >&2
fi
systemctl --no-pager --full status stopco-worker.service | head -20
