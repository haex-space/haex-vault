# Contract: the stream address (spec 109)

The address is the one of the local media server (spec 044, `contracts/media-server.md`): `http://127.0.0.1:<port>/<token>`
with a random port and a UUIDv4 token. Everything that contract says about methods, ranges, headers, chunks and the
end with the vault session holds here. This file lists only what is specific to extension frames.

## Whose

The token belongs to the frame that opened the stream (the media server's owner string is the frame id, which is what
ends the token with the frame). The token is the only key: the server cannot tell which frame or program sends a request,
so whoever holds the address can read the stream while it is open, and a frame that passes the address on passes the
access on. Whoever does not know the token gets `404`, as for any unknown token. A token is never reused and is not
derived from anything the frame or the extension can guess. The binding to the frame holds for the bridge calls: `close_stream`
with another frame's id finds nothing.

## What it serves

The file as it was opened (research R2):

- `Content-Length` and the total of `Content-Range` are the size read at opening, for the whole life of the stream.
- A range behind that size is `416` with that size; a range reaching past it is cut at it.
- If the file has grown, the extra bytes are never served; if it has shrunk, the bytes that remain are served and a
  read of a part that no longer exists ends the body early (the connection closes before `Content-Length`), which the
  client sees as a failed request.
- A file deleted from its folder is still served while the stream is open (the stream holds the file).
- A medium that is gone (an unplugged drive) ends the body with an error; the token is also released with the drive
  (`release_under`).
- `Content-Type` is the stream's `mimeType`.

## What ends it

`close_stream`, the end of the frame, a revoked permission (for a stream that a permission allowed), the release of
the drive the file lies on, and the end of the vault session. After any of these, every request is `404` and the file is
closed.

## Policy of the frame

The Content-Security-Policy of an extension frame adds the exact origin `http://127.0.0.1:<port>` to `media-src` and
`connect-src` and nothing else (FR-009, research R4). `img-src`, `script-src`, `frame-src` and every other directive
stay as they are, so a frame still cannot load or connect to any other address.

A development frame (spec 017 US12) keeps the policy of its own development server; the host does not change it.

## Per request memory

One buffer of 256 KiB per running request, whatever the size of the file or the range (spec 044 FR-013).
