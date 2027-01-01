use std::fmt::Debug;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use simpleharness_link::approval::{Approval, Mode, Need, Offer};
use simpleharness_link::chat::{Begun, Question, Reply, What};
use simpleharness_link::helper::Stage;
use simpleharness_link::mail::{AskedToGoOn, FileNow, HeldFile, Mail, NotRead, OfFile, Party, SuggestedChat};
use simpleharness_link::messages::{Ask, News};
use simpleharness_link::question::Who;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Helped, HelperNews, ToolCall};
use simpleharness_link::woken::Became;

const AT: u64 = 1_797_000_000_000;

fn arrives<T: Serialize + DeserializeOwned + PartialEq + Debug>(what: T) {
  let sent = serde_json::to_string(&what).unwrap();
  assert_eq!(serde_json::from_str::<T>(&sent).unwrap(), what, "{sent}");
}

fn mail(from: Party, to: Party) -> Mail {
  Mail {
    from,
    to,
    written_by: "call-7".into(),
    at: AT,
    text: "Which year is it for?".into(),
    waits: false,
    is_task: false,
    entry: None,
    unread: None,
  }
}

fn chat() -> Party {
  Party::Chat {
    chat: 3,
    title: "Winter timetable parser".into(),
    agent: "Codex".into(),
  }
}

fn agent() -> Party {
  Party::Agent("Claude Code".into())
}

fn helper() -> Party {
  Party::Helper {
    helper: 2,
    name: "docs".into(),
  }
}

#[test]
fn mail_between_agents_arrives_whole() {
  let question = Mail {
    waits: true,
    ..mail(helper(), agent())
  };
  let brief = Mail {
    is_task: true,
    ..mail(chat(), agent())
  };
  let unread = Mail {
    entry: Some(7),
    unread: Some(Told::said("The chat was deleted.")),
    ..mail(agent(), chat())
  };
  let to_helper = mail(agent(), helper());
  let all = [question, brief, unread, to_helper.clone()].map(Became::from);
  let files = [FileNow::Free, FileNow::Released].map(|now| {
    Became::from(OfFile {
      file: "src/import/csv.rs".into(),
      at: AT,
      now,
    })
  });
  let all: Vec<_> = all.into_iter().chain(files).collect();
  assert!(all.iter().all(|of| of.begun() == AT));
  arrives(What::Woken(all.clone()));
  arrives(What::WokenMeanwhile(all));
  for what in [
    HelperNews::Read(vec![to_helper]),
    HelperNews::Stage(Stage::WaitsForAgent),
  ] {
    arrives(What::Helped(Helped { helper: 2, what }));
  }
}

#[test]
fn mail_without_newer_fields_is_still_read() {
  let older = json!({
    "from": {"chat": {"chat": 3, "title": "Winter timetable parser"}},
    "to": {"agent": "Claude Code"},
    "written_by": "call-7",
    "at": AT,
    "text": "Which year is it for?",
  });
  let from = Party::Chat {
    chat: 3,
    title: "Winter timetable parser".into(),
    agent: String::new(),
  };
  assert_eq!(serde_json::from_value::<Mail>(older).unwrap(), mail(from, agent()));
}

#[test]
fn mail_that_needs_the_person_arrives_with_its_answers() {
  let need = |may_do_more| Need::Message {
    to: 3,
    title: "Winter timetable parser".into(),
    text: "Is the feed done?".into(),
    may_do_more,
  };
  let call = ToolCall {
    id: "call-7".into(),
    tool: "send_message".into(),
    arguments: json!({"chat": 3, "message": "Is the feed done?"}),
  };
  let approval = Approval {
    call,
    needs: vec![need(None), need(Some(Mode::Autopilot))],
    changes: Vec::new(),
    offers: vec![Offer::WithItsAnswer, Offer::AllBetween],
  };
  let goes_on = AskedToGoOn {
    with: 3,
    title: "Winter timetable parser".into(),
    messages: 10,
    is_asked_here: true,
  };
  let suggested = SuggestedChat {
    name: "Read HEIC dates".into(),
    brief: "Read the dates of HEIC photos.".into(),
    by: Begun {
      agent: "Claude Code".into(),
      account: "work".into(),
      model: None,
      effort: None,
    },
    mode: Mode::Write,
  };
  for question in [
    Question::Approval(approval),
    Question::GoesOn(goes_on),
    Question::NewChat(suggested),
  ] {
    let who = Who {
      agent: "Claude Code".into(),
      helper_of: None,
      helper: None,
      script: None,
    };
    arrives(What::Asked { who, question });
  }
  for reply in [
    Reply::GoesOn(true),
    Reply::GoesOn(false),
    Reply::NewChat(None),
    Reply::NewChat(Some(9)),
  ] {
    arrives(What::Answered { question: 7, reply });
  }
}

#[test]
fn mail_and_held_files_are_asked_for_and_told_of() {
  let held = HeldFile {
    id: 4,
    project: "ferry-times".into(),
    path: "src/import/csv.rs".into(),
    chat: 3,
    since: AT,
    why: "New rows for the winter timetable".into(),
    refused: vec![5, 6],
  };
  let mut older: Value = serde_json::to_value(&held).unwrap();
  older.as_object_mut().unwrap().remove("refused");
  let nobody_refused = HeldFile {
    refused: Vec::new(),
    ..held.clone()
  };
  assert_eq!(serde_json::from_value::<HeldFile>(older).unwrap(), nobody_refused);
  let news = News::Held(vec![held, nobody_refused]);
  let sent = serde_json::to_string(&news).unwrap();
  let heard: News = serde_json::from_str(&sent).unwrap();
  assert_eq!(format!("{heard:?}"), format!("{news:?}"));
  let news = News::NotRead(vec![NotRead {
    from: 3,
    to: 5,
    written_by: "s1".into(),
    at: AT,
  }]);
  let sent = serde_json::to_string(&news).unwrap();
  let heard: News = serde_json::from_str(&sent).unwrap();
  assert_eq!(format!("{heard:?}"), format!("{news:?}"));
  for ask in [Ask::ReleaseFile(4), Ask::RemoveMail { chat: 3, untold: 20 }] {
    let sent = serde_json::to_string(&ask).unwrap();
    let heard: Ask = serde_json::from_str(&sent).unwrap();
    assert_eq!(format!("{heard:?}"), format!("{ask:?}"), "{sent}");
  }
}
