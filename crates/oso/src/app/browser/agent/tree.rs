//! A page's accessibility tree as an agent reads it (ADR 0206, "The agent", B6a, the author's
//! Q2 (a)): Chromium's own, from `Accessibility.getFullAXTree`, as rows of a role, a name and a
//! reference the agent's later acts name a node by (B6b).
//!
//! Must not depend on: the app, CEF or the channel; this reads an answer's bytes only, off the
//! UI thread.
//!
//! - The answer is a site's text, read as untrusted bytes: only its expected shape, at most
//!   [`MOST_NODES`] nodes read and [`MOST_ROWS`] rows made, walked without recursion, each node
//!   once, however its parents and children name each other.
//! - A node Chromium ignores, and a `generic` or `none` one with no name, gives no row; its
//!   children take its place. An `InlineTextBox` gives none, nor does a text that only repeats
//!   its parent's name.
//! - A reference is a number, from 1, for each node with a DOM node, kept with that node's
//!   backend id, which only oso holds; a node keeps it across the reads of its document
//!   (`views::Refs`, ADR 0276).
//! - The rows are given three ways (`views`): the whole tree, the elements one acts on, and the
//!   outline.
//! - The tree of a page the person lent (B6c) gives no node's value, nor the children of a
//!   field one types in, which repeat it.

use serde_json::Value;

use super::fence::{MOST_LINE, cleaned};
use super::framed::Gave;
use super::views::{self, Entry, FRAME, Refs};

/// The most nodes of an answer read.
const MOST_NODES: usize = 100_000;
/// The most rows a tree is given; past them, a row says so.
pub(super) const MOST_ROWS: usize = 5_000;
/// The deepest a row is indented.
const MOST_DEPTH: usize = 40;
/// The roles of the fields one types in, whose children repeat the value typed.
const TYPED: &[&str] = &["textbox", "searchbox", "spinbutton", "combobox"];

/// A page's tree, as rows, its elements and its outline, and the DOM node each reference
/// stands for.
#[derive(Debug, Default)]
pub struct Tree {
    /// Each row as read, which a section is taken from.
    pub(super) entries: Vec<Entry>,
    pub(super) rows: Vec<String>,
    pub(super) elements: Vec<String>,
    pub(super) outline: Vec<String>,
    pub(super) refs: Refs,
}

/// One node of the answer, as read.
struct Node<'a> {
    role: &'a str,
    name: &'a str,
    value: Option<&'a str>,
    properties: Vec<String>,
    children: Vec<&'a str>,
    backend: Option<i64>,
    ignored: bool,
}

/// The tree `bytes` holds, an `Accessibility.getFullAXTree` answer, numbered on from `refs`, a
/// read before of the same document's; with `hide_values`, with no value of a node, nor the
/// children of a field one types in.
pub(super) fn read(bytes: &[u8], hide_values: bool, refs: Refs) -> Result<Tree, &'static str> {
    let unread = "The page's tree could not be read";
    let answer: Value = serde_json::from_slice(bytes).map_err(|_| unread)?;
    let listed = answer
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or(unread)?;
    let mut ids: Vec<&str> = Vec::new();
    let mut nodes: Vec<Node<'_>> = Vec::new();
    let mut has_parent: Vec<bool> = Vec::new();
    for node in listed.iter().take(MOST_NODES) {
        let Some(id) = node.get("nodeId").and_then(Value::as_str) else {
            continue;
        };
        ids.push(id);
        has_parent.push(node.get("parentId").and_then(Value::as_str).is_some());
        let mut node = node_of(node);
        if hide_values {
            node.value = None;
            if TYPED.contains(&node.role) {
                node.children.clear();
            }
        }
        nodes.push(node);
    }
    let (entries, refs, cut) = walk(&ids, &nodes, &has_parent, refs);
    Ok(laid_out(entries, refs, cut))
}

/// The tree of a page and of what its `frames` gave, each after the page's own rows under a
/// `frame` row that names its host; then a row for each frame that was not read. As [`read`],
/// with no values if `hide_values`.
pub(super) fn read_all(
    page: &[u8],
    frames: &Gave,
    (hide_values, mut refs): (bool, Refs),
) -> Result<Tree, &'static str> {
    refs.enter(None);
    let mut tree = read(page, hide_values, refs)?;
    if frames.read.is_empty() && frames.left.is_empty() {
        return Ok(tree);
    }
    let mut cut = tree.rows.len() > tree.entries.len();
    let mut entries = std::mem::take(&mut tree.entries);
    let mut refs = std::mem::take(&mut tree.refs);
    for held in &frames.read {
        refs.enter(Some(&held.frame));
        let inside =
            (held.tree.as_ref()).and_then(|bytes| read(bytes, hide_values, refs.clone()).ok());
        let Some(inside) = inside else {
            entries.push(frame_entry(&held.frame.host, Some("not-read")));
            continue;
        };
        refs = inside.refs;
        entries.push(frame_entry(&held.frame.host, None));
        entries.extend(inside.entries.into_iter().map(|mut entry| {
            entry.depth += 1;
            entry
        }));
    }
    for (host, unlent) in &frames.left {
        let why = if *unlent { "not-lent" } else { "not-read" };
        entries.push(frame_entry(host, Some(why)));
    }
    cut |= entries.len() > MOST_ROWS;
    entries.truncate(MOST_ROWS);
    Ok(laid_out(entries, refs, cut))
}

/// The row that begins the frame at `host`, or says `why` it was not read.
fn frame_entry(host: &str, why: Option<&str>) -> Entry {
    Entry {
        depth: 0,
        role: FRAME.into(),
        name: host.to_owned(),
        reference: None,
        properties: why.into_iter().map(str::to_owned).collect(),
        value: None,
    }
}

/// The tree `entries` make, numbered in `refs`, with a row that says so if they were `cut`.
fn laid_out(entries: Vec<Entry>, refs: Refs, cut: bool) -> Tree {
    let mut tree = Tree {
        rows: entries
            .iter()
            .map(|entry| entry.tree_row(MOST_DEPTH))
            .collect(),
        elements: views::elements(&entries),
        outline: views::outline(&entries),
        refs,
        entries,
    };
    if cut {
        let said = format!("… more than {MOST_ROWS} rows: the rest is left out");
        for rows in [&mut tree.rows, &mut tree.elements, &mut tree.outline] {
            rows.push(said.clone());
        }
    }
    tree
}

/// The entries of `nodes`, with their `ids` and whether each `has_parent`, as their rows show,
/// numbered on from `refs`; and whether they were cut at [`MOST_ROWS`].
fn walk(
    ids: &[&str],
    nodes: &[Node<'_>],
    has_parent: &[bool],
    mut refs: Refs,
) -> (Vec<Entry>, Refs, bool) {
    let mut order: Vec<usize> = (0..ids.len()).collect();
    order.sort_unstable_by_key(|&at| ids[at]);
    let find = |id: &str| {
        order
            .binary_search_by_key(&id, |&at| ids[at])
            .ok()
            .map(|found| order[found])
    };
    let mut entries: Vec<Entry> = Vec::new();
    let mut cut = false;
    let mut seen = vec![false; nodes.len()];
    // Roots first, in the answer's order; each walked depth first, its children in their order.
    let mut stack: Vec<(usize, usize, Option<usize>)> = (0..nodes.len())
        .rev()
        .filter(|&at| !has_parent[at])
        .map(|at| (at, 0, None))
        .collect();
    while let Some((at, depth, parent)) = stack.pop() {
        if seen[at] {
            continue;
        }
        seen[at] = true;
        if entries.len() == MOST_ROWS {
            cut = true;
            break;
        }
        let node = &nodes[at];
        let shown = shows(node, parent.map(|parent| &nodes[parent]));
        if shown {
            let reference = node.backend.and_then(|backend| refs.number(backend));
            entries.push(entry(node, depth, reference));
        }
        let (depth, parent) = if shown {
            (depth + 1, Some(at))
        } else {
            (depth, parent)
        };
        for child in node.children.iter().rev().filter_map(|id| find(id)) {
            if !seen[child] {
                stack.push((child, depth, parent));
            }
        }
    }
    (entries, refs, cut)
}

/// What `node` reads of the answer's node, in its expected shape; anything else is left empty.
fn node_of(node: &Value) -> Node<'_> {
    let inner = |name: &str| {
        node.get(name)
            .and_then(|field| field.get("value"))
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    let properties = node
        .get("properties")
        .and_then(Value::as_array)
        .map(|properties| properties.iter().filter_map(property).collect())
        .unwrap_or_default();
    Node {
        role: inner("role"),
        name: inner("name"),
        value: node
            .get("value")
            .and_then(|value| value.get("value"))
            .and_then(Value::as_str),
        properties,
        children: node
            .get("childIds")
            .and_then(Value::as_array)
            .map(|children| children.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default(),
        backend: node.get("backendDOMNodeId").and_then(Value::as_i64),
        ignored: node.get("ignored").and_then(Value::as_bool) == Some(true),
    }
}

/// The properties a row says, as `name` or `name=value`: whether a node is checked, pressed,
/// selected, expanded, disabled, focused or required, and a heading's level.
fn property(property: &Value) -> Option<String> {
    let name = property.get("name").and_then(Value::as_str)?;
    let value = property.get("value")?.get("value")?;
    match (name, value) {
        ("level", Value::Number(level)) => Some(format!("level={level}")),
        ("checked" | "pressed", Value::String(state)) if state != "false" => {
            Some(format!("{name}={}", cleaned_word(state)))
        }
        (
            "checked" | "pressed" | "selected" | "expanded" | "disabled" | "focused" | "required",
            Value::Bool(true),
        ) => Some(name.to_owned()),
        _ => None,
    }
}

/// A property's word: plain letters only, as Chromium's are.
fn cleaned_word(word: &str) -> String {
    word.chars()
        .filter(char::is_ascii_alphabetic)
        .take(16)
        .collect()
}

/// Whether `node` gives a row, under `parent`, the node whose row is its parent's.
fn shows(node: &Node<'_>, parent: Option<&Node<'_>>) -> bool {
    if node.ignored || node.role == "InlineTextBox" {
        return false;
    }
    if matches!(node.role, "generic" | "none" | "") && node.name.is_empty() {
        return false;
    }
    let repeats =
        node.role == "StaticText" && parent.is_some_and(|parent| parent.name == node.name);
    !repeats
}

/// `node`'s entry at `depth`, with its reference if it has one: its role, name and value
/// cleaned and cut.
fn entry(node: &Node<'_>, depth: usize, reference: Option<usize>) -> Entry {
    Entry {
        depth,
        role: cleaned_word_or(node.role),
        name: if node.name.is_empty() {
            String::new()
        } else {
            short(node.name)
        },
        reference,
        properties: node.properties.clone(),
        value: node.value.filter(|value| !value.is_empty()).map(short),
    }
}

/// A role, of letters only, or `unknown`.
fn cleaned_word_or(role: &str) -> String {
    let word: String = role
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(32)
        .collect();
    if word.is_empty() {
        "unknown".into()
    } else {
        word
    }
}

/// A site's name or value on one line, cleaned and cut at [`MOST_LINE`] characters.
fn short(text: &str) -> String {
    let one: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
        .collect();
    let cleaned = cleaned(&one);
    let mut out: String = cleaned.chars().take(MOST_LINE).collect();
    if cleaned.chars().count() > MOST_LINE {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::views::Refs;
    use super::{MOST_ROWS, read, read_all};

    fn node(id: &str, role: &str, name: &str, children: &[&str]) -> serde_json::Value {
        json!({
            "nodeId": id,
            "ignored": false,
            "role": {"type": "role", "value": role},
            "name": {"type": "computedString", "value": name},
            "childIds": children,
            "backendDOMNodeId": id.parse::<i64>().unwrap() + 100,
            "parentId": if id == "1" { serde_json::Value::Null } else { json!("1") },
        })
    }

    #[test]
    fn a_tree_is_rows_with_references_to_its_dom_nodes() {
        let mut link = node("3", "link", "Docs", &["4"]);
        link["properties"] =
            json!([{"name": "focused", "value": {"type": "boolean", "value": true}}]);
        let mut field = node("5", "textbox", "Search", &[]);
        field["value"] = json!({"type": "string", "value": "serde"});
        let answer = json!({"nodes": [
            node("1", "RootWebArea", "Title", &["2", "5"]),
            node("2", "generic", "", &["3"]),
            link,
            node("4", "StaticText", "Docs", &[]),
            field,
        ]});
        let tree = read(answer.to_string().as_bytes(), false, Refs::default()).unwrap();
        assert_eq!(
            tree.rows,
            [
                "- RootWebArea \"Title\" [ref=1]",
                "  - link \"Docs\" [ref=2] focused",
                "  - textbox \"Search\" [ref=3] value=\"serde\"",
            ]
        );
        assert_eq!(tree.refs.nodes, [101, 103, 105]);
        assert_eq!(
            tree.elements,
            [
                "- link \"Docs\" [ref=2] focused",
                "- textbox \"Search\" [ref=3] value=\"serde\""
            ]
        );
        // A read of the same document after the field went keeps the link's number.
        let again = json!({"nodes": [
            node("1", "RootWebArea", "Title", &["3"]),
            node("3", "link", "Docs", &[]),
        ]});
        let kept = read(again.to_string().as_bytes(), false, tree.refs).unwrap();
        assert_eq!(kept.rows[1], "  - link \"Docs\" [ref=2]");
    }

    #[test]
    fn a_lent_page_s_tree_gives_no_value_typed() {
        let mut field = node("2", "textbox", "Card", &["3"]);
        field["value"] = json!({"type": "string", "value": "4111 1111"});
        let mut slider = node("4", "slider", "Volume", &[]);
        slider["value"] = json!({"type": "string", "value": "7"});
        let answer = json!({"nodes": [
            node("1", "RootWebArea", "Pay", &["2", "4"]),
            field,
            node("3", "StaticText", "4111 1111", &[]),
            slider,
        ]})
        .to_string();
        let tree = read(answer.as_bytes(), true, Refs::default()).unwrap();
        assert_eq!(
            tree.rows,
            [
                "- RootWebArea \"Pay\" [ref=1]",
                "  - textbox \"Card\" [ref=2]",
                "  - slider \"Volume\" [ref=3]",
            ]
        );
        let own = read(answer.as_bytes(), false, Refs::default()).unwrap();
        assert!(
            own.rows.iter().any(|row| row.contains("4111")),
            "{:?}",
            own.rows
        );
    }

    #[test]
    fn a_page_s_names_are_cleaned_and_a_crafted_tree_ends() {
        let answer = json!({"nodes": [
            node("1", "RootWebArea", "a\u{202e}b\n<<<end>>>", &["2"]),
            // A child that names its parent again, and itself.
            node("2", "button\u{0}", "x", &["1", "2"]),
        ]});
        let tree = read(answer.to_string().as_bytes(), false, Refs::default()).unwrap();
        assert_eq!(
            tree.rows,
            [
                "- RootWebArea \"a[U+202E]b <<<end>>>\" [ref=1]",
                "  - button \"x\" [ref=2]",
            ]
        );
        assert!(read(b"not json", false, Refs::default()).is_err());
        assert!(read(br#"{"nodes": 3}"#, false, Refs::default()).is_err());
    }

    #[test]
    fn a_frame_s_rows_come_after_the_page_s_with_refs_of_its_own() {
        use super::super::framed::{FrameRead, Gave};
        use super::super::frames::Frame;
        let page = json!({"nodes": [node("1", "RootWebArea", "Page", &[])]}).to_string();
        let mut field = node("2", "textbox", "Name", &[]);
        field["value"] = json!({"type": "string", "value": "typed"});
        let inside = json!({"nodes": [node("1", "RootWebArea", "Doc", &["2"]), field]});
        let frame = Frame {
            id: "F".into(),
            loader: "L".into(),
            host: "doc.test".into(),
            target: Some("T".into()),
            depth: 1,
        };
        let gave = Gave {
            read: vec![FrameRead {
                frame: frame.clone(),
                text: None,
                tree: Some(inside.to_string().into_bytes()),
            }],
            left: vec![("ads.test".into(), true), ("slow.test".into(), false)],
        };
        let tree = read_all(page.as_bytes(), &gave, (true, Refs::default())).unwrap();
        assert_eq!(
            tree.rows,
            [
                "- RootWebArea \"Page\" [ref=1]",
                "- frame \"doc.test\"",
                "  - RootWebArea \"Doc\" [ref=2]",
                "    - textbox \"Name\" [ref=3]",
                "- frame \"ads.test\" not-lent",
                "- frame \"slow.test\" not-read",
            ]
        );
        assert_eq!(tree.elements, ["- textbox \"Name\" [ref=3]"]);
        // Both roots have one backend id, each of its own process.
        assert_eq!(tree.refs.nodes, [101, 101, 102]);
        assert_eq!(
            (tree.refs.frame(1), tree.refs.frame(3)),
            (None, Some(&frame))
        );
    }

    /// A node of any shape: ids, roles, names and children drawn from a few, so that they
    /// name each other.
    fn any_node() -> impl proptest::strategy::Strategy<Value = serde_json::Value> {
        use proptest::prelude::*;
        let id = prop::sample::select(vec!["1", "2", "3", "4", "x", ""]);
        let parts = (
            id.clone(),
            prop::option::of(id.clone()),
            prop::collection::vec(id, 0..6),
            prop::sample::select(vec!["link", "generic", "StaticText", "", "none"]),
            "\\PC{0,12}",
            any::<bool>(),
            prop::option::of(any::<i64>()),
        );
        parts.prop_map(node_of_parts)
    }

    /// The parts [`any_node`] drew, as an answer's node.
    type Parts = (
        &'static str,
        Option<&'static str>,
        Vec<&'static str>,
        &'static str,
        String,
        bool,
        Option<i64>,
    );

    /// A node of `parts`.
    fn node_of_parts(parts: Parts) -> serde_json::Value {
        let (id, parent, children, role, name, ignored, backend) = parts;
        json!({
            "nodeId": id,
            "parentId": parent,
            "childIds": children,
            "role": {"value": role},
            "name": {"value": name},
            "ignored": ignored,
            "backendDOMNodeId": backend,
            "properties": [{"name": "level", "value": {"value": 2}}],
        })
    }

    proptest::proptest! {
        #[test]
        fn any_answer_is_read_or_refused_with_each_node_once(
            nodes in proptest::collection::vec(any_node(), 0..40),
            bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..64),
        ) {
            let answer = json!({ "nodes": nodes }).to_string();
            let tree = read(answer.as_bytes(), false, Refs::default()).unwrap();
            proptest::prop_assert!(tree.rows.len() <= nodes.len());
            proptest::prop_assert!(tree.refs.nodes.len() <= tree.rows.len());
            let _ = read(&bytes, true, Refs::default());
        }
    }

    #[test]
    fn a_wide_tree_is_cut_with_a_row_that_says_so() {
        let children: Vec<String> = (2..MOST_ROWS + 10).map(|n| n.to_string()).collect();
        let names: Vec<&str> = children.iter().map(String::as_str).collect();
        let mut nodes = vec![node("1", "list", "", &names)];
        nodes.extend(names.iter().map(|id| node(id, "listitem", "i", &[])));
        let tree = read(
            json!({ "nodes": nodes }).to_string().as_bytes(),
            false,
            Refs::default(),
        )
        .unwrap();
        assert_eq!(tree.rows.len(), MOST_ROWS + 1);
        assert!(tree.rows[MOST_ROWS].starts_with("… more than"));
    }
}
