//! Tests of the changed copy, on texts alone.
//!
//! Must not depend on: a compiler, or files.

use super::*;

/// The copy of `text`, whose previews are the parts between `«` and `»`, those of a type as `«O|`.
fn copy(text: &str) -> (String, String, Vec<Result<(), &'static str>>) {
    let (mut plain, mut previews) = (String::new(), Vec::new());
    for (at, part) in text.split('«').enumerate() {
        if at == 0 {
            plain.push_str(part);
            continue;
        }
        let (preview, rest) = part.split_once('»').unwrap();
        let (provider, preview) = match preview.split_once('|') {
            Some((name, preview)) if !name.contains(['#', ' ']) => (Some(name), preview),
            _ => (None, preview),
        };
        let start = plain.len();
        plain.push_str(preview);
        previews.push(Preview {
            range: start..plain.len(),
            provider,
        });
        plain.push_str(rest);
    }
    let (out, told) = drawn(&plain, "ab1", &previews);
    assert_eq!(
        out.matches('\n').count(),
        plain.matches('\n').count(),
        "{out}"
    );
    (plain, out, told)
}

/// The line each word stands on stays.
fn keeps_lines(plain: &str, out: &str, words: &[&str]) {
    let line = |text: &str, word: &str| text.lines().position(|line| line.contains(word));
    for word in words {
        assert!(line(plain, word).is_some(), "{word}");
        assert_eq!(line(plain, word), line(out, word), "{word}: {out}");
    }
}

#[test]
fn a_preview_becomes_a_function_on_its_lines() {
    let text = "import SwiftUI\n#if os(macOS)\n«#Preview(\n  \"A, (b\",\n  traits: .portrait\n) {\n  let n = 1\n  Card(n)\n}»\n#endif\nstruct After {}\n«#Preview { Two() }»\n";
    let (plain, out, told) = copy(text);
    assert_eq!(told, [Ok(()), Ok(())]);
    keeps_lines(
        &plain,
        &out,
        &["Card(n)", "let n", "#endif", "After", "Two()"],
    );
    assert!(!out.contains("#Preview"));
    assert!(
        out.contains("@_cdecl(\"oso_preview_ab1_0\")")
            && out.contains("@_cdecl(\"oso_preview_ab1_1\")")
    );
}

#[test]
fn previewables_become_properties() {
    let text = "«#Preview {\n  // first\n  @Previewable @State var on = true\n  @Previewable @State var all: [Int] = [\n    1,\n  ]\n  @Previewable\n  @State var sum =\n    1 + 2\n  Card(on: $on)\n}»\n";
    let (plain, out, told) = copy(text);
    assert_eq!(told, [Ok(())]);
    keeps_lines(&plain, &out, &["var on", "1 + 2", "Card(on"]);
    let (properties, body) = out.split_once("var body: some View").unwrap();
    assert!(
        properties.contains("var on") && properties.contains("1 + 2"),
        "{out}"
    );
    assert!(!out.contains("@Previewable") && body.contains("Card(on: $on)"));
    // Chained lines belong to it.
    let (_, out, _) =
        copy("«#Preview {\n  @Previewable @State var m = Model()\n    .with(1)\n  Card(m)\n}»");
    assert!(
        out.split_once("var body").unwrap().0.contains(".with(1)"),
        "{out}"
    );
    let (_, out, _) = copy("«#Preview { @Previewable @State var a = 1; Card(a) }»");
    assert!(
        out.split_once("var body").unwrap().1.contains("Card(a)"),
        "{out}"
    );
    let (_, _, told) =
        copy("«#Preview {\n  let x = 1\n  @Previewable @State var a = x\n  Card(a)\n}»");
    assert_eq!(told, [Err(LATE)]);
}

#[test]
fn strings_and_comments_hide_brackets() {
    for body in [
        r#"Text("} \(names["a}"] ?? "{") \" }")"#,
        r##"Text(#"} " \(x) \#(y["}"]) "#)"##,
        "Text(\"\"\"\n  } \" \n  \"\"\")",
        "Card() // }\n",
        "/* } /* } */ } */ Card()",
        "Text(\"名前}\")",
    ] {
        let (_, out, told) = copy(&format!("«#Preview(\"a)\") {{ {body} }}»"));
        assert_eq!(told, [Ok(())], "{body}");
        assert!(out.contains(body), "{out}");
    }
}

#[test]
fn only_known_traits_are_drawn() {
    let told = |arguments: &str| {
        copy(&format!("«#Preview({arguments}) {{ Card() }}»"))
            .2
            .remove(0)
    };
    for known in [
        "",
        "\"A\"",
        "\"A\",",
        "traits: .portrait",
        "\"A\", traits: .sizeThatFitsLayout, .landscapeLeft",
    ] {
        assert_eq!(told(known), Ok(()), "{known}");
    }
    for unknown in [
        "traits: .modifier(Data())",
        "traits: .sampleData",
        "traits: Mine.x",
        "\"A\", traits: .portrait, .sampleData",
    ] {
        assert_eq!(told(unknown), Err(TRAITS), "{unknown}");
    }
    assert_eq!(told("\"A\", arguments: [1, 2]"), Err(ARGUMENTS));
    assert_eq!(told("\"A\", body: make"), Err(UNREAD));
    let (_, out, _) = copy("«#Preview(traits: .fixedLayout(width: 200, height: 100)) { Card() }»");
    assert!(
        out.contains("AnyView(__OsoPreview().frame(width: 200, height: 100))"),
        "{out}"
    );
}

#[test]
fn what_is_not_read_stays() {
    for text in [
        "#Preview",
        "#Preview {",
        "#Preview(\"a) { Card() }",
        "#Preview { Card( } )",
        "#Preview { a } { b }",
    ] {
        let (plain, out, told) = copy(&format!("let a = 1\n«{text}»\nlet b = 2\n"));
        assert_eq!((out, told), (plain, vec![Err(UNREAD)]), "{text}");
    }
}

#[test]
fn a_provider_keeps_its_type() {
    let (plain, out, told) = copy(
        "#if canImport(X)\n«O|struct O: PreviewProvider {\n  static var previews: some View { Card() }\n}»\n#endif\n",
    );
    assert_eq!(told, [Ok(())]);
    keeps_lines(&plain, &out, &["struct O", "static var", "#endif"]);
    assert!(out.contains("AnyView(O.previews)"));
    let (plain, out, told) = copy("@available(macOS 99, *)\n«O|struct O: PreviewProvider {}»\n");
    assert_eq!((out, told), (plain, vec![Err(AVAILABLE)]));
}

#[test]
fn the_other_files_lose_their_previews_and_no_line() {
    let text = "a\n#Preview {\n  x\n}\nb\n#Preview { y }\nc\n";
    let second = text.rfind('#').unwrap();
    let out = blanked(text, &[2..18, second..second + 14]);
    assert_eq!(out, "a\n\n\n\nb\n\nc\n");
}

/// Whatever is typed, each byte of the file outside the previews stays, and nothing panics.
#[test]
fn every_length_of_a_preview_is_read_or_left() {
    let whole = "#Preview(\"名 \\(a[\"x\"])\", traits: .fixedLayout(width: 1, height: 2)) { /* { */\n @Previewable @State var a = [1]\n #\"\\#(a)\"# }";
    for (end, _) in whole.char_indices().chain([(whole.len(), ' ')]) {
        let typed = &whole[..end];
        let text = format!("é{typed}é");
        let (out, told) = drawn(
            &text,
            "ab1",
            &[Preview {
                range: 2..2 + end,
                provider: None,
            }],
        );
        assert!(out.starts_with('é') && out.ends_with('é'));
        assert_eq!(told[0].is_ok(), end == whole.len(), "{typed}");
    }
}

#[test]
fn the_program_looks_for_the_functions_by_their_name() {
    assert!(PROGRAM.contains(&format!("hasPrefix(\"{FUNCTION}\")")));
}

#[test]
fn deeply_nested_strings_are_left() {
    let nested = |levels: usize| {
        let (open, close) = ("\"\\(".repeat(levels), ")\"".repeat(levels));
        copy(&format!("«#Preview {{ Text({open}1{close}) }}»"))
            .2
            .remove(0)
    };
    assert_eq!(nested(MAX_NESTED), Ok(()));
    assert_eq!(nested(MAX_NESTED + 1), Err(UNREAD));
    assert_eq!(nested(100_000), Err(UNREAD));
    // One that never closes, too.
    let (_, _, told) = copy(&format!("«#Preview {{ {}»", "\"\\(".repeat(100_000)));
    assert_eq!(told, [Err(UNREAD)]);
}

/// Each is walked a few times and not its length times: that would take minutes.
#[test]
fn long_runs_take_time_by_their_length() {
    const LONG: usize = 1_000_000;
    let from = std::time::Instant::now();
    for run in [
        "\n".repeat(LONG),
        "// c\n".repeat(LONG / 5),
        "/**/\n".repeat(LONG / 5),
    ] {
        let (_, out, told) = copy(&format!(
            "«#Preview {{\n@Previewable @State var m = Model()\n{run}.with(1)\nCard(m)\n}}»"
        ));
        assert_eq!(told, [Ok(())]);
        assert!(out.split_once("var body").unwrap().0.contains(".with(1)"));
    }
    for body in ["#".repeat(LONG), format!("Text({})", "#".repeat(LONG))] {
        copy(&format!("«#Preview {{ {body} }}»"));
    }
    assert!(
        from.elapsed() < std::time::Duration::from_secs(30),
        "{:?}",
        from.elapsed()
    );
}
