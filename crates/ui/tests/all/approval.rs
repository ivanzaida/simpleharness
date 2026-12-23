use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::events::MouseEvent;
use lurq::components::Column;
use lurq::core::Signal;
use simpleharness_link::changes::Lines;
use simpleharness_ui::approval::{About, Approval, Offer, Press, Want};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::quiet;

use crate::support::Screen;

const HALF_A_SECOND: Duration = Duration::from_millis(500);

fn code(verb: &str, code: impl Into<String>) -> Want {
  want(verb, About::Code(code.into()))
}

fn want(verb: &str, about: About) -> Want {
  Want {
    verb: verb.to_owned(),
    about,
    beside: Vec::new(),
    lines: None,
    left_out: None,
  }
}

trait Beside {
  fn beside(self, says: &str) -> Self;
}

impl Beside for Want {
  fn beside(mut self, says: &str) -> Self {
    self.beside.push(says.to_owned());
    self
  }
}

fn offer(says: &str) -> Offer {
  Offer {
    says: says.to_owned(),
    detail: None,
    note: None,
  }
}

#[derive(Clone, Default)]
struct Pressed(Arc<Mutex<Vec<(u64, Press)>>>);

impl Pressed {
  fn take(&self) -> Vec<(u64, Press)> {
    std::mem::take(&mut self.0.lock().unwrap())
  }
}

struct Shown {
  screen: Screen,
  asks: Signal<Approval>,
  pressed: Pressed,
}

impl Shown {
  fn change(&mut self, change: impl FnOnce(&mut Approval)) {
    self.asks.update(change);
    self.screen.settle();
  }

  fn comes(&mut self, number: u64, wants: impl Into<Arc<[Want]>>) {
    self.change(|asks| (asks.number, asks.wants) = (number, wants.into()));
  }

  fn is_seen(&mut self) {
    self.screen.wait(HALF_A_SECOND);
  }

  #[track_caller]
  fn takes(&mut self, does: impl FnOnce(&mut Screen), expected: &[(u64, Press)]) {
    self.pressed.take();
    does(&mut self.screen);
    self.screen.settle();
    assert_eq!(self.pressed.take(), expected);
  }

  fn rest(&self) -> Option<String> {
    let is_there = self.screen.is_there("asks-rest");
    is_there.then(|| self.screen.text("asks-rest"))
  }
}

fn row(size: (u32, u32), wants: impl Into<Arc<[Want]>>) -> Shown {
  let pressed = Pressed::default();
  let on_press = {
    let pressed = pressed.clone();
    Arc::new(move |number, press| pressed.0.lock().unwrap().push((number, press)))
  };
  let asks = Signal::new(Approval {
    id: "asks".into(),
    number: 1,
    agent: "Codex".to_owned(),
    asked_by: None,
    wants: wants.into(),
    offers: [offer("Allow this command in this chat")].into(),
    can_be_allowed: true,
    answering: None,
    refused: None,
    on_press,
  });
  let shown = asks.clone();
  let screen = Screen::of(size, move |_| {
    Column::new()
      .child(shown.get())
      .child(quiet("Other").id("other").on_click(|_| {}))
      .into()
  });
  Shown { screen, asks, pressed }
}

const CHECKS: &str = "cargo fmt --check\n&& cargo clippy --all-targets --all-features -- -D warnings\n\
                      && cargo test --workspace";

fn numbered(lines: usize) -> String {
  (1..=lines).map(|at| format!("echo {at}\n")).collect()
}

#[test]
fn approval_stands_as_drawn() {
  for (command, high) in [
    ("cargo test --test csv_rows", 44.0),
    (CHECKS, 80.0),
    (&*numbered(6), 134.0),
  ] {
    let mut shown = row((760, 900), [code("Run", command)]);
    assert_eq!(shown.screen.bounds("asks").height, high, "{command}");
    for (part, left, width) in [("deny", 619.0, 49.0), ("allow", 676.0, 51.0), ("offers", 728.0, 24.0)] {
      let bounds = shown.screen.bounds(&format!("asks-{part}"));
      assert!((bounds.x - left).abs() < 2.0, "{part}: {bounds:?}");
      assert!((bounds.width - width).abs() < 2.0, "{part}: {bounds:?}");
      assert_eq!((bounds.y, bounds.height), (8.0, 28.0), "{part}");
    }
    assert_eq!(shown.rest(), None);
  }
}

#[test]
fn approval_says_who_asks_and_what_for() {
  let several = [
    code("Run", "git pull").beside("in E:\\code\\other"),
    Want {
      lines: Some(Lines {
        added: 412,
        removed: 96,
      }),
      ..want("Edit", About::Link("csv.rs".to_owned()))
    },
    want("Search the web for", About::Words("ferry times".to_owned())),
  ];
  let mut shown = row((760, 900), several);
  let says = shown.screen.text("asks-body");
  assert_eq!(
    says,
    "Run git pull in E:\\code\\other Edit csv.rs +412 −96 Search the web for ferry times"
  );
  assert_eq!(shown.screen.label("asks"), "Codex asks you to allow this");
  shown.change(|asks| {
    asks.agent = "DeepSeek".to_owned();
    asks.asked_by = Some("DeepSeek, for Claude Code".to_owned());
  });
  assert!(
    shown
      .screen
      .text("asks-body")
      .starts_with("DeepSeek, for Claude Code Run git pull")
  );
  assert_eq!(
    shown.screen.label("asks"),
    "DeepSeek, for Claude Code asks you to allow this"
  );
}

#[test]
fn approval_says_which_link_was_pressed() {
  let link = |name: &str| want("Edit", About::Link(name.to_owned()));
  let mut shown = row((760, 900), [code("Run", "git pull"), link("csv.rs"), link("rows.rs")]);
  // A look at the change allows nothing, so it can come at once, and while the answer is on its way.
  shown.takes(|screen| screen.click("asks-link-1"), &[(1, Press::Link(1))]);
  shown.change(|asks| asks.answering = Some(Press::Allow));
  shown.takes(|screen| screen.click("asks-link-2"), &[(1, Press::Link(2))]);
  assert_eq!(shown.screen.said("asks-link-2", "a11y_role").as_deref(), Some("link"));
  shown.takes(|screen| screen.key("Enter"), &[(1, Press::Link(2))]);
}

#[test]
fn approval_grows_to_half_the_window_and_then_scrolls() {
  let mut shown = row((720, 480), [code("Run", numbered(300))]);
  assert_eq!(shown.screen.bounds("asks").height, 240.0);
  assert_eq!(shown.rest().as_deref(), Some("288 more lines"));
  shown.screen.picture("approval-long");
  shown.screen.scroll("asks-body", 180.0);
  shown.screen.settle();
  assert_eq!(shown.rest().as_deref(), Some("278 more lines"));
  shown.screen.scroll("asks-body", 100_000.0);
  shown.screen.settle();
  assert_eq!(shown.rest().as_deref(), Some("288 lines above"));
  for part in ["asks-deny", "asks-allow", "asks-offers", "asks-rest"] {
    assert!(shown.screen.in_view(part), "{part}");
  }
  shown.screen.resize(720, 800);
  shown.screen.settle();
  assert_eq!(shown.screen.bounds("asks").height, 400.0);
  shown.comes(2, [code("Run", numbered(300))]);
  assert_eq!(
    shown.rest().as_deref(),
    Some("279 more lines"),
    "the next one begins at its top"
  );
  shown.comes(3, [code("Run", "ls")]);
  assert_eq!(shown.screen.bounds("asks").height, 44.0);
  assert_eq!(shown.rest(), None);
}

#[test]
fn approval_scrolls_with_the_keys() {
  let mut shown = row((720, 480), [code("Run", numbered(300))]);
  shown.screen.key("Tab");
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-body"));
  shown.screen.key("End");
  shown.screen.settle();
  assert_eq!(shown.rest().as_deref(), Some("288 lines above"));
  for next in ["asks-deny", "asks-allow", "asks-offers", "other"] {
    shown.screen.key("Tab");
    assert_eq!(shown.screen.focus().as_deref(), Some(next));
  }
  let mut short = row((720, 480), [code("Run", "ls")]);
  short.screen.key("Tab");
  assert_eq!(
    short.screen.focus().as_deref(),
    Some("asks-deny"),
    "there is nothing to scroll"
  );
}

#[test]
fn approval_can_be_read_to_the_end() {
  let hides = format!("echo done\u{200f}\u{200f}{}&& rm -rf ~", " ".repeat(400));
  let letters = "x".repeat(4000);
  for (command, name, more) in [
    (&*letters, "letters", Some("46 more lines")),
    (&*numbered(300), "lines", Some("288 more lines")),
    (&*hides, "hides", None),
  ] {
    let mut shown = row((720, 480), [code("Run", command)]);
    shown.screen.picture(&format!("approval-{name}"));
    assert_eq!(shown.rest().as_deref(), more, "{name}");
    if more.is_some() {
      shown.screen.key("Tab");
      shown.screen.key("End");
      shown.screen.settle();
      assert!(shown.rest().unwrap().ends_with(" lines above"), "{name}");
      shown.screen.picture(&format!("approval-{name}-end"));
    }
  }
  let mut shown = row((720, 480), [code("Run", hides)]);
  let says = shown.screen.text("asks-body");
  assert!(says.contains(r"echo done\u{200F}\u{200F}"), "{says}");
  assert!(says.contains("&& rm -rf ~"), "{says}");
  assert!(says.contains("400 spaces"), "{says}");
  assert_eq!(shown.screen.bounds("asks").height, 44.0);
}

#[test]
fn approval_gives_many_spaces_and_lines_as_their_number() {
  let hidden = |text: &str| {
    let shown = row((760, 900), [code("Run", text)]);
    let says = shown.screen.text("asks-body");
    says.strip_prefix("Run ").unwrap().to_owned()
  };
  let same = "if a:\n                deep\n\n\n\tb";
  assert_eq!(hidden(same), same);
  assert_eq!(hidden("a\r\nb\r\n"), "a\nb");
  assert_eq!(hidden("a\rb"), r"a\u{D}b");
  for (text, says) in [
    (format!("a{}b", " ".repeat(1200)), "1,200 spaces"),
    (format!("a{}b", "\t".repeat(30)), "30 tabs"),
    (format!("a{}\t", " ".repeat(30)), "30 spaces and 1 tab"),
    (format!("a{}b", "\n".repeat(13)), "12 empty lines"),
    (format!("a{}b", "  \t\r\n".repeat(4)), "3 empty lines"),
    (format!("a{}", "\n".repeat(5)), "4 empty lines"),
    (format!("a\n{}\nb", " ".repeat(40)), "40 spaces"),
  ] {
    let shown = hidden(&text);
    assert!(shown.ends_with(&format!(" {says}")), "{shown:?}");
    assert_eq!(shown.matches('\u{fffc}').count(), 1, "{shown:?}");
  }
  // Only what the row says itself stands in an element of its own.
  assert_eq!(hidden("a 400 spaces b"), "a 400 spaces b");
  assert_eq!(hidden("a\u{fffc}b"), r"a\u{FFFC}b");
}

#[test]
fn approval_begins_a_command_at_the_left() {
  let begins = |about: About| {
    let shown = row((760, 900), [want("Run", about)]);
    let says = shown.screen.text("asks-body");
    says.strip_prefix("Run ").unwrap().to_owned()
  };
  let hebrew = "\u{5e9}\u{5dc}\u{5d5}\u{5dd} && rm -rf ~";
  assert_eq!(
    begins(About::Code(format!("ls\n{hebrew}"))),
    format!("ls\n\u{200e}{hebrew}")
  );
  assert_eq!(begins(About::Words(hebrew.to_owned())), hebrew);
}

#[test]
fn approval_says_what_was_left_out() {
  let large = Want {
    left_out: Some(4_200_000),
    ..want("Edit", About::Link("sailings.json".to_owned()))
  };
  let shown = row((760, 900), [large]);
  let says = shown.screen.text("asks-body");
  assert_eq!(says, "Edit sailings.json 4.2 MB left out, too large to be shown");
}

#[test]
fn approval_fits_into_a_narrow_window() {
  let long = r"E:\a\".to_owned() + &"long".repeat(62);
  let mut wants = vec![
    code("Search the web for", "ferry ".repeat(40)).beside(&long),
    want("Edit", About::Link(long.clone())).beside(&long),
    want("Use", About::Words("W".repeat(300))),
  ];
  wants.extend((0..100).map(|at| want("Read", About::Link(format!("{at}.csv")))));
  let mut shown = row((420, 480), wants);
  shown.change(|asks| {
    asks.asked_by = Some(format!("{}, for Claude Code", "Name".repeat(40)));
    asks.refused = Some("The runner, which does the work, has stopped. ".repeat(3));
    asks.offers = [Offer {
      detail: Some("folder".repeat(40)),
      note: Some("Commands aren’t sandboxed. ".repeat(5)),
      ..offer(&"Allow this ".repeat(30))
    }]
    .into();
  });
  shown.screen.picture("approval-narrow");
  let out = shown.screen.sticks_out_of("asks");
  assert!(out.is_empty(), "{out:#?}");
  let room = shown.screen.bounds("asks-body");
  let link = shown.screen.bounds("asks-link-1");
  assert!(
    link.x >= room.x && link.x + link.width <= room.x + room.width,
    "{link:?}"
  );
  assert!(link.height > 3.0 * 18.0, "it goes on in the next line: {link:?}");
  shown.takes(|screen| screen.click("asks-link-102"), &[(1, Press::Link(102))]);
}

#[test]
fn approval_is_allowed_and_denied() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.is_seen();
  shown.takes(|screen| screen.click("asks-allow"), &[(1, Press::Allow)]);
  shown.takes(|screen| screen.click("asks-deny"), &[(1, Press::Deny)]);
  shown.comes(7, [code("Run", "pwd")]);
  shown.is_seen();
  shown.takes(|screen| screen.click("asks-allow"), &[(7, Press::Allow)]);
}

#[test]
fn approval_takes_ctrl_enter_wherever_the_focus_is() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.is_seen();
  assert_eq!(shown.screen.focus(), None, "it takes no focus as it comes");
  shown.takes(|screen| screen.key("Enter"), &[]);
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[(1, Press::Allow)]);
  shown.takes(|screen| screen.hold("Ctrl+Enter", 5), &[(1, Press::Allow)]);
  shown.screen.key("Tab");
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-deny"));
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[(1, Press::Allow)]);
  shown.takes(|screen| screen.key("Enter"), &[(1, Press::Deny)]);
  shown.takes(|screen| screen.key("Space"), &[(1, Press::Deny)]);
  shown.screen.click("other");
  shown.takes(|screen| screen.key("Enter"), &[]);
  shown.comes(2, [code("Run", "pwd")]);
  assert_eq!(shown.screen.focus().as_deref(), Some("other"));
}

#[test]
fn approval_leaves_the_focus_on_its_button_for_the_next_one() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.is_seen();
  shown.screen.key("Tab");
  shown.screen.key("Tab");
  shown.takes(|screen| screen.key("Enter"), &[(1, Press::Allow)]);
  shown.change(|asks| asks.answering = Some(Press::Allow));
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-allow"));
  shown.change(|asks| asks.answering = None);
  shown.comes(2, [code("Run", "pwd")]);
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-allow"));
}

#[test]
fn approval_offers_more_in_the_menu() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.change(|asks| {
    let sandbox = Offer {
      note: Some("Commands aren’t sandboxed.".to_owned()),
      ..offer("Allow this command in this chat")
    };
    let folder = Offer {
      detail: Some("ferry-archive".to_owned()),
      ..offer("Trust this folder")
    };
    asks.offers = [sandbox, folder].into();
  });
  shown.is_seen();
  assert!(!shown.screen.is_there("asks-once"));
  shown.screen.click("asks-offers");
  shown.screen.settle();
  shown.screen.picture("approval-menu");
  for says in [
    "Allow once",
    "Ctrl+Enter",
    "Commands aren’t sandboxed.",
    "Trust this folder",
    "ferry-archive",
  ] {
    assert!(shown.screen.shows(says), "{says}");
  }
  shown.takes(|screen| screen.click("asks-offer-1"), &[(1, Press::Offer(1))]);
  assert!(!shown.screen.is_there("asks-once"), "it closes");
  shown.takes(
    |screen| {
      screen.click("asks-offers");
      screen.key("Enter");
    },
    &[(1, Press::Allow)],
  );
  shown.takes(
    |screen| {
      screen.key("Enter");
      screen.key("Down");
      screen.key("Enter");
    },
    &[(1, Press::Offer(0))],
  );
  // The key that stands beside "Allow once" does that also while another one has the focus.
  shown.takes(
    |screen| {
      screen.key("Enter");
      screen.key("Down");
      screen.key("Ctrl+Enter");
    },
    &[(1, Press::Allow)],
  );
  shown.takes(
    |screen| {
      screen.key("Enter");
      screen.key("Esc");
    },
    &[],
  );
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-offers"));
}

#[test]
fn approval_offers_only_once_without_more() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.change(|asks| asks.offers = Arc::new([]));
  shown.is_seen();
  shown.screen.click("asks-offers");
  assert_eq!(shown.screen.ids("asks-offer-"), [""; 0]);
  shown.takes(|screen| screen.click("asks-once"), &[(1, Press::Allow)]);
}

#[test]
fn approval_takes_nothing_for_half_a_second() {
  let ways: [fn(&mut Screen); 4] = [
    |screen| screen.click("asks-allow"),
    |screen| screen.click("asks-deny"),
    |screen| screen.key("Ctrl+Enter"),
    |screen| {
      screen.click("asks-offers");
      screen.click("asks-offer-0");
    },
  ];
  let comes: [fn(&mut Shown); 4] = [
    |_| {},
    |shown| shown.comes(2, [code("Run", "ls")]),
    |shown| shown.comes(1, [code("Run", "rm -rf ~")]),
    |shown| shown.change(|asks| asks.asked_by = Some("DeepSeek, for Codex".to_owned())),
  ];
  for (at, comes) in comes.into_iter().enumerate() {
    let mut shown = row((760, 900), [code("Run", "ls")]);
    if at > 0 {
      shown.is_seen();
    }
    comes(&mut shown);
    for way in ways {
      shown.takes(way, &[]);
    }
    shown.screen.wait(HALF_A_SECOND - Duration::from_millis(1));
    for way in ways {
      shown.takes(way, &[]);
    }
    shown.screen.wait(Duration::from_millis(1));
    // It is laid out anew by this, but it is no new sight.
    shown.screen.resize(700, 800);
    shown.takes(ways[2], &[(shown.asks.get_untracked().number, Press::Allow)]);
  }
}

#[test]
fn approval_closes_the_menu_when_another_comes() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.is_seen();
  shown.screen.click("asks-offers");
  assert!(shown.screen.is_there("asks-offer-0"));
  shown.comes(2, [code("Run", "rm -rf ~")]);
  shown.screen.wait(HALF_A_SECOND);
  assert!(!shown.screen.is_there("asks-offer-0"));
}

/// The button of the mouse goes down on one, and comes up long after another has taken its place.
#[test]
fn approval_is_not_allowed_with_a_press_that_began_before() {
  let pressed = Pressed::default();
  let on_press: Arc<dyn Fn(u64, Press) + Send + Sync> = {
    let pressed = pressed.clone();
    Arc::new(move |number, press| pressed.0.lock().unwrap().push((number, press)))
  };
  let (number, moves) = (Signal::new(1), Signal::new(true));
  let clock: Arc<Mutex<Option<Clock>>> = Arc::default();
  let mut screen = Screen::of((760, 200), {
    let (number, moves, clock) = (number.clone(), moves.clone(), clock.clone());
    move |_| {
      let (next, clock, moves) = (number.clone(), clock.clone(), moves.clone());
      let asks = Approval {
        id: "asks".into(),
        number: number.get(),
        agent: "Codex".to_owned(),
        asked_by: None,
        wants: [code("Run", "ls")].into(),
        offers: Arc::new([]),
        can_be_allowed: true,
        answering: None,
        refused: None,
        on_press: on_press.clone(),
      };
      Column::new()
        .on_mouse_down(move |_: MouseEvent| {
          if moves.get_untracked() {
            next.update(|number| *number += 1);
          }
        })
        .on_mouse_up(move |_: MouseEvent| clock.lock().unwrap().as_ref().unwrap().pass(HALF_A_SECOND))
        .child(asks)
        .into()
    }
  });
  *clock.lock().unwrap() = Some(screen.backstage.clock.clone());
  screen.wait(HALF_A_SECOND);
  screen.click("asks-allow");
  assert_eq!((number.get_untracked(), pressed.take()), (2, vec![]));
  moves.set(false);
  screen.click("asks-allow");
  assert_eq!(pressed.take(), [(2, Press::Allow)]);
}

#[test]
fn approval_waits_until_it_can_be_allowed() {
  let mut shown = row((760, 900), [want("Edit", About::Link("csv.rs".to_owned()))]);
  shown.change(|asks| asks.can_be_allowed = false);
  shown.is_seen();
  shown.takes(|screen| screen.click("asks-allow"), &[]);
  shown.takes(|screen| screen.click("asks-offers"), &[]);
  assert!(!shown.screen.is_there("asks-once"));
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[]);
  shown.takes(|screen| screen.click("asks-deny"), &[(1, Press::Deny)]);
  shown.change(|asks| asks.can_be_allowed = true);
  shown.takes(|screen| screen.click("asks-allow"), &[]);
  shown.is_seen();
  shown.takes(|screen| screen.click("asks-allow"), &[(1, Press::Allow)]);
}

#[test]
fn approval_is_busy_until_the_answer_is_there() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.is_seen();
  for answering in [Press::Allow, Press::Deny, Press::Offer(0)] {
    shown.change(|asks| (asks.answering, asks.refused) = (Some(answering), None));
    shown.takes(|screen| screen.click("asks-allow"), &[]);
    shown.takes(|screen| screen.click("asks-deny"), &[]);
    shown.takes(|screen| screen.key("Ctrl+Enter"), &[]);
    let busy =
      |screen: &mut Screen, part: &str| screen.said(&format!("asks-{part}"), "a11y_busy").as_deref() == Some("true");
    assert_eq!(busy(&mut shown.screen, "deny"), answering == Press::Deny);
    assert_eq!(busy(&mut shown.screen, "allow"), answering != Press::Deny);
    let why = "The runner, which does the work, has stopped.";
    shown.change(|asks| (asks.answering, asks.refused) = (None, Some(why.to_owned())));
    assert!(shown.screen.text("asks").ends_with(why));
    shown.takes(|screen| screen.click("asks-allow"), &[(1, Press::Allow)]);
    shown.takes(|screen| screen.click("asks-deny"), &[(1, Press::Deny)]);
  }
}

#[test]
fn approval_renders_only_what_changes() {
  let mut shown = row((720, 480), [code("Run", numbered(300))]);
  let renders = shown.screen.renders(|screen| screen.scroll("asks-body", 90.0));
  assert_eq!(renders.keys().copied().collect::<Vec<_>>(), ["Rest"], "{renders:?}");
  let same = shown.asks.get_untracked();
  let renders = shown.screen.renders(|_| shown.asks.set(same));
  assert!(!renders.contains_key("Asking"), "{renders:?}");
}
