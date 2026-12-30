use std::collections::{BTreeMap, BTreeSet};
use std::num::IntErrorKind;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::ctx::FocusHandle;
use lurq::core::{ElementRef, Signal};
use simpleharness_link::server::{self, Client, Field, Server, ServerPlace, has_mark};
use simpleharness_link::settings::{ServerForm, Settings, Typed};
use simpleharness_link::told::Told;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::name_value::{Pair, Value};
use simpleharness_ui::signals::set;
use simpleharness_ui::words::grouped;
use url::{ParseError, Url};

use crate::command_line::{taken_apart, written};
use crate::settings::server_form::pairs::{Locked, One, Pairs};

const OURS: &str = "harness";
const SECRET: &str = "client-secret";
const TIME: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
  OnTheWeb,
  Here,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
  Name,
  Address,
  Command,
  Folder,
  NameOf(Arc<str>),
  ValueOf(Arc<str>),
  ClientId,
  ClientSecret,
  Time,
  Nowhere,
}

impl At {
  pub fn is_more(&self) -> bool {
    matches!(self, Self::ClientId | Self::ClientSecret | Self::Time)
  }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
  NoName,
  OurName(String),
  TakenName(String),
  NoAddress,
  OtherScheme,
  Unreadable,
  PasswordInAddress,
  NoCommand,
  OpenQuote,
  NoPairName(Pair),
  WrongPairName(Pair),
  Twice(Pair),
  EmptyLocked,
  EmptySecret,
  WrongLetters,
  SavedForSite(String),
  SavedForCommand,
  Gone,
  NoClientId,
  NoNumber,
  NoTime,
  TooMuchTime,
  Unauthorized(String),
  Forbidden(String),
  Said(Told),
}

impl Fault {
  pub fn says(&self, words: &Words) -> Arc<str> {
    match self {
      Self::NoName => words.t("server_form.wrong.no_name"),
      Self::OurName(name) => words.t_args("server_form.wrong.our_name", [("name", name)]),
      Self::TakenName(name) => words.t_args("server_form.wrong.taken_name", [("name", name)]),
      Self::NoAddress => words.t("server_form.wrong.no_address"),
      Self::OtherScheme => words.t("server_form.wrong.other_scheme"),
      Self::Unreadable => words.t("server_form.wrong.unreadable"),
      Self::PasswordInAddress => words.t("server_form.wrong.password_in_address"),
      Self::NoCommand => words.t("server_form.wrong.no_command"),
      Self::OpenQuote => words.t("server_form.wrong.open_quote"),
      Self::NoPairName(Pair::Header) => words.t("server_form.wrong.no_header_name"),
      Self::NoPairName(Pair::Variable) => words.t("server_form.wrong.no_variable_name"),
      Self::WrongPairName(Pair::Header) => words.t("server_form.wrong.header_name"),
      Self::WrongPairName(Pair::Variable) => words.t("server_form.wrong.variable_name"),
      Self::Twice(Pair::Header) => words.t("server_form.wrong.header_twice"),
      Self::Twice(Pair::Variable) => words.t("server_form.wrong.variable_twice"),
      Self::EmptyLocked => words.t("server_form.wrong.empty_locked"),
      Self::EmptySecret => words.t("server_form.wrong.empty_secret"),
      Self::WrongLetters => words.t("server_form.wrong.letters"),
      Self::SavedForSite(site) => words.t_args("server_form.wrong.saved_for_site", [("site", site)]),
      Self::SavedForCommand => words.t("server_form.wrong.saved_for_command"),
      Self::Gone => words.t("server_form.wrong.gone"),
      Self::NoClientId => words.t("server_form.wrong.no_client_id"),
      Self::NoNumber => words.t("server_form.wrong.no_number"),
      Self::NoTime => words.t("server_form.wrong.no_time"),
      Self::TooMuchTime => words.t("server_form.wrong.too_much_time"),
      Self::Unauthorized(site) => words.t_args("server_form.wrong.unauthorized", [("site", site)]),
      Self::Forbidden(site) => words.t_args("server_form.wrong.forbidden", [("site", site)]),
      Self::Said(told) => words.told(told),
    }
  }

  /// Nobody sees otherwise that a value which stands there as saved will not go along.
  pub fn is_told_at_once(&self) -> bool {
    matches!(self, Self::SavedForSite(_) | Self::SavedForCommand | Self::Gone)
  }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wrong {
  pub at: At,
  pub fault: Fault,
}

pub struct Form {
  pub name: Signal<String>,
  pub runs: Signal<Runs>,
  pub address: Signal<String>,
  pub headers: Arc<Pairs>,
  pub client_id: Signal<String>,
  pub client_secret: Locked,
  pub scopes: Signal<String>,
  pub command: Signal<String>,
  pub folder: Signal<String>,
  pub variables: Arc<Pairs>,
  pub time: Time,
  pub places: Places,
}

#[derive(Default)]
pub struct Places {
  pub name: ElementRef,
  pub address: ElementRef,
  pub command: ElementRef,
  pub folder: ElementRef,
  pub client_id: ElementRef,
  pub client_secret: ElementRef,
  pub time: ElementRef,
  pub more: ElementRef,
}

impl Form {
  pub fn begin(server: Option<&Server>, words: &Words, focus: &FocusHandle) -> Self {
    let text = |text: &str| Signal::new(text.to_owned());
    let mut form = Self {
      name: text(""),
      runs: Signal::new(Runs::OnTheWeb),
      address: text(""),
      headers: Pairs::new(Pair::Header, focus),
      client_id: text(""),
      client_secret: Locked::empty(Value::Locked),
      scopes: text(""),
      command: text(""),
      folder: text(""),
      variables: Pairs::new(Pair::Variable, focus),
      time: Time::new(server.map_or(TIME, |server| server.timeout), words),
      places: Places::default(),
    };
    let Some(server) = server else {
      return form;
    };
    form.name = text(&server.name);
    match &server.place {
      ServerPlace::Web { url, headers, client } => {
        form.address = text(url.as_str());
        form.headers.begin(headers);
        if let Some(client) = client {
          form.client_id = text(&client.id);
          form.scopes = text(&client.scopes.join(" "));
          if let Some(secret) = &client.secret {
            form.client_secret = Locked::saved(secret);
          }
        }
      }
      ServerPlace::Program {
        command,
        arguments,
        folder,
        environment,
      } => {
        form.runs = Signal::new(Runs::Here);
        form.command = text(&written(command, arguments));
        form.folder = text(folder.as_deref().unwrap_or_default());
        form.variables.begin(environment);
      }
    }
    form
  }

  pub fn moves(&self, runs: Runs) {
    self.headers.are_known();
    self.variables.are_known();
    set(&self.runs, runs);
  }

  pub fn pairs(&self) -> &Arc<Pairs> {
    match self.runs.get() {
      Runs::OnTheWeb => &self.headers,
      Runs::Here => &self.variables,
    }
  }

  pub fn place_of(&self, at: &At) -> Option<ElementRef> {
    let places = &self.places;
    let place = match at {
      At::Name => &places.name,
      At::Address => &places.address,
      At::Command => &places.command,
      At::Folder => &places.folder,
      At::NameOf(id) | At::ValueOf(id) => return self.one(id).map(|one| one.place.clone()),
      At::ClientId => &places.client_id,
      At::ClientSecret => &places.client_secret,
      At::Time => &places.time,
      At::Nowhere => return None,
    };
    Some(place.clone())
  }

  pub fn text_at(&self, at: &At) -> Option<String> {
    let text = match at {
      At::Name => self.name.get(),
      At::Address => self.address.get(),
      At::Command => self.command.get(),
      At::Folder => self.folder.get(),
      At::NameOf(id) => self.one(id)?.name.get(),
      At::ValueOf(id) => self.one(id)?.locked.text(),
      At::ClientId => self.client_id.get(),
      At::ClientSecret => self.client_secret.text(),
      At::Time => self.time.text.get(),
      At::Nowhere => String::new(),
    };
    Some(text)
  }

  fn one(&self, id: &str) -> Option<Arc<One>> {
    self.headers.one(id).or_else(|| self.variables.one(id))
  }

  /// The faults are in the order in which the fields stand: a person is led to the first.
  pub fn read(&self, settings: &Settings, saved: Option<&Server>) -> Result<ServerForm, Vec<Wrong>> {
    let mut reading = Reading::default();
    let name = reading
      .takes(At::Name, self.read_name(settings, saved))
      .unwrap_or_default();
    let place = match self.runs.get() {
      Runs::OnTheWeb => self.read_web(&mut reading, saved),
      Runs::Here => self.read_program(&mut reading, saved),
    };
    let time = reading.takes(At::Time, self.time.read());
    let on = saved.is_none_or(|saved| settings.server(&saved.name).unwrap_or(saved).on);
    match (place, time) {
      (Some(place), Some(timeout)) if reading.wrong.is_empty() => Ok(ServerForm {
        server: Server {
          name,
          on,
          place,
          timeout,
        },
        typed: reading.typed,
      }),
      _ => Err(reading.wrong),
    }
  }

  fn read_name(&self, settings: &Settings, saved: Option<&Server>) -> Result<String, Fault> {
    let name = self.name.get().trim().to_owned();
    let is = |other: &str| other.to_lowercase() == name.to_lowercase();
    if name.is_empty() {
      return Err(Fault::NoName);
    }
    if is(OURS) {
      return Err(Fault::OurName(name));
    }
    let mut others = settings
      .servers
      .iter()
      .filter(|other| saved.is_none_or(|saved| saved.name != other.name));
    match others.any(|other| is(&other.name)) {
      true => Err(Fault::TakenName(name)),
      false => Ok(name),
    }
  }

  fn read_web(&self, reading: &mut Reading, saved: Option<&Server>) -> Option<ServerPlace> {
    let url = reading.takes(At::Address, address(&self.address.get()));
    let moved = match saved.map(|saved| &saved.place) {
      Some(ServerPlace::Web { url: was, .. }) => {
        let other = url.as_ref().filter(|url| url.origin() != was.origin());
        other.map(|url| Fault::SavedForSite(site_beside(was, url)))
      }
      _ => Some(Fault::Gone),
    };
    if let (Some(moved), true) = (&moved, url.as_ref().is_some_and(|url| has_mark(url.as_str()))) {
      reading.finds(At::Address, moved.clone());
    }
    let headers = self.headers.read(reading, moved.as_ref());
    let client = self.read_client(reading, moved.as_ref());
    Some(ServerPlace::Web {
      url: url?,
      headers,
      client,
    })
  }

  fn read_client(&self, reading: &mut Reading, moved: Option<&Fault>) -> Option<Client> {
    let id = self.client_id.get().trim().to_owned();
    let scopes: Vec<String> = self.scopes.get().split_whitespace().map(str::to_owned).collect();
    let secret = match self.client_secret.value.get() {
      Value::Saved => reading.takes(At::ClientSecret, self.client_secret.kept(moved)),
      Value::Open | Value::Locked => {
        let typed = self.client_secret.typed.get();
        (!typed.is_empty()).then(|| reading.types(SECRET, typed))
      }
    };
    if id.is_empty() {
      if secret.is_some() || !scopes.is_empty() || self.client_secret.value.get() == Value::Saved {
        reading.finds(At::ClientId, Fault::NoClientId);
      }
      return None;
    }
    if self.client_secret.is_emptied() {
      reading.finds(At::ClientSecret, Fault::EmptySecret);
    }
    Some(Client { id, secret, scopes })
  }

  fn read_program(&self, reading: &mut Reading, saved: Option<&Server>) -> Option<ServerPlace> {
    let command = taken_apart(&self.command.get()).map_err(|_| Fault::OpenQuote);
    let command = command.and_then(|(command, arguments)| match command.trim() {
      "" => Err(Fault::NoCommand),
      _ => Ok((command, arguments)),
    });
    let command = reading.takes(At::Command, command);
    let folder = self.folder.get().trim().to_owned();
    let folder = (!folder.is_empty()).then_some(folder);
    let moved = match saved.map(|saved| &saved.place) {
      Some(ServerPlace::Program {
        command: was,
        arguments: had,
        folder: began_in,
        ..
      }) => {
        let stays =
          |(command, arguments): &(String, Vec<String>)| (was, had) == (command, arguments) && *began_in == folder;
        let is_other = command.as_ref().is_some_and(|command| !stays(command));
        is_other.then_some(Fault::SavedForCommand)
      }
      _ => Some(Fault::Gone),
    };
    let is_locked = |(_, arguments): &(_, Vec<String>)| arguments.iter().any(|argument| has_mark(argument));
    if let (Some(moved), true) = (&moved, command.as_ref().is_some_and(is_locked)) {
      reading.finds(At::Command, moved.clone());
    }
    let environment = self.variables.read(reading, moved.as_ref());
    let (command, arguments) = command?;
    Some(ServerPlace::Program {
      command,
      arguments,
      folder,
      environment,
    })
  }
}

#[derive(Default)]
pub struct Reading {
  typed: BTreeMap<String, Typed>,
  wrong: Vec<Wrong>,
}

impl Reading {
  fn takes<T>(&mut self, at: At, read: Result<T, Fault>) -> Option<T> {
    read.map_err(|fault| self.finds(at, fault)).ok()
  }

  fn finds(&mut self, at: At, fault: Fault) {
    self.wrong.push(Wrong { at, fault });
  }

  fn types(&mut self, name: &str, value: String) -> String {
    self.typed.insert(name.to_owned(), Typed::new(value));
    name.to_owned()
  }
}

impl Pairs {
  fn read(&self, reading: &mut Reading, moved: Option<&Fault>) -> Vec<Field> {
    let mut names = BTreeSet::new();
    let all = self.all.get();
    let fields = all.iter().map(|one| {
      let name = one.name.get().trim().to_owned();
      let is_new = names.insert(name.to_lowercase());
      let fault = if name.is_empty() {
        Some(Fault::NoPairName(self.pair))
      } else if !can_be_a_name(self.pair, &name) {
        Some(Fault::WrongPairName(self.pair))
      } else {
        (!is_new).then_some(Fault::Twice(self.pair))
      };
      if let Some(fault) = fault {
        reading.finds(At::NameOf(one.id.clone()), fault);
      }
      let at = At::ValueOf(one.id.clone());
      let typed = one.locked.typed.get();
      let value = match one.locked.value.get() {
        Value::Saved => reading.takes(at, one.locked.kept(moved)).map(server::Value::Locked),
        Value::Locked if typed.is_empty() => reading.takes(at, Err(Fault::EmptyLocked)),
        _ if !can_be_a_value(self.pair, &typed) => reading.takes(at, Err(Fault::WrongLetters)),
        Value::Locked => Some(server::Value::Locked(reading.types(&one.id, typed))),
        Value::Open => Some(server::Value::Open(typed)),
      };
      value.map(|value| Field { name, value })
    });
    fields.collect::<Vec<_>>().into_iter().flatten().collect()
  }
}

fn can_be_a_name(pair: Pair, name: &str) -> bool {
  match pair {
    Pair::Header => name
      .chars()
      .all(|char| char.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(char)),
    Pair::Variable => !name.contains(['=', '\0']),
  }
}

/// A key is often pasted together with the end of its line, which the runner takes away.
fn can_be_a_value(pair: Pair, value: &str) -> bool {
  match pair {
    Pair::Header => value.trim().chars().all(|char| matches!(char, ' '..='~' | '\t')),
    Pair::Variable => !value.contains('\0'),
  }
}

fn address(text: &str) -> Result<Url, Fault> {
  let text = text.trim();
  if text.is_empty() {
    return Err(Fault::NoAddress);
  }
  let url = Url::parse(text).map_err(|error| match error {
    ParseError::RelativeUrlWithoutBase => Fault::OtherScheme,
    _ => Fault::Unreadable,
  })?;
  if !matches!(url.scheme(), "http" | "https") {
    return Err(Fault::OtherScheme);
  }
  if !url.username().is_empty() || url.password().is_some() {
    return Err(Fault::PasswordInAddress);
  }
  Ok(url)
}

pub fn site(url: &Url) -> String {
  let host = url.host_str().unwrap_or_default();
  match url.port() {
    Some(port) => format!("{host}:{port}"),
    None => host.to_owned(),
  }
}

/// `http://mcp.sentry.dev` if the other one is `https://mcp.sentry.dev`: without that both would be called the same.
fn site_beside(url: &Url, other: &Url) -> String {
  match site(url) == site(other) {
    true => url.origin().ascii_serialization(),
    false => site(url),
  }
}

pub struct Time {
  pub text: Signal<String>,
  begun: (Arc<str>, Duration),
  /// Of the language in which `text` was put into the field, whatever is spoken by now.
  units: BTreeSet<String>,
  thousands: Arc<str>,
}

impl Time {
  fn new(time: Duration, words: &Words) -> Self {
    let seconds = |many: usize| words.t_count("server_form.seconds", many);
    let shown = seconds(usize::try_from(time.as_secs()).unwrap_or(usize::MAX));
    // One for each form that a word can have for a number.
    let units = [1, 2, 5].map(|many| seconds(many).replace(&many.to_string(), "").trim().to_lowercase());
    Self {
      text: Signal::new(shown.to_string()),
      begun: (shown, time),
      units: units.into(),
      thousands: words.t("words.thousands"),
    }
  }

  fn read(&self) -> Result<Duration, Fault> {
    let text = self.text.get();
    if *text == *self.begun.0 && Server::TIMEOUTS.contains(&self.begun.1) {
      return Ok(self.begun.1);
    }
    let text = text.trim();
    let (number, unit) = text.split_at(text.find(char::is_alphabetic).unwrap_or(text.len()));
    let (number, unit) = (number.trim(), unit.to_lowercase());
    if !unit.is_empty() && !self.units.contains(&unit) {
      return Err(Fault::NoNumber);
    }
    let seconds = match number.replace(&*self.thousands, "").parse::<usize>() {
      Ok(seconds) => seconds,
      Err(error) if *error.kind() == IntErrorKind::PosOverflow => usize::MAX,
      Err(_) => return Err(Fault::NoNumber),
    };
    let is_grouped = || number == grouped(seconds).replace(',', &self.thousands);
    if !number.chars().all(|char| char.is_ascii_digit()) && !is_grouped() {
      return Err(Fault::NoNumber);
    }
    let time = Duration::from_secs(seconds as u64);
    match time {
      _ if time < *Server::TIMEOUTS.start() => Err(Fault::NoTime),
      _ if time > *Server::TIMEOUTS.end() => Err(Fault::TooMuchTime),
      _ => Ok(time),
    }
  }
}
