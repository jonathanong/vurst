//! Utilities for preparing HTML content for embedding models.
//!
//! Converts HTML to clean text by stripping non-semantic markup (link URLs,
//! image URLs) while preserving text content and alt text. This produces
//! compact, semantically rich text suitable as input to vector embedding APIs.

use crate::converter_exceeds_limits;
use crate::parse_limits::{exceeds_parse_limits, ParseAs, ParseLimits};
use boilerstrip::{convert, ConvertOptions};
use regex::Regex;
use scraper::{node::Text, Html, Node, Selector};
use std::sync::LazyLock;

/// Matches reference-style link definitions, `[label]: url` or `[label]: url "title"`, that fill a
/// line. Only `scheme://` URLs count, and all that follows a quote or parenthesis is the title.
static REF_LINK_DEF_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?m)^\[[^\]\n]+\]:[ \t]*<?[A-Za-z][A-Za-z0-9+.-]*://\S+(?:[ \t]+["'(][^\n]*)?[ \t]*$\n?"#)
        .expect("BUG: invalid REF_LINK_DEF_REGEX")
});

/// Links within the page are left out, because `convert` removes them together with their text.
static LINK_SELECTOR: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse(r##"a[href]:not([href^="#"])"##).expect("BUG: invalid LINK_SELECTOR")
});

static IMAGE_SELECTOR: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("img").expect("BUG: invalid IMAGE_SELECTOR"));

/// Replaces each link with its content and each image with its alt text, so that the Markdown has
/// no URL to strip: a pattern cannot tell where every Markdown link ends.
///
/// This edits the parsed page, not its source: a link's tag also closes an earlier unclosed anchor.
fn without_urls(html: &str) -> String {
    let mut page = Html::parse_document(html);
    let images: Vec<_> = page
        .select(&IMAGE_SELECTOR)
        .map(|image| (image.id(), image.attr("alt").unwrap_or_default().into()))
        .collect();
    for (id, text) in images {
        let mut image = page
            .tree
            .get_mut(id)
            .expect("BUG: selected image not in tree");
        image.insert_before(Node::Text(Text { text }));
        image.detach();
    }
    let links: Vec<_> = page
        .select(&LINK_SELECTOR)
        .map(|link| (link.id(), link.children().map(|child| child.id()).collect()))
        .collect();
    for (id, children) in links {
        let children: Vec<_> = children;
        let mut link = page
            .tree
            .get_mut(id)
            .expect("BUG: selected link not in tree");
        for child in children {
            link.insert_id_before(child);
        }
        link.detach();
    }
    page.html()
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
///
/// HTML over the default parse limits gives an empty text.
pub fn html_to_embedding_text(html: &str) -> String {
    html_to_embedding_text_within(html, ParseLimits::default())
}

pub(crate) fn html_to_embedding_text_within(html: &str, limits: ParseLimits) -> String {
    let options = ConvertOptions::default();
    if exceeds_parse_limits(html, ParseAs::Document, limits) {
        return String::new();
    }
    let page = without_urls(html);
    // The page is parsed again, and what is left of it can nest differently.
    if converter_exceeds_limits(&page, &options.css_selectors_to_remove, limits) {
        return String::new();
    }
    let markdown = convert(&page, &options).content;
    REF_LINK_DEF_REGEX
        .replace_all(&markdown, "")
        .trim()
        .to_string()
}
