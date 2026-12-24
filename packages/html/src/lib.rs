#![deny(clippy::all)]
#![warn(clippy::pedantic)]
#![allow(clippy::module_name_repetitions)]
#![allow(clippy::must_use_candidate)]
#![allow(clippy::missing_errors_doc)]
#![allow(clippy::needless_pass_by_value)]
#![allow(clippy::cast_possible_truncation)]
#![allow(clippy::cast_precision_loss)]
#![allow(clippy::cast_sign_loss)]
#![allow(clippy::cast_possible_wrap)]
#![allow(unused_doc_comments)]

// === N-API BRIDGE LAYER ===
//
// Thin translation layer between JavaScript and Rust. Mirrors each internal
// Rust type with a `#[napi]` type that can cross the JS/Rust boundary,
// converts between them via `From` impls, and runs CPU-intensive work on a
// bounded blocking pool (see `runtime`) so the Node.js event loop stays
// responsive.

use napi::bindgen_prelude::*;
use napi_derive::napi;

use vurst_runtime_rs as runtime;

pub mod decode_html;
pub mod embedding_content;
pub mod image_proxy {
    pub use vurst_shared::image_proxy::*;
}

mod parse_limits;
pub mod sanitize_html;
pub mod sanitize_prompt_injection;

pub use embedding_content::html_to_embedding_text;
pub use image_proxy::DEFAULT_IMAGE_PROXY_URL_PREFIX;
pub use parse_limits::ParseLimits;
pub use sanitize_html::{sanitize_rss_html_sync, SanitizeRssHtmlOptions, SanitizeRssHtmlResult};
pub use sanitize_prompt_injection::sanitize_prompt_injection_sync;

use boilerstrip::convert::strip::strip_elements;
use boilerstrip::{apply_removals, convert, learn, ConvertOptions, LearnOptions, Removals};

/// Maximum input size for all functions (10 MiB). Batch functions check the
/// total bytes across all inputs. This bounds blocking-pool exposure to large
/// or adversarial inputs.
const SANITIZE_MAX_INPUT_BYTES: usize = 10 * 1024 * 1024;

/// Decode raw HTML bytes according to the HTML charset precedence rules.
#[napi(js_name = "decodeHtml")]
pub async fn decode_html(html: Buffer, content_type: Option<String>) -> Result<String> {
    if html.len() > SANITIZE_MAX_INPUT_BYTES {
        return Err(Error::from_reason(format!(
            "Input too large: {} bytes (max {SANITIZE_MAX_INPUT_BYTES} bytes)",
            html.len()
        )));
    }

    runtime::await_blocking(runtime::spawn_blocking(move || {
        decode_html::decode_html_bytes(&html, content_type.as_deref())
    }))
    .await
}

/// Serialize a parsed HTML fragment's body without `<html>` wrapper tags.
/// `Html::parse_fragment` wraps content in `<html>...</html>` — this strips those wrappers.
pub(crate) fn serialize_fragment_body(fragment: &scraper::Html) -> String {
    let full_html = fragment.html();
    let stripped = full_html.strip_prefix("<html>").unwrap_or(&full_html);
    stripped
        .strip_suffix("</html>")
        .unwrap_or(stripped)
        .to_string()
}

// ============================================================================
// sanitize_rss_html / sanitize_rss_html_batch
// ============================================================================

#[napi(object)]
#[derive(Clone, Debug, Default)]
pub struct NapiSanitizeRssHtmlOptions {
    /// When `true`, rewrite external `<img src>` URLs through the configured proxy prefix.
    pub proxy_images: Option<bool>,
    /// URL path prefix prepended to proxied image URLs (default `/proxy/`).
    pub image_proxy_url_prefix: Option<String>,
    /// Hex-encoded HMAC-SHA256 signing keys (newest first). Empty = dev mode (no sig).
    pub image_proxy_signing_keys: Option<Vec<String>>,
    /// The most elements that may be open at once (default 1000). HTML that nests deeper is refused:
    /// the result is empty.
    pub max_depth: Option<u32>,
    /// Parser steps allowed for each byte of HTML (default 32), on top of a fixed allowance for
    /// small documents. HTML that needs more is refused: the result is empty.
    pub max_work_per_byte: Option<u32>,
}

impl NapiSanitizeRssHtmlOptions {
    fn into_sanitize_options(self) -> SanitizeRssHtmlOptions {
        SanitizeRssHtmlOptions {
            proxy_images: self.proxy_images.unwrap_or(false),
            image_proxy_url_prefix: self.image_proxy_url_prefix.map_or_else(
                || std::sync::Arc::from(DEFAULT_IMAGE_PROXY_URL_PREFIX),
                std::sync::Arc::from,
            ),
            image_proxy_signing_keys: self
                .image_proxy_signing_keys
                .map_or_else(std::sync::Arc::default, std::sync::Arc::from),
            parse_limits: ParseLimits::from_options(self.max_depth, self.max_work_per_byte),
        }
    }
}

#[napi(object)]
pub struct NapiSanitizeRssHtmlResult {
    /// Sanitized HTML safe for rendering.
    pub html: Buffer,
    /// Raw `src` of the first external `<img>` found before proxying; `undefined` when there is
    /// none, or when the HTML was refused for being over a parse limit.
    pub first_image_src: Option<String>,
}

#[napi]
pub async fn sanitize_rss_html(
    html: Buffer,
    options: Option<NapiSanitizeRssHtmlOptions>,
) -> Result<NapiSanitizeRssHtmlResult> {
    if html.len() > SANITIZE_MAX_INPUT_BYTES {
        return Err(Error::from_reason(format!(
            "Input too large: {} bytes (max {SANITIZE_MAX_INPUT_BYTES} bytes)",
            html.len()
        )));
    }

    let decoded_html = String::from_utf8(html.into())
        .map_err(|e| Error::from_reason(format!("Invalid UTF-8 in HTML: {e}")))?;

    let opts = options.unwrap_or_default().into_sanitize_options();

    runtime::await_blocking(runtime::spawn_blocking(move || {
        let result = sanitize_html::sanitize_rss_html_sync(&decoded_html, &opts);
        NapiSanitizeRssHtmlResult {
            html: Buffer::from(result.html.into_bytes()),
            first_image_src: result.first_image_src,
        }
    }))
    .await
}

#[napi]
pub async fn sanitize_rss_html_batch(
    inputs: Vec<Buffer>,
    options: Option<NapiSanitizeRssHtmlOptions>,
) -> Result<Vec<NapiSanitizeRssHtmlResult>> {
    let total: usize = inputs.iter().map(|b| b.len()).sum();
    if total > SANITIZE_MAX_INPUT_BYTES {
        return Err(Error::from_reason(format!(
            "Input too large: {total} bytes (max {SANITIZE_MAX_INPUT_BYTES} bytes)",
        )));
    }

    let htmls = inputs
        .into_iter()
        .enumerate()
        .map(|(i, buf)| {
            String::from_utf8(buf.into())
                .map_err(|e| Error::from_reason(format!("Invalid UTF-8 in inputs[{i}]: {e}")))
        })
        .collect::<Result<Vec<_>>>()?;

    let opts = options.unwrap_or_default().into_sanitize_options();

    runtime::await_blocking(runtime::spawn_blocking(move || {
        htmls
            .iter()
            .map(|html| {
                let result = sanitize_html::sanitize_rss_html_sync(html, &opts);
                NapiSanitizeRssHtmlResult {
                    html: Buffer::from(result.html.into_bytes()),
                    first_image_src: result.first_image_src,
                }
            })
            .collect()
    }))
    .await
}

// ============================================================================
// html_to_embedding_text
// ============================================================================

/// Limits on HTML from people you do not trust. HTML over a limit is refused: the result is empty.
/// `applyDomRemovalsToHtml` checks them only when there are selectors to remove, because it parses
/// nothing otherwise.
#[napi(object)]
#[derive(Clone, Copy, Debug, Default)]
pub struct HtmlParseLimitOptions {
    /// The most elements that may be open at once (default 1000).
    pub max_depth: Option<u32>,
    /// Parser steps allowed for each byte of HTML (default 32), on top of a fixed allowance for
    /// small documents.
    pub max_work_per_byte: Option<u32>,
}

impl From<HtmlParseLimitOptions> for ParseLimits {
    fn from(options: HtmlParseLimitOptions) -> Self {
        ParseLimits::from_options(options.max_depth, options.max_work_per_byte)
    }
}

#[napi(js_name = "htmlToEmbeddingText")]
pub async fn html_to_embedding_text_napi(
    html: Buffer,
    options: Option<HtmlParseLimitOptions>,
) -> Result<String> {
    if html.len() > SANITIZE_MAX_INPUT_BYTES {
        return Err(Error::from_reason(format!(
            "Input too large: {} bytes (max {SANITIZE_MAX_INPUT_BYTES} bytes)",
            html.len()
        )));
    }
    let decoded = String::from_utf8(html.into())
        .map_err(|e| Error::from_reason(format!("Invalid UTF-8 in HTML: {e}")))?;
    let limits = options.unwrap_or_default().into();
    runtime::await_blocking(runtime::spawn_blocking(move || {
        embedding_content::html_to_embedding_text_within(&decoded, limits)
    }))
    .await
}

// ============================================================================
// extract_dom_removals / apply_dom_removals_to_html
// ============================================================================

#[napi(object)]
#[derive(Clone, Debug)]
pub struct ExtractDomRemovalsOptions {
    pub boilerplate_patterns: Option<Vec<String>>,
    /// The most elements that may be open at once (default 1000). A page that nests deeper counts
    /// as an empty page.
    pub max_depth: Option<u32>,
    /// Parser steps allowed for each byte of HTML (default 32), on top of a fixed allowance for
    /// small documents. A page that needs more counts as an empty page.
    pub max_work_per_byte: Option<u32>,
}

impl From<ExtractDomRemovalsOptions> for LearnOptions {
    fn from(opts: ExtractDomRemovalsOptions) -> Self {
        LearnOptions {
            boilerplate_patterns: opts.boilerplate_patterns,
            ..LearnOptions::default()
        }
    }
}

#[napi(object)]
#[derive(Clone, Debug)]
pub struct ExtractDomRemovalsResult {
    pub css_selectors_to_remove: Vec<String>,
    pub html_to_remove: Vec<String>,
}

impl From<Removals> for ExtractDomRemovalsResult {
    fn from(result: Removals) -> Self {
        ExtractDomRemovalsResult {
            css_selectors_to_remove: result.css_selectors_to_remove,
            html_to_remove: result.html_to_remove,
        }
    }
}

impl From<ExtractDomRemovalsResult> for Removals {
    fn from(result: ExtractDomRemovalsResult) -> Self {
        Removals {
            css_selectors_to_remove: result.css_selectors_to_remove,
            html_to_remove: result.html_to_remove,
        }
    }
}

#[napi]
pub async fn extract_dom_removals(
    html_pages: Vec<Buffer>,
    options: Option<ExtractDomRemovalsOptions>,
) -> Result<ExtractDomRemovalsResult> {
    let total: usize = html_pages.iter().map(|b| b.len()).sum();
    if total > SANITIZE_MAX_INPUT_BYTES {
        return Err(Error::from_reason(format!(
            "Input too large: {total} bytes (max {SANITIZE_MAX_INPUT_BYTES} bytes)",
        )));
    }
    let decoded_pages = html_pages
        .into_iter()
        .enumerate()
        .map(|(index, html_page)| {
            String::from_utf8(html_page.into()).map_err(|e| {
                Error::from_reason(format!(
                    "Invalid UTF-8 in html_pages[{index}]. Expected UTF-8 encoded HTML: {e}"
                ))
            })
        })
        .collect::<Result<Vec<_>>>()?;

    let limits = options.as_ref().map_or_default(|options| {
        ParseLimits::from_options(options.max_depth, options.max_work_per_byte)
    });
    let internal_options = options.map_or_default(std::convert::Into::into);

    runtime::await_blocking_result(runtime::spawn_blocking(move || {
        let pages: Vec<_> = decoded_pages
            .into_iter()
            .map(|page| {
                if parse_limits::exceeds_parse_limits(
                    &page,
                    parse_limits::ParseAs::Document,
                    limits,
                ) {
                    String::new()
                } else {
                    page
                }
            })
            .collect();
        learn(&pages, &internal_options)
            .map_err(|e| Error::from_reason(e.to_string()))
            .map(std::convert::Into::into)
    }))
    .await
}

#[napi]
pub async fn apply_dom_removals_to_html(
    html: Buffer,
    removals: ExtractDomRemovalsResult,
    options: Option<HtmlParseLimitOptions>,
) -> Result<Buffer> {
    if html.len() > SANITIZE_MAX_INPUT_BYTES {
        return Err(Error::from_reason(format!(
            "Input too large: {} bytes (max {SANITIZE_MAX_INPUT_BYTES} bytes)",
            html.len()
        )));
    }
    let decoded_html = String::from_utf8(html.into())
        .map_err(|e| Error::from_reason(format!("Invalid UTF-8 in HTML: {e}")))?;
    let internal_removals: Removals = removals.into();
    let limits = options.unwrap_or_default().into();

    runtime::await_blocking(runtime::spawn_blocking(move || {
        // Only the selectors need the page parsed. The rest is a text search.
        if !internal_removals.css_selectors_to_remove.is_empty()
            && parse_limits::exceeds_parse_limits(
                &decoded_html,
                parse_limits::ParseAs::Fragment,
                limits,
            )
        {
            return Buffer::from(Vec::new());
        }
        let cleaned = apply_removals(&decoded_html, &internal_removals);
        Buffer::from(cleaned.into_bytes())
    }))
    .await
}

// ============================================================================
// get_content_from_html
// ============================================================================

#[napi(object)]
#[derive(Clone, Debug, Default)]
pub struct CrawlerHtmlToMarkdownOptions {
    pub css_selectors_to_remove: Option<Vec<String>>,
    pub content_selectors: Option<Vec<String>>,
    pub link_text_content_to_remove: Option<Vec<String>>,
    pub link_hrefs_to_remove: Option<Vec<String>>,
    pub link_rel_tokens_to_remove: Option<Vec<String>>,
    pub use_text_density_filter: Option<bool>,
    /// Escape text that looks like Markdown or HTML (default false), so that a renderer shows it
    /// as it was on the page. Use it when the Markdown will be rendered.
    pub escape_text: Option<bool>,
    /// The most elements that may be open at once (default 1000). HTML that nests deeper is refused:
    /// the result is empty.
    pub max_depth: Option<u32>,
    /// Parser steps allowed for each byte of HTML (default 32), on top of a fixed allowance for
    /// small documents. HTML that needs more is refused: the result is empty.
    pub max_work_per_byte: Option<u32>,
}

impl From<CrawlerHtmlToMarkdownOptions> for ConvertOptions {
    fn from(opts: CrawlerHtmlToMarkdownOptions) -> Self {
        ConvertOptions {
            css_selectors_to_remove: opts.css_selectors_to_remove.unwrap_or_default(),
            content_selectors: opts.content_selectors.unwrap_or_default(),
            link_text_content_to_remove: opts.link_text_content_to_remove.unwrap_or_default(),
            link_hrefs_to_remove: opts.link_hrefs_to_remove.unwrap_or_default(),
            link_rel_tokens_to_remove: opts.link_rel_tokens_to_remove.unwrap_or_default(),
            use_text_density_filter: opts.use_text_density_filter.unwrap_or_default(),
            escape_text: opts.escape_text.unwrap_or_default(),
            removals: None,
        }
    }
}

#[napi(object)]
#[derive(Clone, Debug)]
pub struct CrawlerHtmlToMarkdownResult {
    pub title: Option<String>,
    pub meta: serde_json::Map<String, serde_json::Value>,
    pub links: serde_json::Map<String, serde_json::Value>,
    pub content: String,
    pub canonical_url: Option<String>,
    pub lang: Option<String>,
}

impl From<boilerstrip::ConvertResult> for CrawlerHtmlToMarkdownResult {
    fn from(result: boilerstrip::ConvertResult) -> Self {
        CrawlerHtmlToMarkdownResult {
            title: result.title,
            meta: result.meta,
            links: result.link,
            content: result.content,
            canonical_url: result.canonical_url,
            lang: result.lang,
        }
    }
}

/// Whether `convert` would parse HTML over the limits.
///
/// `convert` removes elements from the text once and parses what is left, which can nest much
/// deeper than the input did. This removes the same elements to check exactly what it will parse.
/// The input is checked first, so HTML that is already over the limits costs no removal.
pub(crate) fn converter_exceeds_limits(
    html: &str,
    css_selectors_to_remove: &[String],
    limits: ParseLimits,
) -> bool {
    let exceeds = |html: &str| {
        parse_limits::exceeds_parse_limits(html, parse_limits::ParseAs::Document, limits)
    };
    exceeds(html)
        || match String::from_utf8(strip_elements(html, css_selectors_to_remove)) {
            Ok(stripped) => exceeds(&stripped),
            Err(_) => true,
        }
}

#[napi]
pub async fn get_content_from_html(
    html_buffer: Buffer,
    options: CrawlerHtmlToMarkdownOptions,
) -> Result<CrawlerHtmlToMarkdownResult> {
    if html_buffer.len() > SANITIZE_MAX_INPUT_BYTES {
        return Err(Error::from_reason(format!(
            "Input too large: {} bytes (max {SANITIZE_MAX_INPUT_BYTES} bytes)",
            html_buffer.len()
        )));
    }
    let html = String::from_utf8(html_buffer.into())
        .map_err(|e| Error::from_reason(format!("Invalid UTF-8 in HTML: {e}")))?;

    let limits = ParseLimits::from_options(options.max_depth, options.max_work_per_byte);
    let internal_options: ConvertOptions = options.into();

    runtime::await_blocking(runtime::spawn_blocking(move || {
        let refused =
            converter_exceeds_limits(&html, &internal_options.css_selectors_to_remove, limits);
        convert(if refused { "" } else { &html }, &internal_options).into()
    }))
    .await
}

// ============================================================================
// sanitize_prompt_injection
// ============================================================================

#[napi(js_name = "sanitizePromptInjection")]
pub async fn sanitize_prompt_injection_napi(
    content: Buffer,
    is_title: Option<bool>,
) -> Result<Buffer> {
    if content.len() > SANITIZE_MAX_INPUT_BYTES {
        return Err(Error::from_reason(format!(
            "Input too large: {} bytes (max {SANITIZE_MAX_INPUT_BYTES} bytes)",
            content.len()
        )));
    }

    let decoded = String::from_utf8(content.into())
        .map_err(|e| Error::from_reason(format!("Invalid UTF-8 in content: {e}")))?;

    runtime::await_blocking(runtime::spawn_blocking(move || {
        let sanitized = sanitize_prompt_injection::sanitize_prompt_injection_sync(
            &decoded,
            is_title.unwrap_or(false),
        );
        Buffer::from(sanitized.into_bytes())
    }))
    .await
}
