use std::path::Path;
use std::{fs, io};

use serde_json::{Value, json};

use super::super::apps::{App, Small};
use super::{FIND, Task, has_text};

const FORM: Small = Small {
  name: "Berth Form",
  source: include_str!("../small/berth_form.cs"),
  libraries: &["System.Web.Extensions.dll"],
};
const APP: &str = "app";
const SENT: &str = "app/sent.jsonl";

fn form(folder: &Path) -> App {
  App::small(&FORM, &folder.join(APP))
}

pub struct FillIn;

fn filled_in() -> Value {
  json!({
    "Name": "Ada Lindqvist",
    "Boat": "Sturmvogel II",
    "Town": "Föhr",
    "Telephone": "+49 4681 5530-17",
    "Berth": "",
    "From": "2027-03-14",
    "Kind": "Family",
    "Key to the boathouse": true,
    "Berth in winter": true,
    "Newsletter by post": false,
  })
}

/// The date offers nothing that could be set. It is the control behind the last text, and `tab` puts the first of its three
/// parts in focus.
const FILL_IN: &str = r#"
const win = computer.open(APP).window();
for (const [name, value] of Object.entries(TEXTS)) named(win, name, (control) => win.set(control, value));
named(win, "Berth", (control) => win.click(control));
win.key("tab");
for (const part of DATE.split("-")) {
  win.type(part);
  win.key("right");
}
named(win, "Kind", (control) => win.set(control, KIND));
for (const name of PRESS) named(win, name, (control) => win.press(control));
win.waitFor({ text: "Sent." }, 60);
return "sent";
"#;

impl Task for FillIn {
  fn name(&self) -> &'static str {
    "Form: fill it in and send it"
  }

  fn apps(&self, folder: &Path) -> Vec<App> {
    vec![form(folder)]
  }

  fn prepare(&self, folder: &Path) -> io::Result<()> {
    fs::create_dir(folder.join(APP))
  }

  fn wants(&self, _: &Path) -> String {
    let form = filled_in();
    let text = |name: &str| form[name].as_str().unwrap_or_default().to_owned();
    format!(
      "Fill in the form for {} from {}, whose boat is the {}. The telephone is {}. Leave `Berth` empty, for the harbour gives \
       that out. It is for a family and begins on 14 March 2027. They want the key to the boathouse and a berth in winter, and \
       no newsletter. Then send it, once.",
      text("Name"),
      text("Town"),
      text("Boat"),
      text("Telephone")
    )
  }

  fn judge(&self, folder: &Path, _: &str) -> Result<(), String> {
    let sent = fs::read_to_string(folder.join(SENT)).map_err(|_| "The form was not sent.")?;
    let sent: Vec<Value> = sent
      .lines()
      .filter_map(|line| serde_json::from_str(line).ok())
      .collect();
    let [form] = &*sent else {
      return Err(format!("The form was sent {} times.", sent.len()));
    };
    let expected = filled_in();
    let fields = expected.as_object().into_iter().flatten();
    let wrong: Vec<_> = fields
      .filter(|(name, value)| form[name.as_str()] != **value)
      .map(|(name, _)| format!("`{name}`"))
      .collect();
    match wrong.is_empty() {
      true => Ok(()),
      false => Err(format!("In the form that was sent is wrong: {}.", wrong.join(", "))),
    }
  }

  fn script(&self, folder: &Path) -> Option<String> {
    let form = filled_in();
    let texts: Value = ["Name", "Boat", "Town", "Telephone"]
      .into_iter()
      .map(|name| (name.to_owned(), form[name].clone()))
      .collect::<serde_json::Map<_, _>>()
      .into();
    let press = json!(["Key to the boathouse", "Berth in winter", "Newsletter by post", "Send"]);
    let (date, kind) = (&form["From"], &form["Kind"]);
    let app = self::form(folder).in_a_script();
    Some(format!(
      "{FIND}const APP = {app};\nconst TEXTS = {texts};\nconst DATE = {date};\nconst KIND = {kind};\nconst PRESS = {press};\n{FILL_IN}"
    ))
  }
}

pub struct Carry;

const SHOWN: [(&str, &str); 5] = [
  ("Name", "Ruben Oosterhof"),
  ("Boat", "Noordster 88"),
  ("Town", "Harlingen"),
  ("Telephone", "+31 517 4400-62"),
  ("Berth", "C-117/b"),
];

fn carried() -> String {
  SHOWN.iter().map(|(name, value)| format!("{name}: {value}\n")).collect()
}

impl Task for Carry {
  fn name(&self) -> &'static str {
    "Form and Notepad: carry five values over"
  }

  fn apps(&self, folder: &Path) -> Vec<App> {
    vec![form(folder), App::notepad(None)]
  }

  fn prepare(&self, folder: &Path) -> io::Result<()> {
    let values: serde_json::Map<_, _> = SHOWN
      .iter()
      .map(|(name, value)| ((*name).to_owned(), json!(value)))
      .collect();
    fs::create_dir(folder.join(APP))?;
    fs::write(folder.join(APP).join("values.json"), Value::from(values).to_string())
  }

  fn wants(&self, folder: &Path) -> String {
    let names: Vec<_> = SHOWN.iter().map(|(name, _)| format!("`{name}`")).collect();
    format!(
      "The form shows somebody's berth. Write its first five values, {}, into Notepad, each in a line of its own with its name \
       and a colon in front, like `Name: Ada`, in that order and exactly as they stand in the form. Save that as `{}`. Change \
       nothing in the form and do not send it.",
      names.join(", "),
      folder.join("berth.txt").display()
    )
  }

  fn judge(&self, folder: &Path, _: &str) -> Result<(), String> {
    if folder.join(SENT).exists() {
      return Err("The form was sent, and it should not be.".into());
    }
    has_text(folder, "berth.txt", &carried())
  }

  fn covers_the_first(&self) -> bool {
    true
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn judge(sent: &[Value]) -> Result<(), String> {
    let folder = tempfile::tempdir().unwrap();
    FillIn.prepare(folder.path()).unwrap();
    if !sent.is_empty() {
      let lines: String = sent.iter().map(|form| format!("{form}\n")).collect();
      fs::write(folder.path().join(SENT), lines).unwrap();
    }
    FillIn.judge(folder.path(), "Done.")
  }

  fn with(name: &str, value: Value) -> Value {
    let mut form = filled_in();
    form[name] = value;
    form
  }

  #[test]
  fn prove_computer_wants_the_form_sent_once_and_right() {
    assert_eq!(judge(&[filled_in()]), Ok(()));
    assert!(judge(&[]).unwrap_err().contains("not sent"));
    assert!(judge(&[filled_in(), filled_in()]).unwrap_err().contains("2 times"));
    // It is ticked from the beginning, and the date stands on today.
    let wrong = judge(&[with("Newsletter by post", json!(true))]).unwrap_err();
    assert!(
      wrong.contains("`Newsletter by post`") && !wrong.contains("Kind"),
      "{wrong}"
    );
    assert!(
      judge(&[with("From", json!("2026-12-24"))])
        .unwrap_err()
        .contains("`From`")
    );
    assert!(judge(&[with("Town", json!("Fohr"))]).unwrap_err().contains("`Town`"));
  }

  #[test]
  fn prove_computer_wants_all_five_values_carried_over() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    Carry.prepare(folder).unwrap();
    assert!(Carry.judge(folder, "Done.").unwrap_err().contains("no `berth.txt`"));
    let judge = |text: &str| {
      fs::write(folder.join("berth.txt"), text).unwrap();
      Carry.judge(folder, "Done.")
    };
    assert_eq!(judge(&carried().replace('\n', "\r\n")), Ok(()));
    assert!(
      judge(&carried().replace("C-117/b", "C-117"))
        .unwrap_err()
        .contains("line 5")
    );
    assert!(judge(&carried().replace("Boat: ", "")).unwrap_err().contains("line 2"));
    fs::write(folder.join(SENT), "{}\n").unwrap();
    assert!(judge(&carried()).unwrap_err().contains("was sent"));
  }
}
