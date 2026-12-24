use simpleharness_ui::words::named::{Name, names_in, word_at, written};
use simpleharness_ui::words::path_that_fits;

fn paths(text: &str) -> Vec<String> {
  names_in(text).into_iter().map(|name| name.path).collect()
}

/// With where they stand.
fn shown(text: &str) -> Vec<&str> {
  names_in(text).into_iter().map(|name| &text[name.at]).collect()
}

/// The caret is where the bar stands.
fn typed(text: &str) -> Option<(String, String)> {
  let caret = text.find('|').unwrap();
  let text = text.replacen('|', "", 1);
  word_at(&text, caret).map(|word| (word.letters, text[word.at].to_owned()))
}

fn word(letters: &str, whole: &str) -> Option<(String, String)> {
  Some((letters.to_owned(), whole.to_owned()))
}

#[test]
fn names_are_what_looks_like_a_path_behind_the_sign() {
  for (text, names) in [
    ("@src/import/csv.rs", &["@src/import/csv.rs"][..]),
    ("Does @csv.rs keep it?", &["@csv.rs"]),
    ("Read @src/, then @README.md.", &["@src/", "@README.md"]),
    ("(see @src/a.rs)", &["@src/a.rs"]),
    ("[@src/a.rs] {@b.rs}", &["@src/a.rs", "@b.rs"]),
    ("@app/(auth)/[id]/page.tsx, please", &["@app/(auth)/[id]/page.tsx"]),
    ("Is it @src/a.rs? Or @b.rs!", &["@src/a.rs", "@b.rs"]),
    ("line\n@src/a.rs\nline", &["@src/a.rs"]),
    (r"@E:\shared\a.csv", &[r"@E:\shared\a.csv"]),
    ("@.gitignore and @./LICENSE", &["@.gitignore", "@./LICENSE"]),
    ("@src/a.rs:10 only", &["@src/a.rs"]),
    ("@src/a.rs's tests", &["@src/a.rs"]),
    ("@\"two words.csv\", @\"notes\"", &["@\"two words.csv\"", "@\"notes\""]),
    ("@@types/node/index.d.ts", &["@@types/node/index.d.ts"]),
    ("@zürich/fähre.csv @🚢/plan.md", &["@zürich/fähre.csv", "@🚢/plan.md"]),
  ] {
    assert_eq!(shown(text), names, "{text}");
  }
  let name = Name {
    at: 5..20,
    path: "two words.csv".to_owned(),
  };
  assert_eq!(names_in("Read @\"two words.csv\"")[0].path, name.path);
  assert_eq!(paths("@\"a b.csv\" @c.csv"), ["a b.csv", "c.csv"]);
}

#[test]
fn names_are_not_people_addresses_and_code() {
  for text in [
    "@anna",
    "Ask @anna, or @tom.",
    "anna@ferry.example",
    "mail anna@ferry.example/box",
    "x@src/a.rs",
    "@ src/a.rs",
    "@",
    "@@",
    "@...",
    "@v1.2",
    "@media (width: 10px)",
    "`@src/a.rs`",
    "@\"\" and @\" \"",
    "@\"two\nwords.csv\"",
    "@http://ferry.example/a.rs",
  ] {
    assert_eq!(shown(text), [""; 0], "{text}");
  }
}

#[test]
fn names_that_are_being_typed_go_as_far_as_the_word_does() {
  for (text, found) in [
    ("@|", word("", "@")),
    ("Does @csv|", word("csv", "@csv")),
    ("(@csv|)", word("csv", "@csv")),
    ("@imp|ort/csv.rs keeps", word("import/csv.rs", "@import/csv.rs")),
    ("@|import", word("import", "@import")),
    ("Look at @cs|.", word("cs", "@cs")),
    ("Look at @csv.|", word("csv.", "@csv.")),
    ("@a.rs @b|", word("b", "@b")),
    ("@\"two wo|", word("two wo", "@\"two wo")),
    ("@\"two| words.csv\" and", word("two words.csv", "@\"two words.csv\"")),
    ("@\"two| and \"three\"", word("two", "@\"two")),
    ("@\"|", word("", "@\"")),
    ("@|\"two words.csv\"", word("two words.csv", "@\"two words.csv\"")),
    ("line\n@\"open\n@csv|", word("csv", "@csv")),
    ("@@typ|", word("@typ", "@@typ")),
    ("|@csv", None),
    ("@csv |", None),
    ("@csv\n|", None),
    ("anna@fe|", None),
    ("a |b", None),
    ("@src)|", None),
    ("@\"two words.csv\"|", None),
    ("@\"two words.csv\" a|", None),
  ] {
    assert_eq!(typed(text), found, "{text}");
  }
  assert_eq!(word_at("@ü", 2), None, "in the middle of a letter");
}

#[test]
fn names_are_written_so_that_they_are_found_again() {
  for (path, is_folder, text) in [
    ("src/import/csv.rs", false, "@src/import/csv.rs"),
    ("src/import", true, "@src/import/"),
    ("src", true, "@src/"),
    ("README.md", false, "@README.md"),
    ("LICENSE", false, "@./LICENSE"),
    ("two words.csv", false, "@\"two words.csv\""),
    ("two words", true, "@\"two words/\""),
    (r"E:\shared\a.csv", false, r"@E:\shared\a.csv"),
    (r"E:\shared", true, r"@E:\shared\"),
    (r"\\nas\share\a b.csv", false, "@\"\\\\nas\\share\\a b.csv\""),
    ("it's.txt", false, "@\"it's.txt\""),
    ("src/a).rs", false, "@\"src/a).rs\""),
    ("src/(a)/[b].rs", false, "@src/(a)/[b].rs"),
    ("src/a.rs.", false, "@\"src/a.rs.\""),
    ("@types/a@b.ts", false, "@@types/a@b.ts"),
    ("zürich/fähre 🚢.csv", false, "@\"zürich/fähre 🚢.csv\""),
    ("a\u{a0}b.csv", false, "@\"a\u{a0}b.csv\""),
  ] {
    assert_eq!(written(path, is_folder), text);
    let around = format!("Look at {text} and (at {text}).");
    assert_eq!(shown(&around), [text; 2], "{around}");
  }
}

#[test]
fn names_lose_the_middle_of_their_folder() {
  let within = |most: usize| {
    path_that_fits(r"E:\shared\winter\2026\checked", move |short| {
      short.chars().count() <= most
    })
  };
  assert_eq!(within(40), r"E:\shared\winter\2026\checked");
  assert_eq!(within(25), r"E:\…\winter\2026\checked");
  assert_eq!(within(12), r"E:\…\checked");
  assert_eq!(within(6), "…ecked");
  assert_eq!(within(0), "…");
}
