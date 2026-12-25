use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};

use lurq::app::App;
use lurq::app::ctx::Ctx;
use lurq::code::token;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::color::Color;
use lurq::ui::CodeBlock;
use simpleharness_link::approval::{FileChange, Part};
use simpleharness_link::settings::Theme;
use simpleharness_ui::code::{File, Stands};
use simpleharness_ui::diff::{Diff, Shown};
use simpleharness_ui::reply::{Pressed, Reply};
use simpleharness_ui::theme::{self, Shade};

use crate::controls::as_written;
use crate::support::Screen;

const SIZE: (u32, u32) = (900, 1600);

const SHADES: [Shade; 9] = [
  Shade::Text,
  Shade::Soft,
  Shade::Added,
  Shade::Removed,
  Shade::CodeKeyword,
  Shade::CodeString,
  Shade::CodeNumber,
  Shade::CodeFunction,
  Shade::CodeType,
];

const PLACE_OF_A_BLOCK: char = '\u{fffc}';

struct Inks {
  letters: Vec<(char, Shade)>,
  places: Vec<(f32, f32)>,
}

impl Inks {
  #[track_caller]
  fn of(screen: &mut Screen) -> Self {
    let theme = if screen.is_light() { Theme::Light } else { Theme::Dark };
    let text = screen.texts();
    let drawn = screen.drawn();
    let letters: Vec<char> = text
      .chars()
      .filter(|char| !char.is_whitespace() && *char != PLACE_OF_A_BLOCK)
      .collect();
    assert_eq!(letters.len(), drawn.glyphs.len(), "each letter is drawn once: {text:?}");
    let shade = |color: [f32; 4]| {
      let [red, green, blue, _] = color.map(as_written);
      let of = |shade: &Shade| shade.value(theme) == Color::new(red, green, blue, u8::MAX);
      let shade = SHADES.into_iter().find(of);
      shade.unwrap_or_else(|| panic!("{red} {green} {blue} is no colour of code"))
    };
    let glyphs = drawn.glyphs.iter();
    Self {
      letters: letters
        .into_iter()
        .zip(glyphs.clone().map(|glyph| shade(glyph.color)))
        .collect(),
      places: glyphs.map(|glyph| (glyph.x, glyph.y)).collect(),
    }
  }

  #[track_caller]
  fn shade(&self, words: &str) -> Shade {
    self.shade_in_last(words, words)
  }

  #[track_caller]
  fn shade_in_last(&self, line: &str, words: &str) -> Shade {
    let text: String = self.letters.iter().map(|(char, _)| char).collect();
    let (line, words) = (line.replace(' ', ""), words.replace(' ', ""));
    let place = text.rfind(&line).and_then(|at| Some(at + line.find(&words)?));
    let Some(at) = place else {
      panic!("“{words}” of “{line}” is not in {text:?}")
    };
    let first = text[..at].chars().count();
    let letters = &self.letters[first..first + words.chars().count()];
    let shades: BTreeSet<&str> = letters.iter().map(|(_, shade)| shade.name()).collect();
    assert_eq!(shades.len(), 1, "“{words}” has more than one colour: {shades:?}");
    letters[0].1
  }

  fn names(&self) -> BTreeSet<&'static str> {
    self.letters.iter().map(|(_, shade)| shade.name()).collect()
  }

  #[track_caller]
  fn are(&self, words: &[(&str, Shade)]) {
    for (words, shade) in words {
      assert_eq!(self.shade(words), *shade, "“{words}”");
    }
  }
}

fn still(screen: &mut Screen) -> Inks {
  screen.settle();
  screen.hold_still();
  Inks::of(screen)
}

fn file(name: &str, text: &str) -> File {
  File {
    id: "file".into(),
    label: name.into(),
    text: text.into(),
    missing: 0,
    stands: Stands::InPane,
  }
}

fn shows(file: File) -> Screen {
  Screen::of(SIZE, move |_| file.clone().into())
}

fn read(name: &str, text: &str) -> Inks {
  still(&mut shows(file(name, text)))
}

struct Changes {
  change: Signal<Arc<FileChange>>,
  moved_from: Option<Arc<str>>,
  shown: Shown,
}

fn changes(path: &str, before: &str, after: &str) -> Changes {
  Changes {
    change: Signal::new(change(path, before, after)),
    moved_from: None,
    shown: Shown::default(),
  }
}

fn change(path: &str, before: &str, after: &str) -> Arc<FileChange> {
  let whole = |text: &str| Some(Part::Whole(text.to_owned()));
  Arc::new(FileChange {
    path: path.to_owned(),
    before: whole(before),
    after: whole(after),
  })
}

impl Changes {
  fn screen(&self) -> Screen {
    let (change, moved_from, shown) = (self.change.clone(), self.moved_from.clone(), self.shown.clone());
    Screen::of(SIZE, move |_| {
      let diff = Diff {
        id: "change".into(),
        label: "Changes".into(),
        change: change.get(),
        moved_from: moved_from.clone(),
        is_proposed: false,
        shown: shown.clone(),
      };
      diff.into()
    })
  }
}

fn reply(text: &Signal<(String, bool)>) -> impl Fn(&mut Ctx) -> Element + Send + Sync + 'static {
  let text = text.clone();
  let on_press: Arc<dyn Fn(Pressed) + Send + Sync> = Arc::new(|_| {});
  move |_| {
    let (text, grows) = text.get();
    Reply {
      id: "reply".into(),
      text: text.into(),
      grows,
      on_press: on_press.clone(),
    }
    .into()
  }
}

fn replied(text: &str) -> Inks {
  still(&mut Screen::of(SIZE, reply(&Signal::new((text.to_owned(), false)))))
}

fn holds_the_other_thread(screen: &Screen) -> Sender<()> {
  let (done, wait) = mpsc::channel::<()>();
  screen.backstage.runtime().spawn_blocking(move || wait.recv());
  done
}

const RUST: &str = r#"/* Reads files
in CSV form. */
use std::io::Error;

#[derive(Debug)]
pub struct Row {
  leaves: Time,
}

const MOST: usize = 128;

/// Reads one line.
fn next_row(&mut self, at: &'a str) -> Option<Row> {
  let found = self.lines.find("A1\n") + 4.5;
  println!("{found}");
  return true;
}
"#;

const RUST_SHADES: [(&str, Shade); 23] = [
  ("/* Reads files", Shade::Soft),
  ("in CSV form. */", Shade::Soft),
  ("use", Shade::CodeKeyword),
  ("std", Shade::CodeType),
  ("Error", Shade::CodeType),
  ("derive", Shade::CodeNumber),
  ("pub struct", Shade::CodeKeyword),
  ("Row", Shade::CodeType),
  ("leaves:", Shade::Text),
  ("MOST", Shade::CodeNumber),
  ("usize", Shade::CodeType),
  ("128", Shade::CodeNumber),
  ("/// Reads one line.", Shade::Soft),
  ("fn", Shade::CodeKeyword),
  ("next_row", Shade::CodeFunction),
  ("mut self", Shade::CodeKeyword),
  ("at: &'a", Shade::Text),
  ("let", Shade::CodeKeyword),
  ("found =", Shade::Text),
  ("lines.", Shade::Text),
  ("\"A1\\n\"", Shade::CodeString),
  ("println!", Shade::CodeFunction),
  ("return", Shade::CodeKeyword),
];

#[test]
fn coloured_is_what_each_word_is() {
  let block = Signal::new((format!("```rust\n{RUST}```"), false));
  for mut screen in [shows(file("csv.rs", RUST)), Screen::of(SIZE, reply(&block))] {
    still(&mut screen).are(&RUST_SHADES);
    let theme = screen.theme.clone();
    theme.set(Theme::Light);
    screen.rest();
    assert!(screen.is_light());
    Inks::of(&mut screen).are(&RUST_SHADES);
  }
}

#[test]
fn coloured_marks_of_markdown_have_the_nearest() {
  let text = "# What\n\n- a **bold** and *slanted* word\n- [link](https://a.example) and `code`\n\n> said\n";
  read("notes.md", text).are(&[
    ("# What", Shade::CodeKeyword),
    ("and", Shade::Text),
    ("**bold**", Shade::CodeType),
    ("*slanted*", Shade::CodeType),
    ("`code`", Shade::CodeString),
    ("> said", Shade::Soft),
  ]);
}

#[test]
fn coloured_are_the_blocks_of_lurq_in_the_same_way() {
  let mut app = App::new();
  theme::install(&mut app);
  for name in [
    token::KEYWORD_CONTROL,
    token::STRING_ESCAPE,
    token::COMMENT_DOC,
    token::OPERATOR,
    token::PROPERTY,
    token::MARKUP_HEADING,
    token::MARKUP_BOLD,
    token::MARKUP_ITALIC,
    token::MARKUP_LINK,
    token::MARKUP_QUOTE,
  ] {
    let style = app.theme().code_scheme().resolve(name);
    assert!(
      style.weight.is_none() && style.italic.is_none(),
      "{name} is only coloured"
    );
  }
  for (language, name, text) in LANGUAGES {
    let mut screen = Screen::of(SIZE, move |_| {
      CodeBlock::new(text).language(language).header(false).into()
    });
    let theirs = still(&mut screen);
    let ours = replied(&format!("```{language}\n{text}\n```"));
    let begins = ours.letters.len() - theirs.letters.len();
    assert_eq!(ours.letters[begins..], theirs.letters, "{language}");
    // None of these has a digit of its own.
    let mut in_a_file = read(name, text).letters;
    in_a_file.retain(|(char, _)| !char.is_ascii_digit());
    assert_eq!(in_a_file, theirs.letters, "{name}");
  }
}

const LANGUAGES: [(&str, &str, &str); 5] = [
  ("rust", "a.rs", "fn main() {\n  let a = \"b\"; // c\n}"),
  (
    "typescript",
    "a.ts",
    "/* a\nb */ const c: string = `d ${e}`;\nreturn /f+/g;",
  ),
  (
    "python",
    "a.py",
    "@cached\ndef a(self):\n  \"\"\"b\n  c\"\"\"\n  return None",
  ),
  ("json", "a.json", "{\n  \"a\": [true, \"b\"],\n  \"c\": null\n}"),
  ("sh", "a.sh", "for a in $B; do\n  echo \"c $a\" | grep -v d # e\ndone"),
];

#[test]
fn coloured_in_a_reply_as_the_block_says() {
  for (language, text) in LANGUAGES.map(|(language, _, text)| (language, text)) {
    let names = replied(&format!("```{language}\n{text}\n```")).names();
    assert!(
      names.contains("code-string") && names.len() > 3,
      "{language}: {names:?}"
    );
  }
  let text = "fn main() {\n  let a = \"b\"; // c\n}";
  for said in ["", "text", "cobol", "c++"] {
    let inks = replied(&format!("```{said}\n{text}\n```"));
    assert_eq!(inks.shade(text.lines().nth(1).unwrap()), Shade::Text, "{said:?}");
  }
  // lurq says of a block no more than its text.
  let both = replied(&format!("```text\n{text}\n```\n\n```rust\n{text}\n```"));
  assert_eq!(both.shade("let"), Shade::CodeKeyword);
  let four = replied("> It is\n> ```rust,ignore\n> let a = 1;\n> ```\n\n    let b = 2;");
  assert_eq!(four.shade_in_last("let a = 1;", "let"), Shade::CodeKeyword);
  assert_eq!(four.shade("let b = 2;"), Shade::Text);
}

#[test]
fn coloured_does_not_flicker_while_it_is_written() {
  let whole = format!("So:\n\n```rust\n{RUST}```\n");
  let last = replied(&whole).letters;
  let code = letters_of(RUST);
  let mut begins = vec![last.len() - code];
  begins.extend(RUST.split_inclusive('\n').scan(last.len() - code, |at, line| {
    *at += letters_of(line);
    Some(*at)
  }));

  let text = Signal::new((String::new(), true));
  let mut screen = Screen::of(SIZE, reply(&text));
  still(&mut screen);
  let mut seen = 0;
  for (at, char) in whole.char_indices() {
    text.set((whole[..at + char.len_utf8()].to_owned(), true));
    screen.turn();
    let now = Inks::of(&mut screen).letters;
    // Only the line that is being written can still become something else.
    let Some(stands) = begins.iter().rfind(|begins| **begins <= now.len()) else {
      continue;
    };
    assert_eq!(now[..*stands], last[..*stands], "after {:?}", &whole[..=at]);
    seen = seen.max(*stands);
  }
  assert_eq!(Some(&seen), begins.last());
  text.set((whole, false));
  screen.settle();
  assert_eq!(Inks::of(&mut screen).letters, last);
}

#[test]
fn coloured_end_is_all_that_is_built_again() {
  for lines in [100, 7000] {
    let mut written = "```rust\n".to_owned() + &"let some_name = another(name); // so\n".repeat(lines);
    let text = Signal::new((written.clone(), true));
    let mut screen = Screen::of(SIZE, reply(&text));
    screen.settle();
    for piece in ["let last", " = \"it\"", ";\nlet more"] {
      written += piece;
      let renders = screen.renders(|screen| {
        text.set((written.clone(), true));
        screen.settle();
      });
      assert_eq!(renders["LinesText"], 1, "{lines} lines and {piece:?}: {renders:?}");
      assert_eq!(renders["BlockText"], 1, "{lines} lines and {piece:?}: {renders:?}");
      let beside = renders.keys().find(|name| name.contains("Beside"));
      assert_eq!(beside, None, "{lines} lines and {piece:?} wait for no other thread");
    }
  }
}

fn too_much_at_once(line: &str) -> String {
  line.repeat(30_000 / line.len())
}

#[test]
fn coloured_beside_the_window_if_it_is_long() {
  let text = Signal::new((String::new(), true));
  let mut screen = Screen::of((900, 30_000), reply(&text));
  let held = holds_the_other_thread(&screen);
  text.set((
    format!("```rust\n{}let last", too_much_at_once("let some_name = 1;\n")),
    true,
  ));
  screen.hold_still();
  let first = Inks::of(&mut screen);
  assert_eq!(
    first.letters["rust?".len()].1,
    Shade::CodeKeyword,
    "what comes first is not awaited"
  );
  assert_eq!(first.shade("let last"), Shade::Text);
  text.set((text.get().0 + "ly", true));
  screen.turn();
  assert_eq!(Inks::of(&mut screen).shade("let lastly"), Shade::Text);
  drop(held);
  screen.settle();
  let then = Inks::of(&mut screen);
  then.are(&[("let", Shade::CodeKeyword), ("lastly", Shade::Text)]);
  assert_eq!(then.places[..first.places.len()], first.places, "nothing has moved");
}

/// It costs more than is done at once, each time that something is added to it.
#[test]
fn coloured_long_line_keeps_its_colours_while_it_grows() {
  // The second one grows over what is laid out as one text.
  for (before, calls) in [("", 200), (&*"let some_name = 1; // so\n".repeat(60), 400)] {
    let line = "call(1, \"two\"); ".repeat(calls);
    let text = Signal::new((format!("```rust\n{before}{line}"), true));
    let mut screen = Screen::of((900, 4000), reply(&text));
    let first = still(&mut screen).letters;
    let begins = first.len() - letters_of(&line);
    assert_eq!(first[begins], ('c', Shade::CodeFunction));
    let held = holds_the_other_thread(&screen);
    for more in 1..=6 {
      text.set((text.get().0 + &"call(3); ".repeat(10), true));
      screen.turn();
      let now = Inks::of(&mut screen).letters;
      assert_eq!(now[begins..first.len()], first[begins..], "{more} after {calls}");
      assert_eq!(now[..begins], first[..begins], "{more} after {calls}");
    }
    drop(held);
    let last = still(&mut screen).letters;
    assert_eq!(last[..first.len()], first);
    let added = last[first.len()..].iter().any(|(_, shade)| *shade == Shade::CodeNumber);
    assert_eq!(added, calls == 200, "a line has colours as far as a file shows it");
  }
}

/// lurq mounts a block anew then.
#[test]
fn coloured_long_block_keeps_its_colours_when_it_has_400_lines() {
  const SIZE: (u32, u32) = (900, 9000);
  let line = "let some_name = another(name); // so\n";
  let written = |lines: usize| (format!("```rust\n{}", line.repeat(lines)), true);
  let text = Signal::new(written(398));
  let mut screen = Screen::of(SIZE, reply(&text));
  let mut before = still(&mut screen).letters;
  let held = holds_the_other_thread(&screen);
  for lines in 399..=402 {
    text.set(written(lines));
    screen.turn();
    let now = Inks::of(&mut screen);
    assert!(now.letters.starts_with(&before), "with {lines} lines");
    assert_eq!(now.shade("let"), Shade::CodeKeyword, "with {lines} lines");
    before = now.letters;
  }
  drop(held);

  let text = Signal::new((String::new(), true));
  let mut screen = Screen::of(SIZE, reply(&text));
  let held = holds_the_other_thread(&screen);
  for lines in [398, 402] {
    text.set(written(lines));
    screen.hold_still();
    assert_eq!(Inks::of(&mut screen).shade("let"), Shade::Text, "with {lines} lines");
  }
  drop(held);
  assert!(
    still(&mut screen).letters == before,
    "what was awaited before comes as well"
  );
}

pub fn painted_in(screen: &Screen, shade: Shade) -> usize {
  let is_it = |color: [f32; 4]| {
    let [red, green, blue, _] = color.map(as_written);
    shade.value(Theme::Dark) == Color::new(red, green, blue, u8::MAX)
  };
  screen.drawn().glyphs.iter().filter(|glyph| is_it(glyph.color)).count()
}

fn grounds(screen: &Screen, shade: Shade) -> usize {
  let rects = screen.drawn().rects;
  rects
    .iter()
    .filter(|rect| rect.color == shade.value(Theme::Dark))
    .count()
}

#[test]
fn coloured_as_what_begins_above() {
  let text = format!("/* so\n{}*/\nlet a = 1;\n", "in it\n".repeat(3000));
  let mut screen = Screen::of((900, 300), {
    let file = file("a.rs", &text);
    move |_| file.clone().into()
  });
  screen.settle();
  screen.key("Tab");
  screen.key("End");
  screen.settle();
  screen.hold_still();
  assert!(screen.shows("let a = 1;") && !screen.shows("/* so"));
  assert_eq!(
    painted_in(&screen, Shade::CodeKeyword),
    3,
    "only `let` is a word of Rust"
  );

  let before = format!("/*\n{}*/\nlet a = 1;\n", "in it\n".repeat(20));
  let after = before.replace("in it\n*/", "let it\n*/");
  let mut screen = changes("a.rs", &before, &after).screen();
  screen.settle();
  screen.hold_still();
  assert!(screen.shows("unchanged lines") && screen.shows("let it") && !screen.shows("/*"));
  assert_eq!(painted_in(&screen, Shade::CodeKeyword), 3);
}

#[test]
fn coloured_sides_of_a_change_are_two_texts() {
  let mut screen = changes("a.rs", "let a = 1;\nlet b = 2;\n", "/*\nlet a = 1;\nlet b = 3;\n").screen();
  let inks = still(&mut screen);
  assert_eq!(inks.shade_in_last("− let b = 2;", "let"), Shade::CodeKeyword);
  assert_eq!(inks.shade_in_last("+ let b = 3;", "let b = 3;"), Shade::Soft);
  assert_eq!(inks.shade_in_last("+ let b = 3;", "+"), Shade::Added);
  assert_eq!(inks.shade_in_last("let a = 1;", "let a = 1;"), Shade::Soft);
  assert_eq!(
    (
      grounds(&screen, Shade::AddedGround),
      grounds(&screen, Shade::RemovedGround)
    ),
    (2, 1)
  );

  let moved = Changes {
    moved_from: Some("a.py".into()),
    ..changes("a.rs", "# fn a\n", "# fn b\n")
  };
  let inks = still(&mut moved.screen());
  assert_eq!(inks.shade("# fn a"), Shade::Soft, "it was Python");
  assert_eq!(inks.shade_in_last("# fn b", "fn"), Shade::CodeKeyword);

  for (before, after) in [(None, "let a = 1;\n"), (Some("let a = 1;\n"), "")] {
    let part = |text: &str| Some(Part::Whole(text.to_owned()));
    let shows = changes("a.rs", "", "");
    shows.change.set(Arc::new(FileChange {
      path: "a.rs".to_owned(),
      before: before.and_then(part),
      after: part(after).filter(|_| before.is_none()),
    }));
    assert_eq!(
      still(&mut shows.screen()).shade("let"),
      Shade::CodeKeyword,
      "{before:?}"
    );
  }
}

#[test]
fn coloured_beside_what_is_written_out() {
  let text = "let a = \"b\u{202e}c\"; // d\u{200b}q\nlet f\u{200b}n = 1;\n";
  let in_a_file = read("a.rs", text);
  let in_a_change = still(&mut changes("a.rs", "", text).screen());
  let in_a_reply = replied(&format!("```rust\n{text}```"));
  for inks in [in_a_file, in_a_change, in_a_reply] {
    let first = r#"let a = "b\u{202E}c"; // d\u{200B}q"#;
    for (words, shade) in [
      ("let", Shade::CodeKeyword),
      ("a =", Shade::Text),
      ("\"b", Shade::CodeString),
      (r"\u{202E}", Shade::Text),
      ("c\"", Shade::CodeString),
      ("; ", Shade::Text),
      ("// d", Shade::Soft),
      (r"\u{200B}", Shade::Text),
      ("q", Shade::Soft),
    ] {
      let rest = first
        .rsplit_once(words)
        .map_or(first, |(before, _)| &first[before.len()..]);
      assert_eq!(inks.shade_in_last(rest, words), shade, "{words}");
    }
    let second = r"let f\u{200B}n = 1;";
    assert_eq!(inks.shade_in_last(second, "let"), Shade::CodeKeyword);
    assert_eq!(inks.shade_in_last(second, r"f\u{200B}n ="), Shade::Text);
    assert_eq!(inks.shade_in_last("n = 1;", "1"), Shade::CodeNumber);
  }
  let said = read("a.rs", r#"let a = "\u{202E}";"#);
  assert_eq!(said.shade(r#""\u{202E}""#), Shade::CodeString, "this one is code");
}

fn letters_of(text: &str) -> usize {
  text.chars().filter(|char| !char.is_whitespace()).count()
}

const ROW: f32 = 20.0;

fn copies(screen: &mut Screen, from: (f32, f32), to: (f32, f32)) -> Option<String> {
  screen.drag(from, to);
  screen.key("Ctrl+C");
  screen.copied()
}

#[test]
fn coloured_text_is_read_and_copied_as_plain_text_is() {
  for size in [SIZE, (260, 1600)] {
    let [mut coloured, mut plain] = ["a.rs", "a.txt"].map(|name| {
      let file = file(name, RUST);
      Screen::of(size, move |_| file.clone().into())
    });
    let (inks, without) = (still(&mut coloured), still(&mut plain));
    assert!(
      inks.names().len() > 6 && without.names().len() == 2,
      "{:?}",
      without.names()
    );
    assert_eq!(inks.places, without.places, "nothing stands elsewhere");
    assert_eq!(coloured.outline(), plain.outline());
    let copied = [&mut coloured, &mut plain].map(|screen| {
      screen.key("Tab");
      screen.key("Ctrl+A");
      screen.key("Ctrl+C");
      (screen.copied(), copies(screen, (100.0, 1.5 * ROW), (180.0, 6.5 * ROW)))
    });
    assert_eq!(copied[0], copied[1]);
    let (all, part) = &copied[0];
    assert_eq!(all.as_deref(), Some(RUST.trim_end()));
    let part = part.as_deref().unwrap();
    assert!(
      part.lines().count() > 3 && RUST.contains(part.lines().nth(1).unwrap()),
      "{part:?}"
    );
  }

  let [coloured, plain] = ["rust", "text"].map(|language| {
    let text = Signal::new((format!("So:\n\n```{language}\n{RUST}```\n\nThat is all."), false));
    let mut screen = Screen::of(SIZE, reply(&text));
    let places = still(&mut screen).places;
    let code = places[places.len() - letters_of(RUST)..].to_vec();
    screen.rest();
    let bounds = screen.bounds("reply");
    let all = copies(&mut screen, (0.5, 0.5), (SIZE.0 as f32 - 1.0, bounds.height - 0.5));
    // Not to the edge between two lines, for there lurq's rounding says which of them it is.
    let part = copies(&mut screen, (60.0, 100.0), (120.0, 250.0));
    let button = screen.ids("reply-code-0").pop().unwrap();
    screen.click(&button);
    (all, part, screen.copied(), code)
  });
  assert_eq!(coloured, plain);
  assert!(coloured.1.unwrap().lines().count() > 3);
  assert_eq!(coloured.2.as_deref(), Some(RUST.trim_end()));
}

#[test]
fn coloured_later_is_still_selected() {
  let text = too_much_at_once("let some_name = \"it\"; // so\n");
  let shown = Signal::new(file("a.txt", &text));
  let mut screen = Screen::of((900, 300), {
    let shown = shown.clone();
    move |_| shown.get().into()
  });
  screen.settle();
  screen.key("Tab");
  screen.key("End");
  screen.settle();
  let held = holds_the_other_thread(&screen);
  shown.set(file("a.rs", &text));
  screen.turn();
  screen.hold_still();
  assert_eq!(painted_in(&screen, Shade::CodeKeyword), 0);
  screen.drag((100.0, 100.0), (180.0, 160.0));
  drop(held);
  screen.settle();
  screen.rest();
  assert!(painted_in(&screen, Shade::CodeKeyword) > 0);
  screen.key("Ctrl+C");
  let copied = screen.copied().unwrap();
  assert!(copied.contains("let some_name = \"it\"; // so\nlet"), "{copied:?}");
}

#[test]
fn coloured_large_texts_wait_for_nothing() {
  let lines = "let some_name = 1; // so\n".repeat(50_000);
  let line = format!("{}\n", "a.a[/[".repeat(200_000));
  for text in [&lines, &line] {
    let shown = Signal::new(file("a.js", ""));
    let mut screen = Screen::of((900, 300), {
      let shown = shown.clone();
      move |_| shown.get().into()
    });
    let held = holds_the_other_thread(&screen);
    shown.set(file("a.js", text));
    screen.turn();
    assert!(screen.shows(&text[..24]));
    drop(held);
    screen.settle();
  }

  let after = lines
    .replacen("some_name", "another", 40_000)
    .replacen("another", "some_name", 39_999)
    + &line;
  let shows = changes("a.js", &lines, &after);
  let mut screen = shows.screen();
  let change = shows.change.get_untracked();
  screen.settle();
  assert!(shows.shown.is_there(&change) && screen.shows("let another = 1;"));
}

/// Each of its colours would be laid out, also where nobody looks.
#[test]
fn coloured_stays_plain_in_a_reply_if_it_is_too_large() {
  for (lines, coloured) in [(10_000, true), (30_000, false)] {
    let text = Signal::new((format!("```rust\n{}```", "let a = 1;\n".repeat(lines)), false));
    let mut screen = Screen::of((900, 300), reply(&text));
    screen.settle();
    screen.hold_still();
    assert!(screen.shows("let a = 1;"));
    assert_eq!(painted_in(&screen, Shade::CodeKeyword) > 0, coloured, "{lines} lines");
  }
}

#[test]
fn coloured_changes_are_shown_before_they_have_their_colours() {
  let before = too_much_at_once("let some_name = 1; // so\n").repeat(4);
  let after = before
    .replacen("some_name", "another", 4000)
    .replacen("another", "some_name", 3999);
  let shows = changes("a.rs", "", "");
  let mut screen = shows.screen();
  screen.settle();
  let compares = holds_the_other_thread(&screen);
  let change = change("a.rs", &before, &after);
  shows.change.set(change.clone());
  screen.turn();
  screen.backstage.rests();
  let colours = holds_the_other_thread(&screen);
  drop(compares);
  screen.until("the change is there", |_| shows.shown.is_there(&change));
  screen.hold_still();
  assert!(screen.shows("let another = 1;"));
  assert_eq!(painted_in(&screen, Shade::CodeKeyword), 0);
  drop(colours);
  screen.settle();
  assert_eq!(painted_in(&screen, Shade::CodeKeyword), 8 * "let".len());
}

#[test]
fn coloured_file_can_become_another_one() {
  let shown = Signal::new(file("a.txt", "let a = 1;\n"));
  let mut screen = Screen::of(SIZE, {
    let shown = shown.clone();
    move |_| shown.get().into()
  });
  assert_eq!(still(&mut screen).shade("let"), Shade::Text);
  for (name, text, shade) in [
    ("a.rs", "let a = 1;\n", Shade::CodeKeyword),
    ("a.py", "let a = 1;\n", Shade::Text),
    ("a.rs", "/*\nlet a = 1;\n", Shade::Soft),
    ("a.rs", "let a = 1;\n", Shade::CodeKeyword),
    ("a", "let a = 1;\n", Shade::Text),
  ] {
    shown.set(file(name, text));
    screen.turn();
    assert_eq!(Inks::of(&mut screen).shade("let"), shade, "{name} and {text:?}");
  }
}

#[test]
fn coloured_can_be_read_on_every_ground() {
  let light = |shade: Shade, theme: Theme| {
    let color = shade.value(theme);
    let part = |part: u8| {
      let part = f32::from(part) / 255.0;
      if part <= 0.040_45 {
        part / 12.92
      } else {
        ((part + 0.055) / 1.055).powf(2.4)
      }
    };
    0.2126 * part(color.r()) + 0.7152 * part(color.g()) + 0.0722 * part(color.b())
  };
  for theme in [Theme::Dark, Theme::Light] {
    for shade in SHADES
      .into_iter()
      .filter(|shade| !matches!(shade, Shade::Added | Shade::Removed))
    {
      for ground in [Shade::Frame, Shade::Panel, Shade::AddedGround, Shade::RemovedGround] {
        let (one, other) = (light(shade, theme), light(ground, theme));
        let contrast = (one.max(other) + 0.05) / (one.min(other) + 0.05);
        assert!(contrast >= 4.5, "{shade:?} on {ground:?}, {theme:?}: {contrast}");
      }
    }
  }
}
