//! Tests of the reader: the pieces as each dialect writes them, and what they cost.
//!
//! Must not depend on: the clock.

use proptest::prelude::*;

use super::*;

/// The pieces of `text`, each as its text and what it is, without its signs.
fn pieces(text: &str) -> Vec<(&str, Token)> {
    all(text)
        .into_iter()
        .filter(|(_, token)| *token != Token::Punctuation)
        .collect()
}

fn all(text: &str) -> Vec<(&str, Token)> {
    let mut state = State::default();
    let (mut start, mut pieces) = (0, Vec::new());
    for line in text.split_inclusive('\n') {
        state.read(line, |range, token| {
            pieces.push((&text[start + range.start..start + range.end], token));
        });
        start += line.len();
    }
    pieces
}

/// The definitions of `text`: what each makes, its name, and its text.
fn definitions(text: &str) -> Vec<(Defines, &str, &str)> {
    let (mut state, mut open) = (State::default(), None);
    let (mut start, mut found) = (0, Vec::new());
    for line in text.split_inclusive('\n') {
        state.read_definitions(
            (start, line),
            &mut open,
            |_, _| {},
            |ended| found.push(ended),
        );
        start += line.len();
    }
    found.extend(open.and_then(Definition::listed));
    found
        .into_iter()
        .map(|found| (found.defines, &text[found.name], &text[found.range]))
        .collect()
}

/// What `word` is in `text`, where it is first a piece.
fn is(text: &str, word: &str) -> Token {
    pieces(text)
        .into_iter()
        .find_map(|(piece, token)| (piece == word).then_some(token))
        .unwrap_or_else(|| panic!("{word} in {:?}", pieces(text)))
}

#[test]
fn a_query_is_read_word_by_word() {
    use Token::*;
    assert_eq!(
        pieces("SELECT u.id, count(*), 1.5e3 -- all\nFROM users u WHERE x IS NULL;"),
        [
            ("SELECT", Keyword),
            ("u", Name),
            ("id", Member),
            ("count", Function),
            ("1.5e3", Number),
            ("-- all", Comment),
            ("FROM", Keyword),
            ("users", Table),
            ("u", Name),
            ("WHERE", Keyword),
            ("x", Name),
            ("IS", Keyword),
            ("NULL", Constant),
            (";", Terminator),
        ]
    );
}

#[test]
fn names_after_a_table_s_word_are_tables_and_calls_are_functions() {
    assert_eq!(is("select * from a join b on 1", "b"), Token::Table);
    assert_eq!(is("INSERT INTO t (a) VALUES (1)", "t"), Token::Table);
    assert_eq!(is("UPDATE \"T x\" SET a = 1", "\"T x\""), Token::Table);
    assert_eq!(is("SELECT \"T x\"", "\"T x\""), Token::QuotedName);
    assert_eq!(is("SELECT * FROM series(1, 2)", "series"), Token::Function);
    assert_eq!(is("SELECT left(a, 1)", "left"), Token::Function);
    assert_eq!(is("a left join b", "left"), Token::Keyword);
    assert_eq!(is("SELECT s.f(1)", "f"), Token::Function);
    assert_eq!(is("COPY t (a) FROM stdin", "t"), Token::Table);
}

#[test]
fn of_a_table_s_whole_name_the_last_part_is_the_table() {
    for text in [
        "FROM s.t a",
        "JOIN public.t",
        "INTO d.s.t (a)",
        "FROM \"s\".t",
        "UPDATE s.\"t\"",
    ] {
        let pieces = all(text);
        let tables: Vec<_> = pieces
            .iter()
            .filter(|(_, token)| *token == Token::Table)
            .collect();
        assert_eq!(tables.len(), 1, "{text}: {pieces:?}");
        assert!(tables[0].0.contains('t'), "{text}: {pieces:?}");
    }
    assert_eq!(is("SELECT * FROM s.t WHERE t.b", "b"), Token::Member);
    assert_eq!(is("SELECT * FROM s.f(1), u", "f"), Token::Function);
}

#[test]
fn every_name_in_a_from_s_list_is_a_table_and_none_past_it() {
    let tables = |text| -> Vec<String> {
        (all(text).into_iter())
            .filter(|(_, token)| *token == Token::Table)
            .map(|(piece, _)| piece.to_owned())
            .collect()
    };
    for (text, named) in [
        ("SELECT * FROM a, b;", &["a", "b"][..]),
        (
            "SELECT * FROM a x, s.b AS y, \"c\", date d, e",
            &["a", "b", "\"c\"", "date", "e"],
        ),
        ("SELECT * FROM a, f(1), LATERAL g(2)", &["a"]),
        ("SELECT a, b FROM c ORDER BY d, e", &["c"]),
        ("SELECT (SELECT 1 FROM a), b, c", &["a"]),
        (
            "SELECT * FROM a JOIN b ON a.x = b.x WHERE y IN (z, w)",
            &["a", "b"],
        ),
        ("INSERT INTO a (b, c) VALUES (d, e)", &["a"]),
        ("UPDATE a SET b = 1, c = 2", &["a"]),
        ("SELECT 1 FROM a; b, c", &["a"]),
    ] {
        assert_eq!(tables(text), named, "{text}");
    }
}

#[test]
fn strings_end_where_their_dialects_agree_or_where_the_guess_says() {
    for (text, string) in [
        ("'a''b' c", "'a''b'"),
        // MySQL's escape, and PostgreSQL's string that ends in a `\`.
        (r"'it\'s' c", r"'it\'s'"),
        (r"'C:\' c", r"'C:\'"),
        (r"E'a\' b' c", r"E'a\' b'"),
        ("x'1F' c", "x'1F'"),
        (r"'\\' c", r"'\\'"),
        ("'é\\", "'é\\"),
        (r"e'\", r"e'\"),
    ] {
        assert_eq!(all(text)[0], (string, Token::String), "{text}");
    }
    // Over lines, each line its own piece.
    assert_eq!(
        pieces("'a;\r\nb' c"),
        [
            ("'a;", Token::String),
            ("b'", Token::String),
            ("c", Token::Name)
        ]
    );
}

#[test]
fn comments_end_at_the_first_closing_and_a_hash_is_mysql_s() {
    assert_eq!(
        pieces("/* a /* b */ c # d"),
        [
            ("/* a /* b */", Token::Comment),
            ("c", Token::Name),
            ("# d", Token::Comment)
        ]
    );
    for sign in ["#>", "#-", "##", "#="] {
        let text = format!("a {sign} b");
        assert_eq!(is(&text, "b"), Token::Name, "{text}");
    }
    assert_eq!(all("/*/ a")[0], ("/*/ a", Token::Comment));
}

#[test]
fn code_in_a_dollar_quote_is_code_until_its_tag() {
    let text = "DO $f$ BEGIN x := '$$'; y := 'open $f$; SELECT 1";
    assert_eq!(is(text, "$f$"), Token::DollarQuote);
    assert_eq!(is(text, "'$$'"), Token::String);
    assert_eq!(is(text, "'open "), Token::String);
    assert_eq!(pieces(text).last(), Some(&("1", Token::Number)));
    // The tag ends a comment too, and an escape does not hide it.
    assert_eq!(is("$$ -- a $$ select", "select"), Token::Keyword);
    assert_eq!(is("$$ /* a $$ select", "select"), Token::Keyword);
    assert_eq!(is(r"$$ e'\$$ select", "select"), Token::Keyword);
    assert_eq!(is("SELECT $1", "$1"), Token::Parameter);
    let (longest, longer) = ("a".repeat(MAX_TAG - 2), "a".repeat(MAX_TAG - 1));
    let opens = |tag: &str| all(&format!("${tag}$ x"))[0].1 == Token::DollarQuote;
    assert!(opens(&longest));
    assert!(!opens(&longer));
}

#[test]
fn a_statement_ends_outside_brackets_tags_and_blocks() {
    let ends = |text: &str| {
        pieces(text)
            .iter()
            .filter(|(_, token)| *token == Token::Terminator)
            .count()
    };
    assert_eq!(ends("SELECT 1; SELECT ';'; -- ;"), 2);
    assert_eq!(ends("DO $$ BEGIN a; b; END $$;"), 1);
    assert_eq!(ends("BEGIN; SELECT 1; END;"), 3, "a transaction");
    let trigger = "CREATE TRIGGER t AFTER INSERT ON a FOR EACH ROW BEGIN\n\
                   IF x THEN SET y = CASE WHEN 1 THEN 2 END; END IF;\n\
                   CASE z WHEN 1 THEN DELETE FROM b; END CASE;\nEND;\nSELECT 1;";
    assert_eq!(ends(trigger), 2);
    let mysql = "DELIMITER //\nCREATE PROCEDURE p() BEGIN a; END//\nDELIMITER ;\nSELECT 1;";
    assert_eq!(ends(mysql), 2);
    assert_eq!(is(mysql, "DELIMITER //"), Token::Directive);
    assert_eq!(
        ends("DELIMITER $$\nCREATE EVENT e DO x; END$$\nSELECT 1$$"),
        2
    );
    assert_eq!(is("SELECT delimiter FROM t", "delimiter"), Token::Name);
}

#[test]
fn definitions_have_their_names_and_run_to_their_ends() {
    use Defines::*;
    assert_eq!(
        definitions(
            "-- a\nCREATE TABLE IF NOT EXISTS s.users (id int);\n\
             CREATE OR REPLACE VIEW v AS SELECT 1;\n\
             CREATE UNIQUE INDEX i ON users (id);CREATE INDEX ON users (id);\n\
             CREATE SCHEMA x;\nGRANT CREATE ON SCHEMA x TO y;\n\
             CREATE TYPE \"Mood\" AS ENUM ('a');\n\
             CREATE TEMP TABLE date (a int) -- end\n"
        ),
        [
            (
                Table,
                "s.users",
                "CREATE TABLE IF NOT EXISTS s.users (id int);"
            ),
            (View, "v", "CREATE OR REPLACE VIEW v AS SELECT 1;"),
            (Index, "i", "CREATE UNIQUE INDEX i ON users (id);"),
            (Index, "", "CREATE INDEX ON users (id);"),
            (Type, "\"Mood\"", "CREATE TYPE \"Mood\" AS ENUM ('a');"),
            (Table, "date", "CREATE TEMP TABLE date (a int)"),
        ]
    );
}

#[test]
fn a_definition_in_a_body_is_not_one_of_the_text_s() {
    let text = "CREATE FUNCTION f() RETURNS void AS $$\nBEGIN\n  CREATE TEMP TABLE t (a int);\n\
                  CREATE VIEW v AS SELECT 1;\nEND $$ LANGUAGE plpgsql;";
    assert_eq!(definitions(text), [(Defines::Routine, "f", text)]);
    assert_eq!(is(text, "t"), Token::DefinitionName);
    let text = "CREATE TRIGGER t AFTER INSERT ON a BEGIN\n  DELETE FROM b;\nEND;";
    assert_eq!(definitions(text), [(Defines::Trigger, "t", text)]);
}

#[test]
fn copy_s_data_is_no_code() {
    let text = "COPY t (a) FROM stdin;\n1\tit's\nSELECT;\n\\.\nSELECT 'a';";
    assert_eq!(is(text, "1\tit's"), Token::Data);
    assert_eq!(is(text, "SELECT;"), Token::Data);
    assert_eq!(is(text, "'a'"), Token::String);
    assert_eq!(is("COPY t FROM 'f';\nSELECT 1;", "SELECT"), Token::Keyword);
}

/// The state is of one size, so a line costs what its own length does, whatever came before it
/// (ADR 0348).
#[test]
fn the_state_is_small_whatever_the_text() {
    assert!(size_of::<State>() <= 128, "{}", size_of::<State>());
}

/// Lines of a megabyte that start something at each byte or word. Not timed: a search to the
/// line's end from each of them would be 10^11 steps and more, and the test would not end.
#[test]
fn a_line_costs_its_length() {
    const LEN: usize = 1024 * 1024;
    for open in ["", "$$ ", "$a$ ", "/* ", "'", "\"", "COPY t FROM stdin "] {
        for unit in [
            "$",
            "$a",
            "$a$",
            "'",
            "''",
            "\\'",
            "\"",
            "`",
            "/",
            "/*",
            "*/",
            "#",
            "-",
            ".",
            "a.",
            "(",
            ";",
            ":",
            "@",
            "a ",
            "é",
            " ",
            "end ",
            "begin ",
            "case ",
            "create ",
            "create table ",
            "from ",
            "copy ",
            "delimiter ",
        ] {
            let line = format!("{open}{}", unit.repeat(LEN / unit.len()));
            let mut state = State::default();
            let mut read = 0;
            state.read(&line, |piece, _| {
                assert!(read <= piece.start, "{open:?} {unit:?}");
                read = piece.end;
            });
            assert!(read <= line.len(), "{open:?} {unit:?}");
        }
    }
}

proptest! {
    /// Any text: pieces ascend, lie apart and at characters, and cover all but blanks.
    #[test]
    fn pieces_cover_the_text(
        parts in prop::collection::vec(
            prop::sample::select(vec![
                "'", "\"", "`", "\\", "$", "$$", "$a$", "/*", "*/", "--", "#", ";", ".", "(", "é",
                "\n", " ", "e'", "begin", "end", "case", "create", "table", "function", "t",
                "delimiter //\n", "//", "copy", "stdin", "\\.\n", ":", "@", "1", "　",
            ]),
            0..40,
        ),
    ) {
        let text: String = parts.concat();
        let (mut state, mut start) = (State::default(), 0);
        for line in text.split_inclusive('\n') {
            let mut end = 0;
            state.read(line, |range, _| {
                assert!(range.start < range.end);
                assert!(line[end..range.start].bytes().all(|byte| byte.is_ascii_whitespace()));
                assert!(line.is_char_boundary(range.end));
                end = range.end;
            });
            prop_assert!(line[end..].bytes().all(|byte| byte.is_ascii_whitespace()), "{:?}", line);
            start += line.len();
        }
        prop_assert_eq!(start, text.len());
    }
}
