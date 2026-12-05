//! Noweb references expanded as Org 9.8.10 expands them when tangling: `<<name>>` replaced by
//! the body of the block named `name` by `#+NAME`, else of every block whose `:noweb-ref` is
//! `name` joined by their `:noweb-sep`; the text before the reference repeated before each
//! line of it unless `:noweb-prefix` says no; a referenced block expanded again when its own
//! `:noweb` allows it.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! Each block is expanded once and remembered, so the work is the bytes built, which the plan
//! bounds; a block met again while it is being expanded is a cycle, and nesting stops at
//! [`MAX_NOWEB_DEPTH`].

use std::collections::HashMap;
use std::rc::Rc;

use super::doc::fold;
use super::header::Value;
use super::{MAX_NOWEB_DEPTH, Planner, Reason, Refusal};

/// The `:noweb` words that expand references when tangling.
const TANGLE_WORDS: [&str; 5] = ["yes", "tangle", "no-export", "strip-export", "strip-tangle"];

/// Whether a `:noweb` value expands references when tangling.
pub(super) fn expands(noweb: Option<&str>) -> bool {
    noweb.is_some_and(|value| {
        value
            .split([' ', '\x0c', '\t', '\n', '\r', '\x0b'])
            .any(|word| TANGLE_WORDS.contains(&word))
    })
}

impl Planner<'_> {
    /// A value as Org reads it without evaluating: Lisp stays text.
    fn unevaluated(&self, value: Option<&Value>, line: usize) -> Result<Option<String>, Refusal> {
        match value {
            None => Ok(None),
            Some(Value::Text(text) | Value::Lisp(text)) => Ok(Some(text.clone())),
            Some(Value::Number(_)) => Err(self.refuse(line, Reason::Number)),
            Some(Value::Escape(_)) => Err(self.refuse(line, Reason::Escape)),
        }
    }

    /// Block `index`'s body as a reference puts it in: expanded if its `:noweb` allows,
    /// else as written.
    pub(super) fn expanded(&mut self, index: usize, depth: usize) -> Result<Rc<str>, Refusal> {
        if let Some(text) = &self.expanded[index] {
            return Ok(text.clone());
        }
        let line = self.doc.blocks[index].begin;
        if self.expanding[index] {
            return Err(self.refuse(line, Reason::NowebCycle));
        }
        if depth > MAX_NOWEB_DEPTH {
            return Err(self.refuse(line, Reason::NowebDepth));
        }
        let params = self.params(index)?;
        let noweb = self.unevaluated(params.get(":noweb"), line)?;
        let body = self.normalized_body(index);
        self.work += body.len();
        let text: Rc<str> = if expands(noweb.as_deref()) {
            self.expanding[index] = true;
            let text = self.expand_references(index, &body, depth);
            self.expanding[index] = false;
            text?.into()
        } else {
            body.into()
        };
        self.expanded[index] = Some(text.clone());
        Ok(text)
    }

    /// `body`, block `index`'s, with its references expanded.
    fn expand_references(
        &mut self,
        index: usize,
        body: &str,
        depth: usize,
    ) -> Result<String, Refusal> {
        let params = self.params(index)?;
        let line = self.doc.blocks[index].begin;
        let comments = self.unevaluated(params.get(":comments"), line)?;
        if comments.as_deref() == Some("noweb") {
            return Err(self.refuse(line, Reason::Comments));
        }
        let prefixed = match params.entry(":noweb-prefix") {
            None => true,
            Some(None) => false,
            Some(Some(Value::Number(_))) => true,
            Some(Some(value)) => {
                let text = self.unevaluated(Some(value), line)?.unwrap_or_default();
                text != "no" && text != "nil"
            }
        };
        let found: Vec<(usize, usize, String, String)> = self
            .patterns
            .noweb
            .captures_iter(body)
            .filter_map(|c| {
                let whole = c.get(2)?;
                Some((
                    whole.start(),
                    whole.end(),
                    c.get(1)?.as_str().to_owned(),
                    c.get(3)?.as_str().to_owned(),
                ))
            })
            .collect();
        let mut out = String::with_capacity(body.len());
        let mut last = 0;
        for (start, end, prefix, id) in found {
            out.push_str(&body[last..start]);
            last = end;
            if self.patterns.call.is_match(&id) {
                return Err(self.refuse(line, Reason::NowebCall));
            }
            let expansion = self.joined(&id, line, depth)?;
            if prefixed {
                let joint = format!("\n{prefix}");
                let parts: Vec<&str> = expansion.split(['\n', '\r']).collect();
                let size = expansion.len() + parts.len().saturating_sub(1) * prefix.len();
                self.build(size, line)?;
                out.push_str(&parts.join(&joint));
            } else {
                self.build(expansion.len(), line)?;
                out.push_str(&expansion);
            }
        }
        out.push_str(&body[last..]);
        Ok(out)
    }

    /// What reference `id` puts in: the bodies of the blocks it names, joined by each one's
    /// `:noweb-sep`, made once.
    fn joined(&mut self, id: &str, line: usize, depth: usize) -> Result<Rc<str>, Refusal> {
        if let Some(text) = self.joined.get(id) {
            return Ok(text.clone());
        }
        let blocks = self.resolve(id, line)?;
        let mut expansion = String::new();
        for (k, &block) in blocks.iter().enumerate() {
            self.work += 1;
            let text = self.expanded(block, depth + 1)?;
            self.build(text.len(), line)?;
            expansion.push_str(&text);
            if k + 1 < blocks.len() {
                let params = self.params(block)?;
                let at = self.doc.blocks[block].begin;
                let sep = self.unevaluated(params.get(":noweb-sep"), at)?;
                let sep = sep.as_deref().unwrap_or("\n");
                self.build(sep.len(), at)?;
                expansion.push_str(sep);
            }
        }
        let expansion: Rc<str> = expansion.into();
        self.joined.insert(id.to_owned(), expansion.clone());
        Ok(expansion)
    }

    /// The blocks a reference names: the first block named so, if no `COMMENT` heading holds
    /// it, else the blocks whose `:noweb-ref` is the name.
    fn resolve(&mut self, id: &str, line: usize) -> Result<Vec<usize>, Refusal> {
        let folded = fold(id);
        if self.doc.ids.contains(&folded) {
            return Err(self.refuse(line, Reason::HeadingReference));
        }
        let named = self
            .doc
            .named
            .get(&folded)
            .copied()
            .filter(|&block| !self.commented(block));
        let by_ref = self.by_ref()?;
        let refs = by_ref.get(id).cloned();
        match (named, refs) {
            (Some(_), Some(_)) => Err(self.refuse(line, Reason::Ambiguous)),
            (Some(block), None) => Ok(vec![block]),
            (None, Some(blocks)) => Ok(blocks),
            (None, None) => Err(self.refuse(line, Reason::Unresolved)),
        }
    }

    /// The blocks by their `:noweb-ref`, in order, those under a `COMMENT` heading left out.
    fn by_ref(&mut self) -> Result<&HashMap<String, Vec<usize>>, Refusal> {
        if self.by_ref.is_none() {
            let mut map: HashMap<String, Vec<usize>> = HashMap::new();
            for index in 0..self.doc.blocks.len() {
                if self.commented(index) {
                    continue;
                }
                let params = self.params(index)?;
                if let Some(Value::Text(name) | Value::Lisp(name)) = params.get(":noweb-ref") {
                    map.entry(name.clone()).or_default().push(index);
                }
            }
            self.by_ref = Some(map);
        }
        Ok(self.by_ref.get_or_insert_with(HashMap::new))
    }
}
