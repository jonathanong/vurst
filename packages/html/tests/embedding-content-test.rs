use vurst_html_node::html_to_embedding_text;

#[test]
fn test_strips_link_url_keeps_text() {
    let html = "<p>Visit <a href=\"https://example.com\">our website</a> for more info.</p>";
    let result = html_to_embedding_text(html);
    assert!(result.contains("our website"), "link text should be kept");
    assert!(
        result.contains("for more info"),
        "surrounding text should be kept"
    );
    assert!(
        !result.contains("https://example.com"),
        "URL should be stripped"
    );
    assert!(
        !result.contains("href"),
        "HTML attribute should be stripped"
    );
}

#[test]
fn test_strips_image_url_keeps_alt_text() {
    let html = "<p><img src=\"https://example.com/photo.jpg\" alt=\"A beautiful sunset\"></p>";
    let result = html_to_embedding_text(html);
    assert!(
        result.contains("A beautiful sunset"),
        "alt text should be kept"
    );
    assert!(
        !result.contains("https://example.com"),
        "image URL should be stripped"
    );
    assert!(
        !result.contains("src="),
        "HTML attribute should be stripped"
    );
}

#[test]
fn test_strips_image_with_empty_alt() {
    let html = "<p><img src=\"https://example.com/img.png\" alt=\"\"></p>";
    let result = html_to_embedding_text(html);
    assert!(
        !result.contains("https://example.com"),
        "image URL should be stripped"
    );
}

#[test]
fn test_strips_image_without_alt() {
    let html = "<p><img src=\"https://example.com/img.png\"></p>";
    let result = html_to_embedding_text(html);
    assert!(
        !result.contains("https://example.com"),
        "image URL should be stripped"
    );
}

#[test]
fn test_preserves_heading_text() {
    let html = "<h1>Article Title</h1><p>Some body content here.</p>";
    let result = html_to_embedding_text(html);
    assert!(result.contains("Article Title"), "heading should be kept");
    assert!(
        result.contains("Some body content here"),
        "body text should be kept"
    );
}

#[test]
fn test_preserves_paragraph_text() {
    let html = "<p>First paragraph.</p><p>Second paragraph.</p>";
    let result = html_to_embedding_text(html);
    assert!(
        result.contains("First paragraph"),
        "first para should be kept"
    );
    assert!(
        result.contains("Second paragraph"),
        "second para should be kept"
    );
}

#[test]
fn test_empty_html() {
    assert_eq!(html_to_embedding_text(""), "");
}

#[test]
fn test_plain_text_passthrough() {
    let result = html_to_embedding_text("hello world");
    assert!(
        result.contains("hello world"),
        "plain text should pass through"
    );
}

#[test]
fn test_multiple_links_stripped() {
    let html =
        "<p>See <a href=\"https://a.com\">link A</a> and <a href=\"https://b.com\">link B</a>.</p>";
    let result = html_to_embedding_text(html);
    assert!(result.contains("link A"), "link A text should be kept");
    assert!(result.contains("link B"), "link B text should be kept");
    assert!(
        !result.contains("https://a.com"),
        "URL A should be stripped"
    );
    assert!(
        !result.contains("https://b.com"),
        "URL B should be stripped"
    );
}

#[test]
fn test_image_before_link_in_same_content() {
    // An image and a link in one paragraph both keep their text and lose their URL
    let html = "<p><img src=\"img.jpg\" alt=\"photo\"> and <a href=\"url\">text</a></p>";
    let result = html_to_embedding_text(html);
    assert!(result.contains("photo"), "image alt should be kept");
    assert!(result.contains("text"), "link text should be kept");
    assert!(!result.contains("img.jpg"), "image src should be stripped");
    assert!(!result.contains("url"), "link url should be stripped");
}

#[test]
fn test_strips_reference_style_link_definitions() {
    let html = "<p>Here is some text.</p>\n<p>[ref]: https://example.com \"Title\"</p>";
    let result = html_to_embedding_text(html);
    assert!(
        result.contains("Here is some text."),
        "normal text should be kept"
    );
    assert!(
        !result.contains("[ref]:"),
        "reference definition should be stripped"
    );
    assert!(
        !result.contains("https://example.com"),
        "reference URL should be stripped"
    );
    assert!(
        !result.contains("Title"),
        "reference title should be stripped"
    );
}

#[test]
fn test_strips_reference_style_link_definitions_no_title() {
    let html = "<p>Here is some text.</p>\n<p>[ref]: https://example.com</p>";
    let result = html_to_embedding_text(html);
    assert!(
        result.contains("Here is some text."),
        "normal text should be kept"
    );
    assert!(
        !result.contains("[ref]:"),
        "reference definition should be stripped"
    );
    assert!(
        !result.contains("https://example.com"),
        "reference URL should be stripped"
    );
}

#[test]
fn test_whitespace_only() {
    let html = "   \n\t  ";
    assert_eq!(html_to_embedding_text(html), "");
}

#[test]
fn test_only_tags() {
    let html = "<div><span><br></span></div>";
    assert_eq!(html_to_embedding_text(html), "");
}

#[test]
fn test_invalid_html() {
    let html = "<div unclosed tag << > text";
    let result = html_to_embedding_text(html);
    // boilerstrip tries its best to parse it
    assert!(
        result.contains("text"),
        "text should be recovered from invalid html"
    );
}

#[test]
fn test_deeply_nested_html() {
    let mut html = String::new();
    let depth = 100; // boilerstrip/html5ever seems to have a lower depth limit
    for _ in 0..depth {
        html.push_str("<div>");
    }
    html.push_str("deep content");
    for _ in 0..depth {
        html.push_str("</div>");
    }
    let result = html_to_embedding_text(&html);
    assert!(result.contains("deep content"));
}

#[test]
fn test_huge_input() {
    let snippet = "<p>Some text with <a href=\"https://example.com\">a link</a> and <img src=\"img.jpg\" alt=\"an image\">.</p>\n";
    let html = snippet.repeat(10000); // Create a string ~1MB in size

    let result = html_to_embedding_text(&html);

    // Check that we successfully processed the huge input and output scaled accordingly
    assert!(result.len() > 100_000);
    assert_eq!(result.matches("Some text with").count(), 10_000);
    assert!(!result.contains("example.com"));
    assert!(!result.contains("img.jpg"));
    assert!(result.contains("Some text with"));
}

#[test]
fn test_strips_reference_style_link_definitions_with_brackets() {
    let html = "<p>Here is some text.</p>\n<p>[ref]: &lt;https://example.com&gt;</p>";
    let result = html_to_embedding_text(html);
    assert!(
        result.contains("Here is some text."),
        "normal text should be kept"
    );
    assert!(
        !result.contains("[ref]:"),
        "reference definition should be stripped"
    );
    assert!(
        !result.contains("https://example.com"),
        "reference URL should be stripped"
    );
}

#[test]
fn keeps_alt_text_as_written() {
    for (alt, expected) in [
        ("[a", "[a"),
        ("a] b", "a] b"),
        ("Figure [1]", "Figure [1]"),
        (r"C:\dir", r"C:\dir"),
        ("Q&amp;A &lt;b&gt; <i> &quot;x&quot;", r#"Q&A <b> <i> "x""#),
    ] {
        let html = format!(r#"<p>See <img src="/x.png" alt="{alt}"> here</p>"#);
        assert_eq!(
            html_to_embedding_text(&html),
            format!("See {expected} here")
        );
    }
}

#[test]
fn leaves_no_part_of_a_url() {
    for (html, expected) in [
        (
            r#"<b><a href="https://en.wikipedia.org/wiki/Rust_(programming_language)">Rust</a></b>"#,
            "**Rust**",
        ),
        (
            r#"<b><a href="https://example.com/a">[PDF]</a></b>"#,
            "**[PDF]**",
        ),
        (
            r#"<b><a href="https://example.com/a">a] b</a></b>"#,
            "**a] b**",
        ),
        (r#"<b><img src="/a_(1).png" alt="x"></b>"#, "**x**"),
        (
            r#"<a href="/a_((b))"><img src="/c.png" alt="[d"> e</a>"#,
            "[d e",
        ),
        (r#"<A HREF='/a'>One</A> <a href=/b>two</a>"#, "One two"),
    ] {
        assert_eq!(html_to_embedding_text(html), expected, "{html}");
    }
}

#[test]
fn drops_links_within_the_page() {
    let html = r##"<p>Intro <a href="#top">Back to top</a><a name="x">Anchor</a></p>"##;
    assert_eq!(html_to_embedding_text(html), "Intro");
}

#[test]
fn keeps_the_text_after_an_unclosed_anchor() {
    for anchor in [
        r#"<a name="s1">"#,
        r#"<a name="s1"/>"#,
        r##"<a href="#s1">"##,
    ] {
        let html =
            format!(r#"<p>Start {anchor}Intro. <a href="/x">docs</a> for more.</p><p>Next</p>"#);
        assert_eq!(
            html_to_embedding_text(&html),
            "Start docs for more.\n\nNext",
            "{anchor}"
        );
    }
}

#[test]
fn keeps_text_after_a_bracketed_label() {
    for (html, expected) in [
        (
            r#"<p><a href="https://e.com/v">[Video]</a>: Launch day</p>"#,
            "[Video]: Launch day",
        ),
        (
            "<p>[Update]: The API shuts down Friday.</p>",
            "[Update]: The API shuts down Friday.",
        ),
    ] {
        assert_eq!(html_to_embedding_text(html), expected);
    }
}

#[test]
fn replaces_image_tags_that_parse_as_img() {
    assert_eq!(
        html_to_embedding_text(r#"<p>See <image src="/a.png" alt="x"> here</p>"#),
        "See x here"
    );
}

#[test]
fn html_that_nests_too_deeply_gives_no_text() {
    let page = |depth: usize| html_to_embedding_text(&format!("text{}", "<div>".repeat(depth)));
    assert_eq!(page(1_000), "text");
    assert_eq!(page(1_001), "");
}

#[test]
fn html_that_is_too_slow_to_parse_without_its_urls_gives_no_text() {
    let page = |paragraphs: usize| {
        html_to_embedding_text(&format!(
            "<a href=\"https://example.com/{}\">text</a>{}{}",
            "a".repeat(200_000),
            "<div>".repeat(900),
            "<p></p>".repeat(paragraphs)
        ))
    };
    assert_eq!(page(10), "text");
    assert_eq!(page(2_500), "");
}
