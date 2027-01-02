use std::sync::{Arc, Mutex};

use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::mail::{Asks, AsksYou, Became, Leads, Message, Name, Press, Pressed, Writer, brief};

use crate::support::Screen;

const WIDTH: u32 = 720;
const WINTER: &str = "Winter timetable";

fn long(lines: usize) -> String {
  (1..=lines).map(|line| format!("line {line}\n")).collect()
}

#[test]
fn mail_brief_shows_all_of_a_text_and_scrolls_a_long_one() {
  for (says, width) in [
    ("Is the feed done?".to_owned(), WIDTH),
    (long(200), WIDTH),
    (long(200), 320),
  ] {
    let expected = says.trim_end().to_owned();
    let mut screen = Screen::of((width, 600), move |_| {
      Column::new()
        .id("all")
        .width(Dimension::Pct(100.0))
        .child(brief("mail", "Wrote to Winter timetable", &says))
        .into()
    });
    screen.settle();
    assert_eq!(screen.text("all"), expected);
    assert_eq!(screen.label("mail"), "Wrote to Winter timetable");
    let shown = screen.bounds("all");
    assert!(shown.height < 400.0, "{}", shown.height);
    assert_eq!(screen.sticks_out_of("all"), Vec::<String>::new());
  }
}

#[test]
fn mail_brief_writes_out_what_hides() {
  let screen = Screen::of((WIDTH, 300), |_| brief("mail", "Wrote", "Read notes\u{202e}txt.exe"));
  assert_eq!(screen.text("mail"), "Read notes\\u{202E}txt.exe");
}

#[derive(Clone)]
struct Card {
  now: Signal<(bool, Option<Press>, Option<&'static str>)>,
  pressed: Arc<Mutex<Vec<Press>>>,
}

impl Card {
  fn new() -> Self {
    Self {
      now: Signal::new((true, None, None)),
      pressed: Arc::default(),
    }
  }

  fn screen(&self, width: u32, asks: Asks) -> Screen {
    let (now, pressed) = (self.now.clone(), self.pressed.clone());
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = Arc::new(move |press| pressed.lock().unwrap().push(press));
    let mut screen = Screen::of((width, 600), move |_| {
      let (can_be_answered, answering, refused) = now.get();
      Element::from(AsksYou {
        id: "asks".into(),
        asks: asks.clone(),
        can_be_answered,
        answering,
        refused: refused.map(Arc::from),
        on_press: on_press.clone(),
      })
    });
    screen.settle();
    screen
  }

  fn taken(&self) -> Vec<Press> {
    std::mem::take(&mut self.pressed.lock().unwrap())
  }
}

fn new_chat(brief: &str) -> Asks {
  Asks::NewChat {
    name: WINTER.into(),
    brief: brief.into(),
    with: ["Claude Code", "Work"].map(Arc::from).into(),
  }
}

#[test]
fn mail_card_asks_and_says_what_was_pressed() {
  let goes_on = Asks::GoesOn { with: WINTER.into() };
  for (asks, says, yes) in [
    (
      goes_on,
      "This chat and Winter timetable have written ten messages to each other without you.",
      "Go on",
    ),
    (
      new_chat("Read the winter feed."),
      "Winter timetable Read the winter feed. Claude Code · Work",
      "Start chat",
    ),
  ] {
    let card = Card::new();
    let mut screen = card.screen(WIDTH, asks);
    let shown = screen.text("asks").replace('\n', " ");
    assert!(shown.contains(says), "{shown}");
    assert_eq!(screen.label("asks-yes"), yes);
    screen.click("asks-no");
    screen.click("asks-yes");
    assert_eq!(card.taken(), [Press::NotNow, Press::Yes]);
  }
}

#[test]
fn mail_card_takes_no_answer_while_one_is_on_its_way_or_nobody_is_there() {
  let card = Card::new();
  let mut screen = card.screen(WIDTH, new_chat("Read the winter feed."));
  for now in [(false, None, None), (true, Some(Press::Yes), None)] {
    card.now.set(now);
    screen.settle();
    screen.click("asks-no");
    screen.click("asks-yes");
    assert_eq!(card.taken(), []);
  }
  card.now.set((true, None, Some("The account is gone.")));
  screen.settle();
  assert!(screen.shows("The account is gone."));
  screen.click("asks-yes");
  assert_eq!(card.taken(), [Press::Yes]);
}

#[test]
fn mail_card_fits_into_little_room_with_a_long_brief() {
  let card = Card::new();
  let mut screen = card.screen(360, new_chat(&long(200)));
  assert_eq!(screen.sticks_out_of("asks"), Vec::<String>::new());
  assert!(screen.bounds("asks").height < 420.0);
}

#[derive(Clone)]
struct Shown {
  is_open: Signal<bool>,
  pressed: Arc<Mutex<Vec<Pressed>>>,
}

impl Shown {
  fn new() -> Self {
    Self {
      is_open: Signal::new(false),
      pressed: Arc::default(),
    }
  }

  fn screen(&self, width: u32, message: impl Fn(Message) -> Message + Send + Sync + 'static) -> Screen {
    let (is_open, pressed) = (self.is_open.clone(), self.pressed.clone());
    let on_press: Arc<dyn Fn(Pressed) + Send + Sync> = Arc::new(move |press| pressed.lock().unwrap().push(press));
    let mut screen = Screen::of((width, 900), move |_| {
      let message = message(Message {
        id: "message".into(),
        from: None,
        to: name(WINTER, Leads::There),
        says: "Is the feed done?".into(),
        became: None,
        untold: None,
        is_open: is_open.get(),
        on_press: on_press.clone(),
      });
      Column::new()
        .id("all")
        .width(Dimension::Pct(100.0))
        .child(Element::from(message))
        .into()
    });
    screen.settle();
    screen
  }

  fn taken(&self) -> Vec<Pressed> {
    std::mem::take(&mut self.pressed.lock().unwrap())
  }
}

fn name(says: &str, leads: Leads) -> Name {
  Name {
    says: says.into(),
    leads,
  }
}

fn codex(leads: Leads) -> Option<Writer> {
  Some(Writer {
    agent: "Codex".into(),
    place: name(WINTER, leads),
  })
}

#[test]
fn mail_tag_and_name_lead_there_unless_the_chat_is_gone() {
  let shown = Shown::new();
  let from = |leads| {
    move |message| Message {
      from: codex(leads),
      to: name("Harbour", leads),
      ..message
    }
  };
  let mut screen = shown.screen(WIDTH, from(Leads::There));
  assert!(screen.shows("Codex") && screen.shows(WINTER) && screen.shows("@Harbour"));
  assert_eq!(screen.label("message"), "From Winter timetable");
  screen.click("message-to");
  screen.click("message-chat");
  assert_eq!(shown.taken(), [Pressed::To, Pressed::Writer]);
  for leads in [Leads::Here, Leads::Nowhere] {
    let mut screen = shown.screen(WIDTH, from(leads));
    assert!(screen.shows("@Harbour"));
    screen.click("message-to");
    screen.click_text(WINTER);
    assert_eq!(shown.taken(), []);
  }
}

#[test]
fn mail_is_copied_with_its_tag_as_text() {
  let mut screen = Shown::new().screen(WIDTH, |message| message);
  let (tag, all) = (screen.bounds("message-to"), screen.bounds("all"));
  let middle = tag.y + tag.height / 2.0;
  screen.drag((all.x + all.width - 2.0, middle), (all.x, middle));
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some("@Winter timetable Is the feed done?"));
}

#[test]
fn mail_keys_press_the_tag_and_the_name_of_the_chat() {
  let shown = Shown::new();
  let mut screen = shown.screen(WIDTH, |message| Message {
    from: codex(Leads::There),
    ..message
  });
  for (id, pressed) in [("message-chat", Pressed::Writer), ("message-to", Pressed::To)] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(id));
    screen.key("Enter");
    assert_eq!(shown.taken(), [pressed]);
  }
}

#[test]
fn mail_shows_eight_lines_of_a_long_message_and_all_of_it_at_a_press() {
  let shown = Shown::new();
  let says = |lines: usize| {
    move |message| Message {
      says: long(lines).into(),
      ..message
    }
  };
  let [one, two, three] = [1, 2, 3].map(|lines| shown.screen(WIDTH, says(lines)).bounds("all").height);
  assert_eq!(two - one, three - two, "the line with the tag is higher");
  let mut eight = shown.screen(WIDTH, says(8));
  assert!(!eight.is_there("message-more"));
  let eight = eight.bounds("all").height;

  let mut screen = shown.screen(WIDTH, says(30));
  assert!(screen.shows("Show more"));
  let more = screen.bounds("message-more").height;
  let all = screen.bounds("all").height;
  assert!((all - eight - more).abs() < 2.0, "{all} {eight} {more}");
  screen.click("message-more");
  assert_eq!(shown.taken(), [Pressed::Folds]);
  shown.is_open.set(true);
  screen.settle();
  assert!(screen.shows("Show less"));
  assert!(screen.bounds("all").height > 3.0 * eight);
  shown.is_open.set(false);
  screen.settle();
  assert!(screen.shows("Show more"));
}

#[test]
fn mail_says_what_became_of_a_message_below_it() {
  let mut screen = Shown::new().screen(WIDTH, |message| Message {
    became: Some(Became {
      says: "Not read yet".into(),
      is_a_fault: false,
    }),
    ..message
  });
  screen.settle();
  assert_eq!(screen.text("message-became"), "Not read yet");
  let tag = screen.bounds("message-to");
  let became = screen.bounds("message-became");
  assert!(
    became.y >= tag.y + tag.height,
    "{became:?} {tag:?} {:?}",
    screen.bounds("all")
  );
}

#[test]
fn mail_cuts_a_long_name_and_shows_it_whole_under_the_pointer() {
  let whole = "every departure ".repeat(12).trim_end().to_owned();
  let of = whole.clone();
  for width in [WIDTH, 320] {
    let of = of.clone();
    let mut screen = Shown::new().screen(width, move |message| Message {
      from: Some(Writer {
        agent: "Codex".into(),
        place: name(&of, Leads::There),
      }),
      to: name(&of, Leads::There),
      ..message
    });
    assert_eq!(screen.sticks_out_of("all"), Vec::<String>::new());
    assert!(screen.bounds("message-to").width <= 260.0);
    let tip = format!("@{whole}");
    assert!(!screen.shows(&tip));
    screen.hover("message-to");
    screen.wait(std::time::Duration::from_secs(1));
    assert!(screen.shows(&tip), "{width}");
  }
}

#[test]
fn mail_a_name_that_an_agent_writes_is_no_tag() {
  let shown = Shown::new();
  let mut screen = shown.screen(WIDTH, |message| Message {
    says: "@Harbour wait.\nCodex Harbour\nRead notes\u{202e}txt.exe".into(),
    ..message
  });
  assert!(screen.text("message").contains("@Harbour wait."));
  assert!(screen.text("message").contains("notes\\u{202E}txt.exe"));
  let (tag, all) = (screen.bounds("message-to"), screen.bounds("all"));
  screen.click_at(tag.x + tag.width + 20.0, tag.y + tag.height / 2.0, MouseButton::Left, 1);
  screen.click_at(all.x + 20.0, tag.y + tag.height + 12.0, MouseButton::Left, 1);
  assert_eq!(shown.taken(), []);
}
