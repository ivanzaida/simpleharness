use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use simpleharness_link::approval::{Decision, FileChange, Mode};
use simpleharness_link::changes::{Edited, Lines, Returning};
use simpleharness_link::chat::{
  Begun, Changed, ChatId, Compacted, Entry, Goes, Listed, Message, Now, Outcome, Picture, Question, Reply, Suggestion,
  Waiting, What,
};
use simpleharness_link::commands::Command;
use simpleharness_link::goal::{Check, Goal, Run, State as OfGoal};
use simpleharness_link::helper::{Stage as HelperStage, Stopper};
use simpleharness_link::later::{OneOf, PlannedBy};
use simpleharness_link::messages::{Refusal, Shown, TakenOut};
use simpleharness_link::question::{Choice, Picked, Who};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::tools::{Became as ProgramBecame, OfProgram};
use simpleharness_link::turn::{Ended, Helped, HelperNews, Image, Step, ToolAnswer, ToolCall};
use simpleharness_link::visible::seen;
use simpleharness_link::woken::Untold;

use super::later::Plan;

#[derive(Clone)]
pub struct Conversation {
  pub listed: Listed,
  pub entries: Vec<Entry>,
  pub tasks: Vec<Task>,
  pub files: Vec<Edited>,
  pub printed: BTreeMap<u32, String>,
  pub pictures: BTreeMap<String, Image>,
  pub changes: Vec<FileChange>,
  pub returning: Vec<Returning>,
  pub at: u64,
  helper: Option<u32>,
  agent: Option<String>,
  open: Open,
  base: u64,
  letters: Vec<Letter>,
  last_letter: u64,
  pub(super) entered: Vec<(u64, u64)>,
  pub(super) went_back: BTreeMap<u64, Result<(), Refusal>>,
  pub untold: Vec<Untold>,
  pub goal: Option<Goal>,
  pub suggestion: Option<Suggestion>,
  pub commands: Vec<Run>,
  pub(super) plans: Vec<Plan>,
  pub(super) last_plan: u64,
}

#[derive(Clone)]
struct Letter {
  number: u64,
  taken: TakenOut,
  by: Begun,
  is_sent: bool,
  steers: bool,
  is_taken_out: bool,
  why: Option<Refusal>,
  was_for: Option<u64>,
  is_planned: bool,
  instead_of: Vec<u64>,
}

impl Letter {
  fn waited_as(&self) -> Vec<u64> {
    self.instead_of.iter().copied().chain([self.number]).collect()
  }
}

pub(super) const MOST_WAIT: usize = 50;

#[derive(Clone, Default)]
struct Open {
  turn: Option<u64>,
  compacts_alone: bool,
  makes_worktree: bool,
  helpers: BTreeMap<u32, u64>,
  in_background: BTreeSet<u32>,
  questions: BTreeSet<u64>,
}

impl Open {
  fn take(&mut self, number: u64, what: &What) {
    match what {
      What::Begun(_) => self.turn = Some(number),
      What::Compacts { .. } => {
        self.compacts_alone = self.turn.is_none();
        self.turn.get_or_insert(number);
      }
      What::Ended(_) => self.turn = None,
      What::Compacted(_) => _ = self.turn.take_if(|_| std::mem::take(&mut self.compacts_alone)),
      What::Asked { .. } => _ = self.questions.insert(number),
      What::Answered { question, .. } | What::Withdrawn { question } => _ = self.questions.remove(question),
      What::Helped(Helped { helper, what }) => match what {
        HelperNews::Begun { terms, .. } => {
          self.helpers.insert(*helper, number);
          if terms.in_background {
            self.in_background.insert(*helper);
          }
        }
        HelperNews::Ended(_) => _ = self.helpers.remove(helper),
        HelperNews::Step(_)
        | HelperNews::Woken(_)
        | HelperNews::Read(_)
        | HelperNews::Stage(_)
        | HelperNews::StoppedBy(_) => {}
      },
      What::Woken(_) | What::WokenMeanwhile(_) | What::Checked(_) => {}
      What::Said(_) | What::SaidMeanwhile(_) | What::Step(_) | What::Changed(_) | What::GoesOnFrom { .. } => {}
      What::SentBy { .. } | What::Runs { .. } | What::OfScript { .. } | What::Program(_) => {}
    }
  }

  fn now(&self) -> Now {
    if !self.questions.is_empty() {
      Now::Waiting
    } else if self.turn.is_some() || self.makes_worktree || !self.helpers.is_empty() {
      Now::Working
    } else {
      Now::Idle
    }
  }
}

impl Conversation {
  pub fn new(id: ChatId, project: &str, title: &str, at: u64) -> Self {
    Self {
      listed: Listed {
        id,
        project: project.to_owned(),
        title: title.to_owned(),
        begun: at,
        changed: at,
        written: at,
        put_away: false,
        mode: Mode::Write,
        now: Now::Idle,
        ended: None,
        agent_at_work: None,
        last_agent: None,
        over_before: 0,
        still_open: Vec::new(),
        next_planned: None,
        agent_has_planned: false,
        servers: Default::default(),
        missed: None,
        worktree: None,
      },
      entries: Vec::new(),
      tasks: Vec::new(),
      files: Vec::new(),
      printed: BTreeMap::new(),
      pictures: BTreeMap::new(),
      changes: Vec::new(),
      returning: Vec::new(),
      at,
      helper: None,
      agent: None,
      open: Open::default(),
      base: 0,
      letters: Vec::new(),
      last_letter: 0,
      entered: Vec::new(),
      went_back: BTreeMap::new(),
      untold: Vec::new(),
      goal: None,
      suggestion: None,
      commands: Vec::new(),
      plans: Vec::new(),
      last_plan: 0,
    }
  }

  pub fn shown(&self) -> Shown {
    let tasks = self.tasks.iter();
    let running = tasks.filter(|task| task.background && !task.state.is_over());
    Shown {
      chat: self.listed.clone(),
      commands: u32::try_from(running.count()).expect("they are not so many"),
    }
  }

  pub fn last(&self) -> u64 {
    self.entries.last().map_or(0, |last| last.number)
  }

  pub fn wait(&mut self, seconds: u64) {
    self.at += seconds * 1000;
  }

  pub fn ends_at(&mut self, at: u64) {
    let before = self.at;
    let moved = |time: &mut u64| *time = time.wrapping_add(at).wrapping_sub(before);
    moved(&mut self.listed.begun);
    moved(&mut self.listed.changed);
    moved(&mut self.listed.written);
    for entry in &mut self.entries {
      moved(&mut entry.at);
      if let Some(Step::Retry { at, .. }) = step_mut(&mut entry.what) {
        moved(at);
      }
    }
    for task in &mut self.tasks {
      moved(&mut task.begun);
      if let TaskState::LeftRunning { at, .. } | TaskState::Ended { at, .. } | TaskState::Stopped { at } =
        &mut task.state
      {
        moved(at);
      }
    }
    self.at = at;
  }

  pub fn add(&mut self, what: What) -> u64 {
    self.add_with(what, Vec::new())
  }

  pub fn add_with(&mut self, what: What, pictures: Vec<Picture>) -> u64 {
    let length = length(&what);
    if length == 0 {
      // An empty piece of a text gets no number.
      return self.last();
    }
    let number = self.last().max(self.base) + length;
    self.open.take(number, &what);
    self.listed.now = self.open.now();
    if let What::Begun(by) | What::Compacts { by, .. } = &what {
      self.agent = Some(by.agent.clone());
    }
    self.listed.agent_at_work = self.agent.clone().filter(|_| self.listed.now != Now::Idle);
    self.listed.changed = self.at;
    if let What::Said(_) | What::SaidMeanwhile(_) | What::Runs { called: None, .. } = &what {
      self.listed.written = self.at;
    }
    if matches!(what, What::Ended(_) | What::Compacted(_)) {
      self.listed.over_before = number;
    }
    let helpers = self.open.helpers.values().copied();
    self.listed.still_open = helpers.filter(|begun| *begun < self.listed.over_before).collect();
    // The pieces of one text are told one by one, and are one entry for whoever opens the chat later.
    let entry = Entry {
      thinking_since: None,
      number,
      at: self.at,
      what,
      pictures,
      planned_by: None,
      was_planned: false,
      command: None,
      device: None,
    };
    if !self.entries.last_mut().is_some_and(|last| last.join_piece(&entry)) {
      self.entries.push(entry);
    }
    number
  }

  pub fn said(&mut self, text: &str) {
    self.said_with(text, &[]);
  }

  pub fn said_with(&mut self, text: &str, images: &[Image]) {
    let pictures = images.iter().map(|image| self.keep(image)).collect();
    self.add_with(What::Said(text.to_owned()), pictures);
    if self.listed.title.is_empty() {
      self.listed.title = title(text);
    }
  }

  pub fn said_as(&mut self, message: &Message) {
    let title = match &message.command {
      Some(command @ (Command::Plan | Command::Review)) => command.words(&message.text),
      _ => None,
    };
    if let Some(title) = title.filter(|title| !title.is_empty() && self.listed.title.is_empty()) {
      self.listed.title = one_line(title);
    }
    self.said_with(&message.text, &message.images);
    let said = self.entries.last_mut().expect("it was said just now");
    said.command.clone_from(&message.command);
    said.device.clone_from(&message.device);
  }

  pub fn compacts(&mut self, by: &Begun, keep: &str) {
    self.add(What::Compacts {
      by: by.clone(),
      keep: keep.to_owned(),
      alone: false,
    });
  }

  pub fn autocompacts(&mut self, by: &Begun) {
    self.add(What::Compacts {
      by: by.clone(),
      keep: String::new(),
      alone: true,
    });
  }

  pub fn has_compacted(&mut self, became: Compacted) {
    let is_done = matches!(became, Compacted::Done { .. } | Compacted::Memory(_));
    self.add(What::Compacted(became));
    match is_done {
      _ if self.works().is_some() => {}
      true => self.next_begins(),
      false => self.holds_back(),
    }
  }

  pub fn has_planned_by_itself(&mut self, what: What, agent: &str, one_of: Option<(u32, u32)>) -> u64 {
    let written = self.listed.written;
    let number = self.add(what);
    self.listed.written = written;
    let entry = self.entries.last_mut().expect("it was just added");
    entry.planned_by = Some(PlannedBy {
      agent: agent.to_owned(),
      one_of: one_of.map(|(number, all)| OneOf { number, all }),
    });
    entry.was_planned = true;
    number
  }

  pub fn keep(&mut self, image: &Image) -> Picture {
    let same = self.pictures.iter().find(|(_, kept)| *kept == image);
    let name = same.map(|(name, _)| name.clone()).unwrap_or_else(|| {
      let ending = image.media_type.rsplit('/').next().unwrap_or("png");
      format!("{}.{ending}", self.pictures.len() + 1)
    });
    self.pictures.insert(name.clone(), image.clone());
    Picture {
      name,
      media_type: image.media_type.clone(),
    }
  }

  pub fn begins(&mut self, by: &Begun) {
    self.add(What::Begun(by.clone()));
  }

  pub fn step(&mut self, mut step: Step) -> u64 {
    let images = match &mut step {
      Step::ToolResult { answer, .. } => std::mem::take(&mut answer.images),
      _ => Vec::new(),
    };
    let pictures = images.iter().map(|image| self.keep(image)).collect();
    let what = match self.helper {
      None => What::Step(step),
      Some(helper) => What::Helped(Helped {
        helper,
        what: HelperNews::Step(step),
      }),
    };
    self.add_with(what, pictures)
  }

  pub fn as_helper(&mut self, helper: u32, does: impl FnOnce(&mut Self)) {
    self.helper = Some(helper);
    does(self);
    self.helper = None;
  }

  pub fn helps(&mut self, helper: u32, what: HelperNews) {
    self.add(What::Helped(Helped { helper, what }));
  }

  pub fn text(&mut self, text: &str) {
    self.step(Step::Text(text.to_owned()));
  }

  pub fn calls(&mut self, id: &str, tool: &str, arguments: Value) {
    self.step(Step::ToolCall(ToolCall {
      id: id.to_owned(),
      tool: tool.to_owned(),
      arguments,
    }));
  }

  pub fn gives(&mut self, id: &str, text: &str) {
    self.step(Step::ToolResult {
      id: id.to_owned(),
      answer: ToolAnswer::ok(text),
    });
  }

  pub fn fails(&mut self, id: &str, text: &str) {
    self.step(Step::ToolResult {
      id: id.to_owned(),
      answer: ToolAnswer::failed(text),
    });
  }

  pub fn uses(&mut self, id: &str, tool: &str, arguments: Value, gives: &str) {
    self.calls(id, tool, arguments);
    self.gives(id, gives);
  }

  pub fn program(&mut self, call: &str, name: &str, became: ProgramBecame) {
    self.add(What::Program(OfProgram {
      call: call.to_owned(),
      helper: self.helper,
      name: name.to_owned(),
      became,
    }));
  }

  pub fn edits(&mut self, call: &str, edited: Edited) {
    // The real runner compares a file with how it was before the chat. Here the lines of its changes are added up, which is
    // wrong for a line that changes twice: a test of that writes `files` itself.
    self.add(What::Changed(Changed {
      call: call.to_owned(),
      files: vec![edited.clone()],
    }));
    match self.files.iter_mut().find(|file| file.path == edited.path) {
      Some(file) => {
        let lines = file.lines.zip(edited.lines);
        file.lines = lines.map(|(before, now)| Lines {
          added: before.added + now.added,
          removed: before.removed + now.removed,
        });
        file.who = edited.who;
      }
      None => self.files.push(edited),
    }
  }

  pub fn asks(&mut self, who: Who, question: Question) -> u64 {
    self.add(What::Asked { who, question })
  }

  pub fn turn_of(&self, who: &Who) -> Option<u64> {
    let helper = who.helper.and_then(|helper| self.open.helpers.get(&helper));
    helper.copied().or(self.open.turn)
  }

  pub fn open_questions(&self) -> Vec<u64> {
    self.open.questions.iter().copied().collect()
  }

  pub fn question(&self, number: u64) -> Option<&Question> {
    let at = self.entries.binary_search_by_key(&number, |entry| entry.number).ok()?;
    match &self.entries[at].what {
      What::Asked { question, .. } if self.open.questions.contains(&number) => Some(question),
      _ => None,
    }
  }

  pub fn answered(&mut self, question: u64, reply: Reply) {
    self.add(What::Answered { question, reply });
  }

  pub fn runs(&mut self, task: Task) {
    self.tasks.push(task);
  }

  pub fn prints(&mut self, task: u32, text: &str) {
    self.printed.entry(task).or_default().push_str(text);
  }

  pub fn is_over(&mut self, task: u32, code: i32) {
    let at = self.at;
    for task in self.tasks.iter_mut().filter(|own| own.id == task) {
      task.state = TaskState::Ended { code, at };
    }
  }

  pub fn ends(&mut self, how: Ended) {
    self.withdraw(|_| true);
    self.listed.ended = Some(Outcome::from(&how));
    let is_done = how == Ended::Done;
    self.add(What::Ended(how));
    let is_stopped = self.listed.ended == Some(Outcome::Stopped);
    for (helper, _) in self.open.helpers.clone() {
      match self.open.in_background.contains(&helper) {
        _ if is_stopped => {}
        true => continue,
        false => self.helps(helper, HelperNews::StoppedBy(Stopper::EndOfTurn)),
      }
      self.helps(helper, HelperNews::Ended(Ended::Stopped));
    }
    self.stop_tasks(|task| !task.background);
    match is_done {
      true => self.next_begins(),
      false => self.holds_back(),
    }
  }

  fn works(&self) -> Option<&Begun> {
    let begun = self.entries.iter().rev().filter(|_| self.open.turn.is_some());
    let mut begun = begun.filter_map(|entry| match &entry.what {
      What::Begun(by) | What::Compacts { by, .. } => Some(by),
      _ => None,
    });
    begun.next()
  }

  pub fn waiting(&self) -> Vec<Waiting> {
    let after = |by: &Begun| Goes::AfterTurn(by.agent.clone());
    let mut ahead = self.works();
    let mut goes = ahead.map_or(Goes::Now, after);
    let mut all = Vec::new();
    for letter in self.letters.iter().filter(|letter| !letter.is_taken_out) {
      let message = &letter.taken.message;
      let picture = |(at, image): (usize, &Image)| Picture {
        name: format!("waiting-{}-{at}", letter.number),
        media_type: image.media_type.clone(),
      };
      let waiting = |goes| Waiting {
        number: letter.number,
        words: message.text.chars().take(1000).collect(),
        pictures: message.images.iter().enumerate().map(picture).collect(),
        by: letter.by.clone(),
        is_missed: letter.was_for.is_some() && matches!(goes, Goes::NotSent(_)),
        goes,
        was_for: letter.was_for,
        was_planned: letter.is_planned,
        command: message.command.clone(),
        script: None,
      };
      if !letter.is_sent {
        all.push(waiting(Goes::NotSent(letter.why.clone())));
        continue;
      }
      if letter.steers {
        all.push(waiting(Goes::Unread));
        continue;
      }
      if let Some(ahead) = ahead.filter(|ahead| **ahead != letter.by || message.command.is_some()) {
        goes = after(ahead);
      }
      ahead = Some(&letter.by);
      all.push(waiting(goes.clone()));
    }
    all
  }

  pub(super) fn is_full(&self) -> bool {
    self.letters.iter().filter(|letter| !letter.is_taken_out).count() >= MOST_WAIT
  }

  pub fn waits(&mut self, taken: TakenOut, by: Begun, place: Option<u64>, steer: bool) {
    let is_its_place = |letter: &Letter| letter.is_taken_out && Some(letter.number) == place;
    let at = self.letters.iter().position(is_its_place);
    let previous = at.map(|at| self.letters.remove(at));
    let instead_of = previous.iter().flat_map(Letter::waited_as).collect();
    let previous = previous.filter(|letter| letter.steers);
    let was = previous.as_ref().is_some_and(|letter| letter.by == by);
    let steers = (was || steer && self.works() == Some(&by)) && taken.message.command.is_none();
    let at = match (previous.is_some(), steers) {
      (false, true) => Some(self.letters.partition_point(|letter| letter.steers)),
      (true, false) => None,
      _ => at,
    };
    self.last_letter += 1;
    let letter = Letter {
      number: self.last_letter,
      taken,
      by,
      is_sent: true,
      steers,
      is_taken_out: false,
      why: None,
      was_for: None,
      is_planned: false,
      instead_of,
    };
    self.letters.insert(at.unwrap_or(self.letters.len()), letter);
  }

  pub(super) fn waits_for_its_worktree(&mut self, taken: TakenOut, by: Begun, place: Option<u64>) {
    if self.listed.title.is_empty() {
      self.listed.title = title(&taken.message.text);
    }
    self.waits(taken, by, place, false);
    self.letters.iter_mut().for_each(|letter| letter.is_sent = true);
    self.makes_worktree(true);
  }

  fn makes_worktree(&mut self, makes: bool) {
    self.open.makes_worktree = makes;
    self.listed.now = self.open.now();
  }

  pub(super) fn is_making_worktree(&self) -> bool {
    self.open.makes_worktree
  }

  pub(super) fn worktree_is_there(&mut self) {
    self.makes_worktree(false);
    self.next_begins();
  }

  pub(super) fn worktree_comes_to_nothing(&mut self, why: Option<Refusal>) {
    self.makes_worktree(false);
    self.holds_back();
    if let Some(first) = self.letters.iter_mut().find(|letter| !letter.is_taken_out) {
      first.why = why;
    }
  }

  pub fn is_helping(&self, helper: u32) -> bool {
    self.open.helpers.contains_key(&helper)
  }

  pub(super) fn asks_for_helper(&self, helper: u32) -> bool {
    let asked = |entry: &Entry| match &entry.what {
      What::Asked { who, .. } => who.helper == Some(helper) && self.open.questions.contains(&entry.number),
      _ => false,
    };
    self.entries.iter().any(asked)
  }

  pub(super) fn goes_on_helping(&mut self, helper: u32, with: Option<Begun>) {
    let begun = self.entries.iter().rev().find_map(|entry| match &entry.what {
      What::Helped(Helped {
        helper: own,
        what: begun @ HelperNews::Begun { .. },
      }) if *own == helper => Some(begun.clone()),
      _ => None,
    });
    let mut begun = begun.expect("it has begun");
    if let HelperNews::Begun { by, terms, .. } = &mut begun {
      if let Some(with) = with {
        *by = with;
      }
      terms.in_background = true;
    }
    self.helps(helper, begun);
    self.helps(helper, HelperNews::Stage(HelperStage::Works));
  }

  pub fn waits_as_planned(&mut self, number: u64, taken: TakenOut, by: Begun, is_missed: bool) {
    self.comes(number, taken, by, Some(self.at), is_missed);
  }

  pub(super) fn comes(&mut self, number: u64, taken: TakenOut, by: Begun, was_for: Option<u64>, is_missed: bool) {
    self.letters.push(Letter {
      number,
      taken,
      by,
      steers: false,
      is_sent: !is_missed,
      is_taken_out: false,
      why: None,
      was_for,
      is_planned: true,
      instead_of: Vec::new(),
    });
    if !is_missed && !self.is_working() {
      self.next_begins();
    }
    let missed = self.letters.iter().filter(|letter| !letter.is_sent);
    self.listed.missed = missed.filter_map(|letter| letter.was_for).max();
  }

  pub fn take_out(&mut self, number: u64) -> Option<TakenOut> {
    let mut letters = self.letters.iter_mut();
    let letter = letters.find(|letter| letter.number == number && !letter.is_taken_out)?;
    letter.is_taken_out = true;
    let taken = letter.taken.clone();
    let missed = self
      .letters
      .iter()
      .filter(|letter| !letter.is_sent && !letter.is_taken_out);
    self.listed.missed = missed.filter_map(|letter| letter.was_for).max();
    Some(taken)
  }

  pub(super) fn was_for(&self, number: u64) -> Option<Begun> {
    let mut letters = self.letters.iter();
    Some(letters.find(|letter| letter.number == number)?.by.clone())
  }

  pub(super) fn put_back_as_it_was(&mut self, number: u64) {
    if let Some(letter) = self.letters.iter().find(|letter| letter.number == number) {
      let (taken, by) = (letter.taken.clone(), letter.by.clone());
      self.put_back(number, taken, by);
    }
  }

  pub fn put_back(&mut self, number: u64, taken: TakenOut, by: Begun) {
    match self.letters.iter_mut().find(|letter| letter.number == number) {
      Some(letter) if !letter.is_taken_out => {}
      Some(letter) => (letter.taken, letter.by, letter.is_taken_out) = (taken, by, false),
      None => {
        let behind = self.letters.iter().position(|letter| letter.number > number);
        let letter = Letter {
          number,
          taken,
          by,
          steers: false,
          is_sent: false,
          is_taken_out: false,
          why: None,
          was_for: None,
          is_planned: false,
          instead_of: Vec::new(),
        };
        self.letters.insert(behind.unwrap_or(self.letters.len()), letter);
      }
    }
    if !self.is_working() {
      self.next_begins();
    }
  }

  pub(super) fn send_first(&mut self) -> bool {
    let first = self.letters.iter().find(|letter| {
      let can_steer = self.works() == Some(&letter.by) && letter.taken.message.command.is_none() && !letter.steers;
      !letter.is_taken_out && !letter.is_planned && (!letter.is_sent || can_steer)
    });
    let first = first.map(|letter| letter.number);
    if let Some(number) = first {
      self.send_now(number);
    }
    first.is_some()
  }

  pub(super) fn send_now(&mut self, number: u64) {
    let is_it = |letter: &Letter| letter.number == number && !letter.is_taken_out;
    let Some(at) = self.letters.iter().position(is_it) else {
      return;
    };
    let mut letter = self.letters.remove(at);
    (letter.is_sent, letter.why) = (true, None);
    let is_ahead = |other: &Letter| self.works().is_some_and(|by| other.is_sent && other.by == *by);
    let ahead = self.letters.iter().take_while(|other| is_ahead(other)).count();
    letter.steers = self.works() == Some(&letter.by) && letter.taken.message.command.is_none();
    let at = if letter.steers {
      self.letters.partition_point(|letter| letter.steers)
    } else {
      ahead
    };
    self.letters.insert(at, letter);
    if !self.is_working() {
      self.next_begins();
    }
  }

  fn next_letter(&self) -> Option<usize> {
    self
      .letters
      .iter()
      .position(|letter| letter.is_sent && !letter.is_taken_out)
  }

  fn next_begins(&mut self) {
    if let Some(at) = self.next_letter() {
      let letter = self.letters.remove(at);
      let waited_as = letter.waited_as();
      let Letter {
        taken, by, is_planned, ..
      } = letter;
      self.begins_with(&taken.message, &by, None);
      let said = self.entries.len() - 2;
      self.entries[said].was_planned = is_planned;
      let entry = self.entries[said].number;
      self.entered.extend(waited_as.into_iter().map(|number| (number, entry)));
    }
  }

  pub(super) fn begins_with(&mut self, message: &Message, by: &Begun, thinking_since: Option<u64>) {
    if let Some(command @ Command::Compact) = &message.command {
      let keep = command.words(&message.text).unwrap_or_default();
      return self.compacts(by, keep);
    }
    if let Some(command @ Command::Goal) = &message.command {
      self.goal = Some(Goal {
        condition: command.words(&message.text).unwrap_or_default().trim().to_owned(),
        check: Check::default(),
        state: OfGoal::AtWork,
        worked: 0,
        since: Some(self.at),
        last: None,
      });
    }
    self.said_as(message);
    self.begins(by);
    self.entries.last_mut().unwrap().thinking_since = thinking_since;
  }

  pub fn takes_what_is_for_it(&mut self) {
    while let Some(at) = self
      .letters
      .iter()
      .position(|letter| !letter.is_taken_out && letter.steers && self.works() == Some(&letter.by))
    {
      let letter = self.letters.remove(at);
      let waited_as = letter.waited_as();
      let message = letter.taken.message;
      let pictures = message.images.iter().map(|image| self.keep(image)).collect();
      let entry = self.add_with(What::SaidMeanwhile(message.text), pictures);
      self.entered.extend(waited_as.into_iter().map(|number| (number, entry)));
    }
  }

  fn holds_back(&mut self) {
    self
      .letters
      .iter_mut()
      .for_each(|letter| (letter.is_sent, letter.steers) = (false, false));
  }

  pub fn could_not_go(&mut self, number: u64, why: Refusal) {
    self.holds_back();
    let letter = self.letters.iter_mut().find(|letter| letter.number == number);
    letter.expect("it waits").why = Some(why);
  }

  fn withdraw(&mut self, whose: impl Fn(&Who) -> bool) {
    for question in self.open_questions() {
      let asked = self.entries.iter().find(|entry| entry.number == question);
      if let Some(What::Asked { who, .. }) = asked.map(|entry| &entry.what)
        && whose(who)
      {
        self.add(What::Withdrawn { question });
      }
    }
  }

  fn stop_tasks(&mut self, which: impl Fn(&Task) -> bool) {
    let at = self.at;
    let running = self.tasks.iter_mut().filter(|task| !task.state.is_over());
    for task in running.filter(|task| which(task)) {
      task.state = TaskState::Stopped { at };
    }
  }

  pub(super) fn is_working(&self) -> bool {
    self.listed.now != Now::Idle
  }

  pub(super) fn stops(&mut self, now: u64) {
    if self.is_working() {
      self.at = now;
      self.ends(Ended::Stopped);
    }
  }

  pub(super) fn stops_all(&mut self, now: u64) {
    self.stops(now);
    self.at = now;
    self.stop_tasks(|_| true);
  }

  pub fn stage(&mut self, helper: u32, stage: HelperStage) {
    self.helps(helper, HelperNews::Stage(stage));
  }

  pub(super) fn stops_helper(&mut self, helper: u32, now: u64) {
    if self.open.helpers.contains_key(&helper) {
      self.at = now;
      self.withdraw(|who| who.helper == Some(helper));
      self.stop_tasks(|task| !task.background && task.who.helper == Some(helper));
      self.helps(helper, HelperNews::Ended(Ended::Stopped));
    }
  }

  pub(super) fn stops_task(&mut self, task: u32, now: u64) {
    self.at = now;
    self.stop_tasks(|own| own.id == task);
  }

  pub(super) fn forget_after(&mut self, number: u64) {
    let kept = self.entries.partition_point(|entry| entry.number <= number);
    // The number can be in the middle of a text.
    let cut = self.entries.drain(kept..).next();
    if let Some(mut cut) = cut
      && let Some(text) = text_mut(&mut cut.what)
    {
      let begins = cut.number - text.len() as u64;
      let left = usize::try_from(number.saturating_sub(begins)).expect("it is not so long");
      text.truncate(text.floor_char_boundary(left));
      if !text.is_empty() {
        cut.number = begins + text.len() as u64;
        self.entries.push(cut);
      }
    }
    self.open = Open::default();
    for entry in &self.entries {
      self.open.take(entry.number, &entry.what);
    }
    self.listed.now = self.open.now();
  }

  pub(super) fn message(&self, number: u64) -> Option<Message> {
    let entry = self.entries.iter().find(|entry| entry.number == number)?;
    let What::Said(text) = &entry.what else {
      return None;
    };
    if entry.planned_by.is_some() {
      return Some(Message::default());
    }
    let images = entry.pictures.iter();
    Some(Message {
      text: text.clone(),
      images: images
        .filter_map(|picture| self.pictures.get(&picture.name).cloned())
        .collect(),
      command: entry.command.clone(),
      device: None,
    })
  }

  pub(super) fn behind_reply(&self, number: u64) -> Option<u64> {
    let ends = |entry: &&Entry| {
      entry.number > number && matches!(entry.what, What::Said(_) | What::Begun(_) | What::GoesOnFrom { .. })
    };
    let is_over = !self.is_working() || self.entries.iter().any(|entry| ends(&entry));
    let next = self.entries.iter().find(ends).map(|entry| entry.number);
    is_over.then(|| next.unwrap_or(self.last() + 1))
  }

  pub(super) fn copied(&self, id: ChatId, before: u64, title: String, at: u64) -> Self {
    let mut new = Self::new(id, &self.listed.project, &title, at);
    new.listed.mode = self.listed.mode;
    new.pictures.clone_from(&self.pictures);
    new.files.clone_from(&self.files);
    let copied = self.entries.iter().filter(|entry| entry.number < before);
    new.entries = copied.cloned().collect();
    new.listed.ended = new.entries.iter().rev().find_map(|entry| match &entry.what {
      What::Ended(how) => Some(Outcome::from(how)),
      _ => None,
    });
    new.forget_after(u64::MAX);
    if !new.entries.is_empty() {
      let title = self.listed.title.clone();
      new.add(What::GoesOnFrom {
        chat: self.listed.id,
        title,
      });
    }
    new
  }

  pub fn goes_back(&mut self, before: u64) {
    self.base = self.base.max(self.last());
    self.forgets_plans_since(before);
    self.forget_after(before - 1);
  }

  pub(super) fn breaks_off(&mut self, base: u64, now: u64) {
    self.base = base;
    self.at = now;
    let (was_working, changed) = (self.is_working(), self.listed.changed);
    self.withdraw(|_| true);
    for (helper, _) in self.open.helpers.clone() {
      self.helps(helper, HelperNews::Ended(Ended::Interrupted));
    }
    if self.open.turn.is_some() {
      self.add(What::Ended(Ended::Interrupted));
    }
    if was_working {
      self.listed.ended = Some(Outcome::Interrupted);
    }
    self.listed.now = Now::Idle;
    self.holds_back();
    self.letters.retain(|letter| !letter.is_taken_out);
    // Nobody has done anything in it, so it keeps its place in the list.
    self.listed.changed = changed;
    self.tasks.clear();
    self.printed.clear();
  }

  pub(super) fn point(&self, at: u64) -> u64 {
    let next = self.entries.partition_point(|entry| entry.number <= at);
    match self.entries.get(next) {
      // In the middle of a text.
      Some(entry) if entry.number - length(&entry.what) < at => at,
      _ => self.entries[..next].last().map_or(0, |entry| entry.number),
    }
  }

  pub fn since(&self, number: u64) -> Vec<Entry> {
    let new = self.entries.partition_point(|entry| entry.number <= number);
    let mut new = self.entries[new..].to_vec();
    if let Some(first) = new.first_mut() {
      let missing = usize::try_from(first.number - number).unwrap_or(usize::MAX);
      if let Some(text) = text_mut(&mut first.what) {
        text.drain(..text.ceil_char_boundary(text.len().saturating_sub(missing)));
      }
    }
    new
  }

  pub(super) fn tells_the_list(&self, number: u64) -> bool {
    let mut new = self.entries.iter().rev().take_while(|entry| entry.number > number);
    new.any(|entry| match &entry.what {
      What::Said(_) | What::Begun(_) | What::Ended(_) | What::Compacts { .. } | What::Compacted(_) => true,
      What::Helped(helped) => matches!(helped.what, HelperNews::Ended(_)),
      _ => false,
    })
  }
}

pub(super) fn name_of_helper(chat: &Conversation, helper: u32) -> Option<String> {
  chat.entries.iter().rev().find_map(|entry| match &entry.what {
    What::Helped(Helped {
      helper: own,
      what: HelperNews::Begun { name, .. },
    }) if *own == helper => Some(name.clone()),
    _ => None,
  })
}

pub(super) fn fits(question: &Question, reply: &Reply) -> bool {
  match (question, reply) {
    (_, Reply::Dropped) | (Question::OfScript(_), Reply::OfScript(_)) | (Question::ToRun(_), Reply::ToRun(_)) => true,
    (Question::Approval(asked), Reply::Decision(Decision::Allow { offer: Some(offer) })) => {
      asked.offers.get(*offer).is_some()
    }
    (Question::Approval(_), Reply::Decision(_))
    | (Question::Plan(_), Reply::Plan(_))
    | (Question::GoesOn(_), Reply::GoesOn(_))
    | (Question::NewChat(_), Reply::NewChat(None))
    | (Question::InPage(_), Reply::InPage { .. }) => true,
    (Question::Choices(choices), Reply::Picked(picked)) => {
      picked.len() == choices.len()
        && choices
          .iter()
          .zip(picked)
          .all(|(choice, picked)| can_be_picked(choice, picked))
    }
    _ => false,
  }
}

fn can_be_picked(choice: &Choice, picked: &Picked) -> bool {
  let labels = &picked.labels;
  let is_offered = |label: &String| choice.options.iter().any(|option| option.label == *label);
  let is_once = |(at, label): (usize, &String)| !labels[..at].contains(label);
  (choice.several || labels.len() <= 1) && labels.iter().all(is_offered) && labels.iter().enumerate().all(is_once)
}

fn step_mut(what: &mut What) -> Option<&mut Step> {
  match what {
    What::Step(step) => Some(step),
    What::Helped(Helped {
      what: HelperNews::Step(step),
      ..
    }) => Some(step),
    _ => None,
  }
}

fn text_mut(what: &mut What) -> Option<&mut String> {
  match step_mut(what) {
    Some(Step::Text(text) | Step::Thought(text)) => Some(text),
    _ => None,
  }
}

fn text_of(what: &What) -> Option<&str> {
  match what {
    What::Step(Step::Text(text) | Step::Thought(text)) => Some(text),
    What::Helped(Helped {
      what: HelperNews::Step(Step::Text(text)),
      ..
    }) => Some(text),
    _ => None,
  }
}

fn length(what: &What) -> u64 {
  text_of(what).map_or(1, |text| text.len() as u64)
}

pub(super) fn one_line(text: &str) -> String {
  // U+2800 looks like a space and does not count as one.
  let words = text.split(|letter: char| letter.is_whitespace() || letter == '\u{2800}');
  let words = words.map(|word| seen(word).collect::<String>());
  let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
  let line: String = words.join(" ").chars().take(200).collect();
  line.trim_end().to_owned()
}

fn title(text: &str) -> String {
  let line = text.lines().map(one_line).find(|line| !line.is_empty());
  let line = line.unwrap_or_default();
  let Some((end, next)) = line.char_indices().nth(60) else {
    return line;
  };
  let words = line[..end + next.len_utf8()].rsplit_once(char::is_whitespace);
  format!("{}…", words.map_or(&line[..end], |(words, _)| words))
}

pub fn who(agent: &str) -> Who {
  Who {
    agent: agent.to_owned(),
    helper_of: None,
    helper: None,
    script: None,
  }
}

pub fn helper(agent: &str, of: &str, number: u32) -> Who {
  Who {
    agent: agent.to_owned(),
    helper_of: Some(of.to_owned()),
    helper: Some(number),
    script: None,
  }
}
