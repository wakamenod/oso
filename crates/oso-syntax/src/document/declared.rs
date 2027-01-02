//! What a document declares at a place, for `M-.` (ADR 0365): whether it is an interface's method
//! with no body, which an implementation stands behind, and whether the place is in a test module.
//!
//! Must not depend on: buffers, windows or language servers; it reads the tree a parse left, and
//! runs only off the UI thread.
//!
//! - A method counts by its shape in the tree: declared in an interface, a trait, a protocol or an
//!   object type with no body, or declared `abstract`, or a pure virtual one of C++. One with a
//!   body, a trait's default too, is code that runs, and does not count.
//! - The place must be at the method's name or before it in its declaration: a parameter's
//!   declaration is inside the method's, and is no method.
//! - The tree is walked up from the place, at most [`MOST_UP`] steps, never by recursion.

use tree_sitter::Node;

use super::Document;
use crate::language::Language;

/// How far above a place its declaration is looked for: a name is at most a few nodes below it.
const MOST_UP: usize = 12;

/// How many modules around a place are looked at.
const MOST_MODULES: usize = 64;

/// The words one of which a text must hold to declare such a method, by language.
fn words(language: Language) -> &'static [&'static str] {
    match language {
        Language::Go => &["interface"],
        Language::Rust => &["trait"],
        Language::Java | Language::CSharp | Language::Kotlin | Language::Php => {
            &["interface", "abstract"]
        }
        // An object type needs neither word.
        Language::TypeScript | Language::Tsx | Language::Vue => &["interface", "abstract", "type"],
        Language::Swift => &["protocol"],
        Language::Cpp => &["virtual"],
        _ => &[],
    }
}

impl Language {
    /// Whether [`Document::declares_only`] knows this language's interfaces.
    pub fn has_interfaces(self) -> bool {
        !words(self).is_empty()
    }

    /// Whether `text` may declare an interface's method: it holds one of the words that make one.
    /// Cheaper than a parse, and wrong only by saying yes.
    pub fn may_declare_only(self, text: &str) -> bool {
        words(self).iter().any(|word| text.contains(word))
    }
}

impl Document {
    /// Whether the name at the byte `offset` is that of an interface's method with no body.
    /// `false` before a parse is done.
    pub fn declares_only(&self, offset: usize) -> bool {
        let Some((language, mut node)) = self.at(offset) else {
            return false;
        };
        for _ in 0..MOST_UP {
            if let Some((name_end, only)) = self.method(language, node) {
                return only && offset <= name_end;
            }
            let Some(parent) = node.parent() else {
                return false;
            };
            node = parent;
        }
        false
    }

    /// Whether the byte `offset` is in a module for tests, Rust's `#[cfg(test)]`. `false` before a
    /// parse is done.
    pub fn in_test_module(&self, offset: usize) -> bool {
        if self.language != Language::Rust {
            return false;
        }
        let mut above = self.at(offset).map(|(_, node)| node);
        for _ in 0..MOST_MODULES {
            let Some(node) = above else {
                return false;
            };
            if node.kind() == "mod_item" && self.is_for_tests(node) {
                return true;
            }
            above = node.parent();
        }
        false
    }

    /// The smallest node at `offset`, if the tree is the text's, and the language it is in: in a Vue
    /// component its part's.
    fn at(&self, offset: usize) -> Option<(Language, Node<'_>)> {
        if !self.current {
            return None;
        }
        let (language, tree) = match (&self.tree, &self.parts) {
            (Some(tree), _) => (self.language, tree),
            (None, trees) => trees.as_ref()?.tree_at(offset)?,
        };
        let end = (offset + 1).min(self.text.len());
        let node = tree
            .root_node()
            .descendant_for_byte_range(offset.min(end), end)?;
        Some((language, node))
    }

    /// Where the name of the method `node` declares ends, and whether it is one of an interface
    /// with no body; `None` for a node that declares no method.
    fn method(&self, language: Language, node: Node) -> Option<(usize, bool)> {
        let name = || node.child_by_field_name("name").map(|name| name.end_byte());
        let parent = || node.parent().map_or("", |parent| parent.kind());
        let without_a_body = || node.child_by_field_name("body").is_none();
        Some(match (language, node.kind()) {
            (Language::Go, "method_elem") => (name()?, true),
            (Language::Go, "method_declaration" | "function_declaration") => (name()?, false),
            (Language::Rust, "function_signature_item") => {
                let list = node.parent()?;
                let within = list
                    .parent()
                    .is_some_and(|item| item.kind() == "trait_item");
                (name()?, within)
            }
            (Language::Rust, "function_item") => (name()?, false),
            (Language::Java, "method_declaration") => {
                let only = parent() == "interface_body" || self.is_abstract(node);
                (name()?, without_a_body() && only)
            }
            (Language::CSharp, "method_declaration") => {
                let within = (node.parent().and_then(|list| list.parent()))
                    .is_some_and(|holder| holder.kind() == "interface_declaration");
                let mut cursor = node.walk();
                let only = within
                    || (node.children(&mut cursor))
                        .any(|one| one.kind() == "modifier" && self.reads(one, "abstract"));
                (name()?, without_a_body() && only)
            }
            (Language::Php, "method_declaration") => {
                let within = (node.parent().and_then(|list| list.parent()))
                    .is_some_and(|holder| holder.kind() == "interface_declaration");
                let only = within || child(node, "abstract_modifier").is_some();
                (name()?, without_a_body() && only)
            }
            (Language::Kotlin, "function_declaration") => {
                let name = child(node, "simple_identifier")?.end_byte();
                let only = in_a_kotlin_interface(node) || self.is_abstract(node);
                (name, child(node, "function_body").is_none() && only)
            }
            (Language::TypeScript | Language::Tsx, "method_signature") => (
                name()?,
                matches!(parent(), "interface_body" | "object_type"),
            ),
            (Language::TypeScript | Language::Tsx, "abstract_method_signature") => (name()?, true),
            (Language::TypeScript | Language::Tsx, "property_signature") => {
                let kind = node.child_by_field_name("type");
                let function = kind.is_some_and(|kind| child(kind, "function_type").is_some());
                let within = matches!(parent(), "interface_body" | "object_type");
                (name()?, function && within)
            }
            (Language::Swift, "protocol_function_declaration") => (name()?, true),
            (Language::Swift, "function_declaration") => (name()?, false),
            (Language::Cpp, "field_declaration" | "function_definition") => {
                let name = cpp_method_name(node)?;
                (name, self.is_pure_virtual(node))
            }
            _ => return None,
        })
    }

    /// Whether the modifiers of `node` hold `abstract`.
    fn is_abstract(&self, node: Node) -> bool {
        child(node, "modifiers").is_some_and(|modifiers| {
            let mut cursor = modifiers.walk();
            (modifiers.children(&mut cursor)).any(|one| self.reads(one, "abstract"))
        })
    }

    /// Whether `node` is C++'s `virtual … = 0`.
    fn is_pure_virtual(&self, node: Node) -> bool {
        child(node, "pure_virtual_clause").is_some()
            || (child(node, "virtual").is_some()
                && (node.child_by_field_name("default_value"))
                    .is_some_and(|value| self.reads(value, "0")))
    }

    /// Whether an attribute right before `module` is `#[cfg(test)]`.
    fn is_for_tests(&self, module: Node) -> bool {
        let mut before = module.prev_named_sibling();
        while let Some(node) = before.filter(|node| {
            matches!(
                node.kind(),
                "attribute_item" | "line_comment" | "block_comment"
            )
        }) {
            if node.kind() == "attribute_item" && self.reads(node, "#[cfg(test)]") {
                return true;
            }
            before = node.prev_named_sibling();
        }
        false
    }

    /// Whether the text of `node` is `what`.
    fn reads(&self, node: Node, what: &str) -> bool {
        let range = node.byte_range();
        range.len() == what.len()
            && range.end <= self.text.len()
            && self.text.slice(range).to_string() == what
    }
}

/// The first child of `node` of `kind`.
fn child<'tree>(node: Node<'tree>, kind: &str) -> Option<Node<'tree>> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .find(|child| child.kind() == kind)
}

/// Whether `function` stands right in the body of a Kotlin `interface`.
fn in_a_kotlin_interface(function: Node) -> bool {
    (function.parent())
        .filter(|body| body.kind() == "class_body")
        .and_then(|body| body.parent())
        .is_some_and(|class| child(class, "interface").is_some())
}

/// Where the name of the method the C++ `node` declares ends, behind any `*` and `&`.
fn cpp_method_name(node: Node) -> Option<usize> {
    let mut declarator = node.child_by_field_name("declarator")?;
    for _ in 0..MOST_UP {
        if declarator.kind() == "function_declarator" {
            return Some(declarator.child_by_field_name("declarator")?.end_byte());
        }
        // A reference's declarator has no field name.
        declarator = (declarator.child_by_field_name("declarator"))
            .or_else(|| child(declarator, "function_declarator"))?;
    }
    None
}

#[cfg(test)]
mod tests;
