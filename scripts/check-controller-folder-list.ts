// Part of `pnpm check:controller` (spec 131): up and row moves of the folder dialog.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { moveIndex, parentFolder } from '../src/lib/files/folderTrail.ts'

test('up goes to the parent until a place or drive, then to the overview', () => {
  const roots = ['/home/u', '/media/stick']
  assert.equal(parentFolder('/home/u/a/b', roots), '/home/u/a')
  assert.equal(parentFolder('/home/u/a/', roots), '/home/u')
  assert.equal(parentFolder('/home/u', roots), null)
  assert.equal(parentFolder('/home/u/', roots), null)
  // Started outside every place: up to the file system root, then the overview.
  assert.equal(parentFolder('/opt', roots), '/')
  assert.equal(parentFolder('/', roots), null)
})

test('up works with Windows paths', () => {
  assert.equal(parentFolder('C:\\Users\\u', ['D:\\']), 'C:\\Users')
  assert.equal(parentFolder('C:\\Users', ['D:\\']), 'C:\\')
  assert.equal(parentFolder('C:\\', ['D:\\']), null)
  assert.equal(parentFolder('D:\\', ['D:\\']), null)
})

test('a backslash is part of a POSIX folder name', () => {
  assert.equal(parentFolder('/tmp/report\\draft', []), '/tmp')
  assert.equal(parentFolder('/tmp/a\\', []), '/tmp')
})

test('a step moves through the rows and leaves the list at its ends', () => {
  assert.equal(moveIndex(0, 'down', 3, 5), 1)
  assert.equal(moveIndex(2, 'down', 3, 5), null)
  assert.equal(moveIndex(0, 'up', 3, 5), null)
  assert.equal(moveIndex(10, 'pageDown', 100, 8), 18)
  assert.equal(moveIndex(3, 'pageUp', 100, 8), 0)
  assert.equal(moveIndex(1, 'left', 3, 5), null)
})
