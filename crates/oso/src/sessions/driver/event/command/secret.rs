//! Whether a command's text may hold a secret, so that it is withheld whole (ADR 0352, section 4a).
//!
//! Must not depend on: files, threads or the UI; a plain function over a text.
//!
//! - **It misses some:** a secret under a plain name or typed as a bare word is given. It keeps secrets from
//!   spreading by oso's hand, and is no boundary.
//! - In doubt it withholds. `$NAME` alone is a name, and is given.

use std::borrow::Cow;
use std::path::Path;

use oso_core::buffer::Buffer;
use regex::RegexBuilder;

/// The longest text judged; a longer one is taken to hold a secret.
const MAX_JUDGED: usize = 256 << 10;
/// The most memory a pattern compiles to.
const LIMIT: usize = 1 << 20;

/// What a secret's name has in it. `tokens` counts something, as in `max_tokens`.
macro_rules! name {
    () => {
        r"(?:token(?:(?-u:[a-rt-z0-9_.-])(?-u:[\w.-])*)?|(?:secret|passw(?:or)?d|passphrase|credential|(?:api|access|private)[_-]?key)(?-u:[\w.-])*)"
    };
}
/// How a value starts that stands in the text itself: not `$NAME`, nor what a command would print.
macro_rules! value {
    () => {
        r#"["']?[^\s"'$`]"#
    };
}

/// A pattern over the text in lower case, and what a text it matches has at least one of: it is compiled
/// only for a text that does.
struct Rule {
    hints: &'static [&'static str],
    pattern: &'static str,
}

const NAMES: &[&str] = &[
    "token",
    "secret",
    "passw",
    "passphrase",
    "credential",
    "key",
];

const RULES: [Rule; 8] = [
    // An assignment, an option with `=`, a header or a field.
    Rule {
        hints: NAMES,
        pattern: concat!(name!(), r#"["']?\s*[:=]\s*"#, value!()),
    },
    // An option and its value as two words.
    Rule {
        hints: NAMES,
        pattern: concat!(r"(?:^|\s)-(?-u:[\w.-])*", name!(), r#"\s+["']?[^\s"'$`-]"#),
    },
    Rule {
        // With its scheme before it, or alone.
        hints: &["authorization"],
        pattern: r#"authorization["']?\s*[:=]\s*["']?(?:(?-u:[\w-])+\s+["']?[^\s"'$`]|[^\s"'$`]+(?:["']|$))"#,
    },
    Rule {
        hints: &["bearer"],
        pattern: concat!(r"(?-u:\b)bearer\s+", value!()),
    },
    // An address with a password in it.
    Rule {
        hints: &["://"],
        pattern: r"://[^\s/:@]*:[^\s/@$][^\s/@]*@",
    },
    // The shapes of known keys.
    Rule {
        hints: &[
            "sk-",
            "gh",
            "github_pat_",
            "glpat-",
            "xox",
            "akia",
            "asia",
            "aiza",
            "ya29.",
            "npm_",
            "eyj",
        ],
        pattern: concat!(
            r"(?-u:\b(?:sk-[\w-]{16}|gh[pousr]_[a-z0-9]{20}|github_pat_\w{20}|glpat-[\w-]{16}",
            r"|xox[a-z]-[\w-]{10}|a(?:kia|sia)[0-9a-z]{16}|aiza[\w-]{30}|ya29\.[\w-]{20}|npm_[a-z0-9]{30}",
            r"|eyj[\w-]{10}[\w-]*\.eyj[\w-]{10}))"
        ),
    },
    Rule {
        hints: &["private key"],
        pattern: r"-----(?:begin|end) [a-z ]*private key",
    },
    // A here-document, and no here-string.
    Rule {
        hints: &["<<"],
        pattern: r#"(?:^|[^<])<<-?[ \t]*["'\\]?[a-z_]"#,
    },
];

impl Rule {
    /// Whether it matches `text`, in lower case. One that does not compile, which a test rules out, does.
    fn finds(&self, text: &str) -> bool {
        self.hints.iter().any(|hint| text.contains(hint))
            && (RegexBuilder::new(self.pattern).size_limit(LIMIT).build())
                .map_or(true, |pattern| pattern.is_match(text))
    }
}

/// Whether `command`, whole, may hold a secret.
pub fn may_hold_secret(command: &str) -> bool {
    if command.len() > MAX_JUDGED {
        return true;
    }
    let lower = command.to_ascii_lowercase();
    RULES.iter().any(|rule| rule.finds(&lower)) || names_a_secret_file(command)
}

/// Whether `output`, what a command wrote, may hold a secret. The files it names are no secret, and `<<`
/// is no here-document there.
pub fn output_may_hold_secret(output: &str) -> bool {
    if output.len() > MAX_JUDGED {
        return true;
    }
    let lower = output.to_ascii_lowercase();
    (RULES.iter())
        .filter(|rule| rule.hints != ["<<"])
        .any(|rule| rule.finds(&lower))
}

/// What JavaScript calls the environment: words that end as the name of a file that may hold secrets
/// does, and are common in commands and code (ADR 0385).
const ENVIRONMENTS: [&str; 2] = ["process.env", "import.meta.env"];

/// `text`, a command or code and never a path, with each word that is exactly one of [`ENVIRONMENTS`]
/// spelled so that it names no file. A word it is only a part of stays: `my-process.env`, `a/process.env`,
/// `x"process.env"`.
pub fn without_environments(text: &str) -> Cow<'_, str> {
    // One name at a time: a look for both at each place would read the rest again and again.
    let mut text = Cow::Borrowed(text);
    for name in ENVIRONMENTS {
        if text.contains(name) {
            text = Cow::Owned(without(&text, name));
        }
    }
    text
}

/// `text` with each word that is exactly `name` spelled with `_` for its dots.
fn without(text: &str, name: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut read = 0;
    for (at, _) in text.match_indices(name) {
        let end = at + name.len();
        out.push_str(&text[read..at]);
        if starts_a_word(&text[..at]) && ends_a_word(&text[end..]) {
            out.push_str(&name.replace('.', "_"));
        } else {
            out.push_str(name);
        }
        read = end;
    }
    out.push_str(&text[read..]);
    out
}

const QUOTES: [char; 3] = ['"', '\'', '`'];

fn starts_a_word(before: &str) -> bool {
    let before = before.trim_end_matches(QUOTES);
    // Code spreads it, `{ ...process.env }`, and negates it.
    let before = before.strip_suffix("...").unwrap_or(before);
    (before.chars().next_back()).is_none_or(|c| c.is_whitespace() || "([{,;=:!&|<>".contains(c))
}

fn ends_a_word(after: &str) -> bool {
    let after = after.trim_start_matches(QUOTES);
    (after.chars().next()).is_none_or(|c| c.is_whitespace() || ")]},;=:&|<>".contains(c))
}

/// Whether a word of `command` is the name of a file that may hold secrets (ADR 0028).
fn names_a_secret_file(command: &str) -> bool {
    let command = without_environments(command);
    let ends = |c: char| c.is_whitespace() || "\"'`;|&<>(){}=:,@".contains(c);
    (command.split(ends))
        .filter(|word| !word.is_empty())
        .any(|word| Buffer::name_may_hold_secrets(Path::new(word)))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{LIMIT, MAX_JUDGED, RULES, RegexBuilder, may_hold_secret, without_environments};

    #[test]
    fn the_patterns_compile() {
        for rule in RULES {
            let built = RegexBuilder::new(rule.pattern).size_limit(LIMIT).build();
            assert!(built.is_ok(), "{built:?}");
        }
    }

    /// Each value here is made up, and those with a key's shape are put together as the test runs.
    #[test]
    fn a_text_with_a_secret_in_it_is_withheld() {
        let key = |start: &str| format!("curl {start}{}", "a1B2".repeat(12));
        for command in [
            "GITHUB_TOKEN=abc gh pr list",
            "export AWS_SECRET_ACCESS_KEY='abc'",
            "API_KEY=\"abc\" make",
            "db_password=x ./run",
            "tool --password abc",
            "tool --client-secret=abc",
            "tool --api-key \"abc\"",
            "curl -H 'X-Api-Key: abc' h",
            "curl -d '{\"password\": \"abc\"}' h",
            "curl -H 'Authorization: Bearer abc' h",
            "curl -H 'Authorization: Basic abc' h",
            "curl -H \"Authorization: abc\" h",
            "echo bearer abc",
            "psql postgres://me:abc@h/db",
            "git clone https://me:abc@h/r.git",
            "echo '-----BEGIN RSA PRIVATE KEY-----'",
            "cat <<EOF\na\nEOF",
            "cat <<-'EOF'\na\nEOF",
            "cat << \"END\"\na\nEND",
            "cat .env",
            "source ./.env.local && make",
            "docker run --env-file=.env i",
            "openssl x509 -in cert/server.pem",
            "ssh -i ~/.ssh/work h",
            "cp ~/.aws/config .",
        ] {
            assert!(may_hold_secret(command), "{command}");
        }
        for start in [
            "sk-",
            "ghp_",
            "github_pat_",
            "glpat-",
            "xoxb-",
            "AIza",
            "ya29.",
            "npm_",
        ] {
            assert!(may_hold_secret(&key(start)), "{start}");
        }
        assert!(may_hold_secret(&format!("echo AKIA{}", "A1B2".repeat(4))));
        let part = "a1B2".repeat(5);
        assert!(may_hold_secret(&format!("echo eyJ{part}.eyJ{part}.{part}")));
        assert!(may_hold_secret(&"a".repeat(MAX_JUDGED + 1)));
    }

    #[test]
    fn a_text_with_a_name_alone_is_given() {
        for command in [
            "just ci",
            "git commit -m 'Mend the token reader'",
            "echo $GITHUB_TOKEN",
            "TOKEN=$OTHER run",
            "TOKEN=\"$OTHER\" run",
            "TOKEN=$(get token) run",
            "tool --token $TOKEN --quiet",
            "tool --password \"$PW\"",
            "tool --password --quiet",
            "curl -H \"Authorization: Bearer $TOKEN\" h",
            "curl -H 'X-Api-Key: '$KEY h",
            "git clone https://me:$PW@h/r.git",
            "curl http://localhost:8080/a@b",
            "tool --max_tokens=100",
            "grep -rn password src",
            "cat <<< abc",
            "echo $((1 << 2))",
            "cat environment.rs keys.rs",
            "",
        ] {
            assert!(!may_hold_secret(command), "{command}");
        }
    }

    #[test]
    fn what_javascript_calls_the_environment_is_no_file() {
        for command in [
            "grep -rn process.env src",
            "grep -rn \"process.env\" src",
            "rg 'import.meta.env' src",
            "node -e 'console.log(process.env)'",
            "node -e 'f({ ...process.env, A: 1 })'",
            "node -p 'Object.keys(process.env).length'",
        ] {
            assert!(!may_hold_secret(command), "{command}");
        }
        for command in [
            "cat prod.env",
            "grep process.env prod.env",
            "grep -rn process.env src && cat .env",
            "cat config/process.env",
            "cat my-process.env",
            "cat x\"process.env\"",
            "cat process.env.env",
            "cat process.env~",
            "cat app.env",
            "cat Process.env",
        ] {
            assert!(may_hold_secret(command), "{command}");
        }
    }

    proptest! {
        #[test]
        fn a_real_file_beside_the_environment_is_found(
            before in "[a-z (,]{0,12}", between in "[ ;|&]{1,4}", name in "[a-z]{1,8}",
        ) {
            let command = format!("{before} process.env{between}{name}.env");
            prop_assert!(may_hold_secret(&command), "{}", command);
        }

        #[test]
        fn a_text_with_no_environment_stays_as_it_is(text in "[a-z./\"' ]{0,40}") {
            prop_assume!(!text.contains("process.env") && !text.contains("import.meta.env"));
            let read = without_environments(&text).into_owned();
            prop_assert_eq!(read, text);
        }

        #[test]
        fn an_assigned_secret_is_found_wherever_it_stands(
            before in "[a-z ;|&\n]{0,40}", value in "[A-Za-z0-9+/_.-]{1,40}", after in "[a-z ;|&\n]{0,40}",
        ) {
            let command = format!("{before} DEPLOY_TOKEN={value} {after}");
            prop_assert!(may_hold_secret(&command));
        }
    }
}
