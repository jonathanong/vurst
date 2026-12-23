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
    for parse_as in [ParseAs::Document, ParseAs::Fragment] {
        assert!(!exceeds_parse_limits(
            html,
            parse_as,
            ParseLimits::default()
        ));
    }
}

#[test]
fn depth_is_the_number_of_open_elements() {
    let nested = |depth: usize| "<div>".repeat(depth);
    let limits = ParseLimits {
        max_depth: 10,
        ..ParseLimits::default()
    };
    for parse_as in [ParseAs::Document, ParseAs::Fragment] {
        let is_refused = |html: &str| exceeds_parse_limits(html, parse_as, limits);
        assert!(!is_refused(&nested(10)), "{parse_as:?}");
        assert!(is_refused(&nested(11)), "{parse_as:?}");
        assert!(!is_refused(&"<div>text</div>".repeat(50)), "{parse_as:?}");
    }
}

#[test]
fn callbacks_that_fragments_do_not_reach_cost_nothing() {
    let cost = Rc::new(Cell::new(0));
    let sink = CostSink {
        cost: Rc::clone(&cost),
        max_open_elements: 0,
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

#[test]
fn adding_attributes_to_an_open_element_costs_work() {
    let repeated = |tag: &str, count: usize| -> String {
        (0..count).map(|i| format!("<{tag} a{i}>")).collect()
    };
    let is_refused =
        |html: &str, parse_as| exceeds_parse_limits(html, parse_as, ParseLimits::default());
    for (tag, parse_as) in [
        ("html", ParseAs::Fragment),
        ("html", ParseAs::Document),
        ("body", ParseAs::Document),
    ] {
        assert!(
            is_refused(&repeated(tag, 20_000), parse_as),
            "{tag} {parse_as:?}"
        );
        assert!(
            !is_refused(&repeated(tag, 100), parse_as),
            "{tag} {parse_as:?}"
        );
    }
}

#[test]
fn every_attribute_that_a_tag_adds_costs_work() {
    let attributes: Vec<String> = (0..20_000).map(|i| format!("a{i}")).collect();
    let html: String = attributes
        .chunks(1_000)
        .map(|names| format!("<html {}>", names.join(" ")))
        .collect();
    for parse_as in [ParseAs::Document, ParseAs::Fragment] {
        assert!(
            exceeds_parse_limits(&html, parse_as, ParseLimits::default()),
            "{parse_as:?}"
        );
    }
}

#[test]
fn nested_framesets_count_in_a_document() {
    let html = "<frameset>".repeat(2_000);
    assert!(exceeds_parse_limits(
        &html,
        ParseAs::Document,
        ParseLimits::default()
    ));
    // A fragment ignores the tag.
    assert!(!exceeds_parse_limits(
        &html,
        ParseAs::Fragment,
        ParseLimits::default()
    ));
}
