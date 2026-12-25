use std::future::pending;

use simpleharness_core::commands::Commands;
use simpleharness_core::conversation::ToPlan;
use simpleharness_core::times::Rule;
use simpleharness_link::changes::Edited;
use simpleharness_link::chat::Goes;
use simpleharness_link::commands::Command;
use simpleharness_link::messages::Until;

use super::back::{all, answers, go_back};
use super::later::{looks, morning, now, when};
use super::waiting::{Shown, after, begins_next, begun_by};
use super::*;

struct Spelled;

impl Commands for Spelled {
  fn told(&self, command: &Command, text: &str, _: &[Edited]) -> Result<String, Told> {
    match command.name() {
      "gone" => Err(Told::said("it is gone")),
      name => Ok(format!("{text} <{name}>")),
    }
  }
}

fn codex(agent: &Arc<Script>) -> Answerer {
  Answerer {
    commands: Arc::new(Spelled),
    ..by("Codex", agent)
  }
}

fn skill(name: &str) -> Message {
  let command = Command::Skill {
    name: name.into(),
    file: format!(r"C:\skills\{name}\SKILL.md"),
  };
  Message {
    images: vec![image(name.as_bytes())],
    command: Some(command),
    ..message(&format!("/{name} it"))
  }
}

fn commands(entries: &[Entry]) -> Vec<Option<Command>> {
  let said = entries.iter().filter(|entry| matches!(entry.what, What::Said(_)));
  said.map(|entry| entry.command.clone()).collect()
}

#[tokio::test]
async fn conversation_command_stays_with_its_message_on_every_way() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([answers("One."), answers("Two."), hangs(vec![])]);
  chat.say(skill("one"), codex(&agent)).await.unwrap();
  shown.until_ended(1).await;
  let to_plan = ToPlan {
    message: skill("never"),
    by: begun_by("Codex"),
    rule: Rule::of(&when("2026-12-10T09:00", None), &now()).unwrap(),
    agent: None,
  };
  let planned = in_time(chat.plan(to_plan, &now())).await.unwrap();
  assert_eq!(planned.command, skill("never").command);
  let (held, ..) = chat.hold_planned(planned.number, 1).await.unwrap().unwrap();
  assert_eq!(held, skill("never"));
  let now = now();
  let change = chat.change_planned(planned.number, 1, skill("two"), begun_by("Codex"), None, &now);
  in_time(change).await.unwrap();
  shown
    .until(|shown| {
      shown
        .planned
        .iter()
        .any(|planned| planned.command == skill("two").command)
    })
    .await;
  assert!(looks(&chat, &morning(0)).await);
  begins_next(&chat, codex(&agent)).await;
  shown.until_ended(2).await;
  let prompts = agent.prompts();
  assert_eq!(prompts[0], "/one it <one>");
  assert!(
    prompts[1].contains("new message to you:\n\n/two it <two>\n"),
    "{prompts:?}"
  );

  chat.say(message("Go on."), codex(&agent)).await.unwrap();
  assert!(
    in_time(chat.wait(skill("three"), begun_by("Codex"), None))
      .await
      .unwrap()
  );
  shown.until_waiting(&[("/three it", after("Codex"))]).await;
  let id = chat.id();
  drop((chat, shown));
  let runner = runner.crash().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let mut shown = Shown::of(&chat);
  shown.until_waiting(&[("/three it", Goes::NotSent(None))]).await;
  let row = shown.waiting.as_ref().unwrap()[0].clone();
  assert_eq!(row.command, skill("three").command);
  let taken = in_time(chat.take_out(row.number, pending())).await.unwrap();
  assert_eq!(taken.unwrap().0, skill("three"));

  let entries = all(&chat).await;
  assert_eq!(commands(&entries), [skill("one").command, skill("two").command, None]);
  let said: Vec<_> = entries
    .iter()
    .filter(|entry| matches!(entry.what, What::Said(_)))
    .collect();
  let second = Until::BeforeMessage(said[1].number);
  let begun = in_time(runner.chats.begin_from(id, second)).await.unwrap();
  assert_eq!(begun.left_out, Some(skill("two")));
  let fork = runner.chats.chat(begun.chat.id).await.unwrap();
  assert_eq!(commands(&all(&fork).await), [skill("one").command]);
  assert_eq!(go_back(&chat, said[0].number).await.unwrap(), skill("one"));
}

#[tokio::test]
async fn conversation_command_that_is_gone_ends_its_turn_and_can_be_tried_again() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([]);
  for entries in [
    window.say(skill("gone"), codex(&agent)).await,
    window.again(codex(&agent)).await,
  ] {
    let Some(What::Ended(Ended::Failed(failure))) = entries.last().map(|entry| &entry.what) else {
      panic!("{entries:?}")
    };
    assert_eq!(failure.told.sentence, "The agent could not begin: it is gone.");
  }
}

#[tokio::test]
async fn conversation_tells_what_was_picked_only_to_whoever_is_to_do_it() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let breaks = AgentError::Failed(Told::said("It broke."));
  let agent = Script::new([fails(vec![], breaks), answers("Done.")]);
  let other = Script::new([answers("I see.")]);
  window.say(skill("one"), codex(&agent)).await;
  window.again(codex(&agent)).await;
  assert_eq!(agent.prompts()[1], "/one it <one>");
  window.ask("And now?", by("Claude Code", &other)).await;
  let told = &other.prompts()[0];
  let named = "[User]\n/one it\n(with the skill `one`, which is in `C:\\skills\\one\\SKILL.md`)";
  assert!(told.contains(named) && !told.contains("<one>"), "{told}");
}
