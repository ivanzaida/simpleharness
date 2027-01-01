use std::fs;
use std::sync::Arc;

use simpleharness_link::chat::{Entry, Message, What};
use simpleharness_link::commands::{Command, Offered, Whose};
use simpleharness_link::later::{First, When};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::turn::Image;

use super::near::near;
use super::screen::{Screen, is_a_sentence, with};
use super::waiting::{Desk, Seats, Set, set};

fn picked(command: &Command, text: &str) -> Message {
  Message {
    text: text.into(),
    images: Vec::new(),
    command: Some(command.clone()),
    device: None,
  }
}

async fn offered(screen: &Screen, project: &str) -> Vec<Offered> {
  match screen.ask(Ask::Commands(project.into())).await {
    Ok(Reply::Commands(offered)) => offered,
    other => panic!("{other:?}"),
  }
}

#[test]
fn runner_offers_the_commands_of_a_project_and_keeps_which_one_was_picked() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    assert_eq!(offered(&one, &project).await, []);
    let folder = super::project(&near.folder).join(".claude/skills/release");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("SKILL.md"), "Tag it as $1.").unwrap();
    let all = offered(&one, &project).await;
    let [release] = &all[..] else { panic!("{all:?}") };
    assert_eq!((&*release.name, &release.whose), ("release", &Whose::Project));
    let command = Command::Skill {
      name: release.name.clone(),
      file: release.file.clone(),
    };
    one
      .done(Ask::Say {
        thinking_since: None,
        chat,
        message: picked(&command, "/release v2"),
        with: with(&account),
        place: None,
      })
      .await;
    desk.ends(1);
    one.until_ended(chat, 1).await;
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    other.until_ended(chat, 1).await;
    let is_said = |entry: &&Entry| entry.what == What::Said("/release v2".into());
    let said = other.open[&chat].entries.iter().find(is_said).unwrap();
    assert_eq!(said.command, Some(command));

    let unknown = one.refused(Ask::Commands("C:\\nobody has added this".into())).await;
    is_a_sentence(&unknown);
    fs::remove_dir_all(&project).unwrap();
    let gone = one.refused(Ask::Commands(project)).await;
    assert!(gone.told.sentence.contains("no longer there"), "{gone:?}");
  });
  let prompts = desk.prompts();
  assert!(prompts[0].contains("<skill>\nTag it as v2.\n</skill>"), "{prompts:?}");
}

#[test]
fn runner_refuses_a_command_that_cannot_be_meant_so_and_nothing_of_it_is_in_the_chat() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    let gone = Command::Skill {
      name: "release".into(),
      file: r"C:\nowhere\SKILL.md".into(),
    };
    let picture = Image {
      media_type: "image/png".into(),
      bytes: [0].as_slice().into(),
    };
    let with_picture = Message {
      images: vec![picture],
      ..picked(&Command::Compact, "/compact")
    };
    let not_there = "This message has to begin with `/plan`";
    for (message, why) in [
      (
        picked(&Command::Plan, "/plan"),
        "Write behind `/plan` what the plan is for",
      ),
      (
        picked(&Command::Plan, "/plan \u{200b}\n"),
        "Write behind `/plan` what the plan is for",
      ),
      (picked(&Command::Plan, "Skip blank lines"), not_there),
      (picked(&Command::Plan, "/planet"), not_there),
      (with_picture, "A picture cannot say"),
      (picked(&gone, "/release"), "`/release` is no longer there"),
    ] {
      let say = Ask::Say {
        thinking_since: None,
        chat,
        message: message.clone(),
        with: with(&account),
        place: None,
      };
      let plan = Ask::Plan {
        chat,
        message,
        with: with(&account),
        when: When {
          first: First::InMinutes(60),
          every: None,
        },
      };
      for ask in [say, plan] {
        let refusal = one.refused(ask).await;
        is_a_sentence(&refusal);
        assert!(refusal.told.sentence.starts_with(why), "{refusal:?}");
      }
    }
    let instead = one
      .refused(Ask::SayInstead {
        thinking_since: None,
        chat,
        of: 1,
        message: picked(&Command::Compact, "/compact"),
        with: with(&account),
      })
      .await;
    assert!(instead.told.sentence.starts_with("The memory cannot take the place"));

    one.until(|one| one.open[&chat].waiting.is_some()).await;
    let open = &one.open[&chat];
    assert_eq!((open.entries.len(), open.planned.len()), (0, 0), "{open:?}");
    assert_eq!(open.waiting.as_deref(), Some(&[][..]));
  });
  assert!(desk.prompts().is_empty());
}
