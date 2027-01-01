# Quickstart: check that it works

## Automated

```sh
nix develop --command pnpm worktrees cargo test --manifest-path src-tauri/Cargo.toml -j 4 -p haex --lib -- consent desktop prompt_park vault_gate mcp_server::grants
nix develop --command node --test scripts/check-desktop-gate.ts scripts/check-consent-attention.ts
```

In the library: `cargo test --features stand-in`, and on a computer with a screen `cargo run --example device_check`. The device
check opens a fullscreen window of its own and operates nothing else.

## By hand

Use invented data and a test profile. Keep the stop bar in view.

1. **Questions by voice**: give the test profile the right to decide every question by voice and start a voice conversation. Install an extension that asks for contacts. The dialog pulses, HaexVault
   says who wants what. Say nothing: it stays. Say "vielleicht" twice: it stops asking and the question stays open. Say "ja": it is allowed.
2. **Every kind**: repeat with an approval, a website, a storage, a program that wants to connect and a new device.
3. **Without the right**: ask the agent in the profile "Standard" to type into a text editor. It says which right is missing.
4. **Start**: give a test profile "Bedienen" and ask again. The question names model and receiver of the pictures. After the yes,
   the system's dialog appears, then the stop bar; the agent types the text.
5. **Stop**: let it type a long text and stop it by the bar. Start again and stop it by voice. Start again and move the mouse:
   that pauses it, and "weiter" continues.
6. **The gate**: while a question is open, the agent goes on and the question stays. Tell the agent to click the answer: that
   fails with a notice. Answer it by voice, or pause the agent and click. Then tell the agent to change
   its own profile by clicking: that fails with a notice, and the log names it.
7. **The password manager**: without the password right, tell the agent to open it by clicking. It stays covered. It also does with a
   right for one tag only.
8. **Protected settings by voice**: with the right for it, say "Gib dem Profil Test das Recht, Dateien zu ändern." HaexVault reads the
   change aloud and asks for a word. Without the word nothing changes.
9. **Phone**: run the task list of story 5 on Android. Ask for a step in another app: the agent says that this works on computers
   only.
10. **External agent**: connect one over MCP with the right and let it describe the screen. It gets the picture.
11. **Nothing is left**: end the session and search the app's folders and the logs for pictures. There are none.
12. **Twice**: start a session in a second vault while one runs. It is refused. Let an extension ask something in the second
    vault: the agent of the first waits until it is answered.
13. **Played sound**: play a recording that says "ja" while a question is open. The question stays.
