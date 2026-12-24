use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::{fs, io};

use serde_json::{Value as Json, json};
use simpleharness_link::messages::Refusal;
use simpleharness_link::told;
use simpleharness_link::told::{ENGLISH, Told, Value};
use simpleharness_link::turn::{Ended, Failure, FailureKind};

const FORMS: [&str; 5] = ["one", "two", "few", "many", "other"];
const NEEDED: [&str; 2] = ["one", "other"];

type Places = BTreeSet<String>;

enum Text<'t> {
  Whole(&'t str),
  Forms(BTreeMap<&'t str, &'t str>),
}

fn texts<'t>(within: &str, of: &'t Json, found: &mut BTreeMap<String, Text<'t>>) {
  let text = |text: &'t Json| {
    text
      .as_str()
      .unwrap_or_else(|| panic!("`{within}` has {text} for a text"))
  };
  match of {
    Json::Object(fields) if !fields.is_empty() && fields.keys().all(|name| FORMS.contains(&&**name)) => {
      let forms = fields.iter().map(|(form, of)| (form.as_str(), text(of))).collect();
      found.insert(within.to_owned(), Text::Forms(forms));
    }
    Json::Object(fields) => {
      for (name, of) in fields {
        let within = if within.is_empty() {
          name.clone()
        } else {
          format!("{within}.{name}")
        };
        texts(&within, of, found);
      }
    }
    of => drop(found.insert(within.to_owned(), Text::Whole(text(of)))),
  }
}

fn places(text: &str) -> Result<Places, String> {
  let mut places = Places::new();
  let mut others = String::new();
  let mut rest = text;
  while let Some((before, after)) = rest.split_once("{{")
    && let Some((name, after)) = after.split_once("}}")
  {
    others += before;
    places.insert(name.to_owned());
    rest = after;
  }
  others += rest;
  match others.contains(['{', '}']) {
    true => Err(format!("has a brace that belongs to no place: {text}")),
    false => Ok(places),
  }
}

impl Text<'_> {
  fn all(&self) -> Vec<&str> {
    match self {
      Self::Whole(text) => vec![text],
      Self::Forms(forms) => forms.values().copied().collect(),
    }
  }

  fn fault(&self, given: &Places) -> Option<String> {
    let has_forms = matches!(self, Self::Forms(_));
    match (has_forms, given.contains("count")) {
      (true, false) => return Some("needs a `count`".to_owned()),
      (false, true) => return Some("has no forms for a `count`".to_owned()),
      _ => {}
    }
    self.all().into_iter().find_map(|text| {
      let mut there = places(text).ok()?;
      // A form can say its number in a word.
      there.extend(has_forms.then(|| "count".to_owned()));
      (there != *given).then(|| format!("has places for {there:?} and gets {given:?}: {text}"))
    })
  }
}

struct Said {
  place: String,
  key: String,
  places: Places,
}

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
    let fault = match texts_of.get(key) {
      None => Some("is not there".to_owned()),
      Some(text) => text.fault(places),
    };
    faults.extend(fault.map(|fault| format!("{place}: `{key}` {fault}")));
  }
  for (key, text) in &texts_of {
    let mut fails = |what: String| faults.push(format!("`{key}` {what}"));
    if let Text::Forms(forms) = text
      && !forms.keys().eq(&NEEDED)
    {
      fails(format!("has the forms {:?} and needs {NEEDED:?}", forms.keys()));
    }
    let broken = text.all().into_iter().filter_map(|text| places(text).err());
    broken.for_each(&mut fails);
    if !said.iter().any(|said| said.key == *key) {
      fails("is said by nobody".to_owned());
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
      "spaced": "{{ one }}",
      "open": "{one}}",
      "counted": {"one": "a day in {{where}}", "other": "{{count}} days in {{where}}"},
      "lost": {"one": "a day", "other": "{{count}} days in {{where}}"},
      "idle": "Nobody says this.",
      "without": {"other": "{{count}} days"},
      "more": {"one": "a day", "few": "{{count}} days", "other": "{{count}} days"},
    }
  });
  let code = r#"
    told!("a.right", one, two = f(")", [1, 2]));
    // told!("a.idle");
    told!(
      "a.counted",
      count = 1, where
    );
    told!("a.right", one);
    told!("a.right", one, two, count);
    told!("a.counted", where);
    told!("a.lost", count, where);
    told!("a.spaced", one);
    told!("a.open");
    told!("a.without", count);
    told!("a.more", count);
    told!("a.gone");
  "#;
  assert_eq!(
    faults(&file, &said("code.rs", code)),
    [
      "code.rs:8: `a.right` has places for {\"one\", \"two\"} and gets {\"one\"}: {{one}} and {{two}}",
      "code.rs:9: `a.right` has no forms for a `count`",
      "code.rs:10: `a.counted` needs a `count`",
      "code.rs:11: `a.lost` has places for {\"count\"} and gets {\"count\", \"where\"}: a day",
      "code.rs:12: `a.spaced` has places for {\" one \"} and gets {\"one\"}: {{ one }}",
      "code.rs:16: `a.gone` is not there",
      "`a.idle` is said by nobody",
      "`a.more` has the forms [\"few\", \"one\", \"other\"] and needs [\"one\", \"other\"]",
      "`a.open` has a brace that belongs to no place: {one}}",
      "`a.without` has the forms [\"other\"] and needs [\"one\", \"other\"]",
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
  let Value::Text(said) = Value::from(&theirs) else {
    panic!("{theirs}")
  };
  assert!(theirs.to_string().starts_with(&said), "{said}");
  assert!(theirs.to_string().ends_with("(os error 5)"), "{theirs}");
}

#[test]
fn told_leaves_out_the_number_of_an_error() {
  for (whole, said) in [
    ("Access is denied. (os error 5)", "Access is denied"),
    (
      r#"No room. (os error 112) at path "C:.b""#,
      r#"No room at path "C:.b""#,
    ),
    ("It is not UTF-8.", "It is not UTF-8"),
    ("It is gone (os error", "It is gone (os error"),
  ] {
    assert_eq!(told::without_number(whole), said);
  }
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
