use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use serde_json::json;
use simpleharness::chat::answers::{AnswersLine, AnswersLineProps};
use simpleharness::chat::end::{EndLine, EndLineProps};
use simpleharness::chat::plan::{PlanLine, PlanLineProps};
use simpleharness::chat::planned::{PlannedLine, PlannedLineProps};
use simpleharness::chat::transcript::leads_there;
use simpleharness::chat::unanswered::{UnansweredLine, UnansweredLineProps};
use simpleharness::desk::Desk;
use simpleharness::known::{OpenChat, SignInTo};
use simpleharness::place::{Dialog, Pane};
use simpleharness::story::Says;
use simpleharness_link::agent::Limit;
use simpleharness_link::chat::{Begun, Question, Reply};
use simpleharness_link::messages::{Ask, Refusal, With};
use simpleharness_link::question::{Choice, Picked, PlanReply, ProposedPlan};
use simpleharness_link::settings::{Account, Change, Typed};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, Step};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::theme::Space;

use crate::support::conversation::{Conversation, who};
use crate::support::scene::{
  self, CLAUDE, CODEX, CSV, DEEPSEEK, FERRY_TIMES, Far, NORTHWIND, OLLAMA, OPENROUTER, PARSER, PERSONAL, TEAM, claude,
  codex, csv, deepseek_flash, now, time,
};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::usage;
use crate::support::world::World;

const SIZE: (u32, u32) = (752, 900);
const PLAN: &str = "The user sees the plan.";

fn page<'s>(stage: &'s Stage, size: (u32, u32)) -> Screen<'s> {
  page_while(stage, size, &Signal::new(true))
}

fn page_while<'s>(stage: &'s Stage, size: (u32, u32), is_in_sight: &Signal<bool>) -> Screen<'s> {
  let is_in_sight = is_in_sight.clone();
  let mut screen = Screen::of(stage, size, move |ctx| {
    let chat = Desk::of(ctx).known.shown().get();
    let on_link = leads_there(Desk::of(ctx), chat.clone(), None);
    let mut own: Vec<Element> = Vec::new();
    for line in chat.lines.get().iter().filter(|_| is_in_sight.get()) {
      let (chat, key) = (chat.clone(), line.key);
      let id = key.to_string();
      own.push(match line.says.clone() {
        Says::Plan(plan) => ctx.mount_keyed::<PlanLine>(&id, PlanLineProps { chat, key, plan }),
        Says::Answers(answers) => ctx.mount_keyed::<AnswersLine>(&id, AnswersLineProps { chat, key, answers }),
        Says::ProposedPlan(plan) => {
          let on_link = on_link.clone();
          let line = PlannedLineProps {
            chat,
            key,
            plan,
            on_link,
          };
          ctx.mount_keyed::<PlannedLine>(&id, line)
        }
        Says::Unanswered(unanswered) => {
          ctx.mount_keyed::<UnansweredLine>(&id, UnansweredLineProps { chat, key, unanswered })
        }
        Says::End(end) => ctx.mount_keyed::<EndLine>(&id, EndLineProps { chat, key, end }),
        _ => continue,
      });
    }
    Column::new()
      .id("all-lines")
      .padding(Space::Lg)
      .spacing(Space::Sm)
      .with_children(own)
      .into()
  });
  screen.open(CSV);
  screen.settle();
  screen
}

fn stage_with(chat: Conversation) -> Stage {
  Stage::with(scene::world_with(chat))
}

fn begun(by: &Begun) -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  chat.said("Fix that as well.");
  chat.begins(by);
  chat
}

fn ended(by: &Begun, how: Ended) -> Conversation {
  let mut chat = begun(by);
  chat.wait(5);
  chat.ends(how);
  chat.ends_at(now());
  chat
}

fn failed(kind: FailureKind, sentence: &str) -> Ended {
  Ended::Failed(Failure {
    kind,
    told: Told::said(sentence),
  })
}

fn of(agent: &Begun, account: &str) -> Begun {
  Begun {
    account: account.to_owned(),
    ..agent.clone()
  }
}

fn at_limit(until: Option<&str>) -> Ended {
  let until = until.map(time);
  failed(FailureKind::AtLimit { until }, "Claude Code is at its limit.")
}

fn signed_out() -> Ended {
  failed(
    FailureKind::SignedOut,
    "Codex is signed out. Sign in with `codex login`.",
  )
}

fn plan(steps: &[(String, &str)]) -> serde_json::Value {
  let steps = steps
    .iter()
    .map(|(step, status)| json!({"step": step, "status": status}));
  json!({"plan": steps.collect::<Vec<_>>()})
}

const DONE: char = 'x';
const AT_WORK: char = '>';
const TO_COME: char = '-';
const STOPPED: char = '?';

fn drawn(states: &str) -> serde_json::Value {
  let steps = states.chars().enumerate().map(|(at, state)| {
    let status = match state {
      DONE => "completed",
      AT_WORK => "in_progress",
      TO_COME => "pending",
      other => panic!("no agent says that a step is `{other}`"),
    };
    (format!("Step {:02}", at + 1), status)
  });
  plan(&steps.collect::<Vec<_>>())
}

fn plans(states: &str) -> Conversation {
  let mut chat = begun(&codex());
  chat.uses("p1", "update_plan", drawn(states), PLAN);
  chat
}

fn steps(screen: &mut Screen<'_>) -> Vec<usize> {
  let texts = screen.texts();
  let steps = texts
    .match_indices("Step ")
    .map(|(at, _)| texts[at + 5..at + 7].parse());
  steps.map(Result::unwrap).collect()
}

fn marks(screen: &Screen<'_>) -> String {
  let symbols = [
    ('\u{e06c}', DONE),
    ('\u{e10a}', AT_WORK),
    ('\u{e076}', TO_COME),
    ('\u{e4b0}', STOPPED),
  ];
  let texts = screen.outline();
  let marks = symbols.map(|(symbol, mark)| (format!("Text {:?}", symbol.to_string()), mark));
  let marks = texts.lines().filter_map(|text| {
    let mark = marks.iter().find(|(symbol, _)| *symbol == text.trim())?;
    Some(mark.1)
  });
  marks.collect()
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen<'_>, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Without the parts of a button, which lurq names after it.
fn ids(screen: &Screen<'_>, begin: &str) -> Vec<String> {
  let mut ids = screen.ids(begin);
  ids.retain(|id| id[begin.len()..].chars().all(|char| char.is_ascii_digit()));
  ids
}

#[track_caller]
fn only(screen: &Screen<'_>, begin: &str) -> String {
  let mut ids = ids(screen, begin);
  assert_eq!(ids.len(), 1, "{ids:?} begin with `{begin}`");
  ids.remove(0)
}

fn helps(screen: &Screen<'_>) -> Vec<String> {
  let begin = [
    "sign-in-",
    "replace-key-",
    "add-key-",
    "how-to-install-",
    "waiting-for-browser-",
    "cancel-sign-in-",
    "try-again-",
  ];
  let ids = begin.iter().flat_map(|begin| ids(screen, begin));
  ids.map(|id| says(screen, &id)).collect()
}

fn is_busy(screen: &mut Screen<'_>, begin: &str) -> bool {
  let id = only(screen, begin);
  screen.said(&id, "a11y_busy").as_deref() == Some("true")
}

fn press(screen: &mut Screen<'_>, begin: &str) {
  let id = only(screen, begin);
  screen.click(&id);
  screen.settle();
}

#[track_caller]
fn comes_to(screen: &mut Screen<'_>, expected: &[&str]) {
  screen.until(&format!("these buttons are there: {expected:?}"), |screen| {
    helps(screen) == expected
  });
  screen.settle();
  assert_eq!(helps(screen), expected);
}

fn tries(stage: &Stage) -> Vec<With> {
  stage.asked(|ask| match ask {
    Ask::TryAgain { with, .. } => Some(with.clone()),
    _ => None,
  })
}

fn is_try(ask: &Ask) -> bool {
  matches!(ask, Ask::TryAgain { .. })
}

fn is_standing_of(account: &'static str) -> impl Fn(&Ask) -> bool + Send + Sync + 'static {
  move |ask| matches!(ask, Ask::Standing(own) if own == account)
}

fn does_not_work(world: &mut World, account: &str, kind: FailureKind) {
  let refusal = Refusal {
    kind,
    told: Told::said("It does not work."),
  };
  world.standings.insert(account.to_owned(), Err(refusal));
}

#[test]
fn ends_a_long_plan_shows_what_is_near() {
  let stage = stage_with(plans("xxxxxxxxxxx>------------"));
  let mut screen = page(&stage, SIZE);
  assert!(screen.shows("11 of 24 done"));
  assert_eq!(steps(&mut screen), [11, 12, 13, 14, 15]);
  assert_eq!(marks(&screen), "x>---");
  let (earlier, more) = ("plan-3-earlier", "plan-3-more");
  assert_eq!(says(&screen, earlier), "Show earlier · 10");
  assert_eq!(says(&screen, more), "Show more · 9");
  screen.picture("ends-plan-long");

  screen.click(earlier);
  assert_eq!(steps(&mut screen), (1..=15).collect::<Vec<_>>());
  assert_eq!(says(&screen, earlier), "Show less");
  assert_eq!(says(&screen, more), "Show more · 9");
  screen.click(more);
  assert_eq!(steps(&mut screen), (1..=24).collect::<Vec<_>>());
  screen.click(earlier);
  assert_eq!(steps(&mut screen), (11..=24).collect::<Vec<_>>());
  screen.click(more);
  assert_eq!(steps(&mut screen), [11, 12, 13, 14, 15]);

  stage.chat(CSV, |chat| {
    chat.uses("p2", "update_plan", drawn("xxxxxxxxxxxxx>----------"), PLAN)
  });
  screen.awaits("13 of 24 done");
  assert_eq!(steps(&mut screen), [13, 14, 15, 16, 17]);
  assert_eq!(says(&screen, earlier), "Show earlier · 12");
}

#[test]
fn ends_a_plan_is_cut_only_where_it_is_long() {
  for (states, shown, folds) in [
    ("xx>-----", vec![1, 2, 3, 4, 5, 6, 7, 8], vec![]),
    ("---------", vec![1, 2, 3], vec!["Show more · 6"]),
    (">--------", vec![1, 2, 3, 4], vec!["Show more · 5"]),
    ("xxxx-----", vec![4, 5, 6, 7], vec!["Show earlier · 3", "Show more · 2"]),
    ("xxxxxx>--", vec![6, 7, 8, 9], vec!["Show earlier · 5"]),
    ("xxxxxxxxx", vec![9], vec!["Show earlier · 8"]),
  ] {
    let stage = stage_with(plans(states));
    let mut screen = page(&stage, SIZE);
    assert_eq!(steps(&mut screen), shown, "{states}");
    let ids = ["plan-3-earlier", "plan-3-more"].into_iter();
    let there = ids.filter(|id| screen.is_there(id)).map(|id| says(&screen, id));
    assert_eq!(there.collect::<Vec<_>>(), folds, "{states}");
  }
}

#[test]
fn ends_a_plan_folds_when_its_turn_is_over() {
  let stage = stage_with(plans("xxxxxxxxx>--"));
  let mut screen = page(&stage, SIZE);
  screen.click("plan-3-earlier");
  stage.chat(CSV, |chat| chat.ends(Ended::Stopped));
  screen.until("the plan is folded", |screen| steps(screen).is_empty());
  assert_eq!(says(&screen, "plan-3"), "Plan 9 of 12 done");
  assert_eq!(screen.said("plan-3", "a11y_expanded").as_deref(), Some("false"));

  screen.click("plan-3");
  assert_eq!(steps(&mut screen), (1..=12).collect::<Vec<_>>(), "all of them");
  assert!(screen.ids("plan-3-").is_empty(), "nothing is left to show");
  assert_eq!(marks(&screen), "xxxxxxxxx?--");
  screen.picture("ends-plan-stopped");
  screen.click("plan-3");
  assert!(steps(&mut screen).is_empty());
}

#[test]
fn ends_a_plan_stays_as_the_person_left_it() {
  let stage = stage_with(plans("x>-"));
  let mut screen = page(&stage, SIZE);
  screen.click("plan-3");
  assert!(steps(&mut screen).is_empty());
  stage.chat(CSV, |chat| chat.uses("p2", "update_plan", drawn("xx>"), PLAN));
  screen.awaits("2 of 3 done");
  assert!(steps(&mut screen).is_empty(), "the next plan does not open it");
  screen.click("plan-3");
  assert_eq!(steps(&mut screen), [1, 2, 3]);
  stage.chat(CSV, |chat| {
    chat.uses("p3", "update_plan", drawn("xxx"), PLAN);
    chat.ends(Ended::Done);
  });
  screen.awaits("3 of 3 done");
  screen.settle();
  assert!(steps(&mut screen).is_empty(), "it folds although it was opened again");

  screen.click("plan-3");
  screen.open(PARSER);
  screen.settle();
  assert!(!screen.shows("3 of 3 done"));
  screen.open(CSV);
  screen.settle();
  assert_eq!(steps(&mut screen), [1, 2, 3], "it is as it was left");
}

fn asks(chat: &mut Conversation, call: &str, answer: impl Into<Option<Reply>>) {
  let asks = [
    "What should the import do with a blank line inside a file?",
    "Which cases should the tests cover?",
    "What should the log file be called?",
  ];
  let asks = asks.map(|question| Choice {
    question: question.to_owned(),
    options: Vec::new(),
    several: false,
  });
  chat.calls(call, "ask_user", json!({"questions": asks}));
  let question = chat.asks(who("Codex"), Question::Choices(asks.into()));
  if let Some(answer) = answer.into() {
    chat.answered(question, answer);
    chat.gives(call, "The user answered.");
  }
}

fn picked() -> Reply {
  let picked = |labels: &[&str], words: Option<&str>| Picked {
    labels: labels.iter().map(|label| (*label).to_owned()).collect(),
    words: words.map(str::to_owned),
  };
  Reply::Picked(vec![
    picked(&["Skip it and write it to the log"], None),
    picked(
      &["One blank line between two rows", "Several blank lines at the end"],
      Some("And a line with only commas"),
    ),
    picked(&[], None),
  ])
}

#[test]
fn ends_questions_stand_with_their_answers() {
  let mut chat = begun(&codex());
  asks(&mut chat, "q1", picked());
  chat.ends_at(now());
  let stage = stage_with(chat);
  let mut screen = page(&stage, SIZE);
  let line = only(&screen, "answers-");
  assert_eq!(says(&screen, &line), "Asked 3 questions");
  assert_eq!(screen.label(&line), "Asked 3 questions");
  let answers = [
    "What should the import do with a blank line inside a file? Skip it and write it to the log",
    "Which cases should the tests cover? One blank line between two rows · Several blank lines at the end\nAnd a line \
     with only commas",
    "What should the log file be called? Not answered",
  ];
  let texts = screen.texts();
  assert!(texts.contains(&answers.join(" ")), "{texts}");
  screen.click(&line);
  assert!(!screen.shows("Not answered"));
  screen.click(&line);
  assert!(screen.shows("Not answered"));

  stage.chat(CSV, |chat| chat.ends(Ended::Done));
  screen.until("it is folded", |screen| !screen.shows("Not answered"));
  screen.click(&line);
  assert!(screen.shows(answers[0]));
}

#[test]
fn ends_questions_that_were_closed_say_so() {
  let mut chat = begun(&codex());
  asks(&mut chat, "q1", Reply::Dropped);
  chat.ends_at(now());
  let stage = stage_with(chat);
  let mut screen = page(&stage, SIZE);
  let line = only(&screen, "answers-");
  assert_eq!(says(&screen, &line), "Asked 3 questions closed without an answer");
  assert_eq!(screen.texts().matches("Not answered").count(), 3);
  screen.picture("ends-questions-closed");
  stage.chat(CSV, |chat| chat.ends(Ended::Done));
  screen.until("it is folded", |screen| !screen.shows("Not answered"));
  assert_eq!(says(&screen, &line), "Asked 3 questions closed without an answer");
}

fn shows_a_plan(chat: &mut Conversation, call: &str, reply: impl Into<Option<Reply>>) {
  let plan = ProposedPlan {
    title: "Skip blank lines".to_owned(),
    plan: "Both imports use one reader.\n\n1. Move it.\n2. Look at [the tests](tests/nightly.rs).".to_owned(),
  };
  chat.calls(call, "present_plan", json!(plan));
  let question = chat.asks(who("Codex"), Question::Plan(plan));
  if let Some(reply) = reply.into() {
    chat.answered(question, reply);
    chat.gives(call, "The user has said something.");
  }
}

#[test]
fn ends_an_approved_plan_is_open_as_long_as_the_turn_goes_on() {
  let mut chat = begun(&codex());
  shows_a_plan(&mut chat, "p1", Reply::Plan(PlanReply::Start { allow_edits: true }));
  chat.ends_at(now());
  let stage = stage_with(chat);
  let mut screen = page(&stage, SIZE);
  let line = only(&screen, "planned-");
  assert_eq!(says(&screen, &line), "Planned Skip blank lines approved");
  assert!(screen.shows("Both imports use one reader."));
  screen.click(&line);
  assert!(!screen.shows("Both imports use one reader."));
  screen.click(&line);
  screen.picture("ends-plan-approved");

  stage.chat(CSV, |chat| chat.ends(Ended::Done));
  screen.until("it is folded", |screen| !screen.shows("Both imports use one reader."));
  assert_eq!(says(&screen, &line), "Planned Skip blank lines approved");
  screen.click(&line);
  assert!(screen.shows("Both imports use one reader."));
  screen.open(PARSER);
  screen.open(CSV);
  screen.settle();
  assert!(screen.shows("Both imports use one reader."), "it is as it was left");

  screen.click(&format!("{line}-text"));
  let text = screen.bounds(&format!("{line}-text"));
  screen.click_at(text.x + 110.0, text.y + text.height - 8.0, MouseButton::Left, 1);
  screen.settle();
  let path = "tests/nightly.rs".to_owned();
  assert!(screen.desk.side.shows(&Pane::File { path }));
}

#[test]
fn ends_a_plan_that_was_sent_back_has_the_words_under_it() {
  let words = "Leave the tests.\nAnd ask me first.";
  let different = words.to_owned();
  let mut chat = begun(&codex());
  shows_a_plan(&mut chat, "p1", Reply::Plan(PlanReply::SendBack { different }));
  chat.ends_at(now());
  let stage = stage_with(chat);
  let mut screen = page(&stage, SIZE);
  let line = only(&screen, "planned-");
  assert_eq!(says(&screen, &line), "Planned Skip blank lines sent back");
  assert!(!screen.shows("Leave the tests."), "it is folded");
  screen.click(&line);
  let texts = screen.texts();
  let (plan, different) = (texts.find("Both imports"), texts.find(words));
  assert!(plan.is_some() && plan < different, "{texts}");
  screen.picture("ends-plan-sent-back");
}

#[test]
fn ends_a_plan_without_an_answer_says_why() {
  let mut chat = begun(&codex());
  shows_a_plan(&mut chat, "p1", Reply::Dropped);
  shows_a_plan(&mut chat, "p2", None);
  chat.ends(Ended::Stopped);
  chat.ends_at(now());
  let stage = stage_with(chat);
  let mut screen = page(&stage, SIZE);
  let lines = screen.ids("planned-");
  let said: Vec<String> = lines.iter().map(|line| says(&screen, line)).collect();
  assert_eq!(
    said,
    [
      "Planned Skip blank lines closed without an answer",
      "Planned Skip blank lines stopped"
    ]
  );
  screen.click(&lines[1]);
  assert!(screen.shows("Both imports use one reader."));
  assert!(!screen.shows("What should be different?"));
}

#[test]
fn ends_a_silent_model_says_when_it_is_asked_again() {
  let mut chat = begun(&claude());
  chat.step(Step::Retry {
    attempt: 3,
    of: Some(10),
    at: 8_000,
  });
  chat.ends_at(now());
  let stage = stage_with(chat);
  let mut screen = page(&stage, SIZE);
  let line = only(&screen, "unanswered-");
  assert_eq!(
    says(&screen, &line),
    "No answer yet Trying again in 8 s attempt 3 of 10"
  );
  screen.wait(Duration::from_secs(5));
  assert_eq!(
    says(&screen, &line),
    "No answer yet Trying again in 3 s attempt 3 of 10"
  );
  screen.wait(Duration::from_secs(60));
  assert_eq!(says(&screen, &line), "No answer yet Trying again attempt 3 of 10");

  let again = now() + 65_000;
  stage.chat(CSV, |chat| {
    _ = chat.step(Step::Retry {
      attempt: 4,
      of: None,
      at: again + 2_000,
    });
  });
  screen.awaits("attempt 4");
  assert_eq!(
    says(&screen, &only(&screen, "unanswered-")),
    "No answer yet Trying again in 2 s attempt 4"
  );
  stage.chat(CSV, |chat| chat.text("There it is."));
  screen.until("the line is gone", |screen| screen.ids("unanswered-").is_empty());
}

#[test]
fn ends_a_turn_says_why() {
  let other = |sentence: &str| failed(FailureKind::Other, sentence);
  for (by, how, why, buttons) in [
    (
      claude(),
      other("Claude Code gave up: API Error: Repeated 529 Overloaded errors."),
      "Claude Code gave up: API Error: Repeated 529 Overloaded errors.",
      vec!["Try again"],
    ),
    (
      claude(),
      failed(FailureKind::SessionLost, "Claude Code no longer has this conversation."),
      "Claude Code no longer has this conversation.",
      vec!["Try again"],
    ),
    (
      codex(),
      Ended::Interrupted,
      "Interrupted: the runner, which does the work, stopped.",
      vec!["Try again"],
    ),
    (codex(), Ended::Stopped, "You stopped Codex here.", vec!["Try again"]),
    (
      of(&codex(), NORTHWIND),
      signed_out(),
      "The Codex account Northwind client is signed out.",
      vec!["Sign in", "Try again"],
    ),
    (
      of(&deepseek_flash(), TEAM),
      failed(FailureKind::KeyRefused, "DeepSeek does not accept the key."),
      "DeepSeek does not accept the key.",
      vec!["Replace key", "Try again"],
    ),
    (
      deepseek_flash(),
      failed(
        FailureKind::AtLimit { until: None },
        "This account of DeepSeek has no money left. Add some, or go on with another one.",
      ),
      "This account of DeepSeek has no money left. Add some, or go on with another one.",
      vec!["Try again"],
    ),
    (
      claude(),
      other("`rg` said:\n\u{202E}no"),
      "rg said: \\u{202E}no",
      vec!["Try again"],
    ),
  ] {
    let stage = stage_with(ended(&by, how));
    let mut screen = page(&stage, SIZE);
    comes_to(&mut screen, &buttons);
    let end = says(&screen, &only(&screen, "end-"));
    assert_eq!(end, format!("{why} {}", buttons.join(" ")));
  }
}

#[test]
fn ends_name_the_account_where_the_agent_has_several() {
  let refused = || {
    let told = told!("agent.key_refused", agent = "DeepSeek").whole();
    Ended::Failed(Failure {
      kind: FailureKind::KeyRefused,
      told,
    })
  };
  let says_after = |account: &str, has_key: bool, is_alone: bool| {
    let mut world = scene::world_with(ended(&of(&deepseek_flash(), account), refused()));
    let accounts = &mut world.settings.accounts;
    accounts.retain(|other| !is_alone || other.id == account || other.agent.name() != "DeepSeek");
    let own = accounts.iter_mut().find(|own| own.id == account).unwrap();
    own.key = own.key.take().filter(|_| has_key);
    let stage = Stage::with(world);
    let mut screen = page(&stage, SIZE);
    comes_to(
      &mut screen,
      &[if has_key { "Replace key" } else { "Add key" }, "Try again"],
    );
    let end = says(&screen, &only(&screen, "end-"));
    end.split_once(". ").unwrap().0.to_owned()
  };
  assert_eq!(
    says_after(TEAM, true, false),
    "DeepSeek doesn’t accept the key of the account Team"
  );
  assert_eq!(says_after(TEAM, false, false), "The DeepSeek account Team has no key");
  assert_eq!(says_after(TEAM, true, true), "DeepSeek doesn’t accept the key");
}

#[test]
fn ends_only_the_last_turn_has_buttons() {
  let mut chat = ended(&of(&codex(), NORTHWIND), signed_out());
  chat.begins(&codex());
  chat.ends(Ended::Stopped);
  let stage = stage_with(chat);
  let mut screen = page(&stage, SIZE);
  assert_eq!(ids(&screen, "end-").len(), 2);
  assert!(screen.shows("The Codex account Northwind client is signed out."));
  comes_to(&mut screen, &["Try again"]);

  stage.chat(CSV, |chat| chat.said("Go on."));
  comes_to(&mut screen, &[]);
  assert_eq!(ids(&screen, "end-").len(), 2);
}

#[test]
fn ends_sign_in_begins_at_once() {
  let stage = stage_with(ended(&of(&codex(), NORTHWIND), signed_out()));
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Sign in", "Try again"]);
  screen.picture("ends-signed-out");
  press(&mut screen, "sign-in-");
  let waits = ["Waiting for your browser", "Cancel", "Try again"];
  comes_to(&mut screen, &waits);
  assert!(is_busy(&mut screen, "waiting-for-browser-"));
  let signs_in = |stage: &Stage| {
    let asked = stage.asked(|ask| match ask {
      Ask::SignIn(account) => Some(account.clone()),
      _ => None,
    });
    asked.len()
  };
  assert_eq!(signs_in(&stage), 1);
  press(&mut screen, "waiting-for-browser-");
  assert_eq!(signs_in(&stage), 1);
  screen.picture("ends-waiting-for-the-browser");

  press(&mut screen, "cancel-sign-in-");
  comes_to(&mut screen, &["Sign in", "Try again"]);
  let cancelled = stage.asked(|ask| match ask {
    Ask::CancelSignIn(account) => Some(account.clone()),
    _ => None,
  });
  assert_eq!(cancelled, [NORTHWIND]);
  let end = only(&screen, "end-");
  assert_eq!(
    says(&screen, &end),
    "The Codex account Northwind client is signed out. Sign in Try again"
  );

  screen.wait(DOUBLE);
  press(&mut screen, "sign-in-");
  let to = SignInTo::Account(NORTHWIND.to_owned());
  stage.sign_in_fails(&to, "Codex did not let you in.");
  comes_to(&mut screen, &["Sign in", "Try again"]);
  assert_eq!(
    says(&screen, &end),
    "The Codex account Northwind client is signed out. Codex did not let you in. Sign in Try again"
  );

  press(&mut screen, "sign-in-");
  comes_to(&mut screen, &waits);
  let asked = stage.holds(is_standing_of(NORTHWIND));
  stage.signs_in(&to);
  comes_to(&mut screen, &["Try again"]);
  asked.go();
  screen.settle();
  comes_to(&mut screen, &["Try again"]);
  assert_eq!(
    says(&screen, &end),
    "The Codex account Northwind client is signed out. Try again"
  );
}

#[test]
fn ends_sign_in_stays_although_the_program_counts_as_signed_in() {
  let stage = stage_with(ended(&codex(), signed_out()));
  let is_in_sight = Signal::new(true);
  let mut screen = page_while(&stage, SIZE, &is_in_sight);
  let not_mended = ["Sign in", "Try again"];
  comes_to(&mut screen, &not_mended);

  press(&mut screen, "sign-in-");
  comes_to(&mut screen, &["Waiting for your browser", "Cancel", "Try again"]);
  screen.wait(DOUBLE);
  press(&mut screen, "cancel-sign-in-");
  comes_to(&mut screen, &not_mended);
  screen.desk.known.ask_again(CODEX);
  comes_to(&mut screen, &not_mended);

  is_in_sight.set(false);
  screen.settle();
  let to = SignInTo::Account(CODEX.to_owned());
  screen.desk.known.sign_in(to.clone());
  is_in_sight.set(true);
  comes_to(&mut screen, &["Waiting for your browser", "Cancel", "Try again"]);
  is_in_sight.set(false);
  screen.settle();
  stage.signs_in(&to);
  screen.settle();
  is_in_sight.set(true);
  comes_to(&mut screen, &["Try again"]);

  let stage = stage_with(ended(&codex(), signed_out()));
  let is_in_sight = Signal::new(false);
  let mut screen = page_while(&stage, SIZE, &is_in_sight);
  screen.desk.known.sign_in(to.clone());
  is_in_sight.set(true);
  comes_to(&mut screen, &["Waiting for your browser", "Cancel", "Try again"]);
  stage.signs_in(&to);
  comes_to(&mut screen, &["Try again"]);
}

fn key_refused(account: &str) -> Conversation {
  let refused = failed(FailureKind::KeyRefused, "It does not accept the key.");
  ended(&of(&deepseek_flash(), account), refused)
}

fn gets_a_key(screen: &Screen<'_>, account: &str) {
  let (account, key) = (account.to_owned(), Some(Typed::new("sk-123")));
  let changed = screen.desk.known.ask(Ask::Change(Change::AccountKey { account, key }));
  screen.stage.block_on(changed).unwrap();
}

#[test]
fn ends_a_key_that_only_the_turn_calls_wrong_can_be_replaced() {
  for (account, label) in [(DEEPSEEK, "Replace key"), (OLLAMA, "Add key")] {
    let stage = stage_with(key_refused(account));
    let is_in_sight = Signal::new(true);
    let mut screen = page_while(&stage, SIZE, &is_in_sight);
    comes_to(&mut screen, &[label, "Try again"]);
    screen.desk.known.ask_again(account);
    comes_to(&mut screen, &[label, "Try again"]);

    is_in_sight.set(false);
    screen.settle();
    gets_a_key(&screen, account);
    is_in_sight.set(true);
    comes_to(&mut screen, &["Try again"]);
  }
}

#[test]
fn ends_an_api_that_is_reached_again_has_not_accepted_the_key() {
  let mut world = scene::world_with(key_refused(DEEPSEEK));
  does_not_work(&mut world, DEEPSEEK, FailureKind::Other);
  let stage = Stage::with(world);
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Replace key", "Try again"]);
  stage.change(|world| world.standings.remove(DEEPSEEK));
  screen.desk.known.ask_again(DEEPSEEK);
  comes_to(&mut screen, &["Replace key", "Try again"]);

  stage.change(|world| does_not_work(world, DEEPSEEK, FailureKind::KeyRefused));
  screen.desk.known.ask_again(DEEPSEEK);
  comes_to(&mut screen, &["Replace key", "Try again"]);
  stage.change(|world| world.standings.remove(DEEPSEEK));
  screen.desk.known.ask_again(DEEPSEEK);
  comes_to(&mut screen, &["Try again"]);
}

#[test]
fn ends_a_key_is_replaced_or_added_in_its_dialog() {
  for (account, label, begin) in [(TEAM, "Replace key", "replace-key-"), (OLLAMA, "Add key", "add-key-")] {
    let mut world = scene::world_with(key_refused(account));
    does_not_work(&mut world, account, FailureKind::KeyRefused);
    let stage = Stage::with(world);
    let mut screen = page(&stage, SIZE);
    comes_to(&mut screen, &[label, "Try again"]);
    press(&mut screen, begin);
    let open = screen.desk.dialogs.all().get_untracked();
    assert_eq!(
      open[0].dialog(),
      &Dialog::Key {
        account: account.to_owned()
      }
    );
    gets_a_key(&screen, account);
    comes_to(&mut screen, &["Try again"]);
  }
}

#[test]
fn ends_a_replaced_key_leads_to_the_message_box() {
  for news_first in [false, true] {
    let mut world = scene::world_with(key_refused(TEAM));
    does_not_work(&mut world, TEAM, FailureKind::KeyRefused);
    let stage = Stage::with(world);
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    screen.settle();
    comes_to(&mut screen, &["Replace key", "Try again"]);
    let replace = only(&screen, "replace-key-");
    let goes_to_it = |screen: &mut Screen<'_>| {
      while screen.focus().as_deref() != Some(&*replace) {
        screen.key("Shift+Tab");
      }
    };
    goes_to_it(&mut screen);
    screen.key("Enter");
    screen.settle();
    screen.key("Escape");
    screen.settle();
    assert_eq!(screen.focus().as_ref(), Some(&replace), "it was not replaced");

    screen.key("Enter");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("key"));
    if news_first {
      gets_a_key(&screen, TEAM);
      screen.until("the account works", |screen| !screen.is_there(&replace));
      assert_eq!(screen.focus().as_deref(), Some("key"));
      screen.desk.dialogs.close_all();
    } else {
      stage.change(|world| world.standings.remove(TEAM));
      screen.write("sk-123");
      screen.key("Enter");
    }
    screen.until("it is replaced", |screen| {
      !screen.is_there("key") && !screen.is_there(&replace)
    });
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("message-text"), "{news_first}");
  }
}

#[test]
fn ends_a_question_for_a_key_that_was_only_closed_leads_nowhere() {
  for goes_on in [true, false] {
    let mut world = scene::world_with(key_refused(TEAM));
    does_not_work(&mut world, TEAM, FailureKind::KeyRefused);
    let stage = Stage::with(world);
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    comes_to(&mut screen, &["Replace key", "Try again"]);
    press(&mut screen, "replace-key-");
    assert!(screen.is_there("key"));
    screen.key("Escape");
    screen.settle();
    if goes_on {
      stage.chat(CSV, |chat| chat.said("Go on."));
      comes_to(&mut screen, &[]);
    } else {
      screen.wait(Duration::from_secs(2));
    }
    let more = format!("chat-{CSV}-more");
    while screen.focus().as_deref() != Some(&*more) {
      screen.key("Tab");
    }
    if goes_on {
      screen.key("Enter");
      screen.settle();
      screen.key("End");
      screen.key("Enter");
      screen.settle();
      assert!(screen.is_there("delete-chat"));
      screen.key("Escape");
      screen.until("nothing asks", |screen| !screen.is_there("delete-chat"));
    } else {
      gets_a_key(&screen, TEAM);
      comes_to(&mut screen, &["Try again"]);
    }
    screen.settle();
    assert_eq!(screen.focus().as_ref(), Some(&more), "goes on: {goes_on}");
  }
}

#[test]
fn ends_how_to_install_is_a_page() {
  let missing = failed(FailureKind::NotInstalled, "Codex is not installed.");
  let chat = ended(&codex(), missing);
  let mut world = scene::world_with(chat.clone());
  does_not_work(&mut world, CODEX, FailureKind::NotInstalled);
  let stage = Stage::with(world);
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["How to install", "Try again"]);
  press(&mut screen, "how-to-install-");
  assert_eq!(stage.shown(), ["https://developers.openai.com/codex/cli"]);

  let stage = stage_with(chat);
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again"]);
}

#[test]
fn ends_an_account_that_is_gone_is_not_mended() {
  let mut world = scene::world_with(ended(&of(&codex(), NORTHWIND), signed_out()));
  world.settings.accounts.retain(|account| account.id != NORTHWIND);
  let stage = Stage::with(world);
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again with Claude Code"]);
}

#[test]
fn ends_of_an_account_that_was_removed_since_say_so() {
  let refused = |kind| failed(kind, "It does not accept the key.");
  for (ends, of_account) in [
    (signed_out(), true),
    (refused(FailureKind::KeyRefused), true),
    (at_limit(Some("2026-03-12 16:00")), true),
    (at_limit(None), true),
    (refused(FailureKind::Other), false),
  ] {
    let stage = stage_with(ended(&of(&claude(), PERSONAL), ends.clone()));
    let mut screen = page(&stage, SIZE);
    let removed = "The Claude Code account that was used here has been removed.";
    let end = only(&screen, "end-");
    assert!(!says(&screen, &end).contains(removed), "{ends:?}");
    stage.change(|world| world.settings.accounts.retain(|account| account.id != PERSONAL));
    screen.settle();
    assert_eq!(says(&screen, &end).starts_with(removed), of_account, "{ends:?}");
    screen.picture("ends-account-removed");
  }
}

#[test]
fn ends_nothing_can_be_tried_without_an_account() {
  let mut world = scene::world_with(ended(&codex(), Ended::Stopped));
  world.settings.accounts.clear();
  world.settings.general.start_with = None;
  let stage = Stage::with(world);
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again"]);
  press(&mut screen, "try-again-");
  assert_eq!(tries(&stage), []);
  assert!(!is_busy(&mut screen, "try-again-"));
  let try_again = only(&screen, "try-again-");
  screen.hover(&try_again);
  screen.wait(Duration::from_millis(600));
  assert!(screen.shows("Add an account first"));

  stage.change(|world| world.settings.accounts = scene::world().settings.accounts);
  screen.settle();
  screen.leave();
  screen.hover(&try_again);
  screen.wait(Duration::from_millis(600));
  assert!(!screen.shows("Add an account first"));
}

#[test]
fn ends_a_limit_names_the_account_and_offers_the_next() {
  let mut world = scene::world_with(ended(&of(&claude(), PERSONAL), at_limit(Some("2026-03-12 16:00"))));
  let third = Account {
    id: "claude-third".to_owned(),
    name: "Third".to_owned(),
    ..world.settings.accounts[1].clone()
  };
  world.settings.accounts.insert(2, third);
  let stage = Stage::with(world);
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again with Work"]);
  let end = only(&screen, "end-");
  assert_eq!(
    says(&screen, &end),
    "The Claude Code account Personal is at its limit until 16:00. Try again with Work"
  );

  let limits = |world: &mut World, accounts: &[&str]| {
    let limits = accounts.iter().map(|account| limit(account, None, "2026-03-12 16:00"));
    world.limits = limits.collect();
  };
  stage.change(|world| limits(world, &[PERSONAL, CLAUDE]));
  comes_to(&mut screen, &["Try again with Third"]);
  stage.change(|world| limits(world, &[PERSONAL, CLAUDE, "claude-third"]));
  comes_to(&mut screen, &["Try again with Codex"]);
  stage.change(|world| limits(world, &[PERSONAL, CLAUDE, "claude-third", CODEX]));
  comes_to(&mut screen, &["Try again with DeepSeek"]);
  let all = [PERSONAL, CLAUDE, "claude-third", CODEX, DEEPSEEK, OPENROUTER, OLLAMA];
  stage.change(|world| limits(world, &all));
  comes_to(&mut screen, &["Try again"]);
  stage.change(|world| limits(world, &[PERSONAL]));
  comes_to(&mut screen, &["Try again with Work"]);

  screen.wait(Duration::from_secs(100 * 60));
  comes_to(&mut screen, &["Try again"]);
  assert_eq!(
    says(&screen, &end),
    "The Claude Code account Personal was at its limit. Try again"
  );
}

#[test]
fn ends_a_limit_offers_no_account_whose_numbers_say_that_it_is_used_up() {
  let numbers = |percent| {
    usage::limits([
      usage::five_hours(percent, "2026-03-12 16:40"),
      usage::week(71, "2026-03-16 09:00"),
    ])
  };
  let mut world = scene::world_with(ended(&of(&claude(), PERSONAL), at_limit(Some("2026-03-12 16:00"))));
  world.quotas.insert(CLAUDE.to_owned(), numbers(98));
  world.asks_for_usage(CLAUDE, true, now());
  let stage = Stage::with(world);
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again with Work"]);
  let renders = screen.renders(|screen| {
    usage::says(&stage, CLAUDE, numbers(99));
    let known = screen.desk.known.clone();
    screen.until("it is said", |_| {
      let said = known.usage_of(CLAUDE).and_then(|own| own.said);
      said.is_some_and(|said| said.quota == numbers(99))
    });
    screen.settle();
  });
  assert!(renders.is_empty(), "it is a new number and nothing else: {renders:?}");
  usage::says(&stage, CLAUDE, numbers(100));
  comes_to(&mut screen, &["Try again with Codex"]);
  usage::says(&stage, CLAUDE, usage::with_extra(numbers(100)));
  comes_to(&mut screen, &["Try again with Work"]);
}

#[test]
fn ends_without_money_offer_another_account_though_the_balance_is_known() {
  let how = Ended::Failed(Failure {
    kind: FailureKind::AtLimit { until: None },
    told: told!("agent.out_of_money", agent = "DeepSeek").whole(),
  });
  let mut world = scene::world_with(ended(&deepseek_flash(), how));
  world.limits.push(Limit {
    until: None,
    ..limit(DEEPSEEK, None, "2026-03-12 16:00")
  });
  world.quotas.insert(DEEPSEEK.to_owned(), usage::money(0));
  world.asks_for_usage(DEEPSEEK, true, now());
  let stage = Stage::with(world);
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again with Claude Code"]);
}

#[test]
fn ends_a_limit_without_a_time_names_the_account_beside_others() {
  let team = of(&deepseek_flash(), TEAM);
  let no_money = told!("agent.out_of_money", agent = "DeepSeek");
  let at_limit = told!("agent.at_limit", agent = "Claude Code");
  let of_opus = told!("agent.model_at_limit", agent = "Claude Code", model = "Opus");
  for (by, told, beside_others, alone) in [
    (
      team,
      no_money,
      "The DeepSeek account Team has no money left. Add some, or go on with another one.",
      "This account of DeepSeek has no money left. Add some, or go on with another one.",
    ),
    (
      claude(),
      at_limit,
      "The Claude Code account Work is at its limit.",
      "Claude Code is at its limit.",
    ),
    (
      claude(),
      of_opus,
      "The Claude Code account Work is at its limit for Opus.",
      "Claude Code (Opus) is at its limit.",
    ),
  ] {
    let how = Ended::Failed(Failure {
      kind: FailureKind::AtLimit { until: None },
      told: told.whole(),
    });
    let stage = stage_with(ended(&by, how));
    let mut screen = page(&stage, SIZE);
    let end = only(&screen, "end-");
    comes_to(&mut screen, &["Try again"]);
    assert_eq!(says(&screen, &end), format!("{beside_others} Try again"));
    stage.change(|world| {
      let accounts = &mut world.settings.accounts;
      accounts.retain(|other| other.id == by.account || other.agent.name() != by.agent);
    });
    screen.until("it is the only one", |screen| says(screen, &end).starts_with(alone));
  }
}

#[test]
fn ends_a_limit_goes_round_the_accounts_of_the_agent() {
  let mut world = scene::world_with(ended(&claude(), at_limit(Some("2026-03-16 09:00"))));
  world.limits = vec![limit(CLAUDE, Some("Opus"), "2026-03-16 09:00")];
  let stage = Stage::with(world);
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again with Personal"]);
  let end = only(&screen, "end-");
  assert_eq!(
    says(&screen, &end),
    "The Claude Code account Work is at its limit for Opus until Monday at 09:00. Try again with Personal"
  );

  let chat = screen.desk.known.shown().get_untracked();
  let sonnet = With {
    account: CLAUDE.to_owned(),
    model: Some("claude-sonnet-5-6".to_owned()),
    effort: None,
  };
  chat.chosen.set(Some(sonnet.clone()));
  comes_to(&mut screen, &["Try again"]);
  press(&mut screen, "try-again-");
  assert_eq!(tries(&stage), [sonnet], "another model of this account is not used up");
}

#[test]
fn ends_a_limit_of_the_model_that_an_account_begins_with() {
  let by = Begun {
    model: None,
    ..claude()
  };
  let mut world = scene::world_with(ended(&by, at_limit(Some("2026-03-16 09:00"))));
  world
    .settings
    .accounts
    .iter_mut()
    .for_each(|account| account.model = None);
  world.limits = vec![limit(CLAUDE, Some("Opus"), "2026-03-16 09:00")];
  let stage = Stage::with(world);
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again with Personal"]);
  assert!(screen.shows("is at its limit for Opus until Monday at 09:00."));
}

fn limit(account: &str, model: Option<&str>, until: &str) -> Limit {
  Limit {
    account: account.to_owned(),
    model: model.map(str::to_owned),
    ran_as: Vec::new(),
    until: Some(time(until)),
  }
}

const MONDAY: &str = "2026-03-16 09:00";

#[test]
fn ends_a_limit_is_known_where_the_name_does_not_tell_the_model() {
  const LATER: &str = "2026-03-17 12:00";
  for (model, listed_as, ran_as) in [
    (None, Some("Opus"), "opus"),
    (Some("default"), Some("Opus"), "opus"),
    (None, None, "default"),
    (Some("default"), None, "default"),
  ] {
    let by = Begun {
      model: model.map(str::to_owned),
      effort: None,
      ..claude()
    };
    let opus = |account: &str, until: &str| Limit {
      ran_as: vec![ran_as.to_owned()],
      ..limit(account, Some("Opus"), until)
    };
    let mut world = scene::world_with(ended(&by, at_limit(Some(MONDAY))));
    scene::takes_default(&mut world, listed_as, vec![opus(CLAUDE, MONDAY)]);
    let stage = Stage::with(world);
    let mut screen = page(&stage, SIZE);
    comes_to(&mut screen, &["Try again with Personal"]);
    let end = only(&screen, "end-");
    let why = "The Claude Code account Work is at its limit for Opus until Monday at 09:00.";
    assert_eq!(says(&screen, &end), format!("{why} Try again with Personal"));

    let chat = screen.desk.known.shown().get_untracked();
    let with = |model: &str| With {
      account: CLAUDE.to_owned(),
      model: Some(model.to_owned()),
      effort: None,
    };
    for (model, says) in [
      ("sonnet", "Try again"),
      ("opus", "Try again with Personal"),
      ("default", "Try again with Personal"),
    ] {
      chat.chosen.set(Some(with(model)));
      comes_to(&mut screen, &[says]);
    }

    let has = |limits: &[Limit]| stage.change(|world| world.limits = limits.to_vec());
    has(&[limit(CLAUDE, Some("Sonnet"), MONDAY)]);
    comes_to(&mut screen, &["Try again"]);
    assert!(!screen.shows("for Sonnet"), "it did not run with that one");
    has(&[limit(CLAUDE, None, LATER), opus(CLAUDE, MONDAY)]);
    comes_to(&mut screen, &["Try again with Personal"]);
    has(&[opus(CLAUDE, MONDAY), opus(PERSONAL, LATER)]);
    comes_to(&mut screen, &["Try again with Codex"]);
    press(&mut screen, "try-again-");
    let asked = tries(&stage);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].account, CODEX);
  }
}

#[test]
fn ends_a_limit_of_one_model_is_not_said_of_another() {
  let mut world = scene::world_with(ended(&claude(), at_limit(Some(MONDAY))));
  world.limits = ["Opus", "Sonnet"]
    .map(|model| limit(CLAUDE, Some(model), MONDAY))
    .into();
  let stage = Stage::with(world);
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again with Personal"]);
  assert!(screen.shows("is at its limit for Opus until Monday at 09:00."));
}

#[test]
fn ends_a_limit_is_that_of_the_model_which_the_end_names() {
  let by = Begun {
    model: None,
    ..claude()
  };
  let how = |told: Told| {
    let until = Some(time(MONDAY));
    Ended::Failed(Failure {
      kind: FailureKind::AtLimit { until },
      told: told.whole(),
    })
  };
  let both = [scene::opus_is_used_up("default"), limit(CLAUDE, Some("Sonnet"), MONDAY)];
  let of_opus = told!("agent.model_at_limit", agent = "Claude Code", model = "Opus");
  let mut world = scene::world_with(ended(&by, how(of_opus)));
  scene::takes_default(&mut world, None, both.to_vec());
  let stage = Stage::with(world);
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again with Personal"]);
  let end = only(&screen, "end-");
  let why = "The Claude Code account Work is at its limit for Opus until Monday at 09:00.";
  assert_eq!(says(&screen, &end), format!("{why} Try again with Personal"));

  stage.change(|world| world.limits = both[1..].to_vec());
  comes_to(&mut screen, &["Try again"]);
  assert_eq!(says(&screen, &end), format!("{why} Try again"));

  let of_all = told!("agent.at_limit", agent = "Claude Code");
  let mut world = scene::world_with(ended(&by, how(of_all)));
  world.limits = both.to_vec();
  let stage = Stage::with(world);
  let screen = page(&stage, SIZE);
  let why = "The Claude Code account Work is at its limit until Monday at 09:00.";
  assert!(says(&screen, &only(&screen, "end-")).starts_with(why));
}

#[test]
fn ends_only_what_works_is_offered() {
  let mut world = scene::world_with(ended(&of(&claude(), PERSONAL), at_limit(Some("2026-03-12 16:00"))));
  does_not_work(&mut world, CODEX, FailureKind::NotInstalled);
  let stage = Stage::with(world);
  let asked = stage.holds(is_standing_of(CLAUDE));
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again with DeepSeek"]);
  asked.go();
  comes_to(&mut screen, &["Try again with Work"]);

  stage.change(|world| does_not_work(world, CLAUDE, FailureKind::SignedOut));
  screen.desk.known.ask_again(CLAUDE);
  comes_to(&mut screen, &["Try again with DeepSeek"]);
}

#[test]
fn ends_the_message_box_shows_who_tries_again() {
  let stage = stage_with(ended(&of(&claude(), PERSONAL), at_limit(Some("2026-03-12 16:00"))));
  stage.refuses(is_try, "Claude Code is busy.");
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again with Work"]);
  let chat = screen.desk.known.shown().get_untracked();
  assert_eq!(chat.goes_with().unwrap().account, PERSONAL);
  press(&mut screen, "try-again-");
  let work = With {
    account: CLAUDE.to_owned(),
    model: Some("claude-opus-5-6".to_owned()),
    effort: Some("high".to_owned()),
  };
  assert_eq!(chat.goes_with(), Some(work.clone()));
  assert_eq!(tries(&stage), [work]);
  comes_to(&mut screen, &["Try again with Work"]);
}

#[test]
fn ends_whom_the_person_has_chosen_is_named() {
  let stage = stage_with(ended(&codex(), Ended::Stopped));
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Try again"]);
  let chat = screen.desk.known.shown().get_untracked();
  let with = |account: &str| With {
    account: account.to_owned(),
    model: None,
    effort: None,
  };
  for (account, says) in [
    (NORTHWIND, "Try again with Northwind client"),
    (PERSONAL, "Try again with Claude Code"),
    (CODEX, "Try again"),
  ] {
    chat.chosen.set(Some(with(account)));
    comes_to(&mut screen, &[says]);
  }
  chat.chosen.set(Some(with(DEEPSEEK)));
  press(&mut screen, "try-again-");
  assert_eq!(tries(&stage), [with(DEEPSEEK)]);
}

#[test]
fn ends_try_again_is_busy_until_the_next_turn_begins() {
  let mut chat = ended(&codex(), Ended::Stopped);
  chat.listed.put_away = true;
  let stage = stage_with(chat);
  let asked = stage.holds(is_try);
  let mut screen = page(&stage, SIZE);
  assert!(!is_busy(&mut screen, "try-again-"));
  press(&mut screen, "try-again-");
  assert!(is_busy(&mut screen, "try-again-"));
  press(&mut screen, "try-again-");
  assert_eq!(tries(&stage).len(), 1);
  assert!(
    !stage.world(|world| world.chats[0].listed.put_away),
    "it is back in the list"
  );
  asked.go();
  comes_to(&mut screen, &[]);
  assert!(screen.shows("You stopped Codex here."));

  stage.chat(CSV, |chat| chat.ends(Ended::Stopped));
  comes_to(&mut screen, &["Try again"]);
  assert!(!is_busy(&mut screen, "try-again-"), "the next end begins anew");
}

fn refused(chat: &OpenChat) -> Option<String> {
  let refused = chat.refused.get_untracked();
  refused.map(|refused| refused.refusal.told.sentence)
}

#[test]
fn ends_a_try_that_a_runner_has_lost_can_be_tried_again() {
  for hears_of_the_turn in [true, false] {
    let stage = stage_with(ended(&codex(), Ended::Stopped));
    let mut screen = page(&stage, SIZE);
    let chat = screen.desk.known.shown().get_untracked();
    let end = only(&screen, "end-");
    let number = end["end-".len()..].parse().unwrap();
    let silent = (!hears_of_the_turn).then(|| stage.holds_news());
    press(&mut screen, "try-again-");
    if hears_of_the_turn {
      comes_to(&mut screen, &[]);
    } else {
      assert!(is_busy(&mut screen, "try-again-"));
    }

    stage.crash_losing(CSV, number);
    drop(silent);
    comes_to(&mut screen, &["Try again"]);
    screen.until("the button can be pressed", |screen| !is_busy(screen, "try-again-"));
    assert_eq!(only(&screen, "end-"), end);
    assert_eq!(refused(&chat), None, "it was answered");
    screen.until("the runner is back", |screen| screen.desk.known.is_there());
    press(&mut screen, "try-again-");
    comes_to(&mut screen, &[]);
    assert_eq!(tries(&stage).len(), 2);
  }
}

#[test]
fn ends_a_refused_try_can_be_tried_again() {
  let stage = stage_with(ended(&codex(), Ended::Stopped));
  stage.refuses(is_try, "Codex is busy.");
  let is_in_sight = Signal::new(true);
  let mut screen = page_while(&stage, SIZE, &is_in_sight);
  let chat = screen.desk.known.shown().get_untracked();
  press(&mut screen, "try-again-");
  assert_eq!(refused(&chat).as_deref(), Some("Codex is busy."));
  assert!(!is_busy(&mut screen, "try-again-"));
  chat.refused.set(None);
  screen.settle();
  assert!(!is_busy(&mut screen, "try-again-"));

  let asked = stage.holds(is_try);
  press(&mut screen, "try-again-");
  assert_eq!(refused(&chat), None);
  assert!(is_busy(&mut screen, "try-again-"));
  is_in_sight.set(false);
  screen.settle();
  asked.go();
  screen.until("it is refused", |_| refused(&chat).is_some());
  chat.refused.set(None);
  is_in_sight.set(true);
  screen.settle();
  assert!(
    !is_busy(&mut screen, "try-again-"),
    "it was refused while nobody saw it"
  );

  stage.obeys();
  press(&mut screen, "try-again-");
  comes_to(&mut screen, &[]);
  assert_eq!(tries(&stage).len(), 3);
}

#[test]
fn ends_wait_dimmed_without_a_runner() {
  let missing = failed(FailureKind::NotInstalled, "Codex is not installed.");
  for (how, kind) in [
    (signed_out(), FailureKind::SignedOut),
    (missing, FailureKind::NotInstalled),
  ] {
    let mut world = scene::world_with(ended(&codex(), how));
    does_not_work(&mut world, CODEX, kind.clone());
    let stage = Stage::with(world);
    let mut screen = page(&stage, SIZE);
    stage.reach(Reach::Fails("access is denied".to_owned()));
    stage.crash();
    screen.until("the runner is gone", |screen| screen.desk.known.is_away());
    screen.settle();
    press(&mut screen, "try-again-");
    assert!(!is_busy(&mut screen, "try-again-"));
    if kind == FailureKind::SignedOut {
      press(&mut screen, "sign-in-");
      assert_eq!(screen.desk.known.signing_in().get_untracked().len(), 0);
      screen.picture("ends-without-a-runner");
    } else {
      press(&mut screen, "how-to-install-");
      assert_eq!(stage.shown().len(), 1, "a page needs no runner");
    }
    assert_eq!(tries(&stage), []);

    stage.reach(Reach::Works);
    screen.desk.known.try_again();
    screen.until("the runner is back", |screen| screen.desk.known.is_there());
    screen.settle();
    press(&mut screen, "try-again-");
    assert_eq!(tries(&stage).len(), 1);
  }
}

fn focus(screen: &Screen<'_>) -> String {
  screen.focus().unwrap_or_default()
}

#[test]
fn ends_can_be_reached_with_the_keys_alone() {
  let mut chat = plans("xxxxxxxxxxx>------------");
  asks(&mut chat, "q1", picked());
  let stage = stage_with(chat);
  let mut screen = page(&stage, SIZE);
  let answers = only(&screen, "answers-");
  let mut order = Vec::new();
  for _ in 0..4 {
    screen.key("Tab");
    order.push(focus(&screen));
  }
  assert_eq!(order, [&*answers, "plan-3", "plan-3-earlier", "plan-3-more"]);
  screen.key("Enter");
  assert_eq!(steps(&mut screen).last(), Some(&24));
  assert_eq!(focus(&screen), "plan-3-more");
  screen.key("Space");
  assert_eq!(steps(&mut screen).last(), Some(&15));
  screen.key("Shift+Tab");
  screen.key("Enter");
  assert_eq!(steps(&mut screen).first(), Some(&1));
  assert_eq!(focus(&screen), "plan-3-earlier");
  screen.key("Shift+Tab");
  screen.key("Enter");
  assert!(steps(&mut screen).is_empty());
  assert_eq!(focus(&screen), "plan-3");
}

#[test]
fn ends_lead_the_focus_to_what_comes_next() {
  let stage = stage_with(ended(&of(&codex(), NORTHWIND), signed_out()));
  let mut screen = page(&stage, SIZE);
  comes_to(&mut screen, &["Sign in", "Try again"]);
  let goes_to = |screen: &Screen<'_>, begin: &str| {
    let focus = focus(screen);
    assert!(focus.starts_with(begin), "{focus:?} and not {begin}");
  };
  screen.key("Tab");
  goes_to(&screen, "sign-in-");
  screen.key("Enter");
  screen.settle();
  goes_to(&screen, "waiting-for-browser-");
  screen.key("Tab");
  goes_to(&screen, "cancel-sign-in-");
  screen.key("Enter");
  screen.settle();
  goes_to(&screen, "sign-in-");
  screen.key("Enter");
  screen.settle();
  stage.signs_in(&SignInTo::Account(NORTHWIND.to_owned()));
  comes_to(&mut screen, &["Try again"]);
  goes_to(&screen, "try-again-");

  let places = screen.desk.places.clone();
  let before = places.message_box().get_untracked();
  let asked = stage.holds(is_try);
  screen.key("Enter");
  screen.settle();
  goes_to(&screen, "try-again-");
  asked.go();
  comes_to(&mut screen, &[]);
  assert_eq!(places.message_box().get_untracked(), before + 1);
}

#[test]
fn ends_take_no_focus_that_is_elsewhere() {
  let stage = stage_with(ended(&codex(), Ended::Stopped));
  let mut screen = page(&stage, SIZE);
  let before = screen.desk.places.message_box().get_untracked();
  stage.chat(CSV, |chat| chat.said("Go on."));
  comes_to(&mut screen, &[]);
  assert_eq!(screen.desk.places.message_box().get_untracked(), before);
}

#[test]
fn ends_hold_long_and_strange_words() {
  let long = "Zeitplan-Übertragung ".repeat(10);
  let hebrew = "\u{5d0}\u{5d1}\u{5d2} ".repeat(40);
  let whole = "a".repeat(400);
  let mut chat = begun(&of(&claude(), PERSONAL));
  let words = [long.clone(), hebrew.clone(), whole.clone()].map(|words| (words, "in_progress"));
  chat.uses("p1", "update_plan", plan(&words), PLAN);
  asks(&mut chat, "q1", {
    let own = |words: &str| Picked {
      labels: Vec::new(),
      words: Some(words.to_owned()),
    };
    Reply::Picked(vec![own(&long), own(&hebrew), own(&whole)])
  });
  chat.ends(at_limit(Some("2026-03-12 16:00")));
  chat.ends_at(now());
  let mut world = scene::world_with(chat);
  for account in &mut world.settings.accounts {
    account.name = format!("{} {long}", account.name);
  }
  let stage = Stage::with(world);
  let mut screen = page(&stage, (440, 1600));
  screen.until("the next account is offered", |screen| {
    let again = ids(screen, "try-again-");
    let mut labels = again.iter().map(|again| screen.label(again));
    labels.any(|label| label.starts_with("Try again with Work Zeitplan"))
  });
  for line in ["plan-3".to_owned(), only(&screen, "answers-")] {
    screen.click(&line);
  }
  screen.settle();
  assert!(screen.shows(&whole));
  let out = screen.sticks_out_of("all-lines");
  assert!(out.is_empty(), "{out:#?}");
  let end = only(&screen, "end-");
  let out = screen.sticks_out_of(&end);
  assert!(out.is_empty(), "{out:#?}");
  let height = screen.bounds(&end).height;
  assert!(height < 300.0, "there is no room to read the reason: {height}");
  screen.picture("ends-long");

  let mut world = scene::world_with(ended(&codex(), Ended::Stopped));
  for account in &mut world.settings.accounts {
    account.name = format!("{} {long}", account.name);
  }
  let stage = Stage::with(world);
  let mut screen = page(&stage, (440, 200));
  let chat = screen.desk.known.shown().get_untracked();
  chat.chosen.set(Some(With {
    account: NORTHWIND.to_owned(),
    model: None,
    effort: None,
  }));
  screen.awaits("Try again with Northwind client Zeitplan");
  let end = only(&screen, "end-");
  let out = screen.sticks_out_of(&end);
  assert!(out.is_empty(), "{out:#?}");
  assert!(screen.bounds(&end).height < 100.0);
  screen.picture("ends-long-stopped");
}

#[test]
fn ends_render_only_with_what_they_show() {
  let mut chat = ended(&of(&claude(), PERSONAL), at_limit(Some("2026-03-12 16:00")));
  chat.begins(&codex());
  chat.uses("p1", "update_plan", drawn("x>-"), PLAN);
  asks(&mut chat, "q1", picked());
  chat.ends(Ended::Stopped);
  let stage = stage_with(chat);
  let mut screen = page(&stage, SIZE);
  let own = ["PlanLine", "AnswersLine", "EndLine"];
  let of_own = |renders: std::collections::BTreeMap<&'static str, usize>| {
    let own = renders.into_iter().filter(|(name, _)| own.contains(name));
    own.collect::<Vec<_>>()
  };
  let chat = screen.desk.known.shown().get_untracked();
  let writes = screen.renders(|_| chat.draft.text.set("Go".to_owned()));
  assert_eq!(of_own(writes), []);
  let standings = screen.renders(|screen| screen.desk.known.ask_again(CLAUDE));
  assert_eq!(of_own(standings), [], "it was at no limit");
  let chosen = With {
    account: DEEPSEEK.to_owned(),
    model: None,
    effort: None,
  };
  let chooses = screen.renders(|_| chat.chosen.set(Some(chosen)));
  assert_eq!(of_own(chooses), [("EndLine", 1)], "that of the last turn");
  let plan = only(&screen, "plan-");
  let opens = screen.renders(|screen| screen.click(&plan));
  assert_eq!(of_own(opens), [("PlanLine", 1)]);
}

#[test]
fn ends_a_stopped_turn_with_the_name_of_who_was_stopped() {
  let mut chat = csv(Far::Runs);
  chat.ends(Ended::Stopped);
  chat.ends_at(now());
  let stage = stage_with(chat);
  let mut screen = page(&stage, (752, 260));
  screen.awaits("You stopped Codex here.");
  screen.settle();
  screen.picture("turn-stopped");
}
