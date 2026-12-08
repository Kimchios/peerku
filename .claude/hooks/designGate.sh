#!/bin/sh
# Blocks edits to UI, UX or copy files until DESIGN.md has been read with the Read tool in this session.
input=$(cat)
file=$(printf '%s' "$input" | jq -r '.tool_input.file_path // .tool_input.notebook_path // empty')
transcript=$(printf '%s' "$input" | jq -r '.transcript_path // empty')
[ -n "$file" ] || exit 0

# the client, the server's user facing error copy, the dashboard, the README and the client guide
printf '%s' "$file" | grep -Eq '/clients/peerku/src/|/services/edge-agent/src/dispatch\.rs$|/infra/observability/grafana/|/Peerku[^/]*/README\.md$|/docs/client\.md$' || exit 0

if [ -n "$transcript" ] && [ -f "$transcript" ] && grep -Eq '"name":"Read","input":\{"file_path":"[^"]*/DESIGN\.md"' "$transcript"; then
  exit 0
fi

jq -n --arg f "$file" '{hookSpecificOutput: {hookEventName: "PreToolUse", permissionDecision: "deny",
  permissionDecisionReason: ("\($f) is UI, UX or copy. Read DESIGN.md in full with the Read tool first (it is binding and not loaded by default), then retry.")}}'
