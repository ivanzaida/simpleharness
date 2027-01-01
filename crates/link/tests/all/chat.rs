use serde_json::{Value, json};
use simpleharness_link::approval::{Approval, Decision, Mode, Need, Offer};
use simpleharness_link::changes::{Edited, How, Lines};
use simpleharness_link::chat::{
  Begun, Changed, Compacted, Entry, Goes, Listed, Message, Next, Now, Outcome, Picture, Question, Reply, Waiting, What,
};
use simpleharness_link::commands::Command;
use simpleharness_link::later::{End, Every, OneOf, Planned, PlannedBy, Times};
use simpleharness_link::memory::{About, Background, Memory, SaidBefore, Written};
use simpleharness_link::messages::Refusal;
use simpleharness_link::question::{Choice, Picked, Who};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, Helped, HelperNews, Step, SumsUp, ToolCall, take_back};
use simpleharness_link::woken::{Held, OfTask, TaskEnd, Untold};

fn memory() -> Memory {
  Memory {
    said: vec![SaidBefore {
      number: 2,
      text: "Fix it.".into(),
      pictures: Vec::new(),
      command: Some(Command::Review),
    }],
    left_out: 3,
    plan: None,
    about: Some(About {
      number: 2,
      app_said: "Not yet.".into(),
      said_first: "It comes from `/ship`.".into(),
      text: "/plan Fix it.".into(),
      command: Some(Command::Plan),
      pictures: Vec::new(),
      before: vec![SaidBefore {
        number: 1,
        text: "Look at it.".into(),
        pictures: Vec::new(),
        command: None,
      }],
    }),
    still_to_tell: "The task has ended.".into(),
    goal: Some("The tests pass".into()),
    changed_files: vec!["src/new.rs".into()],
    background: vec![
      Background::Task {
        id: 3,
        command: "cargo run -- serve".into(),
      },
      Background::Helper {
        id: 1,
        name: "Tests".into(),
        agent: "Codex".into(),
      },
    ],
    written: Written {
      decided: "One queue.".into(),
      did_not_work: "Two queues.".into(),
      found_out: String::new(),
      stands: "The tests are left.".into(),
    },
    usage: None,
  }
}

fn of_task(ended: Option<TaskEnd>) -> OfTask {
  OfTask {
    task: 3,
    who: Who {
      agent: "Codex".into(),
      helper_of: Some("Claude Code".into()),
      helper: Some(1),
      script: None,
    },
    call: "call-7".into(),
    command: "cargo run -- serve".into(),
    description: Some("Serves the timetable".into()),
    begun: 1_797_000_000_000,
    ended,
    lines: vec!["Listening on http://localhost:8080".into()],
    more_lines: 2,
    printed: "test result: FAILED".into(),
  }
}

fn entry(what: What) -> Entry {
  Entry {
    thinking_since: None,
    number: 7,
    at: 1_797_000_000_000,
    what,
    pictures: Vec::new(),
    planned_by: None,
    was_planned: false,
    command: None,
    device: None,
  }
}

#[test]
fn chat_question_of_an_older_version_is_read() {
  let read = json!({"read": {"path": ".env", "outside": false}});
  let change = json!({"change": {"path": "a.txt", "outside": true}});
  let expected = [
    Need::Read {
      path: ".env".into(),
      outside: false,
      special: None,
    },
    Need::Change {
      path: "a.txt".into(),
      outside: true,
      special: None,
    },
  ];
  assert_eq!(
    [read, change].map(|need| serde_json::from_value::<Need>(need).unwrap()),
    expected
  );
}

#[test]
fn chat_entry_of_every_kind_is_read_as_it_was_saved() {
  let call = ToolCall {
    id: "1".into(),
    tool: "run_command".into(),
    arguments: json!({"command": "cargo test"}),
  };
  let need = Need::Command {
    command: "cargo test".into(),
    shell: "PowerShell".into(),
    folder: r"C:\code\app".into(),
    is_own_folder: true,
    background: false,
    secrets: vec!["GITHUB_TOKEN".into()],
  };
  let approval = Approval {
    call: call.clone(),
    needs: vec![need],
    changes: Vec::new(),
    offers: vec![Offer::Command("cargo test".into())],
  };
  let choice = Choice {
    question: "Which one?".into(),
    options: Vec::new(),
    several: false,
  };
  let who = Who {
    agent: "Codex".into(),
    helper_of: Some("Claude Code".into()),
    helper: Some(1),
    script: None,
  };
  let begun = Begun {
    agent: "Claude Code".into(),
    account: "work".into(),
    model: None,
    effort: Some("high".into()),
  };
  let helped = |what| What::Helped(Helped { helper: 1, what });
  let edited = Edited {
    path: "src/new.rs".into(),
    from: Some("src/old.rs".into()),
    how: How::Changed,
    lines: Some(Lines { added: 3, removed: 1 }),
    who: who.clone(),
  };
  let ended = |left_running| {
    Some(TaskEnd {
      code: -1,
      at: 1_797_000_252_000,
      left_running,
    })
  };
  let question = 3;
  let kinds = [
    What::Woken(vec![of_task(ended(false)).into(), of_task(ended(true)).into()]),
    What::WokenMeanwhile(vec![of_task(None).into()]),
    What::Said("Fix it.".into()),
    What::SaidMeanwhile("And test it.".into()),
    What::Begun(begun.clone()),
    What::Compacts {
      by: begun.clone(),
      keep: "the numbers".into(),
      alone: false,
    },
    What::Compacts {
      by: begun.clone(),
      keep: String::new(),
      alone: true,
    },
    What::Compacted(Compacted::Memory(Box::new(memory()))),
    What::Compacted(Compacted::Done {
      summary: "All is well.".into(),
    }),
    What::Compacted(Compacted::Failed(Failure {
      kind: FailureKind::AtLimit { until: Some(7) },
      told: Told::said("Codex is at its limit."),
    })),
    What::Compacted(Compacted::Stopped),
    What::Compacted(Compacted::Interrupted),
    What::Step(Step::Text("I look at it.".into())),
    What::Step(Step::TakenBack(13)),
    What::Step(Step::ToolCall(call)),
    What::Step(Step::Context(30_900)),
    What::Step(Step::Retry {
      attempt: 2,
      of: Some(11),
      at: 1_797_000_001_026,
    }),
    What::Step(Step::SumsUp(SumsUp::Begun)),
    What::Step(Step::SumsUp(SumsUp::Done)),
    helped(HelperNews::Step(Step::SumsUp(SumsUp::CameToNothing))),
    helped(HelperNews::Begun {
      by: begun,
      name: "tests".into(),
      task: "Test it.".into(),
      call: "1".into(),
      terms: Default::default(),
    }),
    helped(HelperNews::Step(Step::Session("a-b".into()))),
    helped(HelperNews::Step(Step::TakenBack(u64::MAX))),
    helped(HelperNews::Woken(vec![of_task(None)])),
    helped(HelperNews::Ended(Ended::Done)),
    What::Changed(Changed {
      call: "1".into(),
      files: vec![edited],
    }),
    What::Asked {
      who: who.clone(),
      question: Question::Approval(approval),
    },
    What::Asked {
      who,
      question: Question::Choices(vec![choice]),
    },
    What::Answered {
      question,
      reply: Reply::Decision(Decision::Allow { offer: Some(0) }),
    },
    What::Answered {
      question,
      reply: Reply::Picked(vec![Picked::default()]),
    },
    What::Answered {
      question,
      reply: Reply::Dropped,
    },
    What::Withdrawn { question },
    What::Ended(Ended::Interrupted),
    What::GoesOnFrom {
      chat: 3,
      title: "Last CSV row missing".into(),
    },
  ];
  for what in kinds {
    let entry = entry(what);
    let saved = serde_json::to_string(&entry).unwrap();
    assert_eq!(serde_json::from_str::<Entry>(&saved).unwrap(), entry, "{saved}");
  }
}

/// The form is in databases already, so it stays.
#[test]
fn chat_entry_keeps_its_form() {
  let mut said = entry(What::Said("Look.".into()));
  let saved = json!({"number": 7, "at": 1_797_000_000_000u64, "what": {"said": "Look."}});
  assert_eq!(serde_json::to_value(&said).unwrap(), saved);
  assert_eq!(serde_json::from_value::<Entry>(saved).unwrap(), said);

  said.pictures = vec![Picture {
    name: "ab12".into(),
    media_type: "image/png".into(),
  }];
  let saved = serde_json::to_value(&said).unwrap();
  assert_eq!(saved["pictures"], json!([{"name": "ab12", "media_type": "image/png"}]));
}

#[test]
fn chat_text_that_is_taken_back_goes_over_several_pieces() {
  let left = |bytes: u64| {
    let (mut texts, mut bytes) = (["One".to_owned(), "Zw\u{f6}".to_owned()], bytes);
    texts.iter_mut().rev().for_each(|text| take_back(text, &mut bytes));
    (texts.concat(), bytes)
  };
  let expected = [
    (0, "OneZw\u{f6}", 0),
    // Nobody sends half a letter. If somebody did, it would be gone whole.
    (1, "OneZw", 0),
    (2, "OneZw", 0),
    (4, "One", 0),
    (5, "On", 0),
    (7, "", 0),
    (u64::MAX, "", u64::MAX - 7),
  ];
  for (bytes, text, rest) in expected {
    assert_eq!(left(bytes), (text.to_owned(), rest), "{bytes}");
  }
}

#[test]
fn chat_news_arrive_as_they_were_sent() {
  let refusal = Refusal {
    kind: FailureKind::SignedOut,
    told: Told::said("Codex is signed out."),
  };
  let goes = [
    Goes::Now,
    Goes::AfterStep,
    Goes::Unread,
    Goes::AfterTurn("Claude Code".into()),
    Goes::NotSent(None),
    Goes::NotSent(Some(refusal)),
  ];
  let waiting = goes.into_iter().zip(8..).map(|(goes, number)| Waiting {
    number,
    words: "And test it.".into(),
    pictures: vec![Picture {
      name: "ab12".into(),
      media_type: "image/png".into(),
    }],
    by: Begun {
      agent: "Codex".into(),
      account: "work".into(),
      model: Some("gpt-6".into()),
      effort: None,
    },
    goes,
    was_for: (number == 9).then_some(1_797_000_000_000),
    is_missed: number == 9,
    was_planned: number == 9,
    command: None,
    script: None,
  });
  let held = [
    None,
    Some(Held::UntilAWord),
    Some(Held::Refused(Refusal {
      kind: FailureKind::AtLimit { until: Some(7) },
      told: Told::said("Codex is at its limit."),
    })),
    Some(Held::Enough(20)),
  ];
  let untold = held.into_iter().zip(20..).map(|(held, number)| Untold {
    number,
    of: of_task(None).into(),
    by: Begun {
      agent: "Codex".into(),
      account: "work".into(),
      model: None,
      effort: None,
    },
    held,
  });
  let entries = || vec![entry(What::SaidMeanwhile("Look.".into()))];
  let with_list = Next::Waiting {
    more: false,
    goal: None,
    suggestion: None,
    entered: Vec::new(),
    takes_messages: true,
    entries: entries(),
    waiting: waiting.collect(),
    untold: untold.collect(),
    planned: vec![planned()],
  };
  for next in [Next::Entries(entries()), Next::Back(7), with_list] {
    let sent = serde_json::to_string(&next).unwrap();
    assert_eq!(serde_json::from_str::<Next>(&sent).unwrap(), next, "{sent}");
  }
}

#[test]
fn chat_in_the_list_arrives_as_it_was_sent() {
  for (now, ended, names) in [
    (Now::Idle, Some(Outcome::Interrupted), json!(["idle", "interrupted"])),
    (Now::Working, None, json!(["working", null])),
    (Now::Waiting, Some(Outcome::Done), json!(["waiting", "done"])),
  ] {
    let listed = Listed {
      id: 3,
      project: r"C:\code\app".into(),
      title: "Fix it".into(),
      begun: 1,
      changed: 2,
      written: 2,
      put_away: false,
      mode: Mode::Autopilot,
      now,
      ended,
      agent_at_work: (now != Now::Idle).then(|| "Codex".into()),
      last_agent: ended.map(|_| "Codex".into()),
      over_before: 12,
      still_open: ended.map(|_| 8).into_iter().collect(),
      next_planned: Some(3),
      agent_has_planned: true,
      missed: ended.map(|_| 4),
      worktree: None,
      servers: [("GitHub".to_owned(), false)].into(),
    };
    let sent = serde_json::to_value(&listed).unwrap();
    assert_eq!(sent["mode"], json!("autopilot"));
    assert_eq!(json!([sent["now"], sent["ended"]]), names);
    assert_eq!(serde_json::from_value::<Listed>(sent.clone()).unwrap(), listed);
    let mut of_an_older_runner = sent;
    of_an_older_runner.as_object_mut().unwrap().remove("agent_at_work");
    let read: Listed = serde_json::from_value(of_an_older_runner).unwrap();
    assert_eq!((read.now, read.agent_at_work), (now, None));
  }
}

#[test]
fn chat_entry_that_an_agent_has_planned_says_whose_words_it_has() {
  let mut said = entry(What::Said("Look at the log.".into()));
  let sent = serde_json::to_value(&said).unwrap();
  assert_eq!((sent.get("planned_by"), sent.get("was_planned")), (None, None));
  assert_eq!(serde_json::from_value::<Entry>(sent).unwrap(), said);
  let by = |one_of| PlannedBy {
    agent: "Claude Code".into(),
    one_of,
  };
  let third = Some(OneOf { number: 3, all: 6 });
  let of_a_series = json!({"agent": "Claude Code", "one_of": {"number": 3, "all": 6}});
  for (one_of, written) in [(None, json!({"agent": "Claude Code"})), (third, of_a_series)] {
    (said.planned_by, said.was_planned) = (Some(by(one_of)), true);
    let sent = serde_json::to_value(&said).unwrap();
    assert_eq!(sent["planned_by"], written);
    assert_eq!(serde_json::from_value::<Entry>(sent).unwrap(), said);
  }

  let mut as_it_was_at_first = serde_json::to_value(&said).unwrap();
  as_it_was_at_first["planned_by"] = json!("Claude Code");
  said.planned_by = Some(by(None));
  assert_eq!(serde_json::from_value::<Entry>(as_it_was_at_first).unwrap(), said);
}

fn planned() -> Planned {
  Planned {
    number: 9,
    words: "Look at the log.".into(),
    pictures: Vec::new(),
    by: Begun {
      agent: "Codex".into(),
      account: "work".into(),
      model: None,
      effort: None,
    },
    times: Times {
      next: 1_797_000_000_000,
      every: Some(Every::Weekday),
      clock: "09:00".into(),
      end: Some(End {
        last: 1_797_600_000_000,
        times_left: 5,
      }),
    },
    planned_by: Some("Codex".into()),
    command: None,
  }
}

#[test]
fn chat_entry_with_newer_fields_is_read_and_one_of_a_newer_kind_is_not() {
  let read = |what: Value| serde_json::from_value::<Entry>(json!({"number": 7, "at": 1, "newer": 1, "what": what}));
  let begun = json!({"agent": "Codex", "account": "work", "model": null, "effort": null, "newer": [1]});
  assert!(read(json!({"begun": begun})).is_ok());
  assert!(read(json!({"dreamed": "of sheep"})).is_err());
  assert!(read(json!({"step": {"thought": "hm"}})).is_ok());
  assert!(read(json!({"step": {"dreamed": "hm"}})).is_err());
}

#[test]
fn chat_message_says_on_which_phone_it_was_written_and_needs_not() {
  let before = serde_json::from_value::<Message>(json!({"text": "Go on."})).unwrap();
  assert_eq!(before.device, None);
  let message = Message {
    device: Some("iPhone".into()),
    ..before
  };
  let sent = serde_json::to_value(&message).unwrap();
  assert_eq!(sent["device"], "iPhone");
  assert_eq!(serde_json::from_value::<Message>(sent).unwrap(), message);
}
