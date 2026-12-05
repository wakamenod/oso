//! A block's header arguments, merged as Org 9.8.10 merges them: Org's defaults, then
//! `header-args` and `header-args:LANG` inherited from `#+PROPERTY`, the file's drawer and the
//! enclosing headings, then the `#+begin_src` line and `#+HEADER` lines; and the values read as
//! the text Org needs.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! Inheritance is memoized by heading and name, and a level shares the values of the levels
//! outside it, so a deep or wide outline costs its length.

use std::collections::HashMap;
use std::rc::Rc;

use super::doc::Property;
use super::header::{self, Arg, Value};
use super::{Planner, Reason, Refusal};

/// One layer of header arguments: a parsed string's arguments, the last of a key winning.
#[derive(Debug, Default)]
pub(super) struct Layer {
    args: HashMap<String, Option<Value>>,
    /// Whether any value is Lisp, which Org evaluates while it reads the arguments.
    lisp: bool,
    /// Whether a `:var` has a value.
    var: bool,
}

impl Layer {
    pub(super) fn new(args: Vec<Arg>) -> Self {
        let mut layer = Self::default();
        for (key, value) in args {
            // Org evaluates Lisp as it reads it, overridden or not; a mode as `(identity
            // #oNNN)` is the one shape read here as a literal.
            if let Some(Value::Lisp(text)) = &value
                && !(key == ":tangle-mode" && is_identity_mode(text))
            {
                layer.lisp = true;
            }
            if key == ":var" {
                layer.var |= value.is_some();
                continue;
            }
            if key == ":results" || key == ":exports" {
                continue;
            }
            layer.args.insert(key, value);
        }
        layer
    }
}

/// Whether `text` is exactly `(identity #oNNN)`.
fn is_identity_mode(text: &str) -> bool {
    text.strip_prefix("(identity #o")
        .and_then(|rest| rest.strip_suffix(')'))
        .is_some_and(|digits| {
            !digits.is_empty() && digits.bytes().all(|b| (b'0'..=b'7').contains(&b))
        })
}

/// A block's header arguments: Org's defaults, then the layers merged over them.
pub(super) struct Params {
    layers: Vec<Rc<Layer>>,
}

impl Params {
    /// `key`'s merged entry: `None` if unset, `Some(None)` if set with no value.
    pub(super) fn entry(&self, key: &str) -> Option<Option<&Value>> {
        for layer in self.layers.iter().rev() {
            if let Some(value) = layer.args.get(key) {
                return Some(value.as_ref());
            }
        }
        None
    }

    pub(super) fn get(&self, key: &str) -> Option<&Value> {
        self.entry(key).flatten()
    }

    pub(super) fn lisp(&self) -> bool {
        self.layers.iter().any(|l| l.lisp)
    }

    pub(super) fn var(&self) -> bool {
        self.layers.iter().any(|l| l.var)
    }
}

/// A property's values inherited at one heading: its own level's, after those of the levels
/// outside it, shared.
pub(super) struct Inherited {
    /// Whether a level has a plain value, so the file's keyword is not used.
    based: bool,
    /// The nearest level outside with values.
    outer: Option<Rc<Inherited>>,
    /// This level's values, in order.
    values: Vec<String>,
}

impl Drop for Inherited {
    /// Frees the chain outside one link at a time, so a deep outline cannot overflow the stack.
    fn drop(&mut self) {
        let mut outer = self.outer.take();
        while let Some(level) = outer {
            outer = Rc::try_unwrap(level)
                .ok()
                .and_then(|mut level| level.outer.take());
        }
    }
}

impl Planner<'_> {
    /// The value of property `name` at heading `node` with inheritance, as Org joins it: the
    /// nearest plain value, or the file's keyword when no level sets one, then every `+` value
    /// from there inward.
    pub(super) fn property_value(&mut self, node: Option<usize>, name: &str) -> Option<String> {
        let inherited = self.inherited(node, name);
        let global = if inherited.based {
            None
        } else {
            self.keyword_value(name)
        };
        let mut levels: Vec<&Inherited> = Vec::new();
        let mut at = Some(&*inherited);
        while let Some(level) = at {
            levels.push(level);
            at = level.outer.as_deref();
        }
        self.work += levels.len();
        let mut joined: Vec<&str> = global.as_deref().into_iter().collect();
        for level in levels.iter().rev() {
            joined.extend(level.values.iter().map(String::as_str));
        }
        if joined.is_empty() {
            return None;
        }
        let value = joined.join(" ");
        (value != "nil").then_some(value)
    }

    /// The values of property `name` from the nearest level with a plain value, or the top,
    /// inward to heading `node`. Each level is looked at once per name, so a deep outline
    /// costs its length.
    pub(super) fn inherited(&mut self, node: Option<usize>, name: &str) -> Rc<Inherited> {
        let plus = format!("{name}+");
        let own = |properties: &[Property]| {
            let base = properties.iter().rev().find(|(k, _)| k == name);
            let mut values: Vec<String> = base.iter().map(|(_, v)| v.clone()).collect();
            values.extend(
                properties
                    .iter()
                    .filter(|(k, _)| *k == plus)
                    .map(|(_, v)| v.clone()),
            );
            Inherited {
                based: base.is_some(),
                outer: None,
                values,
            }
        };
        let mut chain: Vec<(usize, Inherited)> = Vec::new();
        let mut at = node;
        let mut inherited = loop {
            if let Some(known) = self.inherited.get(&(at, name.to_owned())) {
                break known.clone();
            }
            let Some(h) = at else {
                self.work += self.doc.top.len() + 1;
                let top = Rc::new(own(&self.doc.top));
                self.inherited.insert((None, name.to_owned()), top.clone());
                break top;
            };
            let level = own(&self.doc.headings[h].properties);
            self.work += self.doc.headings[h].properties.len() + 1;
            if level.based {
                let level = Rc::new(level);
                self.inherited
                    .insert((Some(h), name.to_owned()), level.clone());
                break level;
            }
            chain.push((h, level));
            at = self.doc.headings[h].parent;
        };
        for (h, mut level) in chain.into_iter().rev() {
            // A level with no value of its own shares its parent's.
            if !level.values.is_empty() {
                inherited = Rc::new(Inherited {
                    based: inherited.based,
                    outer: Some(inherited.clone()),
                    values: std::mem::take(&mut level.values),
                });
            }
            self.inherited
                .insert((Some(h), name.to_owned()), inherited.clone());
        }
        inherited
    }

    /// The value `#+PROPERTY` lines give `name`, matched ignoring case, `+` forms appended.
    pub(super) fn keyword_value(&mut self, name: &str) -> Option<String> {
        if let Some(known) = self.keyword_values.get(name) {
            return known.clone();
        }
        self.work += self.doc.keywords.len();
        let mut value: Option<String> = None;
        for (_, line) in &self.doc.keywords {
            let line = line.trim_start_matches([' ', '\t']);
            let Some(split) = line.find([' ', '\t']) else {
                continue;
            };
            let key = &line[..split];
            let rest = line[split..].trim_start_matches([' ', '\t']);
            let (key, append) = match key.strip_suffix('+') {
                Some(key) => (key, true),
                None => (key, false),
            };
            if key.to_uppercase() != name {
                continue;
            }
            value = Some(match value {
                Some(old) if append => format!("{old} {rest}"),
                _ => rest.to_owned(),
            });
        }
        self.keyword_values.insert(name.to_owned(), value.clone());
        value
    }

    /// The layer the property `name` gives at heading `node`.
    pub(super) fn property_layer(
        &mut self,
        node: Option<usize>,
        name: String,
    ) -> Result<Rc<Layer>, Refusal> {
        if let Some(layer) = self.property_layers.get(&(node, name.clone())) {
            return Ok(layer.clone());
        }
        let value = self.property_value(node, &name);
        let layer = Rc::new(match value {
            Some(value) => {
                self.build(value.len(), 0)?;
                Layer::new(header::parse(&value))
            }
            None => Layer::default(),
        });
        self.property_layers.insert((node, name), layer.clone());
        Ok(layer)
    }

    /// Block `index`'s merged header arguments.
    pub(super) fn params(&mut self, index: usize) -> Result<Rc<Params>, Refusal> {
        if let Some(params) = &self.params[index] {
            return Ok(params.clone());
        }
        let block = &self.doc.blocks[index];
        let node = block.heading;
        let language = block.language.clone();
        let own = block.params.clone();
        let line = block.begin;
        let headers = block.headers.clone();
        let mut layers = vec![self.defaults.clone()];
        layers.push(self.property_layer(node, "HEADER-ARGS".to_owned())?);
        if let Some(language) = language {
            let name = format!("HEADER-ARGS:{}", language.to_uppercase());
            layers.push(self.property_layer(node, name)?);
        }
        let mut args = header::parse(&own);
        for header in &headers {
            args.extend(header::parse(header));
        }
        let size = own.len() + headers.iter().map(String::len).sum::<usize>();
        self.build(size, line)?;
        layers.push(Rc::new(Layer::new(args)));
        let params = Rc::new(Params { layers });
        self.params[index] = Some(params.clone());
        Ok(params)
    }

    /// A value Org needs as text, refused otherwise.
    pub(super) fn text_value(&self, value: &Value, line: usize) -> Result<String, Refusal> {
        match value {
            Value::Text(text) => Ok(text.clone()),
            Value::Number(_) => Err(self.refuse(line, Reason::Number)),
            Value::Lisp(_) => Err(self.refuse(line, Reason::Lisp)),
            Value::Escape(_) => Err(self.refuse(line, Reason::Escape)),
        }
    }

    /// An optional value Org needs as text.
    pub(super) fn optional_text(
        &self,
        params: &Params,
        key: &str,
        line: usize,
    ) -> Result<Option<String>, Refusal> {
        params
            .get(key)
            .map(|value| self.text_value(value, line))
            .transpose()
    }
}
