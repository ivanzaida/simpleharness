use std::fmt::Debug;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use simpleharness_link::approval::{Approval, FarReaching, Need, Part};
use simpleharness_link::chat::{Entry, What};
use simpleharness_link::settings::{Change, General};
use simpleharness_link::tools::{BUILT_IN, Became, OfProgram, Refusal, on};
use simpleharness_link::turn::ToolCall;

#[track_caller]
fn survives<T: Serialize + DeserializeOwned + PartialEq + Debug>(what: T) {
  let sent = serde_json::to_string(&what).unwrap();
  assert_eq!(serde_json::from_str::<T>(&sent).unwrap(), what, "{sent}");
}

fn app(far_reaching: Option<FarReaching>) -> Need {
  Need::App {
    name: "Parcel \"List\"".into(),
    maker: far_reaching.map(|_| "North Harbours Software".into()),
    file: r"C:\Tools\parcels\parcel-list.exe".into(),
    far_reaching,
    script: Part::Whole("const win = computer.open(\"Parcel List\").window();\nshow(win.look());".into()),
  }
}

#[test]
fn programs_a_question_about_one_survives_the_way_there_and_back() {
  let all = [
    None,
    Some(FarReaching::Browser),
    Some(FarReaching::Editor),
    Some(FarReaching::Explorer),
    Some(FarReaching::Settings),
  ];
  let mouse = Need::MouseAndKeyboard {
    script: Part::LeftOut { bytes: 20_000_000 },
  };
  let call = ToolCall {
    id: "call-7".into(),
    tool: "computer".into(),
    arguments: json!({"code": "computer.open(\"Parcel List\")", "description": "Marks a parcel as paid"}),
  };
  survives(Approval {
    call,
    needs: all.map(app).into_iter().chain([mouse]).collect(),
    changes: Vec::new(),
    offers: Vec::new(),
  });
}

#[test]
fn programs_what_became_of_one_survives_the_way_there_and_back() {
  for became in [
    Became::Used,
    Became::Denied,
    Became::NeverAllowed,
    Became::EndedBy(Refusal::User),
    Became::EndedBy(Refusal::Rule),
    Became::EndedBy(Refusal::MouseAndKeyboard),
  ] {
    for helper in [None, Some(2)] {
      survives(Entry {
        number: 7,
        at: 1_797_000_000_000,
        what: What::Program(OfProgram {
          call: "call-7".into(),
          helper,
          name: "Parcel List".into(),
          became,
        }),
        pictures: Vec::new(),
        planned_by: None,
        was_planned: false,
        command: None,
        thinking_since: None,
        device: None,
      });
    }
  }
}

#[test]
fn programs_are_switched_off_until_somebody_has_switched_them_on() {
  assert!(!General::default().programs);
  // As an older version has saved them.
  let older: General = serde_json::from_value(json!({"delegation": false})).unwrap();
  assert!(!older.programs);
  let on = General {
    programs: true,
    ..General::default()
  };
  survives(on);
  for on in [true, false] {
    let sent = serde_json::to_value(Change::Programs(on)).unwrap();
    assert_eq!(sent, json!({"programs": on}));
    let Change::Programs(heard) = serde_json::from_value::<Change>(sent).unwrap() else {
      panic!("it is another change");
    };
    assert_eq!(heard, on);
  }
}

#[test]
fn programs_count_as_a_tool_only_while_they_are_on() {
  let names = |programs| -> Vec<_> {
    let general = General {
      programs,
      ..General::default()
    };
    on(&general).map(|tool| tool.name).collect()
  };
  let all: Vec<_> = BUILT_IN.iter().map(|tool| tool.name).collect();
  assert_eq!(names(true), all);
  let without: Vec<_> = all.into_iter().filter(|name| *name != "computer").collect();
  assert_eq!(names(false), without);
}
