#!/usr/bin/env bash
set -euo pipefail

OUT="${1:-stopco-pki}"
OPENSSL="${OPENSSL:-openssl}"
NODES=(RU-1 RU-2 PL-1 DE-1 SE-1)
declare -A WG_IPS=(
  [RU-1]=10.8.0.6
  [RU-2]=10.8.0.5
  [PL-1]=10.8.0.3
  [DE-1]=10.8.0.1
  [SE-1]=10.8.0.7
)

if [[ -e "$OUT" ]]; then
  echo "Refusing to overwrite existing PKI directory: $OUT" >&2
  exit 1
fi

umask 077
mkdir -p "$OUT/clients"

"$OPENSSL" req -x509 -newkey rsa:4096 -nodes \
  -keyout "$OUT/ca.key" -out "$OUT/ca.pem" -days 3650 \
  -subj "/CN=Stopco Worker Private CA" \
  -addext "basicConstraints=critical,CA:TRUE" \
  -addext "keyUsage=critical,keyCertSign,cRLSign"

cat > "$OUT/server.ext" <<'EOF'
basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature,keyEncipherment
extendedKeyUsage=serverAuth
subjectAltName=IP:10.8.0.1,DNS:stopco-worker.internal
EOF

"$OPENSSL" genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$OUT/server-key.pem"
"$OPENSSL" req -new -key "$OUT/server-key.pem" -out "$OUT/server.csr" \
  -subj "/CN=stopco-worker.internal"
"$OPENSSL" x509 -req -in "$OUT/server.csr" -CA "$OUT/ca.pem" -CAkey "$OUT/ca.key" \
  -CAcreateserial -out "$OUT/server-cert.pem" -days 825 -extfile "$OUT/server.ext"

for node in "${NODES[@]}"; do
  dir="$OUT/clients/$node"
  mkdir -p "$dir"
  cat > "$dir/client.ext" <<EOF
basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature
extendedKeyUsage=clientAuth
subjectAltName=DNS:$node.stopco-worker.internal
EOF
  "$OPENSSL" genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$dir/client-key.pem"
  "$OPENSSL" req -new -key "$dir/client-key.pem" -out "$dir/client.csr" \
    -subj "/CN=$node.stopco-worker.internal"
  "$OPENSSL" x509 -req -in "$dir/client.csr" -CA "$OUT/ca.pem" -CAkey "$OUT/ca.key" \
    -CAcreateserial -out "$dir/client-cert.pem" -days 825 -extfile "$dir/client.ext"

  cat > "$dir/server.ext" <<EOF
basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature,keyEncipherment
extendedKeyUsage=serverAuth
subjectAltName=IP:${WG_IPS[$node]},DNS:$node.stopco-worker.internal
EOF
  "$OPENSSL" genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$dir/server-key.pem"
  "$OPENSSL" req -new -key "$dir/server-key.pem" -out "$dir/server.csr" \
    -subj "/CN=$node.stopco-worker.internal"
  "$OPENSSL" x509 -req -in "$dir/server.csr" -CA "$OUT/ca.pem" -CAkey "$OUT/ca.key" \
    -CAcreateserial -out "$dir/server-cert.pem" -days 825 -extfile "$dir/server.ext"

  cp "$OUT/ca.pem" "$dir/ca.pem"
  rm -f "$dir/client.csr" "$dir/client.ext" "$dir/server.csr" "$dir/server.ext"
done

rm -f "$OUT/server.csr" "$OUT/server.ext"
chmod 600 "$OUT/ca.key" "$OUT/server-key.pem" "$OUT"/clients/*/client-key.pem "$OUT"/clients/*/server-key.pem
chmod 644 "$OUT/ca.pem" "$OUT/server-cert.pem" "$OUT"/clients/*/client-cert.pem "$OUT"/clients/*/server-cert.pem "$OUT"/clients/*/ca.pem

echo "PKI generated in $OUT"
echo "Keep ca.key offline. Deploy only ca.pem and the node-specific certificate/key."
