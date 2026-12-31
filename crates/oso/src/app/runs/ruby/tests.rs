//! Tests of the commands that run Ruby's tests (ADR 0361, step 5). What each does was tried with rspec
//! 3.13, and the minitest, test-unit, rake and bundler of Ruby 4.0, on small projects.
//!
//! Must not depend on: a Ruby installed, or a process.

use std::fs;
use std::path::PathBuf;

use oso_core::editor::NamedTest;

use super::{Not, TestTool, Which, command};

struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[&str]) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let root = base.join(format!("oso-rb-command-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let project = Self(root);
        fs::create_dir_all(&project.0).unwrap();
        for file in files {
            project.write(file, "");
        }
        project
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
    }

    /// The directory below the root, the program and its words, as `a$ rspec spec/a_spec.rb`.
    fn shown(&self, file: &str, which: Which<'_>) -> Result<String, Not> {
        let (found, tool) = command(&self.0, &self.0, &self.0.join(file), which, 5)?;
        let words = format!("{} {}", found.program, found.words.join(" "));
        assert_eq!(tool == TestTool::Rspec, words.contains("rspec"), "{words}");
        let below = found.directory.strip_prefix(&self.0).unwrap();
        Ok(format!("{}$ {}", below.display(), words.trim_end()))
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn test(modules: &[&str], name: &str, call: bool) -> NamedTest {
    NamedTest {
        name: name.to_owned(),
        modules: modules.iter().map(|name| (*name).to_owned()).collect(),
        range: 0..1,
        call,
        arguments: None,
    }
}

#[test]
fn rspec_picks_an_example_by_its_line() {
    let project = Project::new("rspec", &["a/.rspec", "a/spec/a_spec.rb"]);
    let one = test(&["Sum"], "adds", true);
    let all = [one.clone()];
    let shown = |file, which| project.shown(file, which);
    let ok = |words: &str| Ok(words.to_owned());
    let file = "a/spec/a_spec.rb";
    assert_eq!(
        shown(file, Which::One(&one)),
        ok("a$ rspec spec/a_spec.rb:5")
    );
    assert_eq!(
        shown(file, Which::File(&all)),
        ok("a$ rspec spec/a_spec.rb")
    );
    assert_eq!(shown(file, Which::All), ok("a$ rspec"));
    assert_eq!(shown("a/notes.md", Which::All), ok("a$ rspec"));
    assert_eq!(shown(file, Which::File(&[])), Err(Not::Tests));
    let method = test(&["Sum"], "test_a", false);
    assert_eq!(shown(file, Which::One(&method)), Err(Not::Unclear));
    // Loaded through the project's own lock file, which also tells rspec from minitest.
    project.write("a/Gemfile.lock", "    rspec-core (3.13.6)\n");
    assert_eq!(shown(file, Which::All), ok("a$ bundle exec rspec"));
    project.write("a/Gemfile.lock", "    minitest (6.0.0)\n");
    let words = "a$ bundle exec ruby -Ilib -Itest spec/a_spec.rb";
    assert_eq!(shown(file, Which::File(&all)), ok(words));
}

#[test]
fn minitest_picks_a_method_by_its_class_and_another_test_by_a_pattern() {
    let project = Project::new("minitest", &["Rakefile", "test/a_test.rb"]);
    let shown = |test: &NamedTest| project.shown("test/a_test.rb", Which::One(test));
    let ran = |name: &str| Ok(format!("$ ruby -Ilib -Itest test/a_test.rb -n {name}"));
    assert_eq!(
        shown(&test(&["A::B", "C"], "test_a?", false)),
        ran("A::B::C#test_a?")
    );
    let named = test(&["Sum"], "adds  2/1 (now)", true);
    let pattern = r"/^test_(\d+_adds  2/1 \(now\)|adds_2/1_\(now\))$/";
    assert_eq!(shown(&named), ran(pattern));
    for odd in [
        test(&[], "test_a", false),
        test(&["A"], "test a", false),
        test(&["A b"], "test_a", false),
        test(&["A"], "a\nb", true),
    ] {
        assert_eq!(shown(&odd), Err(Not::Unclear), "{odd:?}");
    }
    let all = |project: &Project| project.shown("test/a_test.rb", Which::All);
    assert_eq!(all(&project), Ok("$ rake test".to_owned()));
    fs::remove_file(project.0.join("Rakefile")).unwrap();
    assert!(matches!(all(&project), Err(Not::Said(why)) if why.contains("no Rakefile")));
}

#[test]
fn an_odd_path_or_a_directory_with_no_tests_has_no_command() {
    let project = Project::new("odd", &["Gemfile", "lib/a.rb"]);
    let one = [test(&["A"], "a", true)];
    for file in ["-r/a_spec.rb", "a b/a_spec.rb", "a[1]_test.rb"] {
        assert_eq!(
            project.shown(file, Which::File(&one)),
            Err(Not::Unclear),
            "{file}"
        );
    }
    assert_eq!(project.shown("lib/a.rb", Which::All), Err(Not::Tests));
    let at = |file: &str| super::project(&project.0, &project.0, &project.0.join(file)).is_some();
    assert!(at("lib/a.rb"));
    fs::remove_file(project.0.join("Gemfile")).unwrap();
    assert!(!at("lib/a.rb"));
}
