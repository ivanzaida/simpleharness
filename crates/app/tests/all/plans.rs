use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use serde_json::json;
use simpleharness::chat::asking::{Asking, AskingProps};
use simpleharness::desk::Desk;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Question, Reply};
use simpleharness_link::messages::{Ask, Reply as Answered, ReplyPicture};
use simpleharness_link::question::{PlanReply, ProposedPlan};
use simpleharness_link::turn::{Ended, Step, ToolCall};
use simpleharness_ui::controls::quiet;
use simpleharness_ui::message_box::{MessageBox, State};
use simpleharness_ui::theme::Space;

use crate::support::conversation::{Conversation, who};
use crate::support::scene::{self, CSV, FERRY_TIMES, ROUTES, codex, now};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::world::refusal;

const SIZE: (u32, u32) = (792, 900);
const TITLE: &str = "Skip blank lines in the nightly import";

const ALLOWS: PlanReply = PlanReply::Start { allow_edits: true };
const ASKS: PlanReply = PlanReply::Start { allow_edits: false };

fn proposed(title: &str) -> ProposedPlan {
  ProposedPlan {
    title: title.to_owned(),
    plan: "1. Move the reader.\n2. Skip blank lines.\n\nSee [the tests](tests/nightly.rs).".to_owned(),
  }
}

fn shows(chat: &mut Conversation, title: &str) -> u64 {
  let plan = proposed(title);
  chat.calls(title, "present_plan", json!(plan));
  chat.asks(who("Codex"), Question::Plan(plan))
}

fn with_a_plan(mode: Mode) -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  chat.listed.mode = mode;
  chat.said("Do the same for the nightly import. Show me a plan first.");
  chat.begins(&codex());
  shows(&mut chat, TITLE);
  chat.ends_at(now());
  chat
}

fn stage_with(chat: Conversation) -> Stage {
  Stage::with(scene::world_with(chat))
}

fn page(stage: &Stage) -> Screen<'_> {
  let (text, names) = (Signal::new(String::new()), Signal::new(None));
  let (agent, on_press) = (Arc::new(|_: &mut _| Row::new().into()), Arc::new(|_| {}));
  let mut screen = Screen::of(stage, SIZE, move |ctx| {
    let desk = Desk::of(ctx);
    let chat = desk.known.shown().get();
    let message = MessageBox {
      id: "message".into(),
      text: text.clone(),
      hint: "Codex waits for your answer".to_owned(),
      suggestion: None,
      edits: None,
      pictures: Arc::default(),
      sees_no_pictures: false,
      state: State::Ready,
      delivery: simpleharness_ui::message_box::Delivery {
        card_has_enter: true,
        ..Default::default()
      },
      agent_works: true,
      focus: desk.places.message_box().clone(),
      caret: Signal::new(None),
      names_files: true,
      names: names.clone(),
      agent: agent.clone(),
      on_press: on_press.clone(),
    };
    Column::new()
      .padding(Space::Lg)
      .spacing(Space::Sm)
      .child(quiet("Elsewhere").id("elsewhere").on_click(|_| {}))
      .child(ctx.mount::<Asking>(AskingProps { chat }))
      .child(Element::from(message))
      .into()
  });
  screen.open(CSV);
  is_seen(&mut screen);
  screen
}

fn is_seen(screen: &mut Screen<'_>) {
  screen.settle();
  screen.wait(Duration::from_millis(500));
}

fn is_answer(ask: &Ask) -> bool {
  matches!(ask, Ask::Answer { .. })
}

fn answers(stage: &Stage) -> Vec<(ChatId, Reply)> {
  stage.asked(|ask| match ask {
    Ask::Answer { chat, reply, .. } => Some((*chat, reply.clone())),
    _ => None,
  })
}

fn says(reply: PlanReply) -> [(ChatId, Reply); 1] {
  [(CSV, Reply::Plan(reply))]
}

fn sends_back(different: &str) -> PlanReply {
  PlanReply::SendBack {
    different: different.to_owned(),
  }
}

fn mode(stage: &Stage) -> Mode {
  stage.world(|world| world.chats[0].listed.mode)
}

#[track_caller]
fn is_gone(screen: &mut Screen<'_>) {
  screen.until("the card is gone", |screen| !screen.is_there("proposed-plan"));
}

#[test]
fn plans_are_approved_with_a_press() {
  let stage = stage_with(with_a_plan(Mode::Read));
  let mut screen = page(&stage);
  let field = screen.focus();
  assert_eq!(screen.label("proposed-plan"), TITLE);
  assert_eq!(screen.text("proposed-plan-answer"), "Start and allow edits");
  screen.click("proposed-plan-answer");
  is_gone(&mut screen);
  assert_eq!((&*answers(&stage), mode(&stage)), (&says(ALLOWS)[..], Mode::Write));
  screen.settle();
  assert_eq!(screen.focus(), field, "one goes on writing");

  let stage = stage_with(with_a_plan(Mode::Read));
  let mut screen = page(&stage);
  screen.click("proposed-plan-ways");
  screen.settle();
  screen.click("proposed-plan-ask");
  is_gone(&mut screen);
  assert_eq!((&*answers(&stage), mode(&stage)), (&says(ASKS)[..], Mode::Read));

  let stage = stage_with(with_a_plan(Mode::Write));
  let mut screen = page(&stage);
  assert_eq!(screen.text("proposed-plan-answer"), "Start");
  assert!(!screen.is_there("proposed-plan-ways"));
  screen.key("Ctrl+Enter");
  is_gone(&mut screen);
  assert_eq!((&*answers(&stage), mode(&stage)), (&says(ASKS)[..], Mode::Write));
}

#[test]
fn plans_show_their_pictures() {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  chat.said("Show me a plan first.");
  chat.begins(&codex());
  let plan = ProposedPlan {
    title: TITLE.to_owned(),
    plan: "1. Draw it so:\n\n![Desert](desert.png)".to_owned(),
  };
  chat.calls(TITLE, "present_plan", json!(plan));
  let question = chat.asks(who("Codex"), Question::Plan(plan));
  chat.ends_at(now());
  let stage = stage_with(chat);
  stage.answers(|ask| match ask {
    Ask::ReplyPicture { .. } => Some(Ok(Answered::ReplyPicture(ReplyPicture::Local {
      image: scene::photo(),
      folder: "design".into(),
    }))),
    _ => None,
  });
  let mut screen = page(&stage);
  let id = |screen: &Screen| {
    screen
      .ids("proposed-plan")
      .into_iter()
      .find(|id| id.ends_with("-picture-1"))
  };
  screen.until("the picture is there", |screen| {
    id(screen).is_some_and(|id| screen.said(&id, "a11y_role").as_deref() == Some("button"))
  });
  let asked = stage.asked(|ask| match ask {
    Ask::ReplyPicture {
      entry, helper, address, ..
    } => Some((*entry, *helper, address.clone())),
    _ => None,
  });
  assert_eq!(asked, [(question, None, "desert.png".to_owned())]);
}

#[test]
fn plans_go_back_with_what_should_be_different_and_come_again() {
  let stage = stage_with(with_a_plan(Mode::Read));
  let mut screen = page(&stage);
  screen.click("proposed-plan-different");
  screen.write("Leave the tests");
  screen.key("Enter");
  screen.write("as they are.");
  assert_eq!(screen.text("proposed-plan-answer"), "Send back");
  assert_eq!(answers(&stage), []);
  is_seen(&mut screen);
  screen.key("Ctrl+Enter");
  is_gone(&mut screen);
  assert_eq!(answers(&stage), says(sends_back("Leave the tests\nas they are.")));
  assert_eq!(mode(&stage), Mode::Read);

  stage.chat(CSV, |chat| {
    chat.gives(TITLE, "The user has not approved the plan.");
    shows(chat, "Skip some blank lines");
  });
  screen.awaits_id("proposed-plan");
  is_seen(&mut screen);
  assert_eq!(screen.label("proposed-plan"), "Skip some blank lines");
  assert_eq!(screen.value("proposed-plan-different"), "");
  stage.forget_asked();
  screen.click("proposed-plan-answer");
  is_gone(&mut screen);
  assert_eq!(answers(&stage), says(ALLOWS));
}

#[test]
fn plans_are_closed_by_the_cross_and_by_escape_in_the_card() {
  let stage = stage_with(with_a_plan(Mode::Read));
  let mut screen = page(&stage);
  screen.click("proposed-plan-close");
  is_gone(&mut screen);
  assert_eq!(
    (&*answers(&stage), mode(&stage)),
    (&[(CSV, Reply::Dropped)][..], Mode::Read)
  );

  let stage = stage_with(with_a_plan(Mode::Read));
  let mut screen = page(&stage);
  screen.key("Esc");
  screen.settle();
  assert!(screen.is_there("proposed-plan"), "the focus was not in the card");
  screen.click("proposed-plan-different");
  screen.write("Leave the tests");
  screen.key("Esc");
  is_gone(&mut screen);
  assert_eq!(answers(&stage), [(CSV, Reply::Dropped)]);
}

#[test]
fn plans_follow_the_mode_that_is_set_by_hand() {
  let stage = stage_with(with_a_plan(Mode::Read));
  let mut screen = page(&stage);
  for (mode, says) in [
    (Mode::Autopilot, "Start"),
    (Mode::Read, "Start and allow edits"),
    (Mode::Write, "Start"),
    (Mode::Autopilot, "Start"),
  ] {
    stage.chat(CSV, |chat| chat.listed.mode = mode);
    screen.until("the button says it", |screen| {
      screen.text("proposed-plan-answer") == says
    });
    assert_eq!(screen.is_there("proposed-plan-ways"), mode == Mode::Read);
  }
  is_seen(&mut screen);
  screen.click("proposed-plan-answer");
  is_gone(&mut screen);
  assert_eq!((&*answers(&stage), mode(&stage)), (&says(ASKS)[..], Mode::Autopilot));
}

#[test]
fn plans_keep_the_words_while_another_chat_is_shown() {
  let stage = stage_with(with_a_plan(Mode::Read));
  stage.change(|world| {
    let routes = world.chats.iter_mut().find(|chat| chat.listed.id == ROUTES);
    let mut chat = with_a_plan(Mode::Write);
    chat.listed.id = ROUTES;
    *routes.unwrap() = chat;
  });
  let mut screen = page(&stage);
  screen.click("proposed-plan-different");
  screen.write("Leave the tests");
  screen.open(ROUTES);
  is_seen(&mut screen);
  assert_eq!(screen.value("proposed-plan-different"), "");
  assert_eq!(screen.text("proposed-plan-answer"), "Start");
  screen.open(CSV);
  is_seen(&mut screen);
  assert_eq!(screen.value("proposed-plan-different"), "Leave the tests");
  screen.click("proposed-plan-answer");
  is_gone(&mut screen);
  assert_eq!(answers(&stage), says(sends_back("Leave the tests")));
  screen.open(ROUTES);
  screen.awaits_id("proposed-plan");
}

#[test]
fn plans_go_when_the_turn_is_stopped_or_another_window_has_answered() {
  let ends: [fn(&mut Conversation); 2] = [
    |chat| chat.ends(Ended::Stopped),
    |chat| {
      let question = chat.open_questions()[0];
      chat.answered(question, Reply::Plan(ASKS));
    },
  ];
  for end in ends {
    let stage = stage_with(with_a_plan(Mode::Read));
    let mut screen = page(&stage);
    screen.click("proposed-plan-different");
    screen.write("Leave ");
    stage.chat(CSV, end);
    is_gone(&mut screen);
    screen.settle();
    screen.write("the tests");
    assert_eq!(screen.value("message-text"), "", "their Enter would send it");
    assert_eq!(answers(&stage), []);
  }
}

#[test]
fn plans_whose_answer_does_not_arrive_say_so_and_can_be_answered_again() {
  let stage = stage_with(with_a_plan(Mode::Read));
  stage.refuses(is_answer, "The disk with `chats.db` is full.");
  let mut screen = page(&stage);
  screen.click("proposed-plan-different");
  screen.write("Leave them");
  let held = stage.holds(is_answer);
  screen.click("proposed-plan-answer");
  screen.click("proposed-plan-answer");
  screen.click("proposed-plan-close");
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage).len(), 1, "it is on its way");
  held.go();
  screen.awaits("The disk with chats.db is full.");
  assert_eq!(screen.value("proposed-plan-different"), "Leave them");

  stage.obeys();
  let (is_lost, held) = (Arc::new(AtomicBool::new(false)), stage.holds(is_answer));
  let loses = is_lost.clone();
  stage.answers(move |ask| {
    let is_first = is_answer(ask) && !loses.swap(true, Ordering::Relaxed);
    is_first.then(|| Err(refusal("Nobody hears this.")))
  });
  screen.click("proposed-plan-answer");
  screen.settle();
  stage.cut();
  screen.awaits("The runner, which does the work, has stopped.");
  held.go();
  screen.until("the first one is lost", |_| is_lost.load(Ordering::Relaxed));
  stage.forget_asked();
  is_seen(&mut screen);
  assert_eq!(screen.value("proposed-plan-different"), "Leave them");
  screen.click("proposed-plan-answer");
  is_gone(&mut screen);
  assert_eq!(answers(&stage), says(sends_back("Leave them")));
}

#[test]
fn plans_make_room_for_the_question_that_waits_behind_them() {
  let mut chat = with_a_plan(Mode::Read);
  let run = ToolCall {
    id: "r".to_owned(),
    tool: "run_command".to_owned(),
    arguments: json!({ "command": "cargo test" }),
  };
  chat.step(Step::ToolCall(run.clone()));
  chat.asks(who("Codex"), scene::runs(run, "cargo test", false));
  let stage = stage_with(chat);
  let mut screen = page(&stage);
  assert!(!screen.is_there("approval"));
  screen.click("proposed-plan-answer");
  is_gone(&mut screen);
  screen.awaits_id("approval");
  assert_eq!(answers(&stage), says(ALLOWS));
}
