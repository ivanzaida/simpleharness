use std::collections::HashSet;

use simpleharness_core::conversation::Forgotten;

use super::*;

pub(super) fn number(entries: &[Entry], wanted: impl Fn(&What) -> bool) -> u64 {
  let found = entries.iter().find(|entry| wanted(&entry.what));
  found.unwrap_or_else(|| panic!("it is not in {entries:?}")).number
}

pub(super) fn said(entries: &[Entry]) -> u64 {
  number(entries, |what| matches!(what, What::Said(_)))
}

pub(super) fn answers(text_: &str) -> Part {
  does(vec![text(text_)])
}

pub(super) async fn go_back(chat: &Chat, before: u64) -> Result<Message, ChatError> {
  let went_back = in_time(chat.go_back(before, HashSet::new(), None, |_| ())).await;
  went_back.map(|(message, _)| message)
}

pub(super) async fn all(chat: &Chat) -> Vec<Entry> {
  let mut watch = chat.watch(0);
  let mut entries: Vec<Entry> = Vec::new();
  while entries.last().map_or(0, |last| last.number) < watch.newest_when_made() {
    entries.extend(next(&mut watch).await);
  }
  entries
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Saved {
  pub entries: Vec<String>,
  pub in_list: String,
}

pub(super) fn saved(runner: &Runner, chat: ChatId) -> Saved {
  let look = runner.look();
  let mut find = look
    .prepare("SELECT entry FROM chat_entries WHERE chat = ? ORDER BY number")
    .unwrap();
  let entries = find.query_map([chat as i64], |row| row.get(0)).unwrap();
  let of_list = "SELECT title || '|' || changed || '|' || coalesce(ended, '-') || '|' || coalesce(open, '-') FROM chats
                 WHERE id = ?";
  Saved {
    entries: entries.map(Result::unwrap).collect(),
    in_list: look.query_row(of_list, [chat as i64], |row| row.get(0)).unwrap(),
  }
}

pub(super) fn pictures(runner: &Runner) -> Vec<Vec<u8>> {
  let look = runner.look();
  let mut find = look.prepare("SELECT bytes FROM chat_pictures ORDER BY bytes").unwrap();
  let bytes = find.query_map([], |row| row.get(0)).unwrap();
  bytes.map(Result::unwrap).collect()
}

#[tokio::test]
async fn conversation_goes_back_before_a_message() {
  let runner = Runner::new().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  let agent = Script::new([
    does(vec![text("One."), result("1", with_image(image(b"kept")))]),
    fails(vec![text("Two."), result("1", with_image(image(b"gone")))], at_limit()),
    answers("Three."),
    answers("Four."),
  ]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  clock_moves_on();
  let second = Message {
    text: "Two?".into(),
    images: vec![image(b"kept"), image(b"sent")],
    command: None,
    device: None,
  };
  let two = window.say(second.clone(), by("Codex", &agent)).await;
  clock_moves_on();
  let three = window.ask("Three?", by("Claude Code", &agent)).await;
  runner.is_quiet().await;
  let mut slow = window.chat.watch(0);
  next(&mut slow).await;

  let brought = go_back(&window.chat, said(&two)).await.unwrap();
  assert_eq!(brought, second);
  let point = one.last().unwrap().number;
  assert_eq!(back(&mut window.watch).await, point);
  assert_eq!(back(&mut slow).await, point);
  assert_eq!(all(&window.chat).await, one);
  assert_eq!(pictures(&runner), [b"kept"]);
  for seen in [point, said(&two), three.last().unwrap().number, u64::from(u32::MAX) * 8] {
    let mut late = window.chat.watch(seen);
    if seen > point {
      assert_eq!(back(&mut late).await, point, "{seen}");
    }
    assert!(says_no_more(&mut late), "{seen}");
  }
  let ended = |chat: &Listed| (chat.changed, chat.ended, chat.now, chat.title.clone());
  let expected = (
    one.last().unwrap().at,
    Some(Outcome::Done),
    Now::Idle,
    "One?".to_owned(),
  );
  sidebar.see(id, |chat| ended(chat) == expected).await;
  sidebar.see_all(&runner).await;

  let gone: Vec<_> = [&two, &three].into_iter().flatten().map(|entry| entry.number).collect();
  for number in gone.into_iter().chain([0, 1 << 50, u64::MAX]) {
    let refused = go_back(&window.chat, number).await;
    assert!(matches!(refused, Err(ChatError::MessageGone)), "{number}: {refused:?}");
  }
  let four = window.ask("Four?", by("Codex", &agent)).await;
  assert!(four[0].number > three.last().unwrap().number);
  let left = [one, four].concat();
  assert_eq!(all(&window.chat).await, left);

  drop((window, slow, sidebar));
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  assert_eq!(all(&chat).await, left);
  for seen in [&two, &three] {
    let seen = seen.last().unwrap().number;
    assert_eq!(back(&mut chat.watch(seen)).await, point, "{seen}");
  }
}

#[tokio::test]
async fn conversation_goes_back_to_nothing_and_keeps_its_name() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  let agent = Script::new([answers("One."), answers("Two.")]);
  let first = window.ask("Fix the login", by("Codex", &agent)).await;
  runner.is_quiet().await;
  go_back(&window.chat, said(&first)).await.unwrap();
  assert_eq!(back(&mut window.watch).await, 0);
  let listed = runner.chats.listed(id).await.unwrap();
  assert_eq!((listed.title.as_str(), listed.ended), ("Fix the login", None));
  assert_eq!(listed.changed, listed.begun);
  let again = window.chat.try_again(by("Codex", &agent)).await;
  assert!(matches!(again, Err(ChatError::NothingSaid)));
  drop(window);

  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let mut window = Window::new(chat.clone(), first.last().unwrap().number);
  assert_eq!(back(&mut window.watch).await, 0);
  assert_eq!(chat.newest(), 0);
  window.ask("Fix the logout", by("Codex", &agent)).await;
  assert_eq!(agent.prompts()[1], "Fix the logout");
  assert_eq!(runner.chats.listed(id).await.unwrap().title, "Fix the login");
}

#[tokio::test]
async fn conversation_does_not_go_back_while_somebody_works_in_it() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let (chat, news, questions) = (window.chat.clone(), window.chat.helped(), window.chat.questions());
  let (go, wait) = oneshot::channel::<()>();
  let agent = Script::new([
    answers("One."),
    part(async move |_| {
      wait.await.unwrap();
      questions.approve(&who(), request()).await;
      Ok(())
    }),
  ]);
  let first = window.ask("One?", by("Codex", &agent)).await;
  let before = said(&first);
  runner.is_quiet().await;
  let is_refused = async || {
    let kept = saved(&runner, chat.id());
    let refused = go_back(&chat, before).await;
    assert!(matches!(refused, Err(ChatError::Working)), "{refused:?}");
    assert_eq!(saved(&runner, chat.id()), kept);
  };

  chat.say(message("Two?"), by("Codex", &agent)).await.unwrap();
  up_to(&mut window.watch, |what| matches!(what, What::Begun(_))).await;
  is_refused().await;
  go.send(()).unwrap();
  let entries = up_to(&mut window.watch, |what| matches!(what, What::Asked { .. })).await;
  let question = asked(&entries).number;
  runner.has_saved(r#""asked""#).await;
  is_refused().await;
  chat.answer(question, Reply::Dropped).unwrap();
  to_the_end(&mut window.watch).await;
  let helped = |what| Helped { helper: 1, what };
  news.send(helped(begins("Codex", "Test it."))).await.unwrap();
  up_to(&mut window.watch, |what| matches!(what, What::Helped(_))).await;
  runner.has_saved("Test it.").await;
  is_refused().await;

  // Heard before the chat goes back, for it was sent before that.
  news.send(helped(HelperNews::Ended(Ended::Done))).await.unwrap();
  go_back(&chat, before).await.unwrap();
  assert_eq!(chat.newest(), 0);
  assert!(saved(&runner, chat.id()).entries.is_empty());
}

#[tokio::test]
async fn conversation_that_cannot_go_back_stays_as_it_is() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  let agent = Script::new([answers("One."), answers("Two."), answers("Three.")]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  let two = window.ask("Two?", by("Codex", &agent)).await;
  runner.is_quiet().await;
  let kept = saved(&runner, id);
  // The last thing that is done, so everything before it has to be taken back.
  runner
    .look()
    .execute_batch(
      "CREATE TRIGGER full BEFORE UPDATE OF changed ON chats BEGIN SELECT RAISE(ABORT, 'the disk is full'); END",
    )
    .unwrap();
  let refused = go_back(&window.chat, said(&two)).await;
  assert!(matches!(refused, Err(ChatError::Store(_))), "{refused:?}");
  runner.take_all_again();
  assert_eq!(saved(&runner, id), kept);
  assert!(says_no_more(&mut window.watch));
  assert_eq!(all(&window.chat).await, [one.clone(), two].concat());

  let three = window.ask("Three?", by("Codex", &agent)).await;
  runner.is_quiet().await;
  go_back(&window.chat, said(&three)).await.unwrap();
  assert_eq!(saved(&runner, id).entries.len(), kept.entries.len());

  runner.refuse("");
  let agent = Script::new([answers("Four.")]);
  window.chat.say(message("Four?"), by("Codex", &agent)).await.unwrap();
  let entries = up_to(&mut window.chat.watch(0), |what| {
    matches!(what, What::Ended(Ended::Failed(_)))
  })
  .await;
  let refused = go_back(&window.chat, said(&one)).await;
  assert!(
    matches!(refused, Err(ChatError::NotSaved(_))),
    "{refused:?}: {entries:?}"
  );
  runner.take_all_again();
}

#[tokio::test]
async fn conversation_that_is_deleted_goes_nowhere() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([answers("One.")]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  runner.is_quiet().await;
  let chat = window.chat.clone();
  // The database has all writing done in the order in which it was asked for.
  let (back, deleted) = tokio::join!(go_back(&chat, said(&one)), runner.chats.delete(chat.id()));
  deleted.unwrap();
  assert!(
    matches!(back, Ok(_) | Err(ChatError::Gone | ChatError::MessageGone)),
    "{back:?}"
  );
  let refused = go_back(&chat, said(&one)).await;
  assert!(matches!(refused, Err(ChatError::Gone)), "{refused:?}");
  let refused = chat.say(message("Two?"), by("Codex", &agent)).await;
  assert!(matches!(refused, Err(ChatError::Gone)), "{refused:?}");
}

#[tokio::test]
async fn conversation_says_twice_that_it_went_back_to_who_was_told_nothing_yet() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([answers("One."), answers("Two.")]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  let two = window.ask("Two?", by("Codex", &agent)).await;
  runner.is_quiet().await;
  let (point, last) = (one.last().unwrap().number, two.last().unwrap().number);
  // They were told that the chat goes to `last`, and wait for it.
  let mut watches = [said(&two), last, point, said(&one)].map(|after| window.chat.watch(after));
  assert!(watches.iter().all(|watch| watch.newest_when_made() == last));
  go_back(&window.chat, said(&two)).await.unwrap();
  let [middle, whole, behind, beginning] = &mut watches;
  for watch in [middle, whole] {
    assert_eq!((back(watch).await, back(watch).await), (point, point));
    assert!(says_no_more(watch));
  }
  assert_eq!(back(behind).await, point);
  assert!(says_no_more(behind));
  assert_eq!(back(beginning).await, point);
  assert_eq!(next(beginning).await, one[1..]);
}

#[tokio::test]
async fn conversation_goes_back_several_times_and_everybody_ends_with_the_same() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new((0..8).map(|_| answers("Well.")));
  let mut turns = Vec::new();
  for turn in ["1", "2", "3", "4"] {
    turns.push(window.ask(turn, by("Codex", &agent)).await);
  }
  runner.is_quiet().await;
  let chat = window.chat.clone();
  let mut asleep: Vec<_> = turns
    .iter()
    .map(|turn| chat.watch(turn.last().unwrap().number))
    .collect();
  go_back(&chat, said(&turns[3])).await.unwrap();
  let fifth = Window::new(chat.clone(), chat.newest())
    .ask("5", by("Codex", &agent))
    .await;
  runner.is_quiet().await;
  asleep.push(chat.watch(fifth.last().unwrap().number));
  go_back(&chat, said(&turns[1])).await.unwrap();
  let sixth = Window::new(chat.clone(), chat.newest())
    .ask("6", by("Codex", &agent))
    .await;
  runner.is_quiet().await;
  let seventh = Window::new(chat.clone(), chat.newest())
    .ask("7", by("Codex", &agent))
    .await;
  runner.is_quiet().await;
  asleep.push(chat.watch(seventh.last().unwrap().number));
  go_back(&chat, said(&seventh)).await.unwrap();

  let left = [turns[0].clone(), sixth].concat();
  assert_eq!(all(&chat).await, left);
  let had = [
    turns[..1].concat(),
    turns[..2].concat(),
    turns[..3].concat(),
    turns[..4].concat(),
    [turns[..3].concat(), fifth].concat(),
    [left.clone(), seventh].concat(),
  ];
  for (mut watch, mut has) in asleep.into_iter().zip(had) {
    while has != left {
      match in_time(watch.next()).await.unwrap() {
        Next::Back(to) => has.retain(|entry| entry.number <= to),
        Next::Entries(entries) | Next::Waiting { entries, .. } => has.extend(entries),
      }
    }
  }
}

#[tokio::test]
async fn conversation_that_goes_back_ends_a_helper_who_ended_only_later() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let news = window.chat.helped();
  let helped = |helper, what| Helped { helper, what };
  let first = [
    helped(1, begins("Codex", "Test it.")),
    helped(1, HelperNews::Step(session("one"))),
    helped(1, HelperNews::Ended(Ended::Done)),
    helped(2, begins("Codex", "Read it.")),
    helped(2, HelperNews::Step(session("two"))),
    helped(3, begins("Codex", "Build it.")),
    helped(3, HelperNews::Step(session("three"))),
    helped(3, HelperNews::Ended(Ended::Done)),
  ];
  let second = [
    helped(2, HelperNews::Step(text("I read."))),
    helped(2, HelperNews::Ended(Ended::Done)),
    helped(3, begins("Codex", "Once more.")),
    helped(3, HelperNews::Ended(Ended::Done)),
    helped(4, begins("Codex", "Look.")),
    helped(4, HelperNews::Step(session("four"))),
    helped(4, HelperNews::Ended(Ended::Done)),
  ];
  let sends = |all: Vec<Helped>| {
    let news = news.clone();
    part(async move |_| {
      for helped in all {
        news.send(helped).await.unwrap();
      }
      Ok(())
    })
  };
  let agent = Script::new([sends(first.to_vec()), sends(second.to_vec())]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  let two = window.ask("Two?", by("Codex", &agent)).await;
  runner.is_quiet().await;

  let (told, forgotten) = oneshot::channel();
  let tell = move |forgotten: &Forgotten| {
    let of = |helpers: &[u32]| helpers.to_vec();
    told.send((of(&forgotten.gone), of(&forgotten.still_there))).unwrap();
  };
  in_time(window.chat.go_back(said(&two), HashSet::new(), None, tell))
    .await
    .unwrap();
  assert_eq!(forgotten.await.unwrap(), (vec![4], vec![2, 3]));
  let stopped = helped(2, HelperNews::Ended(Ended::Stopped));
  assert_eq!(back(&mut window.watch).await, one.last().unwrap().number);
  assert_eq!(next(&mut window.watch).await[0].what, What::Helped(stopped.clone()));

  let id = window.chat.id();
  let past = async |chat: &Chat| {
    let past = chat.past_helpers(|past: &mut Vec<Helped>, helped| past.push(helped.clone()));
    past.await.unwrap()
  };
  let without = |all: &[Helped], of: &[u32]| -> Vec<Helped> {
    let is_session = |helped: &Helped| matches!(helped.what, HelperNews::Step(Step::Session(_)));
    let kept = all
      .iter()
      .filter(|helped| !is_session(helped) || !of.contains(&helped.helper));
    kept.cloned().chain([stopped.clone()]).collect()
  };
  let expected = without(&first, &[2, 3]);
  assert_eq!(past(&window.chat).await, expected);
  drop((window, news));
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  assert_eq!(past(&chat).await, expected);
  assert_eq!(runner.chats.listed(id).await.unwrap().now, Now::Idle);
}
