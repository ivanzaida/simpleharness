use simpleharness_core::conversation::BegunFrom;
use simpleharness_link::messages::Until;

use super::back::{all, answers, go_back, number, pictures, said};
use super::*;

async fn begin_from(runner: &Runner, chat: ChatId, until: Until) -> Result<BegunFrom, ChatError> {
  in_time(runner.chats.begin_from(chat, until)).await
}

async fn copy(runner: &Runner, chat: ChatId, until: Until) -> Listed {
  begin_from(runner, chat, until).await.unwrap().chat
}

fn from(chat: ChatId, title: &str) -> What {
  What::GoesOnFrom {
    chat,
    title: title.into(),
  }
}

fn without_sessions(entries: &[Entry]) -> Vec<Entry> {
  let is_session = |what: &What| {
    matches!(
      what,
      What::Step(Step::Session(_))
        | What::Helped(Helped {
          what: HelperNews::Step(Step::Session(_)),
          ..
        })
    )
  };
  let kept = entries.iter().filter(|entry| !is_session(&entry.what));
  kept.cloned().collect()
}

#[tokio::test]
async fn conversation_copies_thoughts_and_their_time_across_session_boundaries() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let agent = Script::new([does(vec![
    Step::Thought("Before.".into()),
    session("one"),
    session("two"),
    Step::Thought("After.".into()),
    text("Reply."),
  ])]);
  chat
    .say_at(message("Go."), by("Codex", &agent), Some(4567))
    .await
    .unwrap();
  let entries = to_the_end(&mut chat.watch(0)).await;
  runner.is_quiet().await;
  let new = copy(&runner, chat.id(), Until::ThroughReply(chat_end(&entries))).await;
  let copied = all(&runner.chats.chat(new.id).await.unwrap()).await;
  assert_eq!(copied[1].thinking_since, Some(4567));
  assert_eq!(copied[..copied.len() - 1], without_sessions(&entries));
  assert_eq!(copied.len(), entries.len() - 1);
}

#[tokio::test]
async fn conversation_begins_from_another_one_through_a_reply() {
  let runner = Runner::new().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  let knows = |answer: &str| {
    does(vec![
      session("a"),
      text(answer),
      result("1", with_image(image(answer.as_bytes()))),
    ])
  };
  let agent = Script::new([
    knows("One."),
    knows("Two."),
    knows("Three."),
    answers("Four."),
    answers("Five."),
  ]);
  let with = |text: &str| Message {
    text: text.into(),
    images: vec![image(text.as_bytes())],
    command: None,
  };
  window.say(with("One?"), by("Codex", &agent)).await;
  clock_moves_on();
  window.say(with("Two?"), by("Claude Code", &agent)).await;
  clock_moves_on();
  window.say(with("Three?"), by("Codex", &agent)).await;
  runner.is_quiet().await;
  runner.chats.set_mode(id, Mode::Read).await.unwrap();
  runner.chats.put_away(id, true).await.unwrap();
  // As they are saved, for then the pieces of each text are one.
  let whole = {
    drop(window);
    all(&runner.chats.chat(id).await.unwrap()).await
  };
  let three = number(&whole, |what| *what == What::Said("Three?".into()));
  let two: Vec<_> = whole.iter().filter(|entry| entry.number < three).cloned().collect();

  clock_moves_on();
  let through = Until::ThroughReply(number(&two[8..], |what| matches!(what, What::Step(Step::Text(_)))));
  let new = copy(&runner, id, through).await;
  let old = runner.chats.listed(id).await.unwrap();
  let expected = Listed {
    id: new.id,
    title: "One? 2".into(),
    begun: new.begun,
    changed: new.begun,
    put_away: false,
    ..old.clone()
  };
  assert_eq!(new, expected);
  assert!(new.id > id && new.begun > old.changed);
  sidebar.see(new.id, |chat| *chat == new).await;
  sidebar.see_all(&runner).await;

  let chat = runner.chats.chat(new.id).await.unwrap();
  let copied = all(&chat).await;
  let last = copied.last().unwrap();
  assert_eq!((last.what.clone(), last.at), (from(id, "One?"), new.begun));
  assert_eq!(copied[..copied.len() - 1], without_sessions(&two));
  assert_eq!(copied.len(), two.len() - 1);
  for (name, bytes) in [("One?", true), ("Two.", true), ("Three?", false), ("Three.", false)] {
    let named = whole.iter().flat_map(|entry| &entry.pictures);
    let mut found = 0;
    for picture in named {
      if chat.picture(&picture.name).await.unwrap() == Some(image(name.as_bytes())) {
        found += 1;
      }
    }
    assert_eq!(found > 0, bytes, "{name}");
  }

  let mut new_window = Window::new(chat.clone(), last.number);
  new_window.ask("Four?", by("Codex", &agent)).await;
  let mut old_window = Window::new(runner.chats.chat(id).await.unwrap(), whole.last().unwrap().number);
  old_window.ask("Five?", by("Codex", &agent)).await;
  assert_eq!(agent.sessions()[3..], [None, Some("a".into())]);
  let told = &agent.turns()[3];
  for words in ["One?", "One.", "Two?", "Two.", "Four?"] {
    assert!(told.prompt.contains(words), "{words}: {}", told.prompt);
  }
  assert!(!told.prompt.contains("Three"), "{}", told.prompt);
  assert_eq!(told.images, [image(b"One?"), image(b"Two?")]);
  runner.is_quiet().await;
  assert_eq!(all(&old_window.chat).await[..whole.len()], whole);
}

#[tokio::test]
async fn conversation_has_nothing_to_do_with_the_one_it_began_from() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  let agent = Script::new([answers("One."), answers("Two.")]);
  let picture = Message {
    text: "One?".into(),
    images: vec![image(b"cat")],
    command: None,
  };
  window.say(picture.clone(), by("Codex", &agent)).await;
  let two = window.ask("Two?", by("Codex", &agent)).await;
  runner.is_quiet().await;
  let last = two.last().unwrap().number;
  let copies = [
    copy(&runner, id, Until::ThroughReply(last)).await,
    copy(&runner, id, Until::ThroughReply(last)).await,
  ];
  assert_eq!(copies.each_ref().map(|chat| &*chat.title), ["One? 2", "One? 3"]);
  let [first, second] = copies.map(|chat| chat.id);
  let before = all(&runner.chats.chat(id).await.unwrap()).await;

  let chat = runner.chats.chat(first).await.unwrap();
  assert_eq!(go_back(&chat, said(&before)).await.unwrap(), picture);
  runner.chats.rename(first, "Mine").await.unwrap();
  assert_eq!(all(&chat).await, []);
  assert_eq!(all(&runner.chats.chat(id).await.unwrap()).await, before);
  assert_eq!(runner.chats.listed(id).await.unwrap().title, "One?");
  assert_eq!(pictures(&runner), [b"cat", b"cat"]);

  runner.chats.delete(id).await.unwrap();
  drop((window, chat));
  let runner = runner.restart().await;
  let chat = runner.chats.chat(second).await.unwrap();
  let copied = all(&chat).await;
  assert_eq!(copied[..before.len()], before);
  assert_eq!(copied[before.len()].what, from(id, "One?"));
  assert_eq!(go_back(&chat, said(&before)).await.unwrap(), picture);
}

#[tokio::test]
async fn conversation_begins_from_all_before_a_message() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  let agent = Script::new([
    fails(vec![text("One.")], AgentError::Failed(Told::said("No."))),
    answers("Two."),
    answers("Three."),
  ]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  let second = Message {
    text: "Two?".into(),
    images: vec![image(b"cat")],
    command: None,
  };
  let two = window.say(second.clone(), by("Codex", &agent)).await;
  runner.is_quiet().await;

  let BegunFrom { chat: new, left_out } = begin_from(&runner, id, Until::BeforeMessage(said(&two))).await.unwrap();
  assert_eq!((left_out, new.ended), (Some(second), Some(Outcome::Failed)));
  let chat = runner.chats.chat(new.id).await.unwrap();
  let copied = all(&chat).await;
  assert_eq!(copied[..one.len()], one);
  assert_eq!(story(&copied[one.len()..]), [from(id, "One?")]);
  // Its last turn has failed, as in the old one then.
  Window::new(chat, chat_end(&copied)).again(by("Codex", &agent)).await;
  assert!(agent.prompts()[2].contains("One?"), "{}", agent.prompts()[2]);

  let BegunFrom { chat: empty, left_out } = begin_from(&runner, id, Until::BeforeMessage(said(&one))).await.unwrap();
  assert_eq!(left_out, Some(message("One?")));
  assert_eq!((empty.title.as_str(), empty.ended), ("One? 3", None));
  let chat = runner.chats.chat(empty.id).await.unwrap();
  assert_eq!(chat.newest(), 0);
  let tried = chat.try_again(by("Codex", &agent)).await;
  assert!(matches!(tried, Err(ChatError::NothingSaid)), "{tried:?}");
}

fn chat_end(entries: &[Entry]) -> u64 {
  entries.last().unwrap().number
}

#[tokio::test]
async fn conversation_begins_from_one_that_itself_goes_on_from_another() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  let agent = Script::new([answers("One."), answers("Two.")]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  runner.is_quiet().await;
  let second = copy(&runner, id, Until::ThroughReply(chat_end(&one))).await;
  let chat = runner.chats.chat(second.id).await.unwrap();
  let two = Window::new(chat.clone(), chat.newest())
    .ask("Two?", by("Codex", &agent))
    .await;
  runner.is_quiet().await;

  let copies = [
    (Until::BeforeMessage(said(&two)), vec![from(second.id, "One? 2")]),
    (
      Until::ThroughReply(chat_end(&two)),
      [vec![from(id, "One?")], story(&two), vec![from(second.id, "One? 2")]].concat(),
    ),
    // What was copied into it is its own now.
    (Until::ThroughReply(chat_end(&one)), vec![from(second.id, "One? 2")]),
  ];
  for (place, (until, rest)) in copies.into_iter().enumerate() {
    let new = copy(&runner, second.id, until).await;
    assert_eq!(new.title, format!("One? {}", place + 3));
    let entries = all(&runner.chats.chat(new.id).await.unwrap()).await;
    assert_eq!(story(&entries), [story(&one), rest].concat(), "{until:?}");
    assert_numbers_grow(&entries);
  }
}

#[tokio::test]
async fn conversation_begins_from_one_that_works_up_to_the_turn_before() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let (chat, id) = (window.chat.clone(), window.chat.id());
  let questions = chat.questions();
  let agent = Script::new([
    answers("One."),
    part(async move |steps| {
      steps.send(text("Two.")).await;
      questions.approve(&who(), request()).await;
      Ok(())
    }),
  ]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  chat.say(message("Two?"), by("Codex", &agent)).await.unwrap();
  let two = up_to(&mut window.watch, |what| matches!(what, What::Asked { .. })).await;
  let running = [number(&two, |what| matches!(what, What::Begun(_))), chat.newest()];
  for running in running {
    let refused = begin_from(&runner, id, Until::ThroughReply(running)).await;
    assert!(matches!(refused, Err(ChatError::ReplyGoesOn)), "{refused:?}");
  }
  let before = begin_from(&runner, id, Until::BeforeMessage(said(&two))).await.unwrap();
  assert_eq!(before.left_out, Some(message("Two?")));
  let through = copy(&runner, id, Until::ThroughReply(one[2].number)).await;
  for new in [before.chat, through] {
    assert_eq!((new.now, new.ended), (Now::Idle, Some(Outcome::Done)));
    let entries = all(&runner.chats.chat(new.id).await.unwrap()).await;
    assert_eq!(story(&entries), [story(&one), vec![from(id, "One?")]].concat());
  }
  assert_eq!(runner.chats.listed(id).await.unwrap().now, Now::Waiting);
  in_time(chat.stop()).await;
  let new = copy(&runner, id, Until::ThroughReply(running[0])).await;
  assert_eq!(new.ended, Some(Outcome::Stopped));
}

#[tokio::test]
async fn conversation_begins_only_from_what_is_there() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  let failed = || fails(vec![text("I look for it.")], AgentError::Failed(Told::said("No.")));
  let agent = Script::new([failed(), answers("One."), answers("Two.")]);
  let first = window.ask("One?", by("Codex", &agent)).await;
  let again = window.again(by("Codex", &agent)).await;
  let gone = window.ask("Two?", by("Codex", &agent)).await;
  runner.is_quiet().await;
  go_back(&window.chat, said(&gone)).await.unwrap();

  let begun = first[1].number;
  for number in [0, begun, chat_end(&again), said(&gone), 1 << 50, u64::MAX] {
    let refused = begin_from(&runner, id, Until::BeforeMessage(number)).await;
    assert!(matches!(refused, Err(ChatError::MessageGone)), "{number}: {refused:?}");
  }
  for number in [0, said(&first), said(&gone), chat_end(&gone), 1 << 50, u64::MAX] {
    let refused = begin_from(&runner, id, Until::ThroughReply(number)).await;
    assert!(matches!(refused, Err(ChatError::ReplyGone)), "{number}: {refused:?}");
  }
  let refused = begin_from(&runner, 77, Until::ThroughReply(1)).await;
  assert!(matches!(refused, Err(ChatError::Gone)), "{refused:?}");
  assert_eq!(runner.chats.all().await.unwrap().len(), 1);

  // The second try of the same message is a reply of its own, and any piece of a text is in it.
  for number in begun..=chat_end(&first) {
    let new = copy(&runner, id, Until::ThroughReply(number)).await;
    assert_eq!(new.ended, Some(Outcome::Failed), "{number}");
  }
  let new = copy(&runner, id, Until::ThroughReply(again[0].number)).await;
  assert_eq!(new.ended, Some(Outcome::Done));

  let two = runner.chat().await;
  let (copied, deleted) = tokio::join!(
    begin_from(&runner, id, Until::ThroughReply(begun)),
    runner.chats.delete(id)
  );
  deleted.unwrap();
  assert!(matches!(copied, Ok(_) | Err(ChatError::Gone)), "{copied:?}");
  let refused = begin_from(&runner, two.id(), Until::ThroughReply(1)).await;
  assert!(matches!(refused, Err(ChatError::ReplyGone)), "{refused:?}");
}

#[tokio::test]
async fn conversation_gets_the_next_free_name() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  let agent = Script::new([answers("One.")]);
  let end = chat_end(&window.ask("One?", by("Codex", &agent)).await);
  runner.is_quiet().await;
  let copy = async |of: ChatId| copy(&runner, of, Until::ThroughReply(end)).await;
  let named = async |chat: ChatId, title: &str| {
    runner.chats.rename(chat, title).await.unwrap();
    chat
  };
  let other = runner.chats.begin(r"C:\\code\\other", Mode::Write).await.unwrap().id();
  named(other, "Last CSV row missing 2").await;

  let first = copy(named(id, "Last CSV row missing").await).await;
  assert_eq!(first.title, "Last CSV row missing 2");
  assert_eq!(copy(id).await.title, "Last CSV row missing 3");
  runner.chats.put_away(first.id, true).await.unwrap();
  let fourth = copy(first.id).await;
  assert_eq!(fourth.title, "Last CSV row missing 4");
  runner.chats.delete(first.id).await.unwrap();
  assert_eq!(copy(fourth.id).await.title, "Last CSV row missing 5");
  assert_eq!(copy(id).await.title, "Last CSV row missing 2");

  // A number that a person has written is a part of the name.
  for (title, expected) in [
    ("Fares 2024", "Fares 2024 2"),
    ("Last CSV row missing 04", "Last CSV row missing 04 2"),
    ("7", "7 2"),
  ] {
    assert_eq!(copy(named(fourth.id, title).await).await.title, expected);
  }

  let cut = copy(named(id, &("ü ".repeat(99) + "üü")).await).await;
  assert_eq!(cut.title, "ü ".repeat(98) + "ü… 2");
  assert_eq!(cut.title.chars().count(), 200);
  assert_eq!(copy(cut.id).await.title, "ü ".repeat(98) + "ü… 3");
  let whole = "ü".repeat(198);
  assert_eq!(copy(named(id, &whole).await).await.title, whole + " 2");
  let nameless = runner.chat().await;
  let picture = Message {
    text: String::new(),
    images: vec![image(b"cat")],
    command: None,
  };
  let agent = Script::new([answers("A cat.")]);
  nameless.say(picture, by("Codex", &agent)).await.unwrap();
  let end = chat_end(&to_the_end(&mut nameless.watch(0)).await);
  runner.is_quiet().await;
  let new = begin_from(&runner, nameless.id(), Until::ThroughReply(end))
    .await
    .unwrap();
  assert_eq!(new.chat.title, "");
}

#[tokio::test]
async fn conversation_copies_no_helper_that_goes_on_or_that_the_old_one_has() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let news = window.chat.helped();
  let helped = |helper, what| Helped { helper, what };
  let all = [
    helped(1, begins("Codex", "Test it.")),
    helped(1, HelperNews::Step(session("one"))),
    helped(1, HelperNews::Step(text("I test."))),
    helped(1, HelperNews::Ended(Ended::Done)),
    helped(2, begins("Codex", "Read it.")),
  ];
  let sends = all.clone();
  let agent = Script::new([
    part(async move |_| {
      for helped in sends {
        news.send(helped).await.unwrap();
      }
      Ok(())
    }),
    answers("Two."),
  ]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  // Its end can come after that of a turn that was stopped.
  let late = window.chat.helped();
  window.ask("Two?", by("Codex", &agent)).await;
  let new = copy(&runner, window.chat.id(), Until::ThroughReply(one[1].number)).await;
  late.send(helped(2, HelperNews::Ended(Ended::Done))).await.unwrap();
  runner.is_quiet().await;
  let chat = runner.chats.chat(new.id).await.unwrap();
  let past = chat.past_helpers(|past: &mut Vec<Helped>, helped| past.push(helped.clone()));
  let mut expected = all.to_vec();
  expected.remove(1);
  expected.push(helped(2, HelperNews::Ended(Ended::Stopped)));
  assert_eq!(past.await.unwrap(), expected);
  assert!(!chat.works());
}

#[tokio::test]
async fn conversation_that_cannot_be_copied_leaves_nothing() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  let agent = Script::new([answers("One."), answers("Two.")]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  runner.is_quiet().await;
  runner.refuse("goes_on_from");
  let refused = begin_from(&runner, id, Until::ThroughReply(chat_end(&one))).await;
  assert!(matches!(refused, Err(ChatError::Store(_))), "{refused:?}");
  assert_eq!(runner.chats.all().await.unwrap().len(), 1);
  assert!(
    !runner
      .look()
      .prepare("SELECT 1 FROM chat_entries WHERE chat <> ?")
      .unwrap()
      .exists([id as i64])
      .unwrap()
  );
  runner.take_all_again();

  runner.refuse("Two");
  window.chat.say(message("Two?"), by("Codex", &agent)).await.unwrap();
  let refused = begin_from(&runner, id, Until::ThroughReply(chat_end(&one))).await;
  assert!(matches!(refused, Err(ChatError::NotSaved(_))), "{refused:?}");
  runner.take_all_again();
}
