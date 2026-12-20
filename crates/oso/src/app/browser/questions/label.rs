//! What a page's question says (ADR 0206, B4e): its label, with where a site is in it, which
//! shows whole or not at all (ADR 0315, as amended), and its float's chip.
//!
//! Must not depend on: the app or CEF; it puts words together.

use super::super::names::host_of;
use super::super::sites::{Label, Room};

/// What oso says as it answers no for the person, as the question of `who`, such as
/// `Page example.com`, would not show its site whole: the answer first, as a narrow row cuts the
/// end, then `who` if `room` holds it whole.
pub(super) fn no_room(who: &str, room: Room) -> String {
    const ANSWERED: &str = "Answered no to ";
    let who = if room.shows(ANSWERED, who, true) {
        who
    } else {
        "a page"
    };
    format!("{ANSWERED}{who}: this window is too small to show its site")
}

/// How a dialog's label starts: the site of the frame at `origin` says, and, when it is not
/// the page's own, the page's too.
pub(super) fn says(origin: &str, page_host: &str) -> Label {
    let label = Label::default();
    match host_of(origin) {
        Some(frame) if frame != page_host => (label.say("An embedded page at ").site(&frame))
            .say(" on ")
            .site(page_host)
            .say(" says: "),
        _ => label.say("Page ").site(page_host).say(" says: "),
    }
}

/// Who asks, as a float's chip names them (ADR 0315): the page at `page_host`, or the frame at
/// `origin` in it when that is another site's.
pub(super) fn source(origin: &str, page_host: &str) -> String {
    match host_of(origin) {
        Some(frame) if frame != page_host => format!("Page {frame} in {page_host}"),
        _ => format!("Page {page_host}"),
    }
}

/// The question before the page at `page_host` is left, or reloaded if `reload`; `n` or `C-g`
/// stays (ADR 0313).
pub(super) fn leave(reload: bool, page_host: &str) -> Label {
    let verb = if reload { "Reload " } else { "Leave " };
    (Label::default().say(verb).site(page_host)).say("? Changes you made may not be saved.")
}

/// `asker`, and that what it is sent is not encrypted, if `plain`: both show, or neither.
fn named(asker: &str, plain: bool) -> String {
    let warning = if plain { " (not encrypted)" } else { "" };
    format!("{asker}{warning}")
}

/// The prompt for `asker`'s user name, a proxy's if `proxy`, with the `realm` it gave.
pub(super) fn user_name(proxy: bool, asker: &str, plain: bool, realm: &str) -> Label {
    let who = if proxy { "The proxy " } else { "Page " };
    let label = (Label::default().say(who))
        .site(&named(asker, plain))
        .say(" asks for a user name");
    if realm.is_empty() {
        label.say(": ")
    } else {
        label.say(" (").say(realm).say("): ")
    }
}

/// The prompt for the password `asker` asks for.
pub(super) fn password(asker: &str, plain: bool) -> Label {
    (Label::default()
        .say("Password for ")
        .site(&named(asker, plain)))
    .say(": ")
}

/// The question before the file at `path` goes to `page_host`: both show, or neither.
pub(super) fn upload(path: &str, page_host: &str) -> Label {
    (Label::default()
        .say("Upload ")
        .site(&format!("{path} to {page_host}")))
    .say("?")
}

/// The prompt for the file to upload to `page_host`, a list's, which has no chip.
pub(super) fn choose(page_host: &str) -> Label {
    (Label::default().say("Upload to ").site(page_host)).say(": ")
}

/// The question whether to choose another file for `page_host`.
pub(super) fn another(page_host: &str) -> Label {
    let label = Label::default().say("Choose another file to upload to ");
    label.site(page_host).say("?")
}

/// What oso says when the chooser of `page_host` ended with no file.
pub(super) fn no_file(page_host: &str) -> Label {
    Label::default()
        .say("No file was given to ")
        .site(page_host)
}

#[cfg(test)]
mod tests {
    use super::super::super::sites::{Label, Room};
    use super::{another, choose, leave, no_file, no_room};
    use super::{password, says, source, upload, user_name};

    /// The words `label` says are sites.
    fn sites(label: &Label) -> Vec<&str> {
        (label.sites.iter())
            .map(|site| &label.text[site.clone()])
            .collect()
    }

    #[test]
    fn a_dialog_s_chip_names_its_frame_s_site_when_it_is_another_s() {
        assert_eq!(
            source("https://bank.example/x", "bank.example"),
            "Page bank.example"
        );
        assert_eq!(
            source("https://ads.example/", "bank.example"),
            "Page ads.example in bank.example"
        );
        assert_eq!(source("", "bank.example"), "Page bank.example");
    }

    #[test]
    fn a_question_before_leaving_names_the_page_s_host() {
        let left = leave(false, "example.com");
        assert_eq!(
            left.text,
            "Leave example.com? Changes you made may not be saved."
        );
        assert_eq!(sites(&left), ["example.com"]);
        assert_eq!(
            leave(true, "the page").text,
            "Reload the page? Changes you made may not be saved."
        );
    }

    #[test]
    fn a_dialog_names_the_frame_that_asks() {
        let own = says("https://bank.example/x", "bank.example");
        assert_eq!(own.text, "Page bank.example says: ");
        assert_eq!(sites(&own), ["bank.example"]);
        let embedded = says("https://ads.example/", "bank.example");
        assert_eq!(
            embedded.text,
            "An embedded page at ads.example on bank.example says: "
        );
        assert_eq!(sites(&embedded), ["ads.example", "bank.example"]);
        assert_eq!(says("", "bank.example").text, "Page bank.example says: ");
    }

    #[test]
    fn the_notice_says_the_answer_first_and_names_the_site_only_where_it_fits_whole() {
        let who = "Page bank.example";
        let whole = "Answered no to Page bank.example:";
        let row = |columns| Room {
            columns,
            wraps: false,
        };
        for cells in [0, 24, whole.len() - 1] {
            let said = no_room(who, row(cells));
            assert!(said.starts_with("Answered no to a page: "), "{said}");
        }
        for cells in [whole.len(), 200] {
            let said = no_room(who, row(cells));
            assert!(said.starts_with(whole), "{said}");
        }
    }

    #[test]
    fn a_sign_in_keeps_its_site_and_its_warning_together() {
        let name = user_name(false, "bank.example", true, "staff");
        assert_eq!(
            name.text,
            "Page bank.example (not encrypted) asks for a user name (staff): "
        );
        assert_eq!(sites(&name), ["bank.example (not encrypted)"]);
        let proxy = user_name(true, "proxy.example", false, "");
        assert_eq!(proxy.text, "The proxy proxy.example asks for a user name: ");
        let secret = password("bank.example", false);
        assert_eq!(secret.text, "Password for bank.example: ");
        assert_eq!(sites(&secret), ["bank.example"]);
    }

    #[test]
    fn an_upload_s_question_keeps_the_file_and_the_site_together() {
        let question = upload("/tmp/a.txt", "bank.example");
        assert_eq!(question.text, "Upload /tmp/a.txt to bank.example?");
        assert_eq!(sites(&question), ["/tmp/a.txt to bank.example"]);
        let file = choose("bank.example");
        assert_eq!(file.text, "Upload to bank.example: ");
        assert_eq!(sites(&file), ["bank.example"]);
        let more = another("bank.example");
        assert_eq!(more.text, "Choose another file to upload to bank.example?");
        assert_eq!(sites(&more), ["bank.example"]);
    }

    #[test]
    fn a_chooser_that_ends_with_no_file_names_its_site_whole_or_not_at_all() {
        let said = no_file("bank.example");
        let whole = "No file was given to bank.example";
        assert_eq!(said.text, whole);
        let row = |columns| Room {
            columns,
            wraps: false,
        };
        assert_eq!(said.fitted(row(whole.len())), whole);
        let cut = said.fitted(row(whole.len() - 1));
        assert_eq!(cut, "No file was given to …");
    }
}
