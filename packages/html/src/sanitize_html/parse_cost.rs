//! Refuses HTML that is far more expensive to parse than its size suggests.
//!
//! The HTML parsing algorithm searches its stack of open elements for most tags, so the time to
//! parse deeply nested input grows with the square of its size. This runs the same parser with a
//! sink that keeps no tree and counts what the parser asks of it, and stops at the first chunk that
//! goes over budget.

use html5ever::driver::{parse_fragment, ParseOpts};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{local_name, ns, Attribute, ExpandedName, QualName};
use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;

/// Lets small documents nest as they like.
const BASE_BUDGET: u64 = 1_000_000;
const BUDGET_PER_BYTE: u64 = 32;
/// Creating an element costs memory as well as time. A document can make the parser create many
/// more elements than it has tags, by leaving formatting tags open.
const ELEMENT_COST: u64 = 32;
const CHUNK_BYTES: usize = 4096;

/// Whether parsing `html` takes much more work than a normal document of its size.
pub(super) fn is_too_costly_to_parse(html: &str) -> bool {
    let budget = BASE_BUDGET + BUDGET_PER_BYTE * html.len() as u64;
    let cost = Rc::new(Cell::new(0));
    let mut parser = parse_fragment(
        CostSink {
            cost: Rc::clone(&cost),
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
        if cost.get() > budget {
            return true;
        }
        rest = tail;
    }
    parser.finish();
    cost.get() > budget
}

struct CostSink {
    cost: Rc<Cell<u64>>,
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
            _open_formatting: None,
        })
    }
}

/// The sink keeps no tree, so a node lives only as long as the parser holds on to it.
struct Node {
    name: QualName,
    is_integration_point: bool,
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
        assert!(!is_too_costly_to_parse(html));
    }

    #[test]
    fn callbacks_that_fragments_do_not_reach_cost_nothing() {
        let cost = Rc::new(Cell::new(0));
        let sink = CostSink {
            cost: Rc::clone(&cost),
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
