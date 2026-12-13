import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { processEmbeddingBatch } from '../index.js'

function fixture(name) {
  return fileURLToPath(new URL(`../tests/fixtures/embedding-batch/${name}`, import.meta.url))
}

test('processEmbeddingBatch exposes staged COPY paths and failure counts after validation', async t => {
  const outputDirectory = await mkdtemp(join(tmpdir(), 'vurst-embedding-'))
  t.after(() => rm(outputDirectory, { recursive: true, force: true }))
  const options = {
    outputDirectory,
    manifestPath: fixture('batch.csv'),
    inputPaths: ['first.jsonl', 'failed.jsonl', 'second.jsonl'].map(fixture),
    jobType: 'posts',
    records: 3,
    chunkSize: 1000,
  }
  await assert.rejects(processEmbeddingBatch({ ...options, inputPaths: [fixture('failed.jsonl')] }),
    /missing submitted rows/)
  assert.deepEqual(await processEmbeddingBatch(options), {
    files: [{ path: join(outputDirectory, '000000.copy'), rows: 2 }],
    failedRows: 1,
  })
})
