//! A row as the state that `oso-restart` hands over has it (ADR 0361, step 8c), and back.
//!
//! Must not depend on: the disk or the editor; these are values.
//!
//! - A row comes back whole or not at all, and its command with it: never as text that a shell would run.
//! - An older oso reads `then` as the tests of `build/` whatever the row builds. So one of another build is handed over by
//!   a key that it does not know, and it drops the command.

use super::{Row, Step};
use crate::app::runs::built::Builds;
use crate::app::runs::cmake;
use crate::app::runs::program::{Program, below};
use crate::app::runs::results::TestTool;
use crate::carry::runs::{CarriedAgreed, CarriedCommand, CarriedKind, CarriedRow};
use crate::config::{OwnCommand, Part};

/// `then` for the tests of `build/`.
const CTEST: &str = "ctest";

impl Row {
    /// It as a command to hand over; `None` for one that would not come back.
    pub(in crate::app::runs) fn to_carry(&self) -> Option<CarriedCommand> {
        let after = match &self.then {
            None => None,
            Some(step) => Some(cmake::build_of(step)?),
        };
        let builds = match &self.builds {
            None => None,
            Some(Builds::ByCargo(variable)) => Some(variable.clone()),
            // Its program was for one session, which is not handed over.
            Some(Builds::ByGo | Builds::OfTool) => return None,
        };
        let row = CarriedRow {
            file: self.file.clone().into_owned(),
            program: self.program.to_carry()?,
            words: self.words.clone(),
            below: self.below.clone(),
            tests: self.tests.as_ref().map(tool_words),
            one: self.one.clone(),
            own: self.own.as_ref().map(own_words),
            builds,
            then: (after == Some(cmake::BUILD)).then(|| CTEST.to_owned()),
            tests_in: after
                .filter(|build| *build != cmake::BUILD)
                .map(str::to_owned),
        };
        Some(CarriedCommand {
            text: self.text.clone(),
            kind: CarriedKind::Row(Box::new(row)),
        })
    }

    /// The row of the command `text` that was handed over as `row`.
    pub(in crate::app::runs) fn carried(text: String, row: CarriedRow) -> Option<Self> {
        below(&row.below)?;
        let program = Program::carried(&row.program)?;
        let then = after(row.then.as_deref(), row.tests_in.as_deref())?;
        // The tests are those of the build that the row makes: else it would test what it did not build.
        // And `cmake` never comes without them, as with other words it could set a project up.
        let is_cmake = program == Program::Named("cmake");
        let whole = match &then {
            Some(step) => is_cmake && row.words == cmake::words(cmake::build_of(step)?),
            None => !is_cmake,
        };
        whole.then_some(())?;
        Some(Self {
            text,
            file: row.file.into(),
            program,
            words: row.words,
            then,
            tests: match row.tests {
                None => None,
                Some(tests) => Some(tool(&tests)?),
            },
            one: row.one,
            own: match row.own {
                None => None,
                Some(own) => Some(own_command(&own)?),
            },
            builds: row.builds.map(Builds::ByCargo),
            below: row.below,
        })
    }
}

/// The program that runs after a row's, as `then` or `tests_in` says it: `None` if they say what oso would not run.
#[expect(
    clippy::option_option,
    reason = "a row with no second program is no fault, one whose does not read is"
)]
fn after(then: Option<&str>, tests_in: Option<&str>) -> Option<Option<Step>> {
    match (then, tests_in) {
        (None, None) => Some(None),
        (Some(CTEST), None) => Some(Some(cmake::tests_in(cmake::BUILD))),
        (None, Some(build)) if cmake::is_build(build) => Some(Some(cmake::tests_in(build))),
        _ => None,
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
        TestTool::Xcodebuild => vec!["xcodebuild"],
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
        TestTool::Dune => vec!["dune"],
        TestTool::Alcotest(name) => vec!["alcotest", name],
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
        ["xcodebuild"] => TestTool::Xcodebuild,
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
        ["dune"] => TestTool::Dune,
        ["alcotest", name] => TestTool::Alcotest(own(name)),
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
