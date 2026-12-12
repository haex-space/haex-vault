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

| Input                                                                        | Verdict         |
| ---------------------------------------------------------------------------- | --------------- |
| Not a JSON string, not hex, wrong length, or unknown version byte            | `Invalid`       |
| Public key not among the trusted signers                                     | `UnknownSigner` |
| Public key of a removed device, and the preimage's HLC is beyond `limit_hlc` | `Invalid`       |
| Signature does not verify                                                    | `Invalid`       |
| Otherwise                                                                    | `Valid`         |

HLCs compare with `haex_crdt::compare_hlc_strings`. A change without a signature never reaches the provider; the crate
refuses it.
