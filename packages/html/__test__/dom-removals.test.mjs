import { test } from 'node:test'
import assert from 'node:assert/strict'
import { extractDomRemovals, applyDomRemovalsToHtml } from '../index.js'

test('extractDomRemovals + applyDomRemovalsToHtml strips shared boilerplate', async () => {
  const removals = await extractDomRemovals(
    [
      Buffer.from(
        '<html><body><nav class="shared">Shared boilerplate text that should be removed from every page</nav><main><h1>A</h1><p>Article one</p></main></body></html>',
      ),
      Buffer.from(
        '<html><body><nav class="shared">Shared boilerplate text that should be removed from every page</nav><main><h1>B</h1><p>Article two</p></main></body></html>',
      ),
    ],
    { boilerplatePatterns: ['boilerplate'] },
  )
  assert.ok(
    removals.cssSelectorsToRemove.length > 0 || removals.htmlToRemove.length > 0,
    'expected at least one removal',
  )

  const cleaned = await applyDomRemovalsToHtml(
    Buffer.from('<main><p>Keep</p><aside>Drop</aside></main>'),
    { cssSelectorsToRemove: ['aside'], htmlToRemove: [] },
  )
  const html = cleaned.toString('utf8')
  assert.match(html, /Keep/)
  assert.doesNotMatch(html, /Drop/)
})

test('extractDomRemovals rejects oversized input', async () => {
  const oversized = Buffer.alloc(10 * 1024 * 1024 + 1, 0x20)
  await assert.rejects(extractDomRemovals([oversized]), /Input too large/)
})

test('applyDomRemovalsToHtml returns nothing for HTML over its limits', async () => {
  const html = Buffer.from(`${'<div>'.repeat(20)}text<aside>Drop</aside>`)
  const removals = { cssSelectorsToRemove: ['aside'], htmlToRemove: [] }
  assert.match((await applyDomRemovalsToHtml(html, removals)).toString('utf8'), /text/)
  assert.equal((await applyDomRemovalsToHtml(html, removals, { maxDepth: 10 })).length, 0)
})

test('extractDomRemovals learns nothing from pages over its limits', async () => {
  const page = (title) =>
    Buffer.from(
      `<nav class="shared">Shared boilerplate text that should be removed</nav><h1>${title}</h1>${'<div>'.repeat(20)}text`,
    )
  const options = { boilerplatePatterns: ['boilerplate'] }
  const learned = await extractDomRemovals([page('A'), page('B')], options)
  assert.ok(learned.cssSelectorsToRemove.length + learned.htmlToRemove.length > 0)
  assert.deepEqual(await extractDomRemovals([page('A'), page('B')], { ...options, maxDepth: 10 }), {
    cssSelectorsToRemove: [],
    htmlToRemove: [],
  })
})
