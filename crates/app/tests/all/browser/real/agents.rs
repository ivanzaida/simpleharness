mod keyboard;

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use lurq::app::events::{ImeEvent, MouseButton};
use simpleharness::place::Pane;
use simpleharness::web::agent::hands::{REST, Shared};
use simpleharness::web::{Act, Aim, NotDone, Page, Reading, What};
use simpleharness_link::messages::News;
use simpleharness_link::pages::{
  Does, Happened, On, PageAnswer, PageNow, PersonHas, Problem, Refused, Said, Shot, WhyNot, Within,
};
use tokio::runtime::{Builder, Runtime};
use url::Url;

#[cfg(windows)]
use super::browser_in;
use super::system::{WAYS_TO_BE_MADE_ANEW, has_to_be_made_anew};
use super::{Folder, PATIENCE, front, has_ended, one_at_a_time};
use crate::browser::agents::Beside;
use crate::browser::keyboard::TEXT;
use crate::browser::site::Site;
use crate::support::conversation::who;
use crate::support::scene::{CSV, HEIC, codex};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const SECRET: &str = "Skerry-7731";

struct Real<'s> {
  own: Beside<'s>,
  number: u64,
  site: String,
}

fn runtime() -> Runtime {
  Builder::new_multi_thread().enable_all().build().unwrap()
}

fn text(words: &str) -> On {
  On::Text(words.into())
}

fn click(words: &str) -> Does {
  Does::Click {
    on: text(words),
    twice: false,
    within: None,
  }
}

impl<'s> Real<'s> {
  fn shows(stage: &'s Stage, folder: &Folder, address: &str) -> Self {
    Self::shows_in(Screen::browsing(stage, folder.browser(stage)), address)
  }

  fn of(mut screen: Screen<'s>) -> Self {
    screen.stage.chat(CSV, |chat| {
      chat.said("Look at it yourself.");
      chat.begins(&codex());
    });
    screen.open(CSV);
    screen.settle();
    Self {
      own: Beside::of(screen),
      number: 0,
      site: String::new(),
    }
  }

  fn shows_in(screen: Screen<'s>, address: &str) -> Self {
    let mut real = Self::of(screen);
    let own = &mut real.own;
    let call = own.asks(&who("Codex"), None, Does::Show(Url::parse(address).unwrap()));
    let Ok(Said::Done(now)) = own.answers(call) else {
      panic!("{:?}", own.answer(call));
    };
    (real.number, real.site) = (now.number, now.address.origin().ascii_serialization());
    real.rests();
    real
  }

  fn rests(&mut self) {
    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(700) {
      self.own.screen.turn();
      thread::sleep(Duration::from_millis(20));
    }
  }

  #[track_caller]
  fn until(&mut self, what: &str, holds: impl Fn(&mut Self) -> bool) {
    let began = Instant::now();
    while !holds(self) {
      assert!(began.elapsed() < PATIENCE, "{what}: {}", self.own.screen.texts());
      self.own.screen.turn();
      thread::sleep(Duration::from_millis(20));
    }
  }

  fn does(&mut self, does: Does) -> PageAnswer {
    let site = self.site.clone();
    let call = self.own.asks(&who("Codex"), Some((self.number, &site)), does);
    self.own.answers(call)
  }

  #[track_caller]
  fn is_done(&mut self, does: Does) -> PageNow {
    match self.does(does) {
      Ok(Said::Done(now)) => now,
      other => panic!("{other:?}"),
    }
  }

  #[track_caller]
  fn look(&mut self) -> String {
    match self.does(Does::Look { of: None }) {
      Ok(Said::Text { text, .. }) => text,
      other => panic!("{other:?}"),
    }
  }

  fn presses(&mut self, x: f32, y: f32) {
    let page = self.own.screen.bounds("browser-page");
    self.own.screen.click_at(page.x + x, page.y + y, MouseButton::Left, 1);
    self.rests();
  }

  fn types(&mut self, text: &str) {
    for letter in text.chars() {
      self.own.screen.write(&letter.to_string());
    }
    self.rests();
  }

  fn asks_for_all(&mut self) -> String {
    let mut all = Vec::new();
    for does in [
      Does::Look { of: None },
      Does::Problems,
      Does::Picture(Shot::InSight),
      Does::Picture(Shot::Whole),
      Does::Scroll { right: 0.0, down: 1.0 },
    ] {
      all.push(format!("{:?}", self.does(does)));
    }
    self.own.screen.click(TEXT);
    let choose = Does::Choose {
      on: text("nothing that is there"),
      choice: "a".into(),
      within: None,
    };
    all.push(format!("{:?}", self.does(choose)));
    let listed = self.own.asks(&who("Codex"), None, Does::List);
    all.push(format!("{:?}", self.own.answers(listed)));
    all.join("\n")
  }

  fn page(&self) -> Arc<dyn Page> {
    front(&self.own.screen).unwrap()
  }
}

impl Drop for Real<'_> {
  fn drop(&mut self) {
    let pages = self.own.screen.desk.pages.clone();
    pages.end();
    // Nothing may draw a page any more when the browser ends.
    self.own.screen.turn();
    pages.end_the_browser();
  }
}

#[test]
fn browser_real_agent_works_in_a_page_that_you_see() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/import"));
  let looked = real.look();
  for part in [
    r#"text field "Name" empty"#,
    r#"password field "Password" empty"#,
    r#"select "Port" = "Harbour", of "Harbour", "Skerry""#,
    r#"button "Save""#,
  ] {
    assert!(looked.contains(part), "{part}: {looked}");
  }
  let number = |name: &str| {
    let line = looked.split('[').find(|line| line.contains(name)).unwrap();
    On::Number(line.split(' ').next().unwrap().parse().unwrap())
  };
  real.is_done(Does::Fill {
    on: number("\"Name\""),
    text: "Ada".into(),
    within: None,
  });
  for (on, choice) in [
    (number("\"Port\""), "Skerry"),
    (text("Port"), "Harbour"),
    (text("Port"), "Skerry"),
  ] {
    real.is_done(Does::Choose {
      on,
      choice: choice.into(),
      within: None,
    });
    let looked = real.look();
    assert!(looked.contains(&format!(r#"select "Port" = "{choice}""#)), "{looked}");
  }
  real.is_done(Does::Fill {
    on: number("\"Day\""),
    text: "2026-12-26".into(),
    within: None,
  });
  real.is_done(Does::Click {
    on: number("\"Save\""),
    twice: false,
    within: None,
  });
  real.is_done(Does::WaitForText {
    text: "Saved Ada s 2026-12-26".into(),
    is_there: true,
    within: 2_000,
  });
  real.is_done(Does::Press {
    on: Some(number("\"Name\"")),
    keys: "ControlOrMeta+a".into(),
    within: None,
  });
  real.is_done(Does::Press {
    on: None,
    keys: "Backspace".into(),
    within: None,
  });
  assert!(
    real.look().contains(r#"text field "Name" empty, focused"#),
    "{}",
    real.look()
  );
  for keys in ["Control+v", "Meta+v", "Shift+Insert"] {
    let pastes = real.does(Does::Press {
      on: None,
      keys: keys.into(),
      within: None,
    });
    assert!(matches!(pastes, Err(WhyNot::Failed(why)) if why.contains("clipboard")));
  }

  let shots = [
    (Shot::InSight, false),
    (Shot::Whole, false),
    (Shot::Only(text("Save")), false),
  ];
  for (shot, is_cut) in shots {
    let answer = real.does(Does::Picture(shot.clone()));
    let Ok(Said::Picture {
      picture, is_cut: own, ..
    }) = answer
    else {
      panic!("{shot:?}: {answer:?}");
    };
    assert_eq!(own, is_cut);
    assert!(picture.bytes.starts_with(b"\x89PNG"), "{shot:?}");
    let side = |at: usize| u32::from_be_bytes(picture.bytes[at..at + 4].try_into().unwrap());
    let (width, height) = (side(16), side(20));
    match shot {
      Shot::Only(_) => assert_eq!((width, height), (220, 32)),
      Shot::Whole => assert!(height >= 2000, "{height}"),
      Shot::InSight => assert!(height < 1000, "{height}"),
    }
  }
  if std::env::var_os("SIMPLEHARNESS_PICTURES").is_some() {
    real.rests();
    real.own.screen.picture("browser-real-agent");
  }

  let failed = real.does(Does::Click {
    on: On::Number(9_999),
    twice: false,
    within: None,
  });
  assert!(
    matches!(&failed, Err(WhyNot::Failed(why)) if why.starts_with("No control had the number 9999")),
    "{failed:?}"
  );
  let failed = real.does(Does::Fill {
    on: text("The timetable"),
    text: "a".into(),
    within: None,
  });
  assert!(
    matches!(&failed, Err(WhyNot::Failed(why)) if why.contains("no field to write into")),
    "{failed:?}"
  );
  for (on, why_not) in [
    ("The timetable", "That is no list to choose from."),
    ("Skerry", "It is an option of a list"),
    ("Pier", "The list is disabled."),
  ] {
    let failed = real.does(Does::Choose {
      on: text(on),
      choice: "Skerry".into(),
      within: None,
    });
    assert!(
      matches!(&failed, Err(WhyNot::Failed(why)) if why.contains(why_not)),
      "{on}: {failed:?}"
    );
  }

  let now = real.is_done(click("Fares"));
  assert_eq!((now.address.as_str(), &*now.title), (&*site.page("/fares"), "Fares"));
  assert!(real.look().contains("Fares"));
  let old = real.does(Does::Click {
    on: number("\"Save\""),
    twice: false,
    within: None,
  });
  assert!(
    matches!(&old, Err(WhyNot::Failed(why)) if why.contains("is from another page")),
    "{old:?}"
  );
  drop(real);
  has_ended(folder.path());
}

#[test]
fn browser_real_agent_uses_a_field_and_a_list_that_come_after_their_label_and_no_list_that_was_disabled_meanwhile() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/lists"));
  let choose = |on: &str, choice: &str, within| Does::Choose {
    on: text(on),
    choice: choice.into(),
    within,
  };
  let early = runtime().block_on(real.page().finds(Aim::List(text("Port"))));
  assert!(
    matches!(&early, Err(NotDone::NotYet(why)) if why.starts_with("No list belongs to this label yet.")),
    "{early:?}"
  );
  real.is_done(click("Fetch"));
  real.is_done(choose("Port", "Skerry", Some(Within::new(20_000))));
  let looked = real.look();
  assert!(looked.contains(r#"select "Port" = "Skerry""#), "{looked}");

  let early = runtime().block_on(real.page().finds(Aim::Field(text("Name"))));
  assert!(
    matches!(&early, Err(NotDone::NotYet(why)) if why.starts_with("No field belongs to this label yet.")),
    "{early:?}"
  );
  real.is_done(click("Ask"));
  real.is_done(Does::Fill {
    on: text("Name"),
    text: "Ada".into(),
    within: Some(Within::new(20_000)),
  });
  let looked = real.look();
  assert!(looked.contains(r#"text field "Name" = "Ada""#), "{looked}");

  let failed = real.does(choose("Berth", "South", None));
  assert!(
    matches!(&failed, Err(WhyNot::Failed(why)) if why.contains("The list is disabled.")),
    "{failed:?}"
  );
  let looked = real.look();
  assert!(looked.contains(r#"select "Berth" = "North""#), "{looked}");
}

#[test]
fn browser_real_agent_finds_nothing_under_a_number_that_something_had_in_the_page_before() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/lists"));
  let in_a_new_page = |real: &mut Real, aim: Aim| {
    real.is_done(Does::Press {
      on: None,
      keys: "F5".into(),
      within: None,
    });
    runtime().block_on(real.page().finds(aim)).unwrap().number
  };
  let given = [
    Aim::Press(text("Fetch")),
    Aim::Field(text("Ferry")),
    Aim::Press(text("Ask")),
  ]
  .map(|aim| in_a_new_page(&mut real, aim));
  assert!(given.is_sorted_by(|before, after| before < after), "{given:?}");
}

#[test]
fn browser_real_agent_is_told_of_a_number_from_an_error_that_it_is_from_another_page() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/import"));
  let fails = |real: &mut Real, on: On| {
    let click = Does::Click {
      on,
      twice: false,
      within: Some(Within::new(300)),
    };
    match real.does(click) {
      Err(WhyNot::Failed(why)) => why,
      other => panic!("{other:?}"),
    }
  };
  let several = fails(&mut real, text("w"));
  assert!(several.contains("elements fit `text=w`"), "{several}");
  let window = several.lines().find(|line| line.contains("button \"Window\"")).unwrap();
  let number = window.trim_start_matches('[').split(' ').next().unwrap();
  let number: u64 = number.parse().unwrap();
  real.is_done(Does::Press {
    on: None,
    keys: "F5".into(),
    within: None,
  });
  for looks in [false, true] {
    if looks {
      real.look();
    }
    let old = fails(&mut real, On::Number(number));
    let from_another = format!("The number {number} is from another page than the one that is open now.");
    assert!(old.starts_with(&from_another), "{old}");
    assert!(old.contains(&format!("{number} was button \"Window\".")), "{old}");
  }

  let why = fails(&mut real, text("Name it"));
  let field = why.lines().find(|line| line.contains("text field \"Name\"")).unwrap();
  let number = field.trim_start_matches('[').split(' ').next().unwrap();
  let number: u64 = number.parse().unwrap();
  real.is_done(Does::Press {
    on: None,
    keys: "F5".into(),
    within: None,
  });
  let old = real.does(Does::Fill {
    on: On::Number(number),
    text: "Ada".into(),
    within: Some(Within::new(300)),
  });
  let is_from_another = |why: &str| {
    why.starts_with(&format!("The number {number} is from another page"))
      && why.contains(&format!("{number} was text field \"Name\"."))
  };
  assert!(
    matches!(&old, Err(WhyNot::Failed(why)) if is_from_another(why)),
    "{old:?}"
  );
  drop(real);
  has_ended(folder.path());
}

#[test]
fn browser_real_agent_sees_and_presses_what_stands_in_elements_without_a_box() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/boxless"));
  let expected = include_str!("../../../../../core/tests/all/browser/boxless.txt");
  assert_eq!(real.look().trim(), expected.trim_end());
  for words in [
    "Edit",
    "Save it",
    "Deeper",
    "Slotted",
    "Whole card",
    "Far below",
    "In a box",
  ] {
    real.is_done(click(words));
    let looked = real.look();
    assert!(looked.contains(&format!("Pressed {words}\n")), "{words}: {looked}");
  }
  let shown = real.does(Does::Picture(Shot::Only(text("Far below"))));
  assert!(matches!(shown, Ok(Said::Picture { .. })), "{shown:?}");
  for hidden in 1..=14 {
    let waits = real.does(Does::WaitForText {
      text: format!("Gone {hidden}"),
      is_there: true,
      within: 100,
    });
    assert!(matches!(waits, Err(WhyNot::TooLate)), "{hidden}: {waits:?}");
  }
  let pressed = real.does(click("Gone 4"));
  assert!(
    matches!(&pressed, Err(WhyNot::Failed(why)) if why.contains("It is there but hidden")),
    "{pressed:?}"
  );
}

#[test]
fn browser_real_agent_works_where_nobody_looks() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut screen = Screen::browsing(&stage, folder.browser(&stage));
  screen.resize(740, 900);
  let mut real = Real::shows_in(screen, &site.page("/import"));
  let works = |real: &mut Real<'_>, name: &str| {
    real.is_done(Does::Fill {
      on: On::Number(1),
      text: name.into(),
      within: None,
    });
    real.is_done(click("Save"));
    let looked = real.look();
    assert!(looked.contains(&format!("Saved {name}")), "{looked}");
    let shown = real.does(Does::Picture(Shot::InSight));
    assert!(matches!(shown, Ok(Said::Picture { .. })), "{shown:?}");
  };
  assert!(!real.own.screen.is_there("browser-page"));
  real.look();
  works(&mut real, "Ada");
  real.own.screen.resize(1536, 900);
  real.own.screen.desk.side.open(Pane::Browser);
  real.rests();
  assert!(real.own.screen.is_there("browser-page"));
  works(&mut real, "Eve");
  real.own.screen.desk.side.put_away();
  real.rests();
  works(&mut real, "Kim");
}

#[test]
fn browser_real_agent_never_gets_what_you_type_for_nobody_else() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/import"));
  let is_hidden = |real: &mut Real<'_>, what: &str| {
    let all = real.asks_for_all();
    assert!(!all.contains(SECRET) && !all.contains("7731"), "{what}: {all}");
    assert!(!all.contains("Picture {"), "{what} is in no picture: {all}");
    assert!(all.contains("filled"), "{what}: {all}");
    all
  };

  let word = (60.0, 86.0);
  real.presses(word.0, word.1);
  real.types(SECRET);
  let all = is_hidden(&mut real, "a password");
  assert!(all.contains("You typed ***"), "what the page has made of it: {all}");
  assert!(all.contains(r#"text field \"Twin\" filled"#), "and its twin: {all}");

  for (guess, is_there) in [
    (SECRET, true),
    ("You typed s", true),
    ("\"You typed Skerry-7731\"", true),
    (SECRET, false),
  ] {
    let is_so = real.does(Does::WaitForText {
      text: guess.into(),
      is_there,
      within: 100,
    });
    assert_eq!(is_so.is_ok(), !is_there, "nobody learns by asking: {guess} {is_so:?}");
  }

  // The eye of Edge, at the right end of the field.
  real.presses(word.0, word.1);
  real.presses(24.0 + 220.0 - 14.0, word.1);
  is_hidden(&mut real, "one that the browser has made readable");

  real.presses(300.0, word.1);
  let all = is_hidden(&mut real, "one that the page has made readable");
  assert!(all.contains(r#"text field \"Password\" filled"#), "{all}");

  // Around the page the window hears nothing of an input method, and gives no heed to the wheel.
  real.presses(word.0, word.1);
  real.own.screen.wait(REST);
  real.rests();
  let allowed = real.site.clone();
  let composes = |screen: &mut Screen<'_>, event| screen.compose(event);
  type Touch<'t> = (&'t str, &'t dyn Fn(&mut Screen<'_>));
  let touches: [Touch<'_>; 4] = [
    ("the wheel is turned", &|screen| screen.scroll("browser-page", 1.0)),
    ("the letters are chosen", &|screen| {
      composes(
        screen,
        ImeEvent::Preedit {
          text: "A".into(),
          cursor: None,
        },
      );
    }),
    ("one is taken", &|screen| {
      composes(screen, ImeEvent::Commit("\u{c4}".into()))
    }),
    // A page in a window that nobody sees is told of the moves only with the last of them.
    ("something was dragged for a while", &|screen| {
      screen.hold_down("browser-page");
      screen.wait(REST);
      thread::sleep(Duration::from_millis(500));
      let page = screen.bounds("browser-page");
      screen.hover_at(page.x + 40.0, page.y + 400.0);
      screen.let_go_at(page.x + 40.0, page.y + 400.0);
    }),
  ];
  for (what, touches) in touches {
    touches(&mut real.own.screen);
    // What is read before it is in the page has nothing of it.
    real.rests();
    let read = Does::Look { of: None };
    let call = real.own.asks(&who("Codex"), Some((real.number, &allowed)), read);
    real.own.waits_for_the_person(call);
    real.own.screen.wait(REST);
    real.own.answers(call).unwrap();
    // The page can tell of it once more, late.
    let waits = real.own.waits(call);
    assert!(
      waits.starts_with(&[true, false]),
      "that is the person as well: {what}: {waits:?}"
    );
  }

  real.own.screen.click(TEXT);
  // An agent knows what it has written itself.
  real.is_done(Does::Fill {
    on: On::Number(1),
    text: "Kim".into(),
    within: None,
  });
  let now = real.is_done(click("Fares"));
  assert_eq!(now.address.path(), "/fares");
  assert!(matches!(
    real.does(Does::Picture(Shot::InSight)),
    Ok(Said::Picture { .. })
  ));
  drop(real);

  let stage = super::super::stage();
  let mut other = Real::shows(&stage, &folder, &site.page("/import"));
  assert!(other.look().contains(r#"[6 text field "Card" empty]"#));
  other.is_done(Does::Fill {
    on: On::Number(6),
    text: "4000123412341234".into(),
    within: None,
  });
  let all = other.asks_for_all();
  assert!(
    all.contains("Pays 4000123412341234 or 4000-1234-1234-1234"),
    "its own: {all}"
  );
  assert!(all.contains("Picture {"), "its own: {all}");

  let card = (300.0, 136.0);
  other.presses(card.0, card.1);
  other.own.screen.key("Ctrl+A");
  other.types("4929123456787301");
  let all = is_hidden(&mut other, "the number of a card");
  assert!(all.contains("Pays *** or ***, ending in 7301"), "{all}");
  assert!(all.contains("card=***"), "{all}");
  assert!(all.contains(r#"text field \"Card\" filled"#), "{all}");
  for digits in ["4929", "5678"] {
    assert!(!all.contains(digits), "{digits}: {all}");
  }
  for (words, shown) in [("By card", "By card ***"), (", last", ", last 7301")] {
    let of = Some(text(words));
    let part = other.does(Does::Look { of });
    assert!(
      matches!(&part, Ok(Said::Text { text, .. }) if text == shown),
      "{words}: {part:?}"
    );
  }
  for guess in [
    "4929123456787301",
    "Pays 4929",
    "4929-1234",
    "4929",
    "By card 4",
    "\"5678\"",
  ] {
    let is_so = other.does(Does::WaitForText {
      text: guess.into(),
      is_there: true,
      within: 100,
    });
    assert!(matches!(is_so, Err(WhyNot::TooLate)), "{guess}: {is_so:?}");
  }
  let now = other.is_done(click("Save"));
  assert!(now.problems.iter().any(|problem| problem.text == "paid ***"), "{now:?}");
  drop(other);

  let stage = super::super::stage();
  let mut other = Real::shows(&stage, &folder, &site.page("/import"));
  other.look();
  other.is_done(Does::Fill {
    on: On::Number(2),
    text: "246813579024".into(),
    within: None,
  });
  other.presses(60.0, 86.0);
  other.own.screen.key("Ctrl+A");
  other.types("246813-579024");
  let all = is_hidden(&mut other, "a password that differs by a dash from that of the agent");
  assert!(all.contains("You typed ***") && !all.contains("579024"), "{all}");
  drop(other);

  let stage = super::super::stage();
  let mut other = Real::shows(&stage, &folder, &site.page("/import"));
  other.presses(300.0, 186.0);
  other.types("737");
  let all = is_hidden(&mut other, "the security code of a card");
  assert!(all.contains(r#"text field \"Security code\" filled"#), "{all}");
  assert!(!all.contains("737"), "{all}");
  drop(other);

  let stage = super::super::stage();
  let mut other = Real::shows(&stage, &folder, &site.page("/import"));
  other.presses(60.0, 136.0);
  other.types("993311");
  let all = other.asks_for_all();
  assert!(!all.contains("993311") && !all.contains("Picture {"), "a code: {all}");
  drop(other);
  has_ended(folder.path());
}

#[test]
fn browser_real_agent_finds_nothing_of_what_you_type_for_nobody_else() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/import"));
  real.presses(60.0, 86.0);
  real.types(SECRET);
  real.own.screen.wait(REST);
  real.rests();
  let (page, runtime) = (real.page(), runtime());
  // The page has the last one only where nobody sees it.
  let guesses = ["You typed Sk", "\"You typed Skerry-7731\"", SECRET, "\"Skerry-7731\""];
  let nothing = |guess: &str| {
    let aims = [Aim::Press, Aim::Field, Aim::Focus, Aim::List].map(|aim| {
      let found = runtime.block_on(page.finds(aim(text(guess))));
      found.map(drop)
    });
    let readings = [
      Reading::Look(Some(text(guess))),
      Reading::Picture(Shot::Only(text(guess))),
    ];
    let read = readings.map(|reading| runtime.block_on(page.reads(reading)).map(drop));
    let all = [aims.to_vec(), read.to_vec()].concat();
    for why in &all {
      assert!(
        matches!(why, Err(NotDone::NotYet(why)) if why.starts_with("Nothing in the page fits these words.")),
        "{guess}: {why:?}"
      );
    }
    all
  };
  for right in guesses {
    assert_eq!(nothing(right), nothing(&right.replace("Sk", "Sl")), "{right}");
  }

  let looked = real.look();
  let list = looked.split('[').find(|line| line.contains("select \"Port\"")).unwrap();
  let number = list.split(' ').next().unwrap().parse().unwrap();
  let hands = page.hands();
  let _acting = hands.begins_to_act(hands.is_free().unwrap(), &Arc::default());
  let chooses = |choice: &str| {
    let began = Instant::now();
    loop {
      let choice = choice.into();
      match runtime.block_on(page.does(Act::Choose { number, choice })) {
        // lurq_browser counts by a clock of its own how long the letters are ago.
        Err(NotDone::ByPerson) if began.elapsed() < PATIENCE => thread::sleep(Duration::from_millis(100)),
        other => return other,
      }
    }
  };
  let (right, wrong) = (chooses("Port Skerry-7731"), chooses("Port Skerry-7732"));
  assert_eq!(right, wrong);
  assert!(
    matches!(&right, Err(NotDone::NotYet(why)) if why.starts_with("The list has no such option.")),
    "{right:?}"
  );
  let seen = real.does(Does::Look {
    of: Some(text("You typed")),
  });
  assert!(
    matches!(&seen, Ok(Said::Text { text, .. }) if text == "You typed ***"),
    "{seen:?}"
  );
}

#[test]
fn browser_real_agent_gets_no_password_that_was_typed_while_it_was_out_or_had_asked() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/import"));
  let own = real.site.clone();
  let codex = who("Codex");
  let types_and_reads = |real: &mut Real<'_>, given_back: &dyn Fn(&mut Real<'_>)| {
    real.presses(60.0, 86.0);
    real.own.screen.key("Ctrl+A");
    real.types(SECRET);
    let page = Some((real.number, &*own));
    let calls = [Does::Look { of: None }, Does::Picture(Shot::Whole)].map(|does| real.own.asks(&codex, page, does));
    real.own.waits_for_the_person(calls[1]);
    real.own.screen.wait(REST * 10);
    real.rests();
    assert_eq!(calls.map(|call| real.own.answer(call)), [None, None]);
    given_back(real);
    let answers = format!("{:?}", calls.map(|call| real.own.answers(call)));
    let all = format!("{answers} {}", real.asks_for_all());
    assert!(!all.contains("7731") && !all.contains("Picture {"), "{all}");
    assert!(answers.contains("filled"), "{answers}");
  };

  real.is_done(Does::Scroll { right: 0.0, down: 0.0 });
  real.own.screen.click("browser-take-over");
  types_and_reads(&mut real, &|real| real.own.screen.click("browser-take-over"));

  let ask = real
    .own
    .asks(&codex, Some((real.number, &own)), Does::Ask("Sign in, please.".into()));
  real.own.waits_for_the_person(ask);
  real.rests();
  types_and_reads(&mut real, &|_| stage.tells(&News::LeavePage(ask)));
}

#[test]
fn browser_real_agent_gets_no_password_from_a_page_that_the_browser_has_made_anew() {
  let _one = one_at_a_time();
  let (site, runtime) = (Site::new(), runtime());
  for what in WAYS_TO_BE_MADE_ANEW {
    let (stage, folder) = (super::super::stage(), Folder::new());
    let way = format!("/way?{}/import", site.address());
    let mut real = Real::shows(&stage, &folder, &site.page(&way));
    real.is_done(click("Go"));
    let page = real.page();
    assert!(page.can_go_back().get_untracked());
    let is_there_again = has_to_be_made_anew(what, folder.path(), &page, &runtime);
    real.until(what, |real| is_there_again(&*real.page()));
    real.rests();
    let looked = real.look();
    let word = looked.split('[').find(|line| line.contains("\"Password\"")).unwrap();
    let now = real.is_done(Does::Fill {
      on: On::Number(word.split(' ').next().unwrap().parse().unwrap()),
      text: "test".into(),
      within: None,
    });
    let is_told = |problem: &Problem| problem.text == "typed test";
    assert!(now.problems.iter().any(is_told), "{what}: {now:?}");
    real.presses(60.0, 86.0);
    real.own.screen.key("Ctrl+A");
    real.types(SECRET);
    let all = real.asks_for_all();
    assert!(all.contains("You typed ***"), "{what}: {all}");
    assert!(!all.contains("7731") && !all.contains("Picture {"), "{what}: {all}");
    drop((page, real));
    has_ended(folder.path());
  }
}

/// WebKit keeps nothing in the folder, and always starts.
#[cfg(windows)]
#[test]
fn browser_real_agent_gets_no_password_from_a_page_that_could_not_start_at_first() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let file = folder.path().join("file");
  std::fs::write(&file, "").unwrap();
  let mut real = Real::of(Screen::browsing(&stage, browser_in(&file, &stage)));
  real.own.screen.click("open-browser");
  real.own.screen.write(&site.page("/import"));
  real.own.screen.key("Enter");
  real.until("it says so", |real| real.own.screen.shows("The browser did not start"));
  std::fs::remove_file(&file).unwrap();
  real.own.screen.wait(Duration::from_secs(1));
  real.own.screen.click("browser-load-again");
  real.until("it is there", |real| {
    real.page().title().get_untracked() == "Import" && !real.page().loads().get_untracked()
  });
  real.own.screen.click("browser-who");
  real.own.screen.click("browser-you-and-agents");
  let listed = real.own.asks(&who("Codex"), None, Does::List);
  let Ok(Said::Pages(pages)) = real.own.answers(listed) else {
    panic!("{:?}", real.own.answer(listed));
  };
  (real.number, real.site) = (pages[0].number, pages[0].address.origin().ascii_serialization());
  real.presses(60.0, 86.0);
  real.types(SECRET);
  let all = real.asks_for_all();
  assert!(all.contains("You typed ***"), "{all}");
  assert!(!all.contains("7731") && !all.contains("Picture {"), "{all}");
  drop(real);
}

#[test]
fn browser_real_agent_is_who_you_were_in_the_page_of_the_one_before() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  // An address that you type opens a page of yours, so you go there by the link in that of the agent.
  let way = site.page(&format!("/way?{}/staff", site.address()));
  let mut real = Real::shows(&stage, &folder, &way);
  let asks = format!("{} wants a name and a password", site.address());
  real.presses(18.0, 18.0);
  real.until("it asks who one is", |real| real.own.screen.shows(&asks));
  assert_eq!(real.own.tabs(), 1);
  real.own.screen.click("browser-asks-name");
  real.own.screen.write("kim");
  real.own.screen.key("Tab");
  real.own.screen.write("ferry");
  real.own.screen.key("Enter");
  real.until("one is signed in", |real| {
    real.page().title().get_untracked() == "Staff"
  });
  let before = std::sync::Arc::downgrade(&real.page());
  real.own.screen.wait(REST);
  real.rests();
  real.does(Does::Close).unwrap();
  real.until("the page is gone", |real| {
    real.own.screen.wait(Duration::from_millis(20));
    before.strong_count() == 0
  });

  let shows = Does::Show(Url::parse(&way).unwrap());
  let call = real.own.asks(&who("Codex"), None, shows);
  real.own.answers(call).unwrap();
  real.rests();
  real.presses(18.0, 18.0);
  real.until("one is signed in without being asked", |real| {
    assert!(!real.own.screen.shows(&asks));
    real.page().title().get_untracked() == "Staff"
  });
  drop(real);
}

#[test]
fn browser_real_agent_gets_no_password_from_a_page_that_another_one_has_opened() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/import"));
  let title = |real: &Real<'_>| real.page().title().get_untracked();
  let first = real.number;
  real.look();
  real.presses(60.0, 536.0);
  real.until("the window is there", |real| {
    real.own.tabs() == 2 && title(real) == "Opened"
  });
  real.page().go(&Url::parse(&site.page("/import")).unwrap());
  real.until("it has gone on", |real| {
    title(real) == "Import" && !real.page().loads().get_untracked()
  });
  real.rests();
  let listed = real.own.asks(&who("Codex"), None, Does::List);
  let Ok(Said::Pages(pages)) = real.own.answers(listed) else {
    panic!("{:?}", real.own.answer(listed));
  };
  real.number = pages
    .iter()
    .map(|page| page.number)
    .find(|number| *number != first)
    .unwrap();
  real.presses(60.0, 36.0);
  real.types("Ada");
  real.presses(60.0, 86.0);
  real.types(SECRET);
  let all = real.asks_for_all();
  // Where nothing has watched from the start on, every field would count as one for a password.
  assert!(all.contains(r#"text field \"Name\" = \"Ada\""#), "{all}");
  assert!(all.contains("You typed ***"), "{all}");
  assert!(!all.contains("7731") && !all.contains("Picture {"), "{all}");
  drop(real);
  has_ended(folder.path());
}

#[test]
fn browser_real_agent_gets_no_password_in_the_next_address() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/leaky"));
  real.presses(60.0, 40.0);
  real.types(SECRET);
  real.own.screen.key("Enter");
  let began = Instant::now();
  while !real.page().address().get_untracked().contains(SECRET) {
    assert!(began.elapsed() < PATIENCE, "{:?}", site.asked());
    real.rests();
  }
  let all = real.asks_for_all();
  assert!(!all.contains("7731") && all.contains("word=***"), "{all}");

  drop(real);

  // What the agent has written there itself is no secret to it.
  let stage = super::super::stage();
  let mut own = Real::shows(&stage, &folder, &site.page("/leaky"));
  own.look();
  own.is_done(Does::Fill {
    on: On::Number(1),
    text: "test-123".into(),
    within: None,
  });
  assert!(own.look().contains("filled"));
  assert!(matches!(
    own.does(Does::Picture(Shot::InSight)),
    Ok(Said::Picture { .. })
  ));
  let now = own.is_done(Does::Press {
    on: None,
    keys: "Enter".into(),
    within: None,
  });
  assert!(now.address.as_str().ends_with("word=test-123"), "{}", now.address);
}

#[test]
fn browser_real_agent_leaves_a_page_alive_whose_press_was_given_up() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/presses"));
  let page = real.page();
  let runtime = runtime();
  let spot = runtime.block_on(page.finds(Aim::Press(text("Far from it")))).unwrap();
  // Nobody acts, so the press itself is refused each time, at whatever moment the call goes.
  for after in 0..16 {
    let press = page.does(Act::Press { spot, twice: false });
    let doing = runtime.spawn(press);
    thread::sleep(Duration::from_micros(after * 750));
    doing.abort();
    real.rests();
    real.presses(60.0, 40.0);
    let read = runtime.block_on(page.reads(Reading::Look(None))).unwrap();
    let What::Text(looked) = read.what else {
      panic!("it is a text")
    };
    assert!(looked.contains(&format!("Pressed {}", after + 1)), "{after}: {looked}");
  }
}

#[test]
fn browser_real_agent_is_told_what_was_refused() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/import"));
  let own = real.site.clone();
  let url = |path: &str| Url::parse(&site.page(path)).unwrap();
  let mail = Url::parse("mailto:kim@ferries.example").unwrap();
  for (words, what) in [
    ("Confirm", Refused::Dialog("Import 128 rows?".into())),
    ("Window", Refused::Window(url("/opened"))),
    ("The timetable", Refused::Download(url("/file"))),
    ("Mail", Refused::Program(mail)),
    ("Choose a file", Refused::File),
  ] {
    let now = real.is_done(click(words));
    let happened = Happened {
      site: own.clone(),
      what,
    };
    assert_eq!(now.happened, [happened], "{words}");
    assert_eq!(real.own.tabs(), 1);
  }
  assert!(real.look().contains("no"), "it was answered with Cancel");
  let asks = real.is_done(click("Where am I"));
  assert!(
    asks
      .problems
      .iter()
      .any(|said| said.text.contains("only the user can allow")),
    "{asks:?}"
  );
  drop(real);
}

#[test]
fn browser_real_agent_loads_a_page_anew_without_its_form() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/stays"));
  let now = real.is_done(click("Sign in"));
  assert_eq!((&*now.title, site.posts()), ("Welcome, Kim", 1));
  let now = real.is_done(Does::Press {
    on: None,
    keys: "F5".into(),
    within: None,
  });
  assert_eq!((&*now.title, site.posts()), ("Still Kim", 1), "{:?}", site.asked());

  // Its sign-ins are those of its chat, and outlast it.
  let own = real.site.clone();
  let mut open = |address: &str| {
    let call = real
      .own
      .asks(&who("Codex"), None, Does::Show(Url::parse(address).unwrap()));
    match real.own.answers(call) {
      Ok(Said::Done(now)) => now,
      other => panic!("{other:?}"),
    }
  };
  assert_eq!(open(&format!("{own}/berths")).title, "Signed in as Kim");
  let number = real.number;
  let closes = real.own.asks(&who("Codex"), Some((number, &own)), Does::Close);
  assert_eq!(real.own.answers(closes), Ok(Said::Closed));
  real.rests();
  for _ in 0..3 {
    let call = real.own.asks(
      &who("Codex"),
      None,
      Does::Show(Url::parse(&format!("{own}/berths")).unwrap()),
    );
    let Ok(Said::Done(now)) = real.own.answers(call) else {
      panic!("{:?}", real.own.answer(call));
    };
    assert_eq!(now.title, "Signed in as Kim");
    let closes = real.own.asks(&who("Codex"), Some((now.number, &own)), Does::Close);
    assert_eq!(real.own.answers(closes), Ok(Said::Closed));
    real.rests();
  }
  drop(real);
}

fn goes_to(address: &str) -> Does {
  Does::GoTo {
    address: address.into(),
    within: None,
  }
}

const BACK: Does = Does::GoBack { within: None };
const FORWARD: Does = Does::GoForward { within: None };

#[test]
fn browser_real_agent_goes_back_and_forward_and_to_an_address() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/import"));
  let nowhere = |real: &mut Real<'_>, does: Does| {
    let answer = real.does(does);
    assert!(
      matches!(&answer, Err(WhyNot::Failed(why)) if why.contains("it stayed where it is")),
      "{answer:?}"
    );
  };
  nowhere(&mut real, BACK);
  nowhere(&mut real, FORWARD);
  let is_at = |now: &PageNow, path: &str, title: &str| {
    assert_eq!((now.address.as_str(), &*now.title), (&*site.page(path), title));
  };
  is_at(&real.is_done(goes_to("/fares")), "/fares", "Fares");
  is_at(&real.is_done(BACK), "/import", "Import");
  assert!(real.look().contains("text field \"Name\""));
  nowhere(&mut real, BACK);
  is_at(&real.is_done(FORWARD), "/fares", "Fares");
  nowhere(&mut real, FORWARD);
  is_at(&real.is_done(goes_to(&site.page("/moves"))), "/moves", "Moves");
  real.is_done(click("Push"));
  is_at(&real.is_done(BACK), "/moves", "Moves");
  is_at(&real.is_done(goes_to("#there")), "/moves#there", "Moves");
  assert_eq!(real.own.tabs(), 1);
  drop(real);
  has_ended(folder.path());
}

#[test]
fn browser_real_agent_goes_back_to_what_came_of_a_form_without_sending_it_again() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/stays"));
  assert_eq!(real.is_done(click("Sign in")).title, "Welcome, Kim");
  assert_eq!(real.is_done(goes_to("/fares")).title, "Fares");
  let now = real.is_done(BACK);
  assert_eq!(now.address.path(), "/stays");
  // What the browser has not kept it loads again after a moment, by the address alone.
  real.own.screen.wait(super::super::TRIES_AGAIN);
  real.rests();
  assert_eq!(site.posts(), 1, "{:?}", site.asked());
  real.is_done(FORWARD);
  real.is_done(BACK);
  real.is_done(goes_to("/stays"));
  assert_eq!(site.posts(), 1, "{:?}", site.asked());
  drop(real);
}

#[test]
fn browser_real_agent_loads_a_forms_result_again_from_a_place_in_it_or_come_back_to_without_its_form() {
  let _one = one_at_a_time();
  let f5 = || Does::Press {
    on: None,
    keys: "F5".into(),
    within: None,
  };
  for (query, comes_back, again) in [("?in", false, f5()), ("?in", false, goes_to("#in")), ("", true, f5())] {
    let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
    let mut real = Real::shows(&stage, &folder, &site.page(&format!("/stays{query}")));
    let mut now = real.is_done(click("Sign in"));
    if comes_back {
      real.is_done(goes_to("/fares"));
      now = real.is_done(BACK);
    }
    assert_eq!(&*now.title, "Welcome, Kim");
    assert_eq!(now.address.fragment(), query.strip_prefix('?'));
    let before = site.asked().len();
    let now = real.is_done(again);
    let asked = site.asked();
    assert_eq!((&*now.title, site.posts()), ("Still Kim", 1), "{asked:?}");
    assert_eq!(asked[before..], ["GET /stays"], "{asked:?}");
    drop(real);
  }
}

#[test]
fn browser_real_agent_stays_at_the_site_of_a_page_that_is_yours() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let other = Site::new();
  let mut real = Real::shows(&stage, &folder, &other.page("/fares"));
  real.page().go(&Url::parse(&site.page("/import")).unwrap());
  real.until("it is there", |real| real.page().title().get_untracked() == "Import");
  real.rests();
  let own = site.page("/").trim_end_matches('/').to_owned();
  real.site.clone_from(&own);
  // As the switch does it for a page of the person at a site of the web, which no test can reach.
  real.page().hands().shares(Shared::OnlyAt(own.clone()));
  let elsewhere = format!("http://{}", other.address());
  let stays = |real: &mut Real<'_>, does: Does, at: &str| {
    let now = real.is_done(does);
    assert_eq!(now.address.as_str(), site.page(at));
    let refused = Happened {
      site: own.clone(),
      what: Refused::Site(Some(elsewhere.clone())),
    };
    assert_eq!(now.happened, [refused]);
    assert!(now.let_in);
    assert_eq!(real.page().address().get_untracked(), site.page(at));
  };
  stays(&mut real, BACK, "/import");
  assert!(real.page().can_go_back().get_untracked(), "the person still can");
  stays(&mut real, goes_to(&format!("/moved?{}", other.address())), "/import");
  assert_eq!(real.is_done(goes_to("/fares")).title, "Fares");
  assert_eq!(real.is_done(BACK).title, "Import");
  assert!(real.look().contains("Name"));
  drop(real);
}

#[test]
fn browser_real_agent_leads_no_page_of_yours_away_by_a_late_redirect() {
  let _one = one_at_a_time();
  for ends in ["takes over", "takes over and gives back at once", "is given up"] {
    let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
    let other = Site::new();
    let mut real = Real::shows(&stage, &folder, &site.page("/import"));
    let own = real.site.clone();
    real.page().hands().shares(Shared::OnlyAt(own.clone()));
    let goes = goes_to(&format!("/slowly?1500,{}", other.address()));
    let call = real.own.asks(&who("Codex"), Some((real.number, &own)), goes);
    let is_asked = |site: &Site| site.asked().iter().any(|asked| asked.contains("/slowly"));
    real.until("the server is asked", |_| is_asked(&site));
    match ends {
      "is given up" => stage.tells(&News::LeavePage(call)),
      _ => real.own.screen.click("browser-take-over"),
    }
    if ends == "takes over and gives back at once" {
      real.own.screen.click("browser-take-over");
    }
    real.until("nothing is on its way any more", |real| {
      let page = real.page();
      !page.hands().is_acting() && !page.loads().get_untracked()
    });
    real.rests();
    let page = real.page();
    assert_eq!(page.address().get_untracked(), site.page("/import"), "{ends}");
    assert!(page.hands().is_shared(), "{ends}");

    if ends == "takes over" {
      real.own.screen.click("browser-take-over");
    }
    if ends != "is given up" {
      let Ok(Said::Done(now)) = real.own.answers(call) else {
        panic!("{ends}: {:?}", real.own.answer(call));
      };
      let refused = Happened {
        site: own.clone(),
        what: Refused::Site(None),
      };
      assert_eq!(now.happened, [refused], "{ends}");
    }
    assert_eq!(real.is_done(goes_to("/moves")).happened, [], "{ends}");

    page.go(&Url::parse(&other.page("/fares")).unwrap());
    real.until("the person can go there", |real| {
      real.page().title().get_untracked() == "Fares"
    });
    assert!(!real.page().hands().is_shared());
    drop((page, real));
    has_ended(folder.path());
  }
}

#[test]
fn browser_real_agent_waits_for_a_slow_page_no_longer_than_it_wants() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/import"));
  let goes = |after: u64, within: u64| Does::GoTo {
    address: format!("/slowly?{after},"),
    within: Some(Within::new(within)),
  };
  let now = real.is_done(goes(700, 60_000));
  assert_eq!(now.title, "Slowly");
  let answer = real.does(goes(5_000, 1_000));
  assert!(
    matches!(&answer, Err(WhyNot::Failed(why)) if why.contains("has not come yet")),
    "{answer:?}"
  );
  drop(real);
}

#[test]
fn browser_real_agent_leaves_a_page_that_did_not_come() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/import"));
  let (at, own) = (site.address(), real.site.clone());
  drop(site);
  let now = real.is_done(goes_to("/fares"));
  let is_told = |problem: &Problem| problem.text.contains("does not answer");
  assert!(now.problems.iter().any(is_told), "{now:?}");
  let _again = Site::at(&at);
  assert_eq!(real.is_done(goes_to("/moves")).address.as_str(), format!("{own}/moves"));
  assert!(real.look().contains("Push"));
  drop(real);
}

#[test]
fn browser_real_agent_is_told_over_which_sites_the_way_went() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let other = Site::new();
  let port = site.address().rsplit_once(':').unwrap().1.to_owned();
  // From one host over another one to a third, each a site of its own to the browser.
  let way = format!("/way?localhost:{port}/moved?{}", other.address());
  let mut real = Real::shows(&stage, &folder, &site.page(&way));
  let now = real.is_done(click("Go"));
  assert_eq!(
    now.address.origin().ascii_serialization(),
    format!("http://{}", other.address())
  );
  assert_eq!(now.by_way_of, [format!("http://localhost:{port}")]);
  assert_eq!(now.title, "", "nothing of a site that nobody has allowed");
  let elsewhere = real.does(Does::Look { of: None });
  assert!(
    matches!(&elsewhere, Err(WhyNot::Elsewhere { by_way_of, .. }) if by_way_of.is_empty()),
    "{elsewhere:?}"
  );
  drop(real);
}

#[test]
fn browser_real_agent_hears_no_name_of_a_control_at_a_site_where_it_may_not_be() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let port = site.address().rsplit_once(':').unwrap().1.to_owned();
  let way = site.page(&format!("/way?localhost:{port}/import"));
  let mut real = Real::shows(&stage, &folder, &way);
  real.is_done(click("Go"));
  let reads = [
    Does::WaitForText {
      text: "Window of the harbour".into(),
      is_there: true,
      within: 1_000,
    },
    Does::Look { of: None },
  ];
  for does in reads {
    let refused = real.does(does);
    assert!(matches!(refused, Err(WhyNot::Elsewhere { .. })), "{refused:?}");
  }
  real.page().back();
  real.until("it is back", |real| real.page().address().get_untracked() == way);
  real.rests();
  let mut known = 0;
  for number in 1..=30 {
    let old = real.does(Does::Click {
      on: On::Number(number),
      twice: false,
      within: Some(Within::new(100)),
    });
    let why = match old {
      Err(WhyNot::Failed(why)) => why,
      // It is that of "Go", which this page has got after all those of the other one.
      Ok(_) => break,
      other => panic!("{number}: {other:?}"),
    };
    known += usize::from(why.contains("is from another page"));
    assert!(!why.contains(&format!("{number} was ")), "{why}");
    assert!(!why.contains("Window") && !why.contains("Save"), "{why}");
  }
  assert!(known > 0, "it was given numbers there");
  drop(real);
}

#[test]
fn browser_real_agent_sees_nothing_in_a_frame_of_another_site_that_you_have_typed_in() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let port = site.address().rsplit_once(':').unwrap().1.to_owned();
  let mut real = Real::shows(&stage, &folder, &site.page(&format!("/around?localhost:{port}/leaky")));
  let looked = real.look();
  assert!(looked.contains("of another site"), "{looked}");
  assert!(matches!(
    real.does(Does::Picture(Shot::InSight)),
    Ok(Said::Picture { .. })
  ));
  real.presses(60.0, 40.0);
  real.types(SECRET);
  let all = real.asks_for_all();
  assert!(!all.contains("7731") && !all.contains("Picture {"), "{all}");
  drop(real);
}

#[test]
fn browser_real_agent_gets_no_picture_of_what_nobody_can_look_into() {
  let _one = one_at_a_time();
  for display in ["block", "contents", "inline"] {
    let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
    let mut real = Real::shows(&stage, &folder, &site.page(&format!("/closed?{display}")));
    assert!(matches!(
      real.does(Does::Picture(Shot::InSight)),
      Ok(Said::Picture { .. })
    ));
    real.presses(60.0, 30.0);
    real.types(SECRET);
    let all = real.asks_for_all();
    assert!(!all.contains("7731") && !all.contains("Picture {"), "{display}: {all}");
  }
}

#[test]
fn browser_real_agent_says_that_a_page_does_not_answer() {
  let _one = one_at_a_time();
  let (stage, folder) = (super::super::stage(), Folder::new());
  let site = Site::new();
  let address = site.page("/import");
  let mut real = Real::shows(&stage, &folder, &address);
  drop(site);
  let now = real.is_done(click("Fares"));
  assert!(
    now
      .problems
      .iter()
      .any(|problem| problem.text.contains("does not answer")),
    "{now:?}"
  );
  let failed = real.does(Does::Look { of: None });
  assert!(
    matches!(&failed, Err(WhyNot::Failed(why)) if why.contains("does not answer")),
    "{failed:?}"
  );
  let call = real
    .own
    .asks(&who("Codex"), None, Does::Show(Url::parse(&address).unwrap()));
  let answer = real.own.answers(call);
  assert!(
    matches!(&answer, Err(WhyNot::Failed(why)) if why.contains("does not answer")),
    "{answer:?}"
  );
  assert_eq!(real.own.tabs(), 1);
  drop(real);
}

const WORKS_WITHOUT_END: &str = "works without end";

fn is_of(picture: &PageAnswer) -> &[u8] {
  match picture {
    Ok(Said::Picture { picture, .. }) => &picture.bytes,
    other => panic!("{other:?}"),
  }
}

#[test]
fn browser_real_agent_gets_a_picture_of_a_page_behind_another() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/import"));
  let in_sight = real.does(Does::Picture(Shot::InSight));
  let number = real.number;
  let shows = Does::Show(Url::parse(&site.page("/fares")).unwrap());
  let call = real.own.asks(&who("Codex"), None, shows);
  let Ok(Said::Done(other)) = real.own.answers(call) else {
    panic!("{:?}", real.own.answer(call));
  };
  assert_ne!(other.number, number);
  let chat = real.own.chat();
  let pages = real.own.screen.desk.pages.clone();
  let tab = pages.of(&chat).tabs().get_untracked().last().unwrap().number;
  pages.bring_to_front(&chat, tab);
  real.own.screen.click(TEXT);
  real.rests();
  assert_eq!(real.page().title().get_untracked(), "Fares");

  for shot in [Shot::InSight, Shot::Whole, Shot::Only(text("Save"))] {
    let shown = real.does(Does::Picture(shot.clone()));
    assert!(!is_of(&shown).is_empty());
    if shot == Shot::InSight {
      assert!(is_of(&shown) == is_of(&in_sight), "it shows what it did in sight");
    }
    assert_eq!(pages.of(&chat).front().get_untracked(), tab);
    assert_eq!(real.own.screen.focus().as_deref(), Some(TEXT));
  }
  drop(real);
}

#[test]
fn browser_real_agent_gets_a_picture_while_you_are_elsewhere() {
  let _one = one_at_a_time();
  let ways: &[&str] = match cfg!(windows) {
    true => &["another chat", "the pane is away", "the window is minimized"],
    false => &["another chat", "the pane is away"],
  };
  for way in ways {
    let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
    let mut real = Real::shows(&stage, &folder, &site.page("/import"));
    let in_sight = real.does(Does::Picture(Shot::InSight));
    match *way {
      "another chat" => real.own.screen.open(HEIC),
      "the pane is away" => real.own.screen.desk.side.close(&Pane::Browser),
      _ => {
        #[cfg(windows)]
        super::system::minimizes_the_window();
      }
    }
    real.own.screen.click(TEXT);
    real.rests();
    let shown = real.does(Does::Picture(Shot::InSight));
    assert!(
      is_of(&shown) == is_of(&in_sight),
      "{way}: it shows what it did in sight"
    );
    assert_eq!(real.own.screen.focus().as_deref(), Some(TEXT), "{way}");
    match *way {
      "another chat" => assert_eq!(real.own.chat().number.get_untracked(), Some(HEIC)),
      "the pane is away" => assert!(!real.own.screen.desk.side.is_open(&Pane::Browser)),
      _ => {
        #[cfg(windows)]
        assert!(super::system::is_the_window_minimized());
      }
    }
    drop(real);
  }
}

#[test]
fn browser_real_agent_is_told_of_a_page_that_draws_nothing() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/undrawn"));
  let undrawn = real.does(Does::Picture(Shot::InSight));
  assert!(
    matches!(&undrawn, Err(WhyNot::Failed(why)) if why.contains("draws nothing") && !why.contains(WORKS_WITHOUT_END)),
    "{undrawn:?}"
  );
  drop(real);
}

#[test]
fn browser_real_agent_is_told_of_a_page_that_hangs_when_it_wants_a_picture() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/hangs"));
  real.presses(50.0, 50.0);
  real.own.screen.wait(REST);
  let hangs = real.does(Does::Picture(Shot::InSight));
  assert!(
    matches!(&hangs, Err(WhyNot::Failed(why)) if why.contains(WORKS_WITHOUT_END)),
    "{hangs:?}"
  );
  // The browser checks for a hang only when it has input to deliver.
  real.own.screen.key("a");
  real.until("it hangs", |real| real.own.screen.is_there("browser-stop-script"));
  // Its script would keep the browser from ending.
  real.own.screen.click("browser-stop-script");
  real.until("it reacts again", |real| !real.own.screen.is_there("browser-instead"));
  drop(real);
}
