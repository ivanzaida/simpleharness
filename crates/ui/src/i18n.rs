#![expect(clippy::disallowed_methods, reason = "everybody else comes through here")]

#[cfg(feature = "driven")]
pub mod check;
mod web;

use std::collections::BTreeSet;
use std::iter::once;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use lurq::app::App;
use lurq::app::ctx::Ctx;
use lurq::app::i18n::I18n;
use lurq::core::{Locale, PluralForm, PluralRule};
use serde_json::Value;
use simpleharness_link::told;

use crate::words::grouped;

pub const ENGLISH: &str = "en";
/// lurq begins with English to fall back on.
const NO_LANGUAGE: &str = "";
pub(crate) const COUNT: &str = "count";
const RUNNER: &str = "runner";

#[derive(Clone, Copy, Debug)]
pub struct Texts {
  pub language: &'static str,
  pub json_by_file: &'static [(&'static str, &'static str)],
}

#[macro_export]
macro_rules! texts {
  ($language:literal: $($file:literal),+ $(,)?) => {
    $crate::i18n::Texts {
      language: $language,
      json_by_file: &[$((
        $file,
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/i18n/", $language, "/", $file, ".json")),
      )),+],
    }
  };
}

pub const TEXTS: Texts = texts!(
  "en": "accounts", "agent_menu", "approval", "browser", "chat", "code", "command_menu", "common", "controls", "copy", "details",
  "dialog", "diff", "file_menu", "going_back", "helper_task", "keys", "marks", "menu", "message_box", "name_value", "notice", "output",
  "own_message", "page", "pane", "picture", "plan", "proposed_plan", "question", "reply", "rows", "search", "send_later", "sent",
  "servers", "settings_sidebar", "sidebar", "step", "time_list", "title_bar", "under_box", "under_message", "usage", "waiting",
  "window", "woken", "words", "worktree",
);

const OF_THE_RUNNER: Texts = Texts {
  language: ENGLISH,
  json_by_file: &[(RUNNER, told::ENGLISH)],
};

static KEYS_OF_THE_RUNNER: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
  let texts = read(RUNNER, told::ENGLISH).into_iter();
  texts.map(|(key, _)| key).collect()
});

/// What is wrong with a text ends the program from now on, as it has to in a test.
pub fn install(app: &App, more: &[Texts]) {
  for texts in [&TEXTS, &OF_THE_RUNNER].into_iter().chain(more) {
    add(app, texts);
  }
  app.i18n().set_fallback_locale(NO_LANGUAGE);
  speak(app, ENGLISH);
}

pub fn add(app: &App, texts: &Texts) {
  for (file, json) in texts.json_by_file {
    // Each language has a namespace of its own, for in one and the same lurq would not say which language a text is from.
    app
      .i18n()
      .add_resources(texts.language, texts.language, read(file, json));
  }
}

pub fn speak(app: &App, language: &str) {
  app.i18n().set_locale(language);
  let mut locale = Locale::for_tag(language);
  if web::is_in(app, language) {
    locale.web = web::words(&Words::of_app(app));
  }
  app.set_locale(locale);
}

static LOG: OnceLock<fn(&str)> = OnceLock::new();
static LOGGED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// The log is told of each fault once, and the first one that is given here stays.
pub fn fall_back_on_english(app: &App, log: fn(&str)) {
  let _ = LOG.set(log);
  app.i18n().set_fallback_locale(ENGLISH);
}

fn read(file: &str, json: &str) -> Vec<(String, String)> {
  let values = serde_json::from_str(json).unwrap_or_else(|error| panic!("`{file}.json` cannot be read: {error}"));
  let mut texts = Vec::new();
  gather(file.to_owned(), &values, &mut texts);
  texts
}

fn gather(key: String, value: &Value, texts: &mut Vec<(String, String)>) {
  match value {
    Value::String(text) => texts.push((key, text.clone())),
    Value::Object(values) => {
      for (name, value) in values {
        gather(format!("{key}.{name}"), value, texts);
      }
    }
    other => panic!("`{key}` is no text but {other}"),
  }
}

/// For renders and handlers. A memo or an effect must not read a text: when the language changes, lurq wakes it while it
/// still holds the lock that is needed for reading, and it waits for ever.
#[derive(Clone)]
pub struct Words {
  i18n: I18n,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
  Text(String),
  Place(String),
}

impl Words {
  pub fn of(ctx: &Ctx) -> Self {
    Self {
      i18n: ctx.i18n().clone(),
    }
  }

  pub fn of_app(app: &App) -> Self {
    Self {
      i18n: app.i18n().clone(),
    }
  }

  #[track_caller]
  pub fn t(&self, key: &str) -> Arc<str> {
    self.said(key, None, Vec::new())
  }

  #[track_caller]
  pub fn t_args<I, K, V>(&self, key: &str, args: I) -> Arc<str>
  where
    I: IntoIterator<Item = (K, V)>,
    K: AsRef<str>,
    V: ToString,
  {
    self.said(key, None, owned(args))
  }

  #[track_caller]
  pub fn t_count(&self, key: &str, many: usize) -> Arc<str> {
    self.said(key, Some(many), Vec::new())
  }

  #[track_caller]
  pub fn t_count_args<I, K, V>(&self, key: &str, many: usize, args: I) -> Arc<str>
  where
    I: IntoIterator<Item = (K, V)>,
    K: AsRef<str>,
    V: ToString,
  {
    self.said(key, Some(many), owned(args))
  }

  #[track_caller]
  pub fn t_parts(&self, key: &str) -> Vec<Part> {
    self.in_parts(key, None)
  }

  /// `count` is one of its places.
  pub fn t_count_parts(&self, key: &str, many: usize) -> Vec<Part> {
    self.in_parts(key, Some(many))
  }

  fn in_parts(&self, key: &str, many: Option<usize>) -> Vec<Part> {
    for language in self.languages() {
      if let Some(text) = self.find(&language, key, many) {
        return parts(&text);
      }
    }
    vec![Part::Text(key.to_owned())]
  }

  #[track_caller]
  pub fn number(&self, number: usize) -> String {
    grouped(number).replace(',', &self.t("words.thousands"))
  }

  #[track_caller]
  fn said(&self, key: &str, many: Option<usize>, mut values: Vec<(String, String)>) -> Arc<str> {
    if let Some(many) = many {
      values.push((COUNT.to_owned(), self.number(many)));
    }
    let mut nearly = None;
    for language in self.languages() {
      let Some(text) = self.find(&language, key, many) else {
        continue;
      };
      let parts = parts(&text);
      let said = filled(&parts, &values);
      let Some(fault) = fault(&parts, &values, many.is_some()) else {
        return said.into();
      };
      self.fails(format!("the text `{key}` in `{language}` {fault}"));
      nearly = Some(said);
    }
    nearly.unwrap_or_else(|| key.to_owned()).into()
  }

  fn languages(&self) -> impl Iterator<Item = String> + use<> {
    let spoken = self.i18n.locale();
    let english = (spoken != ENGLISH).then(|| ENGLISH.to_owned());
    once(spoken).chain(english)
  }

  #[track_caller]
  fn find(&self, language: &str, key: &str, many: Option<usize>) -> Option<Arc<str>> {
    let key = in_form(language, key, many);
    let text = self.i18n.t_ns(language, &key);
    // For what it does not have lurq gives the key back.
    if *text != *key {
      return Some(text);
    }
    self.fails(format!("there is no text `{key}` in `{language}`"));
    None
  }

  #[track_caller]
  pub(crate) fn of_the_runner(&self, key: &str, many: Option<usize>) -> Option<Arc<str>> {
    let key = format!("{RUNNER}.{key}");
    if !KEYS_OF_THE_RUNNER.contains(&in_form(ENGLISH, &key, many)) {
      return None;
    }
    self.languages().find_map(|language| self.find(&language, &key, many))
  }

  #[track_caller]
  fn fails(&self, why: String) {
    assert!(self.i18n.fallback_locale() == ENGLISH, "{why}");
    let is_new = LOGGED
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .insert(why.clone());
    if let (true, Some(log)) = (is_new, LOG.get()) {
      log(&why);
    }
  }
}

fn in_form(language: &str, key: &str, many: Option<usize>) -> String {
  match many {
    Some(many) => format!("{key}.{}", form(language, many as u64)),
    None => key.to_owned(),
  }
}

fn form(language: &str, many: u64) -> &'static str {
  match PluralRule::for_language(language).form(many) {
    PluralForm::One => "one",
    PluralForm::Two => "two",
    PluralForm::Few => "few",
    PluralForm::Many => "many",
    PluralForm::Other => "other",
  }
}

fn owned<K: AsRef<str>, V: ToString>(args: impl IntoIterator<Item = (K, V)>) -> Vec<(String, String)> {
  let args = args.into_iter();
  args
    .map(|(name, value)| (name.as_ref().to_owned(), value.to_string()))
    .collect()
}

pub(crate) fn parts(text: &str) -> Vec<Part> {
  let mut parts = Vec::new();
  let mut rest = text;
  while let Some((before, after)) = rest.split_once("{{")
    && let Some((name, after)) = after.split_once("}}")
  {
    if !before.is_empty() {
      parts.push(Part::Text(before.to_owned()));
    }
    parts.push(Part::Place(name.to_owned()));
    rest = after;
  }
  if !rest.is_empty() {
    parts.push(Part::Text(rest.to_owned()));
  }
  parts
}

fn value<'v>(values: &'v [(String, String)], name: &str) -> Option<&'v str> {
  let mut values = values.iter();
  values.find(|(known, _)| known == name).map(|(_, value)| value.as_str())
}

fn filled(parts: &[Part], values: &[(String, String)]) -> String {
  let parts = parts.iter().map(|part| match part {
    Part::Text(text) => text.as_str(),
    Part::Place(name) => value(values, name).unwrap_or_default(),
  });
  parts.collect()
}

/// A form can say its number in a word, "one file", and has no place for it then.
fn fault(parts: &[Part], values: &[(String, String)], has_forms: bool) -> Option<String> {
  let places: Vec<&str> = places(parts).collect();
  if let Some(name) = places.iter().find(|name| value(values, name).is_none()) {
    return Some(format!("gets no value for its place `{name}`"));
  }
  let needs_no_place = |name: &str| places.contains(&name) || has_forms && name == COUNT;
  let (name, _) = values.iter().find(|(name, _)| !needs_no_place(name))?;
  Some(format!("has no place `{name}`"))
}

fn places(parts: &[Part]) -> impl Iterator<Item = &str> {
  parts.iter().filter_map(|part| match part {
    Part::Place(name) => Some(name.as_str()),
    Part::Text(_) => None,
  })
}
