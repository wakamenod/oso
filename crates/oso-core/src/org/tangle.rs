//! Tangling planned, not done (ADR 0228): which files an Org document's src blocks write and
//! the bytes of each, matched with Org 9.8.10's `org-babel-tangle`, and the set of targets a
//! person approves. Pure: it writes nothing, runs nothing and asks nothing; the caller writes.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs: nothing here
//! evaluates, reads a file or spawns.
//!
//! Written from Org's documentation and its observed behaviour; no Org Lisp is copied. What
//! Org would do through Lisp, through state oso cannot see, or through a quirk this does not
//! reproduce is refused, never guessed, so a plan that is made gives Emacs's bytes.
//!
//! Its work is bounded on any text: noweb expansion is memoized, at most 64 deep, and all the
//! text it builds (header arguments read and bytes produced) stops at 64 MiB; a file has at
//! most 256 targets.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::rope::Rope;

mod blocks;
mod body;
mod coding;
mod doc;
mod header;
mod mode;
mod noweb;
mod params;
mod path;

use doc::{Doc, Patterns};
use header::Value;
use params::{Inherited, Layer, Params};

/// How deep noweb references may nest.
pub const MAX_NOWEB_DEPTH: usize = 64;
/// The most bytes one plan builds: target bytes, noweb expansions and header arguments read.
pub const MAX_OUTPUT: usize = 64 * 1024 * 1024;
/// The most targets one Org file may have.
pub const MAX_TARGETS: usize = 256;

/// Which blocks to tangle, as Emacs's prefix arguments choose them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Every block of the file (`C-c C-v t`).
    File,
    /// The block holding this byte offset (`C-u`).
    Block(usize),
    /// The blocks whose `:tangle` is the same as that of the block holding this byte offset
    /// (`C-u C-u`).
    TargetOf(usize),
}

/// One file to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// Absolute and normalized lexically.
    pub path: PathBuf,
    /// Its whole content.
    pub bytes: Vec<u8>,
    /// The mode to set when it is written, from `:tangle-mode` or `:shebang`.
    pub mode: Option<u32>,
    /// Whether its missing directories are made.
    pub mkdirp: bool,
    /// How many blocks it holds.
    pub blocks: usize,
}

/// The targets of an Org file: sorted absolute paths, each once.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TargetSet(Vec<PathBuf>);

impl TargetSet {
    /// The paths, sorted.
    pub fn paths(&self) -> &[PathBuf] {
        &self.0
    }

    /// Whether it holds `path`.
    pub fn contains(&self, path: &Path) -> bool {
        self.0.binary_search_by(|p| p.as_path().cmp(path)).is_ok()
    }

    /// How many paths it holds.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether it holds none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<PathBuf> for TargetSet {
    fn from_iter<I: IntoIterator<Item = PathBuf>>(iter: I) -> Self {
        let mut paths: Vec<PathBuf> = iter.into_iter().collect();
        paths.sort();
        paths.dedup();
        Self(paths)
    }
}

/// What one tangle would write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The files the scope writes, in the order their first block comes.
    targets: Vec<Target>,
    /// The whole file's targets, whatever the scope, or with `rest` the scope's.
    set: TargetSet,
    /// Why the whole file cannot tangle, when the scope can on its own.
    rest: Option<Refusal>,
}

impl Plan {
    /// The files the scope writes, in the order their first block comes.
    pub fn targets(&self) -> &[Target] {
        &self.targets
    }

    /// The whole file's targets, even for a scope that writes fewer: what a person approves.
    /// When the rest of the file cannot tangle ([`Plan::rest_refused`]), only the scope's.
    pub fn target_set(&self) -> TargetSet {
        self.set.clone()
    }

    /// Why the whole file cannot tangle, for a scope planned on its own: as Emacs does, a
    /// block elsewhere that cannot tangle does not stop `C-u` or `C-u C-u`, but the set is then
    /// only the scope's. `None` for a plan of the whole file, or a scope's in a file that
    /// tangles whole.
    pub fn rest_refused(&self) -> Option<&Refusal> {
        self.rest.as_ref()
    }
}

/// Why a file is not tangled, and the line that says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The line, counted from 1.
    pub line: usize,
    pub reason: Reason,
}

/// Why a file is not tangled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// `:comments` other than `no`, which needs comment syntax for the language.
    Comments,
    /// `:var`, which changes the text through the language.
    Var,
    /// `:prologue`, which changes the text through the language.
    Prologue,
    /// `:epilogue`, which changes the text through the language.
    Epilogue,
    /// `<<name(args)>>`, which runs a block.
    NowebCall,
    /// A header value Org evaluates as Lisp, other than `:tangle-mode (identity #oNNN)`.
    Lisp,
    /// `:tangle yes`, which needs Org's table of extensions.
    TangleYes,
    /// A noweb reference that names no block; Emacs would write nothing for it.
    Unresolved,
    /// A noweb reference that a block's `#+NAME` and another's `:noweb-ref` both match, which
    /// Emacs resolves by the order it looked them up in.
    Ambiguous,
    /// A noweb reference that matches a heading's `ID` or `CUSTOM_ID`, whose text Emacs would
    /// put in.
    HeadingReference,
    /// Noweb references that come back to a block being expanded.
    NowebCycle,
    /// Noweb references nested deeper than [`MAX_NOWEB_DEPTH`].
    NowebDepth,
    /// More than [`MAX_OUTPUT`] bytes to build.
    Output,
    /// More than [`MAX_TARGETS`] targets.
    Targets,
    /// A target that is the Org file itself.
    TargetIsSource,
    /// A target that names a directory.
    Directory,
    /// A target Emacs would make differently from a lexical path (`~user`, a leading `//`,
    /// `..` above the root), or would hand to a file handler: a compressed, encrypted, remote
    /// or quoted name.
    Path,
    /// A `:tangle-mode` this does not read, or that Emacs rejects.
    Mode,
    /// A header value Org reads as a number where it needs text.
    Number,
    /// A quoted header value with an escape other than `\n`, `\t`, `\\` and `\"`.
    Escape,
    /// The `-r` switch, which removes code references.
    CodeReferences,
    /// A carriage return, which Emacs reads as a line end or as text depending on the file.
    CarriageReturn,
    /// `#+SETUPFILE`, which Emacs reads for more header arguments.
    SetupFile,
    /// `#+TODO` keywords, which change which headings are commented.
    TodoKeywords,
    /// File-local variables, which may change how Emacs tangles.
    LocalVariables,
    /// A target whose coding this cannot tell, or with a character its coding cannot write
    /// as Emacs does, or an Org file that names a coding other than UTF-8, which Emacs would
    /// read it in.
    Coding,
    /// A `#+begin_src` or `#+end_src` line Babel would pair differently from Org's parser.
    StrayBlockLine,
    /// The point is not in a src block.
    NotInBlock,
    /// The block at point is under a `COMMENT` heading or archived, so the file's targets
    /// leave it out.
    Skipped,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Comments => ":comments other than no",
            Self::Var => ":var",
            Self::Prologue => ":prologue",
            Self::Epilogue => ":epilogue",
            Self::NowebCall => "a noweb call with arguments",
            Self::Lisp => "a header value written as Lisp",
            Self::TangleYes => ":tangle yes",
            Self::Unresolved => "a noweb reference names no block",
            Self::Ambiguous => "a noweb reference names a block and a :noweb-ref",
            Self::HeadingReference => "a noweb reference names a heading",
            Self::NowebCycle => "noweb references form a cycle",
            Self::NowebDepth => "noweb references nest too deep",
            Self::Output => "the output is too large",
            Self::Targets => "too many targets",
            Self::TargetIsSource => "a target is the Org file itself",
            Self::Directory => "a target is a directory",
            Self::Path => "a target path Emacs reads differently",
            Self::Mode => "an unsupported :tangle-mode",
            Self::Number => "a header value read as a number",
            Self::Escape => "an unsupported escape in a quoted header value",
            Self::CodeReferences => "the -r switch",
            Self::CarriageReturn => "a carriage return",
            Self::SetupFile => "#+SETUPFILE",
            Self::TodoKeywords => "#+TODO keywords",
            Self::LocalVariables => "file-local variables",
            Self::Coding => "a coding oso cannot write as Emacs does",
            Self::StrayBlockLine => "a stray #+begin_src or #+end_src line",
            Self::NotInBlock => "point is not in a src block",
            Self::Skipped => "the block is commented or archived",
        })
    }
}

/// The plan for tangling `rope`, the text of the Org file at `source`, with `~` meaning
/// `home`. Both paths are absolute.
///
/// A scope is planned with the whole file, whose set it carries. When the whole file is
/// refused, the scope is planned on its own, and refused only for what it needs itself: its
/// blocks, what their noweb references reach, and the checks on the whole file.
pub fn plan(rope: &Rope, source: &Path, home: &Path, scope: Scope) -> Result<Plan, Refusal> {
    counted(rope, source, home, scope).0
}

/// The plan and the work done, which the tests count.
pub(crate) fn counted(
    rope: &Rope,
    source: &Path,
    home: &Path,
    scope: Scope,
) -> (Result<Plan, Refusal>, usize) {
    let mut planner = Planner::new(rope, source, home);
    let whole = planner.plan(scope);
    let rest = match (scope, whole) {
        (Scope::File, whole) | (_, whole @ Ok(_)) => return (whole, planner.work),
        (_, Err(rest)) => rest,
    };
    // A planner of its own: the first may have stopped inside an expansion.
    let mut alone = Planner::new(rope, source, home);
    let plan = alone.plan_alone(scope).map(|plan| Plan {
        rest: Some(rest),
        ..plan
    });
    (plan, planner.work.saturating_add(alone.work))
}

/// A block's tangled body and where it goes.
struct Tangled {
    block: usize,
    path: PathBuf,
    body: String,
}

/// The state of one plan.
struct Planner<'a> {
    /// The text as given, whose offsets a scope names.
    rope: &'a Rope,
    doc: Doc,
    patterns: Patterns,
    source: PathBuf,
    dir: PathBuf,
    home: &'a Path,
    defaults: Rc<Layer>,
    /// Inherited property values by heading (`None` for the file) and the property's name.
    inherited: HashMap<(Option<usize>, String), Rc<Inherited>>,
    /// `#+PROPERTY` values by name.
    keyword_values: HashMap<String, Option<String>>,
    /// Property layers by heading (`None` for the file) and the property's name.
    property_layers: HashMap<(Option<usize>, String), Rc<Layer>>,
    params: Vec<Option<Rc<Params>>>,
    /// Noweb expansions by block.
    expanded: Vec<Option<Rc<str>>>,
    expanding: Vec<bool>,
    /// The blocks each `:noweb-ref` names, once looked up.
    by_ref: Option<HashMap<String, Vec<usize>>>,
    /// Each reference's expansion, joined, once made.
    joined: HashMap<String, Rc<str>>,
    /// Bytes built, against [`MAX_OUTPUT`].
    built: usize,
    /// Other work, for the tests' count.
    work: usize,
}

impl<'a> Planner<'a> {
    fn new(rope: &'a Rope, source: &Path, home: &'a Path) -> Self {
        let patterns = Patterns::new();
        let doc = Doc::read(rope, &patterns);
        let source = path::normalize(source).unwrap_or_else(|| source.to_path_buf());
        let dir = source.parent().map(Path::to_path_buf).unwrap_or_default();
        let blocks = doc.blocks.len();
        let read = doc.read;
        let defaults = header::parse(
            ":session none :results replace :exports code :cache no :noweb no :hlines no :tangle no",
        );
        Self {
            rope,
            doc,
            patterns,
            source,
            dir,
            home,
            defaults: Rc::new(Layer::new(defaults)),
            property_layers: HashMap::new(),
            params: vec![None; blocks],
            expanded: vec![None; blocks],
            expanding: vec![false; blocks],
            by_ref: None,
            inherited: HashMap::new(),
            keyword_values: HashMap::new(),
            joined: HashMap::new(),
            built: 0,
            work: read,
        }
    }

    /// A refusal at line index `line`.
    fn refuse(&self, line: usize, reason: Reason) -> Refusal {
        Refusal {
            line: line + 1,
            reason,
        }
    }

    /// Counts `bytes` built against the limit.
    fn build(&mut self, bytes: usize, line: usize) -> Result<(), Refusal> {
        self.built = self.built.saturating_add(bytes);
        self.work = self.work.saturating_add(bytes);
        if self.built > MAX_OUTPUT {
            return Err(self.refuse(line, Reason::Output));
        }
        Ok(())
    }

    fn plan(&mut self, scope: Scope) -> Result<Plan, Refusal> {
        let tangled = self.tangled_blocks()?;
        let mut whole: Vec<Tangled> = Vec::new();
        let mut paths: Vec<PathBuf> = Vec::new();
        for &(index, ref path) in &tangled {
            if !paths.contains(path) {
                if paths.len() == MAX_TARGETS {
                    let line = self.doc.blocks[index].begin;
                    return Err(self.refuse(line, Reason::Targets));
                }
                paths.push(path.clone());
            }
        }
        if !tangled.is_empty() {
            self.check_file()?;
        }
        for (index, path) in tangled {
            let body = self.final_body(index)?;
            whole.push(Tangled {
                block: index,
                path,
                body,
            });
        }
        let set: TargetSet = paths.iter().cloned().collect();
        let all: Vec<&Tangled> = whole.iter().collect();
        let mut targets = self.assemble(&all)?;
        self.encode(&mut targets, &all)?;
        let all = targets;
        let chosen: Vec<&Tangled> = match scope {
            Scope::File => {
                return Ok(Plan {
                    targets: all,
                    set,
                    rest: None,
                });
            }
            Scope::Block(offset) => {
                let index = self.block_at(offset, false)?;
                if self.skipped(index) {
                    let line = self.doc.blocks[index].begin;
                    return Err(self.refuse(line, Reason::Skipped));
                }
                if self.tangle_value(index)? == Some(Value::Text("yes".to_owned())) {
                    let line = self.doc.blocks[index].begin;
                    return Err(self.refuse(line, Reason::TangleYes));
                }
                whole.iter().filter(|t| t.block == index).collect()
            }
            Scope::TargetOf(offset) => {
                let index = self.block_at(offset, true)?;
                let Some(wanted) = self.tangle_value(index)? else {
                    let line = self.doc.blocks[index].begin;
                    return Err(self.refuse(line, Reason::NotInBlock));
                };
                let mut chosen = Vec::new();
                for tangled in &whole {
                    if self.tangle_value(tangled.block)?.as_ref() == Some(&wanted) {
                        chosen.push(tangled);
                    }
                }
                chosen
            }
        };
        let mut targets = self.assemble(&chosen)?;
        self.encode(&mut targets, &chosen)?;
        Ok(Plan {
            targets,
            set,
            rest: None,
        })
    }

    /// Puts each target's text in the coding Emacs would write it in, refusing one whose
    /// coding this cannot tell or that holds a character the coding cannot write as Emacs
    /// does. `from` are the blocks the targets were assembled from, for the line.
    fn encode(&mut self, targets: &mut [Target], from: &[&Tangled]) -> Result<(), Refusal> {
        let detector = coding::Detector::new();
        for target in targets {
            let first = from
                .iter()
                .find(|t| t.path == target.path)
                .map_or(0, |t| t.block);
            let line = self.doc.blocks[first].begin;
            self.work += target.bytes.len();
            let bytes = std::str::from_utf8(&target.bytes)
                .ok()
                .and_then(|text| {
                    let written = detector.coding(&target.path, text)?;
                    coding::encode(text, written)
                })
                .ok_or_else(|| self.refuse(line, Reason::Coding))?;
            if bytes.len() > MAX_OUTPUT {
                return Err(self.refuse(line, Reason::Output));
            }
            target.bytes = bytes;
        }
        Ok(())
    }

    /// Whether block `index` is under a `COMMENT` heading or archived.
    fn skipped(&self, index: usize) -> bool {
        self.doc.blocks[index]
            .heading
            .is_some_and(|h| self.doc.headings[h].commented || self.doc.headings[h].archived)
    }

    /// Whether block `index` is under a `COMMENT` heading.
    fn commented(&self, index: usize) -> bool {
        self.doc.blocks[index]
            .heading
            .is_some_and(|h| self.doc.headings[h].commented)
    }

    /// Block `index`'s `:tangle` value, refused when Org could not compare it.
    fn tangle_value(&mut self, index: usize) -> Result<Option<Value>, Refusal> {
        let params = self.params(index)?;
        Ok(params.get(":tangle").cloned())
    }

    /// The block holding `offset`: from its first affiliated line to its end line, and with
    /// `blank_after`, the blank lines after it too.
    fn block_at(&self, offset: usize, blank_after: bool) -> Result<usize, Refusal> {
        let offset = self
            .rope
            .clip_offset(offset.min(self.rope.len()), crate::sum_tree::Bias::Left);
        let line = self.rope.offset_to_point(offset).row;
        for (index, block) in self.doc.blocks.iter().enumerate() {
            let mut last = block.end;
            if blank_after {
                while last + 1 < self.doc.lines.len()
                    && self
                        .doc
                        .line(last + 1)
                        .bytes()
                        .all(|b| matches!(b, b' ' | b'\t'))
                {
                    last += 1;
                }
            }
            if (block.first..=last).contains(&line) {
                return Ok(index);
            }
        }
        Err(self.refuse(line, Reason::NotInBlock))
    }

    /// The targets the chosen blocks make, in the order their first block comes.
    fn assemble(&mut self, chosen: &[&Tangled]) -> Result<Vec<Target>, Refusal> {
        let mut targets: Vec<Target> = Vec::new();
        let mut shebanged: Vec<bool> = Vec::new();
        for tangled in chosen {
            let params = self.params(tangled.block)?;
            let line = self.doc.blocks[tangled.block].begin;
            let at = match targets.iter().position(|t| t.path == tangled.path) {
                Some(at) => at,
                None => {
                    targets.push(Target {
                        path: tangled.path.clone(),
                        bytes: Vec::new(),
                        mode: None,
                        mkdirp: false,
                        blocks: 0,
                    });
                    shebanged.push(false);
                    targets.len() - 1
                }
            };
            let shebang = self
                .optional_text(&params, ":shebang", line)?
                .filter(|s| !s.is_empty());
            let mode = match params.get(":tangle-mode") {
                Some(value) => mode::mode(value),
                None => shebang.as_ref().map(|_| 0o755),
            };
            let padline = self.optional_text(&params, ":padline", line)?;
            let mkdirp = self.optional_text(&params, ":mkdirp", line)?;
            let target = &mut targets[at];
            // The first block with a mode sets it: Org applies them in reverse.
            if target.mode.is_none() {
                target.mode = mode;
            }
            target.mkdirp |= mkdirp.is_some_and(|m| m != "no");
            if padline.as_deref() != Some("no") && !target.bytes.is_empty() {
                target.bytes.push(b'\n');
            }
            if let Some(shebang) = shebang
                && !shebanged[at]
            {
                target.bytes.extend_from_slice(shebang.as_bytes());
                target.bytes.push(b'\n');
                shebanged[at] = true;
            }
            target.bytes.extend_from_slice(tangled.body.as_bytes());
            target.bytes.push(b'\n');
            target.blocks += 1;
            let size = tangled.body.len() + 2;
            self.build(size, line)?;
        }
        Ok(targets)
    }
}

#[cfg(test)]
mod coding_tests;
#[cfg(test)]
mod cost_tests;
#[cfg(test)]
mod differential_tests;
#[cfg(test)]
mod golden_tests;
#[cfg(test)]
mod tests;
