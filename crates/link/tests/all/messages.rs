use serde::Deserialize;
use serde_json::json;
use simpleharness_link::approval::Mode;
use simpleharness_link::changes::{Lines, Returning, Returns, Stays};
use simpleharness_link::chat::{Listed, Message, Now, What};
use simpleharness_link::messages::{Ask, Reply, Until, With};
use simpleharness_link::turn::{Image, Step, ToolAnswer};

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
  }
}

fn of_going_back() -> [Ask; 6] {
  let with = With {
    account: "work".into(),
    model: None,
    effort: None,
  };
  [
    Ask::SayInstead {
      chat: 3,
      of: 7,
      message: message(),
      with,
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
      left: files[4..].to_vec(),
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
    left: Vec::new(),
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
}
