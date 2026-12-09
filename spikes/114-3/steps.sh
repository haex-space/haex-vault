#!/usr/bin/env bash
# Spike 114 S3 (throwaway): the steps run by hand, in a trusted scratch folder with
# .claude/settings.json = {"worktree":{"bgIsolation":"none"}} (only for the open cases).
# Closed: a session made with `claude -p`, then resumed in the background.
id=$(claude -p --model haiku --output-format json "Remember the word ALPHA. Reply only OK." | jq -r .session_id)
claude --bg --resume "$id" --model haiku --permission-mode acceptEdits "Write the word I asked you to remember into word.txt, nothing else."
claude agents --json --all
# Open in a terminal: an interactive session with a fixed id stays open (pty via `script`), then:
#   claude --bg --resume <its id> ...   -> "is open in another Claude Code process, so this started a copy as <id>"
# Open in VS Code: the extension's binary (CLAUDE_CODE_ENTRYPOINT=claude-vscode, --input-format stream-json,
#   --session-id <id>) holds the session open on a fifo, then the same --bg --resume.
