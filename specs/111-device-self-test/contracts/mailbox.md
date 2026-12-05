# Contract: the private channel

The mailbox is a component of the server's repository (`haex-space`, to be pinned by revision when it exists). This
repository fixes what the app sends and shows. Until the mailbox exists, the page disables the private channel and says why.

## Request

`POST https://<mailbox host on haex.space>/selftest/reports`, `Content-Type: application/json`, body at most 2 MiB:

```text
{
  v: 1,
  ephemeralPubkey: string,   // hex, the sender's one-time NIP-44 key
  wrappedKey: string,        // the 32-byte content key sealed to the project's public key with NIP-44
  nonce: string,             // hex, 12 bytes
  ciphertext: string,        // base64, ChaCha20-Poly1305 over the gzip of the report JSON
}
```

No header or field identifies the person, the vault or the device. The app sends no cookie and no token.

## Response

- `201 { receipt: string }`: an opaque id the page shows and the person can quote.
- `413`: too large; the app offers to send without the log lines, or to save.
- `429`: rate limit; the page says so and offers to try later.
- Any other status, a timeout or no network: nothing is stored, the page says so, the report stays saved on the device.

## What the server must do

Store the body as received, never decrypt it (it cannot: only the project holds the private key), enforce the size and rate
limits, and answer with a receipt. It holds only ciphertext and a wrapped key, so whoever runs it cannot read a report
(SC-013). The key pair is made and kept by the project; the public key is a constant of the app.
