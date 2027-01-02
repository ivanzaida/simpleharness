use serde::{Deserialize, Serialize};
use serde_json::json;
use simpleharness_link::chat::{Begun, Entry, Goes, Message, Waiting, What};
use simpleharness_link::commands::{Command, Offered, Whose};
use simpleharness_link::later::{Planned, Times};
use simpleharness_link::messages::{Ask, Reply, TakenOut, With};
use simpleharness_link::told;
use simpleharness_link::turn::Image;

fn release() -> Command {
  Command::Skill {
    name: "Release Notes".into(),
    file: r"C:\code\app\.claude\skills\release\SKILL.md".into(),
  }
}

fn all() -> [(Command, &'static str); 5] {
  [
    (Command::Plan, "/plan Skip blank lines"),
    (Command::Review, "/review"),
    (Command::Compact, "/compact keep the numbers"),
    (Command::Goal, "/goal All tests pass"),
    (release(), "/Release Notes only a patch"),
  ]
}

fn message((command, text): (Command, &str)) -> Message {
  Message {
    text: text.into(),
    images: vec![Image {
      media_type: "image/png".into(),
      bytes: [0, 159].as_slice().into(),
    }],
    command: Some(command),
    device: None,
  }
}

fn with() -> With {
  With {
    account: "work".into(),
    model: None,
    effort: None,
  }
}

fn by() -> Begun {
  Begun {
    agent: "Codex".into(),
    account: "work".into(),
    model: None,
    effort: None,
  }
}

fn arrives<T: Serialize + for<'de> Deserialize<'de> + PartialEq + std::fmt::Debug>(what: &T) {
  let sent = serde_json::to_string(what).unwrap();
  assert_eq!(&serde_json::from_str::<T>(&sent).unwrap(), what, "{sent}");
}

#[test]
fn commands_are_asked_for_and_come_back_whole() {
  let ask = Ask::Commands(r"C:\code\app".into());
  let sent = serde_json::to_value(&ask).unwrap();
  assert_eq!(sent, json!({"commands": r"C:\code\app"}));
  assert!(matches!(serde_json::from_value(sent).unwrap(), Ask::Commands(project) if project == r"C:\code\app"));

  let offered = |whose, why_not| Offered {
    name: "deploy:site".into(),
    description: "Build the site, then copy it to the server".into(),
    whose,
    file: r"C:\code\app\.claude\commands\deploy\site.md".into(),
    has_commands: true,
    why_not,
    is_script: false,
    input: String::new(),
  };
  arrives(&Reply::Commands(vec![
    offered(Whose::Project, None),
    offered(Whose::Above(r"C:\code".into()), None),
    offered(Whose::Person, Some(told!("window.too_much_to_remember"))),
  ]));
  arrives(&Reply::Commands(Vec::new()));
}

#[test]
fn commands_go_with_a_message_on_each_of_its_ways() {
  for of in all() {
    let command = of.0.clone();
    let message = message(of);
    let say = Ask::Say {
      thinking_since: None,
      chat: 3,
      message: message.clone(),
      with: with(),
      place: None,
    };
    let sent = serde_json::to_string(&say).unwrap();
    let heard: Ask = serde_json::from_str(&sent).unwrap();
    assert_eq!(format!("{heard:?}"), format!("{say:?}"), "{sent}");

    arrives(&message);
    arrives(&Reply::WentBack(message.clone()));
    arrives(&Reply::TookOut(Some(TakenOut {
      message: message.clone(),
      with: with(),
      times: None,
    })));
    arrives(&Entry {
      thinking_since: None,
      number: 7,
      at: 1,
      what: What::Said(message.text.clone()),
      pictures: Vec::new(),
      planned_by: None,
      was_planned: false,
      command: Some(command.clone()),
      device: None,
    });
    arrives(&Waiting {
      number: 8,
      words: message.text.clone(),
      pictures: Vec::new(),
      by: by(),
      goes: Goes::AfterTurn("Codex".into()),
      was_for: None,
      is_missed: false,
      was_planned: false,
      command: Some(command.clone()),
      script: None,
    });
    arrives(&Planned {
      number: 9,
      words: message.text,
      pictures: Vec::new(),
      by: by(),
      times: Times {
        next: 1,
        every: None,
        clock: "09:00".into(),
        end: None,
      },
      planned_by: None,
      command: Some(command),
    });
  }
}

/// It would send `/plan` as a word, to an agent that may change everything.
#[test]
fn commands_are_not_passed_over_by_an_older_version() {
  #[derive(Deserialize)]
  #[allow(dead_code)]
  struct Older {
    text: String,
    #[serde(default)]
    images: Vec<Image>,
  }
  let older = |message: &Message| serde_json::from_value::<Older>(serde_json::to_value(message).unwrap());
  for of in all() {
    assert!(older(&message(of)).is_err());
  }
  let plain = Message {
    text: "/plan".into(),
    ..Message::default()
  };
  assert_eq!(older(&plain).unwrap().text, "/plan");
  assert_eq!(
    serde_json::from_value::<Message>(json!({"text": "/plan"})).unwrap(),
    plain
  );
  for neither in [json!({}), json!({"text": "a", "with_command": ["plan", "/plan a"]})] {
    assert!(serde_json::from_value::<Message>(neither).is_err());
  }
}

#[test]
fn commands_stand_at_the_beginning_of_their_message() {
  for (command, text, words) in [
    (Command::Plan, "/plan Skip blank lines", Some("Skip blank lines")),
    (
      Command::Plan,
      "\n /plan\nSkip\n\nblank lines \n",
      Some("Skip\n\nblank lines"),
    ),
    (Command::Plan, "/plan", Some("")),
    (Command::Plan, "/planet", None),
    (Command::Plan, "plan it", None),
    (Command::Plan, "Look at /plan", None),
    (release(), "/Release Notes only a patch", Some("only a patch")),
    (release(), "/release notes only a patch", None),
  ] {
    assert_eq!(command.words(text), words, "{text:?}");
  }
}
