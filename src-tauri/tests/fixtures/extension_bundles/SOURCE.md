# Source of the bundle test vectors (spec 017, T012; spec 018, T012)

Copied unchanged from [haex-space/vault-sdk](https://github.com/haex-space/vault-sdk) at
`517402a94c7c2b5f2093f38e3930f4019ddbba8d` (release 5.1.0, after haex-space/vault-sdk#94), path
`test-vectors/bundles/`. `README.md` and `expected.json` are part of the copy.

The vectors are generated there by `scripts/generate-bundle-vectors.mjs`; never edit them here. To
update, regenerate in vault-sdk, merge, copy the folder again and change the SHA above.

`good-notes-like.xt` alone is newer: copied unchanged from vault-sdk at
`3a613164919529ad6e83727942c5d54b8944028c` (haex-space/vault-sdk#139), where its `tags` table has a
single-column key, which haex-crdt 0.6 requires (spec 118). The rest of the folder stays at the SHA above.

Every vector is signed with public test keys whose private halves are derived from public seeds (see
`README.md`). They are no secret and must never be trusted outside these tests.
