use vurst_markdown_node::extract_markdown_hashtags_sync as tags;

#[test]
fn excludes_reference_image_alt_even_with_trailing_text_on_definition() {
    assert_eq!(
        tags("![#alt][Photo]\n\n[photo]: https://example.org/image.jpg #visible"),
        ["#visible"]
    );
    assert_eq!(tags("![#literal][missing]"), ["#literal"]);
}

#[test]
fn preserves_order_and_spelling_for_visible_text() {
    assert_eq!(
        tags("&#35;A &num;B #A #credit&#45;cards_ #café foo#word #feed.www.items"),
        ["#A", "#B", "#A", "#credit-cards", "#feed.www.items"]
    );
    assert_eq!(tags("no tags"), Vec::<String>::new());
}

#[test]
fn distinguishes_code_and_escaped_markers_from_visible_labels() {
    assert_eq!(
        tags(r"\#escaped \\#visible `#code` [#Label](url#hidden) ![#alt](image)"),
        ["#visible", "#Label"]
    );
    assert_eq!(tags("> ~~~\n> #nested\noutside #yes"), ["#yes"]);
}

#[test]
fn ignores_paths_and_non_visible_html() {
    assert_eq!(
        tags("www.example.test/#first /wiki/Foo_(bar)#second (#yes) <code>#code</code> #tag"),
        ["#yes", "#tag"]
    );
    assert_eq!(
        tags("<script>#hidden</script><pre><code>#hidden</code></pre><span>#shown</span>"),
        ["#shown"]
    );
}

#[test]
fn keeps_tags_outside_paths_and_rejects_punctuation_only_markers() {
    assert_eq!(
        tags("(/wiki/Page#fragment)#after mailwww.example(#visible) #... /last#hidden"),
        ["#after", "#visible"]
    );
}

#[test]
fn preserves_text_inside_visible_inline_html() {
    assert_eq!(tags("see <span title='#attribute'>#text</span>"), ["#text"]);
}

#[test]
fn keeps_tags_in_adjacent_table_cells() {
    assert_eq!(
        tags("|URL|Tag|\n|---|---|\n|/docs#fragment|#topic|"),
        ["#topic"]
    );
}

#[test]
fn code_cannot_define_reference_images() {
    assert_eq!(tags("![#alt][label]\n\n~~~\n[label]: /x\n~~~"), ["#alt"]);
}

#[test]
fn maintains_hidden_context_across_inline_and_block_html() {
    assert_eq!(
        tags("Example <pre>\n\n#hidden\n\n</pre>\n\n#shown"),
        ["#shown"]
    );
    assert_eq!(tags("<div><pre>\n\n#hidden\n\n</pre> #shown"), ["#shown"]);
}

#[test]
fn preserves_escaped_punctuation_but_skips_escaped_hashes() {
    assert_eq!(
        tags(r"#credit\-cards #a\_b\.c \#ignored"),
        ["#credit-cards", "#a_b.c"]
    );
}

#[test]
fn separates_adjacent_link_labels_from_each_other_and_surrounding_prose() {
    assert_eq!(
        tags("see[#first](/a)[#second](/b)end"),
        ["#first", "#second"]
    );
}

#[test]
fn recognizes_real_definitions_after_fenced_examples() {
    assert_eq!(
        tags("![#alt][photo]\n\n~~~\n\n[example]: /x\n~~~\n\n[photo]: /y #caption"),
        ["#caption"]
    );
}

#[test]
fn fallback_labels_must_start_a_paragraph_and_use_unicode_case_folding() {
    assert_eq!(
        tags("paragraph\n[photo]: /image\n\n![#alt][photo]"),
        ["#alt"]
    );
    assert_eq!(
        tags("![#alt][STRASSE]\n\n[Straẞe]: /image #caption"),
        ["#caption"]
    );
}

#[test]
fn keeps_scanning_across_inline_markup_but_separates_blocks_and_hidden_content() {
    assert!(tags("<code>#hidden</code>").is_empty());
    assert_eq!(
        tags("#cre<span>dit</span> foo<span>#tag</span>"),
        ["#credit"]
    );
    assert_eq!(
        tags("<div>#one</div><div>#two<code>#hide</code>#three</div>"),
        ["#one", "#two", "#three"]
    );
}

#[test]
fn keeps_markdown_emphasis_boundaries_around_hashtags() {
    assert_eq!(tags("Some **#travel**-related tips"), ["#travel"]);
    assert_eq!(tags("try *#ideas*.now **#bold**.next"), ["#ideas", "#bold"]);
}

#[test]
fn skips_autolinks_but_keeps_authored_link_labels() {
    assert_eq!(tags("<#support@example.com>"), Vec::<String>::new());
    assert_eq!(
        tags(concat!(
            "<mailto:#hidden@example.com> [#help](mailto:support@example.com)\r\n",
            "é <#ignored@example.org> [#team@example.com](mailto:#team@example.com)"
        )),
        ["#help", "#team"]
    );
}

#[test]
fn partial_emphasis_preserves_hashtags_that_start_outside_formatting() {
    assert_eq!(
        tags("#**travel** #travel-*tips* #one**two**three"),
        ["#travel", "#travel-tips", "#onetwothree"]
    );
}

#[test]
fn emphasizing_a_fragment_does_not_end_the_url() {
    assert_eq!(
        tags("https://example.org/**#section** /docs/*#intro* www.example.net/**#part** #real"),
        ["#real"]
    );
}

#[test]
fn accepts_markers_on_either_side_of_emphasis() {
    assert_eq!(
        tags("**Monday**#travel Topics-**#food** ordinary#ignored"),
        ["#travel", "#food"]
    );
}

#[test]
fn a_url_wholly_inside_emphasis_ends_with_it() {
    assert_eq!(
        tags("**https://example.org**(#travel) **/docs#fragment**(#tips) /a/**b**#hidden"),
        ["#travel", "#tips"]
    );
}

#[test]
fn emphasized_url_prefixes_keep_adjacent_queries_and_fragments() {
    assert_eq!(
        tags(
            "**https://example.org/docs**?ref=#section **www.example.org**#anchor **/docs**(#real)"
        ),
        ["#real"]
    );
}

#[test]
fn www_inside_a_partially_emphasized_hashtag_is_not_a_url() {
    assert_eq!(
        tags("#**www.example**.com #feed.**www.example**.org"),
        ["#www.example.com", "#feed.www.example.org"]
    );
}

#[test]
fn transparent_html_does_not_consume_emphasis_edges() {
    assert_eq!(
        tags("foo-**<span>#topic</span>** **Monday**<span>#travel</span>"),
        ["#topic", "#travel"]
    );
}

#[test]
fn a_finished_path_does_not_hide_a_later_hashtag_boundary() {
    assert_eq!(
        tags("**(/docs)#travel**-related **(www.example.org)#news**-only"),
        ["#travel", "#news"]
    );
    assert_eq!(tags("**/docs\n#travel**-related"), ["#travel"]);
}

#[test]
fn a_styled_hash_can_start_a_tag_across_transparent_markup() {
    assert_eq!(tags("**#**<span>travel</span>"), ["#travel"]);
    assert_eq!(tags("**#<span></span>**<span>travel</span>"), ["#travel"]);
}
