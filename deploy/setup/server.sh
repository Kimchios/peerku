#!/usr/bin/env bash
# One time root setup for Peerku on the shared server. Run from the repo as the ops user:
#   ssh -l ops server "sudo PEERKU_OWNER_KEY='$(cat ~/.ssh/ovh_ed25519.pub)' bash -s" < deploy/setup/server.sh
# Idempotent: running it again changes nothing that is already in place. Touches nothing of
# Keroku's (user ubuntu) or hypaware's.
set -euo pipefail
key="${PEERKU_OWNER_KEY:?pass the owner ssh public key in PEERKU_OWNER_KEY}"
keyPattern='^ssh-ed25519 [A-Za-z0-9+/=]+( .*)?$'
[[ $key =~ $keyPattern ]] || { echo "server: PEERKU_OWNER_KEY is not an ed25519 public key" >&2; exit 2; }

# the user that runs every Peerku container; no sudo, no password, its own subordinate ids
if ! id peerku >/dev/null 2>&1; then
  useradd --create-home --shell /bin/bash --comment "Peerku services" peerku
  passwd -l peerku >/dev/null
fi
chmod 750 /home/peerku
grep -q '^peerku:' /etc/subuid || usermod --add-subuids 231072-296607 peerku
grep -q '^peerku:' /etc/subgid || usermod --add-subgids 231072-296607 peerku
loginctl enable-linger peerku

# the owner's key; CI's deploy key is added by deploy/setup/user.sh with a forced command
install -d -m 700 -o peerku -g peerku /home/peerku/.ssh
auth=/home/peerku/.ssh/authorized_keys
touch "$auth"
grep -qF "$key" "$auth" || printf '%s\n' "$key" >>"$auth"
chown peerku:peerku "$auth"
chmod 600 "$auth"

# Firewall: the gateway's port, open to everyone, with the same per address new connection limit
# style as ssh. Added once to /etc/nftables.conf (backed up first), checked, then loaded.
conf=/etc/nftables.conf
if ! grep -q 'peerku_rate4' "$conf"; then
  cp -a "$conf" "/etc/nftables.conf.bak-$(date -u +%Y%m%d%H%M%S)"
  python3 - "$conf" <<'PY'
import sys
p = sys.argv[1]
s = open(p).read()
sets = """	set peerku_rate4 {
		type ipv4_addr
		flags dynamic, timeout
		timeout 1m
		size 65535
	}

	set peerku_rate6 {
		type ipv6_addr
		flags dynamic, timeout
		timeout 1m
		size 65535
	}

	chain input {"""
rules = """		# peerku: the gateway (HAProxy, TLS passed through), open to everyone; more than 30 new
		# connections a minute from one address get dropped. Addresses live only in these sets, for a minute.
		tcp dport 7443 ct state new add @peerku_rate4 { ip saddr limit rate over 30/minute burst 40 packets } drop
		tcp dport 7443 ct state new add @peerku_rate6 { ip6 saddr limit rate over 30/minute burst 40 packets } drop
		tcp dport 7443 accept

		counter comment "dropped inbound\""""
assert s.count("\tchain input {") == 1 and s.count('\t\tcounter comment "dropped inbound"') == 1
s = s.replace("\tchain input {", sets, 1).replace('\t\tcounter comment "dropped inbound"', rules, 1)
open(p, "w").write(s)
PY
  sed -i 's|^#  - everything else inbound is dropped; outbound is open|#  - 7443/tcp: Peerku gateway (HAProxy, user peerku), rate limited per source address\n#  - everything else inbound is dropped; outbound is open|' "$conf"
  nft -c -f "$conf"
  nft -f "$conf"
fi
echo "server: peerku user, linger, ssh key and firewall in place"
