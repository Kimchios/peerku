#!/usr/bin/env bash
# Certificate helpers shared by infra/certs/gen-dev-certs.sh and deploy/certs/gen-prod-certs.sh.
# Keys are EC P-256 in SEC1 form: macOS's LibreSSL writes a PKCS#8 that rustls refuses.
set -euo pipefail

# make_ca <cert> <key> <common name> <days>
make_ca() {
  local cert="$1" key="$2" cn="$3" days="$4" ext
  openssl ecparam -name prime256v1 -genkey -noout -out "$key"
  ext="$(mktemp)"
  printf '[req]\ndistinguished_name=dn\nx509_extensions=v3_ca\nprompt=no\n[dn]\nO=Peerku\nCN=%s\n[v3_ca]\nbasicConstraints=critical,CA:TRUE,pathlen:0\nkeyUsage=critical,keyCertSign,cRLSign\nsubjectKeyIdentifier=hash\n' "$cn" >"$ext"
  openssl req -new -x509 -key "$key" -sha256 -days "$days" -config "$ext" -out "$cert"
  rm -f "$ext"
  chmod 600 "$key"
}

# issue <dir> <ca cert> <ca key> <common name> <days> <san>... (each san is DNS:x or IP:x)
issue() {
  local dir="$1" ca="$2" cakey="$3" cn="$4" days="$5" ext alt="" i=1 j=1
  shift 5
  mkdir -p "$dir"
  openssl ecparam -name prime256v1 -genkey -noout -out "$dir/tls.key"
  openssl req -new -key "$dir/tls.key" -subj "/O=Peerku/CN=$cn" -out "$dir/tls.csr"
  for san in "$@"; do
    case "$san" in
      DNS:*) alt+="DNS.$i = ${san#DNS:}"$'\n'; i=$((i + 1)) ;;
      IP:*) alt+="IP.$j = ${san#IP:}"$'\n'; j=$((j + 1)) ;;
    esac
  done
  ext="$(mktemp)"
  printf 'basicConstraints = CA:FALSE\nsubjectKeyIdentifier = hash\nauthorityKeyIdentifier = keyid\nkeyUsage = critical, digitalSignature\nextendedKeyUsage = serverAuth, clientAuth\nsubjectAltName = @alt\n[alt]\n%s' "$alt" >"$ext"
  openssl x509 -req -in "$dir/tls.csr" -CA "$ca" -CAkey "$cakey" -CAcreateserial -days "$days" -sha256 -extfile "$ext" -out "$dir/tls.crt" 2>/dev/null
  rm -f "$dir/tls.csr" "$ext" "${ca%.crt}.srl"
}
