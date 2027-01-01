use serde_json::{Map, Value};

use super::answer::Failure;
use super::session::{Gave, Session};
use super::words::{Reader, Step, listed, refused, unknown};
use crate::hands::Trouble;

/// In the order in which a script gives them.
const WORDS: [(&str, &[Slot]); 13] = [
  ("apps", &[]),
  ("open", &[Slot::AnyOf(&["app"])]),
  ("window", &[Slot::AnyOf(&["title"])]),
  ("windows", &[]),
  ("look", &[Slot::Object(&["inside", "picture"])]),
  ("press", &[Slot::AnyOf(&["control"])]),
  ("set", &[Slot::AnyOf(&["control"]), Slot::AnyOf(&["value"])]),
  (
    "click",
    &[
      Slot::AnyOf(&["control", "point"]),
      Slot::Object(&["button", "times", "keys"]),
    ],
  ),
  ("type", &[Slot::AnyOf(&["text"])]),
  ("key", &[Slot::AnyOf(&["key"])]),
  (
    "scroll",
    &[
      Slot::AnyOf(&["control", "point"]),
      Slot::Object(&["down", "up", "left", "right"]),
    ],
  ),
  ("drag", &[Slot::AnyOf(&["from"]), Slot::AnyOf(&["to"])]),
  (
    "waitFor",
    &[Slot::Object(&["text", "control", "gone"]), Slot::AnyOf(&["seconds"])],
  ),
];

enum Slot {
  AnyOf(&'static [&'static str]),
  Object(&'static [&'static str]),
}

impl Slot {
  fn names(&self) -> &'static [&'static str] {
    match self {
      Self::AnyOf(names) | Self::Object(names) => names,
    }
  }
}

pub fn words() -> impl Iterator<Item = &'static str> {
  WORDS.iter().map(|(word, _)| *word)
}

enum Do {
  Apps,
  Open(String),
  Window(Option<String>),
  Windows,
  Step(Step),
}

pub fn run(session: &mut Session, actions: &[Value]) -> Option<Failure> {
  let sees = session.sees.is_some();
  let mut list = Vec::with_capacity(actions.len());
  // All of them first, so that nothing is left half done because of a word.
  for (at, action) in (1..).zip(actions) {
    match read(action, sees) {
      Ok(action) => list.push((at, action)),
      Err(why) => return Some(failure(at, &why)),
    }
  }
  let mut place = Place::default();
  for (at, action) in list {
    if let Err(why) = does(session, &mut place, at, action) {
      session.heed(&why);
      return Some(failure(at, &why));
    }
  }
  None
}

fn failure(at: u32, why: &Trouble) -> Failure {
  Failure {
    at: Some(at),
    refusal: why.refusal(),
    why: why.to_string(),
  }
}

fn read(action: &Value, sees: bool) -> Result<Do, Trouble> {
  let example = "{\"do\": \"press\", \"control\": 12}";
  let Some(action) = action.as_object() else {
    return Err(refused(format!("An action is an object, such as {example}.")));
  };
  let Some(word) = action.get("do").and_then(Value::as_str) else {
    return Err(refused(format!(
      "An action says in `do` what it does, such as {example}."
    )));
  };
  let Some((word, slots)) = WORDS.iter().find(|(known, _)| *known == word) else {
    return Err(unknown(word, &words().collect::<Vec<_>>()));
  };
  let given = arguments(word, slots, action, sees)?;
  let reader = Reader { word, sees };
  Ok(match *word {
    "apps" => Do::Apps,
    "windows" => Do::Windows,
    "open" => Do::Open(reader.name(&given, "`app` as the name of an app, a string")?),
    "window" if given.iter().all(Value::is_null) => Do::Window(None),
    "window" => Do::Window(Some(reader.name(&given, "`title` as a part of the title, a string")?)),
    _ => Do::Step(reader.step(&given)?),
  })
}

fn arguments(word: &str, slots: &[Slot], action: &Map<String, Value>, sees: bool) -> Result<Vec<Value>, Trouble> {
  let is_told = |name: &&str| sees || !["point", "picture"].contains(name);
  let names: Vec<_> = slots.iter().flat_map(Slot::names).copied().collect();
  let wrong = action.keys().find(|name| *name != "do" && !names.contains(&&***name));
  if let Some(wrong) = wrong {
    let names: Vec<_> = names.into_iter().filter(is_told).collect();
    let takes = match names.is_empty() {
      true => "It takes nothing more.".into(),
      false => format!("It takes {}.", listed(&names, "and")),
    };
    let wrong = &wrong[..wrong.floor_char_boundary(60)];
    return Err(refused(format!("`{word}` knows no `{wrong}`. {takes}")));
  }
  let mut given = Vec::with_capacity(slots.len());
  for slot in slots {
    let named = || slot.names().iter().filter_map(|name| Some((*name, action.get(*name)?)));
    given.push(match slot {
      Slot::Object(_) => Value::Object(named().map(|(name, value)| (name.to_owned(), value.clone())).collect()),
      Slot::AnyOf(names) => {
        if named().count() > 1 {
          return Err(refused(format!("`{word}` takes only one of {}.", listed(names, "and"))));
        }
        named().next().map_or(Value::Null, |(_, value)| value.clone())
      }
    });
  }
  Ok(given)
}

#[derive(Default)]
struct Place {
  app: Option<usize>,
  window: Option<usize>,
}

fn does(session: &mut Session, place: &mut Place, at: u32, action: Do) -> Result<(), Trouble> {
  let app = place.app.ok_or_else(|| {
    refused("No app is open in this call yet. Begin with {\"do\": \"open\", \"app\": \"Notepad\"}.".into())
  });
  match action {
    Do::Apps => {
      let names = session.running()?;
      session.shown.text(&names.join(", "));
    }
    Do::Open(name) => {
      let app = session.open(Some(at), &name)?;
      *place = Place {
        app: Some(app),
        window: Some(session.window(app, None)?),
      };
    }
    Do::Window(title) => place.window = Some(session.window(app?, title.as_deref())?),
    Do::Windows => {
      let windows = session.windows(app?)?;
      let titles = windows
        .into_iter()
        .map(|at| format!("{:?}", session.windows[at].window.title));
      let titles: Vec<_> = titles.collect();
      session.shown.text(&titles.join(", "));
    }
    Do::Step(step) => {
      app?;
      let window = place.window.expect("it comes with the app");
      if let Gave::Look { text, picture_in_shown } = session.does(Some(at), window, step)? {
        let handle = session.windows[window].window.handle;
        session
          .shown
          .show(Some(handle), session.past.len(), text, picture_in_shown);
      }
    }
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::hands::script::words::STEPS;

  #[test]
  fn hands_have_every_step_of_a_script_in_a_list_too() {
    assert!(STEPS.iter().all(|step| words().any(|word| word == *step)));
  }
}
