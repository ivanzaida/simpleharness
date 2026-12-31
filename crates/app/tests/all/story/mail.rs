use simpleharness_link::approval::Mode;
use simpleharness_link::helper::Terms;
use simpleharness_link::mail::{AskedToGoOn, FileNow, Mail, NotRead, OfFile, Party, SuggestedChat};
use simpleharness_link::woken::Became;

use super::*;

const WINTER: u32 = 2;

fn winter() -> Party {
  Party::Helper {
    helper: WINTER,
    name: "winter".into(),
  }
}

fn agent() -> Party {
  Party::Agent("Claude Code".into())
}

fn another_chat() -> Party {
  Party::Chat {
    chat: 9,
    title: "Winter".into(),
    agent: "Codex".into(),
  }
}

fn mail(from: Party, to: Party, written_by: &str, text: &str) -> Mail {
  Mail {
    from,
    to,
    written_by: written_by.into(),
    at: 2_000_000,
    text: text.into(),
    waits: false,
    is_task: false,
    entry: None,
    unread: None,
  }
}

fn not_read(mail: Mail, key: &str) -> Mail {
  let unread = told::Told {
    key: key.into(),
    ..told::Told::said("Nobody has read it.")
  };
  Mail {
    unread: Some(unread),
    ..mail
  }
}

fn with_winter(in_background: bool) -> Conversation {
  let mut chat = begun();
  let order = Order::of("winter", claude());
  let order = if in_background { order } else { order.waited_for() };
  delegates(&mut chat, WINTER, &order);
  chat.stage(WINTER, At::Works);
  chat
}

fn told_with(chat: &Conversation, untold: Vec<Became>) -> Told {
  let mut story = Story::default();
  let untold = untold.into_iter().zip(90..).map(|(of, number)| Untold {
    number,
    of,
    by: codex(),
    held: None,
  });
  story.take(waiting(chat.entries.clone(), untold.collect()));
  story.told()
}

fn last_of(chat: &Conversation, untold: Vec<Became>) -> String {
  says(last(&told_with(chat, untold)))
}

fn writes_to_winter(chat: &mut Conversation) -> Mail {
  chat.uses(
    "w1",
    "send_message",
    json!({"helper": WINTER, "message": "Leave the old files."}),
    "It reads this before its next step.",
  );
  mail(agent(), winter(), "w1", "Leave the old files.")
}

fn wrote(line: &Line) -> &story::Wrote {
  match &line.says {
    Says::Wrote(wrote) => wrote,
    other => panic!("{other:?}"),
  }
}

#[test]
fn story_a_message_to_a_helper_says_whether_it_is_read() {
  let mut chat = with_winter(true);
  let written = writes_to_winter(&mut chat);
  assert_eq!(
    last_of(&chat, vec![written.clone().into()]),
    "wrote to [winter]: Leave the old files. (Not read yet)"
  );
  chat.helps(WINTER, HelperNews::Read(vec![written]));
  let told = told(&chat);
  assert_eq!(says(last(&told)), "wrote to [winter]: Leave the old files.");
  let own = read(&told.helpers[0].lines);
  assert_eq!(own.last().unwrap(), "written: Leave the old files.");
}

#[test]
fn story_a_message_that_a_helper_has_read_stays_delivered_whatever_becomes_of_it() {
  const READ: &str = "wrote to [winter]: Leave the old files.";
  let mut chat = with_winter(true);
  chat.calls(
    "w1",
    "send_message",
    json!({"helper": WINTER, "message": "Leave the old files."}),
  );
  let call = chat.entries.last().unwrap().at;
  let written = Mail {
    at: call,
    ..mail(agent(), winter(), "w1", "Leave the old files.")
  };
  let mut unread = chat.clone();
  unread.fails("w1", "Its account is at its limit until 16:00.");
  assert!(says(last(&told(&unread))).contains("(!Not delivered."));

  chat.helps(WINTER, HelperNews::Read(vec![written]));
  for why in [
    "Its account is at its limit until 16:00.",
    "You were stopped.",
    "The call was stopped before it was over.",
  ] {
    let mut failed = chat.clone();
    failed.fails("w1", why);
    assert_eq!(says(last(&told(&failed))), READ, "{why}");
  }
  for how in [Ended::Stopped, Ended::Interrupted] {
    let mut over = chat.clone();
    over.ends(how);
    let all = after_the_byline(&over);
    assert!(all.iter().any(|line| line == READ), "{all:?}");
  }
}

const REUSED: &str = "call-2";

fn begins_with_reused(chat: &mut Conversation, helper: u32, name: &str, task: &str) {
  begins_with_message(chat, helper, name, task, None);
}

fn begins_with_message(chat: &mut Conversation, helper: u32, name: &str, task: &str, message: Option<u64>) {
  let order = Order::of(name, claude());
  chat.helps(
    helper,
    HelperNews::Begun {
      by: order.by.clone(),
      name: name.into(),
      task: task.into(),
      call: REUSED.into(),
      terms: Box::new(Terms {
        message,
        ..order.terms.clone()
      }),
    },
  );
}

fn next_turn(chat: &mut Conversation) {
  chat.ends(Ended::Done);
  chat.wait(1);
  chat.said("Go on");
  chat.begins(&codex());
  chat.wait(1);
}

#[test]
fn story_a_helper_that_begins_does_not_make_an_older_message_with_the_same_id_read() {
  const FAILED: &str = "wrote to another chat: Is the feed done? (!Not delivered. Chat 9 is in the archive.)";
  let mut chat = begun();
  chat.calls(
    REUSED,
    "send_message",
    json!({"chat": 9, "message": "Is the feed done?"}),
  );
  chat.fails(REUSED, "Chat 9 is in the archive.");
  next_turn(&mut chat);
  let delegates = |chat: &mut Conversation| chat.calls(REUSED, "delegate", json!({"name": "winter", "task": "Look"}));

  let mut after_its_call = chat.clone();
  delegates(&mut after_its_call);
  begins_with_reused(&mut after_its_call, WINTER, "winter", "Look");
  let mut before_its_call = chat;
  begins_with_reused(&mut before_its_call, WINTER, "winter", "Look");
  delegates(&mut before_its_call);

  for chat in [after_its_call, before_its_call] {
    let all = after_the_byline(&chat);
    assert!(all.iter().any(|line| line == FAILED), "{all:?}");
    let own = read(&told(&chat).helpers[0].lines);
    assert!(!own.iter().any(|line| line.starts_with("written:")), "{own:?}");
  }
}

#[test]
fn story_a_message_that_is_read_late_does_not_make_a_later_one_with_the_same_id_read() {
  let mut chat = with_winter(true);
  let writes = |chat: &mut Conversation, text: &str| {
    chat.calls(REUSED, "send_message", json!({"helper": WINTER, "message": text}));
    chat.entries.last().unwrap().at
  };
  let at = writes(&mut chat, "Leave the old files.");
  chat.gives(REUSED, "It reads this before its next step.");
  next_turn(&mut chat);
  writes(&mut chat, "Stop there.");
  chat.fails(REUSED, "This conversation is closed.");
  let first = Mail {
    at,
    ..mail(agent(), winter(), REUSED, "Leave the old files.")
  };
  chat.helps(WINTER, HelperNews::Read(vec![first]));
  let all = after_the_byline(&chat);
  let failed = "wrote to [winter]: Stop there. (!Not delivered. This conversation is closed.)";
  assert!(all.iter().any(|line| line == failed), "{all:?}");
}

/// The first one fails, the second one waits, and the third one fails again. Gives the message that waits.
fn writes_three_with_the_same_id(chat: &mut Conversation) -> Mail {
  let writes = |chat: &mut Conversation, text: &str| {
    chat.calls(REUSED, "send_message", json!({"helper": WINTER, "message": text}));
    chat.entries.last().unwrap().clone()
  };
  writes(chat, "Look at all.");
  chat.fails(REUSED, "`message` is too long.");
  next_turn(chat);
  let second = writes(chat, "Leave the old files.");
  chat.fails(REUSED, "The call was stopped before it was over.");
  next_turn(chat);
  writes(chat, "Stop there.");
  chat.fails(REUSED, "This conversation is closed.");
  Mail {
    entry: Some(second.number),
    // The chat can note a call a moment after its message was sent.
    at: second.at - 1,
    ..mail(agent(), winter(), REUSED, "Leave the old files.")
  }
}

fn only_the_second_is_read(chat: &Conversation) {
  let all = after_the_byline(chat);
  for expected in [
    "wrote to [winter]: Look at all. (!Not delivered. `message` is too long.)",
    "wrote to [winter]: Leave the old files.",
    "wrote to [winter]: Stop there. (!Not delivered. This conversation is closed.)",
  ] {
    assert!(all.iter().any(|line| line == expected), "{expected}: {all:?}");
  }
  let own = read(&told(chat).helpers[0].lines);
  assert!(
    own.iter().any(|line| line == "written: Leave the old files."),
    "{own:?}"
  );
}

#[test]
fn story_a_helper_that_begins_again_late_makes_only_its_own_of_three_with_the_same_id_read() {
  let mut chat = with_winter(true);
  let waits = writes_three_with_the_same_id(&mut chat);
  chat.helps(WINTER, HelperNews::Ended(Ended::Done));
  begins_with_message(&mut chat, WINTER, "winter", &waits.text, waits.entry);
  only_the_second_is_read(&chat);
}

#[test]
fn story_a_helper_that_reads_late_makes_only_its_own_of_three_with_the_same_id_read() {
  let mut chat = with_winter(true);
  let waits = writes_three_with_the_same_id(&mut chat);
  chat.helps(WINTER, HelperNews::Read(vec![waits]));
  only_the_second_is_read(&chat);
}

#[test]
fn story_a_message_that_a_helper_begins_again_with_stays_delivered() {
  let mut chat = with_winter(true);
  chat.helps(WINTER, HelperNews::Ended(Ended::Done));
  chat.calls(
    REUSED,
    "send_message",
    json!({"helper": WINTER, "message": "Leave the old files."}),
  );
  begins_with_reused(&mut chat, WINTER, "winter", "Leave the old files.");
  chat.fails(REUSED, "The call was stopped before it was over.");
  let told = told(&chat);
  assert_eq!(says(last(&told)), "wrote to [winter]: Leave the old files.");
  let own = read(&told.helpers[0].lines);
  assert!(
    own.iter().any(|line| line == "written: Leave the old files."),
    "{own:?}"
  );
}

#[test]
fn story_a_message_to_another_chat_is_not_read_until_that_one_has_read_it() {
  let mut chat = begun();
  let arguments = json!({"chat": 9, "message": "Is the feed done?"});
  chat.uses(
    "s1",
    "send_message",
    arguments,
    "Sent to chat 9, \"Winter\". It waits there.",
  );
  let own = NotRead {
    from: 1,
    to: 9,
    written_by: "s1".into(),
    at: chat.entries.last().unwrap().at,
  };
  let mut story = Story::default();
  // The window can hear of it before it has the call.
  story.is_not_read_there(vec![own.clone()]);
  story.take(Next::Entries(chat.entries.clone()));
  assert_eq!(
    says(last(&story.told())),
    "wrote to Winter: Is the feed done? (Not read yet)"
  );
  assert!(!story.is_not_read_there(vec![own]));
  assert!(story.is_not_read_there(Vec::new()));
  assert_eq!(says(last(&story.told())), "wrote to Winter: Is the feed done?");
}

#[test]
fn story_a_denied_message_is_a_fault_and_a_stopped_one_is_none() {
  let (denied, stopped) = (story::Fate::Denied, story::Fate::Stopped);
  assert!(denied.is_a_fault() && !stopped.is_a_fault());
}

#[test]
fn story_a_message_that_a_helper_never_reads_says_why() {
  for (key, expected) in [
    (
      "helper.stopped_unread",
      "wrote to [winter]: Leave the old files. (The helper was stopped before it read this.)",
    ),
    (
      "helper.failed_unread",
      "wrote to [winter]: Leave the old files. (!The helper failed before it read this.)",
    ),
  ] {
    let mut chat = with_winter(true);
    let written = not_read(writes_to_winter(&mut chat), key);
    assert_eq!(last_of(&chat, vec![written.clone().into()]), expected);
    chat.add(What::WokenMeanwhile(vec![written.into()]));
    let all = after_the_byline(&chat);
    assert!(all.iter().any(|line| line == expected), "{all:?}");
    assert_eq!(all.iter().filter(|line| line.contains("wrote")).count(), 1, "{all:?}");
  }
}

#[test]
fn story_a_helper_that_asks_answers_the_call_that_waits_for_it() {
  let mut chat = with_winter(false);
  assert_eq!(
    after_the_byline(&chat).last().unwrap(),
    "running: Delegating winter to Claude Code"
  );
  let question = "Which year is it for?";
  chat.as_helper(WINTER, |chat| {
    chat.calls("q1", "send_message", json!({"message": question}));
  });
  chat.stage(WINTER, At::WaitsForAgent);
  let asked = told(&chat);
  let helper = &asked.helpers[0];
  assert_eq!(helper.is_at, HelperIsAt::Agent);
  let asks = wrote(last_line(&helper.lines));
  assert!(asks.waits.is_some() && asks.fate.is_none(), "{asks:?}");

  let from_winter = Mail {
    waits: true,
    ..mail(winter(), agent(), "q1", question)
  };
  chat.add(What::WokenMeanwhile(vec![from_winter.into()]));
  let call = format!("d{WINTER}-{}", delegated_at(&chat));
  chat.gives(&call, "Helper 2, `winter`, is not done.");
  let all = after_the_byline(&chat);
  assert!(all[0].starts_with("Delegated winter to Claude Code"), "{all:?}");
  assert!(all[0].contains("has a question"), "{all:?}");
  assert!(all[1].contains(question), "{all:?}");

  chat.calls(
    "w1",
    "send_message",
    json!({"helper": WINTER, "message": "For this one."}),
  );
  let answers = told(&chat);
  assert_eq!(says(last(&answers)), "wrote to [winter]: For this one.");
  let waits = wrote(last(&answers))
    .waits
    .as_ref()
    .expect("it waits for the helper again");
  let (did, about) = waits.did.says(words(), clock());
  assert_eq!((&*did, about.len()), ("Waiting for", 1));

  chat.as_helper(WINTER, |chat| {
    chat.gives("q1", "Your agent answers:\n\nFor this one.");
  });
  chat.stage(WINTER, At::Works);
  let goes_on = told(&chat);
  let own = read(&goes_on.helpers[0].lines);
  assert_eq!(own.last().unwrap(), "wrote to Claude Code: Which year is it for?");
}

fn last_line(lines: &[Arc<Line>]) -> &Line {
  lines.last().unwrap()
}

fn delegated_at(chat: &Conversation) -> String {
  let begun = chat.entries.iter().find_map(|entry| match &entry.what {
    What::Helped(Helped {
      what: HelperNews::Begun { call, .. },
      ..
    }) => call.split_once('-').map(|(_, at)| at.to_owned()),
    _ => None,
  });
  begun.unwrap()
}

#[test]
fn story_a_helper_that_nobody_answers_goes_on_alone() {
  let mut chat = with_winter(true);
  chat.as_helper(WINTER, |chat| {
    chat.uses(
      "q1",
      "send_message",
      json!({"message": "Which year?"}),
      "Nobody can answer you now: your agent has ended its turn. Go on alone.",
    );
  });
  let told = told(&chat);
  let own = read(&told.helpers[0].lines);
  assert_eq!(
    own.last().unwrap(),
    "wrote to Claude Code: Which year? (Nobody could answer, so it went on alone.)"
  );
}

#[test]
fn story_a_message_to_another_chat_leads_there_or_says_why_it_did_not_go() {
  let arguments = json!({"chat": 9, "message": "Is the feed done?"});
  let mut chat = begun();
  chat.uses(
    "s1",
    "send_message",
    arguments.clone(),
    "Sent to chat 9, \"Winter\". It reads this before its next step.",
  );
  assert_eq!(after_the_byline(&chat), ["wrote to Winter: Is the feed done?"]);
  assert!(matches!(
    wrote(last(&told(&chat))).to,
    story::Word::Chat { chat: 9, .. }
  ));

  let mut refused = begun();
  refused.calls("s1", "send_message", arguments);
  refused.fails("s1", "Its account is at its limit until 16:00.");
  assert_eq!(
    after_the_byline(&refused),
    ["wrote to another chat: Is the feed done? (!Not delivered. Its account is at its limit until 16:00.)"]
  );

  let back = mail(another_chat(), another_chat(), "s1", "Is the feed done?");
  chat.add(What::WokenMeanwhile(vec![not_read(back, "mail.put_away").into()]));
  assert_eq!(
    after_the_byline(&chat),
    ["wrote to Winter: Is the feed done? (!Not delivered. That chat was archived before it read this.)"]
  );
}

#[test]
fn story_what_another_chat_writes_waits_in_a_row_and_then_stands_in_the_chat() {
  let mut chat = begun();
  let written = mail(another_chat(), agent(), "s9", "The feed is done.");
  let told_ = told_with(&chat, vec![written.clone().into()]);
  let queued: Vec<_> = told_.mail.iter().map(|own| (own.number, &*own.mail.text)).collect();
  assert_eq!(queued, [(90, "The feed is done.")]);
  assert_eq!(told_.lines.len(), 2);

  let held = Untold {
    number: 90,
    of: written.clone().into(),
    by: codex(),
    held: Some(Held::UntilAWord),
  };
  let mut story = Story::default();
  story.take(waiting(chat.entries.clone(), vec![held]));
  let held = story.told();
  assert!(held.mail.is_empty());
  assert!(says(last(&held)).contains("The feed is done. -- 90"));

  chat.add(What::WokenMeanwhile(vec![written.into()]));
  let all = lines(&chat);
  assert!(
    all[1].contains("Winter") && all[1].ends_with("wrote The feed is done."),
    "{all:?}"
  );
  assert_eq!(all[2], "@Codex");
}

#[test]
fn story_a_file_that_another_chat_holds_says_who_has_it() {
  let mut chat = begun();
  let first = "The chat “Winter” has held this file since 14:02: “I rewrite the feed”.";
  chat.calls("e1", "edit_file", json!({"path": "src/feed.rs"}));
  chat.fails("e1", &format!("{first}\n\nThat is chat 9. Do something else first."));
  assert_eq!(
    after_the_byline(&chat),
    ["failed: Edited feed.rs (held by another chat)"]
  );
  assert_eq!(last_step(&chat).opens, Opens::Reason(first.into()));
  for (now, expected) in [(FileNow::Free, "Free"), (FileNow::Released, "Released")] {
    let mut later = chat.clone();
    let of = OfFile {
      file: "src/feed.rs".into(),
      at: 5000,
      now,
    };
    later.add(What::WokenMeanwhile(vec![of.into()]));
    let all = after_the_byline(&later);
    assert_eq!(all[1], format!("src/feed.rs is {expected}"));
  }
}

fn suggests(chat: &mut Conversation) -> u64 {
  let arguments = json!({"name": "Winter timetable", "brief": "Read the winter feed."});
  chat.calls("n1", "start_chat", arguments);
  chat.asks(
    who("Codex"),
    Question::NewChat(SuggestedChat {
      name: "Winter timetable".into(),
      brief: "Read the winter feed.".into(),
      by: codex(),
      mode: Mode::Read,
    }),
  )
}

#[test]
fn story_a_suggested_chat_is_a_card_until_it_is_answered() {
  let mut chat = begun();
  let question = suggests(&mut chat);
  assert_eq!(
    after_the_byline(&chat),
    [format!("{question}: start Winter timetable?")]
  );

  let mut started = chat.clone();
  started.answered(question, Reply::NewChat(Some(12)));
  started.gives("n1", "It is chat 12.");
  assert_eq!(after_the_byline(&started), ["Started Winter timetable"]);
  assert_eq!(last_step(&started).did.chat(), Some(12));

  chat.answered(question, Reply::Dropped);
  chat.gives("n1", "The user does not want it now.");
  assert_eq!(after_the_byline(&chat), ["Suggested Winter timetable (not now)"]);
}

#[test]
fn story_two_chats_that_have_written_enough_ask_once() {
  let mut chat = begun();
  chat.ends(Ended::Done);
  let asked = Question::GoesOn(AskedToGoOn {
    with: 9,
    title: "Winter".into(),
    messages: 10,
    is_asked_here: true,
  });
  let question = chat.asks(who("Codex"), asked);
  let expected = format!("{question}: go on with Winter?");
  assert_eq!(lines(&chat).last(), Some(&expected));
  chat.answered(question, Reply::GoesOn(false));
  assert!(!lines(&chat).contains(&expected));
}

#[test]
fn story_a_message_that_did_not_go_says_why_and_a_stop_is_no_fault() {
  const STOPPED: &str = "wrote to another chat: Is the feed done? (Stopped before it was delivered.)";
  let mut writes = begun();
  writes.calls("s1", "send_message", json!({"chat": 9, "message": "Is the feed done?"}));
  assert_eq!(after_the_byline(&writes), ["wrote to another chat: Is the feed done?"]);

  let mut stopped = writes.clone();
  stopped.ends(Ended::Stopped);
  assert_eq!(after_the_byline(&stopped)[0], STOPPED);
  let mut given_up = writes.clone();
  given_up.fails("s1", "The call was stopped before it was over.");
  assert_eq!(after_the_byline(&given_up), [STOPPED]);
  let mut broken = writes.clone();
  broken.ends(Ended::Interrupted);
  assert_eq!(
    after_the_byline(&broken)[0],
    "wrote to another chat: Is the feed done? (!This broke off before it was delivered.)"
  );
  let mut there = writes.clone();
  there.fails("s1", "That chat was stopped before the message was there.");
  assert_eq!(
    after_the_byline(&there),
    ["wrote to another chat: Is the feed done? (Not delivered. That chat was stopped before the message was there.)"]
  );
  let mut with_more = writes;
  with_more.fails("s1", "There is no chat 9.\n\nThese are there: 1, 2.");
  assert_eq!(
    after_the_byline(&with_more),
    ["wrote to another chat: Is the feed done? (!Not delivered. There is no chat 9.)"]
  );
}

#[test]
fn story_a_message_divides_the_steps_around_it_and_is_folded_into_none() {
  let mut chat = begun();
  let reads = |chat: &mut Conversation, ids: [&str; 2]| {
    for id in ids {
      chat.uses(id, "read_file", json!({"path": format!("src/{id}.rs")}), "1: fn");
    }
  };
  reads(&mut chat, ["a", "b"]);
  let to = json!({"chat": 9, "message": "Is the feed done?"});
  chat.uses(
    "s1",
    "send_message",
    to,
    "Sent to chat 9, \"Winter\". It reads this now.",
  );
  reads(&mut chat, ["c", "d"]);
  chat.text("Done.");
  assert_eq!(
    after_the_byline(&chat),
    [
      "Explored 2 files",
      "wrote to Winter: Is the feed done?",
      "Explored 2 files",
      "Done."
    ]
  );
}
