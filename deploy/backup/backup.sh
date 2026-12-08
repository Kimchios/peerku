#!/usr/bin/env bash
# Nightly database backup, run by peerkuBackup.timer. Dumps the peerku database inside its
# container into ~/backup/db, checks the dump reads back, keeps 14 days, then copies it to R2
# when ~/apps/backup/r2.env exists. Installed by deploy/setup/user.sh at ~/apps/backup/backup.sh.
set -Eeuo pipefail
# dumps hold public keys, memberships and queued ciphertext: owner only
umask 077
export XDG_RUNTIME_DIR="/run/user/$(id -u)"
# pinned by digest, the same as peerkuPostgres.container's
pg=docker.io/library/postgres:17-alpine@sha256:f9cf3e1f0066f0eb0c48707d864f0ac5941e9ff454a072077d97a4d278d07d73
rclone=docker.io/rclone/rclone:1.76.0@sha256:075cf0e4e0f623996646cfb8a434c71cb4fcfe75bbbe27ccbb296ca04a7cd260
dir="$HOME/backup/db"
r2env="$HOME/apps/backup/r2.env"
name="peerku-$(date -u +%Y%m%dT%H%M%SZ).dump"
part="$dir/.$name.part"
mkdir -p "$dir"
trap 'rm -f "$part"' EXIT

podman exec peerku-postgres sh -c 'PGPASSWORD="$POSTGRES_PASSWORD" exec pg_dump -U "$POSTGRES_USER" -d peerku -Fc' >"$part"
# a dump pg_restore can't read back is not a backup
podman run --rm --network none -i "$pg" pg_restore --list >/dev/null <"$part"
mv "$part" "$dir/$name"
find "$dir" -maxdepth 1 -name 'peerku-*.dump' -mtime +13 -delete
echo "backup: $name, $(du -h "$dir/$name" | cut -f1)"

if [ ! -f "$r2env" ]; then
  echo "backup: $r2env is missing, so this dump is only on this server" >&2
  exit 1
fi
# r2.env must define the r2c crypt remote: the copy is encrypted before it leaves the server
grep -q '^RCLONE_CONFIG_R2C_TYPE=crypt$' "$r2env" || { echo "backup: no r2c crypt remote in $r2env, refusing to upload a plain dump" >&2; exit 1; }
r2() { podman run --rm --env-file "$r2env" -v "$dir:/data:ro" "$rclone" "$@"; }
r2 copyto --s3-no-check-bucket "/data/$name" "r2c:$name"
r2 delete --s3-no-check-bucket --min-age 30d "r2c:"
echo "backup: copied to r2c:$name, removed copies older than 30 days"
