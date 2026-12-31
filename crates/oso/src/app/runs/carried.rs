//! What `oso-restart` hands over of runs (ADR 0361, step 8c): the commands that ran for each project, the last one and the
//! last test, which test commands the person saw, so that they do not show again, and which build of CMake's they took.
//!
//! Must not depend on: how the state is written, files or processes.
//!
//! - It goes in memory, never through a file, and ends with oso as before. A run's output, its errors and the test results
//!   stay behind.
//! - A row that does not come back takes its command with it (`offered/carried.rs`).
//! - Nothing runs by this, and the project's trust is looked at as before each start.

use std::collections::HashMap;
use std::path::Path;

use oso_core::editor::CommandsRun;

use super::super::App;
use super::Runs;
use super::offered::{Row, agreed_carried, agreed_to_carry};
use crate::carry::runs::{CarriedCommand, CarriedKind, CarriedRuns};

impl App {
    /// What the state of a restart says of the runs, the project that ran something last first.
    pub(in crate::app) fn runs_to_carry(&self) -> Vec<CarriedRuns> {
        self.runs.to_carry(self.editor.runs_to_carry())
    }

    /// The runs that the instance before handed over.
    pub(in crate::app) fn runs_carried(&mut self, runs: Vec<CarriedRuns>) {
        let commands = self.runs.carried(runs);
        self.editor.carry_runs(commands);
    }
}

impl Runs {
    /// The `commands` that ran, each as it runs, with what is kept of tests.
    fn to_carry(&self, commands: Vec<CommandsRun>) -> Vec<CarriedRuns> {
        let mut agreed: HashMap<&Path, Vec<_>> = HashMap::new();
        for (root, program, own) in &self.testing.agreed {
            let of = agreed_to_carry(program, own.as_ref());
            agreed.entry(root).or_default().extend(of);
        }
        let mut all: Vec<CarriedRuns> = Vec::new();
        for of in commands {
            let command = |text: &String| match self.ran.of(&of.root, text) {
                Some(row) => row.to_carry(),
                None => Some(CarriedCommand {
                    text: text.clone(),
                    kind: CarriedKind::Typed,
                }),
            };
            let carried: Vec<_> = of.commands.iter().map(command).collect();
            all.push(CarriedRuns {
                // The last command, if it goes.
                directory: (of.directory).filter(|_| carried.first().is_some_and(Option::is_some)),
                commands: carried.into_iter().flatten().collect(),
                test: self.testing.last.get(&of.root).and_then(Row::to_carry),
                agreed: agreed.remove(of.root.as_path()).unwrap_or_default(),
                builds: self.testing.builds.to_carry(&of.root),
                root: of.root,
            });
        }
        // Those whose commands are not kept, as they are too long for a row.
        all.extend(agreed.into_iter().map(|(root, agreed)| CarriedRuns {
            root: root.to_path_buf(),
            directory: None,
            commands: Vec::new(),
            test: self.testing.last.get(root).and_then(Row::to_carry),
            agreed,
            builds: self.testing.builds.to_carry(root),
        }));
        all
    }

    /// Takes over what `runs` say of rows and of tests, and gives the commands for the editor.
    fn carried(&mut self, runs: Vec<CarriedRuns>) -> Vec<CommandsRun> {
        let mut all = Vec::new();
        for of in runs {
            let agreed = of.agreed.iter().filter_map(agreed_carried);
            for (program, own) in agreed {
                (self.testing.agreed).insert((of.root.clone(), program, own));
            }
            self.testing.builds.carried(&of.root, of.builds);
            if let Some((_, Some(row))) = of.test.and_then(read) {
                self.testing.last.insert(of.root.clone(), row);
            }
            let read: Vec<_> = of.commands.into_iter().map(read).collect();
            let directory = (of.directory).filter(|_| read.first().is_some_and(Option::is_some));
            let read: Vec<(String, Option<Row>)> = read.into_iter().flatten().collect();
            let commands: Vec<String> = read.iter().map(|(text, _)| text.clone()).collect();
            for (text, row) in &read {
                self.ran.note(&of.root, text, row.as_ref(), &commands);
            }
            all.push(CommandsRun {
                root: of.root,
                directory,
                commands,
            });
        }
        all
    }
}

/// The command handed over as `command`, with its row if it is one; `None` if it must not run.
fn read(command: CarriedCommand) -> Option<(String, Option<Row>)> {
    match command.kind {
        CarriedKind::Typed => Some((command.text, None)),
        CarriedKind::Row(row) => {
            let row = Row::carried(command.text.clone(), *row)?;
            Some((command.text, Some(row)))
        }
        CarriedKind::Unread => None,
    }
}

#[cfg(all(test, unix))]
mod tests;
