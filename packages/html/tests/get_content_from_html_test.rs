use napi::bindgen_prelude::Buffer;
use vurst_html_node::{get_content_from_html, CrawlerHtmlToMarkdownOptions};

#[test]
fn test_get_content_from_html_input_size_limit() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let huge_buffer = Buffer::from(vec![0; 10 * 1024 * 1024 + 1]);
        let result =
            get_content_from_html(huge_buffer, CrawlerHtmlToMarkdownOptions::default()).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.reason.contains("Input too large"));
    });
}

#[test]
fn html_over_the_limits_comes_back_empty() {
    let html = format!("<title>Deep</title>{}text", "<div>".repeat(20));
    let convert = |max_depth| {
        let options = CrawlerHtmlToMarkdownOptions {
            max_depth,
            ..CrawlerHtmlToMarkdownOptions::default()
        };
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(get_content_from_html(
                Buffer::from(html.clone().into_bytes()),
                options,
            ))
            .unwrap()
    };
    let allowed = convert(None);
    assert_eq!(allowed.content, "text");
    let refused = convert(Some(10));
    assert_eq!(refused.content, "");
    assert!(refused.title.is_none());
}

fn content_of(html: String, css_selectors_to_remove: Option<Vec<String>>) -> String {
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(get_content_from_html(
            Buffer::from(html.into_bytes()),
            CrawlerHtmlToMarkdownOptions {
                css_selectors_to_remove,
                ..Default::default()
            },
        ))
        .unwrap()
        .content
}

#[test]
fn nesting_that_appears_after_removing_elements_is_refused() {
    // In the input every </div> closes its <div>. Removing <style> also removes the </div>.
    let unit = "<div><svg><style></div></style>";
    let html = |count: usize| unit.repeat(count) + "<p>text</p>";
    assert_eq!(content_of(html(2_000), None), "");
    assert!(content_of(html(5), None).contains("text"));
}

#[test]
fn html_within_the_limits_converts_as_it_does_without_them() {
    let list = "<ul><li>1</li><li>2</li><li>3</li><li>4</li><li>5</li></ul>";
    let nested = "<nav><p>menu</p></nav><style>a { b: c }</style><p>text</p>";
    for (html, selector) in [
        (list, "li:first-child"),
        (list, "li:nth-child(2)"),
        (list, "li:first-of-type"),
        (nested, "nav"),
        // Removing <b> joins the text on both sides of it into a <script> tag.
        ("<<b class=ad></b>script>hidden</script><p>text</p>", ".ad"),
    ] {
        let selectors = vec![selector.to_string()];
        let expected = boilerstrip::convert(
            html,
            &boilerstrip::ConvertOptions {
                css_selectors_to_remove: selectors.clone(),
                ..Default::default()
            },
        );
        let content = content_of(html.to_string(), Some(selectors));
        assert_eq!(content, expected.content, "{selector}");
        assert!(!content.is_empty(), "{selector}");
    }
    let content = content_of(list.to_string(), Some(vec!["li:first-child".to_string()]));
    assert!(!content.contains('1') && content.contains('2') && content.contains('5'));
}

#[test]
fn ordinary_html_with_scripts_styles_and_removed_elements_is_kept() {
    let html = "<style>p { color: red }</style><script>if (a < b) { c() }</script>\
                <nav>menu</nav><p>text</p>";
    let content = content_of(html.repeat(500), Some(vec!["nav".to_string()]));
    assert_eq!(content.matches("text").count(), 500);
    assert!(!content.contains("menu") && !content.contains("color"));
}
