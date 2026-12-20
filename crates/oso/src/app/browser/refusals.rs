//! What a page was refused (ADR 0206, "Browsing", B4d): an address of a scheme no frame loads,
//! a certificate error, a permission, a new tab, a chooser, a new window (B4e) or an address
//! not checked for Brave (B4f), or what a lent page tried just after its agent's act (B6c),
//! said in the echo area once for each page and each kind until the page loads again, so that
//! a page that asks over and over says it once. The line names the page's site, in ASCII as
//! CEF gives it, but for a page withheld from agents (ADR 0198), and `*Pages*`, which agents
//! never read, notes what each page was refused until it loads again (ADR 0313).
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.

use oso_browser::{PageId, PopupRefused, Refusal};

use super::super::App;
use super::names::host_of;
use super::sites::Label;

/// The most refusals kept to say once.
const MOST_KEPT: usize = 64;

/// What a page was refused since its last load: the echo area's line, said once, and the word
/// `*Pages*` notes it by.
pub(super) struct Refused {
    pub(super) page: PageId,
    said: String,
    pub(super) word: String,
}

impl App {
    /// `page` was refused `refusal`: the echo area says so, naming its site, the first time
    /// since its last load (ADR 0313).
    pub(super) fn page_refused(&mut self, page: PageId, refusal: &Refusal) {
        if *refusal == Refusal::Certificate {
            self.page_certificate_refused(page);
        }
        // A page withheld from agents names no site where they read (ADR 0198), as its buffer
        // does not.
        let host = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|shown| shown.id == Some(page))
                .filter(|shown| !shown.withheld)
                .and_then(|shown| refused_host(shown.carried().0))
        };
        let said = refused_line(host.as_deref(), refusal);
        let seen =
            (self.browser.refused.iter()).any(|kept| kept.page == page && kept.said == said.text);
        if seen {
            return;
        }
        if self.browser.refused.len() >= MOST_KEPT {
            self.browser.refused.remove(0);
        }
        self.browser.refused.push(Refused {
            page,
            said: said.text.clone(),
            word: refused_word(refusal),
        });
        self.editor.echo(self.noticed(&said));
        self.request_redraw();
    }

    /// What `*Pages*` notes `page` was refused since its last load, each once, in the order it
    /// was: `notifications, location`.
    pub(super) fn refused_words(&self, page: PageId) -> Vec<String> {
        let mut words: Vec<String> = Vec::new();
        for kept in (self.browser.refused.iter()).filter(|kept| kept.page == page) {
            if !words.contains(&kept.word) {
                words.push(kept.word.clone());
            }
        }
        words
    }
}

/// The site a refusal names: the host of an `http:` or `https:` address, in ASCII, as CEF
/// gives it; none for another, as `data:`.
pub(super) fn refused_host(address: &str) -> Option<String> {
    let scheme = address.split_once(':')?.0.to_ascii_lowercase();
    matches!(scheme.as_str(), "http" | "https")
        .then(|| host_of(address))
        .flatten()
}

/// What the echo area says of `refusal` on a page at `host`, or a page with none.
fn refused_line(host: Option<&str>, refusal: &Refusal) -> Label {
    let page = host.map_or_else(
        || Label::default().say("The page"),
        |host| Label::default().site(host),
    );
    match refusal {
        Refusal::Scheme(scheme) if scheme.is_empty() => {
            page.say(" tried to open an address of another kind: refused")
        }
        Refusal::Scheme(scheme) => {
            page.say(&format!(" tried to open a {scheme}: address: refused"))
        }
        Refusal::Certificate => page.say("'s certificate was refused"),
        Refusal::Permission(kind) => page.say(&format!(" asked for {kind}: refused")),
        Refusal::NewTab => page.say(" tried to open a new tab: refused"),
        Refusal::FileChooser => page.say(" asked for a folder or a file to save to: refused"),
        Refusal::Popup(PopupRefused::NoGesture) => {
            page.say(" tried to open a window without a click: refused")
        }
        Refusal::Popup(PopupRefused::TooMany) => page.say("'s further windows are refused"),
        Refusal::Popup(PopupRefused::Busy) => {
            page.say(" tried to open a window while another opens: refused")
        }
        Refusal::Unchecked => {
            Label::default().say("This address cannot be checked for Brave: refused here")
        }
        Refusal::Guarded(what) => {
            let lent = Label::default().say("The lent page");
            let lent = match host {
                Some(host) => lent.say(" at ").site(host),
                None => lent,
            };
            lent.say(&format!(
                " tried to open {what} just after the agent's act: refused"
            ))
        }
        Refusal::FilePage(what) => {
            Label::default().say(&format!("The file page tried to open {what}: refused"))
        }
    }
}

/// The word `*Pages*` notes `refusal` by, with no article: `camera`, `location`, `mailto:`.
fn refused_word(refusal: &Refusal) -> String {
    let bare = |what: &str| {
        ["the ", "your ", "a ", "an "]
            .iter()
            .find_map(|article| what.strip_prefix(article))
            .unwrap_or(what)
            .to_owned()
    };
    match refusal {
        Refusal::Scheme(scheme) if scheme.is_empty() => "an address".into(),
        Refusal::Scheme(scheme) => format!("{scheme}:"),
        Refusal::Certificate => "certificate".into(),
        Refusal::Permission(kind) => bare(kind),
        Refusal::NewTab => "new tab".into(),
        Refusal::FileChooser => "file chooser".into(),
        Refusal::Popup(_) => "windows".into(),
        Refusal::Unchecked => "unchecked address".into(),
        Refusal::Guarded(what) | Refusal::FilePage(what) => bare(what),
    }
}

#[cfg(test)]
mod tests {
    use oso_browser::{PopupRefused, Refusal};

    use super::{refused_host, refused_line, refused_word};

    #[test]
    fn a_refused_window_says_why() {
        assert_eq!(
            refused_line(None, &Refusal::Popup(PopupRefused::NoGesture)).text,
            "The page tried to open a window without a click: refused"
        );
        assert_eq!(
            refused_line(None, &Refusal::Popup(PopupRefused::TooMany)).text,
            "The page's further windows are refused"
        );
    }

    #[test]
    fn each_refusal_is_said_plainly() {
        assert_eq!(
            refused_line(None, &Refusal::Scheme("mailto".into())).text,
            "The page tried to open a mailto: address: refused"
        );
        assert_eq!(
            refused_line(None, &Refusal::Scheme(String::new())).text,
            "The page tried to open an address of another kind: refused"
        );
        assert_eq!(
            refused_line(None, &Refusal::Permission("the camera")).text,
            "The page asked for the camera: refused"
        );
        assert_eq!(
            refused_line(None, &Refusal::Unchecked).text,
            "This address cannot be checked for Brave: refused here"
        );
        assert_eq!(
            refused_line(None, &Refusal::Guarded("a download")).text,
            "The lent page tried to open a download just after the agent's act: refused"
        );
        assert_eq!(
            refused_line(None, &Refusal::FilePage("a site")).text,
            "The file page tried to open a site: refused"
        );
    }

    #[test]
    fn a_refusal_names_the_site_in_ascii() {
        let host = Some("example.com");
        assert_eq!(
            refused_line(host, &Refusal::Permission("notifications")).text,
            "example.com asked for notifications: refused"
        );
        assert_eq!(
            refused_line(host, &Refusal::Certificate).text,
            "example.com's certificate was refused"
        );
        assert_eq!(
            refused_line(host, &Refusal::Popup(PopupRefused::TooMany)).text,
            "example.com's further windows are refused"
        );
        assert_eq!(
            refused_line(host, &Refusal::Guarded("a download")).text,
            "The lent page at example.com tried to open a download just after the agent's act: \
             refused"
        );
        // A punycoded host stays as CEF gives it; a page with no site is "the page".
        assert_eq!(
            refused_host("https://xn--r8jz45g.jp/a").as_deref(),
            Some("xn--r8jz45g.jp")
        );
        assert_eq!(
            refused_host("http://user:pw@127.0.0.1:8765/x").as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(refused_host("data:text/html,hi"), None);
        assert_eq!(refused_host("about:blank"), None);
        assert_eq!(refused_host("file:///etc/hosts"), None);
    }

    #[test]
    fn pages_notes_a_refusal_by_a_bare_word() {
        assert_eq!(
            refused_word(&Refusal::Permission("your location")),
            "location"
        );
        assert_eq!(
            refused_word(&Refusal::Permission("notifications")),
            "notifications"
        );
        assert_eq!(refused_word(&Refusal::Permission("the camera")), "camera");
        assert_eq!(refused_word(&Refusal::Scheme("mailto".into())), "mailto:");
        assert_eq!(
            refused_word(&Refusal::Popup(PopupRefused::Busy)),
            refused_word(&Refusal::Popup(PopupRefused::NoGesture))
        );
        assert_eq!(refused_word(&Refusal::Guarded("a download")), "download");
    }
}
