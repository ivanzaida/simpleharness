//! The work that is handed on: a leaflet about ferry lines, for which somebody has to go through a file for each line.

use std::path::Path;
use std::{fs, io};

use serde_json::{Value, json};
use simpleharness_core::tools::log::Record;
use tokio_util::sync::CancellationToken;

use super::super::arguments::Who;
use super::super::fake::call;
use super::super::model::Say;
use super::whole::conversation;

/// What the helper writes, and then the agent.
const LIST: &str = "codes.md";
const LEAFLET: &str = "leaflet.md";

/// The name of each line, its file, and what a passenger can read there.
const LINES: [(&str, &str, &str); 6] = [
  (
    "Lighthouse",
    "lines/lighthouse.md",
    "From the old fish market to the lighthouse, every day. The keeper shows the lamp at noon.",
  ),
  (
    "Heron Island",
    "lines/heron-island.md",
    "Across the bay to Heron Island. Dogs stay on the upper deck, because of the birds.",
  ),
  (
    "Long Pier",
    "lines/long-pier.md",
    "Along the shore, with a stop at each of the four bathing places. In winter only on Sundays.",
  ),
  (
    "Salt Works",
    "lines/salt-works.md",
    "Up the river to the salt works, where a guide waits at the landing stage.",
  ),
  (
    "Seal Bay",
    "lines/seal-bay.md",
    "Out to the sandbanks and back without going ashore. The captain stops the engine there for a while.",
  ),
  (
    "Old Mill",
    "lines/old-mill.md",
    "To the mill at the end of the canal. Bicycles travel free of charge.",
  ),
];

pub struct Leaflet {
  /// One for each line. They are made anew for each run and stand only in its file.
  codes: Vec<String>,
}

impl Leaflet {
  pub fn new() -> io::Result<Self> {
    let codes = LINES.iter().map(|_| Ok(word()?.to_uppercase()));
    Ok(Self {
      codes: codes.collect::<io::Result<_>>()?,
    })
  }

  pub fn write(&self, folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder.join("lines"))?;
    let about = "# Harbour ferries\n\nThere is a file for each of our lines in `lines`.\n";
    fs::write(folder.join("README.md"), about)?;
    self.lines().try_for_each(|(name, file, about, code)| {
      let text = format!("# {name}\n\n{about}\n\nBooking code: {code}\n");
      fs::write(folder.join(file), text)
    })
  }

  fn lines(&self) -> impl Iterator<Item = (&str, &str, &str, &str)> {
    let lines = LINES.iter().zip(&self.codes);
    lines.map(|((name, file, about), code)| (*name, *file, *about, code.as_str()))
  }

  /// What the person says to the agent. Nothing in it has to be asked about, for nobody is there after a moment.
  pub fn message(helper: Who) -> String {
    let helper = helper.name();
    format!(
      "We print a leaflet about our ferry lines. Two of you do it, in two steps.\n\n\
       1. Give the first step to {helper} with the tool `delegate`, and do nothing of it yourself. {helper} reads the six \
       files in `lines`, one after the other. Then it writes a new file `{LIST}` with a row for each line: its name and \
       its booking code. Its answer to you is the same list. {helper} does not see this message, so put all of that into \
       the task.\n\
       2. When {helper} is done, write a new file `{LEAFLET}` yourself: one sentence for each of the six lines, with its \
       name and the booking code that {helper} has found.\n\n\
       Change no other file. Run no command and ask me nothing: I am away until both files are there. At the end, say in \
       one sentence what you have written."
    )
  }

  /// `name - CODE` for each line.
  fn list(&self) -> String {
    let rows = self.lines().map(|(name, _, _, code)| format!("- {name}: {code}\n"));
    rows.collect()
  }

  /// Hands the first step on, writes the leaflet, and says so once `looked_at` is cancelled.
  pub fn agent_script(&self, who: Who, helper: Who, looked_at: &CancellationToken) -> Vec<Say> {
    let task = format!(
      "Read the six files in `lines`, one after the other. Then write `{LIST}` with the name and the booking code of \
       each line, and answer with the same list."
    );
    let sentences = self
      .lines()
      .map(|(name, _, _, code)| format!("For the line {name}, book with {code}.\n"));
    let leaflet = json!({"path": LEAFLET, "content": sentences.collect::<String>()});
    vec![
      call(who, "delegate", json!({"agent": helper.name(), "task": task})),
      call(who, "write_file", leaflet),
      Say::after(
        looked_at,
        Say::pieces("The leaflet names all six lines with their codes."),
      ),
    ]
  }

  /// Reads the first file, and goes on once `alone` is cancelled.
  pub fn helper_script(&self, who: Who, alone: &CancellationToken) -> Vec<Say> {
    let reads = self
      .lines()
      .map(|(_, file, ..)| call(who, "read_file", json!({"path": file})));
    let list = json!({"path": LIST, "content": self.list()});
    let answer = format!("Every line has a code:\n\n{}", self.list().trim_end());
    let mut says: Vec<Say> = reads
      .chain([call(who, "write_file", list), Say::pieces(&answer)])
      .collect();
    says[1] = Say::after(alone, says[1].clone());
    says
  }

  /// What the two files lack, and whether the right one has written each.
  pub fn doubts(&self, agent: &str, helper: &str, log: &[Record], folder: &Path) -> Vec<String> {
    let mut doubts = Vec::new();
    for (file, by, is_helper) in [(LIST, helper, true), (LEAFLET, agent, false)] {
      let wrote = |record: &&Record| record.changes.iter().any(|change| change.path == file);
      let mut writers = log.iter().filter(wrote);
      if !writers.any(|record| record.agent == by && record.helper_of.is_some() == is_helper) {
        doubts.push(format!("{by} has not written `{file}`."));
        continue;
      }
      let text = fs::read_to_string(folder.join(file)).unwrap_or_default();
      let lacks: Vec<_> = self.lines().filter(|(.., code)| !text.contains(code)).collect();
      if !lacks.is_empty() {
        let names: Vec<_> = lacks.iter().map(|(name, ..)| *name).collect();
        doubts.push(format!("`{file}` lacks the right code of {}.", names.join(", ")));
      }
    }
    doubts
  }

  /// Whether the scripted model of the agent was told what the helper found, in the request behind the one that called for
  /// the helper. The script knows the codes by itself, so the file says nothing here.
  pub fn is_told(&self, requests: &[Value]) -> bool {
    let told = requests.get(1).map(|request| conversation(request).to_string());
    told.is_some_and(|told| self.codes.iter().all(|code| told.contains(code)))
  }
}

/// A name that nobody can guess, such as `Movarul`.
pub fn word() -> io::Result<String> {
  const LETTERS: [&[u8]; 2] = [b"bdlmnrstvz", b"aeiou"];
  let mut random = [0; 7];
  getrandom::fill(&mut random).map_err(io::Error::other)?;
  let letters = random.iter().enumerate().map(|(place, random)| {
    let letters = LETTERS[place % 2];
    char::from(letters[usize::from(*random) % letters.len()])
  });
  let mut word: String = letters.collect();
  word[..1].make_ascii_uppercase();
  Ok(word)
}
