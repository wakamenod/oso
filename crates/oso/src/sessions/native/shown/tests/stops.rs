//! Where a reply's emphasis closes: after the stops a word ends with, in English and in
//! Japanese, and not where a `*` goes on.
//!
//! Must not depend on: rows, the syntax threads or the theme.

use super::{shown, stays};

#[test]
fn emphasis_closes_after_the_stops_a_word_ends_with() {
    // As a reply wrote them: the third closed after a comma.
    assert_eq!(
        shown(concat!(
            "1. **Ask the Account Holder** to create a \"Developer ID Application\" certificate.\n",
            "2. **Have the Account Holder give you access:** they can allow an Admin to use ",
            "**cloud-managed Developer ID certificates**. You'd then be able to sign from Xcode.\n",
            "3. **If you're on another team as its Account Holder,** for example your own ",
            "personal membership, switch to that team in Xcode and create it there."
        )),
        concat!(
            "1. Ask the Account Holder to create a \"Developer ID Application\" certificate.\n",
            "2. Have the Account Holder give you access: they can allow an Admin to use ",
            "cloud-managed Developer ID certificates. You'd then be able to sign from Xcode.\n",
            "3. If you're on another team as its Account Holder, for example your own ",
            "personal membership, switch to that team in Xcode and create it there.\n"
        )
    );
    assert_eq!(
        shown("**a, b,** c **d;** e *f,* g *h;* i"),
        "a, b, c d; e f, g h; i\n"
    );
    assert_eq!(shown("**C++** and **C#**, **F#.**"), "C++ and C#, F#.\n");
    // An apostrophe inside, or before the close.
    assert_eq!(
        shown("**you're,** **you’re,** **users'** a **users’** b"),
        "you're, you’re, users' a users’ b\n"
    );
    // In Japanese, with no space around the marks.
    assert_eq!(
        shown("**太字**、「**強調**」、これは**「強調」**です。**強調。**の**一、**二"),
        "太字、「強調」、これは「強調」です。強調。の一、二\n"
    );
    // A comma or a semicolon before a `*` that goes on, or that no `*` opened, stays.
    stays(&[
        "Allow(*,*) and [a,*b] and (*a,*b)",
        "p;*q and x;* y, int *p; *q = 1;",
        "a+*b c#*d",
    ]);
}
