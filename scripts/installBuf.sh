#!/usr/bin/env bash
# Installs the buf version pinned in .tool-versions into ~/.local/bin, checked against its published sha256.
set -euo pipefail
version="$(awk '$1 == "buf" {print $2}' "$(dirname "$0")/../.tool-versions")"
sum=fad1e38d6909bbb583a4da81d8c02a01046e2cd663bde7e337dd24277393764b # buf-Linux-x86_64 v1.75.0
[ "$version" = 1.75.0 ] || { echo "installBuf: .tool-versions says buf $version, update the checksum here" >&2; exit 1; }
mkdir -p "$HOME/.local/bin"
curl -fsSL -o "$HOME/.local/bin/buf" "https://github.com/bufbuild/buf/releases/download/v$version/buf-Linux-x86_64"
echo "$sum  $HOME/.local/bin/buf" | sha256sum -c -
chmod +x "$HOME/.local/bin/buf"
echo "$HOME/.local/bin" >> "${GITHUB_PATH:-/dev/null}"
