#!/usr/bin/env bash
# usage: run.sh <name> <mode: cli|vscode> <perm-delay> <perm-timeout|default> <stop: yes|no>
set -u
D=$(cd "$(dirname "$0")" && pwd); name=$1 mode=$2 delay=$3 tmo=$4 stop=$5
W=$D/runs/$name; rm -rf "$W"; mkdir -p "$W/proj"; cd "$W/proj"; git init -q .
t=""; [ "$tmo" != default ] && t=",\"timeout\":$tmo"
st=""; [ "$stop" = yes ] && st=",\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"$D/hook.sh Stop 2\"}]}]"
cat > "$W/settings.json" <<J
{"hooks":{"PermissionRequest":[{"matcher":"*","hooks":[{"type":"command","command":"$D/hook.sh PermissionRequest $delay"$t}]}]$st}}
J
prompt="Use the Write tool to create the file first.txt containing the word FIRST. Then stop."
cp "$D/hook.sh" "$W/hook.sh"; sed -i "s#$D/hook.sh#$W/hook.sh#g" "$W/settings.json"
echo "$(date +%T) $name mode=$mode delay=$delay timeout=$tmo stop=$stop" > "$W/run.log"
if [ "$mode" = vscode ]; then
  timeout "${RUN_LIMIT:-600}" python3 -I "$D/vscode_driver.py" /home/haex/.vscode-oss/extensions/anthropic.claude-code-2.1.337-linux-x64/resources/native-binary/claude \
    "$W/proj" "$W/settings.json" "$prompt" "$W/run.log"
else
  limit=$(( ${delay%.*} + 240 ))
  ( sleep 6; printf '\033[B'; sleep 1; printf '\r'; sleep "$limit" ) | timeout "$limit" script -qfec \
    "claude --model haiku --setting-sources project,local --settings $W/settings.json --permission-mode default '$prompt'" \
    "$W/screen.log" >/dev/null 2>&1 &
  pid=$!
  for _ in $(seq 1 "$limit"); do
    sleep 1
    if [ "$stop" = yes ]; then [ -f second.txt ] && break; else [ -f first.txt ] && { sleep 5; break; }; fi
  done
  sleep 5; kill $pid 2>/dev/null; pkill -f "settings $W/settings.json" 2>/dev/null
fi
echo "files: $(ls "$W/proj" | tr '\n' ' ')" >> "$W/run.log"
for f in "$W"/proj/*.txt; do [ -f "$f" ] && echo "$(basename "$f"): $(cat "$f")" >> "$W/run.log"; done
cat "$W/run.log"; cat "$W/hook.log" 2>/dev/null
