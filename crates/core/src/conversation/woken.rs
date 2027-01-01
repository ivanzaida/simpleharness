use std::ops::Range;
use std::sync::{Arc, Weak};

use futures_util::future::BoxFuture;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use simpleharness_link::chat::{Begun, ChatId, What};
use simpleharness_link::helper::OfHelper;
use simpleharness_link::mail::{FileNow, Mail as Written, Party};
use simpleharness_link::messages::Refusal;
use simpleharness_link::question::Who;
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::Ended;
use simpleharness_link::woken::{Became, Held, OfTask, Untold};

use super::alone::{self, Reason};
use super::database::{json, sql};
use super::helpers::MailOfHelpers;
use super::memory::{Around, Cover, cover_or_why, cover_what_the_app_tells};
use super::shared::{Shared, State};
use super::{Answerer, Chat, ChatError};
use crate::agent::{Letters, Meanwhile};
use crate::helpers::Staff;
use crate::tasks::wake::{Listener, MOST_LINES};

pub(super) mod asking;
pub(super) mod chats;
pub(super) mod words;

pub(crate) const TABLES: &str = "
  CREATE TABLE chat_untold (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    number INTEGER NOT NULL,
    -- JSON: what has happened, and which agent it is for.
    news TEXT NOT NULL,
    -- JSON: why its turn could not begin.
    why TEXT,
    -- As in chat_waiting.
    given INTEGER NOT NULL,
    PRIMARY KEY (chat, number)
  ) STRICT;
";

/// Behind those of the messages that wait and of the planned ones, for a planned one can come to stand beside these.
const FIRST: u64 = 7 << 29;
const MOST_PRINTED_BY_ALL: usize = 256 * 1024;
const LEAST_PRINTED: usize = 1024;
const STOPPED_UNREAD: &str = "helper.stopped_unread";

pub(crate) type Reads = dyn Fn(&Who, &OfTask) + Send + Sync;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Note {
  by: Begun,
  of: Became,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Given {
  helper: Option<u32>,
  first: u64,
}

#[derive(Clone)]
pub(super) struct Slot {
  number: u64,
  note: Arc<Note>,
  why: Option<Refusal>,
  given: Option<Given>,
  changed: u64,
}

#[derive(Clone, Default)]
pub(super) struct ToSave {
  version: u64,
  slots: Vec<Slot>,
  gone: Vec<u64>,
}

struct Entered {
  untold_as: u64,
  entry: u64,
}

#[derive(Default)]
pub(super) struct News {
  slots: Vec<Slot>,
  last: u64,
  version: u64,
  saved: u64,
  gone: Vec<u64>,
  entered: Vec<Entered>,
  /// What was started in them goes on, and wakes nobody.
  undone_times: Vec<Range<u64>>,
  pub is_quiet: bool,
  reads: Option<Arc<Reads>>,
}

impl News {
  pub fn new(base: u64, slots: Vec<Slot>) -> Self {
    Self {
      is_quiet: !slots.is_empty(),
      last: slots
        .iter()
        .map(|slot| slot.number)
        .max()
        .unwrap_or(0)
        .max(base + FIRST),
      slots,
      ..Self::default()
    }
  }

  pub fn clear(&mut self) {
    *self = Self::default();
  }

  pub fn version(&self) -> u64 {
    self.version
  }

  pub fn is_saved(&self) -> bool {
    self.has_saved(self.version)
  }

  pub fn has_saved(&self, version: u64) -> bool {
    self.saved >= version
  }

  pub fn to_save(&self) -> Option<ToSave> {
    let new = self.slots.iter().filter(|slot| slot.changed > self.saved);
    (!self.is_saved()).then(|| ToSave {
      version: self.version,
      slots: new.cloned().collect(),
      gone: self.gone.clone(),
    })
  }

  pub fn was_saved(&mut self, saved: &ToSave) {
    self.saved = saved.version;
    self.gone.drain(..saved.gone.len());
  }

  fn add(&mut self, by: Begun, mut of: Became, why: Option<Refusal>) {
    self.version += 1;
    let printed = self
      .slots
      .iter()
      .map(|slot| of_others(&slot.note.of).len())
      .sum::<usize>();
    let own = of_others(&of).len();
    // What was cut already would say a wrong number of what is left out.
    if own > 2 * LEAST_PRINTED && printed + own > MOST_PRINTED_BY_ALL {
      match &mut of {
        Became::Task(of) => of.printed = words::both_ends(&of.printed, LEAST_PRINTED),
        Became::Helper(of) => of.said = words::ends_of_helper(&of.said, LEAST_PRINTED),
        // A message is short enough, and nobody could read again what is left out of it.
        Became::Mail(_) | Became::File(_) => {}
      }
    }
    let same = of.task().and_then(|of| {
      let is_same = |slot: &Slot| slot.given.is_none() && is_of(&slot.note.of, of.task, of.begun);
      self.slots.iter().position(is_same)
    });
    match (same, of) {
      (Some(at), Became::Task(then)) => {
        let slot = &mut self.slots[at];
        if let Became::Task(before) = &mut Arc::make_mut(&mut slot.note).of {
          go_on_with(before, *then);
        }
        (slot.why, slot.changed) = (why, self.version);
      }
      (_, of) => {
        self.last += 1;
        self.slots.push(Slot {
          number: self.last,
          note: Note { by, of }.into(),
          why,
          given: None,
          changed: self.version,
        });
      }
    }
  }

  fn change(&mut self, which: impl Fn(&Slot) -> bool, change: impl Fn(&mut Slot)) -> bool {
    let version = self.version + 1;
    for slot in self.slots.iter_mut().filter(|slot| which(slot)) {
      change(slot);
      (slot.changed, self.version) = (version, version);
    }
    self.version == version
  }

  fn take(&mut self, which: impl Fn(&Slot) -> bool) -> Vec<Slot> {
    let taken: Vec<_> = self.slots.extract_if(.., |slot| which(slot)).collect();
    self.gone.extend(taken.iter().map(|slot| slot.number));
    self.version += u64::from(!taken.is_empty());
    taken
  }

  /// One that is done begins again with it at any moment.
  pub fn has_mail_for_helpers(&self) -> bool {
    let mut slots = self.slots.iter();
    slots.any(|slot| slot.note.of.mail().is_some() && reader(&slot.note.of).is_some())
  }

  fn nobody_has(&mut self, helper: Option<u32>) -> bool {
    let had = |slot: &Slot| slot.given.is_some_and(|given| given.helper == helper);
    self.change(had, |slot| slot.given = None)
  }

  fn has_read<'a>(&self, who: &Who, all: impl IntoIterator<Item = &'a OfTask>) {
    if let Some(reads) = &self.reads {
      all.into_iter().for_each(|of| reads(who, of));
    }
  }

  pub fn without_entered(&self, before: &[Untold], up_to: u64) -> Vec<Untold> {
    let has_entered = |untold: &&Untold| {
      let mut entered = self.entered.iter();
      entered.any(|entered| entered.untold_as == untold.number && entered.entry <= up_to)
    };
    before.iter().filter(|untold| !has_entered(untold)).cloned().collect()
  }
}

fn is_of(of: &Became, task: u32, begun: u64) -> bool {
  of.task().is_some_and(|of| (of.task, of.begun) == (task, begun))
}

fn of_others(of: &Became) -> &str {
  match of {
    Became::Task(of) => &of.printed,
    Became::Helper(of) => &of.said,
    Became::Mail(_) | Became::File(_) => "",
  }
}

fn reader(of: &Became) -> Option<u32> {
  match of {
    Became::Task(of) => of.who.helper,
    Became::Mail(of) if of.unread.is_none() => of.to.helper(),
    _ => None,
  }
}

/// Whichever agent works in the chat is the one that another chat writes to.
fn is_for_the_chat(of: &Became) -> bool {
  match of {
    Became::Mail(of) => of.from.chat().or(of.to.chat()).is_some(),
    Became::File(_) => true,
    Became::Task(_) | Became::Helper(_) => false,
  }
}

/// Whoever has stopped a helper knows it, and does not want an agent to begin because of that.
fn begins_a_turn(of: &Became) -> bool {
  match of {
    Became::Helper(of) => of.ended != Ended::Stopped,
    Became::Mail(of) => of.unread.as_ref().is_none_or(|why| why.key != STOPPED_UNREAD),
    Became::File(of) => of.now == FileNow::Free,
    Became::Task(_) => true,
  }
}

/// Another chat goes on with what it has written, wherever somebody goes back to here.
fn is_undone(of: &Became, undone: &Range<u64>) -> bool {
  !chats::is_from_another(of) && undone.contains(&of.begun())
}

fn go_on_with(of: &mut OfTask, mut then: OfTask) {
  of.lines.append(&mut then.lines);
  of.more_lines += then.more_lines + of.lines.len().saturating_sub(MOST_LINES) as u64;
  of.lines.truncate(MOST_LINES);
  // What a command has left running still prints lines when its end is noted already.
  if then.ended.is_some() {
    (of.ended, of.printed) = (then.ended, then.printed);
  }
}

pub(crate) fn main_agent(name: &str) -> Who {
  Who {
    agent: name.into(),
    helper_of: None,
    helper: None,
    script: None,
  }
}

impl State {
  /// By its name, for the person can have given it another account or model since then, and it is still the same to them.
  fn is_for(&self, slot: &Slot, agent: &str) -> bool {
    let is_its_own = slot.note.by.agent == agent || is_for_the_chat(&slot.note.of);
    slot.given.is_none() && is_its_own && !self.is_for_helper(slot)
  }

  fn is_for_helper(&self, slot: &Slot) -> bool {
    // What is written to a helper that is done lets it begin again, and is never for its agent.
    let is_mail = slot.note.of.mail().is_some();
    reader(&slot.note.of).is_some_and(|helper| is_mail || self.has_helper(helper))
  }

  fn numbers(&self, which: impl Fn(&Slot) -> bool) -> Vec<u64> {
    let wanted = self.news.slots.iter().filter(|slot| which(slot));
    wanted.map(|slot| slot.number).collect()
  }

  fn next_untold(&self) -> Option<&Slot> {
    if self.news.is_quiet || self.is_enough_by_itself() {
      return None;
    }
    let goes = |slot: &&Slot| {
      let is_free = slot.given.is_none() && slot.why.is_none() && !self.is_for_helper(slot);
      is_free && begins_a_turn(&slot.note.of)
    };
    self.news.slots.iter().find(goes)
  }

  pub fn wakes_next(&self) -> bool {
    self.next_untold().is_some()
  }

  fn changed_news(&mut self) {
    self.let_go_on_alone();
    self.save_queue();
    self.follow();
  }

  pub fn hears_of(&mut self, by: Begun, mut of: Became) {
    self.masks.news(&mut of);
    let is_undone = self.news.undone_times.iter().any(|undone| is_undone(&of, undone));
    if !self.gone && !is_undone {
      self.news.add(by, of, None);
      self.changed_news();
    }
  }

  fn needs_no_word(&mut self, task: &Task, who: Option<&Who>) {
    let knows = |slot: &Slot| {
      let Some(of) = slot.note.of.task() else {
        return false;
      };
      let has_read = |who: &Who| {
        let is_it = match who.helper {
          Some(_) => of.who.helper == who.helper,
          None => slot.note.by.agent == who.agent,
        };
        // It can end while somebody reads it, and they have not heard that yet.
        is_it && (of.ended.is_none() || task.state != TaskState::Running)
      };
      slot.given.is_none() && is_of(&slot.note.of, task.id, task.begun) && who.is_none_or(has_read)
    };
    if !self.news.take(knows).is_empty() {
      self.changed_news();
    }
  }

  pub fn is_stopped(&mut self) {
    self.goal_is_paused();
    self.news.is_quiet = true;
    self.let_go_on_alone();
    if self.news.change(|_| true, |_| {}) {
      self.save_queue();
    }
    self.follow();
  }

  pub fn hears_the_person(&mut self) {
    self.alone.hears_the_person();
    self.news.is_quiet = false;
    if self.news.change(|_| true, |slot| slot.why = None) {
      self.changed_news();
    }
  }

  pub fn begins(&mut self, reason: Reason) {
    match reason {
      Reason::Person | Reason::TryAgain => self.hears_the_person(),
      // After a stop only the person ends the quiet, so a message that an agent has planned leaves it.
      Reason::Task | Reason::Plan | Reason::Script => self.alone.goes_on(),
      Reason::AllowedPlan | Reason::Goal => {}
    }
    self.goal_hears_of_turn(reason);
    self.suggestion_hears_of_turn();
    self.follows = false;
  }

  /// Has to come right before what else the turn of this agent begins with.
  pub fn tell_first(&mut self, agent: &str) -> bool {
    let numbers = self.numbers(|slot| self.is_for(slot, agent));
    self.enter_news(&numbers, agent, What::Woken)
  }

  fn enter_news(&mut self, numbers: &[u64], agent: &str, what: fn(Vec<Became>) -> What) -> bool {
    let told = self.news.take(|slot| numbers.contains(&slot.number));
    if told.is_empty() {
      return false;
    }
    let all: Vec<_> = told.iter().map(|slot| slot.note.of.clone()).collect();
    self.questions_are_told(&all);
    self
      .news
      .has_read(&main_agent(agent), all.iter().filter_map(Became::task));
    let entry = self.append(what(all).into());
    let entered = told.iter().map(|slot| Entered {
      untold_as: slot.number,
      entry,
    });
    self.news.entered.extend(entered);
    true
  }

  pub fn enter_given_news(&mut self, first: u64) {
    let numbers = self.numbers(|slot| slot.given == Some(Given { helper: None, first }));
    if let Some(agent) = self.turn.as_ref().map(|turn| turn.by.agent.clone()) {
      self.enter_news(&numbers, &agent, What::WokenMeanwhile);
    }
  }

  pub fn has_news_for(&self, agent: &str) -> bool {
    self.news.slots.iter().any(|slot| self.is_for(slot, agent))
  }

  fn has_news_for_helper(&self, helper: u32) -> bool {
    self.news.slots.iter().any(|slot| is_new_for_helper(slot, helper))
  }

  pub fn nobody_has_news(&mut self) {
    if self.news.nobody_has(None) {
      self.save_queue();
    }
  }

  pub fn helper_has_news(&mut self, helper: u32, all: &[OfTask]) {
    let has = |slot: &Slot| {
      let mut all = all.iter();
      slot.given.is_some_and(|given| given.helper == Some(helper))
        && all.any(|of| is_of(&slot.note.of, of.task, of.begun))
    };
    if let Some(of) = self.news.take(has).first().and_then(|first| first.note.of.task()) {
      self.news.has_read(&of.who, all);
      self.save_queue();
    }
  }

  pub fn helper_has_read(&mut self, helper: u32, all: &[Written]) {
    let has = |slot: &Slot| {
      let mail = slot.note.of.mail().filter(|_| is_to_helper(slot, helper));
      mail.is_some_and(|mail| {
        all
          .iter()
          .any(|read| is_written_with(mail, &read.written_by, read.entry))
      })
    };
    if !self.news.take(has).is_empty() {
      self.save_queue();
    }
  }

  pub fn helper_begins_with(&mut self, helper: u32, call: &str, entry: Option<u64>) {
    let is_it = |slot: &Slot| {
      let mail = slot.note.of.mail().filter(|_| is_to_helper(slot, helper));
      mail.is_some_and(|mail| is_written_with(mail, call, entry))
    };
    if !self.news.take(is_it).is_empty() {
      self.save_queue();
    }
  }

  /// What is written to a helper stays only for one that is done, for it begins again with that.
  pub fn helper_is_done(&mut self, helper: u32, ended: &Ended) {
    self.news.nobody_has(Some(helper));
    self.asks_no_more(helper);
    let is_of_it = |slot: &Slot| slot.note.of.task().is_some_and(|of| of.who.helper == Some(helper));
    if self.news.change(is_of_it, |_| {}) {
      self.changed_news();
    }
    self.reads_no_more(helper, ended);
  }

  fn reads_no_more(&mut self, helper: u32, ended: &Ended) {
    match ended {
      Ended::Done => {}
      Ended::Failed(_) => self.has_not_read(helper, |name| told!("helper.failed_unread", name)),
      Ended::Stopped | Ended::Interrupted => self.has_not_read(helper, stopped_unread),
    }
  }

  fn has_not_read(&mut self, helper: u32, why: impl Fn(&str) -> Told) {
    let comes_back = |slot: &mut Slot| is_back(&mut Arc::make_mut(&mut slot.note).of, &why);
    if self.news.change(|slot| is_to_helper(slot, helper), comes_back) {
      self.changed_news();
    }
  }

  fn give_news(&mut self, numbers: &[u64], helper: Option<u32>, cover: &Cover) -> Option<Meanwhile> {
    let first = *numbers.first()?;
    let is_given = |slot: &Slot| numbers.contains(&slot.number);
    let given = Given { helper, first };
    self.news.change(is_given, |slot| slot.given = Some(given));
    self.save_queue();
    let given = self.news.slots.iter().filter(|slot| is_given(slot));
    let mut news = What::WokenMeanwhile(given.map(|slot| slot.note.of.clone()).collect());
    cover_what_the_app_tells(&mut news, cover);
    let What::WokenMeanwhile(all) = &news else { return None };
    Some(Meanwhile {
      number: first,
      text: cover(words::told(&all.iter().collect::<Vec<_>>(), helper.is_some())),
      images: Vec::new(),
      is_from_app: true,
    })
  }

  pub fn news_go_back(&mut self, undone: Range<u64>, untold: Vec<(Begun, Became)>) {
    self.news.take(|slot| is_undone(&slot.note.of, &undone));
    // Nobody works any more who could wait for the answer.
    let untold = untold.into_iter().filter(|(_, of)| !is_question(of));
    // It has happened after all that is untold again, also to the same command.
    let later = self.news.take(|slot| slot.given.is_none());
    let untold = untold.map(|(by, of)| (by, of, None));
    let later = later.into_iter().map(|slot| {
      let Note { by, of } = Arc::unwrap_or_clone(slot.note);
      (by, of, slot.why)
    });
    for (by, of, why) in untold.chain(later) {
      if !is_undone(&of, &undone) {
        self.news.add(by, of, why);
      }
    }
    self.news.undone_times.push(undone);
    self.is_stopped();
    // That does nothing if none is left, and those that are gone are still in the database.
    if !self.news.is_saved() {
      self.save_queue();
    }
  }

  pub fn untold(&self) -> Vec<Untold> {
    let untold = self.news.slots.iter().map(|slot| Untold {
      number: slot.number,
      of: slot.note.of.clone(),
      by: slot.note.by.clone(),
      held: self.held(slot),
    });
    untold.collect()
  }

  pub fn knows_what_is_left(&mut self, helper: OfHelper) {
    let is_it = |slot: &Slot| {
      let of = slot.note.of.helper();
      of.is_some_and(|of| (of.helper, of.begun) == (helper.helper, helper.begun))
    };
    let know = |slot: &mut Slot| Arc::make_mut(&mut slot.note).of = helper.clone().into();
    if self.news.change(is_it, know) {
      self.save_queue();
    }
  }

  fn held(&self, slot: &Slot) -> Option<Held> {
    let works = self.turn.as_ref().map(|turn| &*turn.by.agent);
    match &slot.why {
      _ if self.is_for_helper(slot) || works == Some(&*slot.note.by.agent) => None,
      _ if works.is_some() && is_for_the_chat(&slot.note.of) => None,
      Some(why) => Some(Held::Refused(why.clone())),
      None if self.news.is_quiet => Some(Held::UntilAWord),
      None => (works.is_none() && self.is_enough_by_itself()).then_some(Held::Enough(alone::MOST)),
    }
  }
}

fn is_new_for_helper(slot: &Slot, helper: u32) -> bool {
  slot.given.is_none() && reader(&slot.note.of) == Some(helper)
}

fn is_to_helper(slot: &Slot, helper: u32) -> bool {
  slot.note.of.mail().is_some() && reader(&slot.note.of) == Some(helper)
}

fn is_written_with(mail: &Written, call: &str, entry: Option<u64>) -> bool {
  (&*mail.written_by, mail.entry) == (call, entry)
}

fn is_question(of: &Became) -> bool {
  of.mail().is_some_and(|mail| mail.from.helper().is_some())
}

fn stopped_unread(name: &str) -> Told {
  told!("helper.stopped_unread", name)
}

fn is_back(of: &mut Became, why: impl Fn(&str) -> Told) {
  if let Became::Mail(mail) = of
    && let Party::Helper { name, .. } = &mail.to
  {
    mail.unread = Some(why(name));
  }
}

pub(super) fn not_read_by_a_stopped_helper(mail: Written) -> Became {
  let mut of = mail.into();
  is_back(&mut of, stopped_unread);
  of
}

impl Shared {
  pub async fn give_news(&self, begun: u64, around: &dyn Around) -> Option<Meanwhile> {
    {
      let state = self.state();
      let turn = state.turn.as_ref().filter(|turn| turn.begun == begun)?;
      state.has_news_for(&turn.by.agent).then_some(())?;
    }
    let cover = cover_or_why(around.cover().await);
    let given = self.change(|state| {
      let turn = state.turn.as_ref().filter(|turn| turn.begun == begun)?;
      let agent = turn.by.agent.clone();
      let numbers = state.numbers(|slot| state.is_for(slot, &agent));
      state.give_news(&numbers, None, &cover)
    })?;
    self.queue_saved().await;
    Some(given)
  }
}

impl Chat {
  pub fn when_told(&self, reads: impl Fn(&Who, &OfTask) + Send + Sync + 'static) {
    self.shared.state().news.reads = Some(Arc::new(reads));
  }

  pub fn bell(&self) -> Arc<dyn Listener> {
    Arc::new(Bell(Arc::downgrade(&self.shared)))
  }

  pub fn next_to_wake(&self) -> Option<Begun> {
    let state = self.shared.state();
    let next = state.next_untold().filter(|_| state.follows)?;
    Some(next.note.by.clone())
  }

  /// `by` is what became of `to`: an account can have got another name.
  pub async fn wake(&self, to: &Begun, by: Answerer, reason: Reason) -> Result<bool, ChatError> {
    // Somebody can have stopped the chat since the agent was made ready.
    let is_stopped = |state: &State| reason == Reason::Task && !state.follows;
    let enters = |state: &mut State| !is_stopped(state) && state.tell_first(&to.agent);
    match self.begin_by_itself(reason, by, enters).await {
      Err(ChatError::Working | ChatError::Alone) => Ok(false),
      begun => begun,
    }
  }

  pub fn cannot_wake(&self, by: &Begun, why: &Refusal) {
    self.shared.change(|state| {
      let is_for_it = |slot: &Slot| {
        let its = &slot.note.by;
        slot.given.is_none() && (&its.agent, &its.account) == (&by.agent, &by.account)
      };
      state.news.change(is_for_it, |slot| slot.why = Some(why.clone()));
      state.changed_news();
    });
  }

  pub fn wants_told(&self, untold: u64, with: Option<Begun>) -> Result<Option<Begun>, ChatError> {
    self.shared.change(|state| {
      state.can_be_saved()?;
      let slot = state.news.slots.iter().find(|slot| slot.number == untold);
      let Some(before) = slot
        .filter(|slot| slot.given.is_none())
        .map(|slot| slot.note.by.clone())
      else {
        return Ok(None);
      };
      if state.goes_back {
        return Err(ChatError::Working);
      }
      let by = with.unwrap_or_else(|| before.clone());
      let has_moved = |slot: &Slot| slot.given.is_none() && slot.note.by == before;
      state
        .news
        .change(has_moved, |slot| Arc::make_mut(&mut slot.note).by = by.clone());
      state.hears_the_person();
      Ok(state.turn.is_none().then_some(by))
    })
  }
}

struct Bell(Weak<Shared>);

impl Listener for Bell {
  fn hears_of_tasks_of(&self, who: &Who) -> Option<Begun> {
    let chat = self.0.upgrade()?;
    let state = chat.state();
    match who.helper {
      // It can work on after the turn, and beside one of another agent.
      Some(helper) => state.helpers_work_for.get(&helper).cloned(),
      None => state.turn.as_ref().map(|turn| turn.by.clone()),
    }
  }

  fn reader(&self, who: &Who, to: &Begun) -> Who {
    let works = |helper| self.0.upgrade().is_some_and(|chat| chat.state().has_helper(helper));
    match who.helper {
      Some(helper) if works(helper) => who.clone(),
      _ => main_agent(&to.agent),
    }
  }

  fn tell(&self, to: &Begun, of: OfTask) {
    if let Some(chat) = self.0.upgrade() {
      chat.change(|state| state.hears_of(to.clone(), of.into()));
    }
  }

  fn needs_no_word(&self, task: &Task, who: Option<&Who>) {
    if let Some(chat) = self.0.upgrade() {
      chat.change(|state| state.needs_no_word(task, who));
    }
  }
}

pub(super) struct MailOfHelper {
  pub chat: Weak<Shared>,
  pub staff: Weak<dyn Staff>,
  pub helper: u32,
}

impl MailOfHelpers {
  pub fn taken(&self, helper: u32, first: u64) -> (Vec<OfTask>, Vec<Written>) {
    let Some(chat) = self.chat().upgrade() else {
      return Default::default();
    };
    let state = chat.state();
    let helper = Some(helper);
    let taken = state.news.slots.iter();
    let taken = taken.filter(|slot| slot.given == Some(Given { helper, first }));
    let taken: Vec<_> = taken.map(|slot| &slot.note.of).collect();
    let tasks = taken.iter().filter_map(|of| of.task().cloned());
    (
      tasks.collect(),
      taken.iter().filter_map(|of| of.mail().cloned()).collect(),
    )
  }

  pub fn writes(&self, by: Begun, mail: Written) {
    if let Some(chat) = self.chat().upgrade() {
      chat.change(|state| state.hears_of(by, mail.into()));
    }
  }

  pub fn left_for(&self, helper: u32) -> Option<Written> {
    let chat = self.chat().upgrade()?;
    let state = chat.state();
    let left = state.news.slots.iter().find(|slot| is_to_helper(slot, helper))?;
    left.note.of.mail().cloned()
  }

  pub fn is_stopped_unread(&self, helper: u32) {
    if let Some(chat) = self.chat().upgrade() {
      chat.change(|state| state.has_not_read(helper, stopped_unread));
    }
  }

  pub fn reads_no_more(&self, helper: u32, ended: &Ended) {
    if let Some(chat) = self.chat().upgrade() {
      chat.change(|state| state.reads_no_more(helper, ended));
    }
  }

  pub fn cannot_be_read(&self, helper: u32, why: &Told) {
    if let Some(chat) = self.chat().upgrade() {
      chat.change(|state| state.has_not_read(helper, |_| why.clone()));
    }
  }
}

impl Letters for MailOfHelper {
  fn is_empty(&self) -> bool {
    let chat = self.chat.upgrade();
    chat.is_none_or(|chat| !chat.state().has_news_for_helper(self.helper))
  }

  /// Nobody waits until it is saved: with the runner the helper ends as well, and then the agent of the chat is told.
  fn give(&self) -> BoxFuture<'_, Vec<Meanwhile>> {
    Box::pin(async {
      let Some((chat, staff)) = self.chat.upgrade().zip(self.staff.upgrade()) else {
        return Vec::new();
      };
      if self.is_empty() {
        return Vec::new();
      }
      let cover = cover_or_why(staff.cover().await);
      let given = chat.change(|state| {
        let numbers = state.numbers(|slot| is_new_for_helper(slot, self.helper));
        state.give_news(&numbers, Some(self.helper), &cover)
      });
      given.into_iter().collect()
    })
  }
}

pub(super) fn save(change: &Transaction, chat: ChatId, new: &ToSave) -> rusqlite::Result<()> {
  let id = sql(chat);
  for number in &new.gone {
    let mut remove = change.prepare_cached("DELETE FROM chat_untold WHERE chat = ? AND number = ?")?;
    remove.execute([id, sql(*number)])?;
  }
  for slot in &new.slots {
    let mut put = change.prepare_cached("INSERT OR REPLACE INTO chat_untold VALUES (?, ?, ?, ?, ?)")?;
    let why = slot.why.as_ref().map(json).transpose()?;
    let is_given = slot.given.is_some_and(|given| given.helper.is_none());
    put.execute(params![id, sql(slot.number), json(&*slot.note)?, why, is_given])?;
  }
  Ok(())
}

/// For the next runner, which has numbers of its own. It is held until the person says something, as all that it finds.
pub(super) fn leave(change: &Transaction, chat: ChatId, nth: u64, by: Begun, of: Became) -> rusqlite::Result<()> {
  let note = json(&Note { by, of })?;
  let leave = "INSERT INTO chat_untold (chat, number, news, given) VALUES (?, ?, ?, 0)";
  change.execute(leave, params![sql(chat), sql(FIRST + nth), note])?;
  Ok(())
}

/// After a crash no helper works any more. What was written to one is back with its agent, and nobody waits for an answer.
pub(super) fn no_helper_reads(change: &Transaction) -> rusqlite::Result<()> {
  let mut find = change.prepare("SELECT DISTINCT chat FROM chat_untold WHERE news LIKE '%\"written_by\"%'")?;
  let chats = find.query_map([], |row| row.get::<_, i64>(0))?;
  for chat in chats.collect::<Result<Vec<_>, _>>()? {
    for (number, mut note, _) in notes(change, chat.unsigned_abs(), false)? {
      if is_question(&note.of) {
        change.execute(
          "DELETE FROM chat_untold WHERE chat = ? AND number = ?",
          [chat, sql(number)],
        )?;
      } else if note.of.mail().is_some() && reader(&note.of).is_some() {
        is_back(&mut note.of, stopped_unread);
        change.execute(
          "UPDATE chat_untold SET news = ? WHERE chat = ? AND number = ?",
          params![json(&note)?, chat, sql(number)],
        )?;
      }
    }
  }
  Ok(())
}

pub(super) fn take_given(change: &Transaction, chat: ChatId) -> rusqlite::Result<Option<What>> {
  let given = notes(change, chat, true)?;
  change.execute("DELETE FROM chat_untold WHERE chat = ? AND given", [sql(chat)])?;
  let all: Vec<_> = given.into_iter().map(|(_, note, _)| note.of).collect();
  Ok((!all.is_empty()).then_some(What::WokenMeanwhile(all)))
}

pub(super) fn find(look: &Connection, chat: ChatId) -> rusqlite::Result<Vec<Slot>> {
  let found = notes(look, chat, false)?.into_iter().map(|(number, note, why)| Slot {
    number,
    note: note.into(),
    why,
    given: None,
    changed: 0,
  });
  Ok(found.collect())
}

fn notes(look: &Connection, chat: ChatId, only_given: bool) -> rusqlite::Result<Vec<(u64, Note, Option<Refusal>)>> {
  let find = "SELECT number, news, why FROM chat_untold WHERE chat = ? AND given >= ? ORDER BY number";
  let mut find = look.prepare_cached(find)?;
  let mut rows = find.query([sql(chat), i64::from(only_given)])?;
  let mut notes = Vec::new();
  while let Some(row) = rows.next()? {
    let number = row.get::<_, i64>(0)?.unsigned_abs();
    let why = row.get_ref(2)?.as_str_or_null()?;
    let why = why.and_then(|why| serde_json::from_str(why).ok());
    match serde_json::from_str(row.get_ref(1)?.as_str()?) {
      Ok(note) => notes.push((number, note, why)),
      Err(error) => tracing::error!(%error, chat, number, "what has happened to a command cannot be read"),
    }
  }
  Ok(notes)
}

#[cfg(test)]
mod tests {
  use simpleharness_link::woken::TaskEnd;

  use super::*;

  fn by() -> Begun {
    Begun {
      agent: "Codex".into(),
      account: "main".into(),
      model: None,
      effort: None,
    }
  }

  fn has_ended(task: u32, printed: &str) -> OfTask {
    OfTask {
      task,
      who: main_agent("Codex"),
      call: "a".into(),
      command: "test".into(),
      description: None,
      begun: 1,
      ended: Some(TaskEnd {
        code: 0,
        at: 2,
        left_running: true,
      }),
      lines: Vec::new(),
      more_lines: 0,
      printed: printed.into(),
    }
  }

  fn has_printed(task: u32, line: &str) -> OfTask {
    OfTask {
      ended: None,
      lines: vec![line.into()],
      ..has_ended(task, "")
    }
  }

  #[test]
  fn woken_agents_leave_no_more_than_so_much_untold() {
    let printed = "a".repeat(32 * 1024);
    for has_lines_first in [false, true] {
      let mut news = News::default();
      if has_lines_first {
        (1..=100).for_each(|task| news.add(by(), has_printed(task, "error 1").into(), None));
      }
      (1..=100).for_each(|task| news.add(by(), has_ended(task, &printed).into(), None));
      let kept = |slot: &Slot| of_others(&slot.note.of).len();
      let all: usize = news.slots.iter().map(kept).sum();
      assert!(all < MOST_PRINTED_BY_ALL + 100 * 2 * LEAST_PRINTED, "{all}");
      assert_eq!((news.slots.len(), kept(&news.slots[0])), (100, printed.len()));
      let last = of_others(&news.slots[99].note.of);
      let left_out = "[31 KB are left out here. `task_output` with `from_start` reads it.]";
      assert!(last.contains(left_out), "{last}");
      let last = last.to_owned();
      news.add(by(), has_ended(101, &last).into(), None);
      assert_eq!(of_others(&news.slots[100].note.of), last);
    }
  }
}
