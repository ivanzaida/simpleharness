use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::mem;
use std::sync::Arc;

use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{Begun, ChatId, Question, Reply, has_reply_text};
use simpleharness_link::commands::Command;
use simpleharness_link::goal::Checked;
use simpleharness_link::mail::Mail;
use simpleharness_link::question::AskedInPage;
use simpleharness_link::scripts::Script;
use simpleharness_link::task::Task;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, take_back};
use simpleharness_ui::explained::Explained;
use simpleharness_ui::step::State;
use simpleharness_ui::under_message::Sum;
use simpleharness_ui::waiting::Holds;

use crate::story::asked::{Asking, Permit};
use crate::story::lines::event::{Back, Called};
use crate::story::lines::rows::{Kind, Rows};
use crate::story::steps::goal::checked;
use crate::story::steps::mail::Reader;
use crate::story::steps::programs::Programs;
use crate::story::steps::words::said;
use crate::story::steps::{Call, Handed, Shown, edited_alone, is_a_change, sum};
use crate::story::{
  Asked, Compacts, CompactsEnd, Does, End, Key, Line, Lost, Made, Run, Says, Showed, Step, Thinking, Word, plan,
};

#[derive(Default)]
pub struct Lane {
  turns: Vec<Turn>,
  items: Vec<Item>,
  rows: Rows,
  /// All with the same id, for it comes again in a later turn.
  calls: HashMap<String, Vec<usize>>,
  tool_names: HashMap<String, (String, String)>,
  asked: HashMap<u64, usize>,
  tasks: BTreeSet<usize>,
  ahead: Ahead,
  unsettled: BTreeSet<usize>,
  waiting: Option<usize>,
  not_read_yet: BTreeSet<usize>,
  asks_to_go_on: HashMap<u64, usize>,
  works_for: Option<Arc<str>>,
  lost: Option<Lost>,
  line_at_work: LineAtWork,
  last_end: Option<usize>,
  last_compacts: Option<usize>,
  was_checked: bool,
  agent_needs_its_name_again: bool,
  touched: BTreeSet<usize>,
  before: HashMap<Key, Arc<Line>>,
  plan: Option<Arc<Line>>,
  lines: Arc<[Arc<Line>]>,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum LineAtWork {
  #[default]
  Empty,
  Steps,
  StepsAndSilence,
}

struct Turn {
  number: u64,
  by: Begun,
  at: u64,
  over: Option<Over>,
  bylines: Vec<usize>,
  plan: Option<Planned>,
  goes_on_after_check: bool,
}

struct Over {
  at: u64,
  how: Ended,
}

/// The line has the key of the first one, so that it stays the same line.
#[derive(Clone, Copy)]
struct Planned {
  first: usize,
  last: usize,
}

#[derive(Default)]
struct Ahead {
  scripts: Vec<Run>,
  permits: HashMap<String, Permit>,
  asking: VecDeque<Asking>,
  in_page: Option<(u64, AskedInPage)>,
  changes: HashMap<String, Vec<usize>>,
  handed: HashMap<String, Handed>,
  programs: HashMap<String, usize>,
}

pub struct Item {
  pub number: u64,
  /// Counted from 1. With 0 it came before all of them.
  turn: usize,
  pub what: What,
  pub kind: Kind,
  pub line: Option<Arc<Line>>,
}

pub enum What {
  Says(Key, Says),
  Text(String),
  Call(Box<Call>),
  Changed(Vec<Edited>),
  Programs(Programs),
  Waits(Says),
  /// Its words are still told, and it has its line once they are over.
  Thinks,
  Gone,
}

impl Item {
  pub fn is_thought(&self) -> bool {
    matches!(self.what, What::Thinks | What::Says(_, Says::Thought(_)))
  }

  fn runs(&self) -> Option<(u64, &Arc<Line>)> {
    let line = self.line.as_ref().filter(|_| self.kind == Kind::KeepsTextsApart)?;
    match &line.says {
      Says::Step(Step {
        state: State::Running { since },
        ..
      }) => Some((*since, line)),
      _ => None,
    }
  }

  fn is_of_a_command(&self) -> bool {
    match &self.what {
      What::Says(_, Says::Script(_) | Says::FromScript { .. }) => true,
      What::Says(_, Says::You { command, .. }) => matches!(command, Some(Command::Script { .. })),
      _ => false,
    }
  }

  pub fn step(&self) -> Option<(&Call, &Step)> {
    match &self.what {
      What::Call(call) => Some((call, self.made()?)),
      _ => None,
    }
  }

  fn made(&self) -> Option<&Step> {
    match (&self.what, &self.line.as_ref()?.says) {
      (What::Call(_) | What::Changed(_) | What::Programs(_), Says::Step(step)) => Some(step),
      _ => None,
    }
  }
}

impl Lane {
  pub fn lines(&self) -> &Arc<[Arc<Line>]> {
    &self.lines
  }

  pub fn ends_with_the_plan(&self) -> bool {
    self.plan.is_some()
  }

  pub fn lines_with_running(&self) -> Arc<[Arc<Line>]> {
    match self.running() {
      running if running.is_empty() => self.lines.clone(),
      running => self.lines.iter().cloned().chain(running).collect(),
    }
  }

  pub fn by(&self) -> Option<&Begun> {
    self.turns.last().map(|turn| &turn.by)
  }

  pub fn is_reading(&self, id: &str) -> bool {
    let call = self.last_with(id).and_then(|place| self.call(place));
    call.is_some_and(|call| call.is("read_file"))
  }

  pub fn says(&mut self, number: u64, key: Key, says: Says) {
    self.push(number, What::Says(key, says));
  }

  // Leading whitespace of the reply may already be in the lane when the thought folds.
  pub fn reserve_thought(&mut self, number: u64) -> usize {
    self.agent_goes_on(number);
    self.push(number, What::Gone)
  }

  pub fn thinks(&mut self, place: usize) {
    if !matches!(self.items[place].what, What::Thinks) {
      self.items[place].what = What::Thinks;
      self.touched.insert(place);
    }
  }

  /// The one that runs longest comes first.
  pub fn running(&self) -> Vec<Arc<Line>> {
    let mut running: Vec<_> = self
      .unsettled
      .iter()
      .filter_map(|place| self.items[*place].runs())
      .collect();
    running.sort_by_key(|(since, _)| *since);
    running.into_iter().map(|(_, line)| line.clone()).collect()
  }

  pub fn held(&self, is_asked: bool) -> Option<Holds> {
    let calls = self.unsettled.iter().filter_map(|place| self.call(*place));
    let mut open = calls.filter(|call| call.back.is_none()).peekable();
    open.peek()?;
    match is_asked {
      true => Some(Holds::Question),
      false => open.find_map(Call::holds),
    }
  }

  pub fn finish_thought(&mut self, place: usize, thought: Thinking) {
    self.items[place].what = What::Says(Key::Entry(thought.first), Says::Thought(thought));
    self.touched.insert(place);
  }

  pub fn started(&mut self, message: Says, run: Run) -> usize {
    let number = run.script.run;
    self.says(number, Key::Entry(number), message);
    self.agent_needs_its_name_again = true;
    self.push(number, What::Says(Key::Run(number), Says::Script(Arc::new(run))))
  }

  pub fn shows(&mut self, number: u64, script: &Script, showed: Showed, is_of_the_person: bool) {
    let is_below_its_line = is_of_the_person && self.ends_with(script.run) && !matches!(showed, Showed::Notice { .. });
    let says = Says::FromScript {
      script: script.clone(),
      showed,
      is_named: !is_below_its_line,
    };
    self.says(number, Key::Entry(number), says);
    self.agent_needs_its_name_again |= is_of_the_person;
  }

  fn ends_with(&self, run: u64) -> bool {
    let mut seen = self.items.iter().rev().filter(|item| !matches!(item.what, What::Gone));
    seen.next().is_some_and(|item| match &item.what {
      What::Says(_, Says::Script(own)) => own.script.run == run,
      What::Says(_, Says::FromScript { script, showed, .. }) => script.run == run && !matches!(showed, Showed::Sent(_)),
      _ => false,
    })
  }

  fn agent_goes_on(&mut self, number: u64) {
    if self.agent_needs_its_name_again
      && let Some(turn) = self.turns.last().filter(|turn| turn.over.is_none())
    {
      let by = turn.by.clone();
      self.answers(number, Key::GoesOnAfter(number), &by);
    }
  }

  pub fn update_called(&mut self, id: &str, run: &Run) {
    let fits = |place: &usize| self.call(*place).is_some_and(|call| call.matches_run(run));
    let place = self
      .calls
      .get(id)
      .into_iter()
      .flatten()
      .copied()
      .filter(fits)
      .min_by_key(|place| self.items[*place].number.abs_diff(run.script.run))
      .or_else(|| {
        self
          .items
          .iter()
          .enumerate()
          .rev()
          .filter(|(_, item)| item.turn == self.turns.len())
          .map(|(place, _)| place)
          .find(fits)
      });
    if let Some(place) = place {
      let call = self.call_mut(place).expect("a matching command call");
      if call.script.as_deref() != Some(run) {
        call.script = Some(Arc::new(run.clone()));
        self.touched.insert(place);
      }
    } else if let Some(old) = self
      .ahead
      .scripts
      .iter_mut()
      .find(|old| old.script.run == run.script.run)
    {
      *old = run.clone();
    } else {
      self.ahead.scripts.push(run.clone());
    }
  }

  pub fn update_script(&mut self, place: usize, run: &Run) {
    if let What::Says(_, Says::Script(before)) = &self.items[place].what
      && before.as_ref() == run
    {
      return;
    }
    self.items[place].what = What::Says(Key::Run(run.script.run), Says::Script(Arc::new(run.clone())));
    self.touched.insert(place);
  }

  pub fn said(&mut self, number: u64, says: Says) {
    self.cannot_be_tried();
    self.was_checked = false;
    self.says(number, Key::Entry(number), says);
  }

  pub fn said_meanwhile(&mut self, number: u64, says: Says) {
    self.goes_on();
    self.says(number, Key::Entry(number), says);
    if let Some(by) = self.by().cloned() {
      self.answers(number, Key::GoesOnAfter(number), &by);
    }
  }

  pub fn answers(&mut self, number: u64, key: Key, by: &Begun) {
    self.agent_needs_its_name_again = false;
    let says = Says::Agent {
      by: by.clone(),
      ended: None,
      sum: None,
    };
    let place = self.push(number, What::Says(key, says));
    if let Some(turn) = self.turns.last_mut() {
      turn.bylines.push(place);
    }
  }

  pub fn begins(&mut self, number: u64, by: &Begun, at: u64) {
    self.cannot_be_tried();
    // Its end was lost.
    if self.turns.last().is_some_and(|turn| turn.over.is_none()) {
      self.close(Over {
        at,
        how: Ended::Interrupted,
      });
    }
    self.ahead = Ahead::default();
    self.turns.push(Turn {
      number,
      by: by.clone(),
      at,
      over: None,
      bylines: Vec::new(),
      plan: None,
      goes_on_after_check: false,
    });
  }

  pub fn turn(&self) -> Option<crate::story::Turn> {
    let last = self.turns.last()?;
    Some(crate::story::Turn {
      number: last.number,
      is_over: last.over.is_some(),
    })
  }

  pub fn ends(&mut self, number: u64, at: u64, how: &Ended, can_be_tried: bool) {
    self.goes_on();
    self.close(Over { at, how: how.clone() });
    if let (false, Some(by)) = (*how == Ended::Done, self.by()) {
      let end = End {
        how: how.clone(),
        by: by.clone(),
        is_last: can_be_tried,
      };
      self.last_end = can_be_tried.then_some(self.items.len());
      self.says(number, Key::Entry(number), Says::End(end));
    }
  }

  fn close(&mut self, over: Over) {
    if let Some(turn) = self.turns.last_mut() {
      turn.over = Some(over);
      self.touched.extend(turn.bylines.last());
      self.touched.extend(turn.plan.map(|plan| plan.last));
    }
    self.touched.append(&mut self.unsettled);
  }

  pub fn is_lost(&mut self, lost: Option<Lost>) {
    if mem::replace(&mut self.lost, lost) != lost {
      let plan = self.turns.last().and_then(|turn| turn.plan);
      self.touched.extend(&self.unsettled);
      self.touched.extend(self.waiting);
      self.touched.extend(self.last_compacts);
      self.touched.extend(plan.map(|plan| plan.last));
    }
  }

  fn cannot_be_tried(&mut self) {
    if let Some(at) = self.last_end.take()
      && let What::Says(_, Says::End(end)) = &mut self.items[at].what
    {
      end.is_last = false;
      self.touched.insert(at);
    }
    if let Some(at) = self.last_compacts.take()
      && let What::Says(_, Says::Compacts(compacts)) = &mut self.items[at].what
    {
      compacts.is_last = false;
      self.touched.insert(at);
    }
  }

  /// It is no turn, and has the last one stay as it is: what has failed in that can still be tried again.
  pub fn compacts(&mut self, number: u64, at: u64, by: &Begun, keep: &str, was_planned: bool, alone: bool) {
    self.goes_on();
    let last_end = self.last_end.take();
    self.cannot_be_tried();
    self.last_end = last_end;
    let compacts = Compacts {
      by: by.clone(),
      keep: keep.to_owned(),
      was_planned,
      alone,
      in_turn: self.turns.last().is_some_and(|turn| turn.over.is_none()),
      since: at,
      end: None,
      is_last: true,
    };
    self.last_compacts = Some(self.items.len());
    self.says(number, Key::Entry(number), Says::Compacts(compacts));
  }

  pub fn checked(&mut self, number: u64, checked_goal: &Checked) {
    self.cannot_be_tried();
    self.says(number, Key::Entry(number), Says::Step(checked(checked_goal)));
    self.was_checked = true;
  }

  pub fn goes_on_after_check(&mut self) -> bool {
    let was_checked = mem::take(&mut self.was_checked);
    let now = self.turns.len();
    let [.., before, turn] = &mut self.turns[..] else {
      return false;
    };
    if !was_checked || before.by != turn.by || before.bylines.is_empty() {
      return false;
    }
    turn.bylines = mem::take(&mut before.bylines);
    turn.goes_on_after_check = true;
    for place in &turn.bylines {
      self.items[*place].turn = now;
      self.touched.insert(*place);
    }
    true
  }

  pub fn compacted(&mut self, now: u64, end: &CompactsEnd) {
    if let Some(at) = self.last_compacts
      && let What::Says(_, Says::Compacts(compacts)) = &mut self.items[at].what
    {
      let mut end = end.clone();
      if let CompactsEnd::Memory { after, .. } | CompactsEnd::ForItself { after } = &mut end {
        *after = now.saturating_sub(compacts.since);
      }
      compacts.end = Some(end);
      self.touched.insert(at);
    }
  }

  pub fn goes_on(&mut self) {
    if let Some(at) = self.waiting.take() {
      self.items[at].what = What::Gone;
      self.touched.insert(at);
    }
  }

  pub fn waits(&mut self, number: u64, says: Says) {
    match self.waiting {
      Some(at) => {
        self.items[at].what = What::Waits(says);
        self.touched.insert(at);
      }
      None => self.waiting = Some(self.push(number, What::Waits(says))),
    }
  }

  pub fn has_summed_up(&mut self, number: u64) {
    if let Some(by) = self.by() {
      let agent = by.agent.clone();
      self.says(number, Key::Entry(number), Says::SummedUp { agent });
    }
  }

  pub fn text(&mut self, first: u64, more: &str) {
    if has_reply_text(more) {
      self.agent_goes_on(first);
    }
    let last = self.items.len().saturating_sub(1);
    match self.items.last_mut() {
      Some(Item {
        what: What::Text(text), ..
      }) => {
        text.push_str(more);
        self.touched.insert(last);
      }
      _ => _ = self.push(first, What::Text(more.to_owned())),
    }
  }

  pub fn takes_back(&mut self, mut bytes: u64) {
    for (place, item) in self.items.iter_mut().enumerate().rev() {
      match &mut item.what {
        What::Text(_) if bytes == 0 => break,
        What::Text(text) => {
          take_back(text, &mut bytes);
          self.touched.insert(place);
        }
        What::Thinks | What::Says(_, Says::Thought(_)) => continue,
        What::Says(..) | What::Call(_) => break,
        What::Changed(_) | What::Programs(_) | What::Waits(_) | What::Gone => {}
      }
    }
  }

  pub fn works_for(&mut self, agent: &str) {
    self.works_for = Some(agent.into());
  }

  pub fn message_it_begins_with(&self, id: &str, to: u32, entry: Option<u64>) -> Option<usize> {
    let place = match entry {
      Some(entry) => self.message_in(id, entry),
      // A start can be here before its own `delegate`, and then the last call with this ID is one of an earlier turn.
      None => self.last_with(id),
    };
    place.filter(|place| {
      let call = self.call(*place);
      call.is_some_and(|call| call.is("send_message") && call.helper() == Some(to))
    })
  }

  fn message_in(&self, id: &str, entry: u64) -> Option<usize> {
    let mut places = self.calls.get(id)?.iter().copied();
    places.find(|place| self.items[*place].number == entry)
  }

  pub fn call_that_wrote(&self, written_by: &str, at: u64, entry: Option<u64>) -> Option<usize> {
    if let Some(entry) = entry {
      return self.message_in(written_by, entry);
    }
    let places = self.calls.get(written_by)?.iter().rev();
    let is_it = |place: &&usize| {
      let call = self.call(**place);
      call.is_some_and(|call| call.is("send_message") && call.at <= at)
    };
    places.copied().find(|place| is_it(&place))
  }

  pub fn is_unread(&mut self, mail: &Mail, why: &Told) {
    if let Some(place) = self.call_that_wrote(&mail.written_by, mail.at, mail.entry)
      && let Some(call) = self.call_mut(place)
      && call.mail.unread.as_ref() != Some(why)
    {
      call.mail.unread = Some(why.clone());
      self.touched.insert(place);
    }
  }

  pub fn is_read(&mut self, mail: &Mail) {
    if let Some(place) = self.call_that_wrote(&mail.written_by, mail.at, mail.entry) {
      self.is_read_at(place);
    }
  }

  pub fn is_read_at(&mut self, place: usize) {
    if let Some(call) = self.call_mut(place) {
      call.mail.is_read = true;
      self.touched.insert(place);
    }
  }

  pub fn is_not_read_yet(&mut self, now: BTreeSet<usize>) {
    let before = mem::replace(&mut self.not_read_yet, now.clone());
    for place in before.symmetric_difference(&now) {
      if let Some(call) = self.call_mut(*place) {
        call.mail.is_not_read_yet = now.contains(place);
        self.touched.insert(*place);
      }
    }
  }

  /// Whoever has waited for that helper gets the question as the answer of its call.
  pub fn is_asked_by(&mut self, helper: u32) {
    let waits = |place: &usize| self.call(*place).is_some_and(|call| call.waits_for(helper));
    let waiting = self.unsettled.iter().copied().filter(waits).collect::<Vec<_>>();
    for place in waiting {
      if let Some(call) = self.call_mut(place) {
        call.mail.is_asked = true;
        self.touched.insert(place);
      }
    }
  }

  fn holds_back(&mut self, to: ChatId, is_held_back: bool) {
    let writes = |place: &&usize| {
      let call = self.call(**place);
      call.is_some_and(|call| call.is("send_message") && call.back.is_none() && call.chat() == Some(to))
    };
    let own = self.unsettled.iter().rev().find(writes).copied();
    if let Some(place) = own
      && let Some(call) = self.call_mut(place)
    {
      call.mail.is_held_back = is_held_back;
      self.touched.insert(place);
    }
  }

  pub fn calls(&mut self, number: u64, at: u64, called: &Called, aims: Option<Word>, to: Option<Reader>) {
    let mut call = Call::new(called, at);
    call.aims = aims;
    (call.mail.to, call.mail.asks) = (to, self.works_for.clone());
    self.agent_goes_on(number);
    call.agent = self.by().map(|by| by.agent.clone()).unwrap_or_default();
    if call.is("computer")
      && let Some(early) = self.ahead.programs.remove(&called.id)
    {
      if let What::Programs(programs) = mem::replace(&mut self.items[early].what, What::Gone) {
        call.programs = programs;
      }
      self.unsettled.remove(&early);
      self.touched.insert(early);
    }
    let place = self.items.len();
    if let Some(permit) = self.ahead.permits.remove(&called.id) {
      self
        .asked
        .extend(permit.open().iter().map(|question| (*question, place)));
      call.permit = permit;
    }
    if let Some(names) = &call.permit.server_tool {
      self.tool_names.insert(call.tool_name().to_owned(), names.clone());
    } else {
      call.permit.server_tool = self.tool_names.get(call.tool_name()).cloned();
    }
    let asks = self.ahead.asking.iter().position(|asking| asking.is_from(&call));
    if let Some(asking) = asks.and_then(|at| self.ahead.asking.remove(at)) {
      self.asked.insert(asking.asked.number, place);
      call.asking = Some(asking);
    }
    if call.is("use_command")
      && let Some(at) = self.ahead.scripts.iter().position(|run| call.matches_run(run))
    {
      call.script = Some(Arc::new(self.ahead.scripts.remove(at)));
    }
    if call.is("browser")
      && let Some((question, asked)) = self.ahead.in_page.take()
    {
      self.asked.insert(question, place);
      call.in_page = Some((question, asked));
    }
    if call.is("delegate") {
      call.handed = self.ahead.handed.remove(&called.id);
    }
    if call.is_edit() {
      for early in self.ahead.changes.remove(&called.id).unwrap_or_default() {
        if let What::Changed(files) = mem::replace(&mut self.items[early].what, What::Gone) {
          call.changed(&files);
        }
        self.unsettled.remove(&early);
        self.touched.insert(early);
      }
    }
    self.calls.entry(called.id.clone()).or_default().push(place);
    self.push(number, What::Call(Box::new(call)));
    if self.over(place).is_none() {
      self.unsettled.insert(place);
    }
    self.lines_up(at);
  }

  pub fn came_back(&mut self, number: u64, id: &str, at: u64, back: Back) -> Option<(u32, Word)> {
    let place = self.last_with(id)?;
    let turn = self.items[place].turn;
    let call = self.call_mut(place).filter(|call| call.back.is_none())?;
    let is_plan = call.is("update_plan") && !back.answer.failed;
    let is_no_plan = is_plan && plan::is_empty(&call.arguments);
    let is_settled = !call.is_question();
    let goes_on = call.came_back(at, back);
    call.came_back = Some(number);
    if is_settled {
      self.unsettled.remove(&place);
    }
    self.touched.insert(place);
    if is_plan && let Some(turn) = turn.checked_sub(1).and_then(|turn| self.turns.get_mut(turn)) {
      self.touched.extend(turn.plan.map(|plan| plan.last));
      let first = turn.plan.map_or(place, |plan| plan.first);
      turn.plan = (!is_no_plan).then_some(Planned { first, last: place });
    }
    self.lines_up(at);
    goes_on
  }

  pub fn programs(&mut self, number: u64, id: &str, record: impl FnOnce(&mut Programs)) {
    if let Some(place) = self.last_with(id)
      && self.items[place].turn == self.turns.len()
      && self.over(place).is_none()
      && let Some(call) = self.call_mut(place)
      && call.is("computer")
      && call.back.is_none()
    {
      record(&mut call.programs);
      self.touched.insert(place);
      return;
    }

    // Stop can leave the program as the only record of the call.
    let place = match self.ahead.programs.get(id) {
      Some(place) => *place,
      None => {
        let place = self.push(number, What::Programs(Programs::default()));
        self.ahead.programs.insert(id.to_owned(), place);
        self.unsettled.insert(place);
        place
      }
    };
    if let What::Programs(programs) = &mut self.items[place].what {
      record(programs);
      self.touched.insert(place);
    }
  }

  pub fn changed(&mut self, number: u64, id: &str, files: &[Edited]) {
    let now = self.turns.len();
    let last = self.last_with(id);
    let own = last.filter(|place| {
      let is_now = self.items[*place].turn == now;
      // A turn that was stopped still tells of its change when the next one has begun.
      self.call(*place).is_some_and(|call| {
        let is_awaited = call.back.is_none() && call.changes.is_empty();
        call.is_edit() && (is_now || is_awaited)
      })
    });
    if let Some(call) = own.and_then(|place| self.call_mut(place)) {
      call.changed(files);
      self.touched.extend(own);
      return;
    }
    let place = self.push(number, What::Changed(files.to_vec()));
    self.ahead.changes.entry(id.to_owned()).or_default().push(place);
    if self.over(place).is_none() {
      self.unsettled.insert(place);
    }
  }

  pub fn hands(&mut self, handed: &Handed) {
    // The person has let it go on, and no agent has called for that.
    if handed.call.is_empty() {
      return;
    }
    let calls = self.calls.get(&handed.call).map_or(&[][..], Vec::as_slice);
    let is_same = |place: &&usize| {
      let own = self.call(**place).and_then(|call| call.handed.as_ref());
      own.is_some_and(|own| (own.helper, own.time) == (handed.helper, handed.time))
    };
    let is_free = |place: &&usize| {
      let call = self.call(**place);
      call.is_some_and(|call| call.is("delegate") && call.handed.is_none() && call.back.is_none())
    };
    let own = calls
      .iter()
      .rev()
      .find(is_same)
      .or_else(|| calls.last().filter(is_free));
    match own.copied() {
      Some(place) => {
        if let Some(call) = self.call_mut(place) {
          call.handed = Some(handed.clone());
        }
        self.touched.insert(place);
      }
      None => _ = self.ahead.handed.insert(handed.call.clone(), handed.clone()),
    }
  }

  pub fn asks(&mut self, asked: &Arc<Asked>, at: u64) {
    match &asked.question {
      Question::Approval(approval) => {
        let now = self.turns.len();
        let id = &approval.call.id;
        let own = self.last_with(id).filter(|place| {
          let is_open = self.call(*place).is_some_and(|call| call.back.is_none());
          is_open && self.items[*place].turn == now
        });
        let permit = match own.and_then(|place| self.call_mut(place)) {
          Some(call) => &mut call.permit,
          None => self.ahead.permits.entry(id.clone()).or_default(),
        };
        permit.asks(asked.number, approval);
        if let Some((name, names)) = own
          .and_then(|place| self.call(place))
          .and_then(|call| Some((call.tool_name().to_owned(), call.permit.server_tool.clone()?)))
        {
          self.tool_names.insert(name, names);
        }
        self.notes_question(asked.number, own);
        self.lines_up(at);
      }
      Question::Choices(_) | Question::Plan(_) | Question::NewChat(_) => {
        let asking = Asking::new(asked.clone());
        let own = self.call_of_question(&asking);
        match own.and_then(|place| self.call_mut(place)) {
          Some(call) => call.asking = Some(asking),
          None => self.ahead.asking.push_back(asking),
        }
        self.notes_question(asked.number, own);
      }
      Question::GoesOn(asks) => {
        let says = Says::GoesOn {
          question: asked.number,
          with: asks.with,
          title: asks.title.clone(),
        };
        let place = self.push(asked.number, What::Says(Key::Entry(asked.number), says));
        self.asks_to_go_on.insert(asked.number, place);
        self.holds_back(asks.with, true);
      }
      Question::InPage(in_page) => {
        let asks = (asked.number, in_page.clone());
        let is_open = |call: &Call| call.is("browser") && call.back.is_none();
        let mut open = self.unsettled.iter().rev().copied();
        let own = open.find(|place| self.call(*place).is_some_and(is_open));
        match own.and_then(|place| self.call_mut(place)) {
          Some(call) => call.in_page = Some(asks),
          None => self.ahead.in_page = Some(asks),
        }
        self.notes_question(asked.number, own);
      }
      Question::ToRun(_) | Question::OfScript(_) => {}
    }
  }

  /// The question does not name its call. Those of one agent are asked one after the other, but of two plans that it shows
  /// at once the runner can have refused the first.
  fn call_of_question(&self, asking: &Asking) -> Option<usize> {
    let calls = self
      .unsettled
      .iter()
      .filter_map(|place| Some((*place, self.call(*place)?)));
    let is_free = |call: &Call| asking.is_from(call) && call.asking.is_none() && call.back.is_none();
    let mut free = calls.filter(|(_, call)| is_free(call));
    let same = free.clone().find(|(_, call)| asking.has_the_plan_of(call));
    same.or_else(|| free.next()).map(|(place, _)| place)
  }

  fn notes_question(&mut self, question: u64, place: Option<usize>) {
    if let Some(place) = place {
      self.asked.insert(question, place);
      self.touched.insert(place);
    }
  }

  pub fn answered(&mut self, question: u64, at: u64, reply: Option<&Arc<Reply>>) {
    if let Some(place) = self.asks_to_go_on.remove(&question) {
      if let What::Says(_, Says::GoesOn { with, .. }) = mem::replace(&mut self.items[place].what, What::Gone) {
        self.holds_back(with, false);
      }
      self.touched.insert(place);
      return;
    }
    let own = self.asked.remove(&question);
    self.touched.extend(own);
    let is_it = |(number, _): &mut (u64, AskedInPage)| *number == question;
    let in_page = match own.and_then(|place| self.call_mut(place)) {
      Some(call) => &mut call.in_page,
      None => &mut self.ahead.in_page,
    };
    if in_page.take_if(is_it).is_some() {
      return;
    }
    let (permit, asking) = match own.and_then(|place| self.call_mut(place)) {
      Some(call) => (Some(&mut call.permit), call.asking.as_mut()),
      None => {
        let mut permits = self.ahead.permits.values_mut();
        let mut all_asking = self.ahead.asking.iter_mut();
        (
          permits.find(|permit| permit.open().contains(&question)),
          all_asking.find(|asking| asking.asked.number == question),
        )
      }
    };
    if let Some(asking) = asking.filter(|asking| asking.asked.number == question) {
      match reply {
        Some(reply) => asking.reply = Some(reply.clone()),
        None => asking.is_withdrawn = true,
      }
    } else if let Some(permit) = permit {
      match reply {
        Some(reply) => permit.answered(question, at, reply),
        None => permit.withdrawn(question),
      }
    }
    self.lines_up(at);
  }

  fn lines_up(&mut self, at: u64) {
    let open = self.unsettled.iter().copied().filter(|place| {
      let call = self.call(*place);
      call.is_some_and(|call| is_a_change(&call.tool) && call.back.is_none())
    });
    let open: Vec<_> = open.collect();
    // An edit has no task, but alone it would be asked about at once.
    let may_edit = open.len() == 1 && !self.ahead.permits.values().any(Permit::asks_for_a_change);
    for place in open {
      let Some(call) = self.call_mut(place) else { continue };
      let runs = call.permit.was_asked || call.has_begun || call.is_edit() && may_edit;
      if call.awaits_its_turn == runs {
        call.awaits_its_turn(!runs, at);
        self.touched.insert(place);
      }
    }
  }

  pub fn has_tasks(&self) -> bool {
    !self.tasks.is_empty()
  }

  pub fn runs(&mut self, tasks: &[&Task]) {
    let own = tasks
      .iter()
      .filter_map(|task| Some((self.call_of(&task.call, task.begun)?, *task)));
    let own: BTreeMap<usize, &Task> = own.collect();
    let known = mem::take(&mut self.tasks);
    let gone = known.into_iter().filter(|place| !own.contains_key(place));
    let told = gone.map(|place| (place, None));
    let mut began_at = None;
    for (place, task) in told.chain(own.iter().map(|(place, task)| (*place, Some(*task)))) {
      if let Some(call) = self.call_mut(place)
        && call.task.as_ref() != task
      {
        call.task = task.cloned();
        call.has_begun = true;
        began_at = began_at.max(task.map(|task| task.begun));
        self.touched.insert(place);
      }
    }
    self.tasks = own.into_keys().collect();
    if let Some(at) = began_at {
      self.lines_up(at);
    }
  }

  /// Some agents count their calls anew in each turn.
  fn call_of(&self, id: &str, begun: u64) -> Option<usize> {
    let calls = self.calls.get(id)?.iter().rev().copied();
    let mut calls = calls.filter(|place| self.call(*place).is_some_and(|call| call.is("run_command")));
    match self.turns.partition_point(|turn| turn.at <= begun) {
      0 => calls.next(),
      turn => calls.find(|place| self.items[*place].turn == turn),
    }
  }

  fn push(&mut self, number: u64, what: What) -> usize {
    let place = self.items.len();
    self.items.push(Item {
      number,
      turn: self.turns.len(),
      what,
      kind: Kind::Hidden,
      line: None,
    });
    self.touched.insert(place);
    place
  }

  fn last_with(&self, id: &str) -> Option<usize> {
    self.calls.get(id)?.last().copied()
  }

  pub fn words_of(&self, id: &str, begun: u64, command: &str) -> Option<Explained> {
    let call = self.call(self.call_of(id, begun)?)?;
    said(call).filter(|said| said.command == command)
  }

  fn call(&self, place: usize) -> Option<&Call> {
    match &self.items.get(place)?.what {
      What::Call(call) => Some(call),
      _ => None,
    }
  }

  fn call_mut(&mut self, place: usize) -> Option<&mut Call> {
    match &mut self.items.get_mut(place)?.what {
      What::Call(call) => Some(call),
      _ => None,
    }
  }

  fn turn_of(&self, place: usize) -> Option<&Turn> {
    self.turns.get(self.items[place].turn.checked_sub(1)?)
  }

  fn over(&self, place: usize) -> Option<&Ended> {
    self.turn_of(place)?.over.as_ref().map(|over| &over.how)
  }

  fn over_or_broken_off(&self, place: usize) -> Option<&Ended> {
    let has_broken_off = matches!(self.lost, Some(Lost::BrokeOff { .. }));
    let broken_off = has_broken_off.then_some(&Ended::Interrupted);
    self.over(place).or(broken_off)
  }

  /// Lines that say the same as before stay the same ones, also after all was read once more.
  pub fn remember(&mut self, before: &Self) {
    let inside = before.items.iter().filter_map(|item| item.line.as_ref());
    let all = inside.chain(before.rows.lines()).chain(&before.plan);
    self.before = all.map(|line| (line.key, line.clone())).collect();
    self.lines = before.lines.clone();
  }

  pub fn made(&self) -> (u64, Made) {
    self.rows.made(&self.items)
  }

  /// That no answer has come yet is said by the line at work once it has steps, or they would lose it for that long.
  pub fn is_silent_after_steps(&self) -> Option<Does> {
    let says = match &self.items[self.waiting?].what {
      What::Waits(Says::Unanswered(unanswered)) => Does::Unanswered(*unanswered),
      What::Waits(Says::SumsUp { .. }) => Does::SumsUp,
      _ => return None,
    };
    let has_steps = self.rows.has_steps_to_hold(&self.items) || !self.running().is_empty();
    has_steps.then_some(says)
  }

  /// While something is `at_work`, the steps since the last text are in its line and have none of their own.
  pub fn settle(&mut self, at_work: impl FnOnce(&Self) -> Option<Does>) {
    let has_changed = !self.touched.is_empty() || !self.before.is_empty();
    if has_changed {
      self.look_at_what_changed();
    }
    let goes_on = self.lost.is_none() && self.turns.last().is_some_and(|turn| turn.over.is_none());
    let line_at_work = match at_work(self).filter(|_| goes_on) {
      None => LineAtWork::Empty,
      Some(Does::Unanswered(_) | Does::SumsUp) => LineAtWork::StepsAndSilence,
      Some(_) => LineAtWork::Steps,
    };
    if mem::replace(&mut self.line_at_work, line_at_work) != line_at_work || has_changed {
      self.build();
    }
  }

  fn look_at_what_changed(&mut self) {
    let touched = mem::take(&mut self.touched);
    let bylines = self.bylines_over(&touched);
    touched.difference(&bylines).for_each(|place| self.looks_anew(*place));
    // Whether one of these is there depends on what is under it.
    bylines.iter().rev().for_each(|place| self.looks_anew(*place));
  }

  fn build(&mut self) {
    let keeps = |old: Option<&Arc<Line>>, line| keep(&self.before, old, line);
    let holds_steps = self.line_at_work != LineAtWork::Empty;
    self.rows.build(&self.items, holds_steps, keeps);
    let plan = self.plan_at_the_end();
    self.plan = plan.map(|line| keep(&self.before, self.plan.as_ref(), line));
    self.before.clear();
    let silence = self
      .waiting
      .filter(|_| self.line_at_work == LineAtWork::StepsAndSilence);
    let silence = silence.map(|at| Key::Entry(self.items[at].number));
    let lines = self.rows.lines().filter(|line| Some(line.key) != silence);
    let lines: Vec<Arc<Line>> = lines.chain(&self.plan).cloned().collect();
    let is_same =
      lines.len() == self.lines.len() && lines.iter().zip(&*self.lines).all(|(new, old)| Arc::ptr_eq(new, old));
    if !is_same {
      self.lines = lines.into();
    }
  }

  fn looks_anew(&mut self, place: usize) {
    let (kind, line) = self.look(place);
    let item = &mut self.items[place];
    let old = item.line.take();
    item.line = line.map(|line| keep(&self.before, old.as_ref(), line));
    let was = mem::replace(&mut item.kind, kind);
    self.rows.turns(place, was, &self.items);
  }

  fn bylines_over(&self, touched: &BTreeSet<usize>) -> BTreeSet<usize> {
    let turns: BTreeSet<usize> = touched.iter().map(|place| self.items[*place].turn).collect();
    let turns = turns
      .into_iter()
      .filter_map(|turn| self.with_its_bylines(turn.checked_sub(1)?));
    let of_all = turns.filter(|turn| turn.bylines.len() > 1 || turn.over.is_some());
    of_all.flat_map(|turn| turn.bylines.iter().copied()).collect()
  }

  /// A turn that goes on after a check takes them over from the one before.
  fn with_its_bylines(&self, at: usize) -> Option<&Turn> {
    let next = self.turns.get(at + 1..)?.iter();
    let goes_on = next.take_while(|turn| turn.goes_on_after_check).count();
    self.turns.get(at + goes_on)
  }

  fn sum(&self, turn: usize) -> Option<Sum> {
    let last = self.turns.get(turn)?;
    let over = last.over.as_ref()?;
    let before = self.turns[..=turn].iter().rev();
    let first = turn - before.take_while(|turn| turn.goes_on_after_check).count();
    let items = self.items[*last.bylines.first()?..].iter();
    let items = items.take_while(|item| item.turn <= turn + 1);
    let mut all = Sum {
      steps: 0,
      lines: None,
      after: over.at.saturating_sub(self.turns[first].at),
    };
    for step in items.filter_map(Item::made) {
      all.steps += 1;
      all.lines = sum([all.lines, step.lines]);
    }
    (all.steps > 0).then_some(all)
  }

  fn says_nothing_before_the_next_message(&self, byline: usize) -> bool {
    let Some(turn) = self.turn_of(byline) else {
      return false;
    };
    let Some(next) = turn.bylines.iter().find(|next| **next > byline) else {
      return false;
    };
    // The last one before `next` is the message, or of a command that the person has started.
    let mut under = self.items[byline + 1..*next - 1].iter();
    !under.any(|item| item.kind.is_seen() && !item.is_of_a_command())
  }

  fn plan_at_the_end(&self) -> Option<Line> {
    let turn = self.turns.last().filter(|turn| turn.over.is_none())?;
    self.plan_line(turn.plan?)
  }

  fn plan_line(&self, plan: Planned) -> Option<Line> {
    let over = self.over_or_broken_off(plan.last);
    let is_out_of_reach = matches!(self.lost, Some(Lost::OutOfReach { .. }));
    let (first, arguments) = (plan.first, &self.call(plan.last)?.arguments);
    let mut plan = plan::shown(arguments, over);
    if is_out_of_reach {
      plan = plan.last_seen();
    }
    Some(Line {
      key: Key::Entry(self.items[first].number),
      says: Says::Plan(plan),
    })
  }

  fn look(&self, place: usize) -> (Kind, Option<Line>) {
    let item = &self.items[place];
    let key = Key::Entry(item.number);
    let line = |says: Says| Some(Line { key, says });
    match &item.what {
      What::Says(_, Says::Agent { .. }) if self.says_nothing_before_the_next_message(place) => (Kind::Hidden, None),
      What::Says(key, says) => {
        let mut says = says.clone();
        match &mut says {
          Says::Agent { ended, sum, .. } => {
            let turn = self.turn_of(place).filter(|turn| turn.bylines.last() == Some(&place));
            *ended = turn.and_then(|turn| Some(turn.over.as_ref()?.at));
            *sum = ended.and_then(|_| self.sum(item.turn - 1));
          }
          Says::Compacts(compacts) if compacts.end.is_none() => {
            compacts.end = self.lost.map(|lost| match lost {
              Lost::BrokeOff { .. } => CompactsEnd::Interrupted,
              Lost::OutOfReach { at } => CompactsEnd::LastSeen { at },
            });
          }
          _ => {}
        }
        let kind = match says {
          Says::Thought(_) => Kind::Steps,
          _ => Kind::Alone,
        };
        (kind, Some(Line { key: *key, says }))
      }
      What::Text(text) if !has_reply_text(text) => (Kind::Hidden, None),
      What::Text(_) => (Kind::Text, None),
      What::Waits(says) if self.lost.is_none() => (Kind::Alone, line(says.clone())),
      What::Waits(_) | What::Gone => (Kind::Hidden, None),
      What::Thinks => (Kind::Steps, None),
      What::Programs(programs) => match self.over_or_broken_off(place) {
        None => (Kind::Hidden, None),
        Some(how) => (Kind::Alone, line(Says::Step(programs.without_call(how)))),
      },
      What::Changed(files) => match self.turn_of(place) {
        Some(turn) if turn.over.is_none() => (Kind::Hidden, None),
        _ => (Kind::Alone, line(Says::Step(edited_alone(files)))),
      },
      What::Call(call) => {
        let is_plan = call.is("update_plan") && call.back.as_ref().is_some_and(|(_, back)| !back.answer.failed);
        if is_plan {
          let plan = self.plan_that_stays(place);
          let kind = match plan {
            Some(_) => Kind::Steps,
            None => Kind::KeepsTextsApart,
          };
          return (kind, plan);
        }
        let over = match call.waits() {
          // The question stands below for as long as nobody has answered it.
          true => self.over(place),
          false => self.over_or_broken_off(place),
        };
        match (call.shown(over), self.lost) {
          (Shown::Nothing, _) => (Kind::KeepsTextsApart, None),
          // No line at work is there to hold it.
          (Shown::Runs(step), Some(lost)) => (Kind::Alone, line(last_seen(Says::Step(step), lost))),
          (Shown::Runs(step), None) => (Kind::KeepsTextsApart, line(Says::Step(step))),
          (Shown::Together(step), _) => (Kind::Steps, line(Says::Step(step))),
          (Shown::Alone(says), Some(lost)) => (Kind::Alone, line(last_seen(says, lost))),
          (Shown::Alone(says), None) => (Kind::Alone, line(says)),
        }
      }
    }
  }

  fn plan_that_stays(&self, place: usize) -> Option<Line> {
    let turn = self.turn_of(place).filter(|turn| turn.over.is_some())?;
    let plan = turn.plan.filter(|plan| plan.last == place)?;
    self.plan_line(plan)
  }
}

fn last_seen(mut says: Says, lost: Lost) -> Says {
  match &mut says {
    Says::Step(step) => step.state = lost.last_seen(step.state),
    Says::Wrote(wrote) => {
      if let Some(waits) = &mut wrote.waits {
        waits.state = lost.last_seen(waits.state);
      }
    }
    _ => {}
  }
  says
}

fn keep(before: &HashMap<Key, Arc<Line>>, old: Option<&Arc<Line>>, line: Line) -> Arc<Line> {
  let same = old.or_else(|| before.get(&line.key)).filter(|old| ***old == line);
  same.cloned().unwrap_or_else(|| Arc::new(line))
}
