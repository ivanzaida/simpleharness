use std::collections::BTreeSet;
use std::sync::Arc;

use simpleharness_link::phone::{Became, Chat, Did, Does, With};
use simpleharness_ui::i18n::{Part, Words};
use simpleharness_ui::words::Ago;

use crate::around::Around;
use crate::computer::{Computer, Reached};

/// Which form of a step: one that goes on, or one that is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
  Goes,
  Went,
}

fn key(does: Does, form: Form, has_a_name: bool) -> &'static str {
  match (does, form) {
    (Does::Read, Form::Goes) => "steps.goes.read",
    (Does::Read, Form::Went) => "steps.went.read",
    (Does::List, Form::Goes) => "steps.goes.list",
    (Does::List, Form::Went) => "steps.went.list",
    (Does::Search, Form::Goes) => "steps.goes.search",
    (Does::Search, Form::Went) => "steps.went.search",
    (Does::Write, Form::Goes) => "steps.goes.write",
    (Does::Write, Form::Went) => "steps.went.write",
    (Does::Edit, Form::Goes) => "steps.goes.edit",
    (Does::Edit, Form::Went) => "steps.went.edit",
    (Does::Run, Form::Goes) => "steps.goes.run",
    (Does::Run, Form::Went) => "steps.went.run",
    (Does::SearchWeb, Form::Goes) => "steps.goes.search_web",
    (Does::SearchWeb, Form::Went) => "steps.went.search_web",
    (Does::OpenPage, Form::Goes) => "steps.goes.open_page",
    (Does::OpenPage, Form::Went) => "steps.went.open_page",
    (Does::Browse, Form::Goes) => "steps.goes.browse",
    (Does::Browse, Form::Went) => "steps.went.browse",
    (Does::UseComputer, Form::Goes) => "steps.goes.use_computer",
    (Does::UseComputer, Form::Went) => "steps.went.use_computer",
    (Does::Delegate, Form::Goes) if has_a_name => "steps.goes.delegate_to",
    (Does::Delegate, Form::Went) if has_a_name => "steps.went.delegate_to",
    (Does::Delegate, Form::Goes) => "steps.goes.delegate",
    (Does::Delegate, Form::Went) => "steps.went.delegate",
    (Does::Use, Form::Goes) => "steps.goes.use",
    (Does::Use, Form::Went) => "steps.went.use",
  }
}

/// As one line, for a list of chats or the head of steps.
pub fn step(words: &Words, did: &Did) -> Arc<str> {
  if let Some(described) = &did.described {
    return first_line(described).into();
  }
  let form = if did.became == Became::Runs {
    Form::Goes
  } else {
    Form::Went
  };
  let what = first_line(&did.what);
  words.t_args(key(did.does, form, !what.is_empty()), [("what", what)])
}

/// The parts of it, of which [`Part::Place`] is what it was done with.
pub fn parts(words: &Words, did: &Did) -> Vec<Part> {
  let form = if did.became == Became::Runs {
    Form::Goes
  } else {
    Form::Went
  };
  words.t_parts(key(did.does, form, !did.what.is_empty()))
}

fn first_line(text: &str) -> &str {
  text
    .lines()
    .find(|line| !line.trim().is_empty())
    .unwrap_or_default()
    .trim()
}

pub fn steps(words: &Words, all: &[Did]) -> Arc<str> {
  if let [only] = all {
    return step(words, only);
  }
  let different = |does: &[Does]| {
    let named = all.iter().filter(|did| does.contains(&did.does)).map(|did| &did.what);
    named.collect::<BTreeSet<_>>().len()
  };
  let every = |does: &[Does]| all.iter().filter(|did| does.contains(&did.does)).count();
  let counted = [
    (
      "steps.first.edited",
      "steps.then.edited",
      different(&[Does::Edit, Does::Write]),
    ),
    ("steps.first.ran", "steps.then.ran", every(&[Does::Run])),
    ("steps.first.read", "steps.then.read", different(&[Does::Read])),
    ("steps.first.listed", "steps.then.listed", different(&[Does::List])),
    (
      "steps.first.searched",
      "steps.then.searched",
      every(&[Does::Search, Does::SearchWeb]),
    ),
    (
      "steps.first.used",
      "steps.then.used",
      every(&[
        Does::OpenPage,
        Does::Browse,
        Does::UseComputer,
        Does::Delegate,
        Does::Use,
      ]),
    ),
  ];
  let counted = counted.into_iter().filter(|(.., many)| *many > 0);
  let said = counted.enumerate().map(|(number, (first, then, many))| {
    let key = if number == 0 { first } else { then };
    words.t_count(key, many)
  });
  let both = |before: Arc<str>, then: Arc<str>| words.t_args("steps.both", [("before", &*before), ("then", &*then)]);
  said.reduce(both).unwrap_or_default()
}

pub fn result(words: &Words, did: &Did) -> Option<Arc<str>> {
  match (did.became, did.exit) {
    (Became::Failed, Some(code)) => Some(words.t_args("steps.exit_code", [("code", code.to_string())])),
    (Became::Failed, None) => Some(words.t("steps.failed")),
    (Became::Denied, _) => Some(words.t("steps.denied")),
    (Became::Stopped, _) => Some(words.t("steps.stopped")),
    (Became::Runs | Became::Done | Became::Unknown, _) => None,
  }
}

pub fn ago(words: &Words, around: &Around, at: u64) -> Arc<str> {
  words.ago(Ago::of(at, around.clock.by_the_minute()))
}

/// Within a sentence, such as "at 9:25".
pub fn at(words: &Words, around: &Around, time: u64) -> Arc<str> {
  words.at(time, around.clock.by_the_minute(), &around.clock.zone())
}

pub fn effort(words: &Words, effort: Option<&str>) -> Arc<str> {
  match effort {
    Some(effort) => words.effort(effort),
    None => words.t("sheets.usual"),
  }
}

/// `model` is what the computer calls it, if one was chosen.
pub fn model_and_effort(words: &Words, model: Option<&str>, with: &With) -> Arc<str> {
  let model = model.map_or_else(|| words.t("sheets.usual_model"), Into::into);
  match &with.effort {
    Some(effort) => {
      let effort = words.effort(effort);
      words.t_args("sheets.model_and_effort", [("model", &*model), ("effort", &*effort)])
    }
    None => model,
  }
}

/// `None` as long as there is hope that it answers at once.
pub fn away(words: &Words, computer: &Computer) -> Option<Arc<str>> {
  let name = computer.name.get();
  match computer.reached.get() {
    Reached::Looking | Reached::There => None,
    Reached::Away { since: Some(since) } => {
      let clock = &computer.around.clock;
      let since = words.since_time(since, clock.by_the_minute(), &clock.zone());
      Some(words.t_args("talk.offline_since", [("computer", &*name), ("since", &*since)]))
    }
    Reached::Away { since: None } => Some(words.t_args("talk.offline", [("computer", &*name)])),
    Reached::Refused(why) => Some(words.told(&why)),
  }
}

/// The name of a chat, and what stands for it as long as nobody has said a word in it.
pub fn title(words: &Words, chat: &Chat) -> Arc<str> {
  match &*chat.title {
    "" => words.t("chats.new"),
    title => title.into(),
  }
}
