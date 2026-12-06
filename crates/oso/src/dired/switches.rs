//! A listing's `ls` switches (ADR 0134): the text `C-u s` reads and shows, the order oso takes
//! from it, what `s` makes of it, and what the modeline says of it, as dired's.
//!
//! Must not depend on: `app`, `dispatch`, `commands` or the file system. oso runs no `ls`: it
//! honours the switches that order a listing, and accepts those that ask what it already does.
//!
//! - A sort key: none for by name, `-t` by time, newest first, `-S` by size, largest first,
//!   `-X` by extension, `-v` by version; the last given wins, as in `ls`.
//! - `-r` reverses the order in each group, and `--group-directories-first` puts directories
//!   first; without it they mix with the rest.
//! - `-a`, `-B`, `-h` and `-l` change nothing: every dotfile is listed, no backup, sizes are
//!   short and rows long, given or not.
//! - Anything else is not honoured, and the switches are refused whole, so the modeline never
//!   names an order the rows do not have.

/// The switches a listing starts with: the author's `dired-listing-switches`.
pub(crate) const DEFAULT: &str = "-aBhl --group-directories-first";

/// The most characters of switches kept, typed or carried over a restart.
pub(crate) const MAX_CHARS: usize = 200;

/// What the rows are ordered by in each group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Key {
    #[default]
    Name,
    /// The time modified, newest first (`-t`).
    Date,
    /// The size, largest first (`-S`).
    Size,
    /// The extension, after the name's last `.` (`-X`).
    Extension,
    /// Names with their numbers compared as numbers (`-v`).
    Version,
}

/// The order the switches ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Order {
    pub(crate) key: Key,
    /// `-r`: each group's order reversed.
    pub(crate) reverse: bool,
    /// `--group-directories-first`.
    pub(crate) grouped: bool,
}

impl Default for Order {
    fn default() -> Self {
        Self {
            key: Key::Name,
            reverse: false,
            grouped: true,
        }
    }
}

/// The order `switches` ask for, or the switches oso does not honour, each as typed (`-c`,
/// `--sort=size`, `foo`). Empty switches, which ask for nothing, are refused as `""`.
pub(crate) fn parse(switches: &str) -> Result<Order, Vec<String>> {
    if switches.chars().count() > MAX_CHARS {
        return Err(vec![format!("more than {MAX_CHARS} characters")]);
    }
    let mut order = Order {
        grouped: false,
        ..Order::default()
    };
    let mut refused = Vec::new();
    let mut any = false;
    for word in switches.split_whitespace() {
        any = true;
        if word == "--group-directories-first" {
            order.grouped = true;
            continue;
        }
        let Some(letters) = word.strip_prefix('-').filter(|rest| !rest.starts_with('-')) else {
            refused.push(word.to_owned());
            continue;
        };
        for letter in letters.chars() {
            match letter {
                't' => order.key = Key::Date,
                'S' => order.key = Key::Size,
                'X' => order.key = Key::Extension,
                'v' => order.key = Key::Version,
                'r' => order.reverse = true,
                'a' | 'B' | 'h' | 'l' => {}
                other => refused.push(format!("-{other}")),
            }
        }
    }
    if !any {
        refused.push("\"\"".to_owned());
    }
    if refused.is_empty() {
        Ok(order)
    } else {
        Err(refused)
    }
}

/// What the modeline says after `Dired`: `by name` with no sort key, `by date` for `-t`, as
/// dired's regexps say, and else the switches themselves.
pub(crate) fn note(switches: &str, order: Order) -> String {
    match order.key {
        Key::Name => "by name".to_owned(),
        Key::Date => "by date".to_owned(),
        Key::Size | Key::Extension | Key::Version => {
            switches.split_whitespace().collect::<Vec<_>>().join(" ")
        }
    }
}

/// The switches `s` makes of `switches`, as dired's `dired-sort-toggle`: by date, every `t` of
/// the short switches goes; else a `t` is added, after the last short switch when there is no
/// long one, as ` -t` when there is.
pub(crate) fn toggled(switches: &str, order: Order) -> String {
    if order.key == Key::Date {
        let words: Vec<String> = switches
            .split_whitespace()
            .filter_map(|word| {
                if word.starts_with("--") {
                    return Some(word.to_owned());
                }
                let kept: String = word.chars().filter(|c| *c != 't').collect();
                (kept != "-").then_some(kept)
            })
            .collect();
        return words.join(" ");
    }
    let trimmed = switches.trim();
    if trimmed.contains(' ') {
        format!("{trimmed} -t")
    } else {
        format!("{trimmed}t")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_by_name_with_directories_first() {
        assert_eq!(parse(DEFAULT), Ok(Order::default()));
        assert_eq!(note(DEFAULT, Order::default()), "by name");
    }

    #[test]
    fn the_last_sort_key_wins_and_r_reverses() {
        let order = parse("-aBhlSt").unwrap();
        assert_eq!(
            (order.key, order.reverse, order.grouped),
            (Key::Date, false, false)
        );
        let order = parse("-alt -S -r --group-directories-first").unwrap();
        assert_eq!(
            (order.key, order.reverse, order.grouped),
            (Key::Size, true, true)
        );
        assert_eq!(parse("-alX").unwrap().key, Key::Extension);
        assert_eq!(parse("-alv").unwrap().key, Key::Version);
    }

    #[test]
    fn switches_oso_does_not_honour_are_named_and_refuse_the_whole() {
        assert_eq!(
            parse("-alcU --sort=size foo"),
            Err(vec![
                "-c".to_owned(),
                "-U".to_owned(),
                "--sort=size".to_owned(),
                "foo".to_owned()
            ])
        );
        assert_eq!(parse("  "), Err(vec!["\"\"".to_owned()]));
        assert!(parse(&"-l".repeat(MAX_CHARS)).is_err());
    }

    #[test]
    fn the_modeline_says_by_name_by_date_or_the_switches_as_dired_does() {
        let say = |switches: &str| note(switches, parse(switches).unwrap());
        assert_eq!(say("-alr"), "by name");
        assert_eq!(say("-altr"), "by date");
        assert_eq!(say("-alS"), "-alS");
        assert_eq!(
            say("-al   -X  --group-directories-first"),
            "-al -X --group-directories-first"
        );
    }

    #[test]
    fn s_adds_a_t_or_takes_every_t_away_as_dired_sort_toggle_does() {
        let s = |switches: &str| toggled(switches, parse(switches).unwrap());
        assert_eq!(s("-al"), "-alt");
        assert_eq!(s("-alt"), "-al");
        assert_eq!(s("-alS"), "-alSt");
        assert_eq!(s("-altr"), "-alr");
        assert_eq!(s(DEFAULT), "-aBhl --group-directories-first -t");
        assert_eq!(s("-aBhl --group-directories-first -t"), DEFAULT);
    }
}
