use comrak::arena_tree::NodeEdge;
use comrak::nodes::NodeValue;
use comrak::options::BrokenLinkReference;
use comrak::{parse_document, Arena, Options, ResolvedReference};
use ego_tree::iter::Edge;
use regex::Regex;
use scraper::{Html, Node};
use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

/// Extract authored ASCII hashtag candidates in document order, including repeats.
/// The caller owns key normalization, storage limits and deduplication.
pub fn extract_markdown_hashtags_sync(text: &str) -> Vec<String> {
    if !text.contains('#') && !text.contains("&num;") {
        return Vec::new();
    }

    let arena = Arena::new();
    let mut options = Options::default();
    options.extension.table = true;
    options.parse.escaped_char_spans = true;
    // A caption after a definition URL makes the line invalid CommonMark.
    // Keep recognizing the reference image, but leave its caption visible.
    if text.contains("![") && text.contains("]:") {
        static DEFINITION: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?m)^(?: {0,3}>[ \t]?)* {0,3}\[([^\]\n]+)\]:").unwrap());
        let labels: HashSet<_> = DEFINITION
            .captures_iter(text)
            .map(|m| {
                m[1].split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase()
            })
            .collect();
        options.parse.broken_link_callback =
            Some(Arc::new(move |reference: BrokenLinkReference| {
                labels
                    .contains(reference.normalized)
                    .then(|| ResolvedReference::new("", ""))
            }));
    }
    let root = parse_document(&arena, text, &options);
    let mut tags = Vec::new();
    let mut hidden = 0;
    let mut html_depth: usize = 0;
    for edge in root.traverse() {
        let (node, entering) = match edge {
            NodeEdge::Start(node) => (node, true),
            NodeEdge::End(node) => (node, false),
        };
        match &node.data.borrow().value {
            NodeValue::Image(_) | NodeValue::Escaped => {
                if entering {
                    hidden += 1;
                } else {
                    hidden -= 1;
                }
            }
            NodeValue::HtmlInline(html) if entering && hidden == 0 => {
                let closing = html.starts_with("</");
                let name = html
                    .trim_start_matches(['<', '/'])
                    .split([' ', '\t', '\n', '\r', '>', '/'])
                    .next()
                    .unwrap_or_default();
                if hidden_element(&name.to_ascii_lowercase()) && !html.ends_with("/>") {
                    if closing {
                        html_depth = html_depth.saturating_sub(1);
                    } else {
                        html_depth += 1;
                    }
                }
            }
            NodeValue::Text(value) if entering && hidden == 0 && html_depth == 0 => {
                collect(value, &mut tags);
            }
            NodeValue::HtmlBlock(block) if entering && hidden == 0 && html_depth == 0 => {
                collect_html(&block.literal, &mut tags);
            }
            _ => {}
        }
    }
    tags
}

fn hidden_element(name: &str) -> bool {
    matches!(name, "pre" | "code" | "script" | "style")
}

fn collect_html(raw: &str, tags: &mut Vec<String>) {
    let fragment = Html::parse_fragment(raw);
    let mut hidden = 0;
    for edge in fragment.tree.root().traverse() {
        match edge {
            Edge::Open(node) => match node.value() {
                Node::Element(element) if hidden_element(element.name()) => hidden += 1,
                Node::Text(text) if hidden == 0 => collect(text, tags),
                _ => {}
            },
            Edge::Close(node) => {
                if node
                    .value()
                    .as_element()
                    .is_some_and(|element| hidden_element(element.name()))
                {
                    hidden -= 1;
                }
            }
        }
    }
}

// Consume the entire path, including balanced parentheses, before looking for another marker.
fn path_end(text: &str) -> usize {
    let mut depth = 0;
    for (index, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            ')' | '<' | '>' => return index,
            _ if ch.is_whitespace() => return index,
            _ => {}
        }
    }
    text.len()
}

fn collect(text: &str, tags: &mut Vec<String>) {
    static TOKEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i:www\.)|/|#[a-zA-Z0-9._-]+").unwrap());
    if !text.contains('#') {
        return;
    }
    let mut offset = 0;
    while let Some(token) = TOKEN.find_at(text, offset) {
        let before = text[..token.start()].chars().next_back();
        let value = token.as_str();
        offset = token.end();
        if !value.starts_with('#') {
            if value == "/"
                || !before
                    .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '#' | '.'))
            {
                offset = token.start() + path_end(&text[token.start()..]);
            }
            continue;
        }
        if before.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            || text[offset..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric)
        {
            continue;
        }
        let tag = value.trim_end_matches(['.', '_', '-']);
        if tag.len() > 1 {
            tags.push(tag.to_owned());
        }
    }
}
