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
