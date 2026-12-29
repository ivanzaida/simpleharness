use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use serde_json::json;
use simpleharness::chat::question::{QuestionCard, QuestionCardProps};
use simpleharness::desk::Desk;
use simpleharness_link::chat::{Begun, ChatId, Question, Reply};
use simpleharness_link::messages::Ask;
use simpleharness_link::question::{Choice, ChoiceOption, Picked, Who};
use simpleharness_link::turn::{Ended, HelperNews, Step};
use simpleharness_ui::controls::quiet;
use simpleharness_ui::message_box::{MessageBox, State};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::theme::Space;

use crate::support::conversation::{Conversation, helper, who};
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, ROUTES, codex, csv, deepseek_flash, now};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::world::refusal;

const SIZE: (u32, u32) = (792, 900);

fn asks(question: &str, options: &[(&str, &str)], several: bool) -> Choice {
  let options = options.iter().map(|(label, description)| ChoiceOption {
    label: (*label).to_owned(),
    description: (*description).to_owned(),
  });
  Choice {
    question: question.to_owned(),
    options: options.collect(),
    several,
  }
}

pub fn where_to() -> Choice {
  asks(
    "Where should the fix be mentioned?",
    &[
      ("CHANGELOG.md", "Every fix since 1.4 is listed there."),
      ("The release page on GitHub", "The draft for 1.5 has no text yet."),
      ("Both", "The same two sentences in each."),
    ],
    false,
  )
}

pub fn blank_lines() -> [Choice; 3] {
  [
    asks(
      "What should the import do with a blank line inside a file?",
      &[
        ("Skip it and write it to the log", ""),
        ("Skip it", ""),
        ("Stop there, as it does today", ""),
      ],
      false,
    ),
    asks(
      "Which cases should the tests cover?",
      &[
        ("One blank line between two rows", ""),
        ("Several blank lines at the end", ""),
        ("A line with only spaces", ""),
        ("A file with nothing but blank lines", ""),
      ],
      true,
    ),
    asks("What should the log file be called?", &[], false),
  ]
}

pub fn nightly() -> Choice {
  asks(
    "Two tests in tests/nightly.rs expect the import to stop at a blank line, and three files in tests/data have one in \
     the middle. If blank lines are skipped there too, those tests no longer hold. What should I do with them?",
    &[
      (
        "Change both tests to expect every row",
        "The three files stay as they are. Both tests then check that the rows after a blank line arrive, and that \
         import.log names the right line of the right file. Whoever used the stop to find broken files has to look into \
         the log from now on, so I would say that in the README as well.",
      ),
      (
        "Keep both tests and add a setting",
        "skip_blank_lines goes into nightly.toml and is off unless somebody turns it on. The nightly import behaves as \
         before, and both tests stay. The server needs the new line in its settings, and the import then has two ways to \
         go, each of which needs a test of its own.",
      ),
      (
        "Remove both tests",
        "They only check what the import did until now. New tests for blank lines take their place, and the files in \
         tests/data that nothing else uses go as well. Should you want the old behaviour back one day, git still has the \
         tests, and the files too.",
      ),
      (
        "Leave them, and skip blank lines only at the end of a file",
        "A blank line in the middle still stops the import, with the message it has today, and both tests stay. That \
         mends the files from the harbour office, which end with two empty lines, but not those of the winter timetable, \
         which have a gap between two days.",
      ),
    ],
    false,
  )
}

fn begins(chat: &mut Conversation, said: &str, by: &Begun) {
  chat.wait(60);
  chat.said(said);
  chat.begins(by);
  chat.step(Step::Session("019ce2b4-7a51-7d30-8c1e-4be5a2f0c9d6".to_owned()));
  chat.wait(5);
}

fn explores(chat: &mut Conversation, files: &[&str]) {
  for (at, file) in files.iter().enumerate() {
    chat.uses(&format!("e{at}"), "read_file", json!({"path": file}), "1\tferries\n");
  }
  chat.uses(
    "es",
    "search",
    json!({"pattern": "blank", "path": "."}),
    "README.md\n12:ferries\n",
  );
  chat.wait(6);
}

fn wants_to_know(mut chat: Conversation, who: Who, questions: impl Into<Vec<Choice>>) -> Conversation {
  let questions = questions.into();
  chat.calls("q", "ask_user", json!({"questions": questions}));
  chat.asks(who, Question::Choices(questions));
  chat.ends_at(now());
  chat
}

fn release_notes() -> Conversation {
  let mut chat = csv(Far::Passed);
  begins(&mut chat, "Put the fix into the release notes as well.", &codex());
  explores(&mut chat, &["CHANGELOG.md", "README.md"]);
  chat.text("There are two places for that.");
  wants_to_know(chat, who("Codex"), [where_to()])
}

fn fixes_that() -> Conversation {
  let mut chat = csv(Far::Passed);
  begins(&mut chat, "Fix that as well.", &codex());
  chat.text("That can go several ways, and it changes what your users see.");
  wants_to_know(chat, who("Codex"), blank_lines())
}

fn nightly_import() -> Conversation {
  let mut chat = csv(Far::Passed);
  begins(&mut chat, "Fix that as well.", &codex());
  chat.text(
    "Blank lines are skipped now, and import.log says which line of which file it was. The six tests for CSV files pass; \
     I haven’t run the others.",
  );
  chat.ends(Ended::Done);
  begins(&mut chat, "Do the same for the nightly import.", &codex());
  let files = ["src/nightly.rs", "tests/nightly.rs", "nightly.toml", "README.md"];
  explores(&mut chat, &files);
  chat.text("Two tests stand in the way there.");
  wants_to_know(chat, who("Codex"), [nightly()])
}

fn only(questions: impl Into<Vec<Choice>>) -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  begins(&mut chat, "Fix that as well.", &codex());
  wants_to_know(chat, who("Codex"), questions)
}

fn stage_with(chat: Conversation) -> Stage {
  Stage::with(scene::world_with(chat))
}

fn page(stage: &Stage, size: (u32, u32)) -> Screen<'_> {
  let text = Signal::new(String::new());
  let (agent, on_press) = (Arc::new(|_: &mut _| Row::new().into()), Arc::new(|_| {}));
  let mut screen = Screen::of(stage, size, move |ctx| {
    let desk = Desk::of(ctx);
    let chat = desk.known.shown().get();
    let asked = chat.asked.get().first().cloned();
    let card = asked.map(|asked| {
      ctx.mount::<QuestionCard>(QuestionCardProps {
        chat,
        asked,
        waiting_behind: 0,
      })
    });
    let message = MessageBox {
      id: "message".into(),
      text: text.clone(),
      hint: "Answer the question above".to_owned(),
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
      names: Signal::new(None),
      agent: agent.clone(),
      on_press: on_press.clone(),
    };
    let elsewhere = quiet("Elsewhere").id("elsewhere").on_click(|_| {});
    Column::new()
      .padding(Space::Lg)
      .spacing(Space::Sm)
      .child(elsewhere)
      .with_children(card)
      .child(Element::from(message))
      .into()
  });
  screen.open(CSV);
  screen.settle();
  screen
}

fn answers(stage: &Stage) -> Vec<(ChatId, Reply)> {
  stage.asked(|ask| match ask {
    Ask::Answer { chat, reply, .. } => Some((*chat, reply.clone())),
    _ => None,
  })
}

fn is_answer(ask: &Ask) -> bool {
  matches!(ask, Ask::Answer { .. })
}

fn picked(labels: &[&str], words: Option<&str>) -> Picked {
  Picked {
    labels: labels.iter().map(|label| (*label).to_owned()).collect(),
    words: words.map(str::to_owned),
  }
}

fn says(picked: impl IntoIterator<Item = Picked>) -> [(ChatId, Reply); 1] {
  [(CSV, Reply::Picked(picked.into_iter().collect()))]
}

fn chosen(screen: &mut Screen<'_>) -> Vec<usize> {
  let choices = screen.ids("question-choice-").len();
  let is_chosen = |at: &usize| {
    let checked = screen.said(&format!("question-choice-{at}"), "a11y_checked");
    checked.as_deref() == Some("true")
  };
  (0..choices).filter(is_chosen).collect()
}

fn write(screen: &mut Screen<'_>, words: &str) {
  screen.click("question-words");
  screen.write(words);
}

#[track_caller]
fn is_gone(screen: &mut Screen<'_>) {
  screen.until("the card is gone", |screen| !screen.is_there("question"));
}

#[track_caller]
fn shows_place(screen: &mut Screen<'_>, place: &str) {
  screen.settle();
  let card = screen.text("question");
  assert!(card.contains(place), "{card}");
}

#[test]
fn questions_are_answered_with_a_press() {
  let stage = stage_with(release_notes());
  let mut screen = page(&stage, SIZE);
  assert!(screen.shows("Where should the fix be mentioned?"));
  assert!(!screen.is_there("question-skip") && !screen.is_there("question-after"));
  assert_eq!(chosen(&mut screen), [0; 0], "nothing is chosen beforehand");
  assert_eq!(screen.said("question-choice-0", "a11y_role").as_deref(), Some("radio"));
  screen.click("question-answer");
  screen.settle();
  assert_eq!(answers(&stage), []);

  screen.click("question-choice-0");
  screen.click("question-choice-2");
  assert_eq!(chosen(&mut screen), [2]);
  write(&mut screen, "In two sentences.");
  let number = stage.world(|world| world.chats[0].open_questions());
  screen.click("question-answer");
  is_gone(&mut screen);
  assert_eq!(answers(&stage), says([picked(&["Both"], Some("In two sentences."))]));
  let questions = stage.asked(|ask| match ask {
    Ask::Answer { question, .. } => Some(*question),
    _ => None,
  });
  assert_eq!(questions, number);
}

#[test]
fn questions_take_own_words_in_place_of_an_answer() {
  let stage = stage_with(only([where_to()]));
  let mut screen = page(&stage, SIZE);
  assert_eq!(screen.label("question-words"), "Or in your own words");
  write(&mut screen, " ");
  screen.click("question-answer");
  screen.settle();
  assert_eq!(answers(&stage), [], "a space is no answer");
  write(&mut screen, "Nowhere");
  screen.key("Enter");
  screen.write("yet");
  assert_eq!(screen.value("question-words"), " Nowhere\nyet");
  screen.click("question-answer");
  is_gone(&mut screen);
  assert_eq!(answers(&stage), says([picked(&[], Some("Nowhere\nyet"))]));
}

#[test]
fn questions_give_own_words_six_lines_at_most() {
  let stage = stage_with(only([where_to()]));
  let mut screen = page(&stage, SIZE);
  screen.click("question-words");
  let mut heights = vec![screen.bounds("question-words").height];
  for _ in 0..7 {
    screen.key("Enter");
    screen.settle();
    heights.push(screen.bounds("question-words").height);
  }
  assert!(heights[..6].is_sorted_by(|one, next| one < next), "{heights:?}");
  assert!(heights[5..].iter().all(|height| *height == heights[5]), "{heights:?}");
}

#[test]
fn questions_come_one_after_the_other() {
  let stage = stage_with(only(blank_lines()));
  let mut screen = page(&stage, SIZE);
  shows_place(&mut screen, "1 of 3");
  assert_eq!(screen.text("question-answer"), "Next");
  screen.click("question-choice-1");
  screen.click("question-skip");
  shows_place(&mut screen, "1 of 3");
  screen.click("question-answer");

  shows_place(&mut screen, "2 of 3");
  assert!(screen.shows("Choose all that fit."));
  assert_eq!(
    screen.said("question-choice-0", "a11y_role").as_deref(),
    Some("checkbox")
  );
  for choice in [3, 0, 1, 0] {
    screen.click(&format!("question-choice-{choice}"));
  }
  assert_eq!(chosen(&mut screen), [1, 3]);
  write(&mut screen, "And a line with only commas");
  screen.click("question-before");
  shows_place(&mut screen, "1 of 3");
  assert_eq!(chosen(&mut screen), [1]);
  assert_eq!(screen.value("question-words"), "");
  screen.click("question-after");
  shows_place(&mut screen, "2 of 3");
  assert_eq!(chosen(&mut screen), [1, 3]);
  assert_eq!(screen.value("question-words"), "And a line with only commas");
  screen.click("question-after");

  shows_place(&mut screen, "3 of 3");
  assert_eq!(screen.label("question-words"), "Your answer");
  assert_eq!(screen.text("question-answer"), "Answer");
  assert_eq!(answers(&stage), []);
  screen.click("question-skip");
  is_gone(&mut screen);
  let cases = ["Several blank lines at the end", "A file with nothing but blank lines"];
  let expected = [
    picked(&["Skip it"], None),
    picked(&cases, Some("And a line with only commas")),
    picked(&[], None),
  ];
  assert_eq!(answers(&stage), says(expected));
}

#[test]
fn questions_that_were_passed_over_are_left_out() {
  let stage = stage_with(only(blank_lines()));
  let mut screen = page(&stage, SIZE);
  screen.click("question-after");
  screen.settle();
  screen.click("question-after");
  shows_place(&mut screen, "3 of 3");
  write(&mut screen, "import.log");
  screen.click("question-answer");
  is_gone(&mut screen);
  let expected = [picked(&[], None), picked(&[], None), picked(&[], Some("import.log"))];
  assert_eq!(answers(&stage), says(expected));
}

#[test]
fn questions_keep_what_was_said_while_another_chat_is_shown() {
  let stage = stage_with(only(blank_lines()));
  stage.change(|world| {
    let routes = world.chats.iter_mut().find(|chat| chat.listed.id == ROUTES);
    let mut chat = only(blank_lines());
    chat.listed.id = ROUTES;
    *routes.unwrap() = chat;
  });
  let same = stage.world(|world| {
    let open = |id| {
      world
        .chats
        .iter()
        .find(|chat| chat.listed.id == id)
        .map(Conversation::open_questions)
    };
    open(CSV) == open(ROUTES)
  });
  assert!(same, "both have the same number");
  let mut screen = page(&stage, SIZE);
  screen.click("question-choice-2");
  screen.click("question-answer");
  shows_place(&mut screen, "2 of 3");
  screen.click("question-choice-1");
  write(&mut screen, "And commas");

  screen.open(ROUTES);
  shows_place(&mut screen, "1 of 3");
  assert_eq!(chosen(&mut screen), [0; 0]);
  screen.click("question-choice-0");
  screen.click("question-answer");
  shows_place(&mut screen, "2 of 3");
  assert_eq!(
    (chosen(&mut screen), screen.value("question-words")),
    (vec![], String::new())
  );

  screen.open(CSV);
  shows_place(&mut screen, "2 of 3");
  assert_eq!(chosen(&mut screen), [1]);
  assert_eq!(screen.value("question-words"), "And commas");
  screen.click("question-before");
  screen.settle();
  assert_eq!(chosen(&mut screen), [2]);
  screen.click("question-close");
  is_gone(&mut screen);
  assert_eq!(answers(&stage), [(CSV, Reply::Dropped)]);
  screen.open(ROUTES);
  shows_place(&mut screen, "2 of 3");
}

#[test]
fn questions_are_all_dropped_by_the_cross_and_by_escape_in_the_card() {
  let stage = stage_with(only(blank_lines()));
  let mut screen = page(&stage, SIZE);
  screen.click("question-choice-1");
  screen.click("question-close");
  is_gone(&mut screen);
  assert_eq!(answers(&stage), [(CSV, Reply::Dropped)]);

  let stage = stage_with(only(blank_lines()));
  let mut screen = page(&stage, SIZE);
  screen.key("Esc");
  screen.settle();
  assert!(screen.is_there("question"), "the focus was not in the card");
  write(&mut screen, "import");
  screen.key("Esc");
  is_gone(&mut screen);
  assert_eq!(answers(&stage), [(CSV, Reply::Dropped)]);
}

#[test]
fn questions_that_wait_behind_another_stay_after_a_double_click_on_its_cross() {
  let stage = stage_with(only([where_to()]));
  stage.chat(CSV, |chat| {
    chat.asks(who("Codex"), Question::Choices(vec![blank_lines()[0].clone()]));
  });
  let mut screen = page(&stage, SIZE);
  assert!(screen.shows("Where should the fix be mentioned?"));
  screen.click("question-close");
  screen.until("the next one is there", |screen| {
    screen.shows("What should the import do with a blank line inside a file?")
  });
  screen.click("question-close");
  screen.settle();
  assert!(screen.is_there("question"));
  assert_eq!(answers(&stage), [(CSV, Reply::Dropped)]);
  screen.wait(DOUBLE);
  screen.click("question-close");
  is_gone(&mut screen);
  assert_eq!(answers(&stage).len(), 2);
}

#[test]
fn questions_are_answered_with_ctrl_enter_wherever_the_focus_is() {
  let stage = stage_with(only(blank_lines()));
  let mut screen = page(&stage, SIZE);
  screen.write("Later");
  screen.key("Ctrl+Enter");
  shows_place(&mut screen, "1 of 3");
  screen.click("question-choice-0");
  screen.click("message-text");
  screen.hold("Ctrl+Enter", 4);
  shows_place(&mut screen, "2 of 3");
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.click("question-choice-2");
  screen.click("elsewhere");
  screen.key("Ctrl+Enter");
  shows_place(&mut screen, "3 of 3");
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), []);
  write(&mut screen, "import.log");
  screen.key("Ctrl+Enter");
  is_gone(&mut screen);
  let expected = [
    picked(&["Skip it and write it to the log"], None),
    picked(&["A line with only spaces"], None),
    picked(&[], Some("import.log")),
  ];
  assert_eq!(answers(&stage), says(expected));
  assert_eq!(screen.value("message-text"), "Later");
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage).len(), 1);
}

#[test]
fn questions_have_the_focus_after_ctrl_enter_also_when_an_answer_was_pressed() {
  let stage = stage_with(only(blank_lines()));
  let mut screen = page(&stage, SIZE);
  screen.click("question-choice-1");
  screen.key("Ctrl+Enter");
  shows_place(&mut screen, "2 of 3");
  assert_eq!(screen.focus().as_deref(), Some("question-choice-0"));
  screen.key("Space");
  assert_eq!(chosen(&mut screen), [0]);
  screen.click("question-choice-2");
  screen.key("Ctrl+Enter");
  shows_place(&mut screen, "3 of 3");
  assert_eq!(screen.focus().as_deref(), Some("question-words"));
  screen.write("import.log");
  assert_eq!(screen.value("question-words"), "import.log");
}

#[test]
fn questions_have_the_focus_after_ctrl_enter_when_no_field_has_it() {
  let stage = stage_with(only(blank_lines()));
  let mut screen = page(&stage, SIZE);
  screen.click("question-choice-1");
  screen.click("elsewhere");
  screen.key("Ctrl+Enter");
  shows_place(&mut screen, "2 of 3");
  assert_eq!(screen.focus().as_deref(), Some("question-choice-0"));
}

#[test]
fn questions_are_answered_with_the_keys_alone() {
  let stage = stage_with(only(blank_lines()));
  let mut screen = page(&stage, SIZE);
  let field = screen.focus();
  while screen.focus().as_deref() != Some("question-choice-0") {
    screen.key("Shift+Tab");
    assert_ne!(screen.focus(), field, "it is there on the way round");
  }
  screen.key("Down");
  screen.key("Space");
  assert_eq!(chosen(&mut screen), [1]);
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("question-words"));
  screen.key("Tab");
  assert_eq!(
    screen.focus().as_deref(),
    Some("question-answer"),
    "one cannot skip now"
  );
  screen.key("Enter");
  shows_place(&mut screen, "2 of 3");
  assert_eq!(screen.focus().as_deref(), Some("question-choice-0"));
  screen.key("Space");
  screen.key("Ctrl+Enter");
  shows_place(&mut screen, "3 of 3");
  assert_eq!(screen.focus().as_deref(), Some("question-words"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("question-skip"));
  screen.key("Enter");
  is_gone(&mut screen);
  screen.settle();
  assert_eq!(screen.focus(), field, "one goes on writing");
  let expected = [
    picked(&["Skip it"], None),
    picked(&["One blank line between two rows"], None),
    picked(&[], None),
  ];
  assert_eq!(answers(&stage), says(expected));
}

#[test]
fn questions_have_the_focus_after_a_press_that_leads_to_them() {
  let stage = stage_with(only(blank_lines()));
  let mut screen = page(&stage, SIZE);
  let presses = [
    ("question-skip", "2 of 3", "question-choice-0"),
    ("question-skip", "3 of 3", "question-words"),
    ("question-before", "2 of 3", "question-choice-0"),
    ("question-before", "1 of 3", "question-choice-0"),
    ("question-after", "2 of 3", "question-choice-0"),
    ("question-after", "3 of 3", "question-words"),
  ];
  for (button, place, focus) in presses {
    screen.click(button);
    shows_place(&mut screen, place);
    assert_eq!(screen.focus().as_deref(), Some(focus), "{button} to {place}");
    screen.wait(DOUBLE);
  }
  screen.click("question-before");
  screen.click("question-before");
  shows_place(&mut screen, "1 of 3");
  screen.key("Down");
  screen.key("Space");
  assert_eq!(chosen(&mut screen), [1]);
  screen.click("question-answer");
  shows_place(&mut screen, "2 of 3");
  assert_eq!(screen.focus().as_deref(), Some("question-choice-0"));
}

#[test]
fn questions_leave_the_focus_on_an_arrow_whose_key_can_be_pressed_again() {
  let stage = stage_with(only(blank_lines()));
  let mut screen = page(&stage, SIZE);
  while screen.focus().as_deref() != Some("question-after") {
    screen.key("Shift+Tab");
  }
  screen.key("Enter");
  shows_place(&mut screen, "2 of 3");
  assert_eq!(screen.focus().as_deref(), Some("question-after"));
  screen.key("Enter");
  shows_place(&mut screen, "3 of 3");
  assert_eq!(screen.focus().as_deref(), Some("question-words"));
}

#[test]
fn questions_take_no_focus_when_they_come() {
  let mut chat = csv(Far::Passed);
  begins(&mut chat, "Fix that as well.", &codex());
  let stage = stage_with(chat);
  let mut screen = page(&stage, SIZE);
  screen.write("Also look at ");
  stage.chat(CSV, |chat| {
    chat.calls("q", "ask_user", json!({"questions": blank_lines()}));
    chat.asks(who("Codex"), Question::Choices(blank_lines().into()));
  });
  screen.awaits_id("question");
  screen.settle();
  screen.write("the log");
  assert_eq!(screen.value("message-text"), "Also look at the log");
  assert_eq!(screen.value("question-words"), "");
}

#[test]
fn questions_whose_answer_does_not_arrive_keep_everything_and_say_so() {
  let stage = stage_with(only(blank_lines()));
  stage.refuses(is_answer, "The disk with `chats.db` is full.");
  let mut screen = page(&stage, SIZE);
  screen.click("question-choice-1");
  screen.click("question-answer");
  screen.settle();
  screen.click("question-after");
  shows_place(&mut screen, "3 of 3");
  write(&mut screen, "import.log");
  let held = stage.holds(is_answer);
  screen.key("Ctrl+Enter");
  screen.settle();
  screen.key("Ctrl+Enter");
  screen.key("Esc");
  screen.write("!");
  for id in ["question-answer", "question-close", "question-before"] {
    screen.click(id);
  }
  screen.settle();
  shows_place(&mut screen, "3 of 3");
  assert_eq!(answers(&stage).len(), 1, "it is on its way");
  held.go();
  screen.awaits("The disk with chats.db is full.");
  screen.settle();
  shows_place(&mut screen, "3 of 3");
  assert_eq!(screen.value("question-words"), "import.log");
  screen.leave();
  screen.picture("questions-refused");

  screen.open(ROUTES);
  screen.open(CSV);
  assert!(
    screen.shows("The disk with chats.db is full."),
    "it is said when one comes back too"
  );
  screen.click("question-before");
  screen.settle();
  screen.click("question-before");
  screen.settle();
  assert_eq!(chosen(&mut screen), [1]);
  screen.click("question-after");
  screen.settle();
  screen.click("question-after");
  screen.settle();

  stage.obeys();
  stage.forget_asked();
  screen.click("question-answer");
  is_gone(&mut screen);
  let expected = [
    picked(&["Skip it"], None),
    picked(&[], None),
    picked(&[], Some("import.log")),
  ];
  assert_eq!(answers(&stage), says(expected));
}

#[test]
fn questions_can_be_answered_again_after_the_connection_was_lost() {
  let stage = stage_with(only([where_to()]));
  let mut screen = page(&stage, SIZE);
  screen.click("question-choice-1");
  write(&mut screen, "With a link");
  let (is_lost, held) = (Arc::new(AtomicBool::new(false)), stage.holds(is_answer));
  let loses = is_lost.clone();
  stage.answers(move |ask| {
    let is_first = is_answer(ask) && !loses.swap(true, Ordering::Relaxed);
    is_first.then(|| Err(refusal("Nobody hears this.")))
  });
  screen.click("question-answer");
  screen.settle();
  stage.cut();
  screen.awaits("The runner, which does the work, has stopped.");
  held.go();
  screen.until("the first one is lost", |_| is_lost.load(Ordering::Relaxed));
  stage.forget_asked();
  screen.settle();
  assert_eq!(chosen(&mut screen), [1]);
  assert_eq!(screen.value("question-words"), "With a link");
  screen.click("question-answer");
  is_gone(&mut screen);
  let expected = picked(&["The release page on GitHub"], Some("With a link"));
  assert_eq!(answers(&stage), says([expected]));
}

#[test]
fn questions_lead_the_focus_while_their_answer_is_on_its_way() {
  let stage = stage_with(only([where_to()]));
  stage.refuses(is_answer, "The disk is full.");
  let mut screen = page(&stage, SIZE);
  let field = screen.focus();
  write(&mut screen, "Nowhere");
  screen.click("question-choice-1");
  let held = stage.holds(is_answer);
  screen.key("Ctrl+Enter");
  screen.settle();
  screen.picture("questions-on-the-way");
  held.go();
  screen.awaits("The disk is full.");
  screen.settle();
  assert_eq!(
    screen.focus().as_deref(),
    Some("question-choice-1"),
    "one can go on here"
  );

  screen.click("elsewhere");
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("elsewhere"), "it was not in the card");

  stage.obeys();
  let held = stage.holds(is_answer);
  screen.click("question-answer");
  screen.settle();
  screen.click("elsewhere");
  held.go();
  is_gone(&mut screen);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("elsewhere"), "one has gone on there");

  let stage = stage_with(only([where_to()]));
  let mut screen = page(&stage, SIZE);
  let held = stage.holds(is_answer);
  screen.click("question-choice-1");
  screen.click("question-answer");
  screen.settle();
  held.go();
  is_gone(&mut screen);
  screen.settle();
  assert_eq!(screen.focus(), field, "also for whoever uses the mouse");
}

#[test]
fn questions_are_answered_once_also_before_the_news_of_it_are_there() {
  let stage = stage_with(only([where_to()]));
  let mut screen = page(&stage, SIZE);
  screen.click("question-choice-1");
  let held = stage.holds_news();
  screen.click("question-answer");
  screen.until("it was asked", |screen| !answers(screen.stage).is_empty());
  screen.settle();
  assert!(screen.is_there("question"));
  screen.key("Ctrl+Enter");
  screen.click("question-answer");
  screen.click("question-close");
  screen.settle();
  held.go();
  is_gone(&mut screen);
  screen.settle();
  assert_eq!(answers(&stage).len(), 1);
}

#[test]
fn questions_that_are_withdrawn_go_and_the_next_one_begins_anew() {
  let stage = stage_with(only(blank_lines()));
  let mut screen = page(&stage, SIZE);
  screen.click("question-choice-1");
  screen.click("question-answer");
  shows_place(&mut screen, "2 of 3");
  write(&mut screen, "And com");
  stage.chat(CSV, |chat| {
    chat.asks(who("Codex"), Question::Choices(blank_lines().into()));
    let first = chat.open_questions()[0];
    chat.answered(first, Reply::Dropped);
  });
  shows_place(&mut screen, "1 of 3");
  assert_eq!(chosen(&mut screen), [0; 0]);
  assert_eq!(screen.value("question-words"), "");
  assert_ne!(
    screen.focus().as_deref(),
    Some("message-text"),
    "Enter would send the rest of what is being written"
  );
  stage.chat(CSV, |chat| chat.ends(Ended::Stopped));
  is_gone(&mut screen);
  assert_eq!(answers(&stage), []);
}

#[test]
fn questions_of_a_helper_say_whose_they_are() {
  let mut chat = csv(Far::Passed);
  begins(&mut chat, "Fix that as well.", &scene::claude());
  let task = "Add tests for blank lines.".to_owned();
  chat.calls(
    "d",
    "delegate",
    json!({"agent": "DeepSeek", "name": "blank", "task": task}),
  );
  chat.helps(
    2,
    HelperNews::Begun {
      by: deepseek_flash(),
      name: "blank".to_owned(),
      task,
      call: "d".to_owned(),
      terms: Default::default(),
    },
  );
  let [.., name] = blank_lines();
  chat.asks(helper("DeepSeek", "Claude Code", 2), Question::Choices(vec![name]));
  chat.ends_at(now());
  let stage = stage_with(chat);
  let mut screen = page(&stage, SIZE);
  let card = screen.text("question");
  assert!(
    card.contains("blank · DeepSeek What should the log file be called?"),
    "{card}"
  );
  screen.picture("questions-helper");
}

#[test]
fn questions_of_any_length_are_read_and_answered_in_a_small_window() {
  let words = |letters: usize| "The import finds rows of two years. ".repeat(letters / 36 + 1)[..letters].to_owned();
  let labels = [0, 1, 2, 3].map(|at| format!("{at} {}", words(198)));
  let description = words(1000);
  let options = labels.iter().map(|label| (&**label, &*description)).collect::<Vec<_>>();
  let long = || [asks(&words(2000), &options, false)];
  let stage = stage_with(only(long()));
  let mut screen = page(&stage, (900, 600));
  let card = screen.bounds("question");
  assert_eq!(card.height, 300.0, "half of the window");
  let out = screen.sticks_out_of("question");
  assert!(out.is_empty(), "{out:#?}");
  screen.picture("questions-long-small");
  let stays = ["question-close", "question-words", "question-answer"];
  let places = stays.map(|id| screen.bounds(id));
  assert!(!screen.in_view("question-choice-3"));
  let (mut seen, step) = (screen.bounds("question-choice-0").y, 100.0);
  while !screen.in_view("question-choice-3") {
    screen.scroll("question-body", step);
    screen.settle();
    let now = screen.bounds("question-choice-0").y;
    assert_eq!(seen - now, step, "nothing is passed over");
    seen = now;
  }
  assert_eq!(stays.map(|id| screen.bounds(id)), places);
  screen.click("question-choice-3");
  write(&mut screen, "And say so in the README.");
  screen.click("question-answer");
  is_gone(&mut screen);
  let said = [picked(&[&labels[3]], Some("And say so in the README."))];
  assert_eq!(answers(&stage), says(said));

  let stage = stage_with(only(long()));
  let mut screen = page(&stage, (900, 600));
  screen.click("elsewhere");
  while screen.focus().as_deref() != Some("question-choice-0") {
    screen.key("Tab");
    assert_ne!(screen.focus().as_deref(), Some("question-words"));
  }
  for _ in 0..3 {
    screen.key("Down");
  }
  screen.key("Space");
  screen.key("Ctrl+Enter");
  is_gone(&mut screen);
  assert_eq!(answers(&stage), says([picked(&[&labels[3]], None)]));
}

#[test]
fn questions_wait_dimmed_without_a_runner() {
  let stage = stage_with(only([where_to()]));
  let mut screen = page(&stage, SIZE);
  screen.click("question-choice-1");
  stage.reach(Reach::Fails("access is denied".to_owned()));
  stage.crash();
  screen.until("the runner is gone", |screen| screen.desk.known.is_away());
  screen.settle();
  screen.click("question-choice-0");
  screen.click("question-answer");
  screen.click("question-close");
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(chosen(&mut screen), [1]);
  assert!(screen.shows("Where should the fix be mentioned?"));
  assert!(!screen.shows("is not there"));
  assert_eq!(answers(&stage), []);
  screen.picture("questions-without-a-runner");
  stage.reach(Reach::Works);
  screen.desk.known.try_again();
  is_gone(&mut screen);
}

#[test]
fn questions_render_only_with_what_they_show() {
  let stage = stage_with(only(blank_lines()));
  let mut screen = page(&stage, SIZE);
  screen.click("question-words");
  let renders = screen.renders(|screen| screen.write("import.log"));
  let is_still = |renders: &std::collections::BTreeMap<&str, usize>| {
    ["QuestionCard", "Answering", "Card"]
      .iter()
      .all(|name| !renders.contains_key(name))
  };
  assert!(is_still(&renders), "{renders:?}");
  let renders = screen.renders(|screen| {
    screen.stage.chat(CSV, |chat| _ = chat.step(Step::Context(95_000)));
  });
  assert!(is_still(&renders), "{renders:?}");
  let renders = screen.renders(|screen| screen.click("question-choice-1"));
  assert_eq!(renders.get("Answering"), Some(&1), "{renders:?}");
  assert!(!renders.contains_key("QuestionCard"), "{renders:?}");
}

#[test]
fn questions_look_as_drawn() {
  let stage = stage_with(release_notes());
  let mut screen = page(&stage, SIZE);
  let card = screen.bounds("question");
  assert_eq!(card.width, 760.0);
  assert!((card.height - 269.0).abs() <= 2.0, "{}", card.height);

  let stage = stage_with(fixes_that());
  let mut screen = page(&stage, SIZE);
  screen.click("question-choice-0");
  screen.click("question-answer");
  screen.settle();
  screen.click("question-choice-0");
  screen.click("question-choice-1");
  write(&mut screen, "And a line with only commas");
  screen.settle();
  let height = screen.bounds("question").height;
  assert!((height - 267.0).abs() <= 2.0, "{height}");

  let stage = stage_with(nightly_import());
  let mut screen = page(&stage, SIZE);
  screen.click("question-choice-0");
  screen.settle();
  assert_eq!(screen.bounds("question").height, 450.0);
}
