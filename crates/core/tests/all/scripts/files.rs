use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use simpleharness_core::scripts::find::{Folder, Found, Loaded, offered};
use simpleharness_core::tools::path::OwnData;
use simpleharness_link::commands::{Offered, Whose};
use tempfile::TempDir;

use crate::support::files::junction;
use crate::support::files::native;
use crate::support::work::thread_time;

const COMMANDS: &str = "app/.simpleharness/commands";

struct Place(TempDir);

impl Place {
  fn new(files: &[(&str, &str)]) -> Self {
    let place = Self(tempfile::tempdir().unwrap());
    for folder in ["app", "home", "data", "elsewhere"] {
      fs::create_dir(place.path(folder)).unwrap();
    }
    for (name, text) in files {
      place.write(&format!("{COMMANDS}/{name}"), text);
    }
    place
  }

  fn path(&self, path: &str) -> PathBuf {
    let folder = self.0.path().canonicalize().unwrap();
    folder.join(native(path))
  }

  fn shown(&self, path: &str) -> String {
    self.path(path).to_str().unwrap().trim_start_matches(r"\\?\").to_owned()
  }

  fn write(&self, path: &str, text: impl AsRef<[u8]>) {
    let path = self.path(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
  }

  fn folder(&self) -> Option<Folder> {
    Folder::of_project(&self.path("app"), Some(&OwnData::new(self.path("data"), Vec::new())))
  }

  fn offered(&self) -> Vec<Offered> {
    offered(
      &self.path("app"),
      Some(&OwnData::new(self.path("data"), Vec::new())),
      Some(&self.path("home")),
    )
  }

  fn load(&self, name: &str) -> Result<Loaded, String> {
    self.folder().unwrap().load(name).map_err(|why| why.sentence)
  }
}

const DOES_NOTHING: &str = "export default function () {}";

fn with_manifest(uses: &str) -> String {
  format!("export const manifest = {{\n  api: 1,\n  uses: {{ {uses} }},\n}};\nexport default async () => {{}};")
}

#[test]
fn script_is_the_same_whatever_the_ends_of_its_lines() {
  let place = Place::new(&[
    ("a.js", "import './b.js';\nexport default () => `\n`;"),
    ("b.js", "1;\n2;"),
  ]);
  let before = place.load("a").unwrap();
  place.write(
    &format!("{COMMANDS}/a.js"),
    "import './b.js';\r\nexport default () => `\r\n`;",
  );
  place.write(&format!("{COMMANDS}/b.js"), "1;\r\n2;");
  let after = place.load("a").unwrap();
  assert_eq!((after.hash(), after.code), (before.hash(), before.code));
}

#[test]
fn script_is_offered_with_what_its_manifest_says_and_whose_it_is() {
  let place = Place::new(&[
    ("standup.js", DOES_NOTHING),
    (
      "changelog.js",
      "import { chat } from 'app';\nexport const manifest = {\n  api: 1, description: 'Prepares\\u202e the notes',\n  \
       input: 'patch,\\nminor',\n  uses: { chat: 'send' } };\nexport default () => {};",
    ),
    ("notes.txt", "no command"),
    ("app.d.ts", "declare module 'app' {}"),
    ("sub/hidden.js", DOES_NOTHING),
  ]);
  place.write("home/.simpleharness/commands/standup.js", DOES_NOTHING);
  let offered = place.offered();
  let shown: Vec<_> = offered
    .iter()
    .map(|one| (&*one.name, &*one.description, &*one.input, one.whose.clone()))
    .collect();
  let expected = [
    ("changelog", "Prepares the notes", "patch, minor", Whose::Project),
    ("standup", "", "", Whose::Project),
    ("standup", "", "", Whose::Person),
  ];
  assert_eq!(shown, expected);
  assert!(
    offered.iter().all(|one| one.is_script && one.why_not.is_none()),
    "{offered:?}"
  );
  assert_eq!(offered[1].file, place.shown(&format!("{COMMANDS}/standup.js")));
  assert_eq!(offered[2].file, place.shown("home/.simpleharness/commands/standup.js"));
}

#[test]
fn script_that_cannot_be_used_says_why() {
  let newer = "export const manifest = { api: 2, uses: { web: ['a'] } }; export default () => {};";
  let manifest = |uses: &str| with_manifest(uses);
  for (name, text, why) in [
    ("a.js", "", "it has no `export default function`"),
    ("a.js", "export default (", "`a.js`, line 1: "),
    (
      "a.js",
      "\n\nexport default () => { let; let a; let a; }",
      "`a.js`, line 3: ",
    ),
    (
      "a.js",
      "export function main() {}",
      "it has no `export default function`",
    ),
    ("a.js", newer, "made for a newer version"),
    (
      "a.js",
      &manifest("chat: read"),
      "its manifest cannot be read, line 3: only plain values",
    ),
    (
      "a.js",
      &manifest("web: ['a']"),
      "its manifest cannot be read, line 3: `web` is not known",
    ),
    (
      "a.js",
      "const manifest = { api: 1 };\nexport { manifest };\nexport default () => {};",
      "its manifest has to stand at the top",
    ),
    (
      "a.js",
      "const x = {};\nexport { x as manifest };\nexport default () => {};",
      "its manifest has to stand at the top",
    ),
    (
      "a.js",
      "export * from './b.js';\nexport default () => {};",
      "`b.js` is not there",
    ),
    (
      "a.js",
      "export const manifest = { api: 1 };\nexport const manifest = { api: 1 };",
      "`a.js`, line 2: ",
    ),
    (
      "a.js",
      "import { project } from 'app';\nexport default () => {};",
      "it imports `project` from `app` in line 1, which its manifest does not name",
    ),
    (
      "a.js",
      "\nimport { web } from 'app';\nexport default () => {};",
      "it imports `web` from `app` in line 2, which is not there in this version",
    ),
    (
      "a.js",
      "const a = 1;\nimport { chats } from 'app';\nexport default () => {};",
      "it imports `chats` from `app`, which its manifest does not name",
    ),
    ("a.js", "import './b.js'; export default 1;", "`b.js` is not there"),
    (
      "a.js",
      "import fs from 'fs'; export default 1;",
      "`a.js` imports `fs`, and a command can import only",
    ),
    (
      "a.js",
      "import x from './data.json'; export default 1;",
      "`a.js` imports `./data.json`",
    ),
    (
      "a.js",
      "import x from '../../../elsewhere/x.js'; export default 1;",
      "`a.js` imports `../../../elsewhere/x.js`, which is not in",
    ),
    (
      "a.js",
      "import x from './../commands/b.js'; export default 1;",
      "`a.js` imports",
    ),
    (
      "a.js",
      "import { b } from './a.js'; export default 1;",
      "it imports `b`, and `a.js` has nothing of that name",
    ),
    ("Release.JS", DOES_NOTHING, "its name has other signs"),
    ("Release.js", DOES_NOTHING, "its name has other signs"),
    ("release.JS", DOES_NOTHING, "its name has other signs"),
    ("two words.js", DOES_NOTHING, "its name has other signs"),
    ("r\u{435}lease.js", DOES_NOTHING, "its name has other signs"),
    ("a_b.js", DOES_NOTHING, "its name has other signs"),
    ("-a.js", DOES_NOTHING, "its name has other signs"),
    ("a.min.js", DOES_NOTHING, "its name has other signs"),
    (".js", DOES_NOTHING, "its name has other signs"),
    ("aux.js", DOES_NOTHING, "Windows keeps this name for a device"),
    ("con.js", DOES_NOTHING, "Windows keeps this name for a device"),
    ("lpt1.js", DOES_NOTHING, "Windows keeps this name for a device"),
  ] {
    let place = Place(tempfile::tempdir().unwrap());
    fs::create_dir_all(place.path(COMMANDS)).unwrap();
    // As a path with this in front, any name is one for Windows.
    fs::write(place.path(COMMANDS).join(name), text).unwrap();
    let offered = offered(&place.path("app"), None, None);
    let [one] = &offered[..] else {
      panic!("{name}: {offered:?}")
    };
    let said = &one
      .why_not
      .as_ref()
      .unwrap_or_else(|| panic!("{name}: {text}"))
      .sentence;
    assert!(said.starts_with(why), "{text}\n{said}");
    assert!(one.description.is_empty() && one.input.is_empty());
  }
}

#[test]
fn script_that_cannot_be_used_still_says_what_it_is_for() {
  let place = Place::new(&[
    (
      "elder.js",
      "export const manifest = { api: 1, description: 'Greets', uses: { chat: 'send' } };\nimport './gone.js';\nexport \
       default () => {};",
    ),
    (
      "half.js",
      "export const manifest = { api: 1, description: 'Greets', input: 'a name' };\nexport const a = 1;",
    ),
    (
      "notes.js",
      "export const manifest = { api: 2, description: 'Writes the notes\\nof the week', input: 'a day', uses: { agents: 3 \
       } };\nimport { agent } from 'app';\nexport default () => {};",
    ),
    (
      "odd.js",
      "export const manifest = { api: 2, description: { en: 'Greets' }, input: ['a'] };\nexport default () => {};",
    ),
    (
      "sly.js",
      "export const manifest = { api: 2, description: 'Greets', input: `a${1}` };\nexport default () => {};",
    ),
  ]);
  let offered = place.offered();
  let said: Vec<_> = offered
    .iter()
    .map(|one| {
      let why = &one.why_not.as_ref().unwrap().sentence;
      (&*one.name, &*one.description, &*one.input, &**why)
    })
    .collect();
  let newer = "made for a newer version";
  assert_eq!(
    said,
    [
      ("elder", "Greets", "", "`gone.js` is not there"),
      ("half", "Greets", "a name", "it has no `export default function`"),
      ("notes", "Writes the notes of the week", "a day", newer),
      ("odd", "", "", newer),
      (
        "sly",
        "",
        "",
        "its manifest cannot be read, line 1: only plain values can stand in it, and no code"
      ),
    ]
  );
}

#[test]
fn script_file_is_read_in_utf_8_alone_and_not_beyond_a_megabyte() {
  let place = Place::new(&[]);
  let wide = |text: &str| -> Vec<u8> {
    let units = std::iter::once(0xfeff).chain(text.encode_utf16());
    units.flat_map(u16::to_le_bytes).collect()
  };
  let large = |bytes: usize| format!("{DOES_NOTHING}//{}", "x".repeat(bytes)).into_bytes();
  let marked = format!("\u{feff}{}", with_manifest("chat: 'read'").replace('\n', "\r\n"));
  for (bytes, why) in [
    (marked.into_bytes(), None),
    (large(900_000), None),
    (wide(DOES_NOTHING), Some("`a.js` is not UTF-8 text")),
    (
      b"export default () => '\xe9';".to_vec(),
      Some("`a.js` is not UTF-8 text"),
    ),
    (large(1 << 20), Some("it is larger than 1 MB, with all that it imports")),
    (
      large(10 << 20),
      Some("it is larger than 1 MB, with all that it imports"),
    ),
  ] {
    place.write(&format!("{COMMANDS}/a.js"), bytes);
    let loaded = place.load("a");
    assert_eq!(loaded.map(drop).err().as_deref(), why);
  }
  let half = "x".repeat(600_000);
  place.write(
    &format!("{COMMANDS}/a.js"),
    format!("import './b.js';{DOES_NOTHING}//{half}"),
  );
  place.write(&format!("{COMMANDS}/b.js"), format!("//{half}"));
  assert!(place.load("a").unwrap_err().starts_with("it is larger than 1 MB"));
}

#[test]
fn script_is_read_with_all_that_it_imports_and_nothing_of_it_runs() {
  let place = Place::new(&[
    (
      "a.js",
      "import { b } from './lib/b.js';\nimport { args } from 'app';\nexport const name = 'a';\nwhile (true) {}\nexport \
       default () => b;",
    ),
    (
      "lib/b.js",
      "import { name } from '../a.js';\nimport c from './deeper/c.js';\nexport const b = () => name + c;",
    ),
    (
      "lib/deeper/c.js",
      "import '../b.js';\nthrow new Error('it ran');\nexport default 1;",
    ),
    ("lib/unused.js", "export default (;"),
  ]);
  let loaded = place.load("a").unwrap();
  let names: Vec<_> = loaded.code.iter().map(|file| &*file.name).collect();
  assert_eq!(names, ["a.js", "lib/b.js", "lib/deeper/c.js"]);
  assert_eq!(loaded.file, place.shown(&format!("{COMMANDS}/a.js")));
  let before = loaded.hash();
  assert_eq!(place.load("a").unwrap().hash(), before);
  place.write(
    &format!("{COMMANDS}/lib/deeper/c.js"),
    "import '../b.js';\nexport default 2;",
  );
  assert_ne!(place.load("a").unwrap().hash(), before);

  let many: Vec<_> = (0..60)
    .map(|at| (format!("m{at}.js"), format!("import './m{}.js';", at + 1)))
    .collect();
  let place = Place::new(&many.iter().map(|(name, text)| (&**name, &**text)).collect::<Vec<_>>());
  let why = place.load("m0").unwrap_err();
  assert!(
    why.contains("more than 50 files") || why.contains("too deeply"),
    "{why}"
  );
}

#[test]
fn script_that_only_others_import_is_no_command() {
  let place = Place::new(&[
    (
      "tidy.js",
      "import { a } from './lib.js';\nimport main from './standup.js';\nexport default () => a;",
    ),
    ("lib.js", "export const a = 1;"),
    ("standup.js", DOES_NOTHING),
    ("alone.js", "export const a = 1;"),
  ]);
  let offered = place.offered();
  let names: Vec<_> = offered.iter().map(|one| (&*one.name, one.why_not.is_some())).collect();
  assert_eq!(names, [("alone", true), ("standup", false), ("tidy", false)]);
}

#[test]
fn script_folder_that_is_a_link_or_has_one_brings_in_nothing_from_elsewhere() {
  let place = Place::new(&[("a.js", "import x from './more/x.js';\nexport default () => x;")]);
  place.write("elsewhere/x.js", "export default 'LIGHTHOUSE';");
  place.write("app/src/x.js", DOES_NOTHING);
  junction(&place.path(&format!("{COMMANDS}/more")), &place.path("elsewhere"));
  assert_eq!(
    place.load("a").unwrap_err(),
    "`more/x.js` is not in the folder of the commands"
  );

  for target in ["elsewhere", "app/src"] {
    let place = Place::new(&[]);
    place.write("elsewhere/x.js", DOES_NOTHING);
    place.write("app/src/x.js", DOES_NOTHING);
    fs::create_dir(place.path("app/.simpleharness")).unwrap();
    junction(&place.path(COMMANDS), &place.path(target));
    assert!(place.folder().is_none(), "{target}");
    assert!(place.offered().is_empty());
  }
  let place = Place::new(&[]);
  place.write("elsewhere/commands/x.js", DOES_NOTHING);
  junction(&place.path("app/.simpleharness"), &place.path("elsewhere"));
  assert!(place.offered().is_empty());

  // The person's own can lie wherever they keep such things.
  let place = Place::new(&[]);
  place.write("elsewhere/mine/tidy.js", DOES_NOTHING);
  fs::create_dir(place.path("home/.simpleharness")).unwrap();
  junction(
    &place.path("home/.simpleharness/commands"),
    &place.path("elsewhere/mine"),
  );
  assert_eq!(place.offered().len(), 1);
}

#[test]
fn script_file_that_is_named_like_keys_is_not_read() {
  let place = Place::new(&[
    ("a.js", "import './.env.js';\nexport default () => {};"),
    (".env.js", "KEY = 1"),
  ]);
  assert_eq!(place.load("a").unwrap_err(), "it is called like a file with keys");
}

#[test]
fn script_folder_of_the_person_as_a_project_has_each_command_once() {
  let place = Place::new(&[]);
  place.write("home/.simpleharness/commands/tidy.js", DOES_NOTHING);
  let home = place.path("home");
  let all = offered(&home, None, Some(&home));
  assert_eq!(all.len(), 1);
  assert_eq!(all[0].whose, Whose::Project, "whoever asks again after each change");
}

#[test]
fn script_folder_with_hundreds_of_them_is_looked_through_in_a_moment() {
  let place = Place::new(&[]);
  let text = with_manifest("chat: 'read', project: { read: ['docs/**'] }");
  for at in 0..500 {
    place.write(&format!("{COMMANDS}/c{at}.js"), &text);
  }
  // What this thread worked, and not how long other programs made it wait.
  let begun = thread_time();
  let all: Vec<Found> = place.folder().unwrap().all();
  assert_eq!(all.len(), 500);
  assert!(all.iter().all(|found| found.loaded.is_ok()));
  let took = thread_time() - begun;
  assert!(took < Duration::from_secs(10), "{took:?}");
}
