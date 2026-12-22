import assert from 'node:assert/strict'
import { utimesSync } from 'node:fs'
import { describe, it } from 'node:test'
import { deviceFiles } from './device-files.ts'

describe('deviceFiles on Linux', () => {
  it('reads the modification time the device gives a file', () => {
    const files = deviceFiles('haex-device-files-test-', {})
    try {
      files.write('x.txt', 'eins')
      const stamp = new Date('2026-01-02T03:04:05Z')
      utimesSync(files.path('x.txt'), stamp, stamp)
      assert.equal(files.modifiedMs('x.txt'), stamp.getTime())
    } finally {
      files.remove()
    }
  })

  it('names the files below a folder that hold any of the texts', () => {
    const files = deviceFiles('haex-device-files-test-', {})
    try {
      files.write('a.txt', 'nichts')
      files.write('created/nested.txt', 'nested')
      assert.equal(files.read('created/nested.txt'), 'nested')
      files.tree('sub', 1, 1)
      files.write('sub/d0/f0-0.txt', 'Hallo aus dem verschlüsselten Ordner')
      files.write(
        'sub/d0/b.bin',
        Buffer.from([0, 1, 2, 0x66, 0x69, 0x6c, 0x6d, 3]),
      )
      assert.deepEqual(files.containing('sub', ['verschlüsselten', 'film']), [
        'sub/d0/b.bin',
        'sub/d0/f0-0.txt',
      ])
      assert.deepEqual(files.containing('', ['Tresor']), [])
      files.delete('a.txt')
      files.delete('a.txt')
      assert.equal(files.files().includes('a.txt'), false)
    } finally {
      files.remove()
    }
  })
})
