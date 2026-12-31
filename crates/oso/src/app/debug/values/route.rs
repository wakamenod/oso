//! The way to a part of a Rust value that stands behind references (ADR 0371): LLDB takes `->` there, as in C,
//! where Rust writes `.`, so a look that is refused goes from the left, one part at a time.
//!
//! Must not depend on: the editor's state or a debugger; it says what to ask for.
//!
//! - Each question is a look, so none runs anything of the program.

/// The most parts that a text is taken apart into. Each costs at most two questions.
const MAX_PARTS: usize = 8;

/// How far a look has come.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Route {
    /// The way so far, as LLDB took it.
    known: String,
    /// The parts after it.
    rest: Vec<String>,
    /// Whether `->` is asked for now, as `.` was refused.
    arrow: bool,
    /// What was said of the whole text.
    why: String,
}

/// What a look does next.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    Ask(String),
    /// There is no way to it, and what was said of the whole text.
    Lost(String),
}

impl Route {
    /// For `text`, of which LLDB said `why` as a whole. `None` if it is not names with dots between them.
    pub(super) fn new(text: &str, why: String) -> Option<(Self, String)> {
        let mut parts = text.split('.').map(str::to_owned);
        let first = parts.next()?;
        let rest: Vec<String> = parts.collect();
        let named = |part: &String| {
            let is = |c: char| c.is_alphanumeric() || matches!(c, '_' | '[' | ']');
            !part.is_empty() && part.chars().all(is)
        };
        if !named(&first) || rest.is_empty() || rest.len() >= MAX_PARTS || !rest.iter().all(named) {
            return None;
        }
        let route = Self {
            known: first,
            // The whole text was refused already, so with one dot in it that dot was.
            arrow: rest.len() == 1,
            rest,
            why,
        };
        let ask = route.text();
        Some((route, ask))
    }

    fn text(&self) -> String {
        let sign = if self.arrow { "->" } else { "." };
        format!("{}{sign}{}", self.known, self.rest[0])
    }

    /// What was asked for last is there, or was refused. `None` once the whole way is there.
    pub(super) fn next(&mut self, there: bool) -> Option<Next> {
        if there {
            self.known = self.text();
            self.rest.remove(0);
            self.arrow = false;
            if self.rest.is_empty() {
                return None;
            }
        } else if self.arrow {
            return Some(Next::Lost(std::mem::take(&mut self.why)));
        } else {
            self.arrow = true;
        }
        Some(Next::Ask(self.text()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looks for `text`, where LLDB takes `takes` alone. What was asked for, and how it ended.
    fn walk(text: &str, takes: &[&str]) -> (Vec<String>, Option<Next>) {
        let (mut route, mut ask) = Route::new(text, "why".into()).unwrap();
        let mut asked = Vec::new();
        loop {
            asked.push(ask.clone());
            match route.next(takes.contains(&ask.as_str())) {
                Some(Next::Ask(next)) => ask = next,
                end => return (asked, end),
            }
        }
    }

    #[test]
    fn a_reference_on_the_way_is_followed_and_the_whole_is_not_asked_for_again() {
        assert_eq!(
            walk("item.price", &["item->price"]),
            (vec!["item->price".into()], None)
        );
        let takes = [
            "self->cart",
            "self->cart.items[2]",
            "self->cart.items[2]->n",
        ];
        let (asked, end) = walk("self.cart.items[2].n", &takes);
        assert_eq!(end, None);
        assert_eq!(
            asked,
            [
                "self.cart",
                "self->cart",
                "self->cart.items[2]",
                "self->cart.items[2].n",
                "self->cart.items[2]->n",
            ]
        );
    }

    #[test]
    fn with_no_way_what_was_said_of_the_whole_is_told_after_two_questions_a_part_at_most() {
        let (asked, end) = walk("a.b.c", &["a.b"]);
        assert_eq!(asked, ["a.b", "a.b.c", "a.b->c"]);
        assert_eq!(end, Some(Next::Lost("why".into())));
        let long = "a.b.c.d.e.f.g.h";
        let takes: Vec<String> = (1..8).map(|n| long[..=2 * n].replace('.', "->")).collect();
        let takes: Vec<&str> = takes.iter().map(String::as_str).collect();
        let (asked, end) = walk(long, &takes);
        assert_eq!((asked.len(), end), (14, None));
    }

    #[test]
    fn only_names_with_dots_between_them_are_taken_apart() {
        for text in [
            "a",
            "a.",
            ".a",
            "a..b",
            "a + b.c",
            "f().b",
            "a->b.c",
            "a.b.c.d.e.f.g.h.i",
        ] {
            assert_eq!(Route::new(text, String::new()), None, "{text}");
        }
    }
}
