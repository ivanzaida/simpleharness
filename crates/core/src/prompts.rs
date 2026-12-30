use serde_json::Value;

use crate::tools::ToolDefinition;

/// The text of `prompts/<name>.md`. With values it fails to build if a place in the text or a value is left over.
macro_rules! prompt {
  (@is $value:ident) => {
    $value
  };
  (@is $value:ident = $is:expr) => {
    $is
  };
  ($name:literal) => {
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/prompts/", $name, ".md")).trim_ascii_end()
  };
  ($name:literal, $($value:ident $(= $is:expr)?),+ $(,)?) => {
    $crate::prompts::whole(format!(
      include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/prompts/", $name, ".md")),
      $($value = prompt!(@is $value $(= $is)?)),+
    ))
  };
}

/// A value at the end can end with lines of its own, so only that of the file goes.
pub(crate) fn whole(mut text: String) -> String {
  if text.ends_with('\n') {
    text.pop();
  }
  text
}

/// What stands before the first `## `, and what stands below each.
pub(crate) fn sections(text: &str) -> (&str, Vec<(&str, &str)>) {
  let (first, rest) = match text.strip_prefix("## ") {
    Some(rest) => ("", Some(rest)),
    None => match text.split_once("\n\n## ") {
      Some((first, rest)) => (first, Some(rest)),
      None => (text, None),
    },
  };
  let each = rest.into_iter().flat_map(|rest| rest.split("\n\n## "));
  let each = each.map(|section| section.split_once("\n\n").unwrap_or((section, "")));
  (first, each.collect())
}

/// `text` describes the tool, and below `## questions.options.label` that parameter: lists on the way are not named.
pub(crate) fn told(name: impl Into<String>, text: &str, mut parameters: Value) -> ToolDefinition {
  let (description, each) = sections(text);
  for (path, says) in each {
    let place = path.split('.').try_fold(&mut parameters, |within, name| {
      let within = match within.get("items").is_some() {
        true => within.get_mut("items")?,
        false => within,
      };
      within.get_mut("properties")?.get_mut(name)
    });
    match place {
      Some(place) => place["description"] = says.into(),
      None => debug_assert!(false, "no parameter is called `{path}`"),
    }
  }
  ToolDefinition {
    name: name.into(),
    description: description.into(),
    parameters,
  }
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  #[test]
  fn prompts_put_each_section_at_its_parameter() {
    let label = json!({"type": "string"});
    let options = json!({"type": "array", "items": {"type": "object", "properties": {"label": label}}});
    let parameters = json!({"type": "object", "properties": {"query": {"type": "string"}, "options": options}});
    let text = "Looks.\n\nIt is quick.\n\n## query\n\nWhat for.\n\nIn words.\n\n## options.label\n\nIts name.";
    let tool = told("look", text, parameters);
    assert_eq!(tool.description, "Looks.\n\nIt is quick.");
    let of = |path: &str| tool.parameters.pointer(path).unwrap()["description"].clone();
    assert_eq!(of("/properties/query"), "What for.\n\nIn words.");
    assert_eq!(of("/properties/options/items/properties/label"), "Its name.");
  }

  #[test]
  fn prompts_keep_the_end_of_a_value() {
    assert_eq!(whole("a\n\n".to_owned()), "a\n");
    assert!(!prompt!("instructions/agent").ends_with('\n'));
  }
}
