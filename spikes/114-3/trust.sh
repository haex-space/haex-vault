#!/usr/bin/env bash
# Accepts the trust prompt for the folder $1 once, then exits the interactive session.
cd "$1" && ( sleep 6; printf '\033[B'; sleep 1; printf '\r'; sleep 6; printf '/exit\r'; sleep 4 ) \
  | timeout 30 script -qfec "claude --model haiku" /dev/null >/dev/null 2>&1; true
