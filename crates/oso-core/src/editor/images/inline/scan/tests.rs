//! Tests of the links to pictures found on a line, Org's and Markdown's, those read and those
//! not.
//!
//! Must not depend on: the editor or the host; lines are made here.

use super::{markdown, org};

fn paths(line: &str, found: &[std::ops::Range<usize>]) -> Vec<String> {
    found
        .iter()
        .map(|path| line[path.clone()].to_owned())
        .collect()
}

fn org_paths(line: &str) -> Vec<String> {
    paths(line, &org(line))
}

fn markdown_paths(line: &str) -> Vec<String> {
    paths(line, &markdown(line))
}

#[test]
fn org_reads_file_links_in_brackets_with_no_description_and_paths_org_takes_for_files() {
    assert_eq!(org_paths("[[file:red.png]]"), ["red.png"]);
    assert_eq!(org_paths("see [[file:a/b.JPG::search]] here"), ["a/b.JPG"]);
    assert_eq!(
        org_paths("[[./x.svg]] [[../y.gif]]"),
        ["./x.svg", "../y.gif"]
    );
    assert_eq!(
        org_paths("[[/abs/z.webp]] [[~/p.jpeg]]"),
        ["/abs/z.webp", "~/p.jpeg"]
    );
    assert_eq!(org_paths("- [[file:pic.tiff]]"), ["pic.tiff"]);
}

#[test]
fn org_reads_plain_file_links_outside_other_markup() {
    assert_eq!(org_paths("file:plain.png and more"), ["plain.png"]);
    assert_eq!(org_paths("(file:end.png)."), ["end.png"]);
    assert_eq!(
        org_paths("x file:a.png, [[file:b.png]]"),
        ["a.png", "b.png"]
    );
    // Part of a word, in verbatim or code, or in a link's description.
    assert!(org_paths("myfile:a.png").is_empty());
    assert!(org_paths("=file:a.png= ~[[file:b.png]]~").is_empty());
    assert!(org_paths("[[file:big.png][file:small.png]]").is_empty());
}

#[test]
fn org_reads_no_description_link_other_type_address_or_file_that_is_no_picture() {
    assert!(org_paths("[[file:red.png][Red]]").is_empty());
    assert!(org_paths("[[https://example.com/x.png]]").is_empty());
    assert!(org_paths("https://example.com/x.png").is_empty());
    assert!(org_paths("[[attachment:x.png]] [[id:x.png]]").is_empty());
    assert!(
        org_paths("[[x.png]]").is_empty(),
        "a fuzzy link, not a file"
    );
    assert!(org_paths("[[file:notes.txt]] [[file:png]] [[file:.png]]").is_empty());
    assert!(org_paths("[[file:/ssh:host:/x.png]] [[file://host/x.png]]").is_empty());
}

#[test]
fn markdown_reads_images_with_local_paths() {
    assert_eq!(markdown_paths("![alt](red.png)"), ["red.png"]);
    assert_eq!(
        markdown_paths("a ![x](dir/b.PNG \"Title\") b"),
        ["dir/b.PNG"]
    );
    assert_eq!(
        markdown_paths("![x](<with space.png> 'T')"),
        ["with space.png"]
    );
    assert_eq!(markdown_paths("![a [b] c](p(1).gif)"), ["p(1).gif"]);
    assert_eq!(markdown_paths("[![x](in.png)](https://e.com)"), ["in.png"]);
    assert_eq!(
        markdown_paths("![a](/abs.png) ![b](~/h.svg)"),
        ["/abs.png", "~/h.svg"]
    );
}

#[test]
fn markdown_reads_no_link_address_code_span_or_file_that_is_no_picture() {
    assert!(markdown_paths("[not an image](x.png)").is_empty());
    assert!(markdown_paths("![x](https://e.com/x.png)").is_empty());
    assert!(markdown_paths("![x](file:///x.png) ![y](data:image/png,AA)").is_empty());
    assert!(markdown_paths("![x](//host/x.png)").is_empty());
    assert!(markdown_paths("`![x](code.png)` ``![y](z.png)``").is_empty());
    assert!(markdown_paths("\\![x](escaped.png)").is_empty());
    assert!(markdown_paths("![x](notes.md) ![y](x.png").is_empty());
    assert!(markdown_paths("![x]()").is_empty());
    // An unclosed backtick is text.
    assert_eq!(markdown_paths("` ![x](a.png)"), ["a.png"]);
}
