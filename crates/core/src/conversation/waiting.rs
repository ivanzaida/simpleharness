use std::collections::BTreeSet;
use std::pin::pin;
use std::sync::Arc;

use futures_util::FutureExt;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use simpleharness_link::chat::{Begun, ChatId, Entry, Goes, Message, Picture, Waiting, What};
use simpleharness_link::commands::Command;
use simpleharness_link::later::PlannedBy;
use simpleharness_link::messages::Refusal;
use simpleharness_link::scripts::Script;

use super::ChatError;
use super::alone::Reason;
use super::database::{json, raw, sql};
use super::kind::names_pictures;
use super::later::{self, Origin, Plan};
use super::shared::{New, Running, Shared, State, named};
use super::woken::words;
use crate::agent::Meanwhile;
use crate::tools::Image;

pub(crate) const TABLES: &str = "
  -- The messages that no agent has yet.
  CREATE TABLE chat_waiting (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    number INTEGER NOT NULL,
    place INTEGER NOT NULL,
    -- JSON: its words, the names of its pictures, and for whom it is.
    message TEXT NOT NULL,
    -- JSON: why its turn could not begin.
    why TEXT,
    -- 1 while an agent is about to get it. If that is still so when a runner begins, nobody knows whether it has.
    given INTEGER NOT NULL,
    PRIMARY KEY (chat, number)
  ) STRICT;
";

pub(super) const MOST: usize = 50;
const MOST_PLACES_KEPT: usize = 50;
/// Between two pieces of a text no number may be left out, so an entry never shares its counting with what waits.
const FIRST: u64 = 1 << 31;
pub(super) const SHOWN: usize = 1000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Letter {
  pub text: String,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub pictures: Vec<Picture>,
  pub by: Begun,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub planned: Option<Origin>,
  /// It always begins a turn of its own: with `/plan` that can only read, and a skill such as one that commits is for when the
  /// work is done.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub command: Option<Command>,
  /// The run that has sent it and waits for the answer. So this begins a turn of its own as well.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub script: Option<Script>,
}

impl Letter {
  fn goes_into_a_turn_of(&self, by: &Begun) -> bool {
    self.by == *by && self.command.is_none() && self.script.is_none()
  }

  pub fn planned_by(&self) -> Option<PlannedBy> {
    self.planned.as_ref()?.planned_by()
  }
}

#[derive(Clone)]
pub(super) struct Slot {
  number: u64,
  letter: Arc<Letter>,
  /// Then only its place is still here.
  is_taken_out: bool,
  is_sent: bool,
  steers: bool,
  is_given: bool,
  is_sent_now: bool,
  why: Option<Refusal>,
  /// Until an agent is about to get it, or it is held back, the disk still has it like this and not as one that waits.
  still_planned: Option<Arc<Plan>>,
}

impl Slot {
  fn goes_after_step(&self, by: &Begun) -> bool {
    (self.steers || self.letter.planned.is_some()) && self.letter.goes_into_a_turn_of(by)
  }

  fn was_sent_now_and_waits(&self) -> bool {
    self.is_sent && self.is_sent_now && !self.steers
  }
}

pub(super) enum Comes {
  Goes(Arc<Plan>),
  IsMissed { why: Option<Refusal> },
}

#[derive(Clone)]
pub(super) struct ToSave {
  version: u64,
  slots: Vec<Slot>,
  pub images: Vec<(Picture, Image)>,
  gone: Vec<(u64, Arc<Letter>)>,
}

impl ToSave {
  pub fn pictures_let_go(&self) -> impl Iterator<Item = String> {
    let pictures = self.gone.iter().flat_map(|(_, letter)| &letter.pictures);
    pictures.map(|picture| picture.name.clone())
  }
}

#[derive(Clone, Copy, PartialEq)]
enum Order {
  /// Before those that were sent now earlier.
  Next,
  /// Behind those, and never behind one that stood after it.
  AsPressed,
}

struct Entered {
  waited_as: u64,
  entry: u64,
}

pub(super) enum Fate {
  Waits,
  Entered(u64),
  /// It does not go by itself any more, or was taken out.
  Held(Option<Refusal>),
}

#[derive(Default)]
pub(super) struct Queue {
  slots: Vec<Slot>,
  last: u64,
  version: u64,
  saved: u64,
  /// These two only until they are saved.
  images: Vec<(Picture, Image)>,
  gone: Vec<(u64, Arc<Letter>)>,
  entered: Vec<Entered>,
}

impl Queue {
  pub fn new(base: u64, slots: Vec<Slot>) -> Self {
    Self {
      slots,
      last: base + FIRST,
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
    self.saved >= self.version
  }

  pub fn to_save(&self) -> ToSave {
    let here = self.here().filter(|slot| slot.still_planned.is_none());
    ToSave {
      version: self.version,
      slots: here.cloned().collect(),
      images: self.images.clone(),
      gone: self.gone.clone(),
    }
  }

  pub fn still_planned(&self) -> impl Iterator<Item = &Plan> {
    self.slots.iter().filter_map(|slot| slot.still_planned.as_deref())
  }

  pub fn is_no_longer_planned(&mut self, plan: u64) {
    let of_plan = |slot: &&mut Slot| slot.letter.planned.as_ref().is_some_and(|origin| origin.plan == plan);
    let slots = self.slots.iter_mut().filter(of_plan);
    slots.for_each(|slot| slot.still_planned = None);
  }

  /// `false` if it does not go. If the last one of the same series still waits, that goes for both, and one that was missed gives
  /// its place to this one.
  pub fn comes(&mut self, number: u64, letter: Letter, how: Comes) -> bool {
    let plan = letter.planned.as_ref().map(|origin| origin.plan);
    let is_before = |slot: &Slot| {
      let origin = slot.letter.planned.as_ref();
      origin.map(|origin| origin.plan) == plan && !slot.is_given && !slot.is_taken_out
    };
    if let Some(at) = self.slots.iter().position(is_before) {
      if self.slots[at].is_sent {
        return false;
      }
      let before = self.slots.remove(at);
      self.gone.push((before.number, before.letter));
    }
    let (is_sent, still_planned, why) = match how {
      Comes::Goes(plan) => (true, Some(plan), None),
      Comes::IsMissed { why } => (false, None, why),
    };
    self.waits_at_the_end(number, letter);
    if let Some(slot) = self.slots.last_mut() {
      (slot.is_sent, slot.still_planned, slot.why) = (is_sent, still_planned, why);
    }
    is_sent
  }

  /// What somebody is changing at that moment stays with them.
  pub fn goes_back(&mut self, before: u64) -> bool {
    let is_gone = |slot: &mut Slot| {
      let origin = slot.letter.planned.as_ref();
      !slot.is_taken_out && origin.is_some_and(|origin| origin.is_of_an_agent_since(before))
    };
    let gone: Vec<_> = self.slots.extract_if(.., is_gone).collect();
    self.version += u64::from(!gone.is_empty());
    self
      .gone
      .extend(gone.iter().map(|slot| (slot.number, slot.letter.clone())));
    !gone.is_empty()
  }

  pub fn waits_at_the_end(&mut self, number: u64, letter: Letter) {
    let slot = Slot {
      number,
      letter: letter.into(),
      is_taken_out: false,
      is_sent: true,
      steers: false,
      is_given: false,
      is_sent_now: false,
      why: None,
      still_planned: None,
    };
    self.insert(self.slots.len(), slot);
  }

  pub fn was_saved(&mut self, saved: &ToSave) {
    self.saved = saved.version;
    self.images.drain(..saved.images.len());
    self.gone.drain(..saved.gone.len());
  }

  pub fn picture(&self, name: &str) -> Option<Image> {
    let found = self.images.iter().find(|(picture, _)| picture.name == name);
    found.map(|(_, image)| image.clone())
  }

  fn here(&self) -> impl Iterator<Item = &Slot> {
    self.slots.iter().filter(|slot| !slot.is_taken_out)
  }

  fn sent(&self) -> impl Iterator<Item = &Slot> {
    self.here().filter(|slot| slot.is_sent)
  }

  fn find(&self, number: u64) -> Option<&Slot> {
    self.here().find(|slot| slot.number == number)
  }

  fn has_for(&self, by: &Begun) -> bool {
    self
      .sent()
      .take_while(|slot| slot.steers || slot.goes_after_step(by))
      .any(|slot| !slot.is_given && slot.goes_after_step(by))
  }

  fn give(&mut self, by: &Begun) -> Vec<(u64, Arc<Letter>)> {
    let sent = self.slots.iter_mut().filter(|slot| slot.is_sent && !slot.is_taken_out);
    let for_it = sent.take_while(|slot| slot.steers || slot.goes_after_step(by));
    let given = for_it
      .filter(|slot| !slot.is_given && slot.goes_after_step(by))
      .map(|slot| {
        (slot.is_given, slot.still_planned) = (true, None);
        (slot.number, slot.letter.clone())
      });
    let given: Vec<_> = given.collect();
    self.version += u64::from(!given.is_empty());
    given
  }

  fn nobody_has(&mut self) -> bool {
    let given = self.slots.iter_mut().filter(|slot| slot.is_given);
    let count = given.map(|slot| slot.is_given = false).count();
    self.version += u64::from(count > 0);
    count > 0
  }

  fn is_full(&self) -> bool {
    self.here().count() >= MOST
  }

  fn remove(&mut self, number: u64) -> Option<Slot> {
    let at = self.slots.iter().position(|slot| slot.number == number)?;
    Some(self.slots.remove(at))
  }

  fn insert(&mut self, at: usize, slot: Slot) {
    self.slots.insert(at.min(self.slots.len()), slot);
    self.version += 1;
  }

  fn after_steering(&self) -> usize {
    self.slots.iter().rposition(|slot| slot.steers).map_or(0, |at| at + 1)
  }

  fn add(
    &mut self,
    message: Message,
    by: Begun,
    place: Option<u64>,
    script: Option<Script>,
    steer: bool,
    works: Option<&Begun>,
  ) -> u64 {
    let taken_out = |slot: &Slot| slot.is_taken_out && Some(slot.number) == place;
    let at = self.slots.iter().position(taken_out);
    let previous = at.map(|at| self.slots.remove(at)).filter(|slot| slot.steers);
    self.last += 1;
    let letter = self.keep(message, by, None, script);
    // Another agent may have begun a turn while this message was in the box.
    let keeps_place = previous
      .as_ref()
      .is_some_and(|slot| letter.goes_into_a_turn_of(&slot.letter.by));
    let steers = keeps_place || steer && works.is_some_and(|by| letter.goes_into_a_turn_of(by));
    let at = match (previous.is_some(), steers) {
      (false, true) => self.after_steering(),
      (true, false) => self.slots.len(),
      _ => at.unwrap_or(self.slots.len()),
    };
    let slot = Slot {
      number: self.last,
      letter,
      is_taken_out: false,
      is_sent: true,
      steers,
      is_given: false,
      is_sent_now: false,
      why: None,
      still_planned: None,
    };
    self.insert(at, slot);
    self.last
  }

  fn keep(&mut self, message: Message, by: Begun, planned: Option<Origin>, script: Option<Script>) -> Arc<Letter> {
    let images = named(message.images);
    let pictures = images.iter().map(|(picture, _)| picture.clone()).collect();
    self.images.extend(images);
    Arc::new(Letter {
      text: message.text,
      pictures,
      by,
      planned,
      command: message.command,
      script,
    })
  }

  fn take_out(&mut self, number: u64) -> bool {
    let mut free = self.slots.iter_mut().filter(|slot| !slot.is_given);
    let Some(slot) = free.find(|slot| slot.number == number) else {
      return false;
    };
    if std::mem::replace(&mut slot.is_taken_out, true) {
      return false;
    }
    slot.still_planned = None;
    self.gone.push((number, slot.letter.clone()));
    self.version += 1;
    let places = self.slots.iter().filter(|slot| slot.is_taken_out).count();
    if places > MOST_PLACES_KEPT
      && let Some(first) = self.slots.iter().position(|slot| slot.is_taken_out)
    {
      self.slots.remove(first);
    }
    true
  }

  /// Without a place of its own, after a new start, it stands where its number says and is not sent.
  fn put_back(&mut self, number: u64, message: Message, by: Begun) {
    let at = self.slots.iter().position(|slot| slot.number == number);
    let (at, is_sent, steers, is_sent_now, why, planned, script) = match at {
      Some(at) => {
        let Slot {
          is_sent,
          steers,
          is_sent_now,
          why,
          letter,
          ..
        } = self.slots.remove(at);
        let (planned, script) = (letter.planned.clone(), letter.script.clone());
        (at, is_sent, steers, is_sent_now, why, planned, script)
      }
      None => {
        let behind = self.slots.iter().position(|slot| slot.number > number);
        (
          behind.unwrap_or(self.slots.len()),
          false,
          false,
          false,
          None,
          None,
          None,
        )
      }
    };
    let letter = self.keep(message, by, planned, script);
    self.insert(
      at,
      Slot {
        number,
        letter,
        is_taken_out: false,
        is_sent,
        steers,
        is_given: false,
        is_sent_now,
        why,
        still_planned: None,
      },
    );
  }

  /// To where it is the next one: `works` is the agent that still gets those in front that are for it.
  fn send_now(&mut self, number: u64, works: Option<&Begun>, takes_messages: bool, order: Order) {
    let stood_at = self.slots.iter().position(|slot| slot.number == number);
    let Some((stood_at, mut slot)) = stood_at.zip(self.remove(number)) else {
      return;
    };
    let pressed_before = match order {
      Order::Next => None,
      Order::AsPressed => {
        let waits = |slot: &Slot| slot.was_sent_now_and_waits() && !slot.is_taken_out;
        self.slots.iter().rposition(waits)
      }
    };
    // One that was pressed before as well is the first of them now, or it would have been passed over.
    let keeps_behind = pressed_before.is_some() && !slot.was_sent_now_and_waits();
    (slot.is_sent, slot.is_sent_now, slot.why) = (true, true, None);
    let mut at = self.after_steering();
    let can_steer = takes_messages && works.is_some_and(|by| slot.letter.goes_into_a_turn_of(by));
    if can_steer && slot.letter.planned.is_none() && !keeps_behind {
      slot.steers = true;
    } else if let Some(by) = works.filter(|by| !slot.letter.goes_into_a_turn_of(by)) {
      let sent = self.slots.iter().enumerate();
      let sent = sent.filter(|(_, slot)| slot.is_sent && !slot.is_taken_out);
      let for_it = sent.take_while(|(_, slot)| slot.letter.goes_into_a_turn_of(by));
      at = for_it.last().map_or(at, |(at, _)| at + 1);
    }
    if order == Order::AsPressed && !slot.steers {
      at = pressed_before.map_or(at.min(stood_at), |before| at.max(before + 1));
    }
    self.insert(at, slot);
  }

  /// `takes` is the agent at work, if it takes messages.
  fn first_to_send(&self, takes: Option<&Begun>) -> Option<u64> {
    let can_go = |(slot, is_passed_over): &(&Slot, bool)| {
      let is_on_its_way = slot.steers || slot.is_given;
      let can_steer = || takes.is_some_and(|by| slot.letter.goes_into_a_turn_of(by));
      !is_passed_over && !is_on_its_way && (!slot.is_sent || can_steer())
    };
    self.here_or_passed_over().find(can_go).map(|(slot, _)| slot.number)
  }

  fn here_or_passed_over(&self) -> impl Iterator<Item = (&Slot, bool)> {
    let mut is_behind = false;
    self.here().map(move |slot| {
      let waits = slot.was_sent_now_and_waits();
      let is_passed_over = slot.letter.planned.is_some() || waits && is_behind;
      is_behind |= waits;
      (slot, is_passed_over)
    })
  }

  fn enter(&mut self, number: u64) -> Option<Arc<Letter>> {
    self.find(number)?;
    let slot = self.remove(number)?;
    self.gone.push((number, slot.letter.clone()));
    self.version += 1;
    Some(slot.letter)
  }

  pub fn next(&self) -> Option<u64> {
    self.sent().next().map(|slot| slot.number)
  }

  /// Also of those that were taken out, for they come back as they were.
  pub fn hold_back(&mut self) -> bool {
    let some_go = self.sent().next().is_some();
    let slots = self.slots.iter_mut();
    slots.for_each(|slot| (slot.is_sent, slot.steers, slot.still_planned) = (false, false, None));
    self.version += u64::from(some_go);
    some_go
  }

  /// Only before [`Self::hold_back`], after which nobody knows any more which of them were to go.
  fn misses_its_time(&mut self, why: &Refusal) {
    let was_for = |slot: &Slot| slot.letter.planned.as_ref().and_then(|origin| origin.was_for);
    let goes = self.slots.iter_mut().filter(|slot| slot.is_sent);
    let at_a_time = goes.filter(|slot| was_for(slot).is_some());
    at_a_time.for_each(|slot| slot.why = Some(why.clone()));
  }

  pub fn shown(&self, works: Option<&Running>) -> Vec<Waiting> {
    let after = |by: &Begun| Goes::AfterTurn(by.agent.clone());
    let mut ahead = works.map(|turn| &turn.by);
    let mut goes = match works {
      Some(turn) if turn.takes_messages => Goes::AfterStep,
      Some(turn) => after(&turn.by),
      None => Goes::Now,
    };
    let shown = |slot: &Slot, is_passed_over, goes| Waiting {
      number: slot.number,
      words: if goes == Goes::Unread {
        slot.letter.text.clone()
      } else {
        slot.letter.text.chars().take(SHOWN).collect()
      },
      pictures: slot.letter.pictures.clone(),
      by: slot.letter.by.clone(),
      goes,
      was_for: slot.letter.planned.as_ref().and_then(|origin| origin.was_for),
      is_missed: slot.letter.planned.as_ref().is_some_and(|origin| origin.is_missed),
      is_passed_over,
      command: slot.letter.command.clone(),
      script: slot.letter.script.clone(),
    };
    let mut all = Vec::new();
    for (slot, is_passed_over) in self.here_or_passed_over() {
      if !slot.is_sent {
        all.push(shown(slot, is_passed_over, Goes::NotSent(slot.why.clone())));
        continue;
      }
      if slot.steers {
        if goes == Goes::Now {
          ahead = Some(&slot.letter.by);
          goes = after(&slot.letter.by);
        }
        all.push(shown(slot, is_passed_over, Goes::Unread));
        continue;
      }
      let by = &slot.letter.by;
      if let Some(ahead) = ahead.filter(|ahead| *ahead != by) {
        goes = after(ahead);
      }
      ahead = Some(by);
      if !slot.goes_after_step(by) && goes == Goes::AfterStep {
        goes = after(by);
      }
      all.push(shown(slot, is_passed_over, goes.clone()));
      if goes == Goes::Now {
        goes = after(by);
      }
    }
    all
  }

  pub fn reason(&self, number: u64) -> Reason {
    match self.find(number).map(|slot| &slot.letter) {
      Some(letter) if letter.script.is_some() => Reason::Script,
      Some(letter) if letter.planned_by().is_some() => Reason::Plan,
      _ => Reason::Person,
    }
  }

  pub fn fate(&self, number: u64) -> Fate {
    if let Some(entered) = self.entered.iter().find(|entered| entered.waited_as == number) {
      return Fate::Entered(entered.entry);
    }
    match self.find(number) {
      Some(slot) if slot.is_sent => Fate::Waits,
      slot => Fate::Held(slot.and_then(|slot| slot.why.clone())),
    }
  }

  /// `false` if there was none.
  pub fn let_go_of_run(&mut self, run: u64) -> bool {
    let is_its = |slot: &mut Slot| slot.letter.script.as_ref().is_some_and(|script| script.run == run);
    let gone: Vec<_> = self.slots.extract_if(.., is_its).collect();
    self.version += u64::from(!gone.is_empty());
    self
      .gone
      .extend(gone.iter().map(|slot| (slot.number, slot.letter.clone())));
    !gone.is_empty()
  }

  pub fn is_compact(&self, number: u64) -> bool {
    self
      .find(number)
      .is_some_and(|slot| slot.letter.command == Some(Command::Compact))
  }

  pub fn entered_between(&self, after: u64, through: u64) -> Vec<(u64, u64)> {
    let start = self.entered.partition_point(|item| item.entry <= after);
    self.entered[start..]
      .iter()
      .take_while(|item| item.entry <= through)
      .map(|item| (item.waited_as, item.entry))
      .collect()
  }

  pub fn has_entered(&self, number: u64, up_to: u64) -> bool {
    let mut entered = self.entered.iter();
    entered.any(|entered| entered.waited_as == number && entered.entry <= up_to)
  }
}

impl State {
  pub fn follow(&mut self) {
    if self.turn.is_none() && !self.goes_back {
      let has_next = self.queue.next().is_some() || self.wakes_next();
      self.follows = self.goal_goes_on() || has_next;
    }
  }

  pub fn hold_back(&mut self) {
    if self.queue.hold_back() {
      self.save_queue();
    }
    self.follow();
  }

  pub fn stands_still(&mut self) {
    self.queue.misses_its_time(&later::stopped());
    self.hold_back();
    self.is_stopped();
  }

  pub fn nobody_has(&mut self) {
    if self.queue.nobody_has() {
      self.save_queue();
    }
    self.nobody_has_news();
  }

  pub fn has_for(&self, begun: u64) -> bool {
    let turn = self.turn.as_ref().filter(|turn| turn.begun == begun);
    turn.is_some_and(|turn| self.queue.has_for(&turn.by) || self.has_news_for(&turn.by.agent))
  }

  pub fn enter_meanwhile(&mut self, number: u64) {
    let reason = self.queue.reason(number);
    match self.enter(number, What::SaidMeanwhile) {
      // What the person has planned is heard only now.
      true if reason == Reason::Person => self.alone.hears_the_person(),
      true => {}
      false => self.enter_given_news(number),
    }
  }

  fn first_to_send(&self) -> Option<u64> {
    let takes = self.turn.as_ref().filter(|turn| turn.takes_messages);
    self.queue.first_to_send(takes.map(|turn| &turn.by))
  }

  fn send_now(&mut self, number: u64, order: Order) -> Result<bool, ChatError> {
    if !self.is_planned(number) && self.queue.find(number).is_none_or(|slot| slot.is_given || slot.steers) {
      return Ok(false);
    }
    let is_answering = self.is_answering();
    if !is_answering {
      self.can_begin()?;
    }
    let number = self.goes_now(number).unwrap_or(number);
    if !self.queue.is_compact(number) {
      self.hears_the_person();
    }
    let works = self.turn.as_ref().map(|turn| turn.by.clone());
    let takes_messages = self.turn.as_ref().is_some_and(|turn| turn.takes_messages);
    self.change_queue(|queue| queue.send_now(number, works.as_ref(), takes_messages, order));
    Ok(!is_answering)
  }

  fn change_queue<T>(&mut self, change: impl FnOnce(&mut Queue) -> T) -> T {
    let changed = change(&mut self.queue);
    self.follow();
    self.save_queue();
    changed
  }

  fn enter(&mut self, number: u64, what: fn(String) -> What) -> bool {
    let Some(letter) = self.queue.enter(number) else {
      return false;
    };
    let entry = self.append(New::of(&letter, what));
    self.has_entered(number, entry);
    true
  }

  pub fn has_entered(&mut self, waited_as: u64, entry: u64) {
    self.queue.entered.push(Entered { waited_as, entry });
  }

  /// `None` if it is not the next one any more.
  pub fn take_compact(&mut self, number: u64) -> Option<String> {
    if !self.follows || self.queue.next() != Some(number) || !self.queue.is_compact(number) {
      return None;
    }
    let letter = self.queue.enter(number)?;
    self.save_queue();
    Some(Command::Compact.words(&letter.text).unwrap_or_default().to_owned())
  }

  pub fn enter_as_next(&mut self, number: u64) -> bool {
    let is_next = self.follows && self.queue.next() == Some(number);
    if let Some(slot) = self.queue.find(number).filter(|_| is_next) {
      let agent = slot.letter.by.agent.clone();
      self.tell_first(&agent);
    }
    is_next && self.enter(number, What::Said)
  }
}

impl Shared {
  /// `None` if nobody works, for then it would wait for ever.
  pub async fn wait(
    &self,
    message: Message,
    by: Begun,
    place: Option<u64>,
    script: Option<Script>,
    steer: bool,
  ) -> Result<Option<u64>, ChatError> {
    self
      .wait_if(State::is_answering, message, by, place, script, steer)
      .await
  }

  pub async fn wait_first(&self, message: Message, by: Begun, place: Option<u64>) -> Result<(), ChatError> {
    self.wait_if(|_| true, message, by, place, None, false).await.map(drop)
  }

  async fn wait_if(
    &self,
    can_wait: impl FnOnce(&State) -> bool,
    message: Message,
    by: Begun,
    place: Option<u64>,
    script: Option<Script>,
    steer: bool,
  ) -> Result<Option<u64>, ChatError> {
    let waits = self.change(|state| {
      if !can_wait(state) {
        return Ok(None);
      }
      match state.goes_back {
        true => return Err(ChatError::Working),
        false => state.can_be_saved()?,
      }
      if state.queue.is_full() {
        return Err(ChatError::TooManyWait);
      }
      // That is no word to the agent.
      if message.command != Some(Command::Compact) && script.is_none() {
        state.hears_the_person();
      }
      let works = state
        .turn
        .as_ref()
        .filter(|turn| turn.takes_messages)
        .map(|turn| turn.by.clone());
      Ok(Some(state.change_queue(|queue| {
        queue.add(message, by, place, script, steer, works.as_ref())
      })))
    })?;
    if waits.is_some() {
      self.queue_saved().await;
    }
    Ok(waits)
  }

  /// Whoever gets them has to know that this is saved. A runner that begins after a crash would else send them again.
  pub async fn give(&self, begun: u64) -> Vec<Meanwhile> {
    let mut all: Vec<_> = self.give_news(begun).await.into_iter().collect();
    let given = self.change(|state| {
      let by = state.turn.as_ref().filter(|turn| turn.begun == begun)?.by.clone();
      let given = state.queue.give(&by);
      if !given.is_empty() {
        state.save_queue();
      }
      Some(given)
    });
    let given = given.unwrap_or_default();
    if given.is_empty() {
      return all;
    }
    self.queue_saved().await;
    if let Some(from_app) = all.first_mut() {
      let is_of_an_agent = given.iter().any(|(_, letter)| letter.planned_by().is_some());
      from_app.text += if is_of_an_agent {
        words::THEN_WHAT_WAS_SENT
      } else {
        words::THEN_THE_USER
      };
    }
    for (number, letter) in given {
      match self.images(&letter).await {
        Ok(images) => all.push(Meanwhile {
          number,
          text: later::told(letter.planned_by().as_ref(), letter.text.clone()),
          images,
          is_from_app: false,
        }),
        Err(error) => {
          tracing::error!(%error, chat = self.chat, "the pictures of a message cannot be read");
          return all;
        }
      }
    }
    all
  }

  pub async fn images(&self, letter: &Letter) -> Result<Vec<Image>, ChatError> {
    let mut images = Vec::new();
    for picture in &letter.pictures {
      images.extend(self.picture(&picture.name).await?);
    }
    Ok(images)
  }

  pub async fn take_out_of_queue(
    &self,
    number: u64,
    gone: impl Future<Output = ()>,
  ) -> Result<Option<(Message, Begun)>, ChatError> {
    let mut gone = pin!(gone);
    loop {
      let free = |state: &mut State| match state.queue.find(number) {
        _ if state.gone => Some(Err(ChatError::Gone)),
        Some(slot) if slot.is_given => None,
        slot => Some(Ok(slot.map(|slot| slot.letter.clone()))),
      };
      let letter = tokio::select! {
        biased;
        () = &mut gone => return Ok(None),
        letter = self.until(free) => letter?,
      };
      let Some(letter) = letter else { return Ok(None) };
      // Before it is taken out, for then nobody keeps them.
      let images = self.images(&letter).await?;
      if !self.change(|state| state.change_queue(|queue| queue.take_out(number))) {
        continue;
      }
      self.queue_saved().await;
      let message = Message {
        text: letter.text.clone(),
        images,
        command: letter.command.clone(),
      };
      let by = letter.by.clone();
      if gone.as_mut().now_or_never().is_none() {
        return Ok(Some((message, by)));
      }
      self.put_back(number, message, by).await?;
      return Ok(None);
    }
  }

  pub fn taken_out(&self, number: u64) -> Option<Begun> {
    let state = self.state();
    let slot = state.queue.slots.iter().find(|slot| slot.number == number)?;
    Some(slot.letter.by.clone())
  }

  pub async fn put_back(&self, number: u64, message: Message, by: Begun) -> Result<(), ChatError> {
    let put = |state: &mut State| -> Result<(), ChatError> {
      state.can_be_saved()?;
      if state.queue.find(number).is_some() {
        return Ok(());
      }
      state.change_queue(|queue| queue.put_back(number, message, by));
      // Whoever goes back in the chat meanwhile can begin a turn at the same moment.
      if state.goes_back {
        state.hold_back();
      }
      Ok(())
    };
    self.change(put)?;
    self.queue_saved().await;
    Ok(())
  }

  pub fn send_now(&self, number: u64) -> Result<bool, ChatError> {
    self.change(|state| state.send_now(number, Order::Next))
  }

  pub fn has_first_to_send(&self) -> bool {
    self.state().first_to_send().is_some()
  }

  pub fn send_first(&self) -> Result<Option<bool>, ChatError> {
    self.change(|state| {
      let first = state.first_to_send();
      first.map(|first| state.send_now(first, Order::AsPressed)).transpose()
    })
  }

  pub async fn follows(&self) -> bool {
    let follows = |state: &mut State| (state.gone || state.follows).then_some(!state.gone);
    self.until(follows).await
  }

  /// The message is without its pictures.
  pub fn next_to_send(&self) -> Option<(u64, Begun, Message)> {
    let state = self.state();
    let next = state.queue.sent().next().filter(|_| state.follows)?;
    let Letter { text, by, command, .. } = &*next.letter;
    let message = Message {
      text: text.clone(),
      images: Vec::new(),
      command: command.clone(),
    };
    Some((next.number, by.clone(), message))
  }

  /// What stands behind it waited for its turn, and does not go either. One that was planned held nobody up: all the others go.
  pub fn cannot_go(&self, number: u64, why: Refusal) -> bool {
    self.change(|state| {
      let is_next = state.follows && state.queue.next() == Some(number);
      if is_next {
        let was_planned = state
          .queue
          .find(number)
          .is_some_and(|slot| slot.letter.planned.is_some());
        if !was_planned {
          state.hold_back();
        }
        state.change_queue(|queue| {
          if let Some(slot) = queue.slots.iter_mut().find(|slot| slot.number == number) {
            (slot.is_sent, slot.still_planned, slot.why) = (false, None, Some(why));
          }
          queue.version += 1;
        });
      }
      is_next
    })
  }

  pub async fn queue_saved(&self) {
    let (version, news) = {
      let state = self.state();
      (state.queue.version, state.news.version())
    };
    let kept = |state: &mut State| {
      let is_saved = state.queue.saved >= version && state.news.has_saved(news);
      let is_over = state.gone || is_saved || state.trouble.is_some();
      is_over.then_some(())
    };
    self.until(kept).await;
  }
}

pub(super) fn save(change: &Transaction, chat: ChatId, new: &ToSave) -> rusqlite::Result<()> {
  let id = sql(chat);
  for (number, _) in &new.gone {
    let mut remove = change.prepare_cached("DELETE FROM chat_waiting WHERE chat = ? AND number = ?")?;
    remove.execute([id, sql(*number)])?;
  }
  for (slot, place) in new.slots.iter().zip(1..) {
    let why = slot.why.as_ref().map(json).transpose()?;
    let mut move_it =
      change.prepare_cached("UPDATE chat_waiting SET place = ?, why = ?, given = ? WHERE chat = ? AND number = ?")?;
    if move_it.execute(params![place, why, slot.is_given, id, sql(slot.number)])? == 0 {
      let mut add = change.prepare_cached("INSERT INTO chat_waiting VALUES (?, ?, ?, ?, ?, ?)")?;
      let letter = json(&*slot.letter)?;
      add.execute(params![id, sql(slot.number), place, letter, why, slot.is_given])?;
    }
  }
  Ok(())
}

pub(super) fn remove_pictures_without_a_name(
  change: &Transaction,
  chat: ChatId,
  mut names: BTreeSet<String>,
) -> rusqlite::Result<()> {
  if names.is_empty() {
    return Ok(());
  }
  for slot in find(change, chat)? {
    slot
      .letter
      .pictures
      .iter()
      .for_each(|picture| _ = names.remove(&picture.name));
  }
  for name in later::pictures(change, chat)? {
    names.remove(&name);
  }
  raw(change, chat, 0, |_, entry| {
    if names_pictures(entry)
      && let Ok(Entry { pictures, .. }) = serde_json::from_str(entry)
    {
      pictures.iter().for_each(|picture| _ = names.remove(&picture.name));
    }
    !names.is_empty()
  })?;
  for name in &names {
    change.execute(
      "DELETE FROM chat_pictures WHERE chat = ? AND name = ?",
      params![sql(chat), name],
    )?;
  }
  Ok(())
}

/// From here on only the chat has them.
pub(super) fn take_given(change: &Transaction, chat: ChatId) -> rusqlite::Result<Vec<Letter>> {
  let mut find = change.prepare("SELECT message FROM chat_waiting WHERE chat = ? AND given ORDER BY place")?;
  let letters = find.query_map([sql(chat)], |row| {
    Ok(serde_json::from_str(row.get_ref(0)?.as_str()?).ok())
  })?;
  let letters = letters.filter_map(Result::transpose).collect::<Result<_, _>>()?;
  change.execute("DELETE FROM chat_waiting WHERE chat = ? AND given", [sql(chat)])?;
  Ok(letters)
}

/// For whoever begins with them nothing of it is sent: the turn that they waited for has ended with its runner.
pub(super) fn find(look: &Connection, chat: ChatId) -> rusqlite::Result<Vec<Slot>> {
  let mut find = look.prepare_cached("SELECT number, message, why FROM chat_waiting WHERE chat = ? ORDER BY place")?;
  let mut rows = find.query([sql(chat)])?;
  let mut slots = Vec::new();
  while let Some(row) = rows.next()? {
    let number = row.get::<_, i64>(0)?.unsigned_abs();
    let letter: Letter = match serde_json::from_str(row.get_ref(1)?.as_str()?) {
      Ok(letter) => letter,
      Err(error) => {
        tracing::error!(%error, chat, number, "a message that waits cannot be read");
        continue;
      }
    };
    let why = row.get_ref(2)?.as_str_or_null()?;
    slots.push(Slot {
      number,
      letter: letter.into(),
      is_taken_out: false,
      is_sent: false,
      steers: false,
      is_given: false,
      is_sent_now: false,
      why: why.and_then(|why| serde_json::from_str(why).ok()),
      still_planned: None,
    });
  }
  Ok(slots)
}
