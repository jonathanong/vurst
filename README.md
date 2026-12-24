# vurst monorepo

High-performance Rust + N-API utilities for Node.js, split into independently
publishable packages.

## Packages

| Package | Description |
| --- | --- |
| [`@jongleberry/vurst-html`](packages/html) | HTML sanitization, extraction, embedding prep, and boilerstrip |
| [`@jongleberry/vurst-markdown`](packages/markdown) | Markdown chunking and rendering |
| [`@jongleberry/vurst-ai`](packages/ai) | ONNX-based text detection and Vertex embedding batch conversion |
| [`@jongleberry/vurst-prompt`](packages/prompt) | Prompt-injection helpers for strings, RSS content, and external prompt boundaries |
| [`@jongleberry/vurst-runtime`](packages/runtime) | Pure-TS shutdown drain wrapper for vurst N-API packages |

All Rust packages run off-thread on a bounded tokio blocking pool.

## Quick start

```sh
pnpm add @jongleberry/vurst-html
pnpm add @jongleberry/vurst-markdown
pnpm add @jongleberry/vurst-ai
pnpm add @jongleberry/vurst-prompt
pnpm add @jongleberry/vurst-runtime
```

Prebuilt binaries ship for:

- macOS arm64 (`aarch64-apple-darwin`)
- macOS x64 (`x86_64-apple-darwin`)
- Linux x64 glibc (`x86_64-unknown-linux-gnu`)
- Linux arm64 glibc (`aarch64-unknown-linux-gnu`)

`@jongleberry/vurst-html`, `@jongleberry/vurst-markdown`, and
`@jongleberry/vurst-ai` install their native addons through platform-specific
optional npm packages. These packages do not use lifecycle scripts to download
native addons or files from GitHub Releases. Optional dependencies must remain enabled
so the package manager can select the package matching the current platform.

The matching ONNX Runtime shared library ships inside the selected
`@jongleberry/vurst-ai-*` platform package, so no system install is required.
Linux packages require glibc 2.17+ (manylinux2014). Source builds can load a
locally built addon beside the JavaScript entrypoint or set
`NAPI_RS_NATIVE_LIBRARY_PATH`.

## `@jongleberry/vurst-html`

```js
import {
  sanitizeRssHtml,
  sanitizeRssHtmlBatch,
  htmlToEmbeddingText,
  extractDomRemovals,
  applyDomRemovalsToHtml,
  getContentFromHtml,
  sanitizePromptInjection,
  decodeHtml,
} from '@jongleberry/vurst-html'
```

| Function | Description |
| --- | --- |
| `sanitizeRssHtml(html, opts?)` | Sanitize raw RSS feed HTML with optional image-proxy URL rewriting. HTML over the `maxDepth` or `maxWorkPerByte` parse limit comes back empty. The defaults are in [`parse_limits.rs`](packages/html/src/parse_limits.rs). |
| `sanitizeRssHtmlBatch(htmls, opts?)` | Batched form. |
| `htmlToEmbeddingText(html, opts?)` | Convert HTML to clean text suitable for embedding models. HTML over `maxDepth` or `maxWorkPerByte` comes back empty. |
| `extractDomRemovals(htmlPages, opts?)` | Learn boilerplate CSS selectors across pages. Wraps `boilerstrip::learn`. A page over `maxDepth` or `maxWorkPerByte` counts as empty. |
| `applyDomRemovalsToHtml(html, removals, opts?)` | Apply learned removals. Wraps `boilerstrip::apply_removals`. With selectors to remove, HTML over `maxDepth` or `maxWorkPerByte` comes back empty. |
| `getContentFromHtml(html, opts)` | Extract article content from HTML. Wraps `boilerstrip::convert`. Set `escapeText` when you will render the Markdown. HTML over `maxDepth` or `maxWorkPerByte` comes back empty, as in `sanitizeRssHtml`. |
| `sanitizePromptInjection(content, isTitle?)` | Strip prompt-injection patterns from text. |
| `decodeHtml(html, contentType?)` | Decode raw HTML bytes using BOM, HTTP charset, early HTML meta charset, UTF-8, then Windows-1252 precedence. |

## `@jongleberry/vurst-prompt`

```js
import {
  sanitizePromptInjection,
  sanitizeRssContent,
  wrapExternalContent,
} from '@jongleberry/vurst-prompt'
```

| Function | Description |
| --- | --- |
| `sanitizePromptInjection(content, opts?)` | Strip prompt-injection patterns from a string. |
| `sanitizeRssContent(html)` | Sanitize RSS HTML, then strip prompt-injection patterns. |
| `wrapExternalContent(content, opts)` | Wrap external text in an XML-like prompt boundary. |

## `@jongleberry/vurst-markdown`

```js
import {
  chunk,
  renderMarkdownToHtml,
  renderMarkdownToHtmlBatch,
  extractMarkdownHashtags,
  extractMarkdownUrls,
} from '@jongleberry/vurst-markdown'

import { createMarkdownStreamBuffer } from '@jongleberry/vurst-markdown/streaming-buffer'
```

| Function | Description |
| --- | --- |
| `chunk(text, opts?)` | Heading-aware semantic chunking of Markdown. Wraps `breadchunks`. |
| `renderMarkdownToHtml(text, opts?)` | Render Markdown to HTML. Options: `allowHtml`, `nofollowLinks`, `proxyImages`, `imageProxyUrlPrefix`, `imageProxySigningKeys`. |
| `renderMarkdownToHtmlBatch(texts, opts?)` | Batched form. |
| `extractMarkdownHashtags(text)` | Extract authored ASCII hashtag candidates from visible Markdown in source order, retaining duplicates. |
| `extractMarkdownUrls(text)` | Extract link and image URLs from Markdown. |
| `createMarkdownStreamBuffer(opts?)` | Pure-JavaScript streaming buffer that holds incomplete Markdown constructs before emitting text. `maxHoldMs` defaults to 50; inject `now` for deterministic expiry. |

`@jongleberry/vurst-markdown/streaming-buffer` does not load the native binding at runtime, so it
can run where native binaries are unavailable. It remains part of the package's normal install
lifecycle. It returns a buffer with `push(text): string[]` and `flush(): string`.

## `@jongleberry/vurst-ai`

```js
import { detectAiGeneratedText, processEmbeddingBatch } from '@jongleberry/vurst-ai'
```

| Function | Description |
| --- | --- |
| `detectAiGeneratedText(text, threshold?)` | ONNX-based AI/slop detection. |
| `processEmbeddingBatch(options)` | Validate local Vertex JSONL shards against a CSV manifest and stage PostgreSQL binary COPY files. |

Pass `{ inputPaths, manifestPath, outputDirectory, jobType, records, chunkSize }`.
Use a private, empty output directory and plain, uncompressed files. Each manifest line
is an entity ID followed by a comma and a lowercase SHA-256 hex digest. Each result
key must match a distinct submitted ID and the job's entity prefix. Provider errors
count as failed rows and are omitted from the output. Invalid or incomplete batches reject.

Await the entire result before issuing any database writes. The promise resolves to
`{ files: [{ path, rows }], failedRows }`. Stream each file independently to
`COPY ... FROM STDIN WITH (FORMAT BINARY)` using these columns in order.

| Job type | Column types |
| --- | --- |
| `posts`, `topics`, `rss_feed_items` | text ID, bytea digest, halfvec(1536), nullable int4 token count |
| `images` | text ID, bytea digest, halfvec(1536) |
| `crawl_chunks` | uuid crawl ID, int4 order index, bytea digest, halfvec(1536), nullable int4 token count |

For crawl chunks use a lowercase hyphenated UUID followed by a hyphen and the
unpadded decimal order index. This keeps submitted keys unique after binary conversion.

The caller owns all downloads, writes, and cleanup. Remove the private directory in
a `finally` block, including partial files left by rejected batches.

## `@jongleberry/vurst-runtime`

```js
import {
  wrapNativeAddon,
  beginNativeAddonShutdown,
  waitForNativeAddonWorkToDrain,
} from '@jongleberry/vurst-runtime'
```

Wraps any vurst N-API addon with a shutdown drain so the process exits cleanly
after all in-flight native work settles.

## Image proxy

`renderMarkdownToHtml` and `sanitizeRssHtml` can rewrite external `<img src>`
URLs to your image-proxy endpoint.

- `imageProxyUrlPrefix` (default `/proxy/`) — the path prefix prepended to
  proxied URLs. The original URL is base64url-encoded and appended.
- `imageProxySigningKeys` — array of hex-encoded HMAC-SHA256 keys (newest
  first). When provided, proxied URLs include `?sig=<hmac>`. Empty array means
  unsigned (dev mode).

## Runtime tuning

A single bounded tokio runtime backs all `spawn_blocking` calls so a Node
worker process has a predictable thread budget.

| Env var | Effect | Default |
| --- | --- | --- |
| `RUST_TOKIO_WORKER_THREADS` | Async worker threads. | `2` |
| `RUST_TOKIO_MAX_BLOCKING_THREADS` | Cap on the blocking pool. | `8` |

## License

MIT
