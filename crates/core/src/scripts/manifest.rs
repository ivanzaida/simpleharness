//! All of this is read before the person has allowed anything, so it is read as text.

use simpleharness_link::told;
use simpleharness_link::told::Told;

use super::literal::{Literal, Placed, Reader, Wrong};
use super::uses::{MOST, OfChat, OfProject, Pattern, Program, Secret, Uses};
use crate::settings::secrets::is_same_name;

const API: f64 = 1.0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
  pub description: String,
  pub input: String,
  pub uses: Uses,
}

#[derive(Debug, Default, PartialEq)]
pub struct Top {
  /// `None` if the file has none, or not in its place.
  pub manifest: Option<Manifest>,
  pub parts: Vec<(String, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unusable {
  pub why: Told,
  /// Both are empty unless the manifest could be read so far.
  pub description: String,
  pub input: String,
}

impl From<Told> for Unusable {
  fn from(why: Told) -> Self {
    Self {
      why,
      description: String::new(),
      input: String::new(),
    }
  }
}

impl Top {
  pub fn read(text: &str) -> Result<Self, Unusable> {
    let mut top = Self::default();
    let mut reader = Reader::new(text);
    loop {
      reader.skip();
      let mut ahead = reader.clone();
      match ahead.word() {
        Some("import") => match import(&mut ahead) {
          Some(parts) => top.parts.extend(parts),
          // The engine says better what is wrong there.
          None => return Ok(top),
        },
        Some("export") if begins(&mut ahead) => {
          top.manifest = Some(manifest(&mut ahead)?);
          return Ok(top);
        }
        // `"use strict"`, which every module is anyway.
        None if ahead.text().is_ok() && !ahead.goes_on() => {}
        _ => return Ok(top),
      }
      ahead.skip();
      while ahead.takes(";") {
        ahead.skip();
      }
      reader = ahead;
    }
  }
}

impl From<Wrong> for Unusable {
  fn from(Wrong { line, why }: Wrong) -> Self {
    told!("script.manifest", line = u64::from(line), why).into()
  }
}

fn import(reader: &mut Reader) -> Option<Vec<(String, u32)>> {
  let mut parts = Vec::new();
  reader.skip();
  if reader.clone().text().is_ok() {
    reader.text().ok()?;
    return Some(parts);
  }
  loop {
    reader.skip();
    if reader.takes("*") {
      reader.skip();
      reader.word().filter(|word| *word == "as")?;
      reader.skip();
      reader.word()?;
    } else if reader.takes("{") {
      loop {
        reader.skip();
        if reader.takes("}") {
          break;
        }
        let line = reader.line();
        let name = match reader.word() {
          Some(name) => name.to_owned(),
          None => reader.text().ok()?,
        };
        parts.push((name, line));
        reader.skip();
        if reader.clone().word() == Some("as") {
          reader.word();
          reader.skip();
          reader.word()?;
          reader.skip();
        }
        if !reader.takes(",") && !reader.clone().takes("}") {
          return None;
        }
      }
    } else {
      reader.word()?;
    }
    reader.skip();
    if !reader.takes(",") {
      break;
    }
  }
  reader.word().filter(|word| *word == "from")?;
  reader.skip();
  let from = reader.text().ok()?;
  Some(if from == "app" { parts } else { Vec::new() })
}

fn begins(reader: &mut Reader) -> bool {
  let mut is = |word| {
    reader.skip();
    reader.word() == Some(word)
  };
  let is_it = is("const") && is("manifest");
  reader.skip();
  is_it && reader.takes("=")
}

fn manifest(reader: &mut Reader) -> Result<Manifest, Unusable> {
  let value = reader.value()?;
  let end = reader.clone();
  if reader.goes_on() {
    return Err(end.wrong(told!("script.no_plain_value")).into());
  }
  // First, for a later version can have other fields, and others in these.
  if let Literal::Object(fields) = &value.value {
    let find = |wanted: &str| fields.iter().find(|(name, _)| name == wanted).map(|(_, field)| field);
    let text = |name: &str| match find(name).map(|field| &field.value) {
      Some(Literal::Text(text)) => text.clone(),
      _ => String::new(),
    };
    let api = find("api");
    match api.map(|api| &api.value) {
      Some(Literal::Number(API)) => {}
      Some(Literal::Number(newer)) if *newer > API => {
        return Err(Unusable {
          why: told!("script.newer"),
          description: text("description"),
          input: text("input"),
        });
      }
      _ => {
        let line = api.map_or(value.line, |api| api.line);
        let why = told!("script.no_api");
        return Err(Wrong { line, why }.into());
      }
    }
  }
  let mut fields = Fields::of(value, "manifest", &["api", "description", "input", "uses", "when"])?;
  let mut uses = fields.take("uses").map(self::uses).transpose()?.unwrap_or_default();
  if let Some(when) = fields.take("when") {
    let mut when = Fields::of(when, "when", &["agents"])?;
    if let Some(Placed { line, value }) = when.take("agents") {
      let Literal::Bool(agents) = value else {
        return Err(
          Wrong {
            line,
            why: told!("script.no_boolean", name = "agents"),
          }
          .into(),
        );
      };
      uses.agents = agents;
    }
  }
  Ok(Manifest {
    description: fields.text("description")?,
    input: fields.text("input")?,
    uses,
  })
}

fn uses(value: Placed) -> Result<Uses, Wrong> {
  let mut fields = Fields::of(value, "uses", &["chat", "chats", "project", "secrets"])?;
  let chat = fields.one_of("chat", &[("read", OfChat::Read), ("send", OfChat::Send)])?;
  let chats = fields.one_of("chats", &[("open", ())])?;
  let project = fields.take("project").map(|project| {
    let mut fields = Fields::of(project, "project", &["read", "write", "run"])?;
    Ok(OfProject {
      read: fields.list("read", Pattern::new)?,
      write: fields.list("write", Pattern::new)?,
      run: fields.list("run", Program::new)?,
    })
  });
  Ok(Uses {
    agents: false,
    chat,
    opens_chats: chats.is_some(),
    project: project.transpose()?,
    secrets: fields.take("secrets").map_or(Ok(Vec::new()), secrets)?,
  })
}

fn secrets(Placed { line, value }: Placed) -> Result<Vec<Secret>, Wrong> {
  let wrong = |line, why| Err(Wrong { line, why });
  let Literal::Object(all) = value else {
    return wrong(line, told!("script.no_object", name = "secrets"));
  };
  if all.len() > MOST {
    return wrong(line, told!("script.too_many_entries", name = "secrets", count = MOST));
  }
  let mut secrets: Vec<Secret> = Vec::new();
  for (name, Placed { line, value }) in all {
    let Literal::Text(purpose) = value else {
      return wrong(line, told!("script.no_text", name = shortened(&name)));
    };
    let secret = Secret::new(&name, &purpose).map_err(|why| Wrong { line, why })?;
    if secrets.iter().any(|other| is_same_name(&other.name, &name)) {
      return wrong(line, told!("script.named_twice", name));
    }
    secrets.push(secret);
  }
  Ok(secrets)
}

struct Fields(Vec<(String, Placed)>);

impl Fields {
  fn of(value: Placed, of: &str, known: &[&str]) -> Result<Self, Wrong> {
    let Placed { line, value } = value;
    let Literal::Object(all) = value else {
      let why = told!("script.no_object", name = of);
      return Err(Wrong { line, why });
    };
    if let Some((name, field)) = all.iter().find(|(name, _)| !known.contains(&&**name)) {
      let why = told!("script.unknown_field", name = shortened(name));
      return Err(Wrong { line: field.line, why });
    }
    Ok(Self(all))
  }

  fn take(&mut self, name: &str) -> Option<Placed> {
    let at = self.0.iter().position(|(own, _)| own == name)?;
    Some(self.0.swap_remove(at).1)
  }

  fn text(&mut self, name: &str) -> Result<String, Wrong> {
    match self.take(name) {
      Some(Placed {
        value: Literal::Text(text),
        ..
      }) => Ok(text),
      Some(Placed { line, .. }) => Err(Wrong {
        line,
        why: told!("script.no_text", name),
      }),
      None => Ok(String::new()),
    }
  }

  fn one_of<T: Copy>(&mut self, name: &str, all: &[(&str, T)]) -> Result<Option<T>, Wrong> {
    let Some(Placed { line, value }) = self.take(name) else {
      return Ok(None);
    };
    let is_it = |(word, _): &&(&str, T)| matches!(&value, Literal::Text(text) if text == word);
    match all.iter().find(is_it) {
      Some((_, meant)) => Ok(Some(*meant)),
      None => {
        let words: Vec<_> = all.iter().map(|(word, _)| format!("`\"{word}\"`")).collect();
        let why = told!("script.no_such_word", name, words = words.join(", "));
        Err(Wrong { line, why })
      }
    }
  }

  fn list<T>(&mut self, name: &str, read: fn(&str) -> Result<T, Told>) -> Result<Vec<T>, Wrong> {
    let Some(Placed { line, value }) = self.take(name) else {
      return Ok(Vec::new());
    };
    let Literal::List(items) = value else {
      let why = told!("script.no_list", name);
      return Err(Wrong { line, why });
    };
    if items.len() > MOST {
      let why = told!("script.too_many_entries", name, count = MOST);
      return Err(Wrong { line, why });
    }
    let items = items.into_iter().map(|Placed { line, value }| {
      let why = match value {
        Literal::Text(text) => match read(&text) {
          Ok(item) => return Ok(item),
          Err(why) => why,
        },
        _ => told!("script.no_list", name),
      };
      Err(Wrong { line, why })
    });
    items.collect()
  }
}

fn shortened(name: &str) -> String {
  name.chars().take(60).collect()
}

#[cfg(test)]
mod tests {
  use super::*;

  const CHANGELOG: &str = r#"
// .simpleharness/commands/changelog.js  ->  /changelog
import { args, chat, project, you } from "app";

export const manifest = {
  api: 1,
  description: "Prepares the notes for a new version",
  input: "patch, minor or major",
  uses: {
    chat: "send", // and with it read
    project: {
      read: ["docs/**", "*.toml"],
      write: ["CHANGELOG.md"],
      run: ["git log", "git tag"],
    },
  },
};

export default async function () {}
"#;

  fn read(text: &str) -> Result<Option<Manifest>, String> {
    let top = Top::read(text).map_err(|unusable| unusable.why.sentence)?;
    Ok(top.manifest)
  }

  fn with(fields: &str) -> Result<Option<Manifest>, String> {
    read(&format!("export const manifest = {{ api: 1,\n{fields} }};"))
  }

  #[track_caller]
  fn refuses(text: &str, line: u32, why: &str) {
    let said = format!("its manifest cannot be read, line {line}: {why}");
    assert_eq!(read(text), Err(said), "{text}");
  }

  #[test]
  fn script_manifest_is_read_as_it_stands_there() {
    for text in [
      CHANGELOG.to_owned(),
      CHANGELOG.replace('\n', "\r\n"),
      format!("\u{feff}\"use strict\";\n{CHANGELOG}"),
      CHANGELOG.replace("import {", "import \"./a.js\"\nimport b, * as c from './b.js';import {"),
    ] {
      let top = Top::read(&text).unwrap();
      let Manifest {
        description,
        input,
        uses,
      } = top.manifest.unwrap();
      assert_eq!(description, "Prepares the notes for a new version");
      assert_eq!(input, "patch, minor or major");
      assert_eq!(uses.chat, Some(OfChat::Send));
      let project = uses.project.unwrap();
      assert_eq!((project.read.len(), project.write.len(), project.run.len()), (2, 1, 2));
      let names: Vec<_> = top.parts.iter().map(|(name, _)| &**name).collect();
      assert_eq!(names, ["args", "chat", "project", "you"]);
    }
    let least = read("export const manifest={api:1}\nexport default () => 1");
    assert_eq!(least, Ok(Some(Manifest::default())));
  }

  #[test]
  fn script_without_a_manifest_at_its_top_has_none_here() {
    for text in [
      "",
      "export default () => 1;",
      "const manifest = {};",
      "export { x as manifest };",
      "export let manifest = { api: 1 };",
      "export const manifests = { api: 1 };",
      "export function manifest() {}",
      "// export const manifest = { api: 1 };",
      "/* export const manifest = { api: 1 }; */",
      "`\nexport const manifest = { api: 1 };\n`",
      "const x = 1;\nexport const manifest = { api: 1 };",
      "import(\"./a.js\");\nexport const manifest = { api: 1 };",
      "import.meta;\nexport const manifest = { api: 1 };",
      "\"a\" + b\nexport const manifest = { api: 1 };",
    ] {
      assert_eq!(read(text), Ok(None), "{text}");
    }
    // The engine ends the comment here as well, so this is no hidden one.
    let hidden = "// \u{2028}export const manifest = { api: 1 };";
    assert_eq!(read(hidden), Ok(Some(Manifest::default())));
  }

  #[test]
  fn script_manifest_with_code_in_it_is_refused_with_its_line() {
    let no_plain_value = "only plain values can stand in it, and no code";
    for (text, line) in [
      ("export const manifest = make();", 1),
      ("export const manifest = Object.freeze({ api: 1 });", 1),
      ("export const manifest = (() => ({ api: 1 }))();", 1),
      (
        "export const manifest = {\n  api: 1,\n  get uses() { return {}; },\n};",
        3,
      ),
      ("export const manifest = {\n  api: 1,\n  description: `a ${b}`,\n};", 3),
      ("export const manifest = {\n  api: 1,\n  ...rest\n};", 3),
      ("export const manifest = {\n  api: 1,\n  uses\n};", 3),
      ("export const manifest = { api: 1 }\n.uses;", 1),
      ("export const manifest = { api: 1 } || other;", 1),
      ("export const manifest = { api: 1 }, other = 2;", 1),
      ("export const manifest = { api: 1\n", 2),
    ] {
      refuses(text, line, no_plain_value);
    }
    refuses("export const manifest = [];", 1, "`manifest` has to be an object");
    refuses(
      "export const manifest = { api: 1, api: 1 };",
      1,
      "`api` stands in it twice",
    );
  }

  #[test]
  fn script_manifest_has_only_what_this_version_knows() {
    for (fields, why) in [
      ("name: \"a\"", "`name` is not known in this version"),
      ("when: { agents: 1 }", "`agents` has to be true or false"),
      ("when: { hidden: true }", "`hidden` is not known in this version"),
      ("__proto__: { uses: {} }", "`__proto__` is not known in this version"),
      ("constructor: 1", "`constructor` is not known in this version"),
      (
        "uses: { web: [\"api.github.com\"] }",
        "`web` is not known in this version",
      ),
      ("uses: { agents: 3 }", "`agents` is not known in this version"),
      (
        "uses: { project: { remove: [\"a\"] } }",
        "`remove` is not known in this version",
      ),
      ("uses: []", "`uses` has to be an object"),
      ("uses: { project: true }", "`project` has to be an object"),
      ("uses: { chat: true }", "`chat` can only be `\"read\"`, `\"send\"`"),
      ("uses: { chat: \"write\" }", "`chat` can only be `\"read\"`, `\"send\"`"),
      ("uses: { chats: \"read\" }", "`chats` can only be `\"open\"`"),
      (
        "uses: { project: { read: \"docs/**\" } }",
        "`read` has to be a list of texts",
      ),
      (
        "uses: { project: { run: [[\"git\"]] } }",
        "`run` has to be a list of texts",
      ),
      ("description: 1", "`description` has to be a text"),
      ("input: { bug: \"What\" }", "`input` has to be a text"),
    ] {
      let said = format!("its manifest cannot be read, line 2: {why}");
      assert_eq!(with(fields), Err(said), "{fields}");
    }
    let entries = |count: usize| format!("uses: {{ project: {{ read: [{}] }} }}", "\"a\",".repeat(count));
    assert!(with(&entries(12)).is_ok());
    let too_many = with(&entries(13)).unwrap_err();
    assert!(too_many.ends_with("`read` has more than 12 entries"), "{too_many}");
    let leads_out = with("uses: { project: { read: [\n\"docs/**\",\n\"../secrets\"] } }").unwrap_err();
    assert!(leads_out.contains("line 4: `../secrets` is no path"), "{leads_out}");
  }

  #[test]
  fn script_manifest_names_secrets_and_what_each_is_for() {
    let uses = "uses: { secrets: { GITHUB_TOKEN: \"publishes releases\", NPM_TOKEN: \"b\" } }";
    let secrets = with(uses).unwrap().unwrap().uses.secrets;
    let secrets: Vec<_> = secrets.iter().map(|secret| (&*secret.name, &*secret.purpose)).collect();
    assert_eq!(secrets, [("GITHUB_TOKEN", "publishes releases"), ("NPM_TOKEN", "b")]);
    for (secrets, why) in [
      ("[\"TOKEN\"]", "`secrets` has to be an object"),
      ("{ TOKEN: 1 }", "`TOKEN` has to be a text"),
      ("{ TOKEN: \"\" }", "`TOKEN` has to say"),
      ("{ TOKEN: \"a\\nb\" }", "`TOKEN` has to say"),
      ("{ TOKEN: \"a\\u202eb\" }", "`TOKEN` has to say"),
      ("{ \"A B\": \"a\" }", "A name has only letters"),
      ("{ LD_PRELOAD: \"a\" }", "`LD_PRELOAD` cannot be a secret"),
    ] {
      let said = with(&format!("uses: {{ secrets: {secrets} }}")).unwrap_err();
      assert!(said.contains(why), "{secrets}: {said}");
    }
    let many: String = (0..13).map(|number| format!("A{number}: \"a\",")).collect();
    let said = with(&format!("uses: {{ secrets: {{ {many} }} }}")).unwrap_err();
    assert!(said.contains("more than 12 entries"), "{said}");
  }

  #[test]
  fn script_manifest_says_for_which_version_it_is() {
    for newer in ["api: 2", "api: 2, uses: { anything: 1 }", "secret: { a: 1 }, api: 1.5"] {
      let read = read(&format!("export const manifest = {{ {newer} }};"));
      assert_eq!(read, Err("made for a newer version".into()));
    }
    for api in ["", "api: 0", "api: \"1\"", "api: true", "api: 0.5"] {
      let text = format!("export const manifest = {{ {api} }};");
      refuses(&text, 1, "it has to say `api: 1`");
    }
  }

  #[test]
  fn script_imports_are_known_with_their_lines() {
    let text = "import {\n  args as a, // one\n  \"web\" as w,\n  project\n} from 'app'\nimport { b } from \"./b.js\";";
    let top = Top::read(text).unwrap();
    let parts: Vec<_> = top.parts.iter().map(|(name, line)| (&**name, *line)).collect();
    assert_eq!(parts, [("args", 2), ("web", 3), ("project", 4)]);
  }
}
