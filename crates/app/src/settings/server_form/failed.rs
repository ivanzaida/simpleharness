use std::sync::Arc;

use simpleharness_link::server::ServerPlace;
use simpleharness_link::told::{self, Told};
use simpleharness_ui::name_value::Value;

use crate::settings::server_form::form::{At, Fault, Form, Wrong, site};
use crate::settings::server_form::pairs::One;

const AUTHORIZATION: &str = "authorization";
const BETWEEN: &str = "`, `";

pub fn faults(form: &Form, place: &ServerPlace, why: &Told) -> Vec<Wrong> {
  let what = match why.values.get("what") {
    Some(told::Value::Told(what)) if why.key == "server.and_says" => what,
    _ => why,
  };
  let said = || match &*what.key {
    // All names are one value there, so their quotes would be seen.
    "server.refused_with_headers" => Fault::Said(why.clone().each(&|text| text.replace(BETWEEN, ", "))),
    _ => Fault::Said(why.clone()),
  };
  let text = |name: &str| match what.values.get(name) {
    Some(told::Value::Text(text)) => text.as_str(),
    _ => "",
  };
  let value_of = |name: &str| one_of(form, name).map(|one| At::ValueOf(one.id.clone()));
  let name_of = |name: &str| one_of(form, name).map(|one| At::NameOf(one.id.clone()));
  let refused = match (place, text("code")) {
    (ServerPlace::Web { url, .. }, "401") => Fault::Unauthorized(site(url)),
    (ServerPlace::Web { url, .. }, "403") => Fault::Forbidden(site(url)),
    _ => said(),
  };
  let (at, fault): (Vec<At>, _) = match &*what.key {
    "server.refused_with_header" => (value_of(text("header")).into_iter().collect(), refused),
    "server.refused_with_headers" => (with_the_key(form, text("headers")), refused),
    "server.header_needs"
    | "server.header_gone"
    | "server.header_not_read"
    | "server.variable_needs"
    | "server.variable_gone"
    | "server.variable_not_read" => (value_of(text("name")).into_iter().collect(), said()),
    "server.no_header_value" => (value_of(text("header")).into_iter().collect(), said()),
    "server.no_header_name" | "server.reserved_header" => (name_of(text("header")).into_iter().collect(), said()),
    "server.no_folder" | "server.no_home" | "server.no_home_on_a_mac" => (vec![At::Folder], said()),
    _ => (Vec::new(), said()),
  };
  if at.is_empty() {
    let at = match place {
      ServerPlace::Web { .. } => At::Address,
      ServerPlace::Program { .. } => At::Command,
    };
    return vec![Wrong { at, fault: said() }];
  }
  let wrong = at.into_iter().map(|at| Wrong {
    at,
    fault: fault.clone(),
  });
  wrong.collect()
}

/// The runner names all of them, for a server does not say which one it has refused.
fn with_the_key(form: &Form, names: &str) -> Vec<At> {
  let ones: Vec<_> = names.split(BETWEEN).filter_map(|name| one_of(form, name)).collect();
  let is_key = |one: &&Arc<One>| is_called(one, AUTHORIZATION);
  let is_locked = |one: &&Arc<One>| one.locked.value.get_untracked() != Value::Open;
  let with_the_key: Vec<_> = match ones.iter().find(is_key) {
    Some(one) => vec![one],
    None => ones.iter().filter(is_locked).collect(),
  };
  let at = with_the_key.into_iter().map(|one| At::ValueOf(one.id.clone()));
  at.collect()
}

fn one_of(form: &Form, name: &str) -> Option<Arc<One>> {
  let all = form.pairs().all.get_untracked();
  all.iter().find(|one| is_called(one, name)).cloned()
}

fn is_called(one: &One, name: &str) -> bool {
  let own = one.name.get_untracked();
  own.trim().to_lowercase() == name.trim().to_lowercase()
}
