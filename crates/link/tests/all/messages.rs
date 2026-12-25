use serde::Deserialize;
use serde_json::json;
use simpleharness_link::agent::{AccountUsage, Amount, Credits, ExtraUsage, Money, Quota, Said, Unsaid, UsedLimit};
use simpleharness_link::approval::Mode;
use simpleharness_link::changes::{Lines, Returning, Returns, Stays};
use simpleharness_link::chat::{Listed, Message, Now, What};
use simpleharness_link::later::{Every, First, Times, When};
use simpleharness_link::messages::{Ask, News, Reply, TakenOut, Until, With};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Failure, FailureKind, Image, Step, ToolAnswer};

#[test]
fn message_with_an_image_is_text_and_arrives_whole() {
  let image = Image {
    media_type: "image/png".into(),
    bytes: [0, 159, 146, 150, 255].as_slice().into(),
  };
  let step = Step::ToolResult {
    id: "1".into(),
    answer: ToolAnswer {
      images: vec![image],
      ..ToolAnswer::ok("a picture")
    },
  };
  let sent = serde_json::to_value(&step).unwrap();
  let images = json!([{"media_type": "image/png", "bytes": "AJ+Slv8="}]);
  assert_eq!(sent["tool_result"]["answer"]["images"], images);
  assert_eq!(serde_json::from_value::<Step>(sent).unwrap(), step);
}

#[test]
fn message_without_newer_fields_is_still_read() {
  let old = json!({"tool_result": {"id": "1", "answer": {"text": "ok", "failed": false}}});
  let step = Step::ToolResult {
    id: "1".into(),
    answer: ToolAnswer::ok("ok"),
  };
  assert_eq!(serde_json::from_value::<Step>(old).unwrap(), step);
}

fn message() -> Message {
  Message {
    text: "Look.".into(),
    images: vec![Image {
      media_type: "image/png".into(),
      bytes: [0, 159].as_slice().into(),
    }],
    command: None,
  }
}

fn with() -> With {
  With {
    account: "work".into(),
    model: None,
    effort: None,
  }
}

fn of_going_back() -> [Ask; 8] {
  [
    Ask::TellNow {
      chat: 3,
      untold: 7,
      with: Some(with()),
    },
    Ask::TellNow {
      chat: 3,
      untold: 7,
      with: None,
    },
    Ask::SayInstead {
      chat: 3,
      of: 7,
      message: message(),
      with: with(),
    },
    Ask::GoBack { chat: 3, before: 7 },
    Ask::FilesOfGoingBack { chat: 3, before: 7 },
    Ask::GoBackWithFiles {
      chat: 3,
      before: 7,
      files: vec!["src/csv.rs".into()],
    },
    Ask::BeginFrom {
      chat: 3,
      until: Until::BeforeMessage(7),
    },
    Ask::BeginFrom {
      chat: 3,
      until: Until::ThroughReply(9),
    },
  ]
}

#[test]
fn message_of_going_back_and_its_answer_arrive_whole() {
  for ask in of_going_back() {
    let sent = serde_json::to_string(&ask).unwrap();
    let heard: Ask = serde_json::from_str(&sent).unwrap();
    assert_eq!(format!("{heard:?}"), format!("{ask:?}"), "{sent}");
  }
  let chat = Listed {
    id: 4,
    project: r"C:\code\app".into(),
    title: "Last CSV row missing 2".into(),
    begun: 1,
    changed: 2,
    put_away: false,
    mode: Mode::Write,
    now: Now::Idle,
    ended: None,
    next_planned: None,
    agent_has_planned: false,
    missed: None,
  };
  let lines = Some(Lines { added: 1, removed: 2 });
  let files = [
    Returns::AsItWas(lines),
    Returns::To {
      path: "csv.rs".into(),
      lines: None,
    },
    Returns::IsDeleted,
    Returns::ComesBack,
    Returns::Stays(Stays::NotKept),
  ];
  let files = files.map(|what| Returning {
    path: "src/csv.rs".into(),
    what,
  });
  for reply in [
    Reply::WentBack(message()),
    Reply::FilesOfGoingBack(files.to_vec()),
    Reply::WentBackWithFiles {
      message: message(),
      stay_after_all: files[4..].to_vec(),
    },
    Reply::BegunFrom {
      chat: chat.clone(),
      left_out: Some(message()),
    },
    Reply::BegunFrom { chat, left_out: None },
  ] {
    let sent = serde_json::to_string(&reply).unwrap();
    assert_eq!(serde_json::from_str::<Reply>(&sent).unwrap(), reply, "{sent}");
  }
}

/// Whoever has the version before this one closes the connection over a word that it does not know, and says why. What it
/// would only pass over must not come.
#[test]
fn message_of_going_back_is_not_taken_for_something_else_by_an_older_version() {
  #[derive(Deserialize)]
  #[serde(rename_all = "snake_case")]
  #[allow(dead_code)]
  enum Older {
    Say { chat: u64, message: Message, with: With },
    Said(String),
    Done,
    Begun(u64),
  }
  let read = |sent: serde_json::Value| serde_json::from_value::<Older>(sent);
  let known = json!({"say": {"chat": 3, "message": {"text": "Look."}, "with": {"account": "work"}, "newer": 1}});
  assert!(read(known).is_ok());
  for ask in of_going_back() {
    assert!(read(serde_json::to_value(&ask).unwrap()).is_err(), "{ask:?}");
  }
  let went_back = Reply::WentBackWithFiles {
    message: message(),
    stay_after_all: Vec::new(),
  };
  for reply in [
    Reply::WentBack(message()),
    Reply::FilesOfGoingBack(Vec::new()),
    went_back,
  ] {
    assert!(read(serde_json::to_value(&reply).unwrap()).is_err(), "{reply:?}");
  }
  let from = What::GoesOnFrom {
    chat: 3,
    title: "Look".into(),
  };
  assert!(read(serde_json::to_value(from).unwrap()).is_err());
  for ask in of_waiting() {
    assert!(read(serde_json::to_value(&ask).unwrap()).is_err(), "{ask:?}");
  }
  let meanwhile = What::SaidMeanwhile("Look.".into());
  assert!(read(serde_json::to_value(meanwhile).unwrap()).is_err());
}

fn of_waiting() -> [Ask; 8] {
  let when = |first, every| When { first, every };
  [
    Ask::Plan {
      chat: 3,
      message: message(),
      with: with(),
      when: when(First::At("2026-12-10T09:00".into()), Some(Every::Weekday)),
    },
    Ask::ChangePlanned {
      chat: 3,
      planned: 8,
      message: message(),
      with: with(),
      when: Some(when(First::InMinutes(60), Some(Every::Minutes(30)))),
    },
    Ask::ChangePlanned {
      chat: 3,
      planned: 8,
      message: message(),
      with: with(),
      when: None,
    },
    Ask::HoldPlanned { chat: 3, planned: 8 },
    Ask::LetGoPlanned { chat: 3, planned: 8 },
    Ask::TakeOut { chat: 3, waiting: 8 },
    Ask::PutBack {
      chat: 3,
      waiting: 8,
      message: message(),
      with: with(),
    },
    Ask::SendNow { chat: 3, waiting: 8 },
  ]
}

#[test]
fn message_that_waits_is_asked_for_and_comes_back_whole() {
  for ask in of_waiting() {
    let sent = serde_json::to_string(&ask).unwrap();
    let heard: Ask = serde_json::from_str(&sent).unwrap();
    assert_eq!(format!("{heard:?}"), format!("{ask:?}"), "{sent}");
  }
  let taken_out = TakenOut {
    message: message(),
    with: with(),
    times: None,
  };
  let planned = TakenOut {
    times: Some(Times {
      next: 1_797_000_000_000,
      every: None,
      clock: "18:30".into(),
      end: None,
    }),
    ..taken_out.clone()
  };
  for reply in [Some(taken_out), Some(planned), None].map(Reply::TookOut) {
    let sent = serde_json::to_string(&reply).unwrap();
    assert_eq!(serde_json::from_str::<Reply>(&sent).unwrap(), reply, "{sent}");
  }
  let without_a_place = json!({"say": {"chat": 3, "message": {"text": "Look."}, "with": {"account": "work"}}});
  let ask = serde_json::from_value::<Ask>(without_a_place).unwrap();
  assert!(matches!(ask, Ask::Say { place: None, .. }), "{ask:?}");
}

#[test]
fn message_of_usage_arrives_whole_and_counts_money_without_a_fraction() {
  let ask = Ask::Usage {
    account: "work".into(),
    again: true,
  };
  let sent = serde_json::to_value(&ask).unwrap();
  assert_eq!(sent, json!({"usage": {"account": "work", "again": true}}));
  assert!(matches!(serde_json::from_value(sent).unwrap(), Ask::Usage { account, again: true } if account == "work"));

  let quota = Quota {
    limits: vec![
      UsedLimit {
        length_in_minutes: Some(300),
        model: None,
        percent: 46,
        resets: Some(1_798_130_400_000),
      },
      UsedLimit {
        length_in_minutes: None,
        model: Some("Fable".into()),
        percent: 100,
        resets: None,
      },
    ],
    extra: Some(ExtraUsage {
      currency: "USD".into(),
      spent: Amount(3_200_000),
      of: None,
    }),
    money: vec![Money {
      currency: "CNY".into(),
      left: Amount(-4_200),
      paid_in: Some(Amount(0)),
      given: None,
    }],
    account_can_pay: true,
    credits: Some(Credits::Left(Amount(587_041_235))),
  };
  let failure = Failure {
    kind: FailureKind::SignedOut,
    told: Told::said("Claude Code is signed out."),
  };
  let all = vec![
    AccountUsage {
      account: "work".into(),
      said: Some(Said { at: 5, quota }),
      is_asked: true,
      unsaid: Some(Unsaid::Failed(failure)),
    },
    AccountUsage {
      account: "ollama".into(),
      unsaid: Some(Unsaid::Never),
      ..AccountUsage::default()
    },
  ];
  let sent = serde_json::to_value(News::Usage(all.clone())).unwrap();
  let said = &sent["usage"][0]["said"]["quota"];
  assert_eq!(said["money"][0]["left"], json!(-4200));
  assert_eq!(said["credits"], json!({"left": 587_041_235}));
  assert_eq!(sent["usage"][1]["unsaid"], "never");
  assert_eq!(serde_json::from_value::<News>(sent).unwrap(), News::Usage(all));
}

#[test]
fn message_of_usage_takes_what_is_missing_for_not_known() {
  let said = json!({"usage": [{"account": "work", "said": {"at": 5, "quota": {
    "limits": [{"percent": 7}], "extra": {"currency": "USD", "spent": 0}, "money": [{"currency": "USD", "left": 1}],
  }}}, {"account": "ollama"}]});
  let News::Usage(all) = serde_json::from_value(said).unwrap() else {
    panic!("it is something else")
  };
  let Said { quota, .. } = all[0].said.clone().unwrap();
  assert_eq!(
    (quota.limits[0].length_in_minutes, quota.limits[0].resets),
    (None, None)
  );
  assert_eq!(quota.extra.unwrap().of, None);
  assert_eq!((quota.money[0].paid_in, quota.credits), (None, None));
  assert!(!quota.account_can_pay);
  assert_eq!((&all[1].said, all[1].is_asked, &all[1].unsaid), (&None, false, &None));
}
