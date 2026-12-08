#!/usr/bin/env bash
# Runs a command up to 3 times, 15 seconds apart. For network steps in CI only: a test or lint
# failure must never go through this, or a real failure would be retried away.
set -uo pipefail
for attempt in 1 2 3; do
  "$@" && exit 0
  code=$?
  [ "$attempt" = 3 ] && exit "$code"
  echo "retry: '$1' failed with $code, attempt $((attempt + 1)) of 3 in 15s" >&2
  sleep 15
done
