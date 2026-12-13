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
    let root = parse_document(&arena, text, &hashtag_options(text));
    let has_html = text.contains('<');
    let visible = visible_markdown(text, root, has_html);
    let mut tags = Vec::new();
    if has_html {
        collect_html(&visible, &mut tags);
    } else {
        collect(&visible, &mut tags);
    }
    tags
}

fn hashtag_options(text: &str) -> Options<'static> {
    let mut options = Options::default();
    options.extension.table = true;
    options.parse.escaped_char_spans = true;
    // A caption after a definition URL makes the line invalid CommonMark.
    // Keep recognizing the reference image, but leave its caption visible.
    if text.contains("![") && text.contains("]:") {
        static DEFINITION: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?m)^(?: {0,3}>[ \t]?)* {0,3}\[([^\]\n]+)\]:").unwrap());
        // Only paragraph starts can introduce fallback definitions. Walk the source
        // and AST together so a long code fence needs no per-line allocation.
        let probe = Arena::new();
        let mut paragraphs = parse_document(&probe, text, &options)
            .descendants()
            .filter_map(|node| {
                let data = node.data.borrow();
                matches!(data.value, NodeValue::Paragraph).then_some(data.sourcepos.start.line)
            })
            .peekable();
        let labels: HashSet<_> = text
            .lines()
            .enumerate()
            .filter(|(n, _)| paragraphs.next_if_eq(&(n + 1)).is_some())
            .filter_map(|(_, line)| DEFINITION.captures(line))
            .map(|m| {
                caseless::default_case_fold_str(
                    &m[1].split_whitespace().collect::<Vec<_>>().join(" "),
                )
            })
            .collect();
        options.parse.broken_link_callback =
            Some(Arc::new(move |reference: BrokenLinkReference| {
                labels
                    .contains(reference.normalized)
                    .then(|| ResolvedReference::new("", ""))
            }));
    }
    options
}

fn visible_markdown(text: &str, root: comrak::nodes::Node<'_>, has_html: bool) -> String {
    // Inline and block HTML can share an open element. Give the HTML parser one
    // fragment, escaping Markdown text so decoded entities stay literal.
    let mut visible = String::new();
    let mut image_depth = 0;
    // Comrak represents both [labels](urls) and <addresses> as links.
    // Read opening delimiters in source order without indexing every line.
    let mut lines = text
        .lines()
        .flat_map(|line| line.split('\r'))
        .enumerate()
        .peekable();
    let mut in_autolink = false;
    let mut emphasis = Emphasis::default();
    for edge in root.traverse() {
        let (node, entering) = match edge {
            NodeEdge::Start(node) => (node, true),
            NodeEdge::End(node) => (node, false),
        };
        match &node.data.borrow().value {
            NodeValue::Image(_) => {
                if entering {
                    image_depth += 1;
                    emphasis.separate(&mut visible);
                } else {
                    image_depth -= 1;
                }
            }
            NodeValue::Link(_) if image_depth == 0 => {
                emphasis.separate(&mut visible);
                let start = node.data.borrow().sourcepos.start;
                in_autolink = entering && has_html && {
                    while lines.next_if(|(index, _)| index + 1 < start.line).is_some() {}
                    lines.peek().is_some_and(|(_, line)| {
                        line.as_bytes().get(start.column.saturating_sub(1)) == Some(&b'<')
                    })
                };
            }
            NodeValue::Emph(_) | NodeValue::Strong(_) if image_depth == 0 => {
                emphasis.boundary(entering, &mut visible);
            }
            _ if image_depth > 0 || in_autolink || !entering => {}
            NodeValue::HtmlInline(html) => visible.push_str(html),
            NodeValue::HtmlBlock(block) => visible.push_str(&block.literal),
            NodeValue::Text(value) => {
                if value.as_ref() == "#"
                    && node
                        .parent()
                        .is_some_and(|p| matches!(p.data.borrow().value, NodeValue::Escaped))
                {
                    emphasis.separate(&mut visible);
                } else {
                    emphasis.observe(value, &mut visible);
                    if has_html {
                        html_escape::encode_text_to_string(value.as_ref(), &mut visible);
                    } else {
                        visible.push_str(value);
                    }
                }
            }
            NodeValue::SoftBreak | NodeValue::LineBreak | NodeValue::Code(_) => {
                emphasis.separate(&mut visible);
            }
            value if value.block() => emphasis.separate(&mut visible),
            _ => {}
        }
    }
    visible
}

#[derive(Default)]
struct Emphasis {
    depth: usize,
    hash_depth: usize,
    ends_with_hash: bool,
    path_depth: Option<usize>,
    parentheses: usize,
    closed_path: bool,
    at_edge: bool,
}

impl Emphasis {
    fn observe(&mut self, text: &str, visible: &mut String) {
        // Inline HTML markup is transparent, so only visible text consumes an edge.
        let closed_path = std::mem::take(&mut self.closed_path);
        let at_edge = std::mem::take(&mut self.at_edge);
        // A query or fragment can continue an emphasized URL. Parenthesized
        // prose after the closing delimiter is separate, unlike parentheses
        // within a URL such as /wiki/Foo_(bar)#section.
        if closed_path && text.starts_with('(') {
            visible.push(' ');
        }
        // A marker beside either delimiter has its own left boundary. Use
        // punctuation so a path that started outside the emphasis stays intact.
        if at_edge && text.starts_with('#') {
            visible.push('*');
        }
        self.ends_with_hash = text.ends_with('#');
        if text.contains('#') {
            self.hash_depth = self.depth;
        }

        self.scan_paths(text, visible.chars().next_back());
    }

    fn separate(&mut self, visible: &mut String) {
        visible.push(' ');
        *self = Self {
            depth: self.depth,
            ..Self::default()
        };
    }

    // A path can span multiple text nodes. Use the collector's stopping rules
    // and carry balanced parentheses until a real separator or unmatched ')'.
    fn scan_paths(&mut self, text: &str, before: Option<char>) {
        let mut offset = 0;
        while offset < text.len() {
            if self.path_depth.is_some() {
                offset += path_end(&text[offset..], &mut self.parentheses);
                if offset == text.len() {
                    return;
                }
                self.path_depth = None;
            }
            let Some(token) = TOKEN.find_at(text, offset) else {
                return;
            };
            let previous = text[..token.start()].chars().next_back().or(before);
            if starts_path(token.as_str(), previous) {
                self.path_depth = Some(self.depth);
                self.parentheses = 0;
            }
            offset = token.end();
        }
    }

    fn boundary(&mut self, entering: bool, visible: &mut String) {
        if entering {
            self.depth += 1;
        } else {
            // Only close a path or hashtag that started inside this span.
            // #**travel**, #travel-*tips* and /docs/**#fragment** continue.
            if self.path_depth == Some(self.depth) {
                self.closed_path = true;
                self.path_depth = None;
            }
            if self.hash_depth == self.depth {
                if !self.ends_with_hash {
                    visible.push('*');
                }
                self.hash_depth = 0;
            }
            self.depth -= 1;
        }
        self.at_edge = true;
    }
}

fn hidden_element(name: &str) -> bool {
    matches!(name, "pre" | "code" | "script" | "style")
}

fn collect_html(raw: &str, tags: &mut Vec<String>) {
    let fragment = Html::parse_fragment(raw);
    let mut hidden = 0;
    let mut visible = String::new();
    for edge in fragment.tree.root().traverse() {
        let (node, entering) = match edge {
            Edge::Open(node) => (node, true),
            Edge::Close(node) => (node, false),
        };
        match node.value() {
            Node::Element(element) if hidden_element(element.name()) => {
                visible.push(' ');
                if entering {
                    hidden += 1;
                } else {
                    hidden -= 1;
                }
            }
            Node::Element(element)
                if !matches!(
                    element.name(),
                    "span"
                        | "b"
                        | "i"
                        | "em"
                        | "strong"
                        | "s"
                        | "u"
                        | "small"
                        | "mark"
                        | "sub"
                        | "sup"
                        | "del"
                        | "ins"
                        | "bdi"
                        | "bdo"
                        | "abbr"
                        | "cite"
                        | "dfn"
                ) =>
            {
                visible.push(' ');
            }
            Node::Text(text) if entering && hidden == 0 => visible.push_str(text),
            _ => {}
        }
    }
    collect(&visible, tags);
}

// Consume the entire path, including balanced parentheses, before looking for another marker.
fn path_end(text: &str, depth: &mut usize) -> usize {
    for (index, ch) in text.char_indices() {
        match ch {
            '(' => *depth += 1,
            ')' if *depth > 0 => *depth -= 1,
            ')' | '<' | '>' => return index,
            _ if ch.is_whitespace() => return index,
            _ => {}
        }
    }
    text.len()
}

static TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i:www\.)|/|#[a-zA-Z0-9._-]+").unwrap());

fn starts_path(value: &str, before: Option<char>) -> bool {
    value == "/"
        || (!value.starts_with('#')
            && !before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '#' | '.')))
}

fn collect(text: &str, tags: &mut Vec<String>) {
    if !text.contains('#') {
        return;
    }
    let mut offset = 0;
    while let Some(token) = TOKEN.find_at(text, offset) {
        let before = text[..token.start()].chars().next_back();
        let value = token.as_str();
        offset = token.end();
        if !value.starts_with('#') {
            if starts_path(value, before) {
                offset = token.start() + path_end(&text[token.start()..], &mut 0);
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
