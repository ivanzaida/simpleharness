use serde::Deserialize;
use serde_json::json;
use simpleharness_link::agent::{AccountUsage, Amount, Credits, ExtraUsage, Money, Quota, Said, Unsaid, UsedLimit};
use simpleharness_link::approval::Mode;
use simpleharness_link::changes::{Lines, Returning, Returns, Stays};
use simpleharness_link::chat::{Listed, Message, Now, Question, Reply as Answer, What};
use simpleharness_link::later::{Every, First, Times, When};
use simpleharness_link::messages::{Ask, News, Reply, TakenOut, Until, With};
use simpleharness_link::pages::{
  AllowedPage, Does, Happened, On, PageNow, PersonHas, Problem, Refused, Said as PageSaid, Shot, WhyNot, Within,
  loads_again,
};
use simpleharness_link::question::{AskedInPage, Who};
use simpleharness_link::server::Switches;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Failure, FailureKind, Image, Step, ToolAnswer};
use url::Url;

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
      thinking_since: Some(1234),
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
    written: 2,
    put_away: false,
    mode: Mode::Write,
    now: Now::Idle,
    ended: None,
    agent_at_work: None,
    last_agent: None,
    over_before: 0,
    still_open: Vec::new(),
    next_planned: None,
    agent_has_planned: false,
    servers: Default::default(),
    missed: None,
    worktree: None,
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

fn of_waiting() -> [Ask; 11] {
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
    Ask::LetGo { chat: 3, waiting: 8 },
    Ask::PutBack {
      chat: 3,
      waiting: 8,
      message: message(),
      with: with(),
      once: Some(5),
    },
    Ask::PutBackChanged {
      chat: 3,
      waiting: 8,
      message: message(),
      with: with(),
      once: Some(5),
    },
    Ask::SendNow { chat: 3, waiting: 8 },
    Ask::SendFirst { chat: 3 },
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
  let took_out = [Some(taken_out), Some(planned), None].map(Reply::TookOut);
  for reply in took_out.into_iter().chain([Reply::SentFirst(true), Reply::AgentHasIt]) {
    let sent = serde_json::to_string(&reply).unwrap();
    assert_eq!(serde_json::from_str::<Reply>(&sent).unwrap(), reply, "{sent}");
  }
  let without_a_place = json!({"say": {"chat": 3, "message": {"text": "Look."}, "with": {"account": "work"}}});
  let ask = serde_json::from_value::<Ask>(without_a_place).unwrap();
  assert!(
    matches!(
      ask,
      Ask::Say {
        place: None,
        thinking_since: None,
        ..
      }
    ),
    "{ask:?}"
  );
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

fn address(text: &str) -> Url {
  Url::parse(text).unwrap()
}

fn all_that_is_done_in_a_page() -> Vec<Does> {
  let (number, words) = (|| On::Number(12), || On::Text("Save".into()));
  vec![
    Does::Show(address("http://localhost:8080/import")),
    Does::List,
    Does::GoBack { within: None },
    Does::GoForward {
      within: Some(Within::new(15_000)),
    },
    Does::GoTo {
      address: "/settings".into(),
      within: None,
    },
    Does::Look { of: None },
    Does::Look { of: Some(number()) },
    Does::Click {
      on: words(),
      twice: true,
      within: None,
    },
    Does::Fill {
      on: number(),
      text: "Ada \u{202e}\n".into(),
      within: None,
    },
    Does::Press {
      on: None,
      keys: "Control+a".into(),
      within: None,
    },
    Does::Press {
      on: Some(number()),
      keys: "Enter".into(),
      within: None,
    },
    Does::Choose {
      on: number(),
      choice: "Blue".into(),
      within: Some(Within { left: 900, runs: true }),
    },
    Does::Scroll {
      right: 0.0,
      down: -600.5,
    },
    Does::WaitForText {
      text: "Saved".into(),
      is_there: false,
      within: 10_000,
    },
    Does::WaitForAddress {
      other_than: Some(address("http://localhost:8080/")),
      within: 10_000,
    },
    Does::WaitForAddress {
      other_than: None,
      within: 0,
    },
    Does::Picture(Shot::InSight),
    Does::Picture(Shot::Whole),
    Does::Picture(Shot::Only(words())),
    Does::Problems,
    Does::Ask("Please sign in.".into()),
    Does::Close,
  ]
}

#[test]
fn message_to_a_page_arrives_whole() {
  let page = AllowedPage {
    number: 3,
    site: "http://localhost:8080".into(),
  };
  let who = Who {
    agent: "Codex".into(),
    helper_of: Some("Claude Code".into()),
    helper: Some(1),
    script: None,
  };
  let mut all = vec![News::LeavePage(u64::MAX)];
  for does in all_that_is_done_in_a_page() {
    all.push(News::InPage {
      call: u64::MAX,
      chat: 7,
      who: who.clone(),
      turn: Some(12),
      page: (!matches!(does, Does::Show(_) | Does::List)).then(|| page.clone()),
      does,
    });
  }
  for news in all {
    let sent = serde_json::to_string(&news).unwrap();
    assert_eq!(serde_json::from_str::<News>(&sent).unwrap(), news, "{sent}");
  }
}

#[test]
fn message_from_a_page_arrives_whole() {
  let there = address("https://harbour-office.example/berths?month=1");
  let happened = |what| Happened {
    site: "https://harbour-office.example".into(),
    what,
  };
  let page = PageNow {
    number: 3,
    address: there.clone(),
    title: "Harbour office".into(),
    let_in: true,
    by_way_of: vec!["https://login.example".into()],
    problems: vec![Problem {
      number: 9,
      site: "https://harbour-office.example".into(),
      text: "Uncaught: TypeError: a is null".into(),
    }],
    happened: vec![
      happened(Refused::Dialog("Really?".into())),
      happened(Refused::File),
      happened(Refused::Window(there.clone())),
      happened(Refused::Download(there.clone())),
      happened(Refused::Program(address("mailto:a@b.example"))),
      happened(Refused::Site(Some("https://login.example".into()))),
    ],
  };
  let answers = [
    Ok(PageSaid::Pages(vec![page.clone(), page.clone()])),
    Ok(PageSaid::Done(page.clone())),
    Ok(PageSaid::Text {
      page: page.clone(),
      text: "[4] button \"Go on\"".into(),
    }),
    Ok(PageSaid::Picture {
      page,
      picture: Image {
        media_type: "image/jpeg".into(),
        bytes: [255, 216, 0].as_slice().into(),
      },
      is_cut: true,
    }),
    Ok(PageSaid::Closed),
    Err(WhyNot::NoPages),
    Err(WhyNot::Closed),
    Err(WhyNot::OnlyTheirs),
    Err(WhyNot::OnlyTheyClose),
    Err(WhyNot::Elsewhere {
      address: there,
      by_way_of: vec!["https://login.example".into()],
      left: Some(1_200),
    }),
    Err(WhyNot::Unclear),
    Err(WhyNot::TooLate),
    Err(WhyNot::Failed("There is no \"Save\".".into())),
  ];
  let mut asks: Vec<_> = answers
    .into_iter()
    .map(|answer| Ask::PageSays { call: u64::MAX, answer })
    .collect();
  let waits = [
    (false, None),
    (true, None),
    (true, Some(PersonHas::AnsweredThePage)),
    (true, Some(PersonHas::LeftThePage)),
  ];
  asks.extend(waits.map(|(for_person, until)| Ask::PageWaits {
    call: 1,
    for_person,
    until,
  }));
  for ask in asks {
    let sent = serde_json::to_string(&ask).unwrap();
    let heard: Ask = serde_json::from_str(&sent).unwrap();
    assert_eq!(format!("{heard:?}"), format!("{ask:?}"), "{sent}");
  }
}

#[test]
fn message_that_asks_the_person_in_a_page_and_its_answer_arrive_whole() {
  let asked = Question::InPage(AskedInPage {
    call: 5,
    site: "https://harbour-office.example".into(),
    words: "Please sign in.".into(),
  });
  let sent = serde_json::to_string(&asked).unwrap();
  assert_eq!(serde_json::from_str::<Question>(&sent).unwrap(), asked, "{sent}");
  for done in [true, false] {
    let sent = serde_json::to_value(Answer::InPage { done }).unwrap();
    assert_eq!(sent, json!({"in_page": {"done": done}}));
    assert_eq!(serde_json::from_value::<Answer>(sent).unwrap(), Answer::InPage { done });
  }
}

#[test]
fn message_that_begins_a_chat_says_only_what_was_switched_for_it() {
  let begin = |servers: Switches| Ask::Begin {
    project: "app".into(),
    mode: None,
    servers,
  };
  let old = json!({"begin": {"project": "app", "mode": null}});
  let new = json!({"begin": {"project": "app", "mode": null, "servers": {"GitHub": false}}});
  for (servers, sent) in [(Switches::new(), old), ([("GitHub".to_owned(), false)].into(), new)] {
    assert_eq!(serde_json::to_value(begin(servers.clone())).unwrap(), sent);
    match serde_json::from_value::<Ask>(sent).unwrap() {
      Ask::Begin { servers: arrived, .. } => assert_eq!(arrived, servers),
      other => panic!("{other:?}"),
    }
  }
}

#[test]
fn messages_know_which_keys_a_window_loads_a_page_again_by() {
  for keys in [
    "F5",
    "Shift+F5",
    "Control+Shift+F5",
    "ControlOrMeta+r",
    "Meta+Shift+r",
    "Shift+Control+R",
  ] {
    assert!(loads_again(keys), "{keys}");
  }
  for keys in [
    "r",
    "Shift+r",
    "Alt+r",
    "Control+Alt+r",
    "Control+Meta+r",
    "Alt+F5",
    "F6",
    "Control++",
  ] {
    assert!(!loads_again(keys), "{keys}");
  }
}

#[test]
fn messages_name_what_is_to_be_installed_and_bring_no_command() {
  let read = |text: &str| serde_json::from_str::<Ask>(text).ok();
  let codex = r#"{"install":{"program":"codex","is_update":false,"command":"rm -rf ~"}}"#;
  let Some(Ask::Install(install)) = read(codex) else {
    panic!("it names a program that is known");
  };
  assert!(!install.command().command.contains("rm -rf"));
  assert!(read(r#"{"install":{"program":"rm -rf ~","is_update":false}}"#).is_none());
}
