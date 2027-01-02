use serde_json::{Value, json};
use simpleharness_link::changes::Lines;
use simpleharness_link::chat::{Begun, Entry, Next, Question, Reply as Answer, What};
use simpleharness_link::helper::{Free, Left, OfHelper, Role, Stage, Stopper, Terms, WorktreeOfChat};
use simpleharness_link::messages::{Ask, Reply, With};
use simpleharness_link::question::{Choice, Who};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, Helped, HelperNews};
use simpleharness_link::woken::{Became, Held, OfTask, Untold};
use simpleharness_link::worktree::{Beginning, Busy, Look, Names, Stage as Made, Stand, Worktree};

const AT: u64 = 1_797_000_000_000;

fn by(agent: &str) -> Begun {
  Begun {
    agent: agent.into(),
    account: "work".into(),
    model: Some("large".into()),
    effort: None,
  }
}

fn names(count: u64, first: &[&str]) -> Names {
  Names {
    count,
    first: first.iter().map(|&name| name.into()).collect(),
  }
}

fn role() -> Role {
  Role {
    name: "reviewer".into(),
    file: r"E:\code\ferry-times\.claude\agents\reviewer.md".into(),
    only: Some(vec!["read_file".into(), "search".into()]),
    text: "You review what somebody else has built.".into(),
    without: vec!["run_command".into(), "mcp__github__*".into()],
    not_followed: vec!["model: opus".into()],
    not_here: vec!["disallowedTools: mcp__github".into()],
  }
}

fn terms() -> [Terms; 4] {
  let of_claude = Terms {
    works_for: Some(by("Claude Code")),
    ..Terms::default()
  };
  [
    Terms::default(),
    of_claude.clone(),
    Terms {
      in_background: true,
      worktree: Some(5),
      message: Some(7),
      ..of_claude.clone()
    },
    Terms {
      read_only: true,
      role: Some(role()),
      ..of_claude
    },
  ]
}

fn begun(terms: Terms) -> HelperNews {
  HelperNews::Begun {
    by: by("Codex"),
    name: "winter".into(),
    task: "Read the winter timetable.".into(),
    call: "call-7".into(),
    terms: terms.into(),
  }
}

fn ways_to_end() -> [Ended; 6] {
  let failed = |kind, said: &str| {
    Ended::Failed(Failure {
      kind,
      told: Told::said(said),
    })
  };
  [
    Ended::Done,
    Ended::Stopped,
    Ended::Interrupted,
    failed(FailureKind::AtLimit { until: Some(AT) }, "Codex is at its limit."),
    failed(FailureKind::AtLimit { until: None }, "Codex is at its limit."),
    failed(FailureKind::SignedOut, "Codex is signed out."),
  ]
}

fn of_helper(ended: Ended) -> OfHelper {
  let left = Left {
    worktree: 5,
    folder: r"E:\code\ferry-times\.simpleharness\worktrees\winter".into(),
    branch: Some("winter".into()),
    is_unknown: false,
    commits: names(2, &["0a1b2c3 Skip the second line", "4d5e6f7 Read times past midnight"]),
    unmerged: 2,
    lines: Some(Lines {
      added: 212,
      removed: 40,
    }),
    uncommitted: names(3, &["src/time.rs", "notes.md", "a \u{202e}b.txt"]),
  };
  OfHelper {
    account_name: None,
    agent_alias: None,
    accounts: Vec::new(),
    free: matches!(ended, Ended::Failed(_)).then(|| Free {
      accounts: vec!["Work".into()],
      is_cut_short: true,
    }),
    helper: 3,
    name: "winter".into(),
    by: by("Codex"),
    call: "call-7".into(),
    begun: AT,
    at: AT + 252_000,
    worked: None,
    stopped_by: (ended == Ended::Stopped).then_some(Stopper::EndOfTurn),
    ended,
    left: Some(left.into()),
    changed: names(1, &["src/time.rs"]),
    may_have_changed_more: true,
    said: "It reads them.".into(),
  }
}

fn of_task() -> OfTask {
  OfTask {
    task: 3,
    who: Who {
      agent: "Codex".into(),
      helper_of: Some("Claude Code".into()),
      helper: Some(3),
      script: None,
    },
    call: "call-8".into(),
    command: "cargo test".into(),
    description: None,
    begun: AT,
    ended: None,
    lines: vec!["ok".into()],
    more_lines: 0,
    printed: String::new(),
  }
}

fn entry(what: What) -> Entry {
  Entry {
    thinking_since: None,
    number: 7,
    at: AT,
    what,
    pictures: Vec::new(),
    planned_by: None,
    was_planned: false,
    command: None,
    device: None,
  }
}

fn arrives(entry: &Entry) {
  let sent = serde_json::to_string(entry).unwrap();
  assert_eq!(&serde_json::from_str::<Entry>(&sent).unwrap(), entry, "{sent}");
}

#[test]
fn helper_and_what_becomes_of_it_arrive_whole() {
  let stages = [Stage::WaitsForPlace, Stage::MakesWorktree, Stage::Works];
  let stoppers = [Stopper::Agent, Stopper::EndOfTurn];
  let news = terms().map(begun).into_iter();
  let news = news.chain(stages.map(HelperNews::Stage));
  let news = news.chain(stoppers.map(HelperNews::StoppedBy));
  for what in news.chain(ways_to_end().map(HelperNews::Ended)) {
    arrives(&entry(What::Helped(Helped { helper: 3, what })));
  }
}

#[test]
fn helper_that_is_done_is_told_beside_tasks() {
  let ends = ways_to_end().map(|ended| Became::from(of_helper(ended)));
  let bare = OfHelper {
    left: None,
    changed: Names::default(),
    may_have_changed_more: false,
    said: String::new(),
    ..of_helper(Ended::Done)
  };
  let all: Vec<Became> = ends.into_iter().chain([bare.into(), of_task().into()]).collect();
  for what in [What::Woken(all.clone()), What::WokenMeanwhile(all.clone())] {
    arrives(&entry(what));
  }
  let untold = all.into_iter().zip(20..).map(|(of, number)| Untold {
    number,
    held: (number % 2 == 0).then_some(Held::UntilAWord),
    by: by("Claude Code"),
    of,
  });
  let next = Next::Waiting {
    more: false,
    goal: None,
    suggestion: None,
    entered: Vec::new(),
    takes_messages: false,
    entries: Vec::new(),
    waiting: Vec::new(),
    untold: untold.collect(),
    planned: Vec::new(),
  };
  let sent = serde_json::to_string(&next).unwrap();
  assert_eq!(serde_json::from_str::<Next>(&sent).unwrap(), next, "{sent}");
}

#[test]
fn helper_and_task_of_an_older_version_are_read() {
  let older: HelperNews = serde_json::from_value(json!({
    "begun": {"by": by("Codex"), "name": "winter", "task": "Read the winter timetable.", "call": "call-7"},
  }))
  .unwrap();
  assert_eq!(older, begun(Terms::default()));
  let task = serde_json::to_value(of_task()).unwrap();
  assert_eq!(task.get("description"), None);
  let woken: What = serde_json::from_value(json!({"woken": [task]})).unwrap();
  assert_eq!(woken, What::Woken(vec![of_task().into()]));
}

#[test]
fn helpers_ask_beside_each_other_and_each_by_its_number() {
  for helper in [None, Some(1), Some(7)] {
    let who = Who {
      agent: "DeepSeek".into(),
      helper_of: helper.map(|_| "Claude Code".into()),
      helper,
      script: None,
    };
    let choice = Choice {
      question: "Which one?".into(),
      options: Vec::new(),
      several: false,
    };
    let question = Question::Choices(vec![choice]);
    arrives(&entry(What::Asked { who, question }));
  }
  arrives(&entry(What::Answered {
    question: 7,
    reply: Answer::Dropped,
  }));
}

fn look(busy: Option<Busy>, stand: Stand) -> Look {
  let worktree = Worktree {
    id: 5,
    stage: Made::Made,
    folder: r"E:\code\ferry-times\.simpleharness\worktrees\winter".into(),
    branch: "winter".into(),
    from: Beginning {
      branch: Some("main".into()),
      commit: "0a1b2c3d4e5f60718293a4b5c6d7e8f901234567".into(),
    },
  };
  Look {
    worktree,
    stand,
    chats: vec![3],
    busy,
  }
}

#[test]
fn helper_goes_on_and_its_worktree_goes_with_the_chat() {
  let with = With {
    account: "personal".into(),
    model: None,
    effort: None,
  };
  let go_on = |with| Ask::GoOnHelper {
    chat: 3,
    helper: 7,
    with,
  };
  let stop = Ask::StopHelper { chat: 3, helper: 7 };
  for ask in [go_on(None), go_on(Some(with)), stop, Ask::WorktreesOfChat(3)] {
    let sent = serde_json::to_string(&ask).unwrap();
    let heard: Ask = serde_json::from_str(&sent).unwrap();
    assert_eq!(format!("{heard:?}"), format!("{ask:?}"), "{sent}");
  }
  let all = [
    (None, false, look(None, Stand::NotMade)),
    (None, true, look(None, Stand::NotMade)),
    (
      Some(3),
      false,
      look(Some(Busy::Working), Stand::There(Default::default())),
    ),
    (Some(4), false, look(None, Stand::Gone)),
  ];
  let all = all.map(|(helper, made_by_chat, look)| WorktreeOfChat {
    helper,
    name_of_helper: helper.map(|helper| format!("winter {helper}")),
    made_by_chat,
    look,
  });
  for reply in [Reply::WorktreesOfChat(all.into()), Reply::WorktreesOfChat(Vec::new())] {
    let sent = serde_json::to_string(&reply).unwrap();
    assert_eq!(serde_json::from_str::<Reply>(&sent).unwrap(), reply, "{sent}");
  }
}

/// A sentence would be in English only, and a window has its own words.
#[test]
fn helper_is_told_of_in_names_and_numbers() {
  let stage = serde_json::to_value(HelperNews::Stage(Stage::WaitsForPlace)).unwrap();
  assert_eq!(stage, json!({"stage": "waits_for_place"}));
  let stopped = serde_json::to_value(HelperNews::StoppedBy(Stopper::EndOfTurn)).unwrap();
  assert_eq!(stopped, json!({"stopped_by": "end_of_turn"}));
  let begun: Value = serde_json::to_value(begun(terms()[3].clone())).unwrap();
  assert_eq!(begun["begun"]["terms"]["read_only"], json!(true));
  assert_eq!(begun["begun"]["terms"]["role"]["not_followed"], json!(["model: opus"]));
}
