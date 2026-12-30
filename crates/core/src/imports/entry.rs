use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value as Json};
use simpleharness_link::import::Hurdle;
use simpleharness_link::settings::{ServerForm, Typed};
use url::Url;

use crate::mcp::{Client, Field, Server, ServerPlace, Value};
use crate::settings::edit::is_web;

/// What the window begins with for a server that is typed in.
const TIMEOUT: Duration = Duration::from_secs(60);

pub(super) struct Entry<'a>(&'a Map<String, Json>);

pub(super) struct Draft {
  pub is_on: bool,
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
  pub fn into_form(self, name: &str) -> Result<ServerForm, Hurdle> {
    if name.trim().is_empty() {
      return Err(Hurdle::Unreadable);
    }
    let mut typed = BTreeMap::new();
    let mut lock = |value: String| {
      let name = format!("imported {}", typed.len());
      typed.insert(name.clone(), Typed::new(value));
      name
    };
    let place = match self.place {
      Place::Web {
        address,
        mut headers,
        client,
      } => {
        let mut url = Url::parse(address.trim()).map_err(|_| Hurdle::Unreadable)?;
        if let Some(signed_in) = taken_out(&mut url)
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
    Ok(ServerForm { server, typed })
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

/// `${NAME}`, or `Bearer ${NAME}`.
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
fn taken_out(url: &mut Url) -> Option<String> {
  if url.username().is_empty() && url.password().is_none() {
    return None;
  }
  let plain = |text: &str| {
    let pairs = format!("a={}", text.replace('+', "%2B").replace('&', "%26"));
    let plain = url::form_urlencoded::parse(pairs.as_bytes()).next();
    plain.map(|(_, text)| text.into_owned()).unwrap_or_default()
  };
  let who = format!(
    "{}:{}",
    plain(url.username()),
    plain(url.password().unwrap_or_default())
  );
  let _ = url.set_password(None);
  let _ = url.set_username("");
  Some(format!("Basic {}", STANDARD.encode(who)))
}

type Part<'a> = (&'a str, Option<(&'a str, Option<&'a str>)>);

/// The text before the next `${NAME}` or `${NAME:-otherwise}`, that one, and what comes after it.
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

pub(super) fn expanded(text: &str, variable: impl Fn(&str) -> Option<String>) -> Result<String, Hurdle> {
  let (mut expanded, mut rest) = (String::new(), text);
  loop {
    let ((before, found), after) = next_variable(rest);
    expanded += before;
    let Some((name, otherwise)) = found else {
      return Ok(expanded);
    };
    let value = variable(name).or_else(|| otherwise.map(str::to_owned));
    expanded += &value.ok_or_else(|| Hurdle::Needs(name.to_owned()))?;
    rest = after;
  }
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
    ] {
      assert_eq!(expanded(text, variable), expected.map(str::to_owned));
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
    let header = taken_out(&mut url).unwrap();
    assert_eq!(url.as_str(), "https://a.example/mcp");
    assert_eq!(header, format!("Basic {}", STANDARD.encode("me:a b+c&")));
    assert_eq!(taken_out(&mut url), None);
  }
}
