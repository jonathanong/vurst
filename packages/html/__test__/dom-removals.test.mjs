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
  const removals = { cssSelectorsToRemove: ['aside'], htmlToRemove: [] }
  const apply = async (html, options, learned = removals) =>
    (await applyDomRemovalsToHtml(html, learned, options)).toString('utf8')

  const deep = Buffer.from(`${'<div>'.repeat(20)}text<aside>Drop</aside>`)
  assert.match(await apply(deep), /text/)
  assert.equal(await apply(deep, { maxDepth: 10 }), '')

  const slow = Buffer.from(`text${'<div>'.repeat(2000)}`)
  assert.equal(await apply(slow, { maxDepth: 5000 }), '')
  assert.match(await apply(slow, { maxDepth: 5000, maxWorkPerByte: 1000 }), /text/)

  // Without selectors the page is not parsed, so no limit applies.
  const snippets = { cssSelectorsToRemove: [], htmlToRemove: ['<aside>Drop</aside>'] }
  assert.match(await apply(deep, { maxDepth: 10 }, snippets), /text$/)
})

test('extractDomRemovals learns nothing from pages over its limits', async () => {
  const learnsFrom = async (divs, options) => {
    const page = (title) =>
      Buffer.from(
        `<nav class="shared">Shared boilerplate text that should be removed</nav><h1>${title}</h1>${'<div>'.repeat(divs)}text`,
      )
    const learned = await extractDomRemovals([page('A'), page('B')], {
      boilerplatePatterns: ['boilerplate'],
      ...options,
    })
    return learned.cssSelectorsToRemove.length + learned.htmlToRemove.length > 0
  }
  assert.equal(await learnsFrom(20), true)
  assert.equal(await learnsFrom(20, { maxDepth: 10 }), false)
  assert.equal(await learnsFrom(2000, { maxDepth: 5000 }), false)
  assert.equal(await learnsFrom(2000, { maxDepth: 5000, maxWorkPerByte: 1000 }), true)
})
