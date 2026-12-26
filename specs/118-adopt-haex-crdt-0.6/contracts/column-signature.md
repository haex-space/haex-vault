# Contract: column signature

What `DeviceSigner::sign_column` returns and `verify_column` accepts. The crate stores the bytes as lowercase hex in
the row's signature map and ships that string as `ColumnChange::sig`.

## Bytes

| Offset | Length | Content                                                               |
| ------ | ------ | --------------------------------------------------------------------- |
| 0      | 1      | Format version, `0x01`                                                |
| 1      | 32     | x-only public key of the signing device (BIP-340)                     |
| 33     | 64     | BIP-340 Schnorr signature over `SHA-256("haex-column/v1" ‖ preimage)` |

`preimage` is the crate's canonical column preimage (`column_sig_preimage`): table, row key, column, HLC and value,
each with a big-endian `u32` length prefix. The tag is the `Domain::Column` tag of `sync/signing.rs`.

## Verdicts

| Input                                                                                   | Verdict         |
| --------------------------------------------------------------------------------------- | --------------- |
| Not a JSON string, not hex, wrong length, or a version byte other than `0x01` or `0x02` | `Invalid`       |
| Public key not among the trusted signers                                                | `UnknownSigner` |
| HLC origin UUID does not match the device UUID bound to the public key                  | `Invalid`       |
| Public key of a removed device, and the preimage's HLC is beyond `limit_hlc`            | `Invalid`       |
| Signature does not verify                                                               | `Invalid`       |
| Otherwise                                                                               | `Valid`         |

HLCs compare with `haex_crdt::compare_hlc_strings`. The UUID in the HLC origin is bound to the signing key by the
effective device list, so a trusted key cannot attribute a change to another device. Pre-0.6 parked changes whose
origin key is unavailable remain in the legacy tables until they can be handled without breaking that binding. A
change without a signature never reaches the provider; the crate refuses it.

## Format `0x02`: attested column (R12)

A device signs a column whose HLC origin is another device of the vault as `0x02`. The layout is the same; only the
version byte and the tag differ.

| Offset | Length | Content                                                                      |
| ------ | ------ | ---------------------------------------------------------------------------- |
| 0      | 1      | Format version, `0x02`                                                       |
| 1      | 32     | x-only public key of the vouching device (BIP-340)                           |
| 33     | 64     | BIP-340 Schnorr signature over `SHA-256("haex-column-attest/v1" ‖ preimage)` |

The tag is the `Domain::ColumnAttestation` tag of `sync/signing.rs`. The preimage is the same canonical column
preimage, so the HLC in it is the author's and does not change. A signature of one format never verifies as the other.

| Input (format `0x02`)                                                    | Verdict         |
| ------------------------------------------------------------------------ | --------------- |
| Vouching public key not among the trusted signers                        | `UnknownSigner` |
| HLC origin is not known on the effective device list (`0/1` excepted)    | `UnknownSigner` |
| Vouching public key belongs to a removed device, whatever the HLC        | `Invalid`       |
| HLC origin equals the device UUID bound to the vouching key              | `Invalid`       |
| HLC origin is removed and the preimage's HLC is beyond its removal limit | `Invalid`       |
| Signature does not verify under the attestation tag                      | `Invalid`       |
| Otherwise                                                                | `Valid`         |

**Added-column baseline** (amendment of 2026-12-17, commit `011e5a916`): haex-crdt gives the default of a column added by
`ALTER TABLE ... ADD COLUMN` the HLC `0/1` on every row the table already holds. No device wrote it, and its node part
names no device. A device signs it with `0x02` without looking up an author, and a verifier looks up none either. A
removed device does not vouch for it (`Invalid`); the other rows of the table above apply unchanged.

`sign_column` reads the HLC from the preimage: this device's origin gives `0x01`; another known device gives `0x02`. A
preimage without a readable HLC origin is an error of the provider, so nothing is signed. It must not fall back to `0x01`
for an origin that cannot be bound to a device, since `0x01` requires the signer and HLC author to match.

For `0x02`, when an effective list exists it must include the HLC author, whether active or removed. If that author is
removed, its removal limit still applies to the HLC; an active vouching device cannot make a post-removal value valid.
An old store can have foreign values before it has any valid device list. During its one-time signature upgrade, the
provider may attest those values provisionally so opening the store can finish. Readers report the author as
`UnknownSigner` and hold the value until a valid list names that author; the provider refuses further unknown-author
attestations once an effective list exists.
