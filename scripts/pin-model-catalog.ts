/**
 * Pins every model of the chat catalog to the current commit of its Hugging Face repository
 * (DEPS-1 of #1336): writes `hf_revision`, `size_bytes` and `sha256` of each model file into
 * `src-tauri/src/catalog/model_catalog.json`. The values come from the Hugging Face API, so nothing
 * is downloaded. The drafters keep their own pins (spec 079 research R2).
 *
 *   node scripts/pin-model-catalog.ts
 *
 * Review the diff afterwards: a new commit can bring a re-quantized file.
 */
import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'

const API = 'https://huggingface.co/api/models'
const CATALOG = resolve(
  import.meta.dirname,
  '../src-tauri/src/catalog/model_catalog.json',
)

interface Model {
  id: string
  hf_repo: string
  hf_filename: string
  hf_revision?: string
  size_bytes?: number
  sha256?: string
}

interface PathInfo {
  path: string
  size: number
  lfs?: { oid: string; size: number }
}

async function json<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await fetch(url, init)
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`)
  return (await response.json()) as T
}

/** Commit SHA, size and SHA-256 of `model`'s file at the head of `main`. */
async function pin(model: Model) {
  const { sha } = await json<{ sha: string }>(
    `${API}/${model.hf_repo}/revision/main`,
  )
  const [info] = await json<PathInfo[]>(
    `${API}/${model.hf_repo}/paths-info/${sha}`,
    {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ paths: [model.hf_filename] }),
    },
  )
  if (!info?.lfs)
    throw new Error(
      `${model.id}: ${model.hf_filename} is no LFS file at ${sha}`,
    )
  return { hf_revision: sha, size_bytes: info.lfs.size, sha256: info.lfs.oid }
}

const catalog = JSON.parse(readFileSync(CATALOG, 'utf8')) as {
  models: Model[]
}
for (const model of catalog.models) {
  const current = await pin(model)
  if (current.hf_revision !== model.hf_revision)
    console.log(
      `${model.id}: ${model.hf_revision ?? '-'} -> ${current.hf_revision}`,
    )
  Object.assign(model, current)
}
writeFileSync(CATALOG, `${JSON.stringify(catalog, null, 2)}\n`)
