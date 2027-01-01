#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
  Said,
  SaidMeanwhile,
  SentBy,
  Woken,
  WokenMeanwhile,
  Checked,
  Begun,
  Session,
  Changed,
  Ended,
  Asked,
  Answered,
  Compacts,
  Compacted,
  GoesOnFrom,
  Runs,
  OfScript { run: u64, ends: bool },
  Helped(u32, Helped),
  Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Helped {
  Begun,
  Session,
  Woken,
  Read,
  Ended,
  Other,
}

impl Kind {
  /// To read each entry of a long chat as JSON takes seconds. Only numbers come before its `what`, so the first one is its
  /// own, whatever texts are in it.
  pub fn of(entry: &str) -> Self {
    let (_, what) = entry.split_once(r#""what":"#).unwrap_or_default();
    match name_and_rest(what) {
      ("said", _) => Self::Said,
      ("said_meanwhile", _) => Self::SaidMeanwhile,
      ("sent_by", _) => Self::SentBy,
      ("woken", _) => Self::Woken,
      ("woken_meanwhile", _) => Self::WokenMeanwhile,
      ("checked", _) => Self::Checked,
      ("begun", _) => Self::Begun,
      ("changed", _) => Self::Changed,
      ("ended", _) => Self::Ended,
      ("asked", _) => Self::Asked,
      ("answered", _) => Self::Answered,
      ("compacts", _) => Self::Compacts,
      ("compacted", _) => Self::Compacted,
      ("goes_on_from", _) => Self::GoesOnFrom,
      ("runs", _) => Self::Runs,
      ("of_script", news) => of_script(news).unwrap_or(Self::Other),
      ("step", step) if is_session(step) => Self::Session,
      ("helped", helped) => of_helper(helped).unwrap_or(Self::Other),
      _ => Self::Other,
    }
  }
}

pub(super) fn names_pictures(entry: &str) -> bool {
  entry.contains(r#""pictures":["#)
}

fn of_helper(helped: &str) -> Option<Kind> {
  let ("helper", rest) = name_and_rest(helped) else {
    return None;
  };
  let (number, what) = rest.split_once(r#","what":"#)?;
  let what = match name_and_rest(what) {
    ("begun", _) => Helped::Begun,
    ("woken", _) => Helped::Woken,
    ("read", _) => Helped::Read,
    ("ended", _) => Helped::Ended,
    ("step", step) if is_session(step) => Helped::Session,
    _ => Helped::Other,
  };
  Some(Kind::Helped(number.parse().ok()?, what))
}

fn of_script(news: &str) -> Option<Kind> {
  let ("run", rest) = name_and_rest(news) else {
    return None;
  };
  let (run, what) = rest.split_once(r#","what":"#)?;
  Some(Kind::OfScript {
    run: run.parse().ok()?,
    ends: name_and_rest(what).0 == "ended",
  })
}

fn is_session(step: &str) -> bool {
  name_and_rest(step).0 == "session"
}

pub(super) fn name_and_rest(json: &str) -> (&str, &str) {
  let inside = json.strip_prefix("{\"");
  inside.and_then(|inside| inside.split_once("\":")).unwrap_or_default()
}

#[cfg(test)]
mod tests {
  use serde_json::json;
  use simpleharness_link::chat::{Begun, Changed, Compacted, Entry, Picture, Reply, What};
  use simpleharness_link::commands::Whose;
  use simpleharness_link::goal::{By, Checked};
  use simpleharness_link::later::{OneOf, PlannedBy};
  use simpleharness_link::scripts::{Script, ScriptEnded, ScriptNews};
  use simpleharness_link::turn::{self, Ended, HelperNews, Step, ToolCall};

  use super::*;

  fn by() -> Begun {
    Begun {
      agent: "Codex".into(),
      account: "main".into(),
      model: None,
      effort: None,
    }
  }

  fn call_that_looks_like_all_others() -> Step {
    Step::ToolCall(ToolCall {
      id: "a".into(),
      tool: "write_file".into(),
      arguments: json!({"what": {"said": 1}, "step": {"session": "b"}, "helped": {"helper": 1, "what": {"begun": 2}}}),
    })
  }

  #[test]
  fn conversation_kind_of_an_entry_is_seen_without_reading_all_of_it() {
    let helped = |what| What::Helped(turn::Helped { helper: 12, what });
    let session = || Step::Session("a".into());
    let from = What::GoesOnFrom {
      chat: 1,
      title: "One".into(),
    };
    let (name, whose) = (String::from("tidy"), Whose::Above("what".into()));
    let sent_by = What::SentBy {
      script: Script {
        run: 12,
        name: name.clone(),
        whose: whose.clone(),
      },
      text: "Tidy up.".into(),
    };
    let runs = What::Runs {
      called: None,
      name,
      whose,
      file: "a".into(),
      text: "/tidy".into(),
    };
    let of_script = |what| What::OfScript { run: 12, what };
    let checked = Checked {
      condition: "All tests pass".into(),
      by: By::Model {
        name: "Haiku".into(),
        tokens: 1,
      },
      holds: true,
      said: "They do.".into(),
      took: 2,
    };
    let changed = Changed {
      call: "a".into(),
      files: Vec::new(),
    };
    let begun = HelperNews::Begun {
      by: by(),
      name: "tests".into(),
      task: "Test it.".into(),
      call: "a".into(),
      terms: Default::default(),
    };
    for (what, kind) in [
      (What::Said(r#"{"what":{"begun":1}}"#.into()), Kind::Said),
      (What::Woken(Vec::new()), Kind::Woken),
      (What::WokenMeanwhile(Vec::new()), Kind::WokenMeanwhile),
      (What::Checked(checked), Kind::Checked),
      (What::Begun(by()), Kind::Begun),
      (What::Step(session()), Kind::Session),
      (What::Step(call_that_looks_like_all_others()), Kind::Other),
      (What::Step(Step::Text(r#""session":"#.into())), Kind::Other),
      (What::Changed(changed), Kind::Changed),
      (What::Withdrawn { question: 3 }, Kind::Other),
      (
        What::Answered {
          question: 3,
          reply: Reply::Dropped,
        },
        Kind::Answered,
      ),
      (What::Ended(Ended::Done), Kind::Ended),
      (
        What::Compacts {
          by: by(),
          keep: "a".into(),
          alone: false,
        },
        Kind::Compacts,
      ),
      (What::Compacted(Compacted::Stopped), Kind::Compacted),
      (from, Kind::GoesOnFrom),
      (sent_by, Kind::SentBy),
      (runs, Kind::Runs),
      (
        of_script(ScriptNews::Shows(r#"{"ended":1}"#.into())),
        Kind::OfScript { run: 12, ends: false },
      ),
      (
        of_script(ScriptNews::Step(call_that_looks_like_all_others())),
        Kind::OfScript { run: 12, ends: false },
      ),
      (
        of_script(ScriptNews::Ended(ScriptEnded::Stopped)),
        Kind::OfScript { run: 12, ends: true },
      ),
      (helped(begun), Kind::Helped(12, Helped::Begun)),
      (helped(HelperNews::Step(session())), Kind::Helped(12, Helped::Session)),
      (helped(HelperNews::Woken(Vec::new())), Kind::Helped(12, Helped::Woken)),
      (
        helped(HelperNews::Step(call_that_looks_like_all_others())),
        Kind::Helped(12, Helped::Other),
      ),
      (
        helped(HelperNews::Ended(Ended::Stopped)),
        Kind::Helped(12, Helped::Ended),
      ),
    ] {
      let entry = Entry {
        thinking_since: None,
        number: 7,
        at: 8,
        what,
        pictures: vec![Picture {
          name: "a".into(),
          media_type: "image/png".into(),
        }],
        planned_by: Some(PlannedBy {
          agent: "Codex".into(),
          one_of: Some(OneOf { number: 3, all: 6 }),
        }),
        was_planned: true,
        command: None,
        device: None,
      };
      let entry = serde_json::to_string(&entry).unwrap();
      assert_eq!(Kind::of(&entry), kind, "{entry}");
      assert!(names_pictures(&entry));
    }
    assert_eq!(Kind::of("{}"), Kind::Other);
    assert!(!names_pictures(r#"{"what":{"said":"\"pictures\":["}}"#));
  }
}
