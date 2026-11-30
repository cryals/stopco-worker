#!/usr/bin/env bash
set -euo pipefail

ROLE="${1:-}"
BINARY="${2:-}"
CONFIG="${3:-}"
CREDS="${4:-}"
SIGNATURE="${5:-}"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PUBLIC_KEY="$SCRIPT_DIR/release-signing.pub"
TMP_DIR=""
INSTALL_IN_PROGRESS=false
ROLLBACK_FAILED=false
HAD_CONFIG=false
HAD_BINARY=false
HAD_UNIT=false

on_error() {
  local status=$?
  if [[ "$INSTALL_IN_PROGRESS" == true ]]; then
    INSTALL_IN_PROGRESS=false
    rollback || true
  fi
  exit "$status"
}
trap on_error ERR

cleanup() {
  if [[ "$ROLLBACK_FAILED" != true && -n "$TMP_DIR" && -d "$TMP_DIR" ]]; then
    rm -rf "$TMP_DIR"
  fi
}
trap cleanup EXIT

rollback() {
  local failed=0
  systemctl stop stopco-worker.service >/dev/null 2>&1 || true
  if [[ "$HAD_BINARY" == true && -f "$TMP_DIR/stopco-worker.previous" ]]; then
    install -m 0755 "$TMP_DIR/stopco-worker.previous" /usr/local/bin/stopco-worker || failed=1
  elif [[ "$HAD_BINARY" != true ]]; then
    rm -f /usr/local/bin/stopco-worker || failed=1
  fi
  if [[ "$HAD_CONFIG" == true && -d "$TMP_DIR/config.previous" ]]; then
    rm -rf /etc/stopco-worker
    cp -a "$TMP_DIR/config.previous" /etc/stopco-worker || failed=1
  elif [[ "$HAD_CONFIG" != true ]]; then
    rm -rf /etc/stopco-worker || failed=1
  fi
  if [[ "$HAD_UNIT" == true && -f "$TMP_DIR/unit.previous" ]]; then
    install -m 0644 "$TMP_DIR/unit.previous" /etc/systemd/system/stopco-worker.service || failed=1
  elif [[ "$HAD_UNIT" != true ]]; then
    rm -f /etc/systemd/system/stopco-worker.service || failed=1
  fi
  systemctl daemon-reload || failed=1
  if [[ "$HAD_UNIT" == true ]]; then
    systemctl restart stopco-worker.service || failed=1
  else
    systemctl stop stopco-worker.service >/dev/null 2>&1 || true
  fi
  if [[ "$failed" -ne 0 ]]; then
    ROLLBACK_FAILED=true
    echo "CRITICAL: installer rollback failed; backups preserved in $TMP_DIR." >&2
    return 1
  fi
  echo "Installer rollback completed." >&2
}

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

required=(ca.pem client-cert.pem client-key.pem)
if [[ "$ROLE" == "coordinator" || "$ROLE" == "worker" ]]; then
  required+=(server-cert.pem server-key.pem telegram-token)
fi
for file in "${required[@]}"; do
  [[ -f "$CREDS/$file" ]] || { echo "Missing credential: $CREDS/$file" >&2; exit 1; }
done

openssl pkeyutl -verify -pubin -inkey "$PUBLIC_KEY" -rawin \
  -in "$BINARY" -sigfile "$SIGNATURE" >/dev/null

TMP_DIR="$(mktemp -d /usr/local/bin/.stopco-install.XXXXXX)"
install -m 0755 "$BINARY" "$TMP_DIR/stopco-worker.new"
case "$(uname -m)" in
  x86_64|amd64)
    expected_machine="3e00"
    architecture="x86-64"
    ;;
  aarch64|arm64)
    expected_machine="b700"
    architecture="ARM64"
    ;;
  *)
    echo "Unsupported installer architecture: $(uname -m)" >&2
    exit 1
    ;;
esac
elf_header="$(od -An -tx1 -N20 "$TMP_DIR/stopco-worker.new" | tr -d ' \n')"
if [[ "${elf_header:0:8}" != "7f454c46" || "${elf_header:8:2}" != "02" || "${elf_header:10:2}" != "01" || "${elf_header:36:4}" != "$expected_machine" ]]; then
  echo "Candidate is not a Linux $architecture ELF binary" >&2
  exit 1
fi
candidate_version="$($TMP_DIR/stopco-worker.new --version)"
if [[ ! "$candidate_version" =~ ^stopco-worker\ [0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Invalid candidate version: $candidate_version" >&2
  exit 1
fi

"$TMP_DIR/stopco-worker.new" check --config "$CONFIG"

if ! id stopco-worker >/dev/null 2>&1; then
  useradd --system --home-dir /var/lib/stopco-worker --shell /usr/sbin/nologin stopco-worker
fi

if [[ -d /etc/stopco-worker ]]; then HAD_CONFIG=true; fi
if [[ -f /usr/local/bin/stopco-worker ]]; then HAD_BINARY=true; fi
if [[ -f /etc/systemd/system/stopco-worker.service ]]; then HAD_UNIT=true; fi
install -d -m 0755 /usr/local/bin /etc/stopco-worker /etc/systemd/system
install -d -o stopco-worker -g stopco-worker -m 0700 \
  /etc/stopco-worker/credentials /var/lib/stopco-worker
chown -R stopco-worker:stopco-worker /var/lib/stopco-worker

if [[ "$HAD_CONFIG" == true ]]; then
  cp -a /etc/stopco-worker "$TMP_DIR/config.previous"
fi
if [[ "$HAD_UNIT" == true ]]; then
  cp -a /etc/systemd/system/stopco-worker.service "$TMP_DIR/unit.previous"
fi
if [[ "$HAD_BINARY" == true ]]; then
  install -m 0755 /usr/local/bin/stopco-worker "$TMP_DIR/stopco-worker.previous"
  install -m 0755 /usr/local/bin/stopco-worker /usr/local/bin/stopco-worker.previous
fi

INSTALL_IN_PROGRESS=true
install -o stopco-worker -g stopco-worker -m 0600 "$CONFIG" /etc/stopco-worker/config.toml
for file in "${required[@]}"; do
  install -o stopco-worker -g stopco-worker -m 0600 "$CREDS/$file" "/etc/stopco-worker/credentials/$file"
done
install -m 0644 "$PUBLIC_KEY" /etc/stopco-worker/release-signing.pub
install -m 0644 "$SCRIPT_DIR/stopco-worker-$ROLE.service" /etc/systemd/system/stopco-worker.service
install -m 0644 "$SCRIPT_DIR/stopco-worker-update.service" /etc/systemd/system/stopco-worker-update.service
install -m 0644 "$SCRIPT_DIR/stopco-worker-update.timer" /etc/systemd/system/stopco-worker-update.timer
systemd-analyze verify /etc/systemd/system/stopco-worker.service /etc/systemd/system/stopco-worker-update.service

mv -f "$TMP_DIR/stopco-worker.new" /usr/local/bin/stopco-worker
systemctl daemon-reload
systemctl enable stopco-worker.service
systemctl restart stopco-worker.service

healthy=false
for _ in $(seq 1 30); do
  if ! systemctl is-active --quiet stopco-worker.service; then
    sleep 1
    continue
  fi
  if [[ "$ROLE" == "agent" ]]; then
    healthy=true
    break
  fi
  listen_addr="$(/usr/local/bin/stopco-worker check --config /etc/stopco-worker/config.toml --print-listen-addr)"
  if [[ -n "$listen_addr" ]] && curl --noproxy '*' --silent --show-error --fail \
    --max-time 4 --cacert /etc/stopco-worker/credentials/ca.pem \
    --cert /etc/stopco-worker/credentials/client-cert.pem \
    --key /etc/stopco-worker/credentials/client-key.pem \
    "https://${listen_addr}/health" >/dev/null; then
    healthy=true
    break
  fi
  sleep 1
done
if [[ "$healthy" != true ]]; then
  echo "Worker failed its post-install health check." >&2
  INSTALL_IN_PROGRESS=false
  rollback
  exit 1
fi

INSTALL_IN_PROGRESS=false
systemctl enable --now stopco-worker-update.timer
if [[ ! -x /usr/local/bin/speedtest ]]; then
  echo "WARNING: /usr/local/bin/speedtest is missing; Speedtest commands will fail." >&2
fi
systemctl --no-pager --full status stopco-worker.service | head -20
