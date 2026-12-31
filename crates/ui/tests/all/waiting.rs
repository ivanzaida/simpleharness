use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::later::{End, Every, Times};
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::reply::{self, Pressed};
use simpleharness_ui::screen::time;
use simpleharness_ui::theme::Shade;
use simpleharness_ui::waiting::{Goes, Holds, Message, Missed, OnPress, Press, Sender, UnreadLine, Waiting};

use crate::controls::Paper;
use crate::drawn::symbols;
use crate::support::Screen;

const WIDTH: u32 = 656;
const ROW: f32 = 36.0;
const CLAUDE: &str = "Claude Code";
const CODEX: &str = "Codex";
const RESTS: Duration = Duration::from_secs(2);
const CTRL_ENTER: &str = if cfg!(target_os = "macos") {
  "⌘↩"
} else {
  "Ctrl+Enter"
};
const REST: Duration = Duration::from_millis(600);

fn message(number: u64, agent: &str, words: &str, goes: Goes) -> Message {
  Message {
    number,
    agent: agent.to_owned(),
    words: words.to_owned(),
    pictures: 0,
    from: None,
    can_go_now: matches!(goes, Goes::NotSent { .. }),
    goes,
  }
}

fn after_claude() -> Goes {
  Goes::AfterTurn {
    agent: CLAUDE.to_owned(),
  }
}

#[derive(Clone)]
struct List {
  messages: Signal<Vec<Message>>,
  pressed: Arc<Mutex<Vec<(u64, Press)>>>,
  links: Arc<Mutex<Vec<Pressed>>>,
  is_removed_at_once: bool,
  ctrl_enter: Signal<Option<u64>>,
}

impl List {
  fn of(messages: Vec<Message>) -> Self {
    Self {
      messages: Signal::new(messages),
      pressed: Arc::default(),
      links: Arc::default(),
      is_removed_at_once: false,
      ctrl_enter: Signal::new(None),
    }
  }

  fn many(many: u64) -> Self {
    let words = |number| format!("The message with the number {number}.");
    Self::of(
      (1..=many)
        .map(|number| message(number, CLAUDE, &words(number), Goes::AfterStep))
        .collect(),
    )
  }

  fn drawn(&self) -> impl Fn() -> Element + Send + Sync + 'static {
    let (messages, on_press) = (self.messages.clone(), self.on_press());
    let (links, ctrl_enter) = (self.links.clone(), self.ctrl_enter.clone());
    let on_link: reply::OnPress = Arc::new(move |link| links.lock().unwrap().push(link));
    move || {
      let waiting = Waiting {
        id: "waiting".into(),
        messages: messages.get().into(),
        ctrl_enter_sends: ctrl_enter.get(),
        moves: true,
        on_press: on_press.clone(),
        on_link: on_link.clone(),
      };
      let below = Row::new().child(quiet("Below").id("below").on_click(|_| {}));
      Column::new().child(Element::from(waiting)).child(below).into()
    }
  }

  fn on_press(&self) -> OnPress {
    let own = self.clone();
    Arc::new(move |number, press| {
      own.pressed.lock().unwrap().push((number, press));
      if own.is_removed_at_once {
        own.loses(number);
      }
    })
  }

  fn loses(&self, number: u64) {
    self
      .messages
      .update(|messages| messages.retain(|message| message.number != number));
  }

  fn screen(&self, width: u32) -> Screen {
    let drawn = self.drawn();
    let mut screen = Screen::of((width, 400), move |_| drawn());
    screen.settle();
    screen
  }

  fn taken(&self) -> Vec<(u64, Press)> {
    std::mem::take(&mut self.pressed.lock().unwrap())
  }
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  screen.text(id).replace(is_symbol, "").trim().to_owned()
}

fn top(screen: &mut Screen, number: u64) -> f32 {
  screen.bounds(&format!("waiting-{number}")).y
}

#[test]
fn waiting_messages_are_as_large_as_drawn() {
  for (many, height) in [(1, 44.0), (2, 80.0), (3, 116.0), (4, 126.0), (9, 126.0)] {
    let mut screen = List::many(many).screen(WIDTH);
    let card = screen.bounds("waiting");
    assert_eq!((card.width, card.height), (WIDTH as f32, height), "{many}");
  }
  let not_sent = Goes::NotSent { why: None };
  let list = List::of(vec![message(1, CODEX, "Review the change.", not_sent)]);
  let mut screen = list.screen(WIDTH);
  let row = screen.bounds("waiting-1");
  assert_eq!((row.y, row.height), (4.0, ROW));
  let centers = ["send", "change", "remove"].map(|name| {
    let button = screen.bounds(&format!("waiting-1-{name}"));
    assert_eq!((button.width, button.height), (28.0, 28.0));
    assert_eq!(button.center().1, row.center().1);
    WIDTH as f32 - button.center().0
  });
  assert_eq!(centers, [74.0, 46.0, 18.0]);
  let drawn = symbols(&mut screen, "waiting-1");
  let soft = Shade::Soft.value(Theme::Dark);
  let signs: Vec<_> = drawn.iter().rev().take(3).map(|sign| (sign.size, sign.color)).collect();
  assert_eq!(signs, [(14.0, soft); 3]);
}

#[test]
fn waiting_messages_follow_the_theme() {
  let list = List::of(vec![
    message(1, CLAUDE, "Keep the old test.", Goes::AfterStep),
    message(2, CODEX, "Review the change.", Goes::NotSent { why: None }),
  ]);
  let mut paper = Paper::of(Theme::Dark, list.drawn());
  paper.follows_the_theme();
}

#[test]
fn waiting_messages_say_when_they_go() {
  let told = "The limit of this account is used up.";
  let list = List::of(vec![
    message(1, CLAUDE, "Keep the old test.", Goes::Now),
    message(2, CLAUDE, "Keep the old test.", Goes::AfterStep),
    message(3, CODEX, "Keep the old test.", after_claude()),
  ]);
  let mut screen = list.screen(WIDTH);
  for (number, goes) in [(1, "now"), (2, "after this step"), (3, "when Claude Code is done")] {
    let says = says(&screen, &format!("waiting-{number}"));
    assert!(says.starts_with("Keep the old test.") && says.ends_with(goes), "{says}");
  }
  assert!(!screen.shows("not sent"));
  assert!(screen.is_there("waiting-3-change") && !screen.is_there("waiting-3-send"));

  let not_sent = Goes::NotSent { why: Some(told.into()) };
  list
    .messages
    .set(vec![message(3, CODEX, "Keep the old test.", not_sent)]);
  screen.settle();
  assert!(says(&screen, "waiting-3").ends_with("not sent"));
  assert!(screen.is_there("waiting-3-send"));
  assert!(!screen.shows(told));
  let (arrow, row) = (screen.bounds("waiting-3-send"), screen.bounds("waiting-3"));
  screen.hover_at(arrow.x - 12.0, row.center().1);
  screen.wait(Duration::from_secs(1));
  assert!(screen.shows(told));
}

#[test]
fn waiting_messages_stand_on_one_line() {
  let hundred = "One line of a hundred.\n".repeat(100);
  let list = List::of(vec![
    message(1, CLAUDE, &hundred, Goes::AfterStep),
    Message {
      pictures: 2,
      ..message(2, CODEX, "  \n Which one\n\n is it? ", after_claude())
    },
    Message {
      pictures: 1,
      ..message(3, CLAUDE, "", Goes::AfterStep)
    },
  ]);
  for width in [WIDTH, 320] {
    let mut screen = list.screen(width);
    assert_eq!(screen.bounds("waiting").height, 116.0);
    for number in 1..=3 {
      let id = format!("waiting-{number}");
      assert!(screen.sticks_out_of(&id).is_empty(), "{number} at {width}");
    }
    let second = says(&screen, "waiting-2");
    assert!(
      second.contains("Which one is it?") && second.contains("2 pictures"),
      "{second}"
    );
    assert!(says(&screen, "waiting-3").starts_with("1 picture"));
    assert_eq!(
      screen.label("waiting-2-remove"),
      "Remove the message that waits: Which one is it?"
    );
    assert_eq!(
      screen.label("waiting-3-change"),
      "Change the message that waits: 1 picture"
    );
  }
}

#[test]
fn waiting_messages_scroll_and_the_newest_is_in_view() {
  let list = List::many(3);
  let mut screen = list.screen(WIDTH);
  for number in 4..=6 {
    list.messages.update(|messages| {
      messages.push(message(number, CLAUDE, "One more.", Goes::AfterStep));
    });
    screen.settle();
    assert!(screen.in_view(&format!("waiting-{number}")));
    assert!(!screen.in_view(&format!("waiting-{}", number - 3)));
  }
  screen.scroll("waiting", -300.0);
  assert!(screen.in_view("waiting-1"));
  list.loses(5);
  screen.settle();
  assert!(screen.in_view("waiting-1"), "nothing new has come");
}

fn planned(next: &str, every: Option<Every>, end: Option<End>) -> Goes {
  let times = Times {
    next: time(next),
    every,
    clock: next[11..].to_owned(),
    end,
  };
  Goes::Planned { times }
}

#[test]
fn waiting_and_planned_messages_end_file_quotes_at_line_breaks() {
  let page = "https://example.org/";
  let text = format!("var s = @\"first line\n{page}\";\r\n  \r\n @\"notes https://example.org/other\"");
  let list = List::of(vec![
    message(1, CLAUDE, &text, Goes::AfterStep),
    message(2, CODEX, &text, planned("2026-03-12 18:30", None, None)),
  ]);
  let mut screen = list.screen(WIDTH);
  for id in ["waiting-1", "waiting-2"] {
    let link = format!("{id}-page-0");
    assert_eq!(screen.label(&link), page);
    assert!(!screen.is_there(&format!("{id}-page-1")));
    screen.click(&link);
  }
  let pressed = Pressed::Page(page.parse().unwrap());
  assert_eq!(*list.links.lock().unwrap(), [pressed.clone(), pressed]);
}

#[test]
fn waiting_and_planned_messages_keep_their_addresses() {
  let list = List::of(vec![
    message(
      1,
      CLAUDE,
      "See https://example.org/(@src/a.rs). @src/b.rs",
      Goes::AfterStep,
    ),
    message(
      2,
      CODEX,
      "http://localhost:3000",
      planned("2026-03-12 18:30", None, None),
    ),
  ]);
  let mut screen = list.screen(WIDTH);
  let page = "https://example.org/(@src/a.rs)";
  assert_eq!(screen.label("waiting-1-page-0"), page);
  assert_eq!(screen.label("waiting-2-page-0"), "http://localhost:3000");
  screen.click("waiting-1-page-0");
  screen.click("waiting-1-page-0-beside");
  screen.click("waiting-2-page-0");
  assert_eq!(
    *list.links.lock().unwrap(),
    [
      Pressed::Page(page.parse().unwrap()),
      Pressed::PageBeside(page.parse().unwrap()),
      Pressed::Page("http://localhost:3000/".parse().unwrap()),
    ]
  );
  assert!(list.pressed.lock().unwrap().is_empty());
  assert!(!screen.is_there("waiting-2-page-0-beside"));
  let mut screen = list.screen(320);
  screen.picture("waiting-addresses");
  assert_eq!(screen.sticks_out_of("waiting"), [""; 0]);
}

#[test]
fn waiting_messages_that_are_planned_or_missed_say_when_and_fit_into_little_room() {
  let missed = |why| Goes::Missed {
    was_for: time("2026-03-06 18:30"),
    why,
  };
  let end = End {
    last: time("2026-03-12 17:20"),
    times_left: 6,
  };
  let look = "Look at the log of the nightly import and mend what broke.";
  let of = |number, goes| Message {
    can_go_now: true,
    ..message(number, CLAUDE, look, goes)
  };
  let list = List::of(vec![
    of(1, missed(Some(Missed::ComputerWasOff))),
    of(2, missed(None)),
    of(3, planned("2026-03-12 14:50", Some(Every::Minutes(30)), Some(end))),
    of(4, planned("2026-03-13 09:00", Some(Every::Weekday), None)),
    of(5, planned("2026-03-12 18:30", None, None)),
  ]);
  let with_the_next = [
    "every 30 minutes, next at 14:50",
    "every weekday at 9:00, next tomorrow",
  ];
  let without = ["every 30 minutes", "every weekday at 9:00"];
  for (width, [often, weekdays]) in [(WIDTH, with_the_next), (320, without)] {
    let mut screen = list.screen(width);
    let expected = [
      "was for Friday at 18:30, not sent",
      "was for Friday at 18:30, not sent",
      often,
      weekdays,
      "today at 18:30",
    ];
    let right = screen.bounds("waiting-1-remove").x;
    for (number, says_when) in (1..).zip(expected) {
      let row = format!("waiting-{number}");
      let said = says(&screen, &row);
      assert!(said.ends_with(says_when), "{said}");
      assert!(screen.sticks_out_of(&row).is_empty(), "{number} at {width}");
      assert_eq!(screen.bounds(&format!("{row}-remove")).x, right, "{number} at {width}");
    }
    for (id, tip) in [
      ("waiting-1-remove", "Remove this one"),
      ("waiting-3-remove", "Stop repeating"),
      ("waiting-1-send", "Send now"),
    ] {
      screen.leave();
      screen.hover(id);
      screen.wait(REST);
      assert!(screen.shows(tip), "{id}");
    }
    assert_eq!(
      screen.label("waiting-4-remove"),
      format!("Stop repeating the message: {look}")
    );
  }
}

#[test]
fn waiting_messages_that_are_planned_come_into_view_where_they_stand() {
  let at = |number: u64| planned(&format!("2026-03-12 18:{number:02}"), None, None);
  let first = [1, 2].map(|number| message(number, CLAUDE, "One.", Goes::AfterStep));
  let later = (10..20).map(|number| message(number, CLAUDE, "Later.", at(number)));
  let list = List::of(first.into_iter().chain(later).collect());
  let mut screen = list.screen(WIDTH);
  assert!(screen.in_view("waiting-1") && !screen.in_view("waiting-15"));
  let mut comes = |before: usize, number: u64, goes: Goes| {
    list
      .messages
      .update(|messages| messages.insert(before, message(number, CLAUDE, "New.", goes)));
    screen.settle();
    assert!(screen.in_view(&format!("waiting-{number}")), "{number}");
  };
  comes(8, 40, at(15));
  comes(2, 41, Goes::AfterStep);
  comes(13, 42, at(59));
}

#[test]
fn waiting_messages_can_be_sent_changed_and_removed() {
  let goes = || Goes::NotSent { why: None };
  let list = List::of(vec![
    message(4, CLAUDE, "Keep the old test.", goes()),
    message(7, CODEX, "Review the change.", goes()),
  ]);
  let mut screen = list.screen(WIDTH);
  screen.click("waiting-4-send");
  screen.click("waiting-7-change");
  screen.click("waiting-7-remove");
  assert_eq!(
    list.taken(),
    [(4, Press::SendNow), (7, Press::Change), (7, Press::Remove)]
  );
  screen.click("below");
  let mut passed = Vec::new();
  for _ in 0..6 {
    screen.key("Shift+Tab");
    passed.extend(screen.focus());
  }
  assert_eq!(
    passed,
    [
      "waiting-7-remove",
      "waiting-7-change",
      "waiting-7-send",
      "waiting-4-remove",
      "waiting-4-change",
      "waiting-4-send"
    ]
  );
  screen.key("Enter");
  assert_eq!(list.taken(), [(4, Press::SendNow)]);
}

#[test]
fn waiting_messages_do_not_move_under_the_pointer() {
  let list = List {
    is_removed_at_once: true,
    ..List::many(3)
  };
  let mut screen = list.screen(WIDTH);
  let (first, second) = (top(&mut screen, 1), top(&mut screen, 2));
  let at = screen.bounds("waiting-3-remove").center();
  screen.click("waiting-3-remove");
  screen.settle();
  assert_eq!((top(&mut screen, 1), top(&mut screen, 2)), (first, second));
  screen.wait(DOUBLE * 2);
  screen.hover_at(at.0 + 1.0, at.1);
  screen.click_at(at.0, at.1, lurq::app::events::MouseButton::Left, 1);
  assert_eq!(list.taken(), [(3, Press::Remove)], "there is nothing in its place");
  assert_eq!(screen.bounds("waiting").height, 116.0);

  list.loses(1);
  screen.settle();
  assert_eq!(top(&mut screen, 2), second, "the agent has taken one");
  screen.hover("below");
  assert_eq!(screen.bounds("waiting").height, 44.0);
  assert_eq!(top(&mut screen, 2), 4.0);

  let height = |screen: &mut Screen| screen.bounds("waiting").height;
  screen.click("waiting-2-remove");
  screen.settle();
  assert_eq!(height(&mut screen), 44.0, "it was the last one");
  screen.wait(RESTS);
  assert_eq!(height(&mut screen), 0.0);
  screen.hover_at(1.0, 390.0);
  list.messages.set(List::many(2).messages.get_untracked());
  screen.settle();
  list.loses(1);
  screen.settle();
  assert_eq!(height(&mut screen), 44.0, "the pointer is no longer over them");
}

#[test]
fn waiting_messages_close_up_under_a_pointer_that_has_been_forgotten() {
  let list = List::many(3);
  let mut screen = list.screen(WIDTH);
  screen.hover("waiting-2-remove");
  screen.wait(RESTS);
  list.loses(1);
  screen.settle();
  assert_eq!(screen.bounds("waiting").height, 116.0);
  screen.wait(RESTS / 2);
  let (x, y) = screen.bounds("waiting-2-change").center();
  screen.hover_at(x, y);
  screen.wait(RESTS / 2);
  assert_eq!(screen.bounds("waiting").height, 116.0, "it was moved meanwhile");
  screen.wait(RESTS);
  assert_eq!(screen.bounds("waiting").height, 80.0);
}

#[test]
fn waiting_messages_that_come_back_take_their_empty_place() {
  let list = List::many(3);
  let mut screen = list.screen(WIDTH);
  let before = list.messages.get_untracked();
  screen.hover("waiting-2-change");
  list.loses(2);
  screen.settle();
  list
    .messages
    .update(|messages| messages.push(message(4, CODEX, "A new one.", Goes::AfterStep)));
  screen.settle();
  let last = message(4, CODEX, "A new one.", Goes::AfterStep);
  list.messages.set(before.into_iter().chain([last]).collect());
  screen.settle();
  let tops: Vec<f32> = (1..=4).map(|number| top(&mut screen, number)).collect();
  let steps: Vec<f32> = tops.windows(2).map(|pair| pair[1] - pair[0]).collect();
  assert_eq!(steps, [ROW; 3]);
}

#[test]
fn waiting_message_that_goes_with_the_focus_gives_it_to_no_other() {
  let list = List::many(3);
  let mut screen = list.screen(WIDTH);
  screen.click("below");
  for _ in 0..4 {
    screen.key("Shift+Tab");
  }
  assert_eq!(screen.focus().as_deref(), Some("waiting-2-change"));
  list.loses(2);
  screen.settle();
  screen.key("Enter");
  assert_eq!(list.taken(), [], "it was meant for the one that has gone");
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("waiting-1-change"));
  list.messages.set(Vec::new());
  screen.settle();
  assert_eq!(screen.bounds("waiting").height, 0.0);
  screen.key("Enter");
  assert_eq!(list.taken(), []);
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("below"));
}

#[test]
fn waiting_message_that_is_asked_back_hears_no_press_until_it_is_sure_who_has_it() {
  let list = List::of(vec![
    message(1, CLAUDE, "Keep the old test.", Goes::NotSent { why: None }),
    message(2, CLAUDE, "And the new one.", Goes::AfterStep),
  ]);
  let mut screen = list.screen(WIDTH);
  let places =
    |screen: &mut Screen| ["change", "remove"].map(|name| screen.bounds(&format!("waiting-1-{name}")).center());
  let before = places(&mut screen);
  screen.click("waiting-1-remove");
  assert_eq!(list.taken(), [(1, Press::Remove)]);
  let agent = CLAUDE.to_owned();
  list.messages.update(|messages| {
    messages[0].goes = Goes::Asked { agent };
    messages[0].can_go_now = false;
  });
  screen.settle();
  assert!(says(&screen, "waiting-1").ends_with("asking if Claude Code has it"));
  assert_eq!(places(&mut screen), before);
  screen.key("Enter");
  screen.wait(DOUBLE);
  for name in ["change", "remove"] {
    screen.click(&format!("waiting-1-{name}"));
  }
  assert_eq!(list.taken(), []);
  screen.click("waiting-2-change");
  assert_eq!(list.taken(), [(2, Press::Change)]);
}

#[test]
fn waiting_messages_render_only_what_changes() {
  let list = List::many(3);
  let mut screen = list.screen(WIDTH);
  let renders = screen.renders(|_| {
    list
      .messages
      .update(|messages| messages[1].goes = Goes::NotSent { why: None });
  });
  assert_eq!(renders.get("Row"), Some(&1), "{renders:?}");
}

#[test]
fn waiting_messages_of_others_say_who_wrote_and_only_those_of_a_chat_can_be_removed() {
  let from = |number, sender| Message {
    from: Some(sender),
    ..message(number, CLAUDE, "Which year is it for?", Goes::AfterStep)
  };
  let list = List::of(vec![
    from(1, Sender::Chat("Winter timetable".into())),
    from(2, Sender::Helper("winter".into())),
  ]);
  for width in [WIDTH, 320] {
    let mut screen = list.screen(width);
    for (id, who) in [("waiting-1", "Winter timetable"), ("waiting-2", "winter")] {
      let shown = says(&screen, id);
      assert!(shown.contains(who) && shown.contains("Which year"), "{shown}");
      assert!(screen.sticks_out_of(id).is_empty(), "{id} at {width}");
      assert!(!screen.is_there(&format!("{id}-change")));
    }
    assert!(!screen.is_there("waiting-2-remove"));
    screen.click("waiting-1-remove");
    assert_eq!(list.taken(), [(1, Press::Remove)]);
  }
}

#[test]
fn waiting_messages_name_the_key_at_the_one_arrow_that_it_presses() {
  let steers = |number, words| Message {
    can_go_now: true,
    ..message(number, CLAUDE, words, after_claude())
  };
  let not_sent = message(3, CODEX, "Review it.", Goes::NotSent { why: None });
  let list = List::of(vec![steers(1, "Run it."), steers(2, "Then push."), not_sent]);
  list.ctrl_enter.set(Some(1));
  let mut screen = list.screen(WIDTH);
  let keys = CTRL_ENTER;
  let labels = |screen: &mut Screen| [1, 2, 3].map(|number| screen.label(&format!("waiting-{number}-send")));
  assert_eq!(
    labels(&mut screen),
    [
      format!("Steer with the message, {keys}: Run it."),
      "Steer with the message: Then push.".to_owned(),
      "Send the message now: Review it.".to_owned(),
    ]
  );
  screen.hover("waiting-1-send");
  screen.wait(REST);
  assert!(screen.shows(&format!("Steer, {keys}")));

  list.ctrl_enter.set(Some(3));
  screen.settle();
  assert_eq!(
    labels(&mut screen),
    [
      "Steer with the message: Run it.".to_owned(),
      "Steer with the message: Then push.".to_owned(),
      format!("Send the message now, {keys}: Review it."),
    ]
  );
  screen.hover("waiting-3-send");
  screen.wait(REST);
  assert!(screen.shows(&format!("Send now, {keys}")));
}

#[test]
fn unread_message_says_what_it_waits_for_and_can_still_be_changed() {
  for (asking, held, says) in [
    (false, None, "Claude Code hasn’t read this yet"),
    (
      false,
      Some(Holds::Page),
      "Claude Code reads this when the script in the page is over",
    ),
    (
      false,
      Some(Holds::Computer),
      "Claude Code reads this when its script on the computer is over",
    ),
    (
      false,
      Some(Holds::Search),
      "Claude Code reads this when its search of the web is over",
    ),
    (
      false,
      Some(Holds::Site),
      "Claude Code reads this when the page from the web is there",
    ),
    (
      false,
      Some(Holds::Command("/release".into())),
      "Claude Code reads this when /release is over",
    ),
    (
      false,
      Some(Holds::Server("github".into())),
      "Claude Code reads this when github has answered",
    ),
    (
      false,
      Some(Holds::Question),
      "Claude Code reads this once you have answered",
    ),
    (true, Some(Holds::Page), "asking if Claude Code has it"),
  ] {
    let pressed: Arc<Mutex<Vec<(u64, Press)>>> = Arc::default();
    let on_press: OnPress = {
      let pressed = pressed.clone();
      Arc::new(move |number, press| pressed.lock().unwrap().push((number, press)))
    };
    let mut screen = Screen::of((WIDTH, 100), move |_| {
      Column::new()
        .child(Element::from(UnreadLine {
          number: 7,
          agent: CLAUDE.into(),
          asking,
          held: held.clone(),
          on_press: on_press.clone(),
        }))
        .into()
    });
    screen.settle();
    assert!(screen.text("unread-7").starts_with(says), "{says}");
    screen.click("unread-7-change");
    let expected = if asking { vec![] } else { vec![(7, Press::Change)] };
    assert_eq!(*pressed.lock().unwrap(), expected, "{says}");
  }
}
