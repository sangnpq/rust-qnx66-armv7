#!/usr/bin/env bash
# Regenerate the test PKI for checks/tls-tests. Test-only keys: never use them elsewhere.
# CA (P-256) -> server-ec (P-256), server-rsa (RSA 2048), client (P-256, for mutual TLS),
# plus other-ca (an unrelated CA, for the "untrusted root" test). Valid for 100 years.
set -euo pipefail
cd "$(dirname "$0")"
DAYS=36500

ec_key() { openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$1"; }

ca() {  # name, CN
  ec_key "$1.key"
  openssl req -x509 -new -key "$1.key" -subj "/CN=$2" -days $DAYS -sha256 \
    -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign" -out "$1.pem"
}

leaf() {  # name, keyfile-maker, CN, extensions
  openssl req -new -key "$1.key" -subj "/CN=$3" -out "$1.csr"
  openssl x509 -req -in "$1.csr" -CA ca.pem -CAkey ca.key -CAcreateserial -days $DAYS -sha256 \
    -extfile <(printf '%s\n' "$4") -out "$1.pem"
  rm -f "$1.csr"
}

ca ca "rust-std-bb10 test CA"
ca other-ca "unrelated test CA"
SERVER_EXT='basicConstraints=CA:FALSE
keyUsage=critical,digitalSignature,keyEncipherment
extendedKeyUsage=serverAuth
subjectAltName=DNS:localhost,IP:127.0.0.1'
ec_key server-ec.key
leaf server-ec ec localhost "$SERVER_EXT"
openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out server-rsa.key
leaf server-rsa rsa localhost "$SERVER_EXT"
ec_key client.key
leaf client ec "bb10 test client" 'basicConstraints=CA:FALSE
keyUsage=critical,digitalSignature
extendedKeyUsage=clientAuth'
rm -f ca.srl ca.key other-ca.key
echo "gen.sh: wrote $(ls *.pem *.key | tr '\n' ' ')"
