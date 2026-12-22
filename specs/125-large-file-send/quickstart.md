# Quickstart: check that it works

## Automated

```sh
nix develop --command pnpm worktrees cargo test -j 4 -p haex --lib -- files::transfer files::share chat::peer
nix develop --command pnpm check:files
nix develop --command pnpm check:chat-state
nix develop --command pnpm check:templates
```

End to end: `scripts/e2e/scenarios/chat-share-large-file.test.ts` (two vaults) and
`scripts/e2e/scenarios/files-copy-resume.test.ts`. They run on `main` or through `workflow_dispatch`.

The end-to-end run uses a sparse file just above the chat limit, so it does not fill the disk of the runner.

## By hand

Two vaults on two devices that have each other as contacts, and a file of at least 4 GiB.

1. **Share**: attach the file in the conversation. The dialog names the file, the contact and that both vaults must be
   online. Confirm. The card appears on both sides. No file or contact was picked twice.
2. **Open and copy**: on the other side open a video from the card, then copy it to a folder. Compare the checksums.
3. **Not reachable**: close the sender's vault and use the card. It says that the sender is not reachable.
4. **Break**: start the copy, switch the network off at half, wait a minute, switch it on. The transfer says that it
   waits, goes on within 30 seconds and does not start over.
5. **Changed file**: break the copy again, change the file on the sender's side, go on. The transfer says that the file
   has changed; no part file stays in the target folder.
6. **End**: choose "Freigabe beenden" on the sender's card. The other side learns on the next use that the file is no
   longer shared.
7. **Closed vault**: close the recipient's vault during a copy and open it again. The copy is listed as interrupted;
   "Fortsetzen" goes on where it stopped.
8. **Older version**: send a card to a vault on the last release. It shows the readable text.
9. **Android**: 1 to 7 with a phone on one side, then on the other. When the phone shares, HaexVault's own picker opens.
