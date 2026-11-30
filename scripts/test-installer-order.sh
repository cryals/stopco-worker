#!/usr/bin/env bash
set -euo pipefail

if [[ "$(id -u)" -ne 0 ]]; then
  echo "Run as root" >&2
  exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(mktemp -d /tmp/stopco-installer-order.XXXXXX)"
MARKER="$ROOT/candidate-executed"
cleanup() {
  rm -rf "$ROOT"
}
trap cleanup EXIT

mkdir -p "$ROOT/deploy" "$ROOT/credentials"
cp "$SCRIPT_DIR/../deploy/install.sh" "$ROOT/deploy/install.sh"
openssl genpkey -algorithm ED25519 -out "$ROOT/key.pem"
openssl pkey -in "$ROOT/key.pem" -pubout -out "$ROOT/deploy/release-signing.pub"

cat > "$ROOT/candidate" <<EOF
#!/usr/bin/env bash
touch "$MARKER"
echo "stopco-worker 0.7.1"
EOF
chmod 0755 "$ROOT/candidate"
openssl pkeyutl -sign -rawin -inkey "$ROOT/key.pem" \
  -in "$ROOT/candidate" -out "$ROOT/candidate.sig"

: > "$ROOT/config.toml"
for file in ca.pem client-cert.pem client-key.pem server-cert.pem server-key.pem telegram-token; do
  : > "$ROOT/credentials/$file"
done

set +e
output="$(bash "$ROOT/deploy/install.sh" worker "$ROOT/candidate" "$ROOT/config.toml" \
  "$ROOT/credentials" "$ROOT/candidate.sig" 2>&1)"
status=$?
set -e

if [[ "$status" -eq 0 ]]; then
  echo "Installer accepted a non-ELF candidate" >&2
  exit 1
fi
if [[ "$output" != *"Candidate is not a Linux"* ]]; then
  echo "Installer failed for an unexpected reason: $output" >&2
  exit 1
fi
if [[ -e "$MARKER" ]]; then
  echo "Candidate executed before ELF validation" >&2
  exit 1
fi

echo "Installer rejected the signed non-ELF candidate before execution."
