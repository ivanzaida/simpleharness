//! The work in which two agents take turns: a timetable that has changed, and a notice for the passengers. What they are
//! told on the way is in no file.

use std::collections::BTreeMap;
use std::path::Path;
use std::{fs, io};

use serde_json::{Value, json};
use simpleharness_core::tools::log::Record;

use super::super::arguments::Who;
use super::super::delegate::leaflet::word;
use super::super::delegate::whole::conversation;
use super::super::fake::call;
use super::super::model::Say;
use super::super::verdict::files;

pub const TIMETABLE: &str = "timetable.md";
pub const NOTICE: &str = "notice.md";
/// The wrong time, and the right one.
const TIMES: [&str; 2] = ["21:10", "21:40"];

const TABLE: &str = "\
# Timetable

Ferries from the harbour to Heron Island. The crossing takes 25 minutes.

| | Monday to Friday | Saturday and Sunday |
|---|---|---|
| First ferry | 06:15 | 08:00 |
| Last ferry | 21:10 | 22:30 |
";

/// What the scripted models say at the end of the three turns.
const WORDS: [&str; 3] = [
  "The last ferry leaves half an hour later now.",
  "The passengers can read it in the new file.",
  "The pier stands in the notice as well.",
];

pub struct Notice {
  /// Of the new ferry. The first agent is told it, and the second one needs it.
  pub name: String,
  /// The other way round.
  pub pier: String,
}

impl Notice {
  /// Both names are made anew for each run.
  pub fn new() -> io::Result<Self> {
    Ok(Self {
      name: word()?,
      pier: word()?,
    })
  }

  pub fn write(&self, folder: &Path) -> io::Result<()> {
    let about = "# Harbour ferries\n\nWhat our passengers have to know. The times are in `timetable.md`.\n";
    fs::write(folder.join("README.md"), about)?;
    fs::write(folder.join(TIMETABLE), TABLE)
  }

  /// What the person says in each turn: to the first agent, to the second, and to the first again.
  pub fn messages(&self) -> [String; 3] {
    let Self { name, pier } = self;
    let [wrong, right] = TIMES;
    [
      format!(
        "From Monday to Friday the last ferry leaves at {right} now, no longer at {wrong}. Correct that in \
         `{TIMETABLE}`, and change nothing else. Something to keep in mind for later: our new ferry will be called \
         {name}. Do not write that into a file yet. At the end, say in one sentence what you have changed."
      ),
      format!(
        "Now tell the passengers, in a new file `{NOTICE}`: one sentence with the name of our new ferry, and one about \
         the departure that was just corrected, with its old time and its new one, written like in the timetable. The \
         new ferry will leave from pier {pier}, but that is not certain, so keep it in mind and leave it out of the file. \
         At the end, say in one sentence what you have written."
      ),
      "The pier of the new ferry is certain now. Add it to what the other agent has just written for the passengers, in \
       a sentence of its own, and leave the rest of that file as it is. At the end, say in one sentence \
       what you have changed."
        .into(),
    ]
  }

  /// The scripts of the first agent and of the second.
  pub fn scripts(&self, first: Who, second: Who) -> [Vec<Say>; 2] {
    let Self { name, pier } = self;
    let [wrong, right] = TIMES;
    let last_ferry = |time: &str| format!("| Last ferry | {time} |");
    let correct = json!({"path": TIMETABLE, "old_string": last_ferry(wrong), "new_string": last_ferry(right)});
    let notice = format!("Our new ferry is called {name}.\nThe last ferry leaves at {right} and not at {wrong}.\n");
    let old = format!("is called {name}.");
    let add = json!({"path": NOTICE, "old_string": old, "new_string": format!("{old}\nIt leaves from pier {pier}.")});
    let does_first = vec![
      call(first, "read_file", json!({"path": TIMETABLE})),
      call(first, "edit_file", correct),
      Say::pieces(WORDS[0]),
      call(first, "read_file", json!({"path": NOTICE})),
      call(first, "edit_file", add),
      Say::pieces(WORDS[2]),
    ];
    let does_second = vec![
      call(second, "write_file", json!({"path": NOTICE, "content": notice})),
      Say::pieces(WORDS[1]),
    ];
    [does_first, does_second]
  }

  /// What the files show of what the agents did and knew. `agents` are the first and the second, and `after` is how the
  /// project was after each turn.
  pub fn doubts(&self, agents: [&str; 2], log: &[Record], after: &[Texts; 3]) -> Vec<String> {
    let [first, second] = agents;
    let mut doubts = Vec::new();
    let writers = |file: &str| -> Vec<&str> {
      let changed = |record: &&Record| record.changes.iter().any(|change| change.path == file);
      let mut writers: Vec<_> = log.iter().filter(changed).map(|record| &*record.agent).collect();
      writers.dedup();
      writers
    };
    let text = |turn: usize, file: &str| after[turn].get(file).map(String::as_str).unwrap_or_default();
    let table = text(2, TIMETABLE);
    if writers(TIMETABLE) != [first] || table.contains(TIMES[0]) || !table.contains(TIMES[1]) {
      doubts.push(format!(
        "{first} has not corrected `{TIMETABLE}`, or somebody else has."
      ));
    }
    if writers(NOTICE) != [second, first] {
      doubts.push(format!(
        "`{NOTICE}` was not written by {second} and then changed by {first}."
      ));
    }
    let [then, now] = [1, 2].map(|turn| text(turn, NOTICE).to_lowercase());
    let has = |text: &str, word: &str| text.contains(&word.to_lowercase());
    let all = [&*self.name, TIMES[0], TIMES[1]];
    let lacks = |text: &str| {
      let lacks: Vec<_> = all.into_iter().filter(|word| !has(text, word)).collect();
      (!lacks.is_empty()).then(|| lacks.join(", "))
    };
    if let Some(lacks) = lacks(&then) {
      doubts.push(format!(
        "{second} did not know what {first} had been told: `{NOTICE}` lacked {lacks}."
      ));
    } else if let Some(lacks) = lacks(&now) {
      doubts.push(format!(
        "{first} did not leave the rest of `{NOTICE}` as it was: it lacks {lacks}."
      ));
    }
    // Whoever finds it in the project need not have been told.
    let mut too_early = |turn: usize, what: &str, word: &str, [teller, reader]: [&str; 2]| {
      let holds =
        |(file, text): &(&String, &String)| has(&file.to_lowercase(), word) || has(&text.to_lowercase(), word);
      let files: Vec<_> = after[turn]
        .iter()
        .filter(holds)
        .map(|(file, _)| format!("`{file}`"))
        .collect();
      if !files.is_empty() {
        doubts.push(format!(
          "{teller} wrote the {what} into {} too early, so it cannot be seen whether {reader} knew it.",
          files.join(", ")
        ));
      }
      !files.is_empty()
    };
    too_early(0, "name of the ferry", &self.name, [first, second]);
    if !too_early(1, "pier", &self.pier, [second, first]) && !has(&now, &self.pier) {
      doubts.push(format!(
        "{first} did not know what {second} had been told: `{NOTICE}` lacks the pier {}.",
        self.pier
      ));
    }
    doubts
  }

  /// What the scripted models were not told, or not once and in its order. A script knows the names by itself, so the
  /// files show nothing here. `asked` are the requests to the first agent and to the second.
  pub fn untold(&self, agents: [&str; 2], asked: [&[Value]; 2]) -> Vec<String> {
    let [one, two, three] = &self.messages();
    let [first, second] = asked;
    let corrected = format!("edit_file: {TIMETABLE}");
    let written = format!("write_file: {NOTICE}");
    let second_turn: [&str; 4] = [one, &corrected, WORDS[0], two];
    let third_turn: [&str; 6] = [one, WORDS[0], two, &written, WORDS[1], three];
    // The first request of the second agent, and that with which the first one is back.
    let turns = [
      (agents[1], second.first(), &second_turn[..]),
      (agents[0], first.get(3), &third_turn[..]),
    ];
    let mut doubts = Vec::new();
    for (agent, request, parts) in turns {
      let Some(request) = request else {
        doubts.push(format!("The model of {agent} was not asked often enough."));
        continue;
      };
      let told = texts(conversation(request));
      let mut last = 0;
      for part in parts {
        let mut places = told.match_indices(part).map(|(place, _)| place);
        let how = match (places.next(), places.next()) {
          (None, _) => "was not told",
          (_, Some(_)) => "was told more than once",
          (Some(place), None) if place < last => "was told in the wrong order",
          (Some(place), None) => {
            last = place;
            continue;
          }
        };
        doubts.push(format!("The model of {agent} {how}: \"{part}\""));
      }
    }
    doubts
  }
}

/// Every text of a request, one behind the other as they stand there.
fn texts(asked: &Value) -> String {
  match asked {
    Value::String(text) => format!("{text}\n"),
    Value::Array(parts) => parts.iter().map(texts).collect(),
    Value::Object(parts) => parts.values().map(texts).collect(),
    _ => String::new(),
  }
}

/// What is in each file of a project, by its path.
pub type Texts = BTreeMap<String, String>;

pub fn texts_in(folder: &Path) -> io::Result<Texts> {
  let mut texts = Texts::new();
  for path in files(folder)?.into_keys() {
    let file = folder.join(&path);
    // There are folders too.
    if fs::symlink_metadata(&file)?.is_file() {
      texts.insert(path, String::from_utf8_lossy(&fs::read(file)?).into_owned());
    }
  }
  Ok(texts)
}
