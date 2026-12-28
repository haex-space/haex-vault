// A `tar.gz` of regular files, for scenarios that serve a package from this device.
import { gzipSync } from 'node:zlib'

export interface TarEntry {
  path: string
  content: string
  mode?: number
}

const BLOCK = 512

function header({ path, content, mode = 0o644 }: TarEntry): Buffer {
  const block = Buffer.alloc(BLOCK)
  const octal = (value: number, at: number, length: number) =>
    block.write(`${value.toString(8).padStart(length - 1, '0')}\0`, at)
  block.write(path, 0)
  octal(mode, 100, 8)
  octal(0, 108, 8)
  octal(0, 116, 8)
  octal(Buffer.byteLength(content), 124, 12)
  octal(0, 136, 12)
  block.write('        ', 148)
  block.write('0', 156)
  block.write('ustar\x0000', 257)
  const sum = block.reduce((total, byte) => total + byte, 0)
  block.write(`${sum.toString(8).padStart(6, '0')}\0 `, 148)
  return block
}

export function tarGz(entries: TarEntry[]): Buffer {
  const parts = entries.flatMap((entry) => {
    const body = Buffer.from(entry.content)
    const padding = (BLOCK - (body.length % BLOCK)) % BLOCK
    return [header(entry), body, Buffer.alloc(padding)]
  })
  return gzipSync(Buffer.concat([...parts, Buffer.alloc(2 * BLOCK)]))
}
