//! Tests of SQL's indentation rules (ADR 0348): text as the rules mean it reindents to itself,
//! and so does the same text with its indentation taken away.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::pass::measure;
use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, sql};
use crate::display_map::TabWidth;
use crate::rope::Rope;

/// The answer for every line of `text`, asked in one pass.
fn answers(text: &str) -> Vec<Answer> {
    let rope = Rope::from(text);
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let mut budget = Budget::with_limit(rope.len() + lines.len() * LINE_COST + LINE_LOOKBACK);
    let answers = sql(&rope, Settings::default(), &lines, &mut budget);
    assert!(!budget.is_spent(), "the budget ran out");
    answers
}

/// `text` with each line indented as the rules answer; `flat` takes the indentation away instead.
fn reindent(text: &str, flat: bool) -> String {
    let lines = text.split('\n').zip(answers(text));
    let lines = lines.map(|(line, answer)| match answer {
        Answer::Column(column) if !measure(line, TabWidth::default()).blank => {
            let column = if flat { 0 } else { column };
            format!("{}{}", " ".repeat(column), line.trim_start_matches(' '))
        }
        _ => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Asserts that `text` reindents to itself, and so does it flattened.
#[track_caller]
fn fixed(text: &str) {
    assert_eq!(reindent(text, false), text);
    assert_eq!(reindent(&reindent(text, true), false), text, "flattened");
}

/// The columns of new lines at each `|` of `marked`, which the text holds without them.
fn new_lines(marked: &str) -> Vec<usize> {
    let text = marked.replace('|', "");
    let bars = marked.match_indices('|').enumerate();
    let lines: Vec<_> = bars.map(|(nth, (at, _))| Line::New(at - nth)).collect();
    let rope = Rope::from(text.as_str());
    let answers = sql(&rope, Settings::default(), &lines, &mut Budget::new());
    let column = |answer| match answer {
        Answer::Column(column) => column,
        Answer::Keep => usize::MAX,
    };
    answers.into_iter().map(column).collect()
}

#[test]
fn clauses_go_at_the_statement_and_the_rest_one_level_in() {
    fixed(
        "\
SELECT
    a.id,
    count(*) AS n
FROM events a
LEFT JOIN users u
    ON u.id = a.id
    AND u.live
INNER JOIN t USING (id)
WHERE a.kind = 'x'
    OR a.kind IS NULL
GROUP BY a.id
HAVING count(*) > 1
ORDER BY 1,
    2
LIMIT 5
FOR UPDATE;
SELECT 2;
",
    );
    fixed(
        "\
INSERT INTO t (a, b)
VALUES
    (1, 2),
    (3, 4)
ON CONFLICT (a) DO UPDATE
SET b = 1
RETURNING a;

UPDATE t
SET a = 1,
    b = 2
FROM u
WHERE t.id = u.id;

SELECT 1
UNION ALL
SELECT 2;
",
    );
}

#[test]
fn what_is_no_query_goes_on_one_level_in() {
    fixed("GRANT SELECT,\n    INSERT, UPDATE\n    ON t TO u;\n");
    fixed("ALTER TABLE t\n    ADD COLUMN a int,\n    DROP COLUMN b;\n");
    fixed("CREATE VIEW v AS\nSELECT a\nFROM t;\n");
    fixed("CREATE POLICY p ON t\n    FOR SELECT\n    USING (a);\n");
    fixed(
        "MERGE INTO t\nUSING u\n    ON t.id = u.id\nWHEN MATCHED THEN\n    UPDATE SET a = 1\nWHEN NOT MATCHED THEN\n    INSERT (a) VALUES (1);\n",
    );
}

#[test]
fn a_bracket_that_ends_its_line_takes_its_lines_one_level_in() {
    fixed(
        "\
CREATE TABLE t (
    id int PRIMARY KEY,
    n numeric(10, 2)
        CHECK (n > 0),
    FOREIGN KEY (id)
        REFERENCES u (id)
        ON DELETE CASCADE
);
SELECT a
FROM (
    SELECT b
    FROM c
    WHERE d IN (
        SELECT 1
    )
) x
WHERE (
    a = 1
    AND b = 2
);
",
    );
    // With more after it, its lines line up with that.
    fixed(
        "SELECT a\nFROM t\nWHERE a IN (SELECT b\n            FROM c)\n    AND (a = 1\n         OR b = 2\n        );\n",
    );
    fixed(
        "SELECT f(a,\n         b),\n    sum(x) OVER (PARTITION BY y\n                 ORDER BY z)\nFROM t;\n",
    );
}

#[test]
fn the_queries_of_a_with_start_at_its_column() {
    fixed(
        "\
WITH a AS (
    SELECT 1
),
b AS (
    SELECT 2
)
SELECT *
FROM a, b;
WITH
    a AS (
        SELECT 1
    ),
    b AS (
        SELECT 2
    )
SELECT 1;
",
    );
}

#[test]
fn a_case_takes_its_arms_one_level_in() {
    fixed(
        "\
SELECT
    CASE
        WHEN a THEN 1
        WHEN b
            THEN 2
        ELSE 3
    END AS x,
    y
FROM t;
SELECT CASE a
        WHEN 1 THEN 2
    END,
    b
FROM t;
",
    );
}

#[test]
fn a_dollar_body_is_indented_as_code() {
    fixed(
        "\
CREATE OR REPLACE FUNCTION f(a int)
    RETURNS int
    LANGUAGE plpgsql
    AS $$
DECLARE
    total int := 0;
    r record;
BEGIN
    IF a > 1
        AND a < 5
    THEN
        total := 1;
    ELSIF a = 7 THEN
        NULL;
    ELSE
        RETURN 2;
    END IF;
    FOR r IN
        SELECT id
        FROM t
    LOOP
        CONTINUE WHEN r.id = 1;
        total := total
            + r.id;
    END LOOP;
    WHILE a > 1 LOOP
        a := a - 1;
    END LOOP;
    CASE a
        WHEN 1 THEN
            RETURN 1;
        ELSE
            RETURN 2;
    END CASE;
    BEGIN
        PERFORM g(a)
        FROM t;
    END;
    RETURN QUERY
        SELECT 1
        FROM t;
EXCEPTION
    WHEN others THEN
        RAISE;
END;
$$;

SELECT 1;
",
    );
    fixed("DO $$\nBEGIN\n    a;\nEND\n$$;\n");
}

#[test]
fn a_routine_with_no_tag_has_blocks_and_a_transaction_none() {
    fixed(
        "\
DELIMITER //
CREATE TRIGGER c AFTER INSERT ON t
    FOR EACH ROW
BEGIN
    DECLARE n int;
    IF n = 1 THEN
        SET n = 2;
    ELSEIF n = 2 THEN
        SET n = 3;
    END IF;
    WHILE n > 1 DO
        SET n = n - 1;
    END WHILE;
    l: LOOP
        LEAVE l;
    END LOOP l;
    REPEAT
        SET n = 1;
    UNTIL n = 1
    END REPEAT;
END//
DELIMITER ;
BEGIN;
DROP TABLE IF EXISTS t;
END;
COMMIT;
",
    );
}

#[test]
fn a_line_in_a_string_a_comment_or_copy_s_data_is_kept() {
    let text = "SELECT 'a\n  b\n   ', /* c\n  d\n */ 1;\nCOPY t FROM stdin;\n  1\t2\n\\.\n";
    let kept: Vec<_> = answers(text).iter().map(|a| *a == Answer::Keep).collect();
    assert_eq!(
        kept,
        [false, true, true, true, true, false, true, true, false]
    );
}

#[test]
fn a_new_line_goes_where_the_rules_say() {
    let marked = "SELECT|\n    a,|\n    b|FROM t|\nWHERE a = 1;|\nCREATE TABLE t (|);\n";
    assert_eq!(new_lines(marked), [4, 4, 0, 4, 0, 0]);
    let marked = "DO $$\nBEGIN|\n    IF a THEN|\n        b;|\n    END IF;|\nEND;|\n$$;|\n";
    assert_eq!(new_lines(marked), [4, 8, 8, 4, 0, 0]);
}

/// The rules never overflow or lose count, however deep the text goes.
#[test]
fn past_the_deepest_the_rules_say_nothing() {
    for open in ["(", "CASE ", "DO $$ BEGIN "] {
        let text = format!("SELECT {}\nx;\nSELECT\na;\n", open.repeat(1000));
        assert_eq!(answers(&text).len(), 5);
    }
}
