use std::collections::BTreeSet;
use std::io;
use std::pin::pin;
use std::sync::Arc;

use futures_util::FutureExt;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use simpleharness_link::chat::{Begun, ChatId, Entry, Goes, MOST_PICTURES, Message, Picture, Waiting, What};
use simpleharness_link::commands::Command;
use simpleharness_link::later::PlannedBy;
use simpleharness_link::messages::Refusal;
use simpleharness_link::scripts::Script;
use simpleharness_link::turn::FailureKind;
use simpleharness_link::wire::LONGEST_MESSAGE;

use super::ChatError;
use super::alone::Reason;
use super::database::{json, raw, sql};
use super::kind::names_pictures;
use super::later::{self, Origin, Plan};
use super::memory::{Around, cover_or_why};
use super::shared::{New, Running, Shared, State, named, since_1970};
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

pub(crate) const ENTERED: &str = "
  -- A window that has lost its connection can put a message back once more that is in the chat by now.
  CREATE TABLE chat_entered (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    waited_as INTEGER NOT NULL,
    entry INTEGER NOT NULL,
    PRIMARY KEY (chat, waited_as)
  ) STRICT;
  -- Or that somebody else has taken since then, and sent or thrown away.
  CREATE TABLE chat_went_back (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    once INTEGER NOT NULL,
    -- JSON: why it went back as it was and not as the person had changed it.
    refused TEXT,
    PRIMARY KEY (chat, once)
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
  /// As [`Message::device`].
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub device: Option<String>,
  /// The run that has sent it and waits for the answer. So this begins a turn of its own as well.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub script: Option<Script>,
  /// As [`size`]. 0 if a runner before this one has kept it without.
  #[serde(default)]
  pub size: usize,
  /// `None` of one that was planned, and of one that a runner before this one has kept without.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub sent_at: Option<u64>,
  /// The numbers of those in whose place it was sent. A window that has lost its connection can still show them.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub instead_of: Vec<u64>,
}

struct Count(usize);

impl io::Write for Count {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    self.0 += bytes.len();
    Ok(bytes.len())
  }

  fn flush(&mut self) -> io::Result<()> {
    Ok(())
  }
}

fn size_as_json(value: &impl Serialize) -> usize {
  let mut count = Count(0);
  serde_json::to_writer(&mut count, value).map_or(usize::MAX, |()| count.0)
}

pub(super) fn size_of_text(text: &str) -> usize {
  const QUOTES: usize = 2;
  size_as_json(&text) - QUOTES
}

/// As a window sends it: escaped, and with its pictures as Base64.
pub(crate) fn size(message: &Message) -> usize {
  let command = message.command.as_ref().map_or(0, size_as_json);
  let images = match message.images.is_empty() {
    true => 0,
    false => size_as_json(&message.images),
  };
  size_of_text(&message.text)
    .saturating_add(command)
    .saturating_add(images)
}

impl Letter {
  fn goes_into_a_turn_of(&self, by: &Begun) -> bool {
    self.by == *by && self.command.is_none() && self.script.is_none()
  }

  pub fn planned_by(&self) -> Option<PlannedBy> {
    self.planned.as_ref()?.planned_by()
  }

  pub fn waited_as(&self, number: u64) -> impl Iterator<Item = u64> {
    self.instead_of.iter().copied().chain([number])
  }

  fn is_of_an_allowed_plan(&self) -> bool {
    let origin = self.planned.as_ref();
    origin.is_some_and(|origin| origin.agent.is_some() && origin.is_allowed)
  }

  fn reason(&self) -> Reason {
    if self.script.is_some() {
      Reason::Script
    } else if self.is_of_an_allowed_plan() {
      Reason::AllowedPlan
    } else if self.planned_by().is_some() {
      Reason::Plan
    } else {
      Reason::Person
    }
  }
}

#[derive(Clone)]
struct InBox {
  window: u64,
  /// Nobody else has its pictures any more.
  as_it_was: Message,
}

#[derive(Clone)]
pub(super) struct Slot {
  number: u64,
  letter: Arc<Letter>,
  /// Then only its place is still here.
  is_taken_out: bool,
  in_box: Option<InBox>,
  is_sent: bool,
  is_sent_alone: bool,
  steers: bool,
  is_given: bool,
  why: Option<Refusal>,
  /// Until an agent is about to get it, or it is held back, the disk still has it like this and not as one that waits.
  still_planned: Option<Arc<Plan>>,
}

impl Slot {
  fn in_box_of(&self) -> Option<u64> {
    self.in_box.as_ref().map(|own| own.window)
  }

  fn holds_others_back(&self) -> bool {
    self.is_sent && self.in_box.is_some()
  }

  fn is_pressed(&self) -> bool {
    self.is_sent && self.is_sent_alone && (!self.is_taken_out || self.in_box.is_some())
  }

  fn goes_alone(&self) -> bool {
    let Letter {
      planned,
      command,
      script,
      ..
    } = &*self.letter;
    self.is_sent_alone || planned.is_some() || command.is_some() || script.is_some()
  }

  fn has_too_many_pictures(&self) -> bool {
    self.letter.pictures.len() > MOST_PICTURES
  }

  fn why(&self) -> Option<Refusal> {
    let too_many = || Refusal {
      kind: FailureKind::Other,
      told: ChatError::TooManyPictures.told(),
    };
    self.why.clone().or_else(|| self.has_too_many_pictures().then(too_many))
  }

  /// `is_enough` as [`State::is_enough_by_itself`]: what could then begin no turn does not come into one either.
  fn goes_after_step(&self, by: &Begun, is_enough: bool) -> bool {
    let comes_too_often = is_enough && self.letter.reason() == Reason::Plan;
    !comes_too_often
      && !self.has_too_many_pictures()
      && (self.steers || self.letter.planned.is_some())
      && self.letter.goes_into_a_turn_of(by)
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
  entered: Vec<Entered>,
  went_back: Vec<WentBack>,
}

impl ToSave {
  pub fn last_of_the_person(&self) -> Option<u64> {
    let letters = self.slots.iter().map(|slot| &slot.letter);
    let own = letters.filter(|letter| letter.script.is_none() && letter.command != Some(Command::Compact));
    own.filter_map(|letter| letter.sent_at).max()
  }

  pub fn pictures_let_go(&self) -> impl Iterator<Item = String> {
    let pictures = self.gone.iter().flat_map(|(_, letter)| &letter.pictures);
    pictures.map(|picture| picture.name.clone())
  }
}

#[derive(Clone)]
pub(super) struct Entered {
  pub waited_as: u64,
  pub entry: u64,
}

#[derive(Clone)]
pub(super) struct WentBack {
  once: u64,
  refused: Option<Refusal>,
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
  entered_saved: usize,
  went_back: Vec<WentBack>,
  went_back_saved: usize,
}

impl Queue {
  pub fn new(base: u64, slots: Vec<Slot>, entered: Vec<Entered>, went_back: Vec<WentBack>) -> Self {
    Self {
      slots,
      entered_saved: entered.len(),
      entered,
      went_back_saved: went_back.len(),
      went_back,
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
      entered: self.entered[self.entered_saved..].to_vec(),
      went_back: self.went_back[self.went_back_saved..].to_vec(),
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
      in_box: None,
      is_sent: true,
      is_sent_alone: false,
      steers: false,
      is_given: false,
      why: None,
      still_planned: None,
    };
    self.insert(self.slots.len(), slot);
  }

  pub fn was_saved(&mut self, saved: &ToSave) {
    self.saved = saved.version;
    self.images.drain(..saved.images.len());
    self.gone.drain(..saved.gone.len());
    self.entered_saved += saved.entered.len();
    self.went_back_saved += saved.went_back.len();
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

  fn in_line(&self) -> impl Iterator<Item = &Slot> {
    let ahead = self.slots.iter().take_while(|slot| !slot.holds_others_back());
    ahead.filter(|slot| slot.is_sent && !slot.is_taken_out)
  }

  fn end_of_line(&self) -> usize {
    let last = self.in_line().last().map(|slot| slot.number);
    let at = self.slots.iter().position(|slot| Some(slot.number) == last);
    at.map_or(0, |at| at + 1)
  }

  fn next_turn(&self) -> Vec<&Slot> {
    let mut line = self.in_line();
    let Some(first) = line.next() else {
      return Vec::new();
    };
    let mut together = vec![first];
    if first.goes_alone() {
      return together;
    }
    let (mut size, mut pictures) = (first.letter.size, first.letter.pictures.len());
    for slot in line {
      let letter = &slot.letter;
      size += letter.size;
      pictures += letter.pictures.len();
      let fits = size <= LONGEST_MESSAGE && pictures <= MOST_PICTURES;
      if slot.goes_alone() || letter.by != first.letter.by || !fits {
        break;
      }
      together.push(slot);
    }
    together
  }

  fn first_held(&self) -> usize {
    let held = self.slots.iter().position(Slot::holds_others_back);
    held.unwrap_or(self.slots.len())
  }

  fn is_among_others(&self, number: u64) -> bool {
    let is_held = |slot: &Slot| slot.number == number && slot.holds_others_back();
    let is_other = |slot: &Slot| {
      let goes = slot.is_sent && !slot.is_taken_out;
      slot.number != number && (goes || slot.holds_others_back())
    };
    self.slots.iter().any(is_held) && self.slots.iter().any(is_other)
  }

  /// `None` for whichever window has it.
  fn let_go(&mut self, number: u64, window: Option<u64>) {
    let is_it = |slot: &&mut Slot| {
      let is_its = window.is_none() || slot.in_box_of() == window;
      slot.number == number && slot.in_box.is_some() && is_its
    };
    if let Some(slot) = self.slots.iter_mut().find(is_it) {
      slot.in_box = None;
      self.version += 1;
    }
  }

  fn let_go_all_of(&mut self, window: u64) {
    let its = self.slots.iter_mut().filter(|slot| slot.in_box_of() == Some(window));
    let count = its.map(|slot| slot.in_box = None).count();
    self.version += u64::from(count > 0);
  }

  fn as_it_was(&self, number: u64, window: u64) -> Option<(Message, Begun)> {
    let slot = self.slots.iter().find(|slot| slot.number == number)?;
    let own = slot.in_box.as_ref().filter(|own| own.window == window)?;
    Some((own.as_it_was.clone(), slot.letter.by.clone()))
  }

  fn find(&self, number: u64) -> Option<&Slot> {
    self.here().find(|slot| slot.number == number)
  }

  fn has_for(&self, by: &Begun, is_enough: bool) -> bool {
    self
      .in_line()
      .take_while(|slot| slot.steers || slot.goes_after_step(by, is_enough))
      .any(|slot| !slot.is_given && slot.goes_after_step(by, is_enough))
  }

  fn steers(&self, by: &Begun, is_enough: bool) -> bool {
    let line = self.in_line();
    let mut reached = line.take_while(|slot| slot.steers || slot.goes_after_step(by, is_enough));
    reached.any(|slot| slot.steers && !slot.is_given && slot.goes_after_step(by, is_enough))
  }

  fn give(&mut self, by: &Begun, is_enough: bool) -> Vec<(u64, Arc<Letter>)> {
    let ahead = self.slots.iter_mut().take_while(|slot| !slot.holds_others_back());
    let line = ahead.filter(|slot| slot.is_sent && !slot.is_taken_out);
    let for_it = line.take_while(|slot| slot.steers || slot.goes_after_step(by, is_enough));
    let given = for_it
      .filter(|slot| !slot.is_given && slot.goes_after_step(by, is_enough))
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
    let previous = at.map(|at| self.slots.remove(at));
    self.last += 1;
    let mut letter = self.keep(message, by, None, script, Some(since_1970()));
    if let Some(slot) = &previous {
      Arc::make_mut(&mut letter).instead_of = slot.letter.waited_as(slot.number).collect();
    }
    let was_pressed = previous
      .as_ref()
      .is_some_and(|slot| slot.is_sent && slot.is_sent_alone && !slot.steers);
    let previous = previous.filter(|slot| slot.steers);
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
      in_box: None,
      is_sent: true,
      is_sent_alone: was_pressed && !steers && works.is_some(),
      steers,
      is_given: false,
      why: None,
      still_planned: None,
    };
    self.insert(at, slot);
    self.last
  }

  fn keep(
    &mut self,
    message: Message,
    by: Begun,
    planned: Option<Origin>,
    script: Option<Script>,
    sent_at: Option<u64>,
  ) -> Arc<Letter> {
    let size = size(&message);
    let images = named(message.images);
    let pictures = images.iter().map(|(picture, _)| picture.clone()).collect();
    self.images.extend(images);
    Arc::new(Letter {
      text: message.text,
      pictures,
      by,
      planned,
      command: message.command,
      device: message.device,
      script,
      size,
      sent_at,
      instead_of: Vec::new(),
    })
  }

  fn take_out(&mut self, number: u64, into: Option<InBox>) -> bool {
    let mut free = self.slots.iter_mut().filter(|slot| !slot.is_given);
    let Some(slot) = free.find(|slot| slot.number == number) else {
      return false;
    };
    if std::mem::replace(&mut slot.is_taken_out, true) {
      return false;
    }
    (slot.still_planned, slot.in_box) = (None, into);
    self.gone.push((number, slot.letter.clone()));
    self.version += 1;
    let is_only_a_place = |slot: &Slot| slot.is_taken_out && slot.in_box.is_none();
    let places = self.slots.iter().filter(|slot| is_only_a_place(slot)).count();
    if places > MOST_PLACES_KEPT
      && let Some(first) = self.slots.iter().position(is_only_a_place)
    {
      self.slots.remove(first);
    }
    true
  }

  fn went_back(&self, once: Option<u64>) -> Option<Result<(), Refusal>> {
    let went_back = self.went_back.iter().find(|went_back| Some(went_back.once) == once)?;
    Some(went_back.refused.clone().map_or(Ok(()), Err))
  }

  /// Without a place of its own, after a new start, it stands where its number says and is not sent.
  fn put_back(&mut self, number: u64, message: Message, by: Begun) {
    let at = self.slots.iter().position(|slot| slot.number == number);
    let (at, is_sent, is_sent_alone, steered, why, before) = match at {
      Some(at) => {
        let Slot {
          is_sent,
          is_sent_alone,
          steers,
          why,
          letter,
          ..
        } = self.slots.remove(at);
        let steered = steers.then(|| letter.by.clone());
        (at, is_sent, is_sent_alone, steered, why, Some(letter))
      }
      None => {
        let behind = self.slots.iter().position(|slot| slot.number > number);
        (behind.unwrap_or(self.slots.len()), false, false, None, None, None)
      }
    };
    let (planned, script, sent_at, instead_of) = match before.as_deref() {
      Some(before) => (
        before.planned.clone(),
        before.script.clone(),
        before.sent_at,
        before.instead_of.clone(),
      ),
      None => (None, None, Some(since_1970()), Vec::new()),
    };
    let mut letter = self.keep(message, by, planned, script, sent_at);
    Arc::make_mut(&mut letter).instead_of = instead_of;
    // Changed, it can be for another agent, or a command.
    let steers = steered.as_ref().is_some_and(|by| letter.goes_into_a_turn_of(by));
    let at = match steered.is_some() && !steers {
      true => self.slots.len(),
      false => at,
    };
    self.insert(
      at,
      Slot {
        number,
        letter,
        is_taken_out: false,
        in_box: None,
        is_sent,
        is_sent_alone,
        steers,
        is_given: false,
        why,
        still_planned: None,
      },
    );
  }

  fn send_now(&mut self, number: u64, works: Option<&Begun>, takes_messages: bool) {
    let goes_already = self.in_line().any(|slot| slot.number == number);
    let Some(from) = self.slots.iter().position(|slot| slot.number == number) else {
      return;
    };
    let mut slot = self.slots.remove(from);
    let was_pressed = slot.is_pressed();
    (slot.is_sent, slot.why) = (true, None);
    // Nobody works who could still get it in the middle of a turn.
    slot.steers &= works.is_some();
    let takes = works.filter(|_| takes_messages);
    let goes_into_the_turn = takes.is_some_and(|by| slot.letter.goes_into_a_turn_of(by));
    let held = self.first_held();
    let at = if works.is_none() {
      // Those in line are about to begin, though it can take minutes until the first does.
      let at = if goes_already { from } else { self.end_of_line() };
      at.min(held)
    } else if goes_into_the_turn && slot.letter.planned.is_none() {
      slot.steers = true;
      self.after_steering().min(held)
    } else if was_pressed {
      from
    } else if goes_into_the_turn {
      self.after_those_into_the_turn(takes, Slot::is_pressed).min(held)
    } else {
      let pressed = self.slots.iter().rposition(Slot::is_pressed).map_or(0, |at| at + 1);
      let into_the_turn = self.after_those_into_the_turn(takes, |_| true);
      // Also behind one pressed earlier that is in a box now, and so it waits for that.
      into_the_turn.min(held).max(pressed)
    };
    // Also if it is to be read in the middle of the turn, for that can end before.
    slot.is_sent_alone = true;
    self.insert(at, slot);
  }

  fn after_those_into_the_turn(&self, takes: Option<&Begun>, counts: impl Fn(&Slot) -> bool) -> usize {
    let goes_into_it = |slot: &Slot| takes.is_some_and(|by| slot.goes_after_step(by, false)) && counts(slot);
    let line = self.in_line().take_while(|slot| slot.steers || goes_into_it(slot));
    let last = line.last().map(|slot| slot.number);
    let at = self.slots.iter().position(|slot| Some(slot.number) == last);
    at.map_or(0, |at| at + 1).max(self.after_steering())
  }

  /// `takes` is the agent at work, if it takes messages.
  fn first_to_send(&self, works: bool, takes: Option<&Begun>) -> Option<u64> {
    let held = self.first_held();
    let can_go = |(at, slot): &(usize, &Slot)| {
      let stands_still = !slot.is_sent || !works && *at > held;
      let is_on_its_way = slot.is_given || slot.steers && !stands_still;
      let can_steer = || takes.is_some_and(|by| slot.letter.goes_into_a_turn_of(by));
      let is_here = !slot.is_taken_out && slot.letter.planned.is_none();
      is_here && !is_on_its_way && (stands_still || can_steer())
    };
    let mut slots = self.slots.iter().enumerate();
    slots.find(can_go).map(|(_, slot)| slot.number)
  }

  fn enter(&mut self, number: u64) -> Option<Arc<Letter>> {
    self.find(number)?;
    let slot = self.remove(number)?;
    self.gone.push((number, slot.letter.clone()));
    self.version += 1;
    Some(slot.letter)
  }

  pub fn is_empty(&self) -> bool {
    self.slots.is_empty()
  }

  pub fn next(&self) -> Option<u64> {
    self.in_line().next().map(|slot| slot.number)
  }

  /// Also of those that were taken out, for they come back as they were.
  pub fn hold_back(&mut self) -> bool {
    let some_go = self.sent().next().is_some();
    let slots = self.slots.iter_mut();
    slots.for_each(|slot| {
      (slot.is_sent, slot.is_sent_alone, slot.steers, slot.still_planned) = (false, false, false, None);
    });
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

  pub fn shown(&self, works: Option<&Running>, is_enough: bool) -> Vec<Waiting> {
    let after = |by: &Begun| Goes::AfterTurn(by.agent.clone());
    let mut ahead = works.map(|turn| &turn.by);
    let mut goes = match works {
      Some(turn) if turn.takes_messages => Goes::AfterStep,
      Some(turn) => after(&turn.by),
      None => Goes::Now,
    };
    let shown = |slot: &Slot, goes| Waiting {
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
      was_planned: slot.letter.planned.is_some(),
      command: slot.letter.command.clone(),
      script: slot.letter.script.clone(),
    };
    let next: Vec<_> = match works {
      Some(_) => Vec::new(),
      None => self.next_turn().iter().map(|slot| slot.number).collect(),
    };
    let held = self.first_held();
    let mut all = Vec::new();
    for (at, slot) in self.slots.iter().enumerate().filter(|(_, slot)| !slot.is_taken_out) {
      if !slot.is_sent || works.is_none() && at > held {
        all.push(shown(slot, Goes::NotSent(slot.why())));
        continue;
      }
      if !slot.steers && next.contains(&slot.number) {
        ahead = Some(&slot.letter.by);
        goes = after(&slot.letter.by);
        all.push(shown(slot, Goes::Now));
        continue;
      }
      if slot.steers {
        if goes == Goes::Now {
          ahead = Some(&slot.letter.by);
          goes = after(&slot.letter.by);
        }
        all.push(shown(slot, Goes::Unread));
        continue;
      }
      let by = &slot.letter.by;
      if let Some(ahead) = ahead.filter(|ahead| *ahead != by) {
        goes = after(ahead);
      }
      ahead = Some(by);
      if !slot.goes_after_step(by, is_enough) && goes == Goes::AfterStep {
        goes = after(by);
      }
      all.push(shown(slot, goes.clone()));
      if goes == Goes::Now {
        goes = after(by);
      }
    }
    all
  }

  pub fn reason(&self, number: u64) -> Reason {
    self.find(number).map_or(Reason::Person, |slot| slot.letter.reason())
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

  /// A runner before this one has taken it like that.
  pub fn has_too_many_pictures(&self, number: u64) -> bool {
    self.find(number).is_some_and(Slot::has_too_many_pictures)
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
    turn
      .is_some_and(|turn| self.queue.has_for(&turn.by, self.is_enough_by_itself()) || self.has_news_for(&turn.by.agent))
  }

  pub fn is_steered(&self) -> bool {
    let turn = self.turn.as_ref().filter(|turn| turn.takes_messages);
    turn.is_some_and(|turn| self.queue.steers(&turn.by, self.is_enough_by_itself()))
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
    let works = self.turn.is_some();
    self.queue.first_to_send(works, takes.map(|turn| &turn.by))
  }

  fn send_now(&mut self, number: u64) -> Result<bool, ChatError> {
    let is_on_its_way = |slot: &Slot| slot.is_given || slot.steers && self.is_answering();
    if !self.is_planned(number) && self.queue.find(number).is_none_or(is_on_its_way) {
      return Ok(false);
    }
    if self.queue.has_too_many_pictures(number) {
      return Err(ChatError::TooManyPictures);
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
    self.change_queue(|queue| queue.send_now(number, works.as_ref(), takes_messages));
    Ok(!is_answering)
  }

  fn put_back(
    &mut self,
    number: u64,
    once: Option<u64>,
    message: Message,
    by: Begun,
    refused: Option<Refusal>,
  ) -> Result<(), ChatError> {
    self.can_be_saved()?;
    let is_there = self.queue.find(number).is_some() || self.queue.has_entered(number, u64::MAX);
    self.change_queue(|queue| {
      if let Some(once) = once {
        queue.went_back.push(WentBack { once, refused });
        queue.version += 1;
      }
      if !is_there {
        queue.put_back(number, message, by);
      }
    });
    if is_there {
      return Ok(());
    }
    // Whoever goes back in the chat meanwhile can begin a turn at the same moment.
    if self.goes_back {
      self.hold_back();
    }
    Ok(())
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
    self.has_entered(letter.waited_as(number), entry);
    true
  }

  pub fn has_entered(&mut self, waited_as: impl IntoIterator<Item = u64>, entry: u64) {
    let entered = waited_as.into_iter().map(|waited_as| Entered { waited_as, entry });
    self.queue.entered.extend(entered);
    self.queue.version += 1;
  }

  pub fn is_sent_as(&mut self, place: u64, entry: u64) {
    let slot = self
      .queue
      .slots
      .iter()
      .find(|slot| slot.number == place && slot.is_taken_out);
    if let Some(letter) = slot.map(|slot| slot.letter.clone()) {
      self.has_entered(letter.waited_as(place), entry);
      self.save_queue();
    }
  }

  /// `None` if it is not the next one any more.
  pub fn take_compact(&mut self, number: u64) -> Option<(String, Arc<Letter>)> {
    if !self.follows || self.queue.next() != Some(number) || !self.queue.is_compact(number) {
      return None;
    }
    let letter = self.queue.enter(number)?;
    self.save_queue();
    let keep = Command::Compact.words(&letter.text).unwrap_or_default().to_owned();
    Some((keep, letter))
  }

  pub fn enter_as_next(&mut self, number: u64) -> bool {
    let next = self.queue.next_turn();
    let Some(first) = next.first().filter(|slot| self.follows && slot.number == number) else {
      return false;
    };
    let agent = first.letter.by.agent.clone();
    let numbers: Vec<_> = next.iter().map(|slot| slot.number).collect();
    self.tell_first(&agent);
    numbers.iter().for_each(|number| _ = self.enter(*number, What::Said));
    true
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
      let steer = steer && state.turn.as_ref().is_some_and(|turn| turn.takes_messages);
      let works = state.turn.as_ref().map(|turn| turn.by.clone());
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
  pub async fn give(&self, begun: u64, around: &dyn Around) -> Vec<Meanwhile> {
    let mut all: Vec<_> = self.give_news(begun, around).await.into_iter().collect();
    let given = self.change(|state| {
      let by = state.turn.as_ref().filter(|turn| turn.begun == begun)?.by.clone();
      let is_enough = state.is_enough_by_itself();
      let given = state.queue.give(&by, is_enough);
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
      let mut text = letter.text.clone();
      if letter.planned_by().is_some() || letter.script.is_some() {
        text = cover_or_why(around.cover().await)(text);
      }
      match self.images(&letter).await {
        Ok(images) => all.push(Meanwhile {
          number,
          text: later::told(letter.planned_by().as_ref(), text),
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
    into_box_of: Option<u64>,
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
      let message = Message {
        text: letter.text.clone(),
        images,
        command: letter.command.clone(),
        device: None,
      };
      let into = into_box_of.map(|window| InBox {
        window,
        as_it_was: message.clone(),
      });
      if !self.change(|state| state.change_queue(|queue| queue.take_out(number, into))) {
        continue;
      }
      self.queue_saved().await;
      let by = letter.by.clone();
      if gone.as_mut().now_or_never().is_none() {
        return Ok(Some((message, by)));
      }
      self.put_back(number, None, message, by).await?;
      return Ok(None);
    }
  }

  pub fn let_go(&self, number: u64, window: Option<u64>) {
    self.change(|state| state.change_queue(|queue| queue.let_go(number, window)));
  }

  pub fn let_go_all_of(&self, window: u64) {
    self.change(|state| {
      if state.queue.slots.iter().any(|slot| slot.in_box_of() == Some(window)) {
        state.change_queue(|queue| queue.let_go_all_of(window));
      }
    });
  }

  pub fn is_among_others(&self, number: u64) -> bool {
    self.state().queue.is_among_others(number)
  }

  pub fn taken_out(&self, number: u64) -> Option<Begun> {
    let state = self.state();
    let slot = state.queue.slots.iter().find(|slot| slot.number == number)?;
    Some(slot.letter.by.clone())
  }

  /// The same can have come over another connection meanwhile, and then nothing happens.
  pub async fn put_back(&self, number: u64, once: Option<u64>, message: Message, by: Begun) -> Result<(), ChatError> {
    self.change(|state| match state.queue.went_back(once) {
      Some(_) => Ok(()),
      None => state.put_back(number, once, message, by, None),
    })?;
    self.queue_saved().await;
    Ok(())
  }

  /// Whoever is told that it is back forgets it, so it has to be saved first.
  pub async fn went_back(&self, once: Option<u64>) -> Option<Result<(), Refusal>> {
    let answer = self.state().queue.went_back(once)?;
    self.queue_saved().await;
    Some(answer)
  }

  pub async fn put_back_changed(
    &self,
    number: u64,
    once: Option<u64>,
    window: u64,
    changed: Result<(Message, Begun), Refusal>,
  ) -> Result<Result<(), Refusal>, ChatError> {
    let answer = self.change(|state| {
      // The same change can have come over another connection while this one was looked at.
      if let Some(answer) = state.queue.went_back(once) {
        return Ok(answer);
      }
      let refusal = match changed {
        Ok((message, by)) => return state.put_back(number, once, message, by, None).map(Ok),
        Err(refusal) => refusal,
      };
      if let Some((message, by)) = state.queue.as_it_was(number, window) {
        state.put_back(number, once, message, by, Some(refusal.clone()))?;
      }
      Ok(Err(refusal))
    })?;
    self.queue_saved().await;
    Ok(answer)
  }

  pub fn send_now(&self, number: u64) -> Result<bool, ChatError> {
    self.change(|state| state.send_now(number))
  }

  pub fn has_first_to_send(&self) -> bool {
    self.state().first_to_send().is_some()
  }

  pub fn send_first(&self) -> Result<Option<bool>, ChatError> {
    self.change(|state| {
      let first = state.first_to_send();
      first.map(|first| state.send_now(first)).transpose()
    })
  }

  pub async fn follows(&self) -> bool {
    let follows = |state: &mut State| (state.gone || state.follows).then_some(!state.gone);
    self.until(follows).await
  }

  /// The message is without its pictures.
  pub fn next_to_send(&self) -> Option<(u64, Begun, Message)> {
    let state = self.state();
    let next = state.queue.in_line().next().filter(|_| state.follows)?;
    let Letter {
      text,
      by,
      command,
      device,
      ..
    } = &*next.letter;
    let message = Message {
      text: text.clone(),
      images: Vec::new(),
      command: command.clone(),
      device: device.clone(),
    };
    Some((next.number, by.clone(), message))
  }

  /// What stands behind it waited for its turn, and does not go either. One that was planned held nobody up: all the others go.
  /// So they do behind one that only came too often without the person, for that need not hold for them.
  pub fn cannot_go(&self, number: u64, why: Refusal) -> bool {
    self.change(|state| {
      let is_next = state.follows && state.queue.next() == Some(number);
      if is_next {
        let was_planned = state
          .queue
          .find(number)
          .is_some_and(|slot| slot.letter.planned.is_some());
        let came_too_often = state.is_enough_by_itself() && !state.alone.lets(state.queue.reason(number));
        if !was_planned && !came_too_often {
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
  new
    .entered
    .iter()
    .try_for_each(|entered| save_entered(change, chat, entered))?;
  let mut add = change.prepare_cached("INSERT OR REPLACE INTO chat_went_back VALUES (?, ?, ?)")?;
  for WentBack { once, refused } in &new.went_back {
    let refused = refused.as_ref().map(json).transpose()?;
    add.execute(params![id, sql(*once), refused])?;
  }
  Ok(())
}

pub(super) fn save_entered(change: &Transaction, chat: ChatId, entered: &Entered) -> rusqlite::Result<()> {
  let mut add = change.prepare_cached("INSERT OR REPLACE INTO chat_entered VALUES (?, ?, ?)")?;
  add.execute(params![sql(chat), sql(entered.waited_as), sql(entered.entry)])?;
  Ok(())
}

pub(super) fn find_entered(look: &Connection, chat: ChatId) -> rusqlite::Result<Vec<Entered>> {
  let find = "SELECT waited_as, entry FROM chat_entered WHERE chat = ? ORDER BY entry";
  let mut find = look.prepare_cached(find)?;
  let entered = find.query_map([sql(chat)], |row| {
    Ok(Entered {
      waited_as: row.get::<_, i64>(0)?.unsigned_abs(),
      entry: row.get::<_, i64>(1)?.unsigned_abs(),
    })
  })?;
  entered.collect()
}

pub(super) fn find_went_back(look: &Connection, chat: ChatId) -> rusqlite::Result<Vec<WentBack>> {
  let mut find = look.prepare_cached("SELECT once, refused FROM chat_went_back WHERE chat = ?")?;
  let went_back = find.query_map([sql(chat)], |row| {
    let refused = row.get_ref(1)?.as_str_or_null()?;
    Ok(WentBack {
      once: row.get::<_, i64>(0)?.unsigned_abs(),
      refused: refused.and_then(|refused| serde_json::from_str(refused).ok()),
    })
  })?;
  went_back.collect()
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
pub(super) fn take_given(change: &Transaction, chat: ChatId) -> rusqlite::Result<Vec<(u64, Letter)>> {
  let mut find = change.prepare("SELECT number, message FROM chat_waiting WHERE chat = ? AND given ORDER BY place")?;
  let letters = find.query_map([sql(chat)], |row| {
    let number = row.get::<_, i64>(0)?.unsigned_abs();
    let letter = serde_json::from_str(row.get_ref(1)?.as_str()?).ok();
    Ok(letter.map(|letter| (number, letter)))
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
      in_box: None,
      is_sent: false,
      is_sent_alone: false,
      steers: false,
      is_given: false,
      why: why.and_then(|why| serde_json::from_str(why).ok()),
      still_planned: None,
    });
  }
  Ok(slots)
}
