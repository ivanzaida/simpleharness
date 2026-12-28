use simpleharness_link::mail::SuggestedChat;

use super::*;

const BRIEF: &str = "Make the route search faster.";

fn suggests() -> Value {
  json!({"name": "Speed up  route search", "brief": BRIEF})
}

#[test]
fn begun_chat_has_the_brief_and_works_beside_the_one_that_has_suggested_it() {
  between(async |near, cast| {
    let mut two = Two::new(near, cast, [Mode::Write; 2]).await;
    let [winter, _] = two.chats;
    let there = async move |stage: Stage| {
      let prompt = &stage.turn.prompt;
      assert!(prompt.contains(BRIEF) && prompt.contains("is your task"), "{prompt}");
      succeeds(stage.uses("send_message", to(winter, "I have begun.")).await);
    };
    let suggest = async |stage: Stage| {
      let said = succeeds(stage.uses("start_chat", suggests()).await);
      assert!(said.starts_with("The user has started it: chat "), "{said}");
      pending::<()>().await;
    };
    two.cast.plays_for(&two.accounts[0], "Suggest it.", scene(suggest));
    two.cast.plays_for(&two.accounts[0], BRIEF, scene(there));
    two.say(0, "Suggest it.").await;
    let (number, question) = two.asked(0).await;
    let Question::NewChat(SuggestedChat { name, brief, by, mode }) = question else {
      panic!("{question:?}")
    };
    assert_eq!((&*name, &*brief, mode), ("Speed up route search", BRIEF, Mode::Write));
    assert_eq!((&by.account, &*by.agent), (&two.accounts[0], "Scripted"));
    two.answer(0, number, Reply::NewChat(None)).await;
    let known = two.chats;
    let is_new = |screen: &Screen| {
      let mut chats = screen.chats.as_ref().unwrap().keys();
      chats.find(|chat| !known.contains(chat)).copied()
    };
    two.screen.until(|screen| is_new(screen).is_some()).await;
    let new = is_new(&two.screen).unwrap();
    two.screen.open(new).await;
    two.screen.until(|screen| open_question(screen, new).is_some()).await;
    // Beside the other, which still works.
    assert_eq!(two.screen.now(winter), Some(Now::Working));
    let shown = &two.screen.shown(new).chat;
    assert_eq!((&*shown.title, shown.mode), ("Speed up route search", Mode::Write));
    let entries = &two.screen.open[&new].entries;
    let told = entries.iter().find_map(|entry| match &entry.what {
      What::Woken(all) => all[0].mail().cloned(),
      _ => None,
    });
    let told = told.unwrap();
    assert!(told.is_task && told.from.chat() == Some(winter), "{told:?}");
    assert!(!entries.iter().any(|entry| matches!(entry.what, What::Said(_))));
    let answered = two.screen.open[&winter]
      .entries
      .iter()
      .find_map(|entry| match &entry.what {
        What::Answered {
          reply: Reply::NewChat(chat),
          ..
        } => *chat,
        _ => None,
      });
    assert_eq!(answered, Some(new));
    two.screen.done(Ask::StopAll).await;
  });
}

#[test]
fn begun_chat_is_not_there_if_the_person_does_not_want_it() {
  between(async |near, cast| {
    let mut two = Two::new(near, cast, [Mode::Autopilot; 2]).await;
    let suggest = async |stage: Stage| {
      refused(
        stage.uses("start_chat", suggests()).await,
        "The user does not want this chat now",
      );
    };
    two.play(0, scene(suggest));
    two.say(0, "Suggest it.").await;
    let (number, _) = two.asked(0).await;
    two.answer(0, number, Reply::Dropped).await;
    two.ended(0, 1).await;
    assert_eq!(two.screen.chats.as_ref().unwrap().len(), 2);
  });
}
