//! The form of opencode's `question` tool as questions the person can be asked, and their answers as
//! what the form's fields take (ADR 0341, step 8.3).
//!
//! Must not depend on: threads or the UI; plain functions over what `acp` read.
//!
//! - What is asked is read from the form, as the answers go to it, and not from the tool call's input.
//! - A form is asked whole or not at all: one of another shape than the tool's, or over a bound of
//!   the questions' float, says why, and none of its fields is left out in silence.
//! - A pick and the person's own words are fields of their own here: they are never joined.

use super::{Own, Reader};
use crate::channel::protocol::permission;
use crate::sessions::driver::acp::Id;
use crate::sessions::driver::acp::connection::Request as Open;
use crate::sessions::driver::acp::fields::Text;
use crate::sessions::driver::acp::form::{Choice, Field, Form, Given, Takes};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::ask::{
    About, Asked, Choices, MAX_ASKED, MAX_OPTIONS, MAX_QUESTIONS, Of, Part, QuestionAnswer,
    Request, Row, Shown, Unasked,
};
use crate::sessions::driver::event::call::MAX_INPUT;

/// opencode's tool that asks the person.
pub(super) const TOOL: &str = "question";
/// What the key of a question's field for the person's own words ends in.
const OWN: &str = "_custom";
/// What the form says beside its questions, whichever they are.
const MESSAGE: &str = "Questions";

impl Reader {
    /// What `form`, open from now on, gives.
    pub(super) fn asked_form(&self, form: &Form) -> (Vec<Event>, Option<Own>) {
        match self.asks_questions(form) {
            Some(asked) => {
                let request = Request::Asked(asked);
                (vec![Event::Request(Box::new(request))], None)
            }
            None => (Vec::new(), Some(Own::Form(form.id.name()))),
        }
    }

    /// The line that gives the open form `name` the person's `answers`. `None`, the form still open, if they
    /// are not its questions'.
    pub fn accept(&mut self, name: &str, answers: &[QuestionAnswer]) -> Option<String> {
        let Some(Open::Form(form)) = self.request(name) else {
            return None;
        };
        self.asks_questions(form)?;
        let given = given(form, answers)?;
        self.connection.accept(&Id::named(name)?, &given)
    }

    /// `form` as the person can be asked it, if it is of a call of the session's own that asks them.
    fn asks_questions(&self, form: &Form) -> Option<Asked> {
        let (session, call) = (self.session.as_ref()?, form.call.as_ref()?);
        let ours = form.session.as_ref() == Some(session) && self.calls.asks(session, call);
        ours.then(|| asked(form))?
    }
}

/// `form` as the person can be asked it; `None` for one whose call has no id that a label could show.
fn asked(form: &Form) -> Option<Asked> {
    let named = serde_json::json!({ "tool_name": TOOL, "tool_use_id": form.call.as_ref()? });
    Some(Asked {
        request_id: form.id.name(),
        call: permission::parse(named.as_object()?).ok()?,
        about: About::Questions(questions(form)),
        acts: None,
        // The form is what is answered, and its call's input is not looked at.
        row: Row::Compared { same: true },
        input: serde_json::Value::Null,
        person_only: true,
        classifier: false,
        task: None,
    })
}

/// The questions of `form`, whole, or why they are not asked.
fn questions(form: &Form) -> Result<Vec<Choices>, Unasked> {
    let pairs = pairs(form).ok_or(Unasked::Unread)?;
    if pairs.len() > MAX_QUESTIONS {
        return Err(Unasked::Questions(pairs.len()));
    }
    let mut asked: Vec<Choices> = Vec::with_capacity(pairs.len());
    for (field, _) in pairs {
        let one = question(field)?;
        if asked.iter().any(|other| other.question == one.question) {
            return Err(Unasked::Alike);
        }
        asked.push(one);
    }
    let last = asked.last_mut().ok_or(Unasked::Unread)?;
    if form.message.cut {
        return Err(Unasked::Long);
    }
    if !form.message.text.is_empty() && form.message.text != MESSAGE {
        let said = Shown::Text(form.message.text.clone());
        last.others
            .push((Of::Request, Part::Field("message".to_owned(), said)));
    }
    let bytes = |one: &Choices| {
        let options = one
            .options
            .iter()
            .map(|(label, says)| label.len() + says.len());
        one.question.len() + one.header.len() + options.sum::<usize>()
    };
    if asked.iter().map(bytes).sum::<usize>() > MAX_INPUT {
        return Err(Unasked::Large);
    }
    Ok(asked)
}

/// Each question's field with the one for the person's own words, as the tool makes them: `q0` and
/// `q0_custom`, `q1` and `q1_custom`, none of them needed; `None` for a form that is not so.
fn pairs(form: &Form) -> Option<Vec<(&Field, &Field)>> {
    let pairs = form.fields.chunks(2).enumerate().map(|(at, pair)| {
        let [field, own] = pair else {
            return None;
        };
        let named = field.key == format!("q{at}") && own.key == format!("{}{OWN}", field.key);
        let words = own.takes == Takes::Text { format: None };
        (named && words && !field.required && !own.required).then_some((field, own))
    });
    pairs.collect()
}

fn question(field: &Field) -> Result<Choices, Unasked> {
    let (choices, multi) = match &field.takes {
        Takes::One(choices) => (choices, false),
        Takes::Many {
            choices,
            least: None,
            most: None,
        } => (choices, true),
        _ => return Err(Unasked::Unread),
    };
    let whole = |text: &Text| match text.cut || text.text.len() > MAX_ASKED {
        true => Err(Unasked::Long),
        false => Ok(text.text.clone()),
    };
    let (header, asked) = (whole(&field.title)?, whole(&field.description)?);
    if choices.is_empty() {
        return Err(Unasked::NoOptions);
    }
    if choices.len() > MAX_OPTIONS {
        return Err(Unasked::Options(choices.len()));
    }
    let mut options: Vec<(String, String)> = Vec::with_capacity(choices.len());
    for choice in choices {
        if choice.title.cut {
            return Err(Unasked::Label);
        }
        let label = choice.title.text.clone();
        if label.trim().is_empty() {
            return Err(Unasked::Unread);
        }
        if options.iter().any(|(other, _)| *other == label) {
            return Err(Unasked::Alike);
        }
        options.push((label, whole(&choice.description)?));
    }
    if asked.trim().is_empty() {
        return Err(Unasked::Unread);
    }
    Ok(Choices {
        question: asked,
        header,
        options,
        multi,
        others: Vec::new(),
    })
}

/// What `answers`, one for each question of `form` in its order, give its fields; `None` if they are not
/// this form's, or one of them is empty.
fn given(form: &Form, answers: &[QuestionAnswer]) -> Option<Vec<(String, Given)>> {
    let asked = questions(form).ok()?;
    let pairs = pairs(form)?;
    if asked.len() != answers.len() {
        return None;
    }
    let mut given = Vec::new();
    for (((field, own), asked), answer) in pairs.into_iter().zip(&asked).zip(answers) {
        if answer.question != asked.question || (answer.picked.is_empty() && answer.own.is_none()) {
            return None;
        }
        let (Takes::One(choices) | Takes::Many { choices, .. }) = &field.takes else {
            return None;
        };
        let picked = (answer.picked.iter())
            .map(|label| value(choices, label))
            .collect::<Option<Vec<_>>>()?;
        match (&picked[..], asked.multi) {
            ([], _) => {}
            ([one], false) => given.push((field.key.clone(), Given::Text(one.clone()))),
            (_, false) => return None,
            (_, true) => given.push((field.key.clone(), Given::Many(picked))),
        }
        if let Some(words) = &answer.own {
            given.push((own.key.clone(), Given::Text(words.clone())));
        }
    }
    Some(given)
}

/// What the choice that `label` shows sends.
fn value(choices: &[Choice], label: &str) -> Option<String> {
    let choice = choices.iter().find(|choice| choice.title.text == label)?;
    Some(choice.value.clone())
}
