import { test } from 'node:test'
import assert from 'node:assert/strict'
import { extractMarkdownHashtags } from '../index.js'

test('keeps authored spelling, order, duplicates and visible link text', async () => {
  const input = '[#Credit.Cards_](https://example.org/#fragment) &num;Two #Two ![#alt](image.png)'
  assert.deepEqual(await extractMarkdownHashtags(Buffer.from(input)), ['#Credit.Cards', '#Two', '#Two'])
})

test('excludes escaped markers, code, hidden HTML and URL fragments', async () => {
  const input = [
    '\\#escaped `#code` /wiki/Foo_(bar)#History #yes',
    '> ~~~', '> #hidden', '> ~~~',
    '<pre><code>#nested</code></pre><span id="#attr">#visible</span>',
  ].join('\n')
  assert.deepEqual(await extractMarkdownHashtags(Buffer.from(input)), ['#yes', '#visible'])
})

test('rejects invalid UTF-8 and oversized Markdown', async () => {
  await assert.rejects(extractMarkdownHashtags(Buffer.from([0xff])), /Invalid UTF-8/)
  await assert.rejects(extractMarkdownHashtags(Buffer.alloc(10 * 1024 * 1024 + 1)), /Input too large/)
})
