use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::{fs, io};

use serde_json::{Value as Json, json};
use simpleharness_link::messages::Refusal;
use simpleharness_link::told;
use simpleharness_link::told::{ENGLISH, Told, Value};
use simpleharness_link::turn::{Ended, Failure, FailureKind};

const FORMS: [&str; 4] = ["one", "few", "many", "other"];

type Places = BTreeSet<String>;

struct Text {
  places: Places,
  has_other: bool,
}

fn texts(within: &str, of: &Json, found: &mut BTreeMap<String, Text>) {
  let named = |place: &str| place.trim().to_owned();
  let places = |text: &Json| -> Vec<String> {
    let pieces = text.as_str().unwrap_or_default().split("{{").skip(1);
    pieces
      .map(|piece| named(piece.split_once("}}").map_or(piece, |(name, _)| name)))
      .collect()
  };
  let Some(fields) = of.as_object() else {
    let text = Text {
      places: places(of).into_iter().collect(),
      has_other: true,
    };
    found.insert(within.to_owned(), text);
    return;
  };
  if !fields.is_empty() && fields.keys().all(|name| FORMS.contains(&&**name)) {
    let text = Text {
      places: fields.values().flat_map(places).chain(["count".to_owned()]).collect(),
      has_other: fields.contains_key("other"),
    };
    found.insert(within.to_owned(), text);
    return;
  }
  for (name, of) in fields {
    let within = if within.is_empty() {
      name.clone()
    } else {
      format!("{within}.{name}")
    };
    texts(&within, of, found);
  }
}

struct Said {
  place: String,
  key: String,
  places: Places,
}

/// The rest of the text goes only as far as the bracket that closes the macro.
fn arguments(rest: &str) -> Vec<String> {
  let (mut found, mut depth, mut quoted, mut escaped) = (vec![String::new()], 0, false, false);
  for letter in rest.chars() {
    match letter {
      _ if quoted => quoted = letter != '"' || escaped,
      '"' => quoted = true,
      '(' | '[' | '{' => depth += 1,
      ')' if depth == 0 => break,
      ')' | ']' | '}' => depth -= 1,
      ',' if depth == 0 => {
        found.push(String::new());
        continue;
      }
      _ => {}
    }
    escaped = letter == '\\' && !escaped;
    found.last_mut().unwrap().push(letter);
  }
  found.retain(|argument| !argument.trim().is_empty());
  found
}

fn said(file: &str, code: &str) -> Vec<Said> {
  let is_code = |line: &&str| !line.trim_start().starts_with("//");
  let code: String = code
    .split('\n')
    .map(|line| if is_code(&line) { line } else { "" })
    .collect::<Vec<_>>()
    .join("\n");
  let begins = code.match_indices("told!(").map(|(at, begin)| (at, at + begin.len()));
  let said = begins.filter_map(|(at, begin)| {
    let mut arguments = arguments(&code[begin..]).into_iter();
    // The macro calls itself with something else than a key.
    let key = arguments
      .next()?
      .trim()
      .strip_prefix('"')?
      .strip_suffix('"')?
      .to_owned();
    let name = |argument: String| argument.split('=').next().unwrap_or_default().trim().to_owned();
    Some(Said {
      place: format!("{file}:{}", code[..at].matches('\n').count() + 1),
      key,
      places: arguments.map(name).collect(),
    })
  });
  said.collect()
}

fn faults(file: &Json, said: &[Said]) -> Vec<String> {
  let mut texts_of = BTreeMap::new();
  texts("", file, &mut texts_of);
  let mut faults = Vec::new();
  for Said { place, key, places } in said {
    match texts_of.get(key) {
      None => faults.push(format!("{place}: there is no text `{key}`")),
      Some(text) if text.places != *places => faults.push(format!(
        "{place}: `{key}` has places for {:?} and gets {places:?}",
        text.places
      )),
      Some(_) => {}
    }
  }
  for (key, text) in &texts_of {
    if !text.has_other {
      faults.push(format!("`{key}` has no form `other`"));
    }
    if !said.iter().any(|said| said.key == *key) {
      faults.push(format!("nobody says `{key}`"));
    }
  }
  faults
}

fn all_code(folder: &Path, code: &mut Vec<PathBuf>) {
  for entry in fs::read_dir(folder).unwrap() {
    let path = entry.unwrap().path();
    if path.is_dir() {
      all_code(&path, code);
    } else if path.extension().is_some_and(|ending| ending == "rs") {
      code.push(path);
    }
  }
}

#[test]
fn told_texts_are_those_that_the_code_says() {
  let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
  let mut code = Vec::new();
  for name in fs::read_dir(crates).unwrap() {
    all_code(&name.unwrap().path().join("src"), &mut code);
  }
  let mut all = Vec::new();
  for path in code {
    let name = path.strip_prefix(crates).unwrap().display().to_string();
    all.extend(said(&name, &fs::read_to_string(&path).unwrap()));
  }
  assert!(all.len() > 200, "only {} are found", all.len());
  let faults = faults(&serde_json::from_str(ENGLISH).unwrap(), &all);
  assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn told_text_that_is_missing_or_wrong_is_found() {
  let file = json!({
    "a": {
      "right": "{{one}} and {{two}}",
      "counted": {"one": "a day", "other": "{{count}} days"},
      "idle": "Nobody says this.",
      "without": {"one": "one", "few": "few"},
    }
  });
  let code = r#"
    told!("a.right", one, two = f(")", [1, 2]));
    // told!("a.idle");
    told!(
      "a.counted",
      count = 1
    );
    told!("a.right", one);
    told!("a.counted");
    told!("a.without", count);
    told!("a.gone");
  "#;
  assert_eq!(
    faults(&file, &said("code.rs", code)),
    [
      "code.rs:8: `a.right` has places for {\"one\", \"two\"} and gets {\"one\"}",
      "code.rs:9: `a.counted` has places for {\"count\"} and gets {}",
      "code.rs:11: there is no text `a.gone`",
      "nobody says `a.idle`",
      "`a.without` has no form `other`",
    ]
  );
}

#[test]
fn told_count_chooses_the_form() {
  let waited = |count: u64| told!("server.no_answer", count).sentence;
  assert_eq!(waited(1), "The server did not answer within 1 second.");
  assert_eq!(waited(0), "The server did not answer within 0 seconds.");
  assert_eq!(waited(20_000), "The server did not answer within 20000 seconds.");
  let one = told!("server.tools_with_a_locked_value", count = 1_usize);
  assert!(one.sentence.starts_with("One tool is left out:"), "{one}");
}

#[test]
fn told_value_is_no_text_with_places() {
  let told = told!(
    "account.has_that_name",
    agent = "{{name}}",
    name = "{{agent}} of ${HOME}"
  );
  assert_eq!(
    told.sentence,
    "{{name}} has an account `{{agent}} of ${HOME}` already. Take another name, to tell them apart."
  );
}

#[test]
fn told_text_within_another_begins_small_and_alone_it_is_whole() {
  let inner = told!("program.not_installed", program = "codex");
  let outer = told!("chat.not_begun", why = &inner);
  assert_eq!(
    outer.sentence,
    "The agent could not begin: codex is not installed, or not in the PATH."
  );
  assert_eq!(outer.clone().whole(), outer);
  assert_eq!(outer.values["why"], Value::Told(inner.clone()));
  let alone = inner.clone().whole();
  assert_eq!(alone.sentence, "Codex is not installed, or not in the PATH.");
  assert_eq!((alone.key, alone.values), (inner.key, inner.values));
}

#[test]
fn told_is_changed_in_every_place() {
  let inner = told!("codex.stays_on", feature = "key-1");
  let told = told!("server.and_says", what = inner, said = "It is key-1.");
  let hidden = told.each(&|text| text.replace("key-1", "<hidden>"));
  assert_eq!(hidden.sentence, "`<hidden>` does not turn off It says: It is <hidden>.");
  assert!(!format!("{hidden:?}").contains("key-1"), "{hidden:?}");
}

#[test]
fn told_goes_through_an_error_of_the_system() {
  let ours = told!("browser.no_page");
  let error = io::Error::other(ours.clone());
  assert_eq!(error.to_string(), ours.sentence);
  assert_eq!(Value::from(&error), Value::Told(ours));
  let theirs = io::Error::from_raw_os_error(5);
  assert_eq!(Value::from(&theirs), Value::Text(theirs.to_string()));
}

#[test]
fn told_comes_back_as_it_was_sent() {
  let why = told!("server.no_answer", count = 1234_u64);
  let failure = Failure {
    kind: FailureKind::AtLimit { until: Some(5) },
    told: told!("server.and_says", what = why, said = "1234"),
  };
  let sent = serde_json::to_string(&failure).unwrap();
  assert_eq!(serde_json::from_str::<Failure>(&sent).unwrap(), failure);
}

#[test]
fn told_before_there_were_keys_is_still_read() {
  let old = r#"{"failed":{"kind":{"at_limit":{"until":5}},"sentence":"Codex is at its limit."}}"#;
  let expected = Failure {
    kind: FailureKind::AtLimit { until: Some(5) },
    told: Told::said("Codex is at its limit."),
  };
  assert_eq!(serde_json::from_str::<Ended>(old).unwrap(), Ended::Failed(expected));
  let old = r#"{"kind":"other","sentence":"The window is gone."}"#;
  let expected = Refusal {
    kind: FailureKind::Other,
    told: Told::said("The window is gone."),
  };
  assert_eq!(serde_json::from_str::<Refusal>(old).unwrap(), expected);
}
