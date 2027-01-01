use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Weak};

use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use simpleharness_link::chat::{Begun, ChatId, Entry, Message, Picture, What};
use simpleharness_link::later::{OneOf, Planned, PlannedBy, Times, When};
use simpleharness_link::messages::Refusal;
use simpleharness_link::told;
use simpleharness_link::turn::FailureKind;
use tokio::sync::watch;

use super::ChatError;
use super::database::{json, sql, title};
use super::memory::Cover;
use super::shared::{Shared, State, named};
use super::waiting::{Comes, Letter, Queue, SHOWN};
use crate::times::{LATE, Looked, Rule, Time, Wrong};
use crate::tools::Image;

pub(crate) const TABLES: &str = "
  CREATE TABLE chat_later (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    number INTEGER NOT NULL,
    -- JSON: its words, the names of its pictures, for whom it is, who has planned it, when it goes and what of that is over.
    plan TEXT NOT NULL,
    -- In milliseconds since 1970.
    next INTEGER NOT NULL,
    PRIMARY KEY (chat, number)
  ) STRICT;
";

pub const MOST: usize = 20;
/// Neither an entry nor a message that waits gets as far as this until the next runner begins.
const FIRST: u64 = 3 << 30;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Origin {
  pub plan: u64,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub agent: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  one_of: Option<OneOf>,
  #[serde(default)]
  newest_entry: u64,
  /// `None` if somebody has sent it before its time.
  #[serde(default)]
  pub was_for: Option<u64>,
  #[serde(default)]
  pub is_missed: bool,
  #[serde(default)]
  pub is_allowed: bool,
}

impl Origin {
  pub fn planned_by(&self) -> Option<PlannedBy> {
    Some(PlannedBy {
      agent: self.agent.clone()?,
      one_of: self.one_of,
    })
  }

  pub fn is_of_an_agent_since(&self, before: u64) -> bool {
    self.agent.is_some() && self.newest_entry >= before
  }
}

pub fn stopped() -> Refusal {
  Refusal {
    kind: FailureKind::Other,
    told: told!("later.stopped").whole(),
  }
}

/// An agent takes what comes as a message for the word of the person, and these words are its own.
pub(super) fn told(planned_by: Option<&PlannedBy>, text: String) -> String {
  match planned_by {
    Some(PlannedBy { agent, .. }) => prompt!("history/planned", agent, text),
    None => text,
  }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Plan {
  #[serde(skip)]
  number: u64,
  letter: Letter,
  #[serde(default)]
  agent: Option<String>,
  /// By the person. `false` also for one that a runner before this one has kept without.
  #[serde(default)]
  is_allowed: bool,
  newest_entry: u64,
  rule: Rule,
  done: Option<Time>,
  next: Time,
  times: Times,
  #[serde(skip)]
  held_by: Option<u64>,
}

impl Plan {
  /// Without a time somebody sends it now.
  fn comes(&self, at: Option<(&Time, &TimeZone)>, is_missed: bool) -> Letter {
    let origin = Origin {
      plan: self.number,
      agent: self.agent.clone(),
      one_of: at.and_then(|(time, zone)| self.rule.one_of(time, zone)),
      newest_entry: self.newest_entry,
      was_for: at.map(|(time, _)| time.millis()),
      is_missed,
      is_allowed: self.is_allowed,
    };
    Letter {
      planned: Some(origin),
      ..self.letter.clone()
    }
  }

  fn shown(&self) -> Planned {
    Planned {
      number: self.number,
      words: self.letter.text.chars().take(SHOWN).collect(),
      pictures: self.letter.pictures.clone(),
      by: self.letter.by.clone(),
      times: self.times.clone(),
      planned_by: self.agent.clone(),
      command: self.letter.command.clone(),
    }
  }

  fn pictures(&self) -> impl Iterator<Item = String> {
    self.letter.pictures.iter().map(|picture| picture.name.clone())
  }
}

pub struct ToPlan {
  pub message: Message,
  pub by: Begun,
  pub rule: Rule,
  pub agent: Option<String>,
}

#[derive(Clone)]
pub(super) struct ToSave {
  version: u64,
  plans: Vec<Plan>,
  pub images: Vec<(Picture, Image)>,
  loose: BTreeSet<String>,
  comes_back: bool,
}

impl ToSave {
  pub fn pictures_let_go(&self) -> impl Iterator<Item = String> {
    self.loose.iter().cloned()
  }
}

#[derive(Default)]
pub(super) struct Later {
  plans: Vec<Plan>,
  last: u64,
  version: u64,
  saved: u64,
  /// These three only until they are saved.
  images: Vec<(Picture, Image)>,
  loose: BTreeSet<String>,
  comes_back: bool,
}

impl Later {
  pub fn new(base: u64, plans: Vec<Plan>) -> Self {
    Self {
      plans,
      last: base + FIRST,
      ..Self::default()
    }
  }

  pub fn clear(&mut self) {
    let version = self.version + 1;
    *self = Self {
      version,
      saved: version,
      ..Self::default()
    };
  }

  pub fn version(&self) -> u64 {
    self.version
  }

  pub fn is_saved(&self) -> bool {
    self.saved >= self.version
  }

  /// What is about to begin its turn is still planned on the disk, until the chat has it there. If the runner is killed before
  /// that, the next one finds it, and if after that, it is not there any more.
  pub fn to_save(&self, queue: &Queue) -> ToSave {
    let mut plans: BTreeMap<u64, &Plan> = self.plans.iter().map(|plan| (plan.number, plan)).collect();
    plans.extend(queue.still_planned().map(|plan| (plan.number, plan)));
    ToSave {
      version: self.version,
      plans: plans.into_values().cloned().collect(),
      images: self.images.clone(),
      loose: self.loose.clone(),
      comes_back: self.comes_back,
    }
  }

  pub fn was_saved(&mut self, saved: &ToSave) {
    if self.version == saved.version {
      self.loose.clear();
      self.comes_back = false;
    }
    self.saved = saved.version;
    self.images.drain(..saved.images.len());
  }

  pub fn picture(&self, name: &str) -> Option<Image> {
    let found = self.images.iter().find(|(picture, _)| picture.name == name);
    found.map(|(_, image)| image.clone())
  }

  pub fn shown(&self) -> Vec<Planned> {
    let mut free: Vec<_> = self.plans.iter().filter(|plan| plan.held_by.is_none()).collect();
    free.sort_by_key(|plan| (plan.next.at, plan.number));
    free.into_iter().map(Plan::shown).collect()
  }

  fn upcoming(&self, project: &str) -> Option<Upcoming> {
    let next = self.plans.iter().map(|plan| plan.next.at).min()?;
    let free = self.plans.iter().filter(|plan| plan.held_by.is_none());
    Some(Upcoming {
      project: project.into(),
      next,
      wakes: free.map(|plan| plan.next.at).min(),
      agent_has_planned: self.plans.iter().any(|plan| plan.agent.is_some()),
    })
  }

  fn find(&mut self, number: u64) -> Option<&mut Plan> {
    self.plans.iter_mut().find(|plan| plan.number == number)
  }

  fn keep(&mut self, message: Message, by: Begun) -> Letter {
    let images = named(message.images);
    let pictures = images.iter().map(|(picture, _)| picture.clone()).collect();
    self.images.extend(images);
    Letter {
      text: message.text,
      pictures,
      by,
      planned: None,
      command: message.command,
      device: message.device,
      script: None,
      // It goes alone, whatever its size.
      size: 0,
      sent_at: None,
      instead_of: Vec::new(),
    }
  }

  fn remove(&mut self, number: u64) -> Option<Plan> {
    let at = self.plans.iter().position(|plan| plan.number == number)?;
    let plan = self.plans.remove(at);
    self.loose.extend(plan.pictures());
    self.version += 1;
    Some(plan)
  }

  fn next_number(&mut self) -> u64 {
    self.last += 1;
    self.last
  }

  fn goes_back(&mut self, before: u64) -> bool {
    let gone = |plan: &Plan| plan.agent.is_some() && plan.newest_entry >= before;
    let gone: Vec<_> = self.plans.iter().filter(|plan| gone(plan)).collect();
    let numbers: Vec<_> = gone.into_iter().map(|plan| plan.number).collect();
    numbers.iter().for_each(|number| _ = self.remove(*number));
    !numbers.is_empty()
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upcoming {
  pub project: String,
  pub next: Timestamp,
  /// `None` while windows hold all of them.
  pub wakes: Option<Timestamp>,
  pub agent_has_planned: bool,
}

#[derive(Default)]
pub(super) struct Timetable(watch::Sender<BTreeMap<ChatId, Upcoming>>);

impl Timetable {
  pub fn is(&self, all: BTreeMap<ChatId, Upcoming>) {
    self.0.send_replace(all);
  }

  pub fn follow(&self) -> watch::Receiver<BTreeMap<ChatId, Upcoming>> {
    self.0.subscribe()
  }

  pub fn of(&self, chat: ChatId) -> Option<Upcoming> {
    self.0.borrow().get(&chat).cloned()
  }

  fn set(&self, chat: ChatId, upcoming: Option<Upcoming>) {
    self.0.send_if_modified(|all| {
      let is_new = all.get(&chat) != upcoming.as_ref();
      match upcoming {
        Some(upcoming) => _ = all.insert(chat, upcoming),
        None => _ = all.remove(&chat),
      }
      is_new
    });
  }
}

impl State {
  fn change_later<T>(&mut self, change: impl FnOnce(&mut Later) -> T) -> T {
    let changed = change(&mut self.later);
    self.later.version += 1;
    self.save_queue();
    changed
  }

  fn plan(&mut self, to_plan: ToPlan, is_allowed: bool, now: &ZonedDateTime) -> Result<Planned, ChatError> {
    self.can_be_saved()?;
    if self.later.plans.len() >= MOST {
      return Err(ChatError::TooManyPlanned);
    }
    let ToPlan {
      message,
      by,
      rule,
      agent,
    } = to_plan;
    let (done, next) = rule.begun(now).ok_or(ChatError::Later(Wrong::Never))?;
    let newest_entry = self.newest;
    Ok(self.change_later(|later| {
      let (number, letter) = (later.next_number(), later.keep(message, by));
      let times = rule.times(&next, now.time_zone());
      let plan = Plan {
        number,
        letter,
        agent,
        is_allowed,
        newest_entry,
        rule,
        done,
        next,
        times,
        held_by: None,
      };
      let planned = plan.shown();
      later.plans.push(plan);
      planned
    }))
  }

  /// `true` if somebody has to begin a turn now, as after `follows`.
  fn look_at_the_clock(&mut self, now: &ZonedDateTime, goes_since: Option<Timestamp>) -> bool {
    let (mut come, mut is_new) = (Vec::new(), false);
    self.later.plans.retain_mut(|plan| {
      if plan.held_by.is_some() {
        return true;
      }
      let Looked { due, done, next } = plan.rule.look(plan.done, now);
      come.extend(due.map(|due| (due, plan.clone())));
      is_new |= done != plan.done || next != Some(plan.next);
      plan.done = done;
      if let Some(next) = next {
        (plan.next, plan.times) = (next, plan.rule.times(&next, now.time_zone()));
      }
      next.is_some()
    });
    if !is_new {
      return false;
    }
    come.sort_by_key(|(due, plan)| (due.at, plan.number));
    let was_not_to_go = |due: &Time| match goes_since {
      // If the clock was set back since then, it says nothing about this time.
      Some(since) => due.at <= since && since <= now.timestamp(),
      None => true,
    };
    let (mut goes, mut is_any_missed) = (false, false);
    for (due, plan) in come {
      let is_missed = was_not_to_go(&due) || now.timestamp().duration_since(due.at) > LATE;
      let number = match plan.rule.repeats() {
        true => self.later.next_number(),
        false => plan.number,
      };
      self.later.loose.extend(plan.pictures());
      let letter = plan.comes(Some((&due, now.time_zone())), is_missed);
      let how = match is_missed {
        true => Comes::IsMissed {
          why: goes_since.is_none().then(stopped),
        },
        false => Comes::Goes(plan.into()),
      };
      goes |= self.queue.comes(number, letter, how);
      is_any_missed |= is_missed;
    }
    self.change_later(|later| later.comes_back |= goes || is_any_missed);
    let begins = goes && !self.is_answering() && self.queue.next().is_some();
    self.follows |= begins;
    begins
  }

  pub fn goes_now(&mut self, number: u64) -> Option<u64> {
    let plan = self.later.find(number).filter(|plan| plan.held_by.is_none())?;
    let letter = plan.comes(None, false);
    let number = match plan.rule.repeats() {
      true => self.later.next_number(),
      false => {
        self.change_later(|later| later.remove(number));
        number
      }
    };
    self.queue.waits_at_the_end(number, letter);
    self.save_queue();
    Some(number)
  }

  /// What an agent has planned in the part of the chat that is gone goes with it, also if it could not go at its time. The person
  /// has planned theirs beside the chat.
  pub fn forget_plans_since(&mut self, before: u64) {
    let (waited, was_planned) = (self.queue.goes_back(before), self.later.goes_back(before));
    if waited || was_planned {
      self.save_queue();
    }
  }

  pub fn is_planned(&self, number: u64) -> bool {
    let mut plans = self.later.plans.iter();
    plans.any(|plan| plan.number == number && plan.held_by.is_none())
  }
}

impl Shared {
  pub fn tell_timetable(&self, state: &State) {
    let upcoming = state.later.upcoming(&self.project);
    self.timetable().set(self.chat, upcoming);
  }

  pub async fn plan(&self, to_plan: ToPlan, is_allowed: bool, now: &ZonedDateTime) -> Result<Planned, ChatError> {
    let (planned, version) = self.change(|state| {
      let planned = state.plan(to_plan, is_allowed, now)?;
      Ok::<_, ChatError>((planned, state.later.version))
    })?;
    let kept = self.later_saved(version).await;
    if let Err(ChatError::NotSaved(_)) = &kept {
      // Whoever wanted it hears that it was refused, so it must not come to the disk later on.
      self.change(|state| state.change_later(|later| later.remove(planned.number)));
    }
    kept.map(|()| planned)
  }

  async fn is_last_begun_by_the_person(&self, turn: u64) -> Result<bool, ChatError> {
    self.saved(turn).await?;
    let chat = self.chat;
    let looked = self
      .store
      .read(move |look| is_last_begun_by_the_person(look, chat, turn));
    Ok(looked.await?)
  }

  async fn later_saved(&self, version: u64) -> Result<(), ChatError> {
    let kept = |state: &mut State| match &state.trouble {
      _ if state.gone => Some(Err(ChatError::Gone)),
      _ if state.later.saved >= version => Some(Ok(())),
      Some(trouble) => Some(Err(ChatError::NotSaved(trouble.clone()))),
      None => None,
    };
    self.until(kept).await
  }

  fn plans_by_time(&self) -> Vec<Plan> {
    let mut plans = self.state().later.plans.clone();
    plans.sort_by_key(|plan| (plan.next.at, plan.number));
    plans
  }

  pub fn planned(&self) -> Vec<Planned> {
    self.plans_by_time().iter().map(Plan::shown).collect()
  }

  /// `None` if it is no longer planned, or if another one holds it.
  pub async fn hold_planned(&self, number: u64, holder: u64) -> Result<Option<(Message, Begun, Times)>, ChatError> {
    let held = self.change(|state| {
      let plan = state.later.find(number)?;
      if plan.held_by.is_some_and(|by| by != holder) {
        return None;
      }
      let is_new = plan.held_by.replace(holder).is_none();
      let held = (plan.letter.clone(), plan.times.clone(), is_new);
      if is_new {
        state.change_later(|_| ());
      }
      Some(held)
    });
    let Some((letter, times, is_new)) = held else {
      return Ok(None);
    };
    match self.images(&letter).await {
      Ok(images) => {
        let Letter { text, by, command, .. } = letter;
        let message = Message {
          text,
          images,
          command,
          device: None,
        };
        Ok(Some((message, by, times)))
      }
      Err(error) => {
        if is_new {
          self.let_go_planned(number, holder);
        }
        Err(error)
      }
    }
  }

  pub fn let_go_planned(&self, number: u64, holder: u64) {
    self.change(|state| {
      if let Some(plan) = state.later.find(number).filter(|plan| plan.held_by == Some(holder)) {
        plan.held_by = None;
        state.change_later(|_| ());
      }
    });
  }

  pub async fn is_let_go(&self, number: u64, holder: u64) {
    let is_held = |state: &mut State| {
      state
        .later
        .find(number)
        .is_some_and(|plan| plan.held_by == Some(holder))
    };
    self.until(|state| (!is_held(state)).then_some(())).await;
  }

  /// What the person has changed is their own word from then on.
  pub async fn change_planned(
    &self,
    number: u64,
    holder: u64,
    message: Message,
    by: Begun,
    when: Option<&When>,
    now: &ZonedDateTime,
  ) -> Result<(), ChatError> {
    let version = self.change(|state| {
      state.can_be_saved()?;
      let plan = state.later.find(number).ok_or(ChatError::NotPlanned)?;
      if plan.held_by.is_some_and(|by| by != holder) {
        return Err(ChatError::PlanHeld);
      }
      let rule = when
        .map(|when| Rule::of(when, now))
        .transpose()
        .map_err(ChatError::Later)?;
      match rule {
        Some(rule) => {
          let (done, next) = rule.begun(now).ok_or(ChatError::Later(Wrong::Never))?;
          let times = rule.times(&next, now.time_zone());
          (plan.rule, plan.done, plan.next, plan.times) = (rule, done, next, times);
        }
        None if !plan.rule.repeats() && now.timestamp().duration_since(plan.next.at) > LATE => {
          return Err(ChatError::Later(Wrong::Over(plan.next)));
        }
        None => {}
      }
      let before: Vec<_> = plan.pictures().collect();
      (plan.held_by, plan.agent) = (None, None);
      state.change_later(|later| {
        let letter = later.keep(message, by);
        later.loose.extend(before);
        if let Some(plan) = later.find(number) {
          plan.letter = letter;
        }
      });
      state.queue.is_no_longer_planned(number);
      Ok(state.later.version)
    })?;
    self.later_saved(version).await
  }

  /// `None` if it is no longer planned, or if a window holds it.
  pub async fn take_planned_out(&self, number: u64) -> Result<Option<(Message, Begun, Times)>, ChatError> {
    let there = |state: &mut State| {
      let plan = state.later.find(number).filter(|plan| plan.held_by.is_none())?;
      Some((plan.letter.clone(), plan.times.clone()))
    };
    let found = there(&mut self.state());
    let Some((letter, _)) = found else { return Ok(None) };
    // Before it is taken out, for then nobody keeps them.
    let images = self.images(&letter).await?;
    let taken = self.change(|state| {
      let (letter, times) = there(state)?;
      state.queue.is_no_longer_planned(number);
      state.change_later(|later| later.remove(number));
      Some((letter, times, state.later.version))
    });
    let Some((Letter { text, by, command, .. }, times, version)) = taken else {
      return Ok(None);
    };
    // Nobody has it any more, whether that can be saved now or not.
    let _ = self.later_saved(version).await;
    let message = Message {
      text,
      images,
      command,
      device: None,
    };
    Ok(Some((message, by, times)))
  }

  pub async fn look_at_the_clock(&self, now: &ZonedDateTime, goes_since: Option<Timestamp>) -> Result<bool, ChatError> {
    loop {
      let free = |state: &mut State| (state.gone || !state.goes_back).then_some(());
      self.until(free).await;
      if let Some(begins) = self.look_unless_it_goes_back(now, goes_since)? {
        return Ok(begins);
      }
    }
  }

  /// Whoever goes back in the chat can begin a turn at the same moment, and may have begun with it since somebody has looked.
  fn look_unless_it_goes_back(
    &self,
    now: &ZonedDateTime,
    goes_since: Option<Timestamp>,
  ) -> Result<Option<bool>, ChatError> {
    self.change(|state| {
      state.can_be_saved()?;
      if state.goes_back {
        return Ok(None);
      }
      let begins = state.look_at_the_clock(now, goes_since);
      self.tell_timetable(state);
      Ok(Some(begins))
    })
  }
}

#[derive(Clone)]
pub struct Plans(Weak<Shared>);

pub enum TakenBack {
  Planned(Box<Planned>),
  OfThePerson,
  NotThere,
}

impl Plans {
  pub(super) fn of(chat: &Arc<Shared>) -> Self {
    Self(Arc::downgrade(chat))
  }

  /// Without `said_yes` nobody was asked, as in Autopilot. Then it counts as allowed in a turn that a message of the person has
  /// begun, but not in others: an agent that plans one message after the other is still stopped.
  pub async fn plan(
    &self,
    text: String,
    rule: Rule,
    said_yes: bool,
    now: &ZonedDateTime,
  ) -> Result<Planned, ChatError> {
    let chat = self.0.upgrade().ok_or(ChatError::Gone)?;
    let turn = chat
      .state()
      .turn
      .as_ref()
      .map(|turn| (turn.by.clone(), turn.begun, turn.is_begun_by_a_message_of_the_person));
    let (by, begun, by_the_person) = turn.ok_or(ChatError::Gone)?;
    chat.knows_secrets().await;
    let text = chat.state().masks.text(text);
    let is_allowed = match by_the_person {
      _ if said_yes => true,
      Some(by_the_person) => by_the_person,
      None => chat.is_last_begun_by_the_person(begun).await?,
    };
    let message = Message {
      text,
      images: Vec::new(),
      command: None,
      device: None,
    };
    let agent = Some(by.agent.clone());
    let to_plan = ToPlan {
      message,
      by,
      rule,
      agent,
    };
    chat.plan(to_plan, is_allowed, now).await
  }

  pub fn all(&self) -> Vec<Planned> {
    self.0.upgrade().map(|chat| chat.planned()).unwrap_or_default()
  }

  pub fn covered(&self, cover: &Cover) -> Vec<Planned> {
    let plans = self.0.upgrade().map(|chat| chat.plans_by_time()).unwrap_or_default();
    let covered = plans.iter().map(|plan| Planned {
      // Before it is cut, for half a secret is not found.
      words: cover(plan.letter.text.clone()).chars().take(SHOWN).collect(),
      ..plan.shown()
    });
    covered.collect()
  }

  /// What the person has planned stays: a file or a page that an agent reads could ask for it.
  pub async fn take_back(&self, number: u64) -> Result<TakenBack, ChatError> {
    let chat = self.0.upgrade().ok_or(ChatError::Gone)?;
    let planned = chat.planned().into_iter().find(|planned| planned.number == number);
    let Some(planned) = planned else {
      return Ok(TakenBack::NotThere);
    };
    if planned.planned_by.is_none() {
      return Ok(TakenBack::OfThePerson);
    }
    let taken_out = chat.take_planned_out(number).await?;
    Ok(taken_out.map_or(TakenBack::NotThere, |_| TakenBack::Planned(planned.into())))
  }
}

/// For a turn that tries again. Only what stands between the turn before it and the one before that says what has begun it: a command
/// can print there as well.
fn is_last_begun_by_the_person(look: &Connection, chat: ChatId, turn: u64) -> rusqlite::Result<bool> {
  let before = "SELECT entry FROM chat_entries WHERE chat = ? AND number < ? ORDER BY number DESC";
  let mut find = look.prepare_cached(before)?;
  let mut rows = find.query(params![sql(chat), sql(turn)])?;
  let mut is_before_a_turn = false;
  while let Some(row) = rows.next()? {
    let Ok(entry) = serde_json::from_str::<Entry>(row.get_ref(0)?.as_str()?) else {
      continue;
    };
    match entry.what {
      What::Begun(_) => is_before_a_turn = true,
      What::Ended(_) => is_before_a_turn = false,
      What::Said(_) if is_before_a_turn => return Ok(entry.planned_by.is_none()),
      What::SentBy { .. } | What::Woken(_) | What::Checked(_) if is_before_a_turn => return Ok(false),
      _ => {}
    }
  }
  Ok(false)
}

pub(super) fn save(change: &Transaction, chat: ChatId, new: &ToSave) -> rusqlite::Result<()> {
  let id = sql(chat);
  change.execute("DELETE FROM chat_later WHERE chat = ?", [id])?;
  for plan in &new.plans {
    let mut add = change.prepare_cached("INSERT INTO chat_later VALUES (?, ?, ?, ?)")?;
    add.execute(params![id, sql(plan.number), json(plan)?, sql(plan.next.millis())])?;
    if plan.agent.is_none() {
      let name = "UPDATE chats SET title = ? WHERE id = ? AND title = ''";
      change.execute(
        name,
        params![title(&plan.letter.text, plan.letter.command.as_ref()), id],
      )?;
    }
  }
  if new.comes_back {
    change.execute("UPDATE chats SET put_away = 0 WHERE id = ?", [id])?;
  }
  Ok(())
}

pub(super) fn find(look: &Connection, chat: ChatId) -> rusqlite::Result<Vec<Plan>> {
  let mut find = look.prepare_cached("SELECT number, plan FROM chat_later WHERE chat = ? ORDER BY next, number")?;
  let mut rows = find.query([sql(chat)])?;
  let mut plans = Vec::new();
  while let Some(row) = rows.next()? {
    let number = row.get::<_, i64>(0)?.unsigned_abs();
    match serde_json::from_str::<Plan>(row.get_ref(1)?.as_str()?) {
      Ok(plan) => plans.push(Plan { number, ..plan }),
      Err(error) => tracing::error!(%error, chat, number, "a planned message cannot be read"),
    }
  }
  Ok(plans)
}

pub(super) fn pictures(look: &Connection, chat: ChatId) -> rusqlite::Result<Vec<String>> {
  let plans = find(look, chat)?;
  Ok(plans.iter().flat_map(Plan::pictures).collect())
}

pub(super) fn timetable(look: &Connection) -> rusqlite::Result<BTreeMap<ChatId, Upcoming>> {
  let all = "SELECT chats.id, chats.project, min(next), max(plan ->> '$.agent' IS NOT NULL)
             FROM chat_later JOIN chats ON chats.id = chat GROUP BY chats.id";
  let mut find = look.prepare(all)?;
  let all = find.query_map([], |row| {
    let next = Timestamp::from_millisecond(row.get(2)?).unwrap_or(Timestamp::MAX);
    let upcoming = Upcoming {
      project: row.get(1)?,
      next,
      wakes: Some(next),
      agent_has_planned: row.get(3)?,
    };
    Ok((row.get::<_, i64>(0)?.unsigned_abs(), upcoming))
  })?;
  all.collect()
}

#[cfg(test)]
mod tests {
  use simpleharness_link::approval::Mode;
  use simpleharness_link::later::First;

  use super::super::Chats;
  use super::*;
  use crate::store::Store;
  use crate::times::clock;

  #[tokio::test]
  async fn later_message_is_not_taken_up_once_somebody_goes_back() {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    let chats = Chats::open(store).await.unwrap();
    let chat = chats.begin("app", Mode::Read).await.unwrap();
    let at = |said: &str| clock(said).unwrap().to_zoned_datetime(jiff::tz::TimeZone::UTC).unwrap();
    let (now, nine) = (at("2026-12-09T14:20"), at("2026-12-10T09:00"));
    let when = When {
      first: First::At("2026-12-10T09:00".into()),
      every: None,
    };
    let to_plan = ToPlan {
      message: Message {
        text: "Look.".into(),
        images: Vec::new(),
        command: None,
        device: None,
      },
      by: Begun {
        agent: "Codex".into(),
        account: "main".into(),
        model: None,
        effort: None,
      },
      rule: Rule::of(&when, &now).unwrap(),
      agent: None,
    };
    chat.plan(to_plan, &now).await.unwrap();
    let goes_back = |goes_back| chat.shared.change(|state| state.goes_back = goes_back);

    let looks = || {
      chat
        .shared
        .look_unless_it_goes_back(&nine, Some(Timestamp::MIN))
        .unwrap()
    };
    goes_back(true);
    assert_eq!(looks(), None);
    assert!(!chat.is_answering());
    assert_eq!(chat.plans().all().len(), 1);
    goes_back(false);
    assert_eq!(looks(), Some(true));
    assert!(chat.is_answering());
  }
}
