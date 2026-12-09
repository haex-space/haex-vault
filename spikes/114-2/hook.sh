#!/usr/bin/env bash
# Spike 114 S2: logs the hook payload, waits HOOK_DELAY seconds, then answers.
# usage: hook.sh <event> <delay-seconds>
event=$1; delay=$2; log="$(dirname "$0")/hook.log"
payload=$(cat)
start=$(date +%s.%N)
printf '%s start %s delay=%s keys=%s session=%s\n' "$(date +%T.%N)" "$event" "$delay" \
  "$(jq -c 'keys' <<<"$payload")" "$(jq -r '.session_id // "-"' <<<"$payload")" >> "$log"
printf '%s\n' "$payload" >> "$(dirname "$0")/payloads.jsonl"
sleep "$delay"
case $event in
  PermissionRequest)
    out='{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}' ;;
  Stop)
    if [ "$(jq -r '.stop_hook_active' <<<"$payload")" = true ]; then out='{}'; else
    out='{"decision":"block","reason":"New instruction from the phone: create the file second.txt containing the word SECOND, then stop."}'; fi ;;
  *) out='{}' ;;
esac
printf '%s end %s after %.1fs out=%s\n' "$(date +%T.%N)" "$event" "$(echo "$(date +%s.%N) - $start" | bc)" "$out" >> "$log"
printf '%s\n' "$out"
