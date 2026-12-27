//! Commands that open a file by its path, or list a directory named, and write a buffer under a
//! new one (ADR 0087, ADR 0141), and open a recent file (ADR 0148).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys. The host lists directories, loads and saves.

use std::path::{Path, PathBuf};

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::complete::typed_form;
use oso_core::editor::{ListingRequest, SaveRefused};
use oso_core::minibuffer;

/// How many cells of a file's name a question shows, so that its own words always do.
const NAME_CELLS: usize = 40;

/// How many cells of a file's path a question shows, its name's [`NAME_CELLS`] at most among them.
pub(crate) const PATH_CELLS: usize = 64;

/// The commands for files.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "find-file",
        doc: "Visit a file, its path read with completion by segments, from the directory the buffer stands in.\n\nThat is its file's, a listing's, a terminal's or a session's, a git status's root, else the one it was made in. While what is typed names a directory, it is selected, so `RET` lists that directory, as dired does; `C-n` goes to its first name. A file open already shows its buffer, and one that does not exist yet opens empty. A file of 2 GiB or more asks first.",
        args: ArgSpec::File {
            prompt: "Find file:",
            history: "file",
        },
        reach: Reach::Person,
        run: find_file,
        state: None,
    },
    Command {
        name: "recentf-open",
        doc: "Visit a recently visited file, read with completion, the most recent first.\n\nThe current buffer's file comes last, so `RET` opens the one before. A file that is gone is dropped from the list. Files a person visited are kept, at most 100, but none whose name may hold secrets.",
        args: ArgSpec::RecentFile {
            prompt: "Open recent file:",
            history: "recent-file",
        },
        reach: Reach::Person,
        run: recentf_open,
        state: None,
    },
    Command {
        name: "open-large-file",
        doc: "Visit the file a question asked about, of 2 GiB or more, all of it held in memory.\n\nIt is what `y` runs; a file larger than when asked is asked about again.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: open_large_file,
        state: None,
    },
    Command {
        name: "write-file",
        doc: "Write the buffer to a file, its path read with completion, and visit that file.\n\nA file there already asks first. The old file stays as it was.",
        args: ArgSpec::File {
            prompt: "Write file:",
            history: "file",
        },
        reach: Reach::Person,
        run: write_file,
        state: None,
    },
    Command {
        name: "write-file-over",
        doc: "Write the buffer over the file a question asked about, and visit it.\n\nIt is what `y` runs; it writes only if that file is still the one asked about.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: write_file_over,
        state: None,
    },
];

fn find_file(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let answer = ctx.answer().unwrap_or_default();
    // A path that ends in `/` names a directory, which is listed, as Emacs's dired lists it
    // (ADR 0141); one that does not is found to be one by the loader.
    if answer.ends_with('/') {
        ctx.editor.request_listing(ListingRequest::Open {
            directory: PathBuf::from(answer),
            point: None,
        });
        ctx.request_redraw();
        return Ok(());
    }
    visit(ctx, PathBuf::from(answer))
}

/// Asks the host to visit `path`, through the loader's verdict, or asks first about a file a
/// look or a load found to be 2 GiB or more (ADR 0087).
pub(super) fn visit(ctx: &mut Ctx<'_>, path: PathBuf) -> Result<(), CommandError> {
    if let Some(bytes) = ctx.editor.large_file(&path) {
        let name = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let (cut, more) = minibuffer::cut_to(&name, NAME_CELLS);
        let size = oso_core::load::gib(bytes);
        let question = format!("{cut}{more} is {size}, all held in memory; open it?");
        return super::session::ask(ctx, question, "open-large-file", ["open", "keep"]);
    }
    ctx.editor.request_visit(path, oso_core::load::UNASKED);
    ctx.request_redraw();
    Ok(())
}

fn recentf_open(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let answer = ctx.answer().unwrap_or_default();
    let path = ctx
        .editor
        .recent_file_named(answer)
        .map(std::path::Path::to_path_buf)
        .ok_or_else(|| CommandError::new("No such recent file"))?;
    visit_recent(ctx, path)
}

/// Visits the recent file `path` as `C-x C-f` would, except that a file gone from there is
/// dropped from the list rather than opened as a new one (ADR 0148). A file found large asks
/// first, as `C-x C-f` does, and its `y` visits it as any.
pub(super) fn visit_recent(ctx: &mut Ctx<'_>, path: PathBuf) -> Result<(), CommandError> {
    if ctx.editor.large_file(&path).is_some() {
        return visit(ctx, path);
    }
    ctx.editor
        .request_recent_visit(path, oso_core::load::UNASKED);
    ctx.request_redraw();
    Ok(())
}

fn open_large_file(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let Some((path, bytes)) = ctx.editor.take_large() else {
        return Err(CommandError::new("No file was asked about"));
    };
    if !ctx.confirmed() {
        return Ok(());
    }
    ctx.editor
        .request_visit(path, bytes.max(oso_core::load::LARGE));
    ctx.request_redraw();
    Ok(())
}

fn write_file(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let path = PathBuf::from(ctx.answer().unwrap_or_default());
    write(ctx, path, false)
}

fn write_file_over(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let path = ctx
        .editor
        .write_over_asked()
        .map(std::path::Path::to_path_buf)
        .ok_or_else(|| CommandError::new("No file was asked about"))?;
    write(ctx, path, ctx.confirmed())
}

/// Writes the selected buffer to `path`, asking before it writes over a file found there.
fn write(ctx: &mut Ctx<'_>, path: PathBuf, over: bool) -> Result<(), CommandError> {
    super::results::not_an_edited_list(ctx)?;
    match ctx.editor.start_write(path.clone(), over) {
        Ok(edited) => {
            if edited {
                ctx.request_redraw();
            }
            Ok(())
        }
        Err(SaveRefused::Exists) => {
            let question = format!(
                "{} exists; write over it?",
                path_asked(&path, ctx.editor.home())
            );
            super::session::ask(ctx, question, "write-file-over", ["write over", "keep"])
        }
        Err(SaveRefused::Unmodified) => {
            ctx.editor.message(SaveRefused::Unmodified.to_string());
            Ok(())
        }
        Err(refused) => Err(CommandError::failed(refused.to_string())),
    }
}

/// `path` as a question names it: from the home directory as `~/`, its directories cut in their
/// middle to what its name leaves of [`PATH_CELLS`], and its name whole up to [`NAME_CELLS`], past
/// which it is cut in its middle too, so that its end and its extension stay.
fn path_asked(path: &Path, home: Option<&Path>) -> String {
    let shown = typed_form(path, false, home);
    let at = shown.rfind('/').map_or(0, |slash| slash + 1);
    let (directory, name) = shown.split_at(at);
    let name = name_asked(name);
    let room = PATH_CELLS.saturating_sub(minibuffer::cells_of(&name));
    directory_asked(directory, room) + &name
}

/// A file's `name` as a question names it, cut in its middle past [`NAME_CELLS`].
pub(crate) fn name_asked(name: &str) -> String {
    minibuffer::cut_middle(name, NAME_CELLS).map_or_else(|| name.to_owned(), joined)
}

/// A `directory` as a question names it, cut in its middle past `cells`.
pub(crate) fn directory_asked(directory: &str, cells: usize) -> String {
    minibuffer::cut_halves(directory, cells).map_or_else(|| directory.to_owned(), joined)
}

/// The two ends of what was cut in its middle, with what stands for the rest between them.
fn joined((start, end): (&str, &str)) -> String {
    format!("{start}{}{end}", minibuffer::CUT)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use oso_core::minibuffer::cells_of;

    use super::{NAME_CELLS, PATH_CELLS, path_asked};

    fn asked(path: &str) -> String {
        path_asked(Path::new(path), Some(Path::new("/home/me")))
    }

    #[test]
    fn a_path_is_named_with_its_directory_from_home_or_the_root() {
        assert_eq!(asked("/home/me/work/app/Makefile"), "~/work/app/Makefile");
        assert_eq!(asked("/srv/app/Makefile"), "/srv/app/Makefile");
        assert_eq!(asked("/Makefile"), "/Makefile");
        let no_home = path_asked(Path::new("/home/me/a.md"), None);
        assert_eq!(no_home, "/home/me/a.md");
    }

    #[test]
    fn a_long_directory_is_cut_in_its_middle_and_the_name_stays() {
        let long = format!("/home/me/first/{}/last.d/Makefile", "deep/".repeat(30));
        let shown = asked(&long);
        assert_eq!(cells_of(&shown), PATH_CELLS, "{shown}");
        assert!(shown.starts_with("~/first/deep/"), "{shown}");
        assert!(shown.ends_with("/last.d/Makefile"), "{shown}");
        assert_eq!(shown.matches('…').count(), 1, "{shown}");
        // One that just fits is whole.
        let fits = format!("/{}/Makefile", "d".repeat(PATH_CELLS - "//Makefile".len()));
        assert_eq!(asked(&fits), fits);
    }

    #[test]
    fn a_name_of_its_most_cells_is_whole_and_its_directory_still_shows() {
        let name = "n".repeat(NAME_CELLS);
        let long = format!("/srv/{}/last/{name}", "deep/".repeat(30));
        let shown = asked(&long);
        assert!(shown.ends_with(&format!("/last/{name}")), "{shown}");
        assert!(cells_of(&shown) <= PATH_CELLS, "{shown}");
    }

    #[test]
    fn a_name_past_its_cells_is_cut_in_its_middle_so_its_end_still_tells_it() {
        let report = |version: u8| {
            let name = "quarterly-report-of-the-platform-team-final-version";
            asked(&format!("/home/me/work/app/{name}-{version}.md"))
        };
        let shown = report(2);
        assert!(
            shown.starts_with("~/work/app/quarterly-report-of"),
            "{shown}"
        );
        assert!(shown.ends_with("-version-2.md"), "{shown}");
        let name = shown.strip_prefix("~/work/app/").unwrap();
        assert_eq!(cells_of(name), NAME_CELLS, "{shown}");
        // Two names that differ only at the end read apart.
        assert_ne!(shown, report(3));
        // A long directory above it is cut as well, and some of it shows.
        let long = format!("/srv/{}/last/{}.md", "deep/".repeat(30), "n".repeat(60));
        let shown = asked(&long);
        assert_eq!(shown.matches('…').count(), 2, "{shown}");
        assert!(shown.contains("/last/n"), "{shown}");
        assert!(cells_of(&shown) <= PATH_CELLS, "{shown}");
    }

    #[test]
    fn wide_characters_are_cut_whole_and_by_their_cells() {
        let long = format!("/home/me/{}/議事録.md", "資料/".repeat(30));
        let shown = asked(&long);
        assert!(shown.starts_with("~/資料/"), "{shown}");
        assert!(shown.ends_with("/議事録.md"), "{shown}");
        // A wide character that would pass the edge goes whole, at each side of the cut.
        let cells = cells_of(&shown);
        assert!((PATH_CELLS - 2..=PATH_CELLS).contains(&cells), "{shown}");
        let shown = asked(&format!("/srv/{}", "録".repeat(30)));
        let name = shown.strip_prefix("/srv/").unwrap();
        assert!(cells_of(name) <= NAME_CELLS, "{shown}");
        assert!(name.starts_with('録') && name.ends_with('録'), "{shown}");
    }

    #[test]
    fn a_control_character_stays_in_the_text_and_counts_the_cells_it_is_drawn_in() {
        // The prompt draws it escaped, as it draws any label's.
        assert_eq!(asked("/srv/a\nb/c\u{1b}d"), "/srv/a\nb/c\u{1b}d");
        let shown = asked(&format!("/srv/{}/last/c", "\u{1b}".repeat(60)));
        assert!(cells_of(&shown) <= PATH_CELLS, "{shown:?}");
        assert!(shown.ends_with("/last/c"), "{shown:?}");
    }
}
