use std::sync::Arc;

use simpleharness_link::server::ServerPlace;
use simpleharness_link::told::{Told, Value};
use simpleharness_ui::words::sentence;

use crate::settings::server_form::form::{At, Fault, Form, Wrong, site};

pub fn faults(form: &Form, place: &ServerPlace, why: &Told) -> Vec<Wrong> {
  let said = || Fault::Said(sentence(&why.sentence));
  let what = match why.values.get("what") {
    Some(Value::Told(what)) if why.key == "server.and_says" => what,
    _ => why,
  };
  let text = |name: &str| match what.values.get(name) {
    Some(Value::Text(text)) => text.as_str(),
    _ => "",
  };
  let value_of = |name: &str| id_of(form, name).map(At::ValueOf);
  let name_of = |name: &str| id_of(form, name).map(At::NameOf);
  let refused = match (place, text("code")) {
    (ServerPlace::Web { url, .. }, "401") => Fault::Unauthorized(site(url)),
    (ServerPlace::Web { url, .. }, "403") => Fault::Forbidden(site(url)),
    _ => said(),
  };
  let (at, fault): (Vec<At>, _) = match &*what.key {
    "server.refused_with_header" => (value_of(text("header")).into_iter().collect(), refused),
    "server.refused_with_headers" => {
      let names = text("headers").split("`, `");
      (names.filter_map(value_of).collect(), refused)
    }
    "server.header_needs"
    | "server.header_gone"
    | "server.header_not_read"
    | "server.variable_needs"
    | "server.variable_gone"
    | "server.variable_not_read" => (value_of(text("name")).into_iter().collect(), said()),
    "server.no_header_value" => (value_of(text("header")).into_iter().collect(), said()),
    "server.no_header_name" | "server.reserved_header" => (name_of(text("header")).into_iter().collect(), said()),
    "server.no_folder" | "server.no_home" => (vec![At::Folder], said()),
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

fn id_of(form: &Form, name: &str) -> Option<Arc<str>> {
  let name = name.trim().to_lowercase();
  let all = form.pairs().all.get_untracked();
  let mut all = all.iter();
  all
    .find(|one| one.name.get_untracked().trim().to_lowercase() == name)
    .map(|one| one.id.clone())
}
