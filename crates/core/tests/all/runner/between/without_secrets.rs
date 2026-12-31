use simpleharness_link::settings::{NewSecret, Typed};

use super::*;

const OF_PROJECT: &str = "made-up/Project.4711";
const FOR_ALL: &str = "made-up/Everywhere.0815";

fn both(text: &str) -> String {
  text.replace("{1}", OF_PROJECT).replace("{2}", FOR_ALL)
}

fn has(told: &str, part: &str) {
  assert!(told.contains(part) && !told.contains("made-up"), "{part}\n\n{told}");
}

impl Two {
  async fn knows_both(&mut self) {
    for (name, value, project) in [("HERE", OF_PROJECT, Some(self.project.clone())), ("ALL", FOR_ALL, None)] {
      let secret = NewSecret {
        name: name.into(),
        value: Typed::new(value),
        purpose: String::new(),
        project,
      };
      self.screen.change(Change::AddSecret(secret)).await;
    }
  }
}

#[test]
fn between_chats_no_secret_of_the_one_goes_to_the_agent_of_the_other() {
  between(async |near, cast| {
    let mut two = Two::new(near, cast, [Mode::Autopilot; 2]).await;
    let ferries = two.chats[1];
    let title = both("Ferries with {2}");
    two.screen.done(Ask::Rename { chat: ferries, title }).await;
    let holds = async |stage: Stage| {
      let hold = json!({"files": ["a.txt"], "reason": both("It gets {1}")});
      succeeds(stage.uses("hold_file", hold).await);
    };
    two.play(1, scene(holds));
    // A part of the second would be left if it was cut first.
    let long = "Take ".repeat(10) + &both("{1} and {2} and {1} and {2} and {1} and {2} and {1}.");
    two.say(1, &long).await;
    two.ended(1, 1).await;
    two.knows_both().await;

    let reads = async |stage: Stage| {
      has(&stage.turn.prompt, "It is [hidden] or [hidden].");
    };
    two.play(1, scene(reads));
    let writes = async move |stage: Stage| {
      let list = succeeds(stage.uses("list_chats", json!({})).await);
      has(&list, "\"Ferries with [hidden]\"");
      has(&list, "Take [hidden] and [hidden] and");
      let write = json!({"path": "a.txt", "content": "x"});
      let held = stage.uses("write_file", write).await;
      assert!(held.failed);
      has(&held.text, "Ferries with [hidden] has held this file");
      has(&held.text, "It gets [hidden]");
      let sent = stage
        .uses("send_message", to(ferries, &both("It is {1} or {2}.")))
        .await;
      has(&succeeds(sent), "\"Ferries with [hidden]\"");
    };
    two.play(0, scene(writes));
    two.say(0, "Ask them.").await;
    two.ended(0, 1).await;
    two.ended(1, 2).await;
  });
}

#[test]
fn between_chats_no_secret_is_in_the_brief_of_a_new_one() {
  between(async |near, cast| {
    let mut two = Two::new(near, cast, [Mode::Write; 2]).await;
    two.knows_both().await;
    let account = two.accounts[0].clone();
    let suggest = async |stage: Stage| {
      let new = json!({"name": "Use it", "brief": both("Use {1} and {2} there.")});
      succeeds(stage.uses("start_chat", new).await);
    };
    let there = async |stage: Stage| {
      has(&stage.turn.prompt, "Use [hidden] and [hidden] there.");
    };
    two.cast.plays_for(&account, "Suggest it.", scene(suggest));
    two.cast.plays(&account, scene(there));
    two.say(0, "Suggest it.").await;
    let (number, _) = two.asked(0).await;
    two.answer(0, number, Reply::NewChat(None)).await;
    let known = two.chats;
    let is_new = |screen: &Screen| {
      let mut chats = screen.chats.as_ref().unwrap().keys();
      chats.find(|chat| !known.contains(chat)).copied()
    };
    two.screen.until(|screen| is_new(screen).is_some()).await;
    let new = is_new(&two.screen).unwrap();
    two.screen.open(new).await;
    two.screen.until_ended(new, 1).await;
    let entries = &two.screen.open[&new].entries;
    let is_done = |what: &What| matches!(what, What::Ended(simpleharness_link::turn::Ended::Done));
    assert!(entries.iter().any(|entry| is_done(&entry.what)), "{entries:?}");
  });
}
