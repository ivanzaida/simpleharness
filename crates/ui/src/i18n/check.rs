mod lists;
mod source;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde_json::Value;

use self::lists::{LOOK_LIKE_TEXTS, OF_TASKS_NOT_YET_MERGED, STILL_WITH_TEXTS};
use self::source::{Found, Key};
use super::{COUNT, ENGLISH, Part, Texts, form, parts, places};

pub type Files = BTreeMap<String, String>;

#[derive(Default)]
pub struct Crate {
  pub name: String,
  pub texts_by_language: BTreeMap<String, Files>,
  pub english_of_others: Files,
  pub code_by_path: Files,
  pub code_of_others_by_path: Files,
}

impl Crate {
  #[track_caller]
  pub fn read(name: &str, built_in: &Texts) -> Self {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
      .parent()
      .expect("it lies in a folder");
    let languages = entries(&folder.join(name).join("i18n"));
    let of_language = |language: String| (language.clone(), jsons(folder, name, &language));
    let read = Self {
      name: name.to_owned(),
      texts_by_language: languages.map(of_language).collect(),
      english_of_others: match name {
        "ui" => Files::new(),
        _ => jsons(folder, "ui", ENGLISH),
      },
      code_by_path: code(folder, name),
      code_of_others_by_path: match name {
        "ui" => ["app", "handbook"]
          .into_iter()
          .flat_map(|name| code(folder, name))
          .collect(),
        _ => Files::new(),
      },
    };
    let there: BTreeSet<&str> = read.texts_by_language[built_in.language]
      .keys()
      .map(String::as_str)
      .collect();
    let built_in: BTreeSet<&str> = built_in.json_by_file.iter().map(|(file, _)| *file).collect();
    assert_eq!(
      built_in, there,
      "what is built into the program is not what lies in `i18n`"
    );
    read
  }

  pub fn faults(&self) -> Vec<String> {
    let nothing = Files::new();
    let english = self.texts_by_language.get(ENGLISH).unwrap_or(&nothing);
    let (own, borrowed) = (known(english), known(&self.english_of_others));
    let files: BTreeSet<&str> = english
      .keys()
      .chain(self.english_of_others.keys())
      .map(String::as_str)
      .collect();
    let mut faults = Vec::new();
    let mut used = BTreeSet::new();
    for (file, source) in &self.code_by_path {
      let found = Found::in_source(source, &files);
      for key in &found.keys {
        let fault = key.fault(own.get(key.key).or_else(|| borrowed.get(key.key)));
        faults.extend(fault.map(|fault| format!("{file}:{}: {fault}", key.line)));
      }
      used.extend(found.keys.iter().map(|key| key.key));
      faults.extend(in_the_code(file, &found.texts));
    }
    for source in self.code_of_others_by_path.values() {
      used.extend(Found::in_source(source, &files).keys.iter().map(|key| key.key));
    }
    // A word that several need is there before the first of them, or each would add it by itself.
    let can_wait = |key: &str| key.starts_with("common.");
    let unused = own.keys().filter(|key| !used.contains(key.as_str()) && !can_wait(key));
    faults.extend(unused.map(|key| format!("nobody uses the text `{key}`")));
    let twice = own.keys().filter(|key| borrowed.contains_key(*key));
    faults.extend(twice.map(|key| format!("`ui` has a text `{key}` as well")));
    for (language, texts) in &self.texts_by_language {
      faults.extend(in_language(language, &known(texts), &own));
    }
    let gone = STILL_WITH_TEXTS
      .iter()
      .filter(|file| file.starts_with(&format!("{}/", self.name)) && !self.code_by_path.contains_key(**file));
    faults.extend(gone.map(|file| no_longer(file)));
    faults
  }
}

fn entries(folder: &Path) -> impl Iterator<Item = String> + use<> {
  let entries = fs::read_dir(folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
  entries.map(|entry| {
    let name = entry.expect("a folder can be read to its end").file_name();
    name.into_string().expect("our files have names of letters")
  })
}

fn content(path: &Path) -> String {
  fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn jsons(folder: &Path, name: &str, language: &str) -> Files {
  let folder = folder.join(name).join("i18n").join(language);
  let files = entries(&folder).map(|file| {
    let content = content(&folder.join(&file));
    (file.trim_end_matches(".json").to_owned(), content)
  });
  files.collect()
}

fn code(folder: &Path, name: &str) -> Files {
  let mut code = Files::new();
  let mut folders = vec![format!("{name}/src")];
  while let Some(inside) = folders.pop() {
    for entry in entries(&folder.join(&inside)) {
      let name = format!("{inside}/{entry}");
      if is_for_tests(&name) {
        continue;
      }
      match name.ends_with(".rs") {
        true => drop(code.insert(name.clone(), content(&folder.join(&name)))),
        false => folders.push(name),
      }
    }
  }
  code
}

fn is_for_tests(name: &str) -> bool {
  ["ui/src/screen", "ui/src/i18n/check"].contains(&name.trim_end_matches(".rs"))
}

enum Text {
  Whole(String),
  Forms(BTreeMap<String, String>),
}

fn known(files: &Files) -> BTreeMap<String, Text> {
  let mut known = BTreeMap::new();
  for (file, json) in files {
    let texts = serde_json::from_str(json).unwrap_or_else(|error| panic!("`{file}.json` cannot be read: {error}"));
    gather(file.clone(), &texts, &mut known);
  }
  known
}

fn gather(key: String, value: &Value, known: &mut BTreeMap<String, Text>) {
  let text = |value: &Value| {
    let text = value.as_str();
    text
      .unwrap_or_else(|| panic!("`{key}` has {value} for a text"))
      .to_owned()
  };
  match value {
    Value::Object(values) if !values.is_empty() && values.keys().all(|name| is_form(name)) => {
      let forms = values.iter().map(|(form, value)| (form.clone(), text(value))).collect();
      known.insert(key, Text::Forms(forms));
    }
    Value::Object(values) => {
      for (name, value) in values {
        gather(format!("{key}.{name}"), value, known);
      }
    }
    value => {
      let text = text(value);
      known.insert(key, Text::Whole(text));
    }
  }
}

fn is_form(name: &str) -> bool {
  ["one", "two", "few", "many", "other"].contains(&name)
}

impl Key<'_> {
  fn fault(&self, text: Option<&Text>) -> Option<String> {
    let key = self.key;
    let fault = match (text, self.taken_by.as_deref()) {
      _ if key.contains('{') => format!("the key `{key}` is put together, so that nobody can tell what is used"),
      _ if self.is_in_a_memo => format!("the text `{key}` is read in a memo or an effect, which would wait for ever"),
      (None, _) => format!("there is no text `{key}`"),
      (Some(Text::Forms(_)), Some("t" | "t_args" | "t_parts")) => format!("the text `{key}` needs a number"),
      (Some(Text::Whole(_)), Some("t_count" | "t_count_args")) => format!("the text `{key}` has no forms for a number"),
      _ => return None,
    };
    Some(fault)
  }
}

fn no_longer(file: &str) -> String {
  format!("{file} has no text for a person any more and leaves the list `STILL_WITH_TEXTS`")
}

fn in_the_code(file: &str, texts: &[(usize, &str)]) -> Vec<String> {
  let for_nobody = LOOK_LIKE_TEXTS.iter().filter(|(other, _)| *other == file);
  let for_nobody: Vec<&str> = for_nobody.flat_map(|(_, texts)| *texts).copied().collect();
  let mut texts = texts.iter().filter(|(_, text)| !for_nobody.contains(text)).peekable();
  if STILL_WITH_TEXTS.contains(&file) {
    return match texts.peek() {
      Some(_) => Vec::new(),
      None => vec![no_longer(file)],
    };
  }
  let mut begun = OF_TASKS_NOT_YET_MERGED.iter().flat_map(|(_, files)| *files);
  if begun.any(|begun| is_or_is_in(file, begun)) {
    return Vec::new();
  }
  texts
    .map(|(line, text)| format!("{file}:{line}: “{text}” stands in the code and belongs into `i18n`"))
    .collect()
}

fn is_or_is_in(file: &str, listed: &str) -> bool {
  let rest = file.strip_prefix(listed);
  rest.is_some_and(|rest| ["", ".rs"].contains(&rest) || rest.starts_with('/'))
}

fn in_language(language: &str, texts: &BTreeMap<String, Text>, english: &BTreeMap<String, Text>) -> Vec<String> {
  let mut faults = Vec::new();
  let missing = english.keys().filter(|key| !texts.contains_key(*key));
  faults.extend(missing.map(|key| format!("there is no text `{key}` in `{language}`")));
  let needed: BTreeSet<&str> = (0..=200).map(|many| form(language, many)).collect();
  for (key, text) in texts {
    let mut fails = |what: String| faults.push(format!("the text `{key}` in `{language}` {what}"));
    let is_of_a_key = |char: char| char.is_ascii_lowercase() || char.is_ascii_digit() || "._".contains(char);
    if !key.chars().all(is_of_a_key) {
      fails("has a key that is not in small letters".to_owned());
    }
    let Some(in_english) = english.get(key) else {
      fails("is not there in English".to_owned());
      continue;
    };
    match (text, in_english) {
      (Text::Whole(_), Text::Whole(_)) => {}
      (Text::Forms(forms), Text::Forms(_)) => {
        let forms: BTreeSet<&str> = forms.keys().map(String::as_str).collect();
        if forms != needed {
          fails(format!("has the forms {forms:?} and needs {needed:?}"));
        }
      }
      _ => fails("has forms for a number in one language alone".to_owned()),
    }
    let expected = in_english.all().next().map(|text| in_english.places_but_count(text));
    for text in text.all() {
      let parts = parts(text);
      if parts
        .iter()
        .any(|part| matches!(part, Part::Text(text) if text.contains(['{', '}'])))
      {
        fails(format!("has a brace that belongs to no place: {text}"));
      }
      let there = in_english.places_but_count(text);
      if expected.as_ref().is_some_and(|expected| *expected != there) {
        fails(format!("has other places than the English one: {text}"));
      }
    }
  }
  faults
}

impl Text {
  fn all(&self) -> impl Iterator<Item = &str> {
    let (whole, forms) = match self {
      Self::Whole(text) => (Some(text), None),
      Self::Forms(forms) => (None, Some(forms.values())),
    };
    whole.into_iter().chain(forms.into_iter().flatten()).map(String::as_str)
  }

  /// A form can say its number in a word.
  fn places_but_count(&self, text: &str) -> BTreeSet<String> {
    let has_forms = matches!(self, Self::Forms(_));
    places(&parts(text))
      .filter(|name| !has_forms || *name != COUNT)
      .map(str::to_owned)
      .collect()
  }
}
