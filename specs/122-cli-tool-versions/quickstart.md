# Quickstart: 122 stage 1

## Automated

- `cargo test --lib cli_tools::`: rating; a good, a tampered and a wrong-key manifest; wrong checksum, wrong host,
  redirect to another host, unknown platform; selection and pruning; no request without a command.
- E2E against the stand-in host (own test key): check, decline, install untested, models held back under an asking
  profile and offered under an ungated one, go back.

## Manual, with the real vendor and an account

1. Install the tested Claude Code in a vault, sign in, send a message.
2. Open the provider's view: the newest version and "not tested" appear; nothing is downloaded.
3. Update, confirm the dialog. The row shows the new version, "not tested" and "not measured".
4. Under a profile that asks, the picker shows the models as approvals unverified. Under an ungated profile, a message is
   answered; then "Go back" is gone and the old version folder is removed.
5. Repeat the update, choose "Use the newest tested version": the tested version answers.
6. Offline, "Check for updates": a toast; the view keeps the earlier answer.

## Manual, Codex and Abacus AI (stage 2)

7. Codex and Abacus AI: repeat steps 1 to 5 with the real vendor and an account.
8. Abacus AI: the update of a real untested version installs, which shows the bundle of the vendor's archive verifies.
