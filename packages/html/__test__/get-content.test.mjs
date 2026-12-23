import { test } from 'node:test'
import assert from 'node:assert/strict'
import { getContentFromHtml } from '../index.js'

test('getContentFromHtml extracts title, canonical URL, and content', async () => {
  const result = await getContentFromHtml(
    Buffer.from(
      '<html lang="en"><head><title>Test Title</title><link rel="canonical" href="https://example.com/a"></head><body><main><p>Hello <a href="https://example.com">world</a></p></main></body></html>',
    ),
    {
      contentSelectors: ['main'],
      useTextDensityFilter: true,
    },
  )
  assert.equal(result.title, 'Test Title')
  assert.equal(result.canonicalUrl, 'https://example.com/a')
  assert.equal(result.lang, 'en')
  assert.match(result.content, /Hello/)
})

test('getContentFromHtml returns nothing for HTML over its limits', async () => {
  const html = Buffer.from(`<title>Deep</title>${'<div>'.repeat(20)}text`)
  assert.equal((await getContentFromHtml(html, {})).content, 'text')
  const refused = await getContentFromHtml(html, { maxDepth: 10 })
  assert.equal(refused.content, '')
  assert.equal(refused.title, undefined)
})

test('getContentFromHtml escapes text that looks like Markdown only when asked', async () => {
  const html = Buffer.from('<p>5 * 3 &lt;b&gt; <b><a href="/a">bold</a></b></p>')
  assert.equal((await getContentFromHtml(html, {})).content, '5 * 3 <b> **[bold](/a)**')
  assert.equal(
    (await getContentFromHtml(html, { escapeText: true })).content,
    '5 \\* 3 \\<b> **[bold](/a)**',
  )
})
