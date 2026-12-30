# Quickstart

1. **Unit:** `cargo test --lib extensions::backend::unattended`, `extensions::background_runs` and
   `extensions::agent_tools`.
2. **Tool:** install a bundle with a backend tool, open no window of it, ask the agent to use it. The result is in the chat.
3. **Refusal:** let the tool ask for something not granted. No question appears; the extension's log names the refusal.
4. **Background:** install a bundle with `background: true`. The settings show the switch on and, after opening the vault, a
   run. Switch it off; no further run.
5. **Lock:** lock the vault during a long run; it ends.
