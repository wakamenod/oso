//! What a page was refused (ADR 0206, "Browsing", B4d): an address of a scheme no frame loads,
//! a certificate error, a permission, a new tab, a chooser, a new window (B4e) or an address
//! not checked for Brave (B4f), or what a lent page tried just after its agent's act (B6c),
//! said in the echo area once for each page
//! and each kind until the page loads again, so that a page that asks over and over says it
//! once.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.

use oso_browser::{PageId, PopupRefused, Refusal};

use super::super::App;

/// The most refusals kept to say once.
const MOST_KEPT: usize = 64;

impl App {
    /// `page` was refused `refusal`: the echo area says so, the first time since its last load.
    pub(super) fn page_refused(&mut self, page: PageId, refusal: &Refusal) {
        if *refusal == Refusal::Certificate {
            self.page_certificate_refused(page);
        }
        let said = refused_line(refusal);
        let seen =
            (self.browser.refused.iter()).any(|(refused, kind)| *refused == page && *kind == said);
        if seen {
            return;
        }
        if self.browser.refused.len() >= MOST_KEPT {
            self.browser.refused.remove(0);
        }
        self.browser.refused.push((page, said.clone()));
        self.editor.echo(said);
        self.request_redraw();
    }
}

/// What the echo area says of `refusal`.
fn refused_line(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Scheme(scheme) if scheme.is_empty() => {
            "The page tried to open an address of another kind: refused".into()
        }
        Refusal::Scheme(scheme) => format!("The page tried to open a {scheme}: address: refused"),
        Refusal::Certificate => "The page's certificate was refused".into(),
        Refusal::Permission(kind) => format!("The page asked for {kind}: refused"),
        Refusal::NewTab => "The page tried to open a new tab: refused".into(),
        Refusal::FileChooser => "The page asked for a folder or a file to save to: refused".into(),
        Refusal::Popup(PopupRefused::NoGesture) => {
            "The page tried to open a window without a click: refused".into()
        }
        Refusal::Popup(PopupRefused::TooMany) => "The page's further windows are refused".into(),
        Refusal::Popup(PopupRefused::Busy) => {
            "The page tried to open a window while another opens: refused".into()
        }
        Refusal::Unchecked => "This address cannot be checked for Brave: refused here".into(),
        Refusal::Guarded(what) => {
            format!("The lent page tried to open {what} just after the agent's act: refused")
        }
        Refusal::FilePage(what) => format!("The file page tried to open {what}: refused"),
    }
}

#[cfg(test)]
mod tests {
    use oso_browser::{PopupRefused, Refusal};

    use super::refused_line;

    #[test]
    fn a_refused_window_says_why() {
        assert_eq!(
            refused_line(&Refusal::Popup(PopupRefused::NoGesture)),
            "The page tried to open a window without a click: refused"
        );
        assert_eq!(
            refused_line(&Refusal::Popup(PopupRefused::TooMany)),
            "The page's further windows are refused"
        );
    }

    #[test]
    fn each_refusal_is_said_plainly() {
        assert_eq!(
            refused_line(&Refusal::Scheme("mailto".into())),
            "The page tried to open a mailto: address: refused"
        );
        assert_eq!(
            refused_line(&Refusal::Scheme(String::new())),
            "The page tried to open an address of another kind: refused"
        );
        assert_eq!(
            refused_line(&Refusal::Permission("the camera")),
            "The page asked for the camera: refused"
        );
        assert_eq!(
            refused_line(&Refusal::Unchecked),
            "This address cannot be checked for Brave: refused here"
        );
        assert_eq!(
            refused_line(&Refusal::Guarded("a download")),
            "The lent page tried to open a download just after the agent's act: refused"
        );
        assert_eq!(
            refused_line(&Refusal::FilePage("a site")),
            "The file page tried to open a site: refused"
        );
    }
}
