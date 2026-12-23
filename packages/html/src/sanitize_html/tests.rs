use crate::parse_limits::{exceeds_parse_limits, ParseAs, ParseLimits};

use super::{sanitize_rss_html_sync, SanitizeRssHtmlOptions, SanitizeRssHtmlResult};

fn sanitize(html: &str) -> SanitizeRssHtmlResult {
    sanitize_rss_html_sync(html, &SanitizeRssHtmlOptions::default())
}

fn sanitize_with_proxy(html: &str, keys: Vec<String>) -> SanitizeRssHtmlResult {
    sanitize_rss_html_sync(
        html,
        &SanitizeRssHtmlOptions {
            proxy_images: true,
            image_proxy_signing_keys: std::sync::Arc::from(keys),
            ..SanitizeRssHtmlOptions::default()
        },
    )
}

#[test]
fn test_empty_input() {
    let result = sanitize("");
    assert_eq!(result.html, "");
    assert!(result.first_image_src.is_none());
}

#[test]
fn test_first_image_src_captured() {
    let html = r#"<p>Text</p><img src="https://example.com/photo.jpg" alt="photo">"#;
    let result = sanitize(html);
    assert_eq!(
        result.first_image_src.as_deref(),
        Some("https://example.com/photo.jpg")
    );
}

#[test]
fn test_first_image_src_skips_relative() {
    let html = r#"<img src="/relative.jpg"><img src="https://example.com/photo.jpg">"#;
    let result = sanitize(html);
    assert_eq!(
        result.first_image_src.as_deref(),
        Some("https://example.com/photo.jpg")
    );
}

#[test]
fn test_first_image_src_none_when_no_external_img() {
    let html = r"<p>No images</p>";
    let result = sanitize(html);
    assert!(result.first_image_src.is_none());
}

#[test]
fn container_tag_fast_path_checks_lengths() {
    assert!(!super::sanitize::may_have_empty_container("<>"));
    assert!(!super::sanitize::may_have_empty_container("<a></a>"));
    assert!(!super::sanitize::may_have_empty_container("<aa></aa>"));
    assert!(super::sanitize::may_have_empty_container("<aside></aside>"));
    assert!(!super::sanitize::may_have_empty_container(
        "<articlex></articlex>"
    ));
    assert!(!super::sanitize::may_have_empty_container(
        "<asidebook></asidebook>"
    ));
    assert!(super::sanitize::may_have_empty_container("<div></div>"));
    assert!(!super::sanitize::may_have_empty_container("<dive></dive>"));
    assert!(super::sanitize::may_have_empty_container(
        "<details></details>"
    ));
    assert!(super::sanitize::may_have_empty_container(
        "<figure></figure>"
    ));
    assert!(super::sanitize::may_have_empty_container(
        "<figcaption></figcaption>"
    ));
    assert!(!super::sanitize::may_have_empty_container("<fig></fig>"));
    assert!(super::sanitize::may_have_empty_container(
        "<header></header>"
    ));
    assert!(!super::sanitize::may_have_empty_container("<head></head>"));
    assert!(super::sanitize::may_have_empty_container("<main></main>"));
    assert!(!super::sanitize::may_have_empty_container(
        "<mains></mains>"
    ));
    assert!(super::sanitize::may_have_empty_container("<nav></nav>"));
    assert!(!super::sanitize::may_have_empty_container(
        "<navigate></navigate>"
    ));
    assert!(super::sanitize::may_have_empty_container("<p> </p>"));
    assert!(super::sanitize::may_have_empty_container("<P> </P>"));
    assert!(!super::sanitize::may_have_empty_container("<pp> </pp>"));
    assert!(super::sanitize::may_have_empty_container("<span> </span>"));
    assert!(super::sanitize::may_have_empty_container(
        "<section> </section>"
    ));
    assert!(!super::sanitize::may_have_empty_container(
        "<sections> </sections>"
    ));
    assert!(!super::sanitize::may_have_empty_container(
        "<summarys> </summarys>"
    ));
}

#[test]
fn test_proxy_off_preserves_src() {
    let html = r#"<img src="https://example.com/photo.jpg">"#;
    let result = sanitize(html);
    assert!(result.html.contains("https://example.com/photo.jpg"));
}

#[test]
fn test_proxy_on_rewrites_src() {
    let html = r#"<img src="https://example.com/photo.jpg">"#;
    let result = sanitize_with_proxy(html, vec![]);
    assert!(!result.html.contains("https://example.com"));
    assert!(result.html.contains("/proxy/"));
}

#[test]
fn test_proxy_on_with_key_adds_sig() {
    let key = "deadbeef".repeat(8); // 64 hex chars = 32 bytes
    let html = r#"<img src="https://example.com/photo.jpg">"#;
    let result = sanitize_with_proxy(html, vec![key]);
    assert!(result.html.contains("sig="));
}

#[test]
fn test_proxy_skips_relative_src() {
    let html = r#"<img src="/local/image.jpg">"#;
    let result = sanitize_with_proxy(html, vec![]);
    assert!(result.html.contains("/local/image.jpg"));
    assert!(!result.html.contains("/proxy/"));
}

#[test]
fn test_proxy_skips_already_proxied() {
    let html = r#"<img src="/proxy/abc123">"#;
    let result = sanitize_with_proxy(html, vec![]);
    // Should NOT be double-proxied
    assert!(!result.html.contains("/proxy//proxy/"));
    assert_eq!(result.html.matches("/proxy/").count(), 1);
}

#[test]
fn test_first_image_src_is_original_before_proxy() {
    let html = r#"<img src="https://example.com/photo.jpg">"#;
    let result = sanitize_with_proxy(html, vec![]);
    // first_image_src should be the original URL, not the proxied one
    assert_eq!(
        result.first_image_src.as_deref(),
        Some("https://example.com/photo.jpg")
    );
    // but the rendered HTML should have the proxied src
    assert!(result.html.contains("/proxy/"));
}

#[test]
fn test_dangerous_elements_removed() {
    let html = r"<p>Hello</p><script>alert(1)</script>";
    let result = sanitize(html);
    assert!(!result.html.contains("<script>"));
    assert!(result.html.contains("<p>Hello</p>"));
}

#[test]
fn detects_dangerous_url_scheme_fast_paths() {
    assert!(super::sanitize::has_dangerous_url_scheme(
        "da\tta:text/html"
    ));
    assert!(super::sanitize::has_dangerous_url_scheme(
        "vb\tscript:MsgBox(1)"
    ));
    assert!(!super::sanitize::has_dangerous_url_scheme(
        "java-safe:alert(1)"
    ));
}

#[test]
fn test_lazy_loading_added() {
    let html = r#"<img src="https://example.com/photo.jpg">"#;
    let result = sanitize(html);
    assert!(result.html.contains("loading=\"lazy\""));
    assert!(result.html.contains("fetchpriority=\"low\""));
    assert!(result.html.contains("decoding=\"async\""));
}

#[test]
fn test_proxy_on_handles_img_without_src() {
    let result = sanitize_with_proxy("<img alt=\"empty\">", vec![]);
    assert!(result.html.contains("alt=\"empty\""));
    assert!(!result.html.contains("/proxy/"));
}

#[test]
fn sanitizes_links_and_detaches_empty_containers() {
    let result = sanitize(
        r#"<section><a href="/safe" rel="old" target="_self">Safe</a></section><div><span> </span></div>"#,
    );

    assert!(result.html.contains(r#"rel="nofollow noopener""#));
    assert!(result.html.contains(r#"target="_blank""#));
    assert!(!result.html.contains("<div>"));
    assert!(!result.html.contains("<span>"));
}

#[test]
fn empty_container_preflight_skips_non_empty_fragments() {
    assert!(!super::sanitize::may_have_empty_container(
        "<p>Hello</p><img src=\"photo.jpg\">"
    ));
    assert!(!super::sanitize::may_have_empty_container("<div"));
    assert!(!super::sanitize::may_have_empty_container("<div>&#;</div>"));
    // Trailing ASCII whitespace with no closing tag: all remaining bytes after
    // the opening tag are whitespace, so iter().position returns None and the
    // None arm sets i = bytes.len() before breaking.
    assert!(!super::sanitize::may_have_empty_container("<div>   "));
    // Same None arm via vertical tab (0x0B): treated as whitespace by the
    // predicate (b == 0x0B) but not by u8::is_ascii_whitespace.
    assert!(!super::sanitize::may_have_empty_container("<p>\x0b\x0b"));
    // None arm reached after consuming a whitespace entity: the spaces after
    // &nbsp; scan to None since they run to end-of-input with no < present.
    assert!(!super::sanitize::may_have_empty_container(
        "<div>  &nbsp;   "
    ));
    // Non-ASCII, non-whitespace content (e.g. CJK): the fast-path byte scan
    // returns Some(0), the byte is not ASCII, and the Unicode decode finds a
    // non-whitespace char, exercising the `!ch.is_whitespace()` break arm.
    assert!(!super::sanitize::may_have_empty_container(
        "<div>\u{4e2d}</div>"
    ));
    assert!(!super::sanitize::may_have_empty_container(
        "<p>\u{00e9}</p>"
    ));
}

#[test]
fn empty_container_preflight_detects_cleanup_candidates() {
    assert!(super::sanitize::may_have_empty_container("<div></div>"));
    assert!(super::sanitize::may_have_empty_container("<span> </span>"));
    assert!(super::sanitize::may_have_empty_container(
        "<section>\n</section>"
    ));
    assert!(super::sanitize::may_have_empty_container("<p>\t</p>"));
    assert!(super::sanitize::may_have_empty_container(
        "<article data-origin=\"rss\"> \n\t</article>"
    ));
    assert!(super::sanitize::may_have_empty_container(
        "<div data-note=\">\"> </div>"
    ));
    assert!(super::sanitize::may_have_empty_container(
        "<span title='>'> </span>"
    ));
    assert!(super::sanitize::may_have_empty_container(
        "<figure>\n \t </figure>"
    ));
    assert!(super::sanitize::may_have_empty_container("<DIV></div>"));
    assert!(super::sanitize::may_have_empty_container(
        "<div>\u{00a0}</div>"
    ));
    assert!(super::sanitize::may_have_empty_container(
        "<div>\u{2003}</div>"
    ));
    assert!(super::sanitize::may_have_empty_container(
        "<section>&nbsp;</section>"
    ));
    assert!(super::sanitize::may_have_empty_container(
        "<article>&#8195;</article>"
    ));
    assert!(super::sanitize::may_have_empty_container("<p>&#x2003;</p>"));
    // Vertical tab (0x0B) as whitespace: treated by predicate (b == 0x0B) but
    // NOT by u8::is_ascii_whitespace, so it doesn't trigger the fast None arm.
    assert!(super::sanitize::may_have_empty_container("<div>\x0b</div>"));
    // Long ASCII whitespace run: exercises multiple bytes in the fast-path
    // position scan before finding the closing-tag <.
    assert!(super::sanitize::may_have_empty_container(
        "<div>          \n\n\t\t\r\n</div>"
    ));
    // Decimal entity &#32; (space): whitespace codepoint via numeric entity.
    assert!(super::sanitize::may_have_empty_container(
        "<section>&#32;</section>"
    ));
}

#[test]
fn costly_nesting_is_refused() {
    let distinct_formatting: String = (0..16_000).map(|i| format!("<b id={i}>")).collect();
    let cases = [
        ("nested blocks", "<div>".repeat(16_000)),
        ("nested lists", "<ul><li>".repeat(16_000)),
        ("blocks nested in links", "<a><div>".repeat(16_000)),
        (
            "open formatting tags with different attributes",
            distinct_formatting,
        ),
    ];
    for (name, open_tags) in cases {
        let html = format!(r#"<img src="https://example.com/a.jpg">{open_tags}text"#);
        // Without a depth limit, the work limit still refuses it.
        for max_depth in [ParseLimits::default().max_depth, u32::MAX] {
            let result = sanitize_with_limits(&html, max_depth, 32);
            assert_eq!(result.html, "", "{name}");
            assert!(result.first_image_src.is_none(), "{name}");
        }
    }
}

#[test]
fn nesting_that_only_the_output_has_is_refused() {
    // The parser stops its search at <applet>, which the sanitizer then unwraps. The empty <p>
    // is what makes the sanitizer parse its own output.
    let html = format!("<p></p>{}text", "<div><applet>".repeat(16_000));
    let limits = ParseLimits {
        max_depth: u32::MAX,
        ..ParseLimits::default()
    };
    assert!(!exceeds_parse_limits(&html, ParseAs::Fragment, limits));
    assert_eq!(sanitize_with_limits(&html, u32::MAX, 32).html, "");
}

#[test]
fn callers_can_change_the_limits() {
    let html = format!("{}text", "<div>".repeat(2_000));
    assert_eq!(sanitize(&html).html, "");
    assert_eq!(sanitize_with_limits(&html, 5_000, 32).html, "");
    assert!(sanitize_with_limits(&html, 5_000, 1_000)
        .html
        .contains("text"));
    assert_eq!(sanitize_with_limits(&html, 1_999, 1_000).html, "");
}

fn sanitize_with_limits(
    html: &str,
    max_depth: u32,
    max_work_per_byte: u32,
) -> SanitizeRssHtmlResult {
    let parse_limits = ParseLimits {
        max_depth,
        max_work_per_byte,
    };
    sanitize_rss_html_sync(
        html,
        &SanitizeRssHtmlOptions {
            parse_limits,
            ..SanitizeRssHtmlOptions::default()
        },
    )
}

#[test]
fn large_ordinary_html_is_kept() {
    let article =
        "<p>Some <b>bold</b> text, <a href=\"https://example.com/\" title=t>a link</a>.</p>";
    let cases = [
        ("long article", article.repeat(10_000)),
        (
            "article in nested wrappers",
            format!("{}{}", "<div>".repeat(60), article.repeat(5_000)),
        ),
        (
            "tables in nested tables",
            format!(
                "{}{}",
                "<table><tr><td>".repeat(60),
                "<table><tr><td>text</td></tr></table>".repeat(5_000)
            ),
        ),
        (
            "unclosed and misnested tags",
            "<p><b>Title<p>text <i>it</b> more</i><br><li>text".repeat(3_000),
        ),
        (
            "bold tags that are never closed",
            format!("{}text", "<b>".repeat(900)),
        ),
    ];
    for (name, html) in cases {
        assert!(sanitize(&html).html.contains("text"), "{name}");
    }
}
