use serde_json::{Value, json};
use simpleharness::place::{Pane, Place};
use simpleharness_link::approval::{Approval, Decision, Mode, Need, Offer};
use simpleharness_link::chat::{ChatId, Compacted, Question, Reply, What};
use simpleharness_link::commands::Whose;
use simpleharness_link::goal::{Check, Goal, State};
use simpleharness_link::helper::Stage as At;
use simpleharness_link::mail::{AskedToGoOn, FileNow, HeldFile, Mail, NotRead, OfFile, Party, SuggestedChat};
use simpleharness_link::messages::Ask;
use simpleharness_link::scripts::{ScriptEnded, ScriptNews};
use simpleharness_link::turn::{Ended, HelperNews, ToolCall};
use simpleharness_link::woken::{Became, Held, Untold};
use simpleharness_ui::presses::TO_SEE_IT;

use crate::support::conversation::{Conversation, who};
use crate::support::helping::{Order, delegates};
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, HEIC, PARSER, PHOTO_SORTER, ROUTES, claude, codex};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const DOCS: u32 = 2;
const MESSAGE: &str = "message-text";
const SEND: &str = "message-send";
const STOP: &str = "message-stop";

fn stage_with(chat: Conversation) -> Stage {
  Stage::with(scene::world_with(chat))
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen
}

fn at_work() -> Conversation {
  let mut chat = scene::csv(Far::Fixed);
  chat.said("Read the winter files as well.");
  chat.begins(&claude());
  chat
}

fn title_of(stage: &Stage, chat: ChatId) -> String {
  stage.world(|world| world.chat(chat).unwrap().listed.title.clone())
}

fn mail(from: Party, text: &str) -> Mail {
  Mail {
    from,
    to: Party::Agent("Claude Code".into()),
    written_by: "s1".into(),
    at: scene::now(),
    text: text.into(),
    waits: false,
    is_task: false,
    entry: None,
    unread: None,
  }
}

pub fn of_the_parser(text: &str) -> Mail {
  let title = "An older name".into();
  let from = Party::Chat {
    chat: PARSER,
    title,
    agent: "Codex".into(),
  };
  mail(from, text)
}

pub fn of_docs(text: &str) -> Mail {
  let name = "docs".into();
  mail(Party::Helper { helper: DOCS, name }, text)
}

fn untold(number: u64, of: impl Into<Became>, held: Option<Held>) -> Untold {
  Untold {
    number,
    of: of.into(),
    by: claude(),
    held,
  }
}

fn rows(screen: &Screen<'_>) -> Vec<String> {
  let is_row = |id: &String| {
    let number = id.trim_start_matches("waiting-");
    number.bytes().all(|byte| byte.is_ascii_digit())
  };
  screen.ids("waiting-").into_iter().filter(is_row).collect()
}

fn place(screen: &Screen<'_>) -> Place {
  screen.desk.places.now().get_untracked()
}

fn one(screen: &Screen<'_>, begin: &str, end: &str) -> String {
  let ids: Vec<_> = screen.ids(begin).into_iter().filter(|id| id.ends_with(end)).collect();
  assert_eq!(ids.len(), 1, "{begin}…{end}: {ids:?}");
  ids.into_iter().next().unwrap()
}

#[test]
fn mail_of_others_waits_above_the_message_box_until_the_next_step() {
  let mut chat = at_work();
  delegates(&mut chat, DOCS, &Order::of("docs", claude()));
  chat.untold = vec![
    untold(1, of_the_parser("The feed is done."), None),
    untold(2, of_docs("Which year is it for?"), None),
  ];
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  let title = title_of(&stage, PARSER);
  let shown = rows(&screen);
  assert_eq!(shown.len(), 2, "{shown:?}");
  let from_chat = screen.text(&shown[0]);
  assert!(
    from_chat.contains(&title) && from_chat.contains("The feed is done."),
    "{from_chat}"
  );
  assert!(screen.text(&shown[1]).contains("docs"));
  assert!(!screen.is_there(&format!("{}-remove", shown[1])));
  screen.picture("mail-waits");
  screen.click(&format!("{}-remove", shown[0]));
  let removes = |_: &mut Screen<'_>| {
    let removed = stage.asked(|ask| match ask {
      Ask::RemoveMail { chat, untold } => Some((*chat, *untold)),
      _ => None,
    });
    removed == [(CSV, 1)]
  };
  screen.until("the runner is asked to remove it", removes);
  screen.until("only the helper's row is left", |screen| rows(screen) == shown[1..]);
}

#[test]
fn mail_that_nobody_could_be_told_of_stands_in_the_chat_with_a_button() {
  let mut chat = scene::csv(Far::Fixed);
  chat.said("Read the winter files as well.");
  chat.begins(&claude());
  chat.ends(Ended::Stopped);
  chat.untold = vec![untold(1, of_the_parser("The feed is done."), Some(Held::UntilAWord))];
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  assert!(rows(&screen).is_empty());
  assert!(screen.shows("Claude Code hasn’t been told."));
  screen.click_text("Tell it now");
  let told = stage.asked(|ask| matches!(ask, Ask::TellNow { untold: 1, .. }).then_some(()));
  assert_eq!(told.len(), 1);
}

#[test]
fn mail_of_another_chat_has_its_byline_and_leads_there() {
  let mut chat = at_work();
  chat.add(What::WokenMeanwhile(vec![of_the_parser("The feed is done.").into()]));
  chat.text("Then I can go on.");
  chat.ends_at(scene::now());
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  let title = title_of(&stage, PARSER);
  let own = format!("@{}", title_of(&stage, CSV));
  let tag = one(&screen, "woken-", "-to");
  assert_eq!(screen.text(&tag), own);
  let message = tag.trim_end_matches("-to");
  assert_eq!(screen.label(message), format!("From {title}"));
  let said = screen.text(message);
  assert!(said.contains("Codex") && said.contains("The feed is done."), "{said}");
  screen.picture("mail-from-a-chat");
  let link = one(&screen, "woken-", "-chat");
  for led in [&link, &tag] {
    screen.click(led);
    assert_eq!(place(&screen), Place::Chat(PARSER), "{led}");
    screen.open(CSV);
    screen.settle();
  }
  screen.until("Tab comes to the tag", |screen| {
    let is_there = screen.focus() == Some(tag.clone());
    if !is_there {
      screen.key("Tab");
    }
    is_there
  });
  screen.key("Enter");
  assert_eq!(place(&screen), Place::Chat(PARSER));
}

#[test]
fn mail_of_an_archived_chat_has_no_link_in_its_tag_and_its_name() {
  let mut chat = at_work();
  chat.add(What::WokenMeanwhile(vec![of_the_parser("The feed is done.").into()]));
  let stage = stage_with(chat);
  stage.chat(PARSER, |chat| chat.listed.put_away = true);
  let mut screen = opened(&stage);
  let tag = one(&screen, "woken-", "-to");
  assert_eq!(screen.said(&tag, "a11y_role"), None);
  screen.click(&tag);
  assert_eq!(place(&screen), Place::Chat(CSV));
  assert!(!screen.ids("woken-").iter().any(|id| id.ends_with("-chat")));
}

#[test]
fn mail_to_a_chat_that_is_stopped_is_not_read_until_that_one_goes_on() {
  let mut chat = at_work();
  writes_to_the_parser(&mut chat, "s1", "Is the feed done?");
  let at = chat.entries.last().unwrap().at;
  let stage = stage_with(chat);
  let not_read = NotRead {
    from: CSV,
    to: PARSER,
    written_by: "s1".into(),
    at,
  };
  stage.change(|world| world.not_read = vec![not_read]);
  let mut screen = opened(&stage);
  screen.awaits("Not read yet");
  screen.picture("mail-not-read");
  screen.open(PARSER);
  screen.settle();
  assert!(!screen.shows("Not read yet"));
  screen.open(CSV);
  screen.awaits("Not read yet");
  stage.change(|world| world.not_read.clear());
  screen.until("it is read", |screen| !screen.shows("Not read yet"));
  assert!(screen.shows("Is the feed done?"));
}

#[test]
fn mail_fits_into_a_narrow_window() {
  let mut chat = at_work();
  chat.calls(
    "s1",
    "send_message",
    json!({"chat": PARSER, "message": "Is the feed done, and are the old ones still read?"}),
  );
  chat.fails("s1", "The account Work is at its limit until 16:00.");
  let long = "The feed is done, and the old ones are still read. ".repeat(20);
  chat.add(What::WokenMeanwhile(vec![of_the_parser(&long).into()]));
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  screen.resize(640, 700);
  screen.settle();
  assert!(screen.shows("Show more"));
  let written = tags(&screen).remove(0);
  let received = one(&screen, "woken-", "-to");
  for tag in [&written, &received] {
    assert_eq!(screen.sticks_out_of(tag.trim_end_matches("-to")), Vec::<String>::new());
  }
  screen.picture("mail-narrow");
}

#[test]
fn mail_of_a_chat_that_is_gone_keeps_its_name_and_leads_nowhere() {
  let mut chat = at_work();
  chat.add(What::WokenMeanwhile(vec![of_the_parser("The feed is done.").into()]));
  let stage = stage_with(chat);
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != PARSER));
  let mut screen = opened(&stage);
  let tag = one(&screen, "woken-", "-to");
  assert_eq!(screen.label(tag.trim_end_matches("-to")), "From An older name");
  assert!(!screen.ids("woken-").iter().any(|id| id.ends_with("-chat")));
}

fn writes_to_the_parser(chat: &mut Conversation, call: &str, message: &str) {
  chat.uses(
    call,
    "send_message",
    json!({"chat": PARSER, "message": message}),
    &format!("Sent to chat {PARSER}, \"Parser\". It reads this before its next step."),
  );
}

fn tags(screen: &Screen<'_>) -> Vec<String> {
  let ids = screen.ids("wrote-").into_iter();
  ids.filter(|id| id.ends_with("-to")).collect()
}

#[test]
fn mail_that_was_written_stands_among_the_words_and_leads_to_the_chat() {
  let mut chat = at_work();
  writes_to_the_parser(&mut chat, "s1", "Is the feed done?");
  chat.calls(
    "s2",
    "send_message",
    json!({"chat": PARSER, "message": "And the old ones?"}),
  );
  chat.fails("s2", "The account Work is at its limit until 16:00.");
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  assert!(screen.shows("Is the feed done?") && screen.shows("And the old ones?"));
  assert!(screen.shows("Not delivered. The account Work is at its limit until 16:00."));
  let tags = tags(&screen);
  assert_eq!(tags.len(), 2, "{tags:?}");
  assert_eq!(screen.text(&tags[0]), format!("@{}", title_of(&stage, PARSER)));
  screen.picture("mail-written");
  stage.chat(PARSER, |chat| chat.listed.title = "Harbour".into());
  screen.until("it has its new name", |screen| screen.text(&tags[0]) == "@Harbour");
  screen.click(&tags[0]);
  assert_eq!(place(&screen), Place::Chat(PARSER));
}

#[test]
fn mail_to_an_archived_chat_has_a_tag_that_leads_nowhere() {
  let mut chat = at_work();
  writes_to_the_parser(&mut chat, "s1", "Is the feed done?");
  chat.add(What::WokenMeanwhile(vec![of_the_parser("It is.").into()]));
  let stage = stage_with(chat);
  stage.chat(PARSER, |chat| chat.listed.put_away = true);
  let mut screen = opened(&stage);
  let tags = tags(&screen);
  assert_eq!(screen.text(&tags[0]), format!("@{}", title_of(&stage, PARSER)));
  screen.click(&tags[0]);
  assert_eq!(place(&screen), Place::Chat(CSV));
  assert!(!screen.ids("woken-").iter().any(|id| id.ends_with("-chat")));
}

#[test]
fn mail_that_is_long_opens_and_stays_open_when_its_chat_is_opened_again() {
  let mut chat = at_work();
  let long: String = (1..=30).map(|line| format!("line {line}\n")).collect();
  writes_to_the_parser(&mut chat, "s1", &long);
  chat.add(What::WokenMeanwhile(vec![of_the_parser(&long).into()]));
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  for begin in ["wrote-", "woken-"] {
    let more = one(&screen, begin, "-more");
    let message = more.trim_end_matches("-more").to_owned();
    let folded = screen.bounds(&message).height;
    screen.click(&more);
    screen.settle();
    assert!(screen.bounds(&message).height > 2.0 * folded, "{begin}");
  }
  screen.open(PARSER);
  screen.settle();
  screen.open(CSV);
  screen.settle();
  assert_eq!(screen.texts().matches("Show less").count(), 2);
}

#[test]
fn mail_of_a_helper_and_to_it_leads_into_its_pane() {
  let mut chat = at_work();
  delegates(&mut chat, DOCS, &Order::of("docs", codex()));
  chat.stage(DOCS, At::Works);
  chat.add(What::WokenMeanwhile(vec![of_docs("Which year is it for?").into()]));
  chat.uses(
    "w1",
    "send_message",
    json!({"helper": DOCS, "message": "For this one."}),
    "It reads this before its next step.",
  );
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  assert_eq!(screen.text(&one(&screen, "woken-", "-to")), "@Claude Code");
  let sent = tags(&screen);
  assert_eq!(screen.text(&sent[0]), "@docs");
  screen.picture("mail-of-a-helper");
  for id in [one(&screen, "woken-", "-chat"), sent[0].clone()] {
    screen.click(&id);
    screen.settle();
    let pane = Pane::Helpers { helper: Some(DOCS) };
    assert!(screen.desk.side.shows(&pane), "{id}");
    screen.desk.side.close(&pane);
    screen.settle();
  }
}

#[test]
fn mail_to_a_helper_is_shown_in_its_pane_and_the_helper_waits_for_its_agent() {
  let mut chat = at_work();
  delegates(&mut chat, DOCS, &Order::of("docs", claude()));
  chat.stage(DOCS, At::Works);
  let mut written = mail(Party::Agent("Claude Code".into()), "Leave the old files.");
  written.to = Party::Helper {
    helper: DOCS,
    name: "docs".into(),
  };
  chat.helps(DOCS, HelperNews::Read(vec![written]));
  chat.as_helper(DOCS, |chat| {
    chat.calls("q1", "send_message", json!({"message": "Which year is it for?"}));
  });
  chat.stage(DOCS, At::WaitsForAgent);
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  let row = format!("helper-{DOCS}");
  let row = screen.text(&row);
  assert!(row.contains("waits for Claude Code"), "{row}");
  screen.desk.side.open(Pane::Helpers { helper: Some(DOCS) });
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.awaits("Leave the old files.");
  assert!(screen.shows("Waiting for") && screen.shows("Which year is it for?") && screen.shows("@Claude Code"));
  screen.picture("mail-helper-waits");
  stage.chat(CSV, |chat| {
    chat.as_helper(DOCS, |chat| chat.fails("q1", "Nobody can be asked."));
  });
  screen.until("it waits no more", |screen| !screen.shows("Waiting for"));
  assert!(screen.shows("Nobody could answer, so it went on alone.") && !screen.shows("Nobody can be asked."));
}

fn writes(may_do_more: Option<Mode>) -> Question {
  let offers = match may_do_more {
    None => vec![Offer::WithItsAnswer, Offer::AllBetween],
    Some(_) => Vec::new(),
  };
  Question::Approval(Approval {
    call: ToolCall {
      id: "s1".into(),
      tool: "send_message".into(),
      arguments: Value::Null,
    },
    needs: vec![Need::Message {
      to: PARSER,
      title: "Parser".into(),
      text: "Is the feed done?".into(),
      may_do_more,
    }],
    changes: Vec::new(),
    offers,
  })
}

fn answers(stage: &Stage) -> Vec<Reply> {
  stage.asked(|ask| match ask {
    Ask::Answer { chat: CSV, reply, .. } => Some(reply.clone()),
    _ => None,
  })
}

#[test]
fn mail_to_another_chat_is_asked_about_with_its_words_and_what_that_chat_may_do() {
  let stage = stage_with(at_work());
  let mut screen = opened(&stage);
  stage.chat(CSV, |chat| chat.asks(who("Claude Code"), writes(None)));
  screen.awaits_id("approval");
  screen.settle();
  let said = screen.text("approval");
  assert!(
    said.contains("Write")
      && said.contains(&format!("@{}", title_of(&stage, PARSER)))
      && said.contains("Is the feed done?")
      && !said.contains("may do more"),
    "{said}"
  );
  screen.picture("mail-asks");
  screen.wait(TO_SEE_IT);
  screen.click("approval-offers");
  screen.awaits_id("approval-offer-0");
  screen.picture("mail-offers");
  assert!(!screen.shows("Allow once"));
  let first = screen.text("approval-once");
  assert!(first.contains("Allow this message and its answer"), "{first}");
  assert!(
    screen
      .text("approval-offer-0")
      .contains("Allow all between these two chats")
  );
  screen.click("approval-offer-0");
  assert_eq!(answers(&stage), [Reply::Decision(Decision::Allow { offer: Some(1) })]);

  screen.until_gone("approval");
  stage.chat(CSV, |chat| chat.asks(who("Claude Code"), writes(Some(Mode::Autopilot))));
  screen.awaits_id("approval");
  screen.settle();
  let said = screen.text("approval");
  assert!(said.contains("Autopilot and may do more than this one"), "{said}");
  assert!(!screen.is_there("approval-offers"));
  screen.picture("mail-asks-more");
  screen.click("approval-link-0");
  assert_eq!(place(&screen), Place::Chat(PARSER));
}

#[test]
fn mail_that_waits_for_a_yes_names_the_chat_as_it_is_now() {
  let stage = stage_with(at_work());
  let mut screen = opened(&stage);
  stage.chat(CSV, |chat| chat.asks(who("Claude Code"), writes(None)));
  screen.awaits_id("approval-link-0");
  let title = title_of(&stage, PARSER);
  screen.awaits(&format!("@{title}"));
  stage.chat(PARSER, |chat| chat.listed.title = "Harbour".into());
  screen.awaits("@Harbour");
  stage.chat(PARSER, |chat| chat.listed.put_away = true);
  screen.until_gone("approval-link-0");
  assert!(screen.shows("@Harbour") && screen.is_there("approval-allow"));
  screen.click_text("@Harbour");
  assert_eq!(place(&screen), Place::Chat(CSV));
  stage.chat(PARSER, |chat| chat.listed.put_away = false);
  screen.awaits_id("approval-link-0");
  screen.click("approval-link-0");
  assert_eq!(place(&screen), Place::Chat(PARSER));
}

#[test]
fn mail_that_is_allowed_is_allowed_with_its_answer() {
  for (may_do_more, offer) in [(None, Some(0)), (Some(Mode::Autopilot), None)] {
    let presses: [fn(&mut Screen<'_>); 2] = [
      |screen| screen.click("approval-allow"),
      |screen| screen.key("Ctrl+Enter"),
    ];
    for press in presses {
      let stage = stage_with(at_work());
      let mut screen = opened(&stage);
      stage.chat(CSV, |chat| chat.asks(who("Claude Code"), writes(may_do_more)));
      screen.awaits_id("approval");
      screen.settle();
      screen.wait(TO_SEE_IT);
      press(&mut screen);
      screen.until_gone("approval");
      assert_eq!(answers(&stage), [Reply::Decision(Decision::Allow { offer })]);
    }
  }
}

fn go_on() -> Question {
  Question::GoesOn(AskedToGoOn {
    with: PARSER,
    title: "An older name".into(),
    messages: 10,
    is_asked_here: true,
  })
}

fn writes_once_more(chat: &mut Conversation) {
  let arguments = json!({"chat": PARSER, "message": "And the old ones?"});
  chat.calls("s1", "send_message", arguments);
}

fn stops(stage: &Stage) -> Vec<ChatId> {
  stage.asked(|ask| match ask {
    Ask::Stop(chat) => Some(*chat),
    _ => None,
  })
}

#[test]
fn mail_that_goes_on_without_the_person_asks_and_leaves_the_message_box_to_them() {
  for is_over in [true, false] {
    let mut chat = at_work();
    if is_over {
      chat.ends(Ended::Done);
      chat.ends_at(scene::now());
    } else {
      writes_once_more(&mut chat);
    }
    may_go_on(chat, is_over);
  }
}

fn may_go_on(mut chat: Conversation, is_over: bool) {
  let question = chat.asks(who("Claude Code"), go_on());
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  let ask = format!("asks-{question}");
  let title = title_of(&stage, PARSER);
  assert!(screen.text(&ask).contains(&title));
  assert_eq!(screen.is_there(STOP), !is_over, "only a turn can be stopped");
  assert_eq!(screen.is_there(SEND), is_over);
  assert!(screen.shows(match is_over {
    true => "Ask for a follow-up",
    false => "Claude Code waits for your answer",
  }));
  screen.picture(if is_over {
    "mail-goes-on"
  } else {
    "mail-goes-on-at-work"
  });
  screen.click(MESSAGE);
  screen.write("Go on with the old ones.");
  assert!(screen.value(MESSAGE).contains("Go on with the old ones."));
  screen.awaits_id(SEND);
  assert_eq!(screen.is_there(STOP), !is_over, "it stays beside the arrow");
  screen.wait(TO_SEE_IT);
  screen.click(SEND);
  screen.until("the message is sent", |screen| screen.value(MESSAGE).is_empty());
  let sent = stage.asked(|ask| match ask {
    Ask::Say { .. } => Some(()),
    _ => None,
  });
  assert_eq!(sent.len(), 1);
  assert_eq!(stops(&stage), [0; 0]);
  screen.click(&format!("{ask}-no"));
  screen.until("the card is gone", |screen| !screen.is_there(&ask));
  assert_eq!(answers(&stage), [Reply::GoesOn(false)]);
  screen.settle();
  assert_eq!(screen.is_there(STOP), !is_over, "a no ends no turn");
}

#[test]
fn mail_that_asks_to_go_on_is_stopped_with_its_turn() {
  let mut chat = at_work();
  writes_once_more(&mut chat);
  let question = chat.asks(who("Claude Code"), go_on());
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  let ask = format!("asks-{question}");
  assert!(screen.is_there(&ask));
  screen.wait(TO_SEE_IT);
  screen.click(STOP);
  screen.until("the card is gone", |screen| !screen.is_there(&ask));
  screen.until("nobody works", |screen| !screen.is_there(STOP));
  assert_eq!(stops(&stage), [CSV]);
  assert_eq!(answers(&stage), []);
}

#[test]
fn mail_that_asks_to_go_on_leaves_the_stop_of_the_helpers() {
  let mut chat = at_work();
  delegates(&mut chat, DOCS, &Order::of("docs", claude()));
  chat.ends(Ended::Done);
  chat.asks(who("Claude Code"), go_on());
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  assert!(screen.shows("1 helper is working"));
  assert!(screen.is_there(STOP));
}

type Begins = fn(&mut Conversation);

#[test]
fn mail_that_asks_to_go_on_leaves_the_stop_of_what_works_between_turns() {
  let works: [(&str, Begins, &str); 4] = [
    ("a summary", |chat| chat.compacts(&codex(), ""), "Codex is working"),
    ("a script", |chat| _ = runs_a_script(chat), "/tidy is running"),
    ("the check of a goal", checks_its_goal, "Claude Code is working"),
    (
      "a helper without a place",
      has_a_helper_without_a_place,
      "Claude Code is working",
    ),
  ];
  for (what, works, hint) in works {
    let mut chat = at_work();
    chat.ends(Ended::Done);
    works(&mut chat);
    let question = chat.asks(who("Claude Code"), go_on());
    let stage = stage_with(chat);
    let mut screen = opened(&stage);
    assert!(screen.is_there(&format!("asks-{question}")), "{what}");
    assert!(screen.is_there(STOP), "{what}");
    assert!(screen.shows(hint), "{what}");
    screen.wait(TO_SEE_IT);
    screen.click(STOP);
    screen.until("it is stopped", |_| stops(&stage) == [CSV]);
  }
}

#[test]
fn mail_that_asks_to_go_on_has_no_stop_once_a_script_and_a_summary_are_over() {
  let mut chat = at_work();
  chat.ends(Ended::Done);
  let run = runs_a_script(&mut chat);
  let what = ScriptNews::Ended(ScriptEnded::Done);
  chat.add(What::OfScript { run, what });
  chat.compacts(&codex(), "");
  chat.has_compacted(Compacted::Stopped);
  chat.asks(who("Claude Code"), go_on());
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  assert!(!screen.is_there(STOP));
  assert!(screen.shows("Ask for a follow-up"));
}

fn runs_a_script(chat: &mut Conversation) -> u64 {
  let run = chat.add(What::Runs {
    called: None,
    name: "tidy".into(),
    whose: Whose::Project,
    file: "tidy.js".into(),
    text: "/tidy".into(),
  });
  let what = ScriptNews::Starts;
  chat.add(What::OfScript { run, what });
  run
}

fn checks_its_goal(chat: &mut Conversation) {
  chat.goal = Some(Goal {
    condition: "The winter tests pass.".into(),
    check: Check::default(),
    state: State::Checking,
    worked: 0,
    since: None,
    last: None,
  });
}

fn has_a_helper_without_a_place(chat: &mut Conversation) {
  let mut order = Order::of("docs", claude());
  order.terms.in_background = true;
  delegates(chat, DOCS, &order);
  chat.stage(DOCS, At::WaitsForPlace);
}

fn suggests(chat: &mut Conversation) -> u64 {
  let suggested = SuggestedChat {
    name: "Winter timetable".into(),
    brief: "Read the winter feed and write its tests.".into(),
    by: claude(),
    mode: Mode::Write,
  };
  let arguments = json!({"name": suggested.name, "brief": suggested.brief});
  chat.calls("n1", "start_chat", arguments);
  chat.asks(who("Claude Code"), Question::NewChat(suggested))
}

#[test]
fn mail_a_suggested_chat_is_started_or_not_and_a_line_takes_its_place() {
  for (button, reply) in [("yes", Reply::NewChat(None)), ("no", Reply::Dropped)] {
    let mut chat = at_work();
    let question = suggests(&mut chat);
    let stage = stage_with(chat);
    let mut screen = opened(&stage);
    let ask = format!("asks-{question}");
    let said = screen.text(&ask);
    assert!(
      said.contains("Winter timetable") && said.contains("Read the winter feed and write its tests."),
      "{said}"
    );
    screen.picture("mail-suggests-a-chat");
    screen.click(&format!("{ask}-{button}"));
    screen.until("the card is gone", |screen| !screen.is_there(&ask));
    assert_eq!(answers(&stage), [reply]);
  }

  let mut chat = at_work();
  let question = suggests(&mut chat);
  chat.answered(question, Reply::NewChat(Some(ROUTES)));
  chat.gives("n1", "It is chat 5.");
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  assert!(screen.shows("Started"));
  let title = title_of(&stage, ROUTES);
  screen.click_text(&title);
  assert_eq!(place(&screen), Place::Chat(ROUTES));
}

fn held(id: u64, path: &str, chat: ChatId, refused: &[ChatId]) -> HeldFile {
  HeldFile {
    id,
    project: FERRY_TIMES.into(),
    path: path.into(),
    chat,
    since: scene::now() - 60 * 60 * 1000,
    why: "I rewrite the feed".into(),
    refused: refused.to_vec(),
  }
}

#[test]
fn mail_held_files_stand_in_the_details_and_can_be_released() {
  let mut world = scene::world_with(scene::csv(Far::Fixed));
  let elsewhere = HeldFile {
    project: PHOTO_SORTER.into(),
    ..held(6, "src/dates.rs", HEIC, &[])
  };
  world.held = vec![
    held(1, "src/routes.rs", ROUTES, &[]),
    held(2, "src/search/mod.rs", ROUTES, &[]),
    held(3, "src/import/mod.rs", CSV, &[]),
    held(4, "src/feed.rs", PARSER, &[CSV, ROUTES]),
    elsewhere,
  ];
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  screen.awaits("Held files");
  let is_row = |id: &String| id.trim_start_matches("held-").parse::<u64>().is_ok();
  let shown = |screen: &Screen<'_>| screen.ids("held-").into_iter().filter(is_row).collect::<Vec<_>>();
  assert_eq!(shown(&screen), ["held-4", "held-3", "held-1"]);
  assert!(screen.text("held-3").contains("import/mod.rs") && screen.text("held-3").contains("this chat"));
  screen.picture("mail-held-files");
  screen.click("more-held");
  screen.settle();
  assert_eq!(shown(&screen).len(), 4, "those of another project are not on it");

  screen.click("held-4");
  screen.awaits_id("release-file");
  screen.settle();
  let asks = screen.text("release-file");
  for says in ["Release feed.rs?", "I rewrite the feed"]
    .map(str::to_owned)
    .into_iter()
    .chain([PARSER, CSV, ROUTES].map(|chat| title_of(&stage, chat)))
  {
    assert!(asks.contains(&says), "{says}: {asks}");
  }
  screen.picture("mail-release-file");
  screen.click("cancel");
  screen.settle();
  assert!(
    stage
      .asked(|ask| matches!(ask, Ask::ReleaseFile(_)).then_some(()))
      .is_empty()
  );
  screen.click("held-4");
  screen.awaits_id("release-file");
  screen.settle();
  screen.click("release");
  screen.until("the file is free", |screen| {
    !screen.is_there("held-4") && !screen.is_there("release-file")
  });
}

#[test]
fn mail_a_file_that_is_released_meanwhile_closes_the_question() {
  let mut world = scene::world_with(scene::csv(Far::Fixed));
  world.held = vec![held(4, "src/feed.rs", PARSER, &[])];
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  screen.awaits_id("held-4");
  screen.settle();
  screen.click("held-4");
  screen.awaits_id("release-file");
  stage.change(|world| world.held.clear());
  screen.until("the question is gone", |screen| !screen.is_there("release-file"));
  assert!(!screen.shows("Held files"));
}

#[test]
fn mail_says_that_a_file_is_free() {
  let mut chat = at_work();
  let free = OfFile {
    file: "src/feed.rs".into(),
    at: scene::now(),
    now: FileNow::Free,
  };
  chat.add(What::WokenMeanwhile(vec![free.into()]));
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  let line = one(&screen, "woken-", "-line");
  assert!(screen.label(&line).ends_with("src/feed.rs is free now"));
}
