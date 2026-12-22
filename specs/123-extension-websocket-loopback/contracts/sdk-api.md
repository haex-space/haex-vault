# Contract: the extension SDK surface (vault-sdk repository)

Shipped by a separate vault-sdk PR and release, after delivery D lands in the host. TypeScript, modelled on
`src/api/shell.ts`.

```ts
interface WebSocketOptions {
  protocols?: string[];
  headers?: Record<string, string>;
}

interface HaexSocket {
  readonly protocol: string; // what the server chose, "" if nothing
  send(data: string | Uint8Array): Promise<void>;
  close(code?: number, reason?: string): Promise<void>;
  onMessage(cb: (data: string | Uint8Array) => void): () => void;
  onClose(cb: (code: number, reason: string) => void): () => void;
  onError(cb: (reason: SocketErrorReason) => void): () => void;
}

type SocketErrorReason =
  | "denied" | "refused_address" | "handshake_failed" | "timed_out" | "limit";

client.web.socket: {
  readonly supported: boolean; // false on a host that answers 8000 to open
  open(url: string, options?: WebSocketOptions): Promise<HaexSocket>;
}
```

- `open` rejects with the bridge error (1004 is handled by the existing permission-wait flow, so the call repeats after
  the answer, as `web.fetch` does).
- The SDK acknowledges every `web:socket-message` after its listeners ran, in one `extension_web_socket_ack` per
  socket per tick, and stops acknowledging when the host answers 8000 to `ack` (the shell's `ackUnsupported`).
- Early events: the frame's event queue in HaexVault's window hands the events of a handle to the page only after
  the answer of its `open` (a connection that reads at once can emit before the answer is on the port), so none comes
  first; a page that loaded anew gets none of the page before it. The SDK still installs one dispatcher for
  `web:socket-*` events before the first `open`. Events for a handle it does not know yet, and messages or a close that
  arrive before the extension's first `onMessage`/`onClose`, are held (at most the host's window of 32 messages and
  4 MiB, plus one terminal event) and delivered in order when `open` resolves or the listener is registered. The
  acknowledgement follows delivery, so the held messages stay inside the host's window and nothing is dropped.
- `onMessage` delivers a `string` for a text message and a `Uint8Array` for a binary one.
- The SDK registers its event handler before the extension's own, as the shell does (`shell.ts:60-62`), so an
  acknowledgement never comes before delivery.
