use std::fmt::Debug;

use serde::{Deserialize, Serialize};
use serde_json::json;
use simpleharness_link::approval::{FileChange, Mode, Part};
use simpleharness_link::chat::{Begun, Entry, Goes, Message, Question, Reply as Answer, Waiting, What};
use simpleharness_link::commands::{Command, Offered, Whose};
use simpleharness_link::messages::{Ask, News, Reply, With};
use simpleharness_link::question::{ChoiceOption, Who};
use simpleharness_link::scripts::{
  Allows, Count, Fault, FaultKind, Files, ForWindow, InFolder, NotNamed, Only, Pattern, Program, Script, ScriptAnswer,
  ScriptAsks, ScriptEnded, ScriptFolder, ScriptNews, Since, ToRun, Want,
};
use simpleharness_link::told;
use simpleharness_link::turn::{Step, ToolAnswer, ToolCall};

const FILE: &str = r"C:\code\ferry-times\.simpleharness\commands\changelog.js";

fn arrives<T: Serialize + for<'de> Deserialize<'de> + PartialEq + Debug>(what: &T) {
  let sent = serde_json::to_string(what).unwrap();
  assert_eq!(&serde_json::from_str::<T>(&sent).unwrap(), what, "{sent}");
}

fn script() -> Script {
  Script {
    run: 12,
    name: "changelog".into(),
    whose: Whose::Project,
  }
}

fn files(pattern: &str, every: bool, now: Option<Count>) -> Files {
  Files {
    patterns: vec![Pattern {
      pattern: pattern.into(),
      now,
    }],
    every,
    now,
  }
}

fn wants() -> Vec<Want> {
  let count = |files| Some(Count { files, or_more: false });
  let program = |command: &str, only| {
    Want::Run(Program {
      command: command.into(),
      only,
    })
  };
  let mut wants = vec![
    program("node scripts/notes.js", None),
    Want::Change(files(
      "**",
      true,
      Some(Count {
        files: 10_000,
        or_more: true,
      }),
    )),
    Want::TellAgent,
  ];
  for only in [Only::ReadHistory, Only::AddTags, Only::ReadState, Only::ListBranches] {
    wants.push(program("git log", Some(only)));
  }
  wants.extend([
    Want::Change(files("CHANGELOG.md", false, count(1))),
    Want::OpenChats,
    Want::ReadChat,
    Want::Read(files("docs/**", false, None)),
  ]);
  wants
}

fn entry(what: What) -> Entry {
  Entry {
    thinking_since: None,
    number: 13,
    at: 1,
    what,
    pictures: Vec::new(),
    planned_by: None,
    was_planned: false,
    command: None,
    device: None,
  }
}

#[test]
fn script_is_started_with_a_message_and_managed_in_the_settings() {
  let command = Command::Script {
    name: "changelog".into(),
    file: FILE.into(),
  };
  assert_eq!(command.words("/changelog patch"), Some("patch"));
  let project = || Some(r"C:\code\ferry-times".to_owned());
  for ask in [
    Ask::Say {
      thinking_since: None,
      chat: 3,
      message: Message {
        text: "/changelog patch".into(),
        images: Vec::new(),
        command: Some(command),
        device: None,
      },
      with: With {
        account: "work".into(),
        model: None,
        effort: None,
      },
      place: None,
    },
    Ask::Scripts(project()),
    Ask::Scripts(None),
    Ask::NewScript {
      project: project(),
      name: "changelog".into(),
    },
    Ask::TakeBackScript {
      project: None,
      name: "tidy".into(),
    },
  ] {
    let sent = serde_json::to_string(&ask).unwrap();
    let heard: Ask = serde_json::from_str(&sent).unwrap();
    assert_eq!(format!("{heard:?}"), format!("{ask:?}"), "{sent}");
  }

  let offered = Offered {
    name: "changelog".into(),
    description: "Prepares the notes for a new version".into(),
    whose: Whose::Person,
    file: FILE.into(),
    has_commands: false,
    is_script: true,
    input: "patch, minor or major".into(),
    why_not: None,
  };
  arrives(&Reply::Commands(vec![offered]));
  let old = json!({"name": "a", "description": "", "whose": "project", "file": FILE});
  let old: Offered = serde_json::from_value(old).unwrap();
  assert!(!old.is_script && old.input.is_empty());

  let in_folder = |why_not, allowed, asks_again| InFolder {
    name: "changelog".into(),
    description: String::new(),
    file: FILE.into(),
    why_not,
    wants: wants(),
    allowed,
    asks_again,
  };
  arrives(&Reply::Scripts(ScriptFolder {
    folder: r"C:\code\ferry-times\.simpleharness\commands".into(),
    scripts: vec![
      in_folder(None, Some(wants()), false),
      in_folder(None, Some(wants()), true),
      in_folder(Some(told!("window.too_much_to_remember")), None, false),
    ],
  }));
}

#[test]
fn script_says_what_it_wants_in_kinds_and_not_in_words() {
  let change = |before: Option<&str>, after: Option<&str>| FileChange {
    path: "lib/dates.js".into(),
    before: before.map(|text| Part::Whole(text.into())),
    after: after.map(|text| Part::Whole(text.into())),
  };
  let first = ToRun {
    file: FILE.into(),
    wants: wants(),
    trusted_folders: 2,
    since: None,
    code: vec![change(None, Some("export default 1;"))],
  };
  let again = ToRun {
    since: Some(Since {
      new: wants(),
      gone: vec![Want::ReadChat],
    }),
    code: vec![change(Some("a"), Some("b")), change(Some("a"), None)],
    ..first.clone()
  };
  arrives(&Question::ToRun(first));
  arrives(&Question::ToRun(again));
  for allows in [Allows::No, Allows::Once, Allows::UntilItChanges] {
    arrives(&Answer::ToRun(allows));
  }

  let harmful = |mode| -> Vec<usize> {
    let wants = wants().into_iter().enumerate();
    wants
      .filter(|(_, want)| want.can_do_harm(mode))
      .map(|(at, _)| at)
      .collect()
  };
  assert_eq!(harmful(Mode::Write), [0, 1]);
  assert_eq!(harmful(Mode::Autopilot), [0, 1, 2]);
}

#[test]
fn script_that_runs_is_told_step_by_step() {
  let call = ToolCall {
    id: "1".into(),
    tool: "run_command".into(),
    arguments: json!({"command": "git log"}),
  };
  let result = Step::ToolResult {
    id: "1".into(),
    answer: ToolAnswer::ok("Exit code 0 after 0.1 s."),
  };
  let failed = |kind| {
    ScriptEnded::Failed(Fault {
      file: Some("changelog.js".into()),
      line: Some(12),
      kind,
      words: "It broke.".into(),
    })
  };
  let not_named = [
    NotNamed::Run("npm".into()),
    NotNamed::Read(".env".into()),
    NotNamed::Change("src/main.rs".into()),
    NotNamed::TellAgent,
    NotNamed::ReadChat,
    NotNamed::OpenChats,
  ];
  let mut kinds = vec![
    FaultKind::Threw,
    FaultKind::Denied,
    FaultKind::NotFound,
    FaultKind::Limit,
    FaultKind::Offline,
  ];
  kinds.extend(not_named.map(FaultKind::NotNamed));
  let mut news = vec![
    ScriptNews::Starts,
    ScriptNews::Step(Step::ToolCall(call)),
    ScriptNews::Step(result),
    ScriptNews::Shows("3 crossings".into()),
    ScriptNews::ShowsFile("out/crossings.csv".into()),
    ScriptNews::ShowsMarkdown {
      text: "**3** crossings\n\n![Map](out/map.png)".into(),
      reads: vec!["out/**".into()],
    },
    ScriptNews::Notice {
      title: "Done".into(),
      text: String::new(),
    },
  ];
  let ends = [
    ScriptEnded::Done,
    ScriptEnded::Stopped,
    ScriptEnded::Denied,
    ScriptEnded::Unusable(told!("window.too_much_to_remember")),
    ScriptEnded::Interrupted,
  ];
  let ends = ends.into_iter().chain(kinds.into_iter().map(failed));
  news.extend(ends.map(ScriptNews::Ended));
  arrives(&entry(What::Runs {
    called: None,
    name: "changelog".into(),
    whose: Whose::Project,
    file: FILE.into(),
    text: "/changelog patch".into(),
  }));
  for what in news {
    arrives(&entry(What::OfScript { run: 12, what }));
  }
}

#[test]
fn script_that_asks_or_says_something_is_named_with_it() {
  let who = Who {
    agent: "/changelog".into(),
    helper_of: None,
    helper: None,
    script: Some(script()),
  };
  let option = |label: &str| ChoiceOption {
    label: label.into(),
    description: String::new(),
  };
  for asks in [
    ScriptAsks::Words {
      question: "Which version?".into(),
      placeholder: "0.4.1".into(),
    },
    ScriptAsks::Choice {
      question: "Which version?".into(),
      options: vec![option("patch"), option("minor")],
    },
    ScriptAsks::Confirm {
      question: "Shall I tag it?".into(),
      yes: Some("Tag it".into()),
      no: None,
    },
  ] {
    arrives(&entry(What::Asked {
      who: who.clone(),
      question: Question::OfScript(asks),
    }));
  }
  for answer in [
    ScriptAnswer::Words("0.4.1".into()),
    ScriptAnswer::Chosen(1),
    ScriptAnswer::Confirmed(false),
  ] {
    arrives(&Answer::OfScript(answer));
  }
  arrives(&entry(What::SentBy {
    script: script(),
    text: "Write the notes.".into(),
  }));
  arrives(&Waiting {
    number: 8,
    words: "Write the notes.".into(),
    pictures: Vec::new(),
    by: Begun {
      agent: "Codex".into(),
      account: "work".into(),
      model: None,
      effort: None,
    },
    goes: Goes::Now,
    was_for: None,
    is_missed: false,
    was_planned: false,
    command: None,
    script: Some(script()),
  });
  for what in [
    ForWindow::Fill("Look at the notes.".into()),
    ForWindow::OpenChat {
      project: r"C:\code\ferry-times".into(),
      text: String::new(),
      servers: [("GitHub".to_owned(), false)].into(),
    },
  ] {
    arrives(&News::FromScript {
      chat: 3,
      script: script(),
      what,
    });
  }
  let agent = json!({"agent": "Codex"});
  assert_eq!(serde_json::from_value::<Who>(agent).unwrap().script, None);
}
