#!/usr/bin/env bash
# The forced command for CI's deploy key, and what `just deploy` runs. It gets "<commit sha> <commit
# unix time> <sha256 of the repo's deploy/deploy.sh>" as its command (SSH_ORIGINAL_COMMAND) and the
# commit's source as a tar.gz on stdin. It builds every image from that source on this server, swaps
# them in one unit at a time behind HAProxy, rolls everything back if a unit does not come up
# healthy, then prunes old images. Installed by hand at ~/apps/deploy/deploy.sh (mode 500): a pull
# request can never change what the deploy key runs.
set -Eeuo pipefail
export XDG_RUNTIME_DIR="/run/user/$(id -u)"
self="$(sha256sum "$0" | cut -d' ' -f1)"
echo "deploy: script $self"

read -r sha at want extra <<<"${SSH_ORIGINAL_COMMAND:-}"
if ! [[ ${sha:-} =~ ^[0-9a-f]{40}$ && ${at:-} =~ ^[0-9]{10}$ && ${want:-} =~ ^[0-9a-f]{64}$ && -z ${extra:-} ]]; then
  echo "deploy: expected <sha> <commit unix time> <deploy.sh sha256>" >&2
  exit 2
fi
if [ "$want" != "$self" ]; then
  echo "deploy: the installed deploy.sh is $self, $sha expects $want. Copy deploy/deploy.sh to ~/apps/deploy/deploy.sh (mode 500), then rerun." >&2
  exit 3
fi

# one deploy at a time; a second one waits for the first
exec 9>"$XDG_RUNTIME_DIR/peerkuDeploy.lock"
flock -w 1800 9

state="$HOME/apps/deploy/live"
liveSha= liveAt=0
[ -f "$state" ] && read -r liveSha liveAt _ <"$state"
# Never deploy a commit older than the one running: rerunning an old workflow would otherwise roll
# production back past later fixes without review. Roll back by hand (CONF.md, Operations).
if [ "$at" -lt "${liveAt:-0}" ]; then
  echo "deploy: $sha ($at) is older than what runs ($liveSha, $liveAt), refusing" >&2
  exit 4
fi

apps=(identity keys conversations messaging edge-agent gateway)
rust=(identity keys conversations messaging edge-agent)
# services first, then each node: edge-agent before its gateway. HAProxy keeps clients on the
# other node while one restarts.
units=(peerkuIdentity peerkuKeys peerkuConversations peerkuMessaging peerkuEdgeAtlas peerkuGatewayAtlas peerkuEdgeDroplet peerkuGatewayDroplet)
image() { # unit to image name
  case "$1" in
    peerkuEdge*) echo localhost/peerku-edge-agent ;;
    peerkuGateway*) echo localhost/peerku-gateway ;;
    *) echo "localhost/peerku-$(echo "${1#peerku}" | tr '[:upper:]' '[:lower:]')" ;;
  esac
}
container() { # unit to container name
  case "$1" in
    peerkuEdge*) echo "peerku-edge-$(echo "${1#peerkuEdge}" | tr '[:upper:]' '[:lower:]')" ;;
    peerkuGateway*) echo "peerku-gateway-$(echo "${1#peerkuGateway}" | tr '[:upper:]' '[:lower:]')" ;;
    *) echo "peerku-$(echo "${1#peerku}" | tr '[:upper:]' '[:lower:]')" ;;
  esac
}
running() { podman container inspect --format '{{.Image}}' "$1" 2>/dev/null || true; }
imgid() { podman image inspect --format '{{.Id}}' "$1" 2>/dev/null || true; }

src="$(mktemp -d "$HOME/build/src-XXXXXX")"
trap 'rm -rf "$src"' EXIT
# the source of one commit is a few MB; anything far bigger is not a source tarball
head -c 200000000 | tar -xz -C "$src" --no-same-owner --no-same-permissions
for f in Cargo.toml infra/docker/rust.Dockerfile infra/docker/gateway.Dockerfile services/gateway/rebar.config; do
  [ -f "$src/$f" ] || { echo "deploy: the tarball has no $f" >&2; exit 2; }
done

echo "deploy: building $sha"
labels=(--label "org.opencontainers.image.revision=$sha" --label "org.opencontainers.image.created=$at")
mkdir -p "$HOME/build/logs"
log="$HOME/build/logs/$sha.log"
find "$HOME/build/logs" -name '*.log' -mtime +14 -delete
build() { # target or "" for the gateway, then the tag
  local file=rust.Dockerfile args=(--target "$1")
  [ -z "$1" ] && file=gateway.Dockerfile args=()
  nice -n 10 podman build --cpu-shares 512 "${args[@]}" -f "$src/infra/docker/$file" "${labels[@]}" -t "$2" "$src" >>"$log" 2>&1 ||
    { echo "deploy: building $2 failed, the end of $log:" >&2; tail -40 "$log" >&2; exit 1; }
}
for app in "${rust[@]}"; do build "$app" "localhost/peerku-$app:$sha"; done
build "" "localhost/peerku-gateway:$sha"
echo "deploy: images built"

# Every container already running this commit's images means there is nothing to do; looking at the
# containers, not the :live tags, lets a run cut off after retagging be finished by the retry.
done=1
for u in "${units[@]}"; do [ "$(running "$(container "$u")")" = "$(imgid "$(image "$u"):$sha")" ] || done=; done
if [ -n "$done" ]; then
  echo "deploy: already runs $sha"
  printf '%s %s\n' "$sha" "$at" >"$state"
  exit 0
fi

declare -A prev
for app in "${apps[@]}"; do prev[$app]="$(imgid "localhost/peerku-$app:live")"; done
for app in "${apps[@]}"; do podman tag "localhost/peerku-$app:$sha" "localhost/peerku-$app:live"; done

# Units report ready only once their health check passes (Notify=healthy), so restart waits for it.
up() { systemctl --user restart "$1.service" && systemctl --user is-active --quiet "$1.service"; }
for u in "${units[@]}"; do
  if ! up "$u"; then
    echo "deploy: $u did not come up on $sha, rolling back" >&2
    # only the unit's state reaches CI; its log is on the server (journalctl --user -u $u)
    systemctl --user show "$u.service" -p ActiveState -p SubState -p Result -p ExecMainStatus -p NRestarts --no-pager >&2 || true
    for app in "${apps[@]}"; do
      [ -n "${prev[$app]}" ] && podman tag "${prev[$app]}" "localhost/peerku-$app:live"
    done
    if [ -n "${prev[gateway]}" ]; then
      for v in "${units[@]}"; do systemctl --user restart "$v.service" || true; done
    fi
    exit 1
  fi
done
for app in "${apps[@]}"; do
  [ -n "${prev[$app]}" ] && [ "${prev[$app]}" != "$(imgid "localhost/peerku-$app:live")" ] && podman tag "${prev[$app]}" "localhost/peerku-$app:previous"
done
printf '%s %s\n' "$sha" "$at" >"$state"
echo "deploy: live on $sha"

# Keep the 5 newest images per app and anything younger than 14 days; live and previous always stay.
# The deploy is done by now, so a pruning error is reported and never fails it.
prune() {
  local app repo keep
  for app in "${apps[@]}"; do
    repo="localhost/peerku-$app"
    keep="$(for t in live previous; do imgid "$repo:$t"; done)"
    podman images --format json --filter "reference=$repo" |
      jq -r --argjson cutoff "$(($(date +%s) - 14 * 86400))" '
        sort_by(-.Created) | to_entries[] | select(.key >= 5 and .value.Created < $cutoff) | .value.Id' |
      while read -r img; do
        grep -qx "$img" <<<"$keep" && continue
        podman rmi --force "$img" >/dev/null 2>&1 && echo "deploy: pruned ${img:0:12}" || true
      done
  done
  podman image prune --force --filter "until=336h" >/dev/null 2>&1 || true
}
prune || echo "deploy: pruning failed, old images left in place" >&2
