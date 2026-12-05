//! The blocks a file tangles and their bodies: each block's target and checks, the checks on
//! the whole file, and a body as Org 9.8.10 writes it, unescaped, expanded, with its
//! indentation removed and trimmed.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.

use std::path::PathBuf;

use super::header::Value;
use super::params::Params;
use super::{Plan, Planner, Reason, Refusal, Scope, Tangled, body, mode, noweb, path};

impl Planner<'_> {
    /// The blocks the whole file tangles, in order, with their targets, each checked.
    pub(super) fn tangled_blocks(&mut self) -> Result<Vec<(usize, PathBuf)>, Refusal> {
        let mut tangled = Vec::new();
        for index in 0..self.doc.blocks.len() {
            if let Some(path) = self.tangled_block(index)? {
                tangled.push((index, path));
            }
        }
        Ok(tangled)
    }

    /// Block `index`'s target, checked, or `None` if it tangles nowhere.
    fn tangled_block(&mut self, index: usize) -> Result<Option<PathBuf>, Refusal> {
        if self.skipped(index) {
            return Ok(None);
        }
        let params = self.params(index)?;
        let line = self.doc.blocks[index].begin;
        let value = match params.get(":tangle") {
            None => return Ok(None),
            Some(Value::Text(text)) if text == "no" || text.is_empty() => return Ok(None),
            Some(Value::Text(text)) if text == "yes" => {
                if self.doc.blocks[index].language.is_none() {
                    return Ok(None);
                }
                return Err(self.refuse(line, Reason::TangleYes));
            }
            Some(value) => value.clone(),
        };
        let text = self.text_value(&value, line)?;
        self.check_tangled(index, &params)?;
        let path = path::target(&text, &self.dir, self.home).map_err(|error| {
            self.refuse(
                line,
                match error {
                    path::PathError::Directory => Reason::Directory,
                    path::PathError::Unusual => Reason::Path,
                },
            )
        })?;
        if path == self.source {
            return Err(self.refuse(line, Reason::TargetIsSource));
        }
        Ok(Some(path))
    }

    /// `scope`'s plan with no look at the blocks it leaves out, but for their `:tangle` to
    /// tell which share a target, and the noweb references its blocks make: its set is its own.
    pub(super) fn plan_alone(&mut self, scope: Scope) -> Result<Plan, Refusal> {
        let chosen: Vec<usize> = match scope {
            Scope::File => return self.plan(scope),
            Scope::Block(offset) => {
                let index = self.block_at(offset, false)?;
                let line = self.doc.blocks[index].begin;
                if self.skipped(index) {
                    return Err(self.refuse(line, Reason::Skipped));
                }
                if self.tangle_value(index)? == Some(Value::Text("yes".to_owned())) {
                    return Err(self.refuse(line, Reason::TangleYes));
                }
                vec![index]
            }
            Scope::TargetOf(offset) => {
                let index = self.block_at(offset, true)?;
                let Some(wanted) = self.tangle_value(index)? else {
                    let line = self.doc.blocks[index].begin;
                    return Err(self.refuse(line, Reason::NotInBlock));
                };
                let mut chosen = Vec::new();
                for other in 0..self.doc.blocks.len() {
                    if !self.skipped(other) && self.tangle_value(other)?.as_ref() == Some(&wanted) {
                        chosen.push(other);
                    }
                }
                chosen
            }
        };
        let mut tangled = Vec::new();
        for index in chosen {
            if let Some(path) = self.tangled_block(index)? {
                tangled.push((index, path));
            }
        }
        if !tangled.is_empty() {
            self.check_file()?;
        }
        let mut whole = Vec::new();
        for (block, path) in tangled {
            let body = self.final_body(block)?;
            whole.push(Tangled { block, path, body });
        }
        let set = whole.iter().map(|t| t.path.clone()).collect();
        let chosen: Vec<&Tangled> = whole.iter().collect();
        let mut targets = self.assemble(&chosen)?;
        self.encode(&mut targets, &chosen)?;
        Ok(Plan {
            targets,
            set,
            rest: None,
        })
    }

    /// The checks on a block the file tangles, whose arguments Org reads evaluating Lisp.
    pub(super) fn check_tangled(&self, index: usize, params: &Params) -> Result<(), Refusal> {
        let block = &self.doc.blocks[index];
        let line = block.begin;
        if params.lisp() {
            return Err(self.refuse(line, Reason::Lisp));
        }
        if params.var() {
            return Err(self.refuse(line, Reason::Var));
        }
        if params.get(":prologue").is_some() {
            return Err(self.refuse(line, Reason::Prologue));
        }
        if params.get(":epilogue").is_some() {
            return Err(self.refuse(line, Reason::Epilogue));
        }
        self.check_comments(params, line)?;
        if block.switches.to_ascii_lowercase().contains("-r") {
            return Err(self.refuse(line, Reason::CodeReferences));
        }
        for key in [":padline", ":mkdirp", ":shebang", ":noweb", ":noweb-sep"] {
            self.optional_text(params, key, line)?;
        }
        if let Some(value) = params.get(":tangle-mode")
            && mode::mode(value).is_none()
        {
            return Err(self.refuse(line, Reason::Mode));
        }
        Ok(())
    }

    /// `:comments`, which must be absent or `no`.
    pub(super) fn check_comments(&self, params: &Params, line: usize) -> Result<(), Refusal> {
        match params.get(":comments") {
            None => Ok(()),
            Some(Value::Text(text)) if text == "no" => Ok(()),
            Some(_) => Err(self.refuse(line, Reason::Comments)),
        }
    }

    /// The checks on the whole file, made once it has something to tangle.
    pub(super) fn check_file(&self) -> Result<(), Refusal> {
        let doc = &self.doc;
        let checks = [
            (doc.carriage_return, Reason::CarriageReturn),
            (doc.setup_file, Reason::SetupFile),
            (doc.coding, Reason::Coding),
            (doc.local_variables, Reason::LocalVariables),
            (doc.stray, Reason::StrayBlockLine),
        ];
        for (line, reason) in checks {
            if let Some(line) = line {
                return Err(self.refuse(line, reason));
            }
        }
        // Other TODO keywords change which headings are commented: refused when a heading
        // holds the word.
        if let Some(line) = doc.todo_keywords
            && doc.lines.iter().any(|range| {
                let text = &doc.text[range.clone()];
                text.starts_with('*') && text.contains("COMMENT")
            })
        {
            return Err(self.refuse(line, Reason::TodoKeywords));
        }
        Ok(())
    }

    /// Block `index`'s body as Org normalizes it: escapes removed, its last line break
    /// dropped, its indentation removed unless `-i` keeps it.
    pub(super) fn normalized_body(&self, index: usize) -> String {
        let block = &self.doc.blocks[index];
        let raw = body::unescape(&self.doc.text[block.raw.clone()]);
        let raw = raw.strip_suffix('\n').unwrap_or(&raw);
        if self.preserves_indentation(index) {
            raw.to_owned()
        } else {
            body::remove_indentation(raw)
        }
    }

    /// Whether block `index` has the `-i` switch.
    pub(super) fn preserves_indentation(&self, index: usize) -> bool {
        let switches = self.doc.blocks[index].switches.to_ascii_lowercase();
        switches.match_indices("-i").any(|(at, _)| {
            switches[at + 2..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric() && c != '_')
        })
    }

    /// Block `index`'s text as it goes into its target.
    pub(super) fn final_body(&mut self, index: usize) -> Result<String, Refusal> {
        let params = self.params(index)?;
        let line = self.doc.blocks[index].begin;
        let noweb = self.optional_text(&params, ":noweb", line)?;
        let text: String = if noweb::expands(noweb.as_deref()) {
            if noweb.as_deref() == Some("strip-tangle") {
                let body = self.normalized_body(index);
                self.patterns.noweb_wrap.replace_all(&body, "").into_owned()
            } else {
                self.expanded(index, 0)?.to_string()
            }
        } else {
            self.normalized_body(index)
        };
        let keep = self.preserves_indentation(index);
        let text = if keep {
            text
        } else {
            body::remove_indentation(&text)
        };
        let out = body::trim(&text, keep).to_owned();
        self.build(out.len(), line)?;
        Ok(out)
    }
}
