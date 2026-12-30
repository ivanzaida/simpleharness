use std::collections::BTreeMap;
use std::convert::Infallible;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value as Json};
use simpleharness_link::import::Hurdle;
use simpleharness_link::server::{exchange_marks, mark, may_be_secret, names_a_secret};
use simpleharness_link::settings::{ServerForm, Typed};
use url::{ParseError, Url};

use crate::mcp::servers::percent_decoded;
use crate::mcp::{Client, Field, Server, ServerPlace, Value};
use crate::settings::edit::is_web;

const TIMEOUT: Duration = Duration::from_secs(60);

pub(super) struct Entry<'a>(&'a Map<String, Json>);

/// The secrets that a text got from variables. In it stands a mark for each.
#[derive(Default)]
pub(super) struct Marked(Vec<String>);

impl Marked {
  pub fn expanded(&mut self, text: &str, variable: impl Fn(&str) -> Option<String>) -> Result<String, Hurdle> {
    filled_in(text, variable, |name, value| {
      match !value.is_empty() && (names_a_secret(name) || may_be_secret(&value)) {
        true => self.mark(value),
        false => value,
      }
    })
  }

  pub fn all_expanded(
    &mut self,
    texts: Vec<String>,
    variable: impl Fn(&str) -> Option<String> + Copy,
  ) -> Result<Vec<String>, Hurdle> {
    let expanded = texts.iter().map(|text| self.expanded(text, variable));
    expanded.collect()
  }

  fn mark(&mut self, secret: String) -> String {
    self.0.push(secret);
    mark(&format!("expanded-{}", self.0.len() - 1))
  }

  fn opened(&self, text: &str) -> String {
    self.opened_with(text, str::to_owned)
  }

  fn opened_with(&self, text: &str, read: impl Fn(&str) -> String) -> String {
    let secret = |name: &str| {
      let number = name
        .rsplit_once('-')
        .and_then(|(_, number)| number.parse::<usize>().ok());
      let secret = number.and_then(|at| self.0.get(at));
      Ok::<_, Infallible>(secret.map(|secret| read(secret)).unwrap_or_default())
    };
    let Ok(opened) = exchange_marks(text, secret);
    opened
  }
}

/// It has no `Debug`: both hold keys.
pub(super) struct Ready {
  pub form: ServerForm,
  pub as_written: ServerPlace,
}

pub(super) struct Draft {
  pub is_on: bool,
  pub marked: Marked,
  pub seconds: Option<f64>,
  pub place: Place,
}

pub(super) enum Place {
  Web {
    address: String,
    headers: Vec<(String, String)>,
    client: Option<ClientDraft>,
  },
  Program {
    command: String,
    arguments: Vec<String>,
    folder: Option<String>,
    environment: Vec<(String, String)>,
  },
}

pub(super) struct ClientDraft {
  id: String,
  secret: Option<String>,
  scopes: Vec<String>,
}

impl<'a> Entry<'a> {
  pub fn of(json: &'a Json) -> Result<Self, Hurdle> {
    json.as_object().map(Self).ok_or(Hurdle::Unreadable)
  }

  fn get(&self, name: &str) -> Option<&'a Json> {
    self.0.get(name).filter(|value| !value.is_null())
  }

  pub fn has(&self, name: &str) -> bool {
    self.get(name).is_some()
  }

  pub fn text(&self, name: &str) -> Result<Option<String>, Hurdle> {
    self.get(name).map(written).transpose()
  }

  pub fn needed(&self, name: &str) -> Result<String, Hurdle> {
    self.text(name)?.ok_or(Hurdle::Unreadable)
  }

  pub fn list(&self, name: &str) -> Result<Vec<String>, Hurdle> {
    let Some(list) = self.get(name) else {
      return Ok(Vec::new());
    };
    list.as_array().ok_or(Hurdle::Unreadable)?.iter().map(written).collect()
  }

  pub fn pairs(&self, name: &str) -> Result<Vec<(String, String)>, Hurdle> {
    let Some(inner) = self.inner(name)? else {
      return Ok(Vec::new());
    };
    let pairs = inner.0.iter().filter(|(_, value)| !value.is_null());
    pairs.map(|(name, value)| Ok((name.clone(), written(value)?))).collect()
  }

  pub fn inner(&self, name: &str) -> Result<Option<Self>, Hurdle> {
    self.get(name).map(Self::of).transpose()
  }

  pub fn number(&self, name: &str) -> Result<Option<f64>, Hurdle> {
    let Some(text) = self.text(name)? else {
      return Ok(None);
    };
    text.parse().map(Some).map_err(|_| Hurdle::Unreadable)
  }

  pub fn is_so(&self, name: &str) -> Result<Option<bool>, Hurdle> {
    let Some(text) = self.text(name)? else {
      return Ok(None);
    };
    text.parse().map(Some).map_err(|_| Hurdle::Unreadable)
  }

  pub fn client(
    &self,
    id: &str,
    secret: &str,
    scopes: impl FnOnce(&Self) -> Result<Vec<String>, Hurdle>,
  ) -> Result<Option<ClientDraft>, Hurdle> {
    let Some(id) = self.text(id)?.filter(|id| !id.trim().is_empty()) else {
      return Ok(None);
    };
    Ok(Some(ClientDraft {
      id,
      secret: self.text(secret)?.filter(|secret| !secret.is_empty()),
      scopes: scopes(self)?,
    }))
  }
}

fn written(value: &Json) -> Result<String, Hurdle> {
  match value {
    Json::String(text) => Ok(text.clone()),
    Json::Number(number) => Ok(number.to_string()),
    Json::Bool(is_so) => Ok(is_so.to_string()),
    Json::Null | Json::Array(_) | Json::Object(_) => Err(Hurdle::Unreadable),
  }
}

impl Draft {
  pub fn into_form(self, name: &str) -> Result<Ready, Hurdle> {
    if name.trim().is_empty() {
      return Err(Hurdle::Unreadable);
    }
    let marked = self.marked;
    let mut typed = BTreeMap::new();
    let mut lock = |value: String| {
      let name = format!("server/imported-{}", typed.len());
      typed.insert(name.clone(), Typed::new(value));
      name
    };
    let mut place = match self.place {
      Place::Web {
        address,
        mut headers,
        client,
      } => {
        // A variable can hold the host, or all of the address, where no mark can stand.
        let url = Url::parse(address.trim()).or_else(|_| Url::parse(marked.opened(&address).trim()));
        let mut url = url.map_err(|_| Hurdle::Unreadable)?;
        if let Some(signed_in) = taken_out(&mut url, &marked)
          && !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        {
          headers.push(("Authorization".into(), signed_in));
        }
        is_web(&url).map_err(|_| Hurdle::Unreadable)?;
        ServerPlace::Web {
          url,
          headers: fields(headers, &mut lock)?,
          client: client.map(|client| Client {
            id: client.id,
            secret: client.secret.map(&mut lock),
            scopes: client.scopes,
          }),
        }
      }
      Place::Program {
        command,
        arguments,
        folder,
        environment,
      } => {
        if command.trim().is_empty() {
          return Err(Hurdle::Unreadable);
        }
        ServerPlace::Program {
          command,
          arguments,
          folder: folder.filter(|folder| !folder.trim().is_empty()),
          environment: fields(environment, &mut lock)?,
        }
      }
    };
    let mut as_written = place.clone();
    as_written.exchange_marks(|name| Ok::<_, NoAddress>(marked.opened(&mark(name))))?;
    let mut lock_text = |text: &str| mark(&lock(marked.opened(text)));
    place.replace_secrets(&mut lock_text);
    place.exchange_marks(|name| {
      let name = mark(name);
      Ok::<_, NoAddress>(match name.contains("(locked:expanded-") {
        true => lock_text(&name),
        false => name,
      })
    })?;
    let timeout = self.seconds.filter(|seconds| *seconds > 0.0);
    let timeout = timeout.map(|seconds| Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX));
    let server = Server {
      name: name.trim().to_owned(),
      on: self.is_on,
      place,
      timeout: timeout
        .unwrap_or(TIMEOUT)
        .clamp(*Server::TIMEOUTS.start(), *Server::TIMEOUTS.end()),
    };
    Ok(Ready {
      form: ServerForm { server, typed },
      as_written,
    })
  }
}

struct NoAddress;

impl From<ParseError> for NoAddress {
  fn from(_: ParseError) -> Self {
    Self
  }
}

impl From<NoAddress> for Hurdle {
  fn from(_: NoAddress) -> Self {
    Self::Unreadable
  }
}

fn fields(pairs: Vec<(String, String)>, lock: &mut impl FnMut(String) -> String) -> Result<Vec<Field>, Hurdle> {
  let fields = pairs.into_iter().map(|(name, value)| {
    if name.trim().is_empty() {
      return Err(Hurdle::Unreadable);
    }
    let value = match value.is_empty() || is_variable(&value) {
      true => Value::Open(value),
      false => Value::Locked(lock(value)),
    };
    Ok(Field { name, value })
  });
  fields.collect()
}

fn is_variable(value: &str) -> bool {
  let variable = match value.split_once(' ') {
    Some(("Bearer" | "Basic" | "Token" | "token" | "bearer", variable)) => variable,
    _ => value,
  };
  let name = variable
    .strip_prefix("${")
    .and_then(|variable| variable.strip_suffix('}'));
  name.is_some_and(is_name)
}

fn is_name(name: &str) -> bool {
  !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || "_()".contains(c))
}

/// An address with a password is not taken, for it would stand in the database.
fn taken_out(url: &mut Url, marked: &Marked) -> Option<String> {
  if url.username().is_empty() && url.password().is_none() {
    return None;
  }
  let mut who = percent_decoded(url.username());
  if let Some(password) = url.password() {
    // A mark holds a colon as well, so it can be cut in two here.
    who = format!("{who}:{}", percent_decoded(password));
  }
  let mut who = marked.opened_with(&who, percent_decoded);
  if !who.contains(':') {
    who.push(':');
  }
  let _ = url.set_password(None);
  let _ = url.set_username("");
  Some(format!("Basic {}", STANDARD.encode(who)))
}

type Part<'a> = (&'a str, Option<(&'a str, Option<&'a str>)>);

fn next_variable(text: &str) -> (Part<'_>, &str) {
  let mut from = 0;
  while let Some(at) = text[from..].find("${").map(|at| from + at) {
    if let Some((inner, after)) = text[at + 2..].split_once('}') {
      let (name, otherwise) = match inner.split_once(":-") {
        Some((name, otherwise)) => (name, Some(otherwise)),
        None => (inner, None),
      };
      if is_name(name) {
        return ((&text[..at], Some((name, otherwise))), after);
      }
    }
    from = at + 2;
  }
  ((text, None), "")
}

fn filled_in(
  text: &str,
  variable: impl Fn(&str) -> Option<String>,
  mut with: impl FnMut(&str, String) -> String,
) -> Result<String, Hurdle> {
  let (mut filled, mut rest) = (String::new(), text);
  loop {
    let ((before, found), after) = next_variable(rest);
    filled += before;
    let Some((name, otherwise)) = found else {
      return Ok(filled);
    };
    let value = variable(name).or_else(|| otherwise.map(str::to_owned));
    filled += &with(name, value.ok_or_else(|| Hurdle::Needs(name.to_owned()))?);
    rest = after;
  }
}

pub(super) fn without_variables(text: &str, variable: impl Fn(&str) -> Option<String>) -> Result<String, Hurdle> {
  filled_in(text, variable, |_, value| value)
}

/// Our own servers know `${NAME}` and nothing for one that is not set.
pub(super) fn with_defaults(text: &str, variable: impl Fn(&str) -> Option<String>) -> String {
  let (mut filled, mut rest) = (String::new(), text);
  loop {
    let ((before, found), after) = next_variable(rest);
    filled += before;
    let Some((name, otherwise)) = found else {
      return filled;
    };
    match otherwise.filter(|_| variable(name).is_none()) {
      Some(otherwise) => filled += otherwise,
      None => filled += &format!("${{{name}}}"),
    }
    rest = after;
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn variable(name: &str) -> Option<String> {
    (name == "SET").then(|| "here".to_owned())
  }

  #[test]
  fn variables_are_filled_in_where_our_servers_know_none() {
    for (text, expected) in [
      ("a ${SET} b", Ok("a here b")),
      ("${SET:-x}/${GONE:-y}", Ok("here/y")),
      ("${GONE}", Err(Hurdle::Needs("GONE".into()))),
      ("${ ${SET}", Ok("${ here")),
      ("$SET ${", Ok("$SET ${")),
      ("--x=${SET_TOKEN:-abc}", Ok("--x=(locked:expanded-0)")),
    ] {
      let mut marked = Marked::default();
      assert_eq!(marked.expanded(text, variable), expected.map(str::to_owned));
      assert_eq!(
        marked.opened("--x=(locked:expanded-0)") == "--x=abc",
        !marked.0.is_empty()
      );
    }
  }

  #[test]
  fn variables_stay_where_our_servers_know_them() {
    for (text, expected) in [
      ("Bearer ${GONE}", "Bearer ${GONE}"),
      ("${SET:-x} ${GONE:-y}", "${SET} y"),
    ] {
      assert_eq!(with_defaults(text, variable), expected);
    }
  }

  #[test]
  fn only_a_plain_variable_is_not_locked() {
    for value in ["${KEY}", "Bearer ${KEY}"] {
      assert!(is_variable(value), "{value}");
    }
    for value in ["", "abc", "${KEY}abc", "abc ${KEY}", "${}", "${A} ${B}"] {
      assert!(!is_variable(value), "{value}");
    }
  }

  #[test]
  fn password_goes_from_the_address_into_a_header() {
    let mut url = Url::parse("https://me:a%20b+c%26@a.example/mcp").unwrap();
    let nothing = Marked::default();
    let header = taken_out(&mut url, &nothing).unwrap();
    assert_eq!(url.as_str(), "https://a.example/mcp");
    assert_eq!(header, format!("Basic {}", STANDARD.encode("me:a b+c&")));
    assert_eq!(taken_out(&mut url, &nothing), None);
  }

  #[test]
  fn password_from_a_variable_is_filled_in_before_it_becomes_a_header() {
    for (address, expected) in [
      ("https://me:${A_TOKEN}@a.example/", "me:p@ss 1"),
      ("https://${A_TOKEN}:x@a.example/", "p@ss 1:x"),
      ("https://${A_TOKEN}@a.example/", "p@ss 1:"),
      ("https://me@a.example/", "me:"),
    ] {
      let mut marked = Marked::default();
      let address = marked.expanded(address, |_| Some("p%40ss%201".into())).unwrap();
      let mut url = Url::parse(&address).unwrap();
      let header = taken_out(&mut url, &marked).unwrap();
      assert_eq!(header, format!("Basic {}", STANDARD.encode(expected)), "{address}");
      assert_eq!(url.as_str(), "https://a.example/");
    }
  }

  fn ready(place: Place, marked: Marked) -> Ready {
    let draft = Draft {
      is_on: true,
      marked,
      seconds: None,
      place,
    };
    draft.into_form("a").ok().unwrap()
  }

  #[test]
  fn secrets_of_an_address_and_of_arguments_are_locked() {
    let mut marked = Marked::default();
    let mut filled = |text: &str| {
      let value = |name: &str| Some(format!("value-of-{name}"));
      marked.expanded(text, value).unwrap()
    };
    let arguments = ["--token=abc", "x-${GITHUB_TOKEN}", "--key", "a${MY_TOKEN}b", "${PLAIN}"].map(&mut filled);
    let place = Place::Program {
      command: "npx".into(),
      arguments: arguments.into(),
      folder: None,
      environment: Vec::new(),
    };
    let Ready { form, as_written } = ready(place, marked);
    let ServerPlace::Program { arguments, .. } = &as_written else {
      panic!()
    };
    let written = [
      "--token=abc",
      "x-value-of-GITHUB_TOKEN",
      "--key",
      "avalue-of-MY_TOKENb",
      "value-of-PLAIN",
    ];
    assert_eq!(arguments, &written);
    let ServerPlace::Program { arguments, .. } = &form.server.place else {
      panic!()
    };
    assert_eq!(arguments[2], "--key");
    assert_eq!(arguments[4], "value-of-PLAIN");
    let typed = |name: &str| Ok::<_, Infallible>(form.typed[name].reveal().to_owned());
    let opened = arguments.iter().map(|text| exchange_marks(text, typed).unwrap());
    assert_eq!(opened.collect::<Vec<_>>(), written);
    for secret in ["abc", "TOKEN"] {
      assert!(!format!("{:?}", form.server).contains(secret));
    }
  }

  #[test]
  fn address_that_comes_from_a_variable_is_locked_where_it_is_secret() {
    let mut marked = Marked::default();
    let value = |_: &str| Some("https://a.example/mcp?api_key=abc".to_owned());
    let address = marked.expanded("${URL}", value).unwrap();
    let place = Place::Web {
      address,
      headers: Vec::new(),
      client: None,
    };
    let Ready { form, .. } = ready(place, marked);
    let ServerPlace::Web { url, .. } = &form.server.place else {
      panic!()
    };
    assert_eq!(url.as_str(), "https://a.example/mcp?api_key=(locked:imported-0)");
  }
}
