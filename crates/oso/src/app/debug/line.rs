//! What the line that a person typed to debug a program asks for (ADR 0371): a program's file, or what `cargo run`,
//! `go run`, their tests or `python` would run; and which adapter it needs.
//!
//! Must not depend on: the editor's state, the disk or a process.

use std::path::{Path, PathBuf};

use super::cargo::CargoRun;
use super::go::GoRun;
use super::look::Kind;
use super::place::Place;
use super::program::Named;
use super::python::PythonRun;

/// How a line names a program.
pub(super) enum Line {
    /// As a file that is there, or that the person's own build makes.
    Program,
    Cargo(CargoRun),
    /// With the place that Go puts it in, and its path there.
    Go(GoRun, Place, PathBuf),
    /// Which nothing builds.
    Python(PythonRun),
}

impl Line {
    /// What `line` asks for, in the project at `root`, for the start `number`; and the program, unless oso has it
    /// built first.
    ///
    /// # Errors
    ///
    /// For a person, if it names nothing that can be debugged.
    pub(super) fn of(
        line: &str,
        root: &Path,
        number: u64,
    ) -> Result<(Option<Named>, Self), String> {
        if let Some(run) = CargoRun::of(line)? {
            return Ok((None, Self::Cargo(run)));
        }
        if let Some(run) = GoRun::of(line)? {
            let state = oso_platform::privacy::state_dir()
                .ok_or("oso has no directory of its own to build in")?;
            let place = Place::of(&state, number);
            let program = place.path().join(run.name(root));
            return Ok((None, Self::Go(run, place, program)));
        }
        if let Some(run) = PythonRun::of(line)? {
            let named = Named {
                program: run.name().to_owned(),
                args: run.args.clone(),
                below: run.below.clone(),
                tests: (run.tests()).map(|_| run.one().unwrap_or_else(|| run.name()).to_owned()),
                package: None,
                called: None,
            };
            return Ok((Some(named), Self::Python(run)));
        }
        Ok((Some(Named::of(line)?), Self::Program))
    }

    /// Where the build and the program run, from the root.
    pub(super) fn below(&self) -> &str {
        match self {
            Self::Program => "",
            Self::Cargo(run) => &run.below,
            Self::Go(run, ..) => &run.below,
            Self::Python(run) => &run.below,
        }
    }

    /// What a look at the disk is to know of it.
    pub(super) fn kind(&self) -> Kind {
        match self {
            Self::Program => Kind::Program,
            Self::Cargo(_) => Kind::Cargo,
            Self::Go(_, place, _) => Kind::Go(place.path().to_owned()),
            Self::Python(run) => Kind::Python(run.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_goes_to_its_own_adapter_and_python_s_program_is_known_at_once() {
        let of = |line: &str| Line::of(line, Path::new("/w/shop"), 1);
        let (named, line) = of("cd tools && python -m shop.cli --port 80").unwrap();
        let named = named.unwrap();
        assert_eq!((&*named.program, &*named.below), ("shop.cli", "tools"));
        assert_eq!(named.args, ["--port", "80"]);
        assert_eq!(line.below(), "tools");
        assert!(matches!(line.kind(), Kind::Python(_)));
        let (named, line) = of("cargo run").unwrap();
        assert!(named.is_none() && matches!(line.kind(), Kind::Cargo));
        let (named, line) = of("target/debug/shop").unwrap();
        assert!(named.is_some() && matches!(line.kind(), Kind::Program));
        for wrong in ["python -c pass", "go run -exec=x .", "cd .. && python a.py"] {
            assert!(of(wrong).is_err(), "{wrong}");
        }
    }
}
