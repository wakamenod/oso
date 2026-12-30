//! A row as the state that `oso-restart` hands over has it (ADR 0361, step 8c), and back.
//!
//! Must not depend on: the disk or the editor; these are values.
//!
//! - A row comes back whole or not at all, and its command with it: never as text that a shell would run.

use super::Row;
use crate::app::runs::cmake;
use crate::app::runs::program::{Program, below};
use crate::app::runs::results::TestTool;
use crate::carry::runs::{CarriedAgreed, CarriedCommand, CarriedKind, CarriedRow};
use crate::config::{OwnCommand, Part};

impl Row {
    /// It as a command to hand over; `None` for one that would not come back.
    pub(in crate::app::runs) fn to_carry(&self) -> Option<CarriedCommand> {
        let row = CarriedRow {
            file: self.file.clone().into_owned(),
            program: self.program.to_carry()?,
            words: self.words.clone(),
            below: self.below.clone(),
            tests: self.tests.as_ref().map(tool_words),
            one: self.one.clone(),
            own: self.own.as_ref().map(own_words),
            builds: self.builds.clone(),
            then: self.then.map(|(program, _)| (*program).to_owned()),
        };
        Some(CarriedCommand {
            text: self.text.clone(),
            kind: CarriedKind::Row(Box::new(row)),
        })
    }

    /// The row of the command `text` that was handed over as `row`.
    pub(in crate::app::runs) fn carried(text: String, row: CarriedRow) -> Option<Self> {
        below(&row.below)?;
        Some(Self {
            text,
            file: row.file.into(),
            program: Program::carried(&row.program)?,
            words: row.words,
            then: match row.then {
                None => None,
                Some(then) => Some(Some(cmake::TESTS).filter(|(known, _)| *known == then)?),
            },
            tests: match row.tests {
                None => None,
                Some(tests) => Some(tool(&tests)?),
            },
            one: row.one,
            own: match row.own {
                None => None,
                Some(own) => Some(own_command(&own)?),
            },
            builds: row.builds,
            below: row.below,
        })
    }
}

/// A program for tests that the person saw, with their own command if it is one, to hand over.
pub(in crate::app::runs) fn agreed_to_carry(
    program: &Program,
    own: Option<&OwnCommand>,
) -> Option<CarriedAgreed> {
    Some(CarriedAgreed {
        program: program.to_carry()?,
        own: own.map(own_words),
    })
}

/// The program and the person's own command that `agreed` says.
pub(in crate::app::runs) fn agreed_carried(
    agreed: &CarriedAgreed,
) -> Option<(Program, Option<OwnCommand>)> {
    let own = match &agreed.own {
        None => None,
        Some(own) => Some(own_command(own)?),
    };
    Some((Program::carried(&agreed.program)?, own))
}

fn tool_words(tool: &TestTool) -> Vec<String> {
    let words = match tool {
        TestTool::Cargo => vec!["cargo"],
        TestTool::Go { at, module } => vec!["go", at, module],
        TestTool::Unittest => vec!["unittest"],
        TestTool::Pytest => vec!["pytest"],
        TestTool::Rspec => vec!["rspec"],
        TestTool::Minitest => vec!["minitest"],
        TestTool::Node { file: None } => vec!["node"],
        TestTool::Node { file: Some(file) } => vec!["node", file],
        TestTool::Vitest { one: false } => vec!["vitest"],
        TestTool::Vitest { one: true } => vec!["vitest", "one"],
        TestTool::Jest => vec!["jest"],
        TestTool::Dart { at } => vec!["dart", at],
        TestTool::Swift { at } => vec!["swift", at],
        TestTool::Ctest => vec!["ctest"],
        // Each package's name, then its directory.
        TestTool::Haskell { stack, packages } => {
            let of = |(name, at): &(String, String)| [name.clone(), at.clone()];
            let tool = if *stack { "stack" } else { "cabal" };
            return [tool.to_owned()]
                .into_iter()
                .chain(packages.iter().flat_map(of))
                .collect();
        }
        TestTool::Gradle => vec!["gradle"],
        TestTool::Maven => vec!["maven"],
    };
    words.into_iter().map(str::to_owned).collect()
}

fn tool(words: &[String]) -> Option<TestTool> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let own = |word: &str| word.to_owned();
    Some(match words.as_slice() {
        ["cargo"] => TestTool::Cargo,
        ["go", at, module] => TestTool::Go {
            at: own(at),
            module: own(module),
        },
        ["unittest"] => TestTool::Unittest,
        ["pytest"] => TestTool::Pytest,
        ["rspec"] => TestTool::Rspec,
        ["minitest"] => TestTool::Minitest,
        ["node"] => TestTool::Node { file: None },
        ["node", file] => TestTool::Node {
            file: Some(own(file)),
        },
        ["vitest"] => TestTool::Vitest { one: false },
        ["vitest", "one"] => TestTool::Vitest { one: true },
        ["jest"] => TestTool::Jest,
        ["dart", at] => TestTool::Dart { at: own(at) },
        ["swift", at] => TestTool::Swift { at: own(at) },
        ["ctest"] => TestTool::Ctest,
        [tool @ ("cabal" | "stack"), packages @ ..] if packages.len().is_multiple_of(2) => {
            TestTool::Haskell {
                stack: *tool == "stack",
                packages: packages
                    .chunks_exact(2)
                    .map(|of| (own(of[0]), own(of[1])))
                    .collect(),
            }
        }
        ["gradle"] => TestTool::Gradle,
        ["maven"] => TestTool::Maven,
        _ => return None,
    })
}

/// The program, then each word's parts: `=TEXT`, `file` or `test`.
fn own_words(own: &OwnCommand) -> Vec<Vec<String>> {
    let part = |part: &Part| match part {
        Part::Text(text) => format!("={text}"),
        Part::File => "file".to_owned(),
        Part::Test => "test".to_owned(),
    };
    let words = own.words.iter().map(|word| word.iter().map(part).collect());
    [vec![own.program.clone()]]
        .into_iter()
        .chain(words)
        .collect()
}

fn own_command(words: &[Vec<String>]) -> Option<OwnCommand> {
    let ([program], words) = words
        .split_first()
        .map(|(program, words)| (program.as_slice(), words))?
    else {
        return None;
    };
    let part = |part: &String| match (part.strip_prefix('='), part.as_str()) {
        (Some(text), _) => Some(Part::Text(text.to_owned())),
        (None, "file") => Some(Part::File),
        (None, "test") => Some(Part::Test),
        _ => None,
    };
    let word = |word: &Vec<String>| word.iter().map(part).collect();
    Some(OwnCommand {
        program: program.clone(),
        words: words.iter().map(word).collect::<Option<_>>()?,
    })
}

#[cfg(all(test, unix))]
mod tests;
