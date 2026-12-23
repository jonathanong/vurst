//! Refuses HTML that is far more expensive to parse than its size suggests.
//!
//! The HTML parsing algorithm searches its stack of open elements for most tags, so the time to
//! parse deeply nested input grows with the square of its size. This runs the same parser with a
//! sink that keeps no tree and counts what the parser asks of it, and stops at the first chunk that
//! goes over a limit.

use html5ever::driver::{parse_fragment, ParseOpts};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{local_name, ns, Attribute, ExpandedName, QualName};
use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;

/// Lets small documents nest as they like.
const BASE_BUDGET: u64 = 1_000_000;
/// Creating an element costs memory as well as time. A document can make the parser create many
/// more elements than it has tags, by leaving formatting tags open.
const ELEMENT_COST: u64 = 32;
/// The parser's root and the element the fragment is parsed in.
const CONTEXT_ELEMENTS: usize = 2;
const CHUNK_BYTES: usize = 4096;

/// Limits on HTML from people you do not trust. HTML over a limit is refused, not cut short.
#[derive(Clone, Copy, Debug)]
pub struct ParseLimits {
    /// The most elements that may be open at once. Formatting tags that are never closed count too,
    /// because the parser opens them again in every later block.
    pub max_depth: u32,
    /// Parser steps allowed for each byte of HTML, on top of a fixed allowance for small documents.
    /// It catches HTML that is slow to parse without being deep.
    pub max_work_per_byte: u32,
}

impl Default for ParseLimits {
    fn default() -> Self {
        Self {
            max_depth: 1000,
            max_work_per_byte: 32,
        }
    }
}

impl ParseLimits {
    pub(crate) fn from_options(max_depth: Option<u32>, max_work_per_byte: Option<u32>) -> Self {
        let defaults = Self::default();
        Self {
            max_depth: max_depth.unwrap_or(defaults.max_depth),
            max_work_per_byte: max_work_per_byte.unwrap_or(defaults.max_work_per_byte),
        }
    }
}

/// Whether `html` nests too deeply, or takes much more work to parse than its size suggests.
pub(crate) fn exceeds_parse_limits(html: &str, limits: ParseLimits) -> bool {
    let budget = BASE_BUDGET + u64::from(limits.max_work_per_byte) * html.len() as u64;
    let cost = Rc::new(Cell::new(0));
    let is_too_deep = Rc::new(Cell::new(false));
    let mut parser = parse_fragment(
        CostSink {
            cost: Rc::clone(&cost),
            max_depth: limits.max_depth as usize,
            is_too_deep: Rc::clone(&is_too_deep),
            open_elements: Rc::default(),
            open_formatting: Rc::default(),
        },
        ParseOpts::default(),
        QualName::new(None, ns!(html), local_name!("div")),
        vec![],
        false,
    );

    let mut rest = html;
    while !rest.is_empty() {
        let (chunk, tail) = rest.split_at(rest.floor_char_boundary(CHUNK_BYTES));
        parser.process(StrTendril::from(chunk));
        if is_too_deep.get() || cost.get() > budget {
            return true;
        }
        rest = tail;
    }
    parser.finish();
    is_too_deep.get() || cost.get() > budget
}

struct CostSink {
    cost: Rc<Cell<u64>>,
    max_depth: usize,
    is_too_deep: Rc<Cell<bool>>,
    open_elements: Rc<()>,
    open_formatting: Rc<()>,
}

impl CostSink {
    fn spend(&self, amount: u64) {
        self.cost.set(self.cost.get() + amount);
    }

    fn unnamed_node() -> Rc<Node> {
        Rc::new(Node {
            name: QualName::new(None, ns!(), local_name!("")),
            is_integration_point: false,
            _open_element: None,
            _open_formatting: None,
        })
    }
}

/// The sink keeps no tree, so a node lives only as long as the parser holds on to it.
struct Node {
    name: QualName,
    is_integration_point: bool,
    /// One reference per element that the parser still holds.
    _open_element: Option<Rc<()>>,
    /// One reference per formatting element with attributes that is still open. The parser lists at
    /// most three identical tags, so tags without attributes cannot make its list long.
    _open_formatting: Option<Rc<()>>,
}

/// The tags that the parser keeps in its list of active formatting elements.
fn is_formatting(name: &QualName) -> bool {
    name.ns == ns!(html)
        && matches!(
            name.local.as_ref(),
            "a" | "b"
                | "big"
                | "code"
                | "em"
                | "font"
                | "i"
                | "nobr"
                | "s"
                | "small"
                | "strike"
                | "strong"
                | "tt"
                | "u"
        )
}

impl TreeSink for CostSink {
    type Handle = Rc<Node>;
    type Output = ();
    type ElemName<'a> = ExpandedName<'a>;

    fn finish(self) {}

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> Rc<Node> {
        Self::unnamed_node()
    }

    fn elem_name<'a>(&'a self, target: &'a Rc<Node>) -> ExpandedName<'a> {
        self.spend(1);
        target.name.expanded()
    }

    fn create_element(
        &self,
        name: QualName,
        attrs: Vec<Attribute>,
        flags: ElementFlags,
    ) -> Rc<Node> {
        self.spend(ELEMENT_COST);
        // The sink's own reference stands for the element being created.
        if Rc::strong_count(&self.open_elements) > self.max_depth.saturating_add(CONTEXT_ELEMENTS) {
            self.is_too_deep.set(true);
        }
        let is_formatting = is_formatting(&name);
        let has_attributes = !attrs.is_empty();
        if is_formatting {
            // The parser compares each new formatting tag, attributes included, with the open ones,
            // without calling the sink.
            let open = Rc::strong_count(&self.open_formatting) as u64;
            self.spend(open * (1 + attrs.len() as u64));
        }
        Rc::new(Node {
            name,
            is_integration_point: flags.mathml_annotation_xml_integration_point,
            _open_element: Some(Rc::clone(&self.open_elements)),
            _open_formatting: (is_formatting && has_attributes)
                .then(|| Rc::clone(&self.open_formatting)),
        })
    }

    fn create_comment(&self, _text: StrTendril) -> Rc<Node> {
        Self::unnamed_node()
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> Rc<Node> {
        Self::unnamed_node()
    }

    fn append(&self, _parent: &Rc<Node>, _child: NodeOrText<Rc<Node>>) {}

    fn append_based_on_parent_node(
        &self,
        _element: &Rc<Node>,
        _prev_element: &Rc<Node>,
        _child: NodeOrText<Rc<Node>>,
    ) {
    }

    fn append_doctype_to_document(
        &self,
        _name: StrTendril,
        _public_id: StrTendril,
        _system_id: StrTendril,
    ) {
    }

    fn get_template_contents(&self, _target: &Rc<Node>) -> Rc<Node> {
        Self::unnamed_node()
    }

    fn same_node(&self, x: &Rc<Node>, y: &Rc<Node>) -> bool {
        self.spend(1);
        Rc::ptr_eq(x, y)
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    fn append_before_sibling(&self, _sibling: &Rc<Node>, _new_node: NodeOrText<Rc<Node>>) {}

    fn add_attrs_if_missing(&self, _target: &Rc<Node>, _attrs: Vec<Attribute>) {}

    fn remove_from_parent(&self, _target: &Rc<Node>) {}

    fn reparent_children(&self, _node: &Rc<Node>, _new_parent: &Rc<Node>) {}

    fn is_mathml_annotation_xml_integration_point(&self, handle: &Rc<Node>) -> bool {
        handle.is_integration_point
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_html_is_measured() {
        let html = concat!(
            "<!doctype html><html lang=en><body class=a><!-- comment --><?target data?>",
            "<table>text<b>bold<tr><td>cell</table>",
            "<b><i><p>misnested</b></i></p>",
            "<template><td>cell</template>",
            "<select><option>one<option>two</select>",
            "<math><annotation-xml encoding=text/html><p>text</annotation-xml></math>",
        );
        assert!(!exceeds_parse_limits(html, ParseLimits::default()));
    }

    #[test]
    fn depth_is_the_number_of_open_elements() {
        let nested = |depth: usize| "<div>".repeat(depth);
        let limits = ParseLimits {
            max_depth: 10,
            ..ParseLimits::default()
        };
        assert!(!exceeds_parse_limits(&nested(10), limits));
        assert!(exceeds_parse_limits(&nested(11), limits));
        assert!(!exceeds_parse_limits(&"<div>text</div>".repeat(50), limits));
    }

    #[test]
    fn callbacks_that_fragments_do_not_reach_cost_nothing() {
        let cost = Rc::new(Cell::new(0));
        let sink = CostSink {
            cost: Rc::clone(&cost),
            max_depth: 0,
            is_too_deep: Rc::default(),
            open_elements: Rc::default(),
            open_formatting: Rc::default(),
        };
        let text = StrTendril::new;
        let node = sink.create_pi(text(), text());
        sink.append_doctype_to_document(text(), text(), text());
        sink.set_quirks_mode(QuirksMode::NoQuirks);
        sink.append_before_sibling(&node, NodeOrText::AppendText(text()));
        assert_eq!(cost.get(), 0);
    }
}
