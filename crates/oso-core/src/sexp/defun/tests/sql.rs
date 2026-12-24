//! Tests of motion by SQL's statements that create something, which end at their `;` (ADR 0348).
//!
//! Must not depend on: `window` or `word`.

use super::*;

#[test]
fn a_create_ends_past_the_line_of_its_semicolon() {
    let end = |case| go(Table::Sql, case, END, 1);
    // Not at one in brackets, a string, a name or a comment.
    assert_eq!(
        end(
            "create table t (\n  |a text default ';', -- ;\n\n  \"b;\" int /* ; */\n); -- t\nselect 1;\n"
        ),
        "create table t (\n  a text default ';', -- ;\n\n  \"b;\" int /* ; */\n); -- t\n|select 1;\n"
    );
    // With none, at the text's end.
    assert_eq!(
        end("|CREATE VIEW v AS\nSELECT 1"),
        "CREATE VIEW v AS\nSELECT 1|"
    );
}

#[test]
fn a_body_between_dollar_tags_ends_nothing() {
    let end = |case| go(Table::Sql, case, END, 1);
    assert_eq!(
        end("CREATE FUNCTION f() AS $$\n|BEGIN;\n  a;\nEND;\n$$ LANGUAGE sql;\nx;\n"),
        "CREATE FUNCTION f() AS $$\nBEGIN;\n  a;\nEND;\n$$ LANGUAGE sql;\n|x;\n"
    );
    // Another tag inside closes nothing, nor does a parameter.
    assert_eq!(
        end("CREATE FUNCTION f() AS $a$\n|x $$ ; $$ $1; $b$a$;\nx;\n"),
        "CREATE FUNCTION f() AS $a$\nx $$ ; $$ $1; $b$a$;\n|x;\n"
    );
}
