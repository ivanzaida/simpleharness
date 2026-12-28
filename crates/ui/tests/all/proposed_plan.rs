use std::slice;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::components::Column;
use lurq::core::Signal;
use simpleharness_link::question::PlanReply;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::proposed_plan::{Press, ProposedPlan, opened};
use simpleharness_ui::reply::Pressed;
use simpleharness_ui::screen::written_with_ctrl;

use crate::support::Screen;

const HALF_A_SECOND: Duration = Duration::from_millis(500);
const TITLE: &str = "Skip blank lines in the nightly import";
const PLAN: &str =
  "The import has a reader of its own.\n\n1. Move the reader.\n2. Skip blank lines.\n\nSix files change.";

const ALLOWS: Press = Press::Answer(PlanReply::Start { allow_edits: true });
const ASKS: Press = Press::Answer(PlanReply::Start { allow_edits: false });

fn sends_back(different: &str) -> Press {
  Press::Answer(PlanReply::SendBack {
    different: different.to_owned(),
  })
}

type Said<T> = Arc<Mutex<Vec<T>>>;

struct Shown {
  screen: Screen,
  plan: Signal<ProposedPlan>,
  is_there: Signal<bool>,
  different: Signal<String>,
  pressed: Said<Press>,
  links: Said<Pressed>,
  lost: Said<()>,
}

fn hears<T: Send + 'static>(said: &Said<T>) -> impl Fn(T) + Send + Sync + use<T> {
  let said = said.clone();
  move |what| said.lock().unwrap().push(what)
}

fn taken<T>(said: &Said<T>) -> Vec<T> {
  std::mem::take(&mut said.lock().unwrap())
}

fn just_come(size: (u32, u32), plan: &str) -> Shown {
  let (pressed, links, lost) = (Said::default(), Said::default(), Said::default());
  let (different, is_there) = (Signal::new(String::new()), Signal::new(true));
  let plan = Signal::new(ProposedPlan {
    id: "plan".into(),
    agent: "Codex".to_owned(),
    title: TITLE.to_owned(),
    plan: plan.into(),
    waiting_behind: 0,
    can_allow_edits: true,
    different: different.clone(),
    can_be_answered: true,
    answering: None,
    refused: None,
    on_press: Arc::new(hears(&pressed)),
    on_link: Arc::new(hears(&links)),
    on_lost_focus: {
      let lost = hears(&lost);
      Arc::new(move || lost(()))
    },
  });
  let (shown, shows) = (plan.clone(), is_there.clone());
  let screen = Screen::of(size, move |_| {
    Column::new()
      .with_children(shows.get().then(|| shown.get()))
      .child(quiet("Other").id("other").on_click(|_| {}))
      .into()
  });
  Shown {
    screen,
    plan,
    is_there,
    different,
    pressed,
    links,
    lost,
  }
}

fn shown(size: (u32, u32), plan: &str) -> Shown {
  let mut shown = just_come(size, plan);
  shown.is_seen();
  shown
}

impl Shown {
  fn change(&mut self, change: impl FnOnce(&mut ProposedPlan)) {
    self.plan.update(change);
    self.screen.settle();
  }

  fn writes(&mut self, words: &str) {
    self.different.set(words.to_owned());
    self.screen.settle();
  }

  fn is_seen(&mut self) {
    self.screen.wait(HALF_A_SECOND);
  }

  #[track_caller]
  fn takes(&mut self, does: impl FnOnce(&mut Screen), expected: &[Press]) {
    taken(&self.pressed);
    does(&mut self.screen);
    self.screen.settle();
    assert_eq!(taken(&self.pressed), expected);
  }
}

#[test]
fn proposed_plan_stands_as_drawn() {
  let mut shown = shown((760, 900), PLAN);
  let mut at = |part: &str| {
    let at = shown.screen.bounds(&format!("plan-{part}"));
    (at.x, at.y, at.width, at.height)
  };
  assert_eq!(at("close"), (724.0, 8.0, 28.0, 28.0));
  let (x, y, ..) = at("text");
  assert_eq!((x, y), (40.0, 40.0));
  let (field, button, ways) = (at("different"), at("answer"), at("ways"));
  assert_eq!((field.0, field.3), (8.0, 36.0));
  assert_eq!((button.1, button.3), (field.1 + 4.0, 28.0));
  assert_eq!((ways.0, ways.1, ways.2), (728.0, button.1, 24.0));
  assert!((button.0 - field.0 - field.2 - 8.0).abs() < 0.6, "{field:?} {button:?}");
  assert_eq!(shown.screen.bounds("plan").height, field.1 + field.3 + 8.0);
  assert_eq!(shown.screen.label("plan"), TITLE);
  assert!(shown.screen.text("plan").starts_with(&format!("Plan {TITLE} ")));
  assert!(shown.screen.shows("The import has a reader of its own."));
}

#[test]
fn proposed_plan_says_on_its_button_what_it_does() {
  let mut shown = shown((760, 900), PLAN);
  for (can_allow_edits, words, says, press) in [
    (true, "", "Start and allow edits", ALLOWS),
    (true, " \n", "Start and allow edits", ALLOWS),
    (true, " Leave the tests.\n", "Send back", sends_back("Leave the tests.")),
    (false, "", "Start", ASKS),
    (false, "Leave them.", "Send back", sends_back("Leave them.")),
  ] {
    shown.change(|plan| plan.can_allow_edits = can_allow_edits);
    shown.writes(words);
    shown.is_seen();
    assert_eq!(shown.screen.text("plan-answer"), says);
    assert_eq!(
      shown.screen.is_there("plan-ways"),
      says == "Start and allow edits",
      "{says}"
    );
    shown.takes(|screen| screen.click("plan-answer"), slice::from_ref(&press));
    shown.takes(|screen| screen.key("Ctrl+Enter"), &[press]);
  }
}

#[test]
fn proposed_plan_can_ask_before_each_edit() {
  let mut shown = shown((760, 900), PLAN);
  shown.screen.click("plan-ways");
  shown.screen.settle();
  assert_eq!(
    shown.screen.text("plan-menu"),
    format!(
      "Start and allow edits {} Start and ask before each edit Allowing edits sets Workspace write.",
      written_with_ctrl("Enter")
    )
  );
  shown.screen.picture("plan-ways");
  shown.takes(|screen| screen.click("plan-ask"), &[ASKS]);
  shown.screen.click("plan-ways");
  shown.takes(|screen| screen.click("plan-allow"), &[ALLOWS]);

  for (keys, expected) in [
    (&["Down", "Enter"][..], ASKS),
    (&["Enter"], ALLOWS),
    // What stands beside the first one is done from the second as well.
    (&["Down", "Ctrl+Enter"], ALLOWS),
    (&["Ctrl+Enter"], ALLOWS),
  ] {
    shown.screen.click("plan-ways");
    shown.screen.settle();
    shown.takes(|screen| keys.iter().for_each(|key| screen.key(key)), &[expected]);
    assert!(!shown.screen.is_there("plan-menu"), "{keys:?}");
  }
}

#[test]
fn proposed_plan_closes_its_menu_when_it_can_no_longer_be_asked() {
  let mut shown = shown((760, 900), PLAN);
  type Change = fn(&mut ProposedPlan);
  let changes: [(Change, Change); 3] = [
    (|plan| plan.can_allow_edits = false, |plan| plan.can_allow_edits = true),
    (|plan| plan.answering = Some(ALLOWS), |plan| plan.answering = None),
    (|plan| plan.can_be_answered = false, |plan| plan.can_be_answered = true),
  ];
  for (change, back) in changes {
    shown.screen.click("plan-ways");
    shown.screen.settle();
    assert!(shown.screen.is_there("plan-menu"));
    shown.change(change);
    shown.is_seen();
    assert!(!shown.screen.is_there("plan-menu"));
    shown.change(back);
    shown.is_seen();
    assert!(!shown.screen.is_there("plan-menu"));
  }
}

#[test]
fn proposed_plan_takes_no_press_that_was_meant_for_what_was_there_before() {
  let presses: [fn(&mut Screen); 3] = [
    |screen| screen.click("plan-answer"),
    |screen| screen.key("Ctrl+Enter"),
    |screen| screen.click("plan-close"),
  ];
  for (press, expected) in presses.into_iter().zip([ALLOWS, ALLOWS, Press::Close]) {
    let mut shown = just_come((760, 900), PLAN);
    shown.takes(press, &[]);
    shown.is_seen();
    shown.takes(press, &[expected]);

    shown.change(|plan| plan.can_allow_edits = false);
    shown.takes(press, &[]);
    shown.is_seen();
    shown.takes(|screen| screen.click("plan-answer"), &[ASKS]);
  }

  let mut shown = just_come((760, 900), PLAN);
  shown.screen.hold_down("plan-answer");
  shown.is_seen();
  shown.takes(|screen| screen.click("plan-ways"), &[]);
}

#[test]
fn proposed_plan_takes_no_focus_and_enter_writes_a_line() {
  let mut shown = shown((760, 900), PLAN);
  assert_eq!(shown.screen.focus(), None);
  for next in ["plan-close", "plan-different", "plan-answer", "plan-ways", "other"] {
    shown.screen.key("Tab");
    assert_eq!(shown.screen.focus().as_deref(), Some(next));
  }
  shown.screen.click("plan-different");
  shown.takes(
    |screen| {
      screen.write("Leave the tests");
      screen.key("Enter");
      screen.write("as they are.");
    },
    &[],
  );
  assert_eq!(shown.different.get_untracked(), "Leave the tests\nas they are.");
  shown.takes(
    |screen| screen.key("Ctrl+Enter"),
    &[sends_back("Leave the tests\nas they are.")],
  );
}

#[test]
fn proposed_plan_is_closed_with_esc_from_within() {
  let mut shown = shown((760, 900), PLAN);
  shown.screen.click("other");
  shown.takes(|screen| screen.key("Esc"), &[]);

  shown.screen.click("plan-different");
  shown.screen.write("Leave the tests");
  shown.takes(|screen| screen.key("Esc"), &[Press::Close]);

  shown.writes("");
  shown.screen.click("plan-ways");
  shown.screen.settle();
  shown.takes(|screen| screen.key("Esc"), &[]);
  assert!(!shown.screen.is_there("plan-menu"));
  shown.takes(|screen| screen.key("Esc"), &[Press::Close]);
}

#[test]
fn proposed_plan_waits_while_its_answer_is_on_its_way() {
  let mut shown = shown((760, 900), PLAN);
  shown.screen.click("plan-different");
  shown.screen.write("Leave them");
  let everything = |screen: &mut Screen| {
    screen.key("Ctrl+Enter");
    screen.key("Esc");
    screen.write(" and more");
    screen.click("plan-answer");
    screen.click("plan-close");
  };
  shown.change(|plan| plan.answering = Some(sends_back("Leave them")));
  shown.screen.picture("plan-on-its-way");
  shown.takes(everything, &[]);
  assert_eq!(shown.different.get_untracked(), "Leave them");
  assert_eq!(shown.screen.said("plan-answer", "a11y_busy").as_deref(), Some("true"));

  shown.change(|plan| {
    plan.answering = None;
    plan.refused = Some("The runner has stopped.".to_owned());
  });
  assert!(shown.screen.text("plan").contains("The runner has stopped."));
  shown.takes(|screen| screen.click("plan-answer"), &[sends_back("Leave them")]);

  shown.change(|plan| plan.can_be_answered = false);
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[]);
  shown.screen.click("plan-different");
  shown.screen.write(" now");
  assert_eq!(
    shown.different.get_untracked(),
    "Leave them now",
    "one can go on writing"
  );
}

#[test]
fn proposed_plan_says_that_the_focus_was_in_it() {
  let goes = |does: fn(&mut Screen)| {
    let mut shown = shown((760, 900), PLAN);
    does(&mut shown.screen);
    shown.is_there.set(false);
    shown.screen.settle();
    taken(&shown.lost).len()
  };
  assert_eq!(goes(|screen| screen.click("plan-answer")), 1);
  assert_eq!(goes(|screen| screen.click("plan-close")), 1);
  let from_the_menu = |screen: &mut Screen| {
    screen.click("plan-ways");
    screen.click("plan-ask");
  };
  assert_eq!(goes(from_the_menu), 1);
  let from_the_field = |screen: &mut Screen| {
    screen.click("plan-different");
    screen.key("Ctrl+Enter");
  };
  assert_eq!(goes(from_the_field), 1);
  let from_elsewhere = |screen: &mut Screen| {
    screen.click("other");
    screen.key("Ctrl+Enter");
  };
  assert_eq!(goes(from_elsewhere), 0);
  let from_the_button_and_goes_on = |screen: &mut Screen| {
    screen.click("plan-answer");
    screen.click("other");
  };
  assert_eq!(goes(from_the_button_and_goes_on), 0);
  let from_the_menu_and_goes_on = |screen: &mut Screen| {
    screen.click("plan-ways");
    screen.click("plan-ask");
    screen.settle();
    screen.key("Tab");
  };
  assert_eq!(goes(from_the_menu_and_goes_on), 0);
}

#[test]
fn proposed_plan_shows_the_tooltip_of_its_arrow_to_the_keyboard() {
  let mut shown = shown((760, 900), PLAN);
  assert!(!shown.screen.shows("Other ways to start"));
  while shown.screen.focus().as_deref() != Some("plan-ways") {
    shown.screen.key("Tab");
  }
  shown.screen.wait(Duration::from_secs(1));
  assert!(shown.screen.shows("Other ways to start"));
}

fn very_long() -> String {
  let lines: Vec<_> = (1..=1000).map(|at| format!("{at}. Change line {at}.")).collect();
  lines.join("\n")
}

#[test]
fn proposed_plan_grows_to_half_the_window_and_then_scrolls() {
  let words = "Skip blank lines ".repeat(12).trim().to_owned();
  let without_a_space = "\u{200b}".repeat(25);
  let wide = format!("Look:\n\n```\n{}\n```\n\n", "let row = parse(line); ".repeat(40));
  let table = format!(
    "| {} |\n|{}\n| {} |\n",
    ["Name"; 14].join(" | "),
    "---|".repeat(14),
    ["a long cell"; 14].join(" | ")
  );
  let picture = "![A map](https://tracker.invalid/map.png)\n\nMore.\n\n".repeat(30);
  for (name, title, plan) in [
    ("lines", &words, very_long()),
    ("wide", &without_a_space, (wide + &table).repeat(9)),
    ("pictures", &words, picture),
  ] {
    for size in [(760, 900), (420, 640)] {
      let mut shown = shown(size, &plan);
      shown.change(|plan| plan.title.clone_from(title));
      shown.is_seen();
      assert_eq!(shown.screen.bounds("plan").height, size.1 as f32 / 2.0, "{name}");
      for part in ["plan-close", "plan-different", "plan-answer", "plan-ways"] {
        assert!(shown.screen.in_view(part), "{name} {size:?}: {part}");
      }
      assert_eq!(
        shown.screen.sticks_out_of("plan"),
        Vec::<String>::new(),
        "{name} {size:?}"
      );
      shown.screen.picture(&format!("plan-{name}-{}", size.0));
      let begins = shown.screen.bounds("plan-text").y;
      for _ in 0..2 {
        shown.screen.key("Tab");
      }
      assert_eq!(shown.screen.focus().as_deref(), Some("plan-body"));
      shown.screen.key("End");
      shown.screen.settle();
      let (text, body) = (shown.screen.bounds("plan-text"), shown.screen.bounds("plan-body"));
      assert!(
        text.y < begins && text.y + text.height <= body.y + body.height,
        "{name}"
      );
      assert!(shown.screen.in_view("plan-close") && shown.screen.in_view("plan-answer"));
    }
  }
  assert_eq!(shown((760, 900), PLAN).screen.said("plan-body", "a11y_role"), None);
}

#[test]
fn proposed_plan_renders_nothing_but_the_field_for_a_letter() {
  let mut shown = shown((760, 900), PLAN);
  shown.screen.click("plan-different");
  shown.screen.write("L");
  shown.screen.settle();
  let renders = shown.screen.renders(|screen| {
    for letter in ["e", "a", "v", "e"] {
      screen.write(letter);
      screen.settle();
    }
  });
  let of_the_card: Vec<_> = renders.keys().filter(|name| name.contains("proposed_plan")).collect();
  assert!(of_the_card.is_empty(), "{renders:#?}");
}

#[test]
fn proposed_plan_leads_where_its_links_do() {
  let mut shown = shown((760, 900), "See https://www.rfc-editor.org/rfc/rfc4180.html");
  let text = shown.screen.bounds("plan-text");
  let (x, y) = (text.x + 80.0, text.y + 10.0);
  shown.screen.click_at(x, y, lurq::app::events::MouseButton::Left, 1);
  shown.screen.settle();
  assert_eq!(taken(&shown.links).len(), 1);
  assert_eq!(taken(&shown.pressed), []);
}

#[test]
fn proposed_plan_opens_small_with_the_words_that_sent_it_back() {
  let opens = |different: Option<&'static str>| {
    Screen::of((720, 900), move |ctx| {
      let words = Words::of(ctx);
      opened(&words, "opened", PLAN.into(), different, Arc::new(|_| {}))
    })
  };
  let mut approved = opens(None);
  assert_eq!(approved.bounds("opened").height, 4.0 * 20.0 + 3.0 * 4.0);
  assert_eq!((approved.bounds("opened").x, approved.bounds("opened").y), (12.0, 8.0));
  assert!(!approved.shows("What should be different?"));
  let mut sent_back = opens(Some("Leave the tests.\nBoth\u{202e}."));
  sent_back.picture("plan-sent-back");
  assert!(sent_back.shows("What should be different?") && sent_back.shows(r"Both\u{202E}."));
}
