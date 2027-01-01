//! What the line that a person typed to debug a program asks for (ADR 0371): a program's file, or what `cargo run`,
//! `go run`, their tests, `python`, `uv run` or `poetry run` would run; and which adapter it needs.
//!
//! Must not depend on: the editor's state, the disk or a process.

use std::path::{Path, PathBuf};

use super::cargo::CargoRun;
use super::go::GoRun;
use super::look::Kind;
use super::place::Place;
use super::program::Named;
use super::python::PythonRun;
use super::tool::ToolRun;

/// How a line names a program.
pub(super) enum Line {
    /// As a file that is there, or that the person's own build makes.
    Program,
    Cargo(CargoRun),
    /// With the place that Go puts it in, and its path there.
    Go(GoRun, Place, PathBuf),
    /// Which nothing builds.
    Python(PythonRun),
    /// Whose environment a tool makes ready first, with its Python once the tool said it.
    Tool(ToolRun, Option<PathBuf>),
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
        if let Some(run) = ToolRun::of(line)? {
            return Ok((None, Self::Tool(run, None)));
        }
        if let Some(run) = PythonRun::of(line)? {
            return Ok((Some(run.named()), Self::Python(run)));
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
            Self::Tool(of, _) => &of.run.below,
        }
    }

    /// What a look at the disk is to know of it.
    pub(super) fn kind(&self) -> Kind {
        match self {
            Self::Program => Kind::Program,
            Self::Cargo(_) => Kind::Cargo,
            Self::Go(_, place, _) => Kind::Go(place.path().to_owned()),
            Self::Python(run) => Kind::Python(run.clone(), None),
            Self::Tool(of, python) => Kind::Python(of.run.clone(), python.clone()),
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
        assert!(matches!(line.kind(), Kind::Python(_, None)));
        // A tool is asked for its Python first.
        let (named, line) = of("cd tools && uv run main.py").unwrap();
        assert!(named.is_none() && matches!(line, Line::Tool(_, None)));
        assert_eq!(line.below(), "tools");
        let (named, line) = of("cargo run").unwrap();
        assert!(named.is_none() && matches!(line.kind(), Kind::Cargo));
        let (named, line) = of("target/debug/shop").unwrap();
        assert!(named.is_some() && matches!(line.kind(), Kind::Program));
        for wrong in [
            "python -c pass",
            "go run -exec=x .",
            "cd .. && python a.py",
            "uv run serve",
        ] {
            assert!(of(wrong).is_err(), "{wrong}");
        }
    }
}
