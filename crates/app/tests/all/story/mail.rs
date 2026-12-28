use simpleharness_link::approval::Mode;
use simpleharness_link::mail::{AskedToGoOn, FileNow, Mail, OfFile, Party, SuggestedChat};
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

fn message_of(step: &Shown) -> &story::Message {
  match &step.opens {
    Opens::Message(message) => message,
    other => panic!("{other:?}"),
  }
}

#[test]
fn story_a_message_to_a_helper_says_whether_it_is_read() {
  let mut chat = with_winter(true);
  let written = writes_to_winter(&mut chat);
  assert_eq!(
    last_of(&chat, vec![written.clone().into()]),
    "Wrote to [winter] (not read yet)"
  );
  chat.helps(WINTER, HelperNews::Read(vec![written]));
  let told = told(&chat);
  assert_eq!(says(last(&told)), "Wrote to [winter]");
  let step = step_of(last(&told));
  assert_eq!(&*message_of(step).text, "Leave the old files.");
  let own = read(&told.helpers[0].lines);
  assert_eq!(own.last().unwrap(), "written: Leave the old files.");
}

#[test]
fn story_a_message_that_a_helper_never_reads_says_why() {
  for (key, expected) in [
    (
      "helper.stopped_unread",
      "Wrote to [winter] (stopped before it read this)",
    ),
    (
      "helper.failed_unread",
      "failed: Wrote to [winter] (failed before it read this)",
    ),
  ] {
    let mut chat = with_winter(true);
    let written = not_read(writes_to_winter(&mut chat), key);
    assert_eq!(last_of(&chat, vec![written.clone().into()]), expected);
    chat.add(What::WokenMeanwhile(vec![written.into()]));
    let all = after_the_byline(&chat);
    assert!(all.iter().any(|line| line == expected), "{all:?}");
    assert!(!all.iter().any(|line| line.contains("wrote")), "{all:?}");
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
  let step = step_of(last_line(&helper.lines));
  let message = message_of(step);
  assert!(message.is_question && message.waits.is_some(), "{message:?}");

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
  let step = step_of(last(&answers));
  assert_eq!(step_says(step), "Answered [winter]");
  let waits = message_of(step).waits.as_ref().expect("it waits for the helper again");
  let (did, about) = waits.did.says(words(), clock());
  assert_eq!((&*did, about.len()), ("Waiting for", 1));

  chat.as_helper(WINTER, |chat| {
    chat.gives("q1", "Your agent answers:\n\nFor this one.");
  });
  chat.stage(WINTER, At::Works);
  let goes_on = told(&chat);
  let own = read(&goes_on.helpers[0].lines);
  assert_eq!(own.last().unwrap(), "Asked Claude Code");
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
  assert_eq!(own.last().unwrap(), "Asked Claude Code (went on alone)");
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
  assert_eq!(after_the_byline(&chat), ["Wrote to Winter"]);
  assert_eq!(last_step(&chat).did.chat(), Some(9));

  let mut refused = begun();
  refused.calls("s1", "send_message", arguments);
  refused.fails("s1", "Its account is at its limit until 16:00.");
  assert_eq!(
    after_the_byline(&refused),
    ["failed: Wrote to another chat (not delivered)"]
  );
  let step = last_step(&refused);
  let why = message_of(&step).unread.as_ref();
  assert_eq!(
    why,
    Some(&story::Unread::Said("Its account is at its limit until 16:00.".into()))
  );

  let back = mail(another_chat(), another_chat(), "s1", "Is the feed done?");
  chat.add(What::WokenMeanwhile(vec![not_read(back, "mail.put_away").into()]));
  assert_eq!(after_the_byline(&chat), ["failed: Wrote to Winter (not delivered)"]);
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
