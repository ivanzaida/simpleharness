use super::back::{all, answers, go_back, pictures, said, saved};
use super::*;

async fn say_instead(chat: &Chat, of: u64, message: Message, by: Answerer) -> Result<(), ChatError> {
  in_time(chat.say_instead(of, message, by, None, |_| ())).await
}

#[tokio::test]
async fn conversation_says_something_in_the_place_of_a_message() {
  let runner = Runner::new().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let mut window = Window::new(runner.chat().await, 0);
  let (chat, id) = (window.chat.clone(), window.chat.id());
  let agent = Script::new([answers("One."), answers("Two."), answers("Three."), answers("New.")]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  let with = |text: &str, images: &[&[u8]]| Message {
    text: text.into(),
    images: images.iter().map(|bytes| image(bytes)).collect(),
    command: None,
    device: None,
  };
  let two = window.say(with("Two?", &[b"kept", b"gone"]), by("Codex", &agent)).await;
  let three = window.ask("Three?", by("Codex", &agent)).await;
  runner.is_quiet().await;
  let mut late = chat.watch(three.last().unwrap().number);
  let mut middle = chat.watch(said(&two));

  let new = with("2?", &[b"kept", b"new"]);
  say_instead(&chat, said(&two), new.clone(), by("Claude Code", &agent))
    .await
    .unwrap();
  let point = one.last().unwrap().number;
  assert_eq!(back(&mut window.watch).await, point);
  let seen = to_the_end(&mut window.watch).await;
  assert_eq!(
    story(&seen),
    [
      What::Said("2?".into()),
      begun("Claude Code"),
      What::Step(text("New.")),
      What::Ended(Ended::Done)
    ]
  );
  assert_numbers_grow(&[three, seen.clone()].concat());
  for watch in [&mut late, &mut middle] {
    assert_eq!((back(watch).await, back(watch).await), (point, point));
    assert_eq!(story(&to_the_end(watch).await), story(&seen));
  }
  assert_eq!(agent.turns()[3].images, [image(b"kept"), image(b"new")]);
  sidebar
    .see(id, |chat| chat.now == Now::Idle && chat.ended == Some(Outcome::Done))
    .await;
  runner.is_quiet().await;
  assert_eq!(pictures(&runner), [b"kept".to_vec(), b"new".to_vec()]);
  let again = say_instead(&chat, said(&two), new, by("Codex", &agent)).await;
  assert!(matches!(again, Err(ChatError::MessageGone)), "{again:?}");

  drop((window, chat, late, middle, sidebar));
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  assert_eq!(story(&all(&chat).await), story(&[one, seen].concat()));
}

#[tokio::test]
async fn conversation_says_something_in_the_place_of_the_only_message() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([answers("One."), hangs(vec![text("I look.")])]);
  let one = window.ask("Fix the login", by("Codex", &agent)).await;
  runner.is_quiet().await;
  let chat = window.chat.clone();
  say_instead(&chat, said(&one), message("Fix the logout"), by("Codex", &agent))
    .await
    .unwrap();
  assert_eq!(back(&mut window.watch).await, 0);
  let entries = up_to(&mut window.watch, |what| matches!(what, What::Step(_))).await;
  assert_eq!(runner.chats.working().len(), 1);
  let listed = runner.chats.listed(chat.id()).await.unwrap();
  assert_eq!(
    (listed.now, listed.ended, listed.title.as_str()),
    (Now::Working, None, "Fix the login")
  );
  let refused = say_instead(&chat, said(&entries), message("No."), by("Codex", &agent)).await;
  assert!(matches!(refused, Err(ChatError::Working)), "{refused:?}");
  in_time(chat.stop()).await;
  let ended = to_the_end(&mut window.watch).await;
  assert_eq!(ended.last().unwrap().what, What::Ended(Ended::Stopped));
  assert_eq!(agent.prompts()[1], "Fix the logout");
}

#[tokio::test]
async fn conversation_that_a_crash_cuts_right_after_the_new_message_has_only_that_one() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([answers("One."), hangs(vec![])]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  runner.is_quiet().await;
  let id = window.chat.id();
  say_instead(&window.chat, said(&one), message("1?"), by("Codex", &agent))
    .await
    .unwrap();
  drop(window);
  let runner = runner.crash().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let entries = all(&chat).await;
  let expected = [What::Said("1?".into()), begun("Codex"), What::Ended(Ended::Interrupted)];
  assert_eq!(story(&entries), expected);
  assert_eq!(back(&mut chat.watch(one.last().unwrap().number)).await, 0);
}

#[tokio::test]
async fn conversation_takes_nothing_out_for_a_message_that_is_not_taken() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let (chat, id) = (window.chat.clone(), window.chat.id());
  let agent = Script::new([answers("One."), answers("Two.")]);
  let one = window.ask("One?", by("Codex", &agent)).await;
  window.ask("Two?", by("Codex", &agent)).await;
  runner.is_quiet().await;
  let kept = saved(&runner, id);
  for words in ["1?", "begun"] {
    runner.refuse(words);
    let refused = say_instead(&chat, said(&one), message("1?"), by("Codex", &agent)).await;
    assert!(matches!(refused, Err(ChatError::Store(_))), "{refused:?}");
    runner.take_all_again();
    assert_eq!(saved(&runner, id), kept);
  }
  assert!(runner.chats.working().is_empty());
  assert!(says_no_more(&mut window.watch));
  go_back(&chat, said(&one)).await.unwrap();
  assert_eq!(agent.turns().len(), 2);
}
