use std::ops::RangeInclusive;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{MouseButton, ScrollPhase};
use lurq::app::runtime::ClipboardWriter;
use lurq::app::{App, Tree};
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::approval::{FileChange, Part};
use simpleharness_link::changes::Lines;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::code::{File, Stands};
use simpleharness_ui::dialogs::{Dialogs, Own};
use simpleharness_ui::diff::{Diff, Shown};
use simpleharness_ui::i18n;
use simpleharness_ui::kept::Kept;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::output::{Output, Printed, in_place_of_output};
use simpleharness_ui::screen::{Backstage, now, zone};
use simpleharness_ui::theme;

use crate::support::Screen;

mod selection;

const PANE: (u32, u32) = (520, 640);

fn whole(text: &str) -> Option<Part<String>> {
  Some(Part::Whole(text.to_owned()))
}

fn change(before: Option<Part<String>>, after: Option<Part<String>>) -> Arc<FileChange> {
  Arc::new(FileChange {
    path: "src/import/csv.rs".to_owned(),
    before,
    after,
  })
}

/// Without the symbols, which are characters of a font.
fn read(screen: &Screen, id: &str) -> String {
  let text = screen.text(id);
  let words = text.split(' ').filter(|word| !word.starts_with('\u{e211}'));
  words.collect::<Vec<_>>().join(" ")
}

fn numbered(many: usize) -> String {
  (1..=many).map(|number| format!("line {number}\n")).collect()
}

struct Shows {
  change: Signal<Arc<FileChange>>,
  moved_from: Option<Arc<str>>,
  is_proposed: bool,
  shown: Shown,
}

impl Shows {
  fn of(change: Arc<FileChange>) -> Self {
    Self {
      change: Signal::new(change),
      moved_from: None,
      is_proposed: false,
      shown: Shown::default(),
    }
  }

  fn draws(&self) -> impl Fn(&mut Ctx) -> Element + Send + Sync + 'static {
    let (change, moved_from, is_proposed, shown) = (
      self.change.clone(),
      self.moved_from.clone(),
      self.is_proposed,
      self.shown.clone(),
    );
    move |_| {
      let diff = Diff {
        id: "change".into(),
        label: "csv.rs".into(),
        change: change.get(),
        moved_from: moved_from.clone(),
        is_proposed,
        shown: shown.clone(),
      };
      diff.into()
    }
  }

  fn within(&self, size: (u32, u32)) -> Screen {
    Screen::of(size, self.draws())
  }

  fn screen(&self) -> Screen {
    let mut screen = self.within(PANE);
    screen.settle();
    screen
  }
}

fn text_of(before: Option<Part<String>>, after: Option<Part<String>>) -> String {
  read(&Shows::of(change(before, after)).screen(), "change")
}

fn file(text: &str, missing: u64, stands: Stands) -> impl Fn(&mut Ctx) -> Element + Send + Sync + 'static {
  let file = File {
    id: "file".into(),
    label: "csv.rs".into(),
    text: text.into(),
    missing,
    stands,
  };
  move |_| file.clone().into()
}

fn output(printed: &Signal<Printed>, stands: Stands) -> impl Fn(&mut Ctx) -> Element + Send + Sync + 'static {
  let output = Output {
    id: "output".into(),
    label: "Output".into(),
    heading: None,
    printed: printed.clone(),
    stands,
  };
  move |_| output.clone().into()
}

fn printed(text: &str) -> Printed {
  Printed {
    pieces: vec![text.into()],
    is_there: true,
    ..Printed::default()
  }
}

/// Nothing is compared until this is dropped.
fn busy(screen: &Screen) -> Sender<()> {
  let (done, wait) = mpsc::channel::<()>();
  screen.backstage.runtime().spawn_blocking(move || wait.recv());
  done
}

#[test]
fn code_folds_what_is_far_from_a_change_and_opens_it() {
  let before = numbered(100);
  let shows = Shows::of(change(
    whole(&before),
    whole(&before.replace("line 50\n", "line fifty\n")),
  ));
  let mut screen = shows.screen();
  assert_eq!(
    read(&screen, "change"),
    "46 unchanged lines 47 line 47 48 line 48 49 line 49 50 − line 50 50 + line fifty 51 line 51 52 line 52 53 line 53 \
     47 unchanged lines"
  );
  assert_eq!(shows.shown.lines(), Some(Lines { added: 1, removed: 1 }));

  let rendered = screen.renders(|screen| screen.click("change-unfold-54"));
  assert!(screen.shows("line 54") && screen.shows("46 unchanged lines"));
  assert!(!screen.is_there("change-unfold-54"));
  assert_eq!(rendered.get("DiffView"), Some(&1), "{rendered:?}");
  let unfolded = screen.text("change").matches("line ").count() - 8;
  assert!(rendered["CodeLine"] <= unfolded + 1, "{rendered:?}, {unfolded} are new");

  screen.click("change-unfold-1");
  assert!(screen.shows("line 1") && !screen.shows("unchanged"));
  assert_eq!(screen.focus().as_deref(), Some("change"));

  // The agent goes on with the file. What is open stays open.
  let further = before.replace("line 50\n", "line fifty\n") + "line 101\n";
  shows.change.set(change(whole(&before), whole(&further)));
  screen.settle();
  assert!(shows.shown.is_there(&shows.change.get_untracked()));
  assert!(!screen.shows("unchanged"), "{}", screen.text("change"));
}

#[test]
fn code_opens_folded_lines_with_the_keyboard() {
  let before = numbered(100);
  let shows = Shows::of(change(whole(&before), whole(&before.replace("line 50\n", ""))));
  let mut screen = shows.screen();
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("change"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("change-unfold-1"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("change-unfold-54"));
  screen.key("Enter");
  assert_eq!(screen.focus().as_deref(), Some("change"));
  assert!(screen.shows("line 54"));
  screen.key("End");
  screen.settle();
  assert!(screen.shows("line 100"));
  screen.key("Home");
  screen.settle();
  assert!(screen.shows("46 unchanged lines") && !screen.shows("line 100"));
}

#[test]
fn code_numbers_each_line_in_the_text_that_it_is_in() {
  let text = text_of(
    whole("one\ntwo\nthree\nfour\nfive\n"),
    whole("one\nthree\nfour\nnew\nnewer\nfive\n"),
  );
  assert_eq!(text, "1 one 2 − two 2 three 3 four 4 + new 5 + newer 6 five");
}

#[test]
fn code_says_what_has_become_of_a_file() {
  let left_out = |bytes| Some(Part::LeftOut { bytes });
  for (before, after, expected) in [
    (None, whole("a\n"), "New file 1 + a"),
    (whole("a\n"), None, "Deleted file 1 − a"),
    (None, whole(""), "New file, empty"),
    (whole(""), None, "Deleted file, empty"),
    (whole("a\n"), whole("a\n"), "Nothing has changed 1 unchanged line"),
    (
      whole("a"),
      whole("a\n"),
      "1 − a No newline at the end of the file 1 + a",
    ),
    (
      left_out(1_200_000),
      left_out(1_310_000),
      "The text is left out: 1.2 MB before, 1.3 MB now",
    ),
    (None, left_out(1_200_000), "New file The text is left out: 1.2 MB"),
    (left_out(1_200_000), None, "Deleted file The text is left out: 1.2 MB"),
    (
      left_out(1_200_000),
      whole("a\n"),
      "The text before is left out: 1.2 MB 1 a",
    ),
    (
      whole("a\n"),
      left_out(1_200_000),
      "The text now is left out: 1.2 MB 1 a",
    ),
  ] {
    assert_eq!(text_of(before, after), expected);
  }
  let moved = Shows {
    moved_from: Some("src/\u{202e}csv.rs".into()),
    ..Shows::of(change(whole("a\n"), whole("a\n")))
  };
  assert_eq!(
    read(&moved.screen(), "change"),
    "Moved from src/\\u{202E}csv.rs 1 unchanged line"
  );
}

#[test]
fn code_shows_what_hides_in_a_line() {
  let text = text_of(whole("a\u{202e}b\nx\n"), whole("a\u{202e}b\nx\u{200b}\n"));
  assert_eq!(text, "1 a\\u{202E}b 2 − x 2 + x\\u{200B}");
}

#[test]
fn code_shows_line_ends_only_where_they_matter() {
  let text = text_of(whole("a\r\nb\r\n"), whole("a\r\nc\r\n"));
  assert_eq!(text, "1 a 2 − b 2 + c", "Windows alone is nothing to be told");
  let text = text_of(whole("a\nb\n"), whole("a\r\nb\r\n"));
  assert_eq!(text, "Line ends changed from Unix to Windows 1 − a 2 − b 1 + a 2 + b");
  let text = text_of(whole("a\nb\nc\r\n"), whole("a\nb\r\nc\r\n"));
  assert_eq!(text, "Line ends changed in 1 line 1 a 2 − b 2 + b 3 c");
  let text = text_of(whole("a\rb\n"), whole("a\rc\n"));
  assert_eq!(text, "1 − a\\u{D}b 1 + a\\u{D}c", "alone it ends nothing");

  for (before, after, expected) in [
    (
      "x\r\ntwo\nthree\n",
      "x\r\ntwo\r\nnew\nthree\n",
      "Line ends changed in 1 line 1 x 2 − two 2 + two 3 + new 4 three",
    ),
    (
      "a\r\nif {\n}\nb\nc\n}\n",
      "a\r\nb\r\nc\r\n}\r\nd\n",
      "Line ends changed in 3 lines 1 a 2 − if { 3 − } 4 − b 5 − c 6 − } 2 + b 3 + c 4 + } 5 + d",
    ),
    (
      "a\r\nb\nc",
      "a\r\nb\nc\n",
      "1 a 2 b 3 − c No newline at the end of the file 3 + c",
    ),
    ("a\r\nb\nc\n", "a\r\nc\nb\n", "1 a 2 − b 2 c 3 + b"),
  ] {
    assert_eq!(
      text_of(whole(before), whole(after)),
      expected,
      "{before:?} and {after:?}"
    );
  }
}

#[test]
fn code_compares_beside_the_window() {
  let shows = Shows::of(change(whole("one\n"), whole("two\n")));
  let mut screen = shows.within(PANE);
  let first = shows.change.get_untracked();
  screen.settle();
  assert!(shows.shown.is_there(&first));

  let held = busy(&screen);
  let second = change(whole("one\n"), whole("three\n"));
  shows.change.set(second.clone());
  screen.turn();
  assert!(screen.shows("two"), "the old one stays");
  assert!(!shows.shown.is_there(&second));
  assert!(!screen.is_there("change-awaited"), "not at once");
  // Whoever waits has to have begun, or the clock is moved on before that.
  screen.backstage.rests();
  screen.backstage.wait(Duration::from_millis(400));
  screen.awaits_id("change-awaited");
  let sign = screen.bounds("change-awaited");
  assert_eq!((sign.x + sign.width, sign.y), (PANE.0 as f32, 0.0), "in the corner");

  drop(held);
  screen.awaits("three");
  screen.settle();
  assert!(shows.shown.is_there(&second) && !shows.shown.is_there(&first));
  assert!(!screen.shows("two") && !screen.is_there("change-awaited"));

  let _held = busy(&screen);
  let mut again = shows.within(PANE);
  assert!(again.shows("three"), "it is not compared once more");
}

#[test]
fn code_shows_nothing_of_another_file_while_it_compares() {
  let shows = Shows::of(change(whole("one\n"), whole("two\n")));
  let mut screen = shows.screen();
  let held = busy(&screen);
  shows.change.set(Arc::new(FileChange {
    path: "src/other.rs".to_owned(),
    before: None,
    after: whole("other\n"),
  }));
  screen.turn();
  assert!(!screen.shows("two"));
  drop(held);
  screen.awaits("other");
}

#[test]
fn code_shows_only_the_newest_of_many_changes() {
  let shows = Shows::of(change(whole("one\n"), whole("two\n")));
  let mut screen = shows.screen();
  let held = busy(&screen);
  let between = change(whole("one\n"), whole("three\n"));
  let newest = change(whole("one\n"), whole("four\n"));
  shows.change.set(between.clone());
  screen.turn();
  shows.change.set(newest.clone());
  screen.turn();
  drop(held);
  let shown = shows.shown.clone();
  screen.until("the newest is there", |_| {
    assert!(!shown.is_there(&between));
    shown.is_there(&newest)
  });
  assert!(screen.shows("four"));
}

#[test]
fn code_builds_only_what_is_in_view_of_a_long_file() {
  let mut screen = Screen::of(PANE, file(&numbered(50_000), 0, Stands::InPane));
  let built = |screen: &Screen| screen.text("file").matches("line ").count();
  assert!(built(&screen) < 100, "{}", built(&screen));
  screen.key("Tab");
  screen.key("End");
  screen.settle();
  assert!(screen.shows("line 50000") && !screen.shows("line 1\n"));
  assert!(built(&screen) < 100, "{}", built(&screen));

  let shows = Shows::of(change(
    whole(&numbered(50_000)),
    whole(&numbered(50_000).replace("line", "row")),
  ));
  let screen = shows.screen();
  assert_eq!(
    shows.shown.lines(),
    Some(Lines {
      added: 50_000,
      removed: 50_000
    })
  );
  assert!(screen.text("change").matches("line ").count() < 100);
}

#[test]
fn code_stays_where_somebody_reads() {
  let text = Signal::new(Arc::<str>::from(numbered(1000)));
  let mut screen = Screen::of(PANE, {
    let text = text.clone();
    move |_| {
      let file = File {
        id: "file".into(),
        label: "csv.rs".into(),
        text: text.get(),
        missing: 0,
        stands: Stands::InPane,
      };
      file.into()
    }
  });
  screen.settle();
  screen.scroll("file", 5000.0);
  screen.settle();
  let read = screen.text("file");
  assert!(read.contains("line 251") && !read.contains("line 1\n"), "{read}");
  let rendered = screen.renders(|_| text.set((numbered(1000) + "one more\n").into()));
  assert_eq!(screen.text("file"), read);
  assert_eq!(rendered.get("CodeLine"), None, "{rendered:?}");
}

#[test]
fn code_scrolls_with_the_wheel_held_down() {
  let shows = Shows::of(change(
    whole(&numbered(5000)),
    whole(&numbered(5000).replace("line", "row")),
  ));
  let file = Screen::of(PANE, file(&numbered(5000), 0, Stands::InPane));
  for (mut screen, id) in [(file, "file"), (shows.screen(), "change")] {
    screen.settle();
    let begins = screen.text(id);
    assert!(begins.contains("line 1 "), "{begins}");
    screen.drag_wheel(id, (0.0, 200.0));
    let read = screen.text(id);
    assert!(read.contains("line 100 ") && !read.contains("line 1 "), "{read}");
    assert!(read.matches("line ").count() < 100, "{read}");
    screen.drag_wheel(id, (0.0, -300.0));
    assert_eq!(screen.text(id), begins);
  }
}

#[test]
fn code_output_is_left_and_followed_with_the_wheel_held_down() {
  let shown = Signal::new(printed(&numbered(400)));
  let mut screen = Screen::of((720, 640), output(&shown, Stands::InChat));
  screen.settle();
  screen.drag_wheel("output", (0.0, -200.0));
  let read = screen.text("output");
  assert!(!read.contains("line 400"));
  let push = |text: &str| shown.update(|printed| printed.pieces.push(text.into()));
  push("more\n");
  screen.settle();
  assert_eq!(screen.text("output"), read, "somebody reads there");
  screen.drag_wheel("output", (0.0, 300.0));
  assert!(screen.shows("more"));
  push("last\n");
  screen.settle();
  assert!(screen.shows("last"), "it follows again");
}

#[test]
fn code_cuts_a_line_that_is_too_long() {
  let line = "é".repeat(500_000);
  let after = whole(&format!("{line}\nend\n"));
  let mut screen = Screen::of(PANE, file(&line, 0, Stands::InPane));
  screen.settle();
  assert_eq!(screen.text("file").matches('é').count(), 4000);

  let shows = Shows::of(change(None, after.clone()));
  let mut screen = shows.screen();
  assert!(shows.shown.has_cut());
  assert_eq!(screen.text("change").matches('é').count(), 4000);
  screen.key("Tab");
  screen.key("End");
  screen.settle();
  assert!(screen.shows("… 496,000 more characters") && screen.shows("end"));
  assert!(screen.ids("change-whole").is_empty(), "nobody decides about it");

  let shows = Shows {
    is_proposed: true,
    ..Shows::of(change(None, after))
  };
  let mut screen = shows.screen();
  assert!(shows.shown.has_cut());
  screen.key("Tab");
  screen.key("End");
  screen.settle();
  screen.click("change-whole-added-1");
  screen.settle();
  assert!(!shows.shown.has_cut() && !screen.shows("more characters"));
  let built = screen.text("change").matches('é').count();
  assert!((4000..40_000).contains(&built), "{built}");
  screen.key("Ctrl+A");
  screen.key("Ctrl+C");
  assert_eq!(screen.copied(), Some(format!("{line}\nend")));
}

#[test]
fn code_says_how_much_of_a_file_is_missing() {
  let screen = Screen::of(PANE, file("one\n", 3_400_000, Stands::InPane));
  assert_eq!(screen.text("file"), "1 one … 3.4 MB more");
  let screen = Screen::of(PANE, file("", 0, Stands::InPane));
  assert_eq!(screen.text("file"), "Empty file");
}

#[test]
fn code_stands_in_a_chat_as_high_as_its_lines() {
  let mut screen = Screen::of((720, 640), file(&numbered(3), 0, Stands::InChat));
  assert_eq!(screen.bounds("file").height, 3.0 * 20.0 + 16.0);
  let mut screen = Screen::of((720, 640), file(&numbered(30), 0, Stands::InChat));
  assert_eq!(screen.bounds("file").height, 256.0);
}

#[test]
fn code_wraps() {
  let mut screen = Screen::of((520, 640), file(&"word ".repeat(30), 0, Stands::InChat));
  assert_eq!(screen.bounds("file").height, 3.0 * 18.0 + 2.0 + 16.0);
  assert!(screen.sticks_out_of("file").is_empty());
  let mut screen = Screen::of((520, 640), file(&"x".repeat(150), 0, Stands::InChat));
  assert_eq!(screen.bounds("file").height, 3.0 * 18.0 + 2.0 + 16.0);
  assert!(screen.sticks_out_of("file").is_empty());
}

#[test]
fn code_is_copied_whole() {
  let text = numbered(30) + "\n\tlast\u{200b}";
  let mut screen = Screen::of((720, 640), file(&text, 0, Stands::InChat));
  screen.click("file");
  screen.key("Ctrl+A");
  screen.key("Ctrl+C");
  assert_eq!(screen.copied(), Some(numbered(30) + "\n\tlast\\u{200B}"));

  let shows = Shows::of(change(whole("one\ntwo\n"), whole("one\nthree\n")));
  let mut screen = shows.screen();
  screen.key("Tab");
  screen.key("Ctrl+A");
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some("one\ntwo\nthree"));
}

#[test]
fn code_copies_what_is_selected() {
  let mut screen = Screen::of((720, 640), file("first second\n", 0, Stands::InChat));
  let bounds = screen.bounds("file");
  screen.click_at(bounds.x + 80.0, bounds.y + 18.0, MouseButton::Left, 2);
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some("first"));
  screen.key("Ctrl+A");
  screen.click_at(bounds.x + 80.0, bounds.y + 18.0, MouseButton::Left, 2);
  screen.key("Ctrl+C");
  assert_eq!(
    screen.copied().as_deref(),
    Some("first"),
    "a press ends the choice of all"
  );
}

#[derive(Clone)]
struct Draws(Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync>);

impl PartialEq for Draws {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

struct Drawn;

impl Component for Drawn {
  type Props = Draws;

  fn create(ctx: &mut Ctx) -> Self {
    ctx.provide(Clock::standing(now(), zone()));
    ctx.provide(Keys::new(Dialogs::<Own>::default(), Signal::new(true)));
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Draws(draws) = ctx.props::<Draws>().clone();
    draws(ctx)
  }
}

#[derive(Default)]
struct Clipboard(Mutex<Option<String>>);

impl ClipboardWriter for Clipboard {
  fn write_text(&self, text: &str) -> bool {
    *self.0.lock().unwrap() = Some(text.to_owned());
    true
  }
}

/// `Screen` cannot drag.
struct Drags {
  app: App,
  tree: Tree,
  clipboard: Arc<Clipboard>,
  _backstage: Backstage,
}

impl Drags {
  fn over(draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static) -> Self {
    let backstage = Backstage::new();
    let mut app = App::new();
    app.set_tokio_handle(backstage.runtime());
    theme::install(&mut app);
    i18n::install(&app, &[]);
    let mut tree = Tree::new();
    tree.resize(720, 640);
    let clipboard = Arc::new(Clipboard::default());
    tree.set_clipboard_writer(Some(clipboard.clone()));
    tree.mount_root::<Drawn>(&mut app, Draws(Arc::new(draws)));
    let mut drags = Self {
      app,
      tree,
      clipboard,
      _backstage: backstage,
    };
    drags.passes();
    drags
  }

  fn passes(&mut self) {
    for _ in 0..3 {
      self.tree.tick_futures();
      self.tree.pass_headless(&mut self.app);
    }
  }

  fn press(&mut self, (x, y): (f32, f32)) {
    self.tree.mouse_move(x, y);
    self.tree.mouse_down(x, y, MouseButton::Left);
    self.passes();
  }

  fn scroll(&mut self, down: f32) {
    self.tree.scroll(300.0, 100.0, 0.0, -down, ScrollPhase::Scroll);
    self.passes();
  }

  fn release(&mut self, (x, y): (f32, f32)) {
    self.tree.mouse_move(x, y);
    self.tree.mouse_up(x, y, MouseButton::Left);
    self.passes();
  }

  fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
    self.press(from);
    self.release(to);
  }

  fn copied(&mut self) -> Option<String> {
    self.clipboard.0.lock().unwrap().take();
    self.key("c", "KeyC", true);
    self.clipboard.0.lock().unwrap().clone()
  }

  fn key(&mut self, key: &str, code: &str, command: bool) {
    let is_a_mac = cfg!(target_os = "macos");
    let (ctrl, cmd) = (command && !is_a_mac, command && is_a_mac);
    let (key, code) = (key.to_owned(), code.to_owned());
    self.tree.key_down_with_meta(key, code, false, ctrl, false, cmd);
    self.passes();
  }

  fn built(&self) -> usize {
    let mut elements = vec![self.tree.root().unwrap()];
    let mut built = 0;
    while let Some(element) = elements.pop() {
      built += usize::from(element.text_content().is_some_and(|text| text.starts_with("line ")));
      elements.extend(element.children());
    }
    built
  }
}

/// How far down the middle of a line is, in a file that has not been scrolled.
fn line(number: f32) -> f32 {
  8.0 + (number - 0.5) * 20.0
}

const BEGINS: f32 = 69.0;
const ENDS: f32 = 600.0;

#[test]
fn code_copies_what_is_dragged_over() {
  let mut drags = Drags::over(file("one\n\n  two\n\n\nthree\nfour\n", 0, Stands::InChat));
  drags.drag((BEGINS, line(1.0)), (ENDS, line(6.0)));
  assert_eq!(drags.copied().as_deref(), Some("one\n\n  two\n\n\nthree"));

  let shows = Shows::of(change(whole("one\n\ntwo\n"), whole("one\n\nthree\n\n")));
  shows.screen();
  let mut drags = Drags::over(shows.draws());
  drags.drag((BEGINS, line(1.0)), (ENDS, line(5.0)));
  assert_eq!(drags.copied().as_deref(), Some("one\n\ntwo\nthree"));

  let shown = Signal::new(printed("\u{1b}[32mone\u{1b}[0m 1\n\n  two\nthree\n"));
  let line = |number: f32| 8.0 + (number - 0.5) * 18.0;
  let mut drags = Drags::over(output(&shown, Stands::InChat));
  drags.drag((13.0, line(1.0)), (ENDS, line(3.0)));
  assert_eq!(drags.copied().as_deref(), Some("one 1\n\n  two"));
}

#[test]
fn code_copies_what_is_selected_farther_than_one_sees() {
  let text = numbered(1000);
  let lines = |range: RangeInclusive<usize>| {
    let lines: Vec<_> = range.map(|number| format!("line {number}")).collect();
    Some(lines.join("\n"))
  };
  let mut drags = Drags::over(file(&text, 0, Stands::InChat));
  drags.press((BEGINS, line(1.0)));
  drags.scroll(300.0);
  drags.scroll(500.0);
  drags.release((ENDS, line(3.0)));
  assert_eq!(drags.copied(), lines(1..=43));
  drags.scroll(3000.0);
  assert_eq!(
    drags.copied(),
    lines(1..=43),
    "one can look elsewhere before one copies"
  );
  drags.scroll(-3000.0);
  assert_eq!(drags.copied(), lines(1..=43));

  // Upwards, and with the keyboard, for which it is pressed first.
  drags.drag((ENDS, line(3.0)), (ENDS, line(3.0)));
  drags.press((ENDS, line(3.0)));
  assert_eq!(drags.copied(), None, "a press begins anew");
  for _ in 0..3 {
    drags.key("PageUp", "PageUp", false);
  }
  drags.release((BEGINS, line(2.0)));
  let copied = drags.copied().unwrap();
  assert!(
    copied.starts_with("line 4\n") && copied.ends_with("line 43"),
    "{copied}"
  );

  drags.scroll(15_000.0);
  assert_eq!(drags.copied(), Some(copied), "however far away one looks");
  let few = drags.built();
  assert!(few < 100, "{few}");
}

#[test]
fn code_keeps_what_is_selected_while_the_bar_is_dragged() {
  let mut drags = Drags::over(file(&numbered(200), 0, Stands::InChat));
  drags.drag((BEGINS, line(1.0)), (ENDS, line(3.0)));
  let bar = (716.0, 12.0);
  drags.press(bar);
  drags.release((bar.0, 60.0));
  assert_eq!(drags.copied().as_deref(), Some("line 1\nline 2\nline 3"));
  drags.drag((ENDS, line(3.0)), (ENDS, line(3.0)));
  drags.key("a", "KeyA", true);
  drags.press((bar.0, 60.0));
  drags.release(bar);
  assert_eq!(drags.copied(), Some(numbered(200).trim_end().to_owned()));
}

#[test]
fn code_output_grows_and_stays_at_its_end() {
  let shown = Signal::new(printed(&numbered(400)));
  let mut screen = Screen::of((720, 640), output(&shown, Stands::InChat));
  let push = |text: &str| shown.update(|printed| printed.pieces.push(text.into()));
  screen.settle();
  assert_eq!(screen.bounds("output").height, 196.0);
  assert!(
    screen.shows("line 400") && !screen.shows("line 1\n"),
    "it begins at its end"
  );

  let rendered = screen.renders(|_| push(&numbered(100).replace("line", "more")));
  assert!(
    screen.shows("more 100") && !screen.shows("line 400"),
    "it has stayed there"
  );
  assert_eq!(rendered.get("OutputView"), Some(&1), "{rendered:?}");
  assert!(rendered["Lines"] < 8, "{rendered:?}");

  screen.key("Tab");
  screen.key("Home");
  screen.settle();
  assert!(screen.shows("line 1\n") && !screen.shows("more"));
  push("last\n");
  screen.settle();
  assert!(
    screen.shows("line 1\n") && !screen.shows("last"),
    "somebody reads there"
  );
  screen.key("End");
  screen.settle();
  push("very last\n");
  screen.settle();
  assert!(screen.shows("very last"));
}

#[test]
fn code_in_place_of_an_output_takes_the_rows_that_it_needs() {
  let says = "It no longer runs, and what it printed is not kept.";
  for (width, rows) in [(720, 1.0), (240, 2.0)] {
    let mut screen = Screen::of((width, 200), move |_| in_place_of_output("instead", says));
    screen.settle();
    let whole = screen.bounds("instead");
    assert!(screen.shows(says));
    assert_eq!((whole.x, whole.width), (0.0, width as f32));
    let rows_fit = (rows * 14.0..rows * 20.0).contains(&(whole.height - 18.0));
    assert!(rows_fit, "{} high at {width}", whole.height);
    assert_eq!(screen.sticks_out_of("instead"), [""; 0]);
    screen.picture(&format!("code-in-place-of-an-output-{width}"));
  }
}

#[test]
fn code_output_begins_and_ends_with_a_whole_line() {
  for has_heading in [false, true] {
    let shown = Output {
      id: "output".into(),
      label: "Sent".into(),
      heading: has_heading.then(|| "Sent".into()),
      printed: Signal::new(printed(&numbered(400))),
      stands: Stands::InChat,
    };
    let mut screen = Screen::of((720, 640), move |_| shown.clone().into());
    screen.settle();
    screen.hold_still();
    let cut = |screen: &Screen| {
      let list = screen.drawn();
      let cut = list.glyphs.iter().filter(|glyph| {
        let (top, end) = (glyph.clip.y, glyph.clip.y + glyph.clip.height);
        let is_over = |edge: f32| glyph.y < edge && edge < glyph.y + glyph.height;
        // Those of the button that copies are not in the list.
        glyph.clip.active && glyph.clip.width > 100.0 && (is_over(top) || is_over(end))
      });
      cut.count()
    };
    assert!(screen.shows("line 400"));
    assert_eq!(cut(&screen), 0, "at the end");
    screen.key("Tab");
    if has_heading {
      screen.key("Tab");
    }
    screen.key("Home");
    screen.rest();
    assert!(screen.shows("line 1\n"));
    assert_eq!(cut(&screen), 0, "at the beginning");
  }
}

/// As the app does it: the first pieces are gone in the same write that brings the next one.
fn goes_on(shown: &Signal<Printed>, text: &str) {
  shown.update(|printed| {
    printed.bytes_before += printed.pieces.remove(0).len() as u64;
    printed.pieces.push(text.into());
  });
}

#[test]
fn code_output_stays_at_its_end_when_its_beginning_is_dropped() {
  let part = |name: &str| numbered(400).replace("line", name);
  let shown = Signal::new(Printed {
    pieces: ["first", "second", "third"].map(|name| part(name).into()).into(),
    is_there: true,
    ..Printed::default()
  });
  let mut screen = Screen::of((720, 640), output(&shown, Stands::InChat));
  screen.settle();
  assert!(screen.shows("third 400"));
  for name in ["fourth", "fifth", "sixth"] {
    let rendered = screen.renders(|_| goes_on(&shown, &part(name)));
    assert!(screen.shows(&format!("{name} 400")), "{}", screen.text("output"));
    assert!(!screen.shows(&format!("{name} 300\n")));
    assert!(rendered["Lines"] < 8, "only what is in view: {rendered:?}");
  }

  screen.key("Tab");
  screen.key("Home");
  screen.settle();
  assert!(screen.shows("before this are not shown") && screen.shows("fourth 1\n"));
  screen.scroll("output", 10_000.0);
  screen.settle();
  let read = |screen: &Screen| screen.text("output").lines().nth(40).unwrap().to_owned();
  let before = read(&screen);
  goes_on(&shown, &part("seventh"));
  screen.settle();
  assert_eq!(read(&screen), before, "somebody reads there");
  assert!(!screen.shows("seventh"));
}

#[derive(Clone)]
struct ShownAgain {
  kept: Kept,
  is_there: Signal<bool>,
  output: Output,
}

impl PartialEq for ShownAgain {
  fn eq(&self, other: &Self) -> bool {
    self.output == other.output
  }
}

struct Again;

impl Component for Again {
  type Props = ShownAgain;

  fn create(ctx: &mut Ctx) -> Self {
    let kept = ctx.props::<ShownAgain>().kept.clone();
    ctx.provide(kept);
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ShownAgain { is_there, output, .. } = ctx.props::<ShownAgain>().clone();
    match is_there.get() {
      true => output.into(),
      false => Element::from(Column::new()),
    }
  }
}

#[test]
fn code_output_stands_where_it_was_although_a_page_was_cut() {
  let part = |from: usize| -> String { (from..from + 400).map(|at| format!("line {at}\n")).collect() };
  let printed = Signal::new(Printed {
    pieces: vec![numbered(31).into(), part(32).into(), part(432).into()],
    is_there: true,
    ..Printed::default()
  });
  let again = ShownAgain {
    kept: Kept::default(),
    is_there: Signal::new(true),
    output: Output {
      id: "output".into(),
      label: "Output".into(),
      heading: None,
      printed: printed.clone(),
      stands: Stands::InPane,
    },
  };
  let is_there = again.is_there.clone();
  let mut screen = Screen::of((720, 640), move |ctx| ctx.mount::<Again>(again.clone()));
  screen.settle();
  goes_on(&printed, &part(832));
  screen.settle();
  screen.scroll("output", -8000.0);
  screen.settle();
  screen.hold_still();
  let stands = |screen: &Screen| {
    let glyphs = &screen.drawn().glyphs;
    (screen.text("output"), glyphs.first().map(|glyph| glyph.y))
  };
  let before = stands(&screen);
  assert!(!screen.shows("line 1231"));
  is_there.set(false);
  screen.settle();
  assert!(!screen.is_there("output"));
  is_there.set(true);
  screen.settle();
  assert_eq!(stands(&screen), before);
}

#[test]
fn code_output_that_was_long_over_opens_at_its_end() {
  let shown = Signal::new(Printed {
    is_there: true,
    ..Printed::default()
  });
  let mut screen = Screen::of((720, 640), output(&shown, Stands::InPane));
  for piece in 1..=12 {
    let text = numbered(200).replace("line", &format!("piece {piece} line"));
    if piece > 4 {
      goes_on(&shown, &text);
    } else {
      shown.update(|printed| printed.pieces.push(text.into()));
    }
    screen.turn();
  }
  screen.settle();
  assert!(screen.shows("piece 12 line 200") && !screen.shows("piece 12 line 100\n"));
}

#[test]
fn code_output_comes_after_it_is_opened() {
  let shown = Signal::new(Printed::default());
  let mut screen = Screen::of((720, 640), output(&shown, Stands::InPane));
  screen.settle();
  assert_eq!(screen.text("output"), "", "nobody knows yet whether there is one");
  shown.set(printed(&numbered(400)));
  screen.settle();
  assert!(screen.shows("line 400") && !screen.shows("line 1\n"));

  let shown = Signal::new(printed(""));
  let mut screen = Screen::of((720, 640), output(&shown, Stands::InChat));
  for number in 1..=100 {
    shown.update(|printed| printed.pieces.push(format!("line {number}\n").into()));
    screen.turn();
  }
  screen.settle();
  assert!(
    screen.shows("line 100") && !screen.shows("line 1\n"),
    "it has grown bit by bit"
  );
}

#[test]
fn code_output_is_copied_as_it_is_shown() {
  let shown = Signal::new(printed("\u{1b}[31mred\u{1b}[0m\n\n10%\r100%\n"));
  let draws = {
    let shown = shown.clone();
    move |_: &mut Ctx| {
      let sent = Output {
        id: "sent".into(),
        label: "Sent".into(),
        heading: Some("Sent".into()),
        printed: shown.clone(),
        stands: Stands::InChat,
      };
      sent.into()
    }
  };
  let mut screen = Screen::of((720, 640), draws);
  assert!(screen.shows("Sent"));
  screen.click("sent-copy");
  assert_eq!(screen.copied().as_deref(), Some("red\n\n100%"));

  let mut screen = Screen::of((720, 640), output(&shown, Stands::InChat));
  screen.key("Tab");
  screen.key("Ctrl+A");
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some("red\n\n100%"));
}

const CSV: &str = include_str!("code/csv.txt");

#[test]
fn code_looks_as_it_is_drawn() {
  let wrong = "    while input.read_line(&mut line)? > 0 && line.ends_with('\\n') {";
  let right = "    while input.read_line(&mut line)? > 0 {";
  let shows = Shows::of(change(whole(CSV), whole(&CSV.replace(wrong, right))));
  let mut screen = shows.within((520, 250));
  screen.settle();
  assert!(screen.shows("40 unchanged lines") && screen.shows("13 unchanged lines"));
  screen.picture("code-changes-open");
  screen.click("change-unfold-1");
  screen.key("Tab");
  screen.picture("code-focus");
  screen.key("Ctrl+A");
  screen.picture("code-all");

  let blanks = |many: usize| "\n".repeat(many);
  let head = "pub struct Row {\n    pub route: String,\n    pub leaves: Time,\n";
  let checks = "\n/// Refuses a file whose first line isn't the header.\nfn check_header(line: &str) -> Result<(), ImportError> \
                {\n";
  let parses = "fn parse_row(line: &str) -> Result<Row, ImportError> {\n    let mut fields = line.split(',');\n    let \
                route = fields.next().unwrap_or_default().to_string();\n";
  let before = [
    &*blanks(9),
    head,
    "}\n\nconst HEADER: &str = \"route,leaves\";\n",
    checks,
    &blanks(37),
    parses,
    "    Ok(Row { route, leaves: next_time(&mut fields, \"leaves\")? })\n}\n",
  ];
  let after = [
    &*blanks(9),
    head,
    "    pub arrives: Time,\n}\n\nconst HEADER: &str = \"route,leaves,arrives\";\n",
    checks,
    &blanks(37),
    parses,
    "    Ok(Row { route, leaves: next_time(&mut fields, \"leaves\")?, arrives: next_time(&mut fields, \"arrives\")? })\n}\n",
  ];
  let shows = Shows::of(change(whole(&before.concat()), whole(&after.concat())));
  let mut screen = shows.within((520, 480));
  screen.settle();
  assert!(screen.shows("9 unchanged lines") && screen.shows("37 unchanged lines"));
  screen.picture("code-changes-many-files");

  let mut screen = Screen::of((520, 800), file(CSV, 0, Stands::InPane));
  screen.settle();
  screen.picture("code-file-open");

  for (name, height, text) in [
    (
      "code-command-running",
      142.0,
      "   Compiling ferry-times v0.4.0\n    Finished `test` profile in 3.42s\n     Running tests\\csv_rows.rs\n\nrunning 3 \
       tests\ntest keeps_header_only_file_empty ... ok\ntest keeps_last_row_with_newline ... ok\n",
    ),
    (
      "code-tests-failed",
      196.0,
      "     Running tests\\gtfs_import.rs\n\ntest reads_feed_with_bom ... FAILED\n\nthread 'reads_feed_with_bom' panicked \
       at tests\\gtfs_import.rs:31:5:\nassertion `left == right` failed\n  left: 0\n right: 128\n\ntest result: FAILED. 60 \
       passed; 1 failed; finished in 2.14s\n",
    ),
  ] {
    let mut screen = Screen::of((720, 220), output(&Signal::new(printed(text)), Stands::InChat));
    screen.settle();
    assert_eq!(screen.bounds("output").height, height, "{name}");
    screen.picture(name);
  }
}
