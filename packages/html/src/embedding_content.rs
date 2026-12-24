//! Utilities for preparing HTML content for embedding models.
//!
//! Converts HTML to clean text by stripping non-semantic markup (link URLs,
//! image URLs) while preserving text content and alt text. This produces
//! compact, semantically rich text suitable as input to vector embedding APIs.

use boilerstrip::{convert, ConvertOptions};
use lol_html::html_content::ContentType;
use lol_html::{element, rewrite_str, RewriteStrSettings};
use regex::Regex;
use std::sync::LazyLock;

/// Matches reference-style link definitions at the start of a line:
/// `[label]: url` or `[label]: url "title"`.
static REF_LINK_DEF_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^\[[^\]]+\]:[^\n]*\n?").expect("BUG: invalid REF_LINK_DEF_REGEX")
});

/// Replaces each link with its content and each image with its alt text, so that the Markdown has
/// no URL to strip: a pattern cannot tell where every Markdown link ends. Links within the page
/// stay, because `convert` removes them together with their text.
fn without_urls(html: &str) -> String {
    let settings = RewriteStrSettings::new()
        .append_element_content_handler(element!(r##"a[href]:not([href^="#"])"##, |link| {
            link.remove_and_keep_content();
            Ok(())
        }))
        .append_element_content_handler(element!("img", |image| {
            // The value is HTML source, so its entities are still encoded.
            let alt = image.get_attribute("alt").unwrap_or_default();
            image.replace(&alt.replace('<', "&lt;"), ContentType::Html);
            Ok(())
        }))
        .with_strict(false);
    rewrite_str(html, settings).expect("BUG: no handler fails and memory has no limit")
}

/// Convert HTML to clean text suitable for vector embedding.
///
/// Pipeline:
/// 1. Replace links with their content and images with their alt text
/// 2. Convert HTML to markdown via `boilerstrip::convert`
/// 3. Remove reference-style link definitions `[ref]: url`
///
/// URLs are noise for semantic similarity — stripping them reduces token
/// usage and improves embedding quality.
pub fn html_to_embedding_text(html: &str) -> String {
    let markdown = convert(&without_urls(html), &ConvertOptions::default()).content;
    REF_LINK_DEF_REGEX
        .replace_all(&markdown, "")
        .trim()
        .to_string()
}
