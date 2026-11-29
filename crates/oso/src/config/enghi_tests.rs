//! The tests of `[enghi]` in [`parse`](super::parse): the address, curl, the time limit and the
//! tidy, and what is said of a bad entry (ADR 0191).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use std::path::PathBuf;
use std::time::Duration;

use super::enghi::Enghi;
use super::tests::{Fixture, messages};

fn absolute() -> &'static str {
    if cfg!(windows) {
        "C:/bin/curl.exe"
    } else {
        "/opt/bin/curl"
    }
}

#[test]
fn nothing_set_is_not_set_up() {
    let f = Fixture::new();
    for text in ["", "[enghi]\n"] {
        let loaded = f.parse(text);
        assert_eq!(messages(&loaded), Vec::<String>::new());
        let enghi = &loaded.settings.enghi;
        assert_eq!(enghi, &Enghi::default());
        assert_eq!(enghi.port(), None);
        assert_eq!(enghi.timeout(), Duration::from_secs(10));
        assert!(enghi.tidy());
        assert_eq!(enghi.tidy_model(), "haiku");
    }
}

#[test]
fn the_url_takes_only_the_loopback_address_and_a_port() {
    let f = Fixture::new();
    for (url, port) in [
        ("http://127.0.0.1:7777", 7777),
        ("http://127.0.0.1:7777/", 7777),
        ("http://127.0.0.1:1", 1),
        ("http://127.0.0.1:65535", 65535),
    ] {
        let loaded = f.parse(&format!("[enghi]\nurl = \"{url}\"\n"));
        assert_eq!(messages(&loaded), Vec::<String>::new(), "{url}");
        assert_eq!(
            loaded.settings.enghi.port().map(crate::loopback::Port::get),
            Some(port),
            "{url}"
        );
    }
}

#[test]
fn any_other_url_is_refused_with_its_line() {
    let f = Fixture::new();
    for url in [
        "http://localhost:7777",
        "http://[::1]:7777",
        "https://127.0.0.1:7777",
        "HTTP://127.0.0.1:7777",
        "http://127.0.0.1",
        "http://127.0.0.1:",
        "http://127.0.0.1/",
        "http://127.0.0.1:0",
        "http://127.0.0.1:65536",
        "http://127.0.0.1:077",
        "http://127.0.0.1:+77",
        "http://127.0.0.1:7777/gtd",
        "http://127.0.0.1:7777//",
        "http://127.0.0.1:7777?x=1",
        "http://127.0.0.1:7777#x",
        "http://user@127.0.0.1:7777",
        "http://127.0.0.2:7777",
        "http://127.1:7777",
        "http://0x7f.0.0.1:7777",
        "http://127.0.0.1:7777 ",
        " http://127.0.0.1:7777",
        "http://127.0.0.1:99999999999999999999",
        "",
    ] {
        let loaded = f.parse(&format!("[enghi]\n\nurl = \"{url}\"\n"));
        let messages = messages(&loaded);
        assert_eq!(messages.len(), 1, "{url}: {messages:?}");
        assert!(
            messages[0].starts_with("3:7: [enghi] url takes only http://127.0.0.1:PORT"),
            "{url}: {}",
            messages[0]
        );
        assert_eq!(loaded.settings.enghi.port(), None, "{url}");
    }
    let loaded = f.parse("[enghi]\nurl = 7777\n");
    assert!(messages(&loaded)[0].contains("not a number"));
}

#[test]
fn each_entry_is_taken_as_written() {
    let f = Fixture::new();
    let text = format!(
        "[enghi]\nurl = \"http://127.0.0.1:8080\"\ncurl = \"{}\"\ntimeout = 30\n\
         tidy = false\ntidy_model = \"claude-haiku-5-5\"\n",
        absolute()
    );
    let loaded = f.parse(&text);
    assert_eq!(messages(&loaded), Vec::<String>::new());
    let enghi = &loaded.settings.enghi;
    assert_eq!(enghi.port().map(crate::loopback::Port::get), Some(8080));
    assert_eq!(enghi.curl(), PathBuf::from(absolute()));
    assert_eq!(enghi.timeout(), Duration::from_secs(30));
    assert!(!enghi.tidy());
    assert_eq!(enghi.tidy_model(), "claude-haiku-5-5");
}

#[test]
fn a_bad_entry_is_said_and_left_out() {
    let f = Fixture::new();
    for (entry, said) in [
        ("curl = \"curl\"", "[enghi] curl takes an absolute path"),
        ("curl = 1", "takes the absolute path of curl, not a number"),
        (
            "timeout = 0",
            "[enghi] timeout takes a whole number of seconds from 1 to 60",
        ),
        ("timeout = 61", "from 1 to 60"),
        ("timeout = 1.5", "from 1 to 60"),
        (
            "tidy = \"no\"",
            "[enghi] tidy takes true or false, not a string",
        ),
        (
            "tidy_model = \"\"",
            "[enghi] tidy_model takes a model's name",
        ),
        (
            "tidy_model = \"haiku --x\"",
            "[enghi] tidy_model takes a model's name",
        ),
        ("tidy_model = 1", "[enghi] tidy_model takes a model's name"),
        ("token = \"x\"", "unknown name \"token\" in [enghi]"),
    ] {
        let loaded = f.parse(&format!("[enghi]\n{entry}\n"));
        let messages = messages(&loaded);
        assert_eq!(messages.len(), 1, "{entry}: {messages:?}");
        assert!(messages[0].contains(said), "{entry}: {}", messages[0]);
        assert_eq!(loaded.settings.enghi, Enghi::default(), "{entry}");
    }
    let loaded = f.parse("enghi = 1\n");
    assert!(messages(&loaded)[0].contains("[enghi] must be a table"));
}
