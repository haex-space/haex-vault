#!/usr/bin/env bash
# Spike 114 S4 (throwaway): attaching to one codex app-server.
codex app-server --listen ws://127.0.0.1:47561 &                      # or unix://<short path>
codex --remote ws://127.0.0.1:47561 'Reply only with the word OK.'    # the TUI, in a terminal
node client.mjs ws://127.0.0.1:47561 b.log '[["list"],["resume","latest"],["wait",45],["turn","Reply only with the word FROMB."],["wait",40]]'
node client.mjs ws://127.0.0.1:47561 a.log '[["list"],["resume","latest"],["turn","Reply only with the word FROMA."],["wait",8]]'
node client.mjs "stdio:codex app-server proxy --sock <path>" p.log '[["list"]]'   # no answer in the test
