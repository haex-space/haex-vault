// Part of `pnpm check:extensions` (spec 131 FR-004): a document that answers late gets several shim
// inits and keeps the port of the last one. haex-vault must end up on that port too, or the
// extension never learns that the controller is its own again.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { setTimeout as sleep } from 'node:timers/promises'

import { createFrameShimChannel } from '../src/lib/extensions/frame-shim-channel.ts'

test('two queued shim inits leave haex-vault on the port the shim kept', async () => {
  const ports: MessagePort[] = []
  const target = {
    postMessage: (_message: unknown, _origin: string, moved: MessagePort[]) =>
      ports.push(moved[0]!),
  }
  const channel = createFrameShimChannel(5, () => {})
  channel.start(target, [])
  while (ports.length < 2) await sleep(1)

  // The shim takes each init in turn: it answers on the new port and closes the one before.
  ports.forEach((port, index) => {
    port.postMessage({ type: 'hello', fresh: index === 0 })
    if (index < ports.length - 1) port.close()
  })
  await sleep(20)

  const received: unknown[] = []
  ports.at(-1)!.onmessage = (event) => received.push(event.data)
  channel.post({ type: 'controller', held: false })
  await sleep(20)
  channel.close()
  for (const port of ports) port.close()

  assert.deepEqual(received, [{ type: 'controller', held: false }])
})
