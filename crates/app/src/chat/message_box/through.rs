use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::iter::{from_fn, successors};
use std::sync::Arc;

use lurq::core::Signal;
use simpleharness_link::chat::{Message, Picture, Waiting};
use simpleharness_link::commands::Command;
use simpleharness_link::messages::TakenOut;
use simpleharness_ui::signals::set;
use simpleharness_ui::words::slash;

use super::changing::{InBox, has_gone_on, says_who_has_it};
use super::in_turn::in_turn;
use super::just_put::is_no_longer_just_put;
use crate::chat::attached::queue::{Queue, change};
use crate::chat::attached::{Attaching, Kept};
use crate::chat::refused::forget_all_refused;
use crate::chat::slash::as_sent;
use crate::desk::Desk;
use crate::known::{Attached, Draft, Editing, Edits, InQueue, OpenChat, TookOut};
use crate::story::{Key, Line, Says};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Way {
  Back,
  Forward,
}

/// Those that were taken back stand behind the entry that was the last one then.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlaceAmongSent {
  entry: u64,
  taken_back: usize,
}

struct Sent {
  place: PlaceAmongSent,
  text: String,
  command: Option<Command>,
  pictures: Pictures,
}

enum Pictures {
  Kept(Arc<[Picture]>),
  Here(Arc<[Attached]>),
}

#[derive(Clone, Copy)]
enum Found<'a> {
  Said(u64, &'a str, Option<&'a Command>, &'a Arc<[Picture]>),
  Compacts(u64, &'a str),
  TakenBack(&'a OneTakenBack),
}

impl<'a> Found<'a> {
  fn of(line: &'a Line) -> Option<Self> {
    let Key::Entry(number) = line.key else {
      return None;
    };
    match &line.says {
      Says::You {
        text,
        command,
        pictures,
        was_planned: false,
        ..
      } => Some(Self::Said(number, text, command.as_ref(), pictures)),
      Says::Compacts(compacts) if !compacts.was_planned => Some(Self::Compacts(number, &compacts.keep)),
      _ => None,
    }
  }

  fn place(&self) -> PlaceAmongSent {
    match self {
      Self::Said(entry, ..) | Self::Compacts(entry, _) => PlaceAmongSent {
        entry: *entry,
        taken_back: 0,
      },
      Self::TakenBack(sent) => sent.place,
    }
  }

  fn text(&self) -> Cow<'a, str> {
    match self {
      Self::Said(_, text, ..) => Cow::Borrowed(text),
      Self::Compacts(_, keep) => {
        let text = format!("{}{} {keep}", slash::SIGN, Command::Compact.name());
        Cow::Owned(text.trim_end().to_owned())
      }
      Self::TakenBack(sent) => Cow::Borrowed(&sent.text),
    }
  }

  fn kept(&self) -> &'a [Picture] {
    match self {
      Self::Said(_, _, _, pictures) => pictures,
      Self::Compacts(..) | Self::TakenBack(_) => &[],
    }
  }

  fn has_same_pictures(&self, other: &Self) -> bool {
    match (self, other) {
      (Self::TakenBack(own), Self::TakenBack(other)) => own.pictures == other.pictures,
      (Self::TakenBack(taken_back), said) | (said, Self::TakenBack(taken_back)) => {
        taken_back.pictures.is_empty() && said.kept().is_empty()
      }
      (own, other) => {
        let names = other.kept().iter().map(|picture| &picture.name);
        own.kept().iter().map(|picture| &picture.name).eq(names)
      }
    }
  }

  fn to_sent(self) -> Sent {
    let (command, pictures) = match self {
      Self::Said(_, _, command, pictures) => (command.cloned(), Pictures::Kept(pictures.clone())),
      Self::Compacts(..) => (Some(Command::Compact), Pictures::Kept(Arc::default())),
      Self::TakenBack(sent) => (sent.command.clone(), Pictures::Here(sent.pictures.clone())),
    };
    Sent {
      place: self.place(),
      text: self.text().into_owned(),
      command,
      pictures,
    }
  }
}

struct OneTakenBack {
  place: PlaceAmongSent,
  text: String,
  command: Option<Command>,
  pictures: Arc<[Attached]>,
}

#[derive(Default)]
struct TakenBack(Vec<OneTakenBack>);

struct Copy {
  sent: Sent,
  draft: Draft,
  kept: Signal<Kept>,
}

impl Copy {
  fn is_changed(&self) -> bool {
    let kept = self.kept.get_untracked();
    let as_sent = match &self.sent.pictures {
      Pictures::Kept(_) => &kept.pictures,
      Pictures::Here(pictures) => pictures,
    };
    let draft = &self.draft;
    draft.text.with_untracked(|text| *text != self.sent.text)
      || draft.picked.with_untracked(|picked| *picked != self.sent.command)
      || draft.pictures.with_untracked(|pictures| pictures != as_sent)
  }
}

#[derive(Default)]
struct Copies(BTreeMap<PlaceAmongSent, Copy>);

#[derive(Default)]
struct Under {
  awaits_answer_for: Option<u64>,
  pressed_meanwhile: VecDeque<(Way, usize)>,
  times_left: usize,
}

enum Next {
  Before,
  Waiting(Arc<Waiting>),
  Sent(Sent),
}

pub fn forgets_copies(chat: &OpenChat) {
  chat.own::<Copies>(Key::Entry(0)).set(Copies::default());
}

/// What is on its way to the box was asked for from what stood there, and does not come over what stands there now.
pub fn forgets_presses(chat: &OpenChat) {
  chat.own::<Under>(Key::Entry(0)).update(|under| {
    under.pressed_meanwhile.clear();
    under.times_left += 1;
  });
}

pub fn times_left(chat: &OpenChat) -> usize {
  chat
    .own::<Under>(Key::Entry(0))
    .with_untracked(|under| under.times_left)
}

fn is_blocked(chat: &OpenChat, under: &Under) -> bool {
  let is_asked = |number: u64| !chat.asked_back.with(|asked| asked.contains(&number));
  let awaits = under.awaits_answer_for.is_some_and(is_asked);
  let goes_back = chat.given_back.with(|all| all.values().any(|given| !given.is_answered));
  awaits || goes_back
}

pub fn goes(desk: &Desk, chat: &OpenChat, way: Way, caret: usize) {
  let under = chat.own::<Under>(Key::Entry(0));
  let has_to_wait = under.with_untracked(|under| !under.pressed_meanwhile.is_empty() || is_blocked(chat, under));
  if has_to_wait {
    return under.update(|under| under.pressed_meanwhile.push_back((way, caret)));
  }
  steps(desk, chat, way, caret);
}

pub fn goes_on(desk: &Desk, chat: &OpenChat) -> impl Fn() + Send + Sync + use<> {
  // Those from before the person went to another chat.
  forgets_presses(chat);
  let (desk, chat, under) = (desk.clone(), chat.clone(), chat.own::<Under>(Key::Entry(0)));
  move || {
    chat.asked_back.with(|_| ());
    chat.given_back.with(|_| ());
    if under.with(|under| goes_on_now(&chat, under)) {
      let (desk, own, under) = (desk.clone(), chat.clone(), under.clone());
      in_turn(&chat, move || takes_the_next_press(&desk, &own, &under));
    }
  }
}

fn goes_on_now(chat: &OpenChat, under: &Under) -> bool {
  !under.pressed_meanwhile.is_empty() && !is_blocked(chat, under)
}

fn takes_the_next_press(desk: &Desk, chat: &OpenChat, under: &Signal<Under>) {
  // One before this can have asked for a message.
  if !under.with_untracked(|under| goes_on_now(chat, under)) {
    return;
  }
  let mut next = None;
  under.update(|under| next = under.pressed_meanwhile.pop_front());
  if let Some((way, caret)) = next {
    steps(desk, chat, way, caret);
  }
}

fn steps(desk: &Desk, chat: &OpenChat, way: Way, caret: usize) {
  if chat.sending.get_untracked() {
    return;
  }
  if would_lose_pictures(chat) {
    return;
  }
  let top = chat.editing.get_untracked();
  let is_one_of_the_row = top.as_deref().is_some_and(is_of_the_row);
  let draft = chat.in_box_untracked();
  let Some(next) = next(chat, way) else { return };
  is_no_longer_just_put(chat);
  if !is_one_of_the_row {
    draft.left_at.set(Some(caret));
  }
  match next {
    Next::Before => {
      forget_all_refused(chat);
      comes_into_the_box(chat, None);
      chat.caret_goes_where_the_up_key_left_it();
    }
    Next::Sent(sent) => {
      forget_all_refused(chat);
      brings_a_copy(desk, chat, sent, way);
    }
    Next::Waiting(row) => brings(chat, row, way, caret),
  }
}

/// A waiting message goes back to its place without those that are still being read or chosen.
fn would_lose_pictures(chat: &OpenChat) -> bool {
  let top = chat.editing.get_untracked();
  top.is_some_and(|top| {
    let to_come = |queue: &Queue| queue.awaited(&top.draft) + queue.times_choosing(&top.draft);
    matches!(top.what, Edits::Waiting { .. }) && Queue::of(chat).with_untracked(to_come) > 0
  })
}

fn is_of_the_row(editing: &Editing) -> bool {
  matches!(editing.what, Edits::Waiting { .. } | Edits::Sent { .. })
}

fn next(chat: &OpenChat, way: Way) -> Option<Next> {
  let held = held_waiting(chat);
  let asked_back = chat.asked_back.get_untracked();
  let can_come = |row: &Arc<Waiting>| {
    let is_of_the_person = row.script.is_none() && !row.was_planned;
    is_of_the_person && !asked_back.contains(&row.number) && !held.contains(&row.number)
  };
  let mut rows = rows_told_or_given_back(chat);
  rows.retain(can_come);
  let sent = |which| sent(chat, which).map(Next::Sent);
  let top = chat.editing.get_untracked();
  match (top.as_deref().map(|top| &top.what), way) {
    (Some(Edits::Waiting { before, .. }), Way::Back) => {
      let mut rows = rows.into_iter().rev();
      let row = rows.find(|row| before.contains(&row.number));
      row.map(Next::Waiting).or_else(|| sent(Which::Newest))
    }
    (Some(Edits::Waiting { before, .. }), Way::Forward) => {
      let row = rows.into_iter().find(|row| !before.contains(&row.number));
      Some(row.map_or(Next::Before, Next::Waiting))
    }
    (Some(Edits::Sent { place, .. }), Way::Back) => sent(Which::Before(*place)),
    (Some(Edits::Sent { place, .. }), Way::Forward) => {
      let row = || rows.into_iter().next().map(Next::Waiting);
      Some(sent(Which::After(*place)).or_else(row).unwrap_or(Next::Before))
    }
    (Some(Edits::Earlier { .. } | Edits::Planned { .. }) | None, Way::Back) => {
      let row = rows.into_iter().next_back().map(Next::Waiting);
      row.or_else(|| sent(Which::Newest))
    }
    (Some(Edits::Earlier { .. } | Edits::Planned { .. }) | None, Way::Forward) => None,
  }
}

fn rows_told_or_given_back(chat: &OpenChat) -> Vec<Arc<Waiting>> {
  let mut rows = chat.waiting.get_untracked().to_vec();
  let given_back = chat.given_back.get_untracked();
  let is_told = |number: &u64| rows.iter().any(|row| row.number == *number);
  let mut untold: Vec<_> = given_back
    .iter()
    .filter(|(number, _)| !is_told(number))
    .map(|(_, given)| &given.place)
    .collect();
  untold.sort_by_key(|place| place.before.len());
  for InQueue { row, before } in untold {
    let last_before = rows.iter().rposition(|row| before.contains(&row.number));
    rows.insert(last_before.map_or(0, |at| at + 1), row.clone());
  }
  rows
}

enum Which {
  Newest,
  Before(PlaceAmongSent),
  After(PlaceAmongSent),
}

fn sent(chat: &OpenChat, which: Which) -> Option<Sent> {
  let taken_back = chat.own::<TakenBack>(Key::Entry(0));
  chat.lines.with_untracked(|lines| {
    taken_back.with_untracked(|TakenBack(taken_back)| {
      let mut all = newest_first(lines, taken_back);
      let found = match which {
        Which::Newest => all.next(),
        Which::Before(place) => all.find(|found| found.place() < place),
        Which::After(place) => all.take_while(|found| found.place() > place).last(),
      };
      found.map(Found::to_sent)
    })
  })
}

/// Of several in a row that are the same there is only the last one.
fn newest_first<'a>(lines: &'a [Arc<Line>], taken_back: &'a [OneTakenBack]) -> impl Iterator<Item = Found<'a>> {
  let mut said = lines.iter().rev().filter_map(|line| Found::of(line)).peekable();
  let mut taken_back = taken_back.iter().rev().map(Found::TakenBack).peekable();
  let all = from_fn(move || {
    let is_taken_back = |said: &Found<'_>| taken_back.peek().is_some_and(|taken| taken.place() > said.place());
    match said.peek().is_none_or(is_taken_back) {
      true => taken_back.next(),
      false => said.next(),
    }
  });
  let mut later: Option<Found<'_>> = None;
  all.filter(move |found| {
    let later = later.replace(*found);
    later.is_none_or(|later| later.text() != found.text() || !later.has_same_pictures(found))
  })
}

fn all_edited(chat: &OpenChat) -> impl Iterator<Item = Arc<Editing>> {
  successors(chat.editing.get_untracked(), |editing| {
    editing.stood_there_before.clone()
  })
}

fn held_waiting(chat: &OpenChat) -> BTreeSet<u64> {
  let held = all_edited(chat).filter_map(|editing| match &editing.what {
    Edits::Waiting { row, .. } => Some(row.number),
    _ => None,
  });
  held.collect()
}

/// Also the ones that are in the box, which has no row for them.
pub fn ahead_in_queue(chat: &OpenChat, number: u64) -> BTreeSet<u64> {
  let rows = rows_told_or_given_back(chat).into_iter().map(|row| row.number);
  let mut ahead: BTreeSet<_> = rows.take_while(|row| *row != number).collect();
  for editing in all_edited(chat) {
    if let Edits::Waiting { row, before, .. } = &editing.what
      && row.number != number
    {
      match before.contains(&number) {
        true => ahead.remove(&row.number),
        false => ahead.insert(row.number),
      };
    }
  }
  ahead
}

fn brings(chat: &OpenChat, row: Arc<Waiting>, way: Way, caret: usize) {
  let under = chat.own::<Under>(Key::Entry(0));
  let (own, box_before, number) = (chat.clone(), InBox::now(chat), row.number);
  let (top_before, left_before) = (chat.editing.get_untracked(), times_left(chat));
  let chosen_before = chat.chosen.get_untracked();
  let is_shown = chat
    .waiting
    .with_untracked(|rows| rows.iter().any(|row| row.number == number));
  let before = ahead_in_queue(chat, number);
  under.update(|under| under.awaits_answer_for = Some(number));
  chat.take_out(number, move |taken| {
    let top = own.editing.get_untracked();
    let is_top_as_before = match (&top, &top_before) {
      (Some(top), Some(before)) => Arc::ptr_eq(top, before),
      (None, None) => true,
      _ => false,
    };
    let was_left = times_left(&own) != left_before;
    let has_chosen = own.chosen.with_untracked(|chosen| *chosen != chosen_before);
    let has_gone_on = has_chosen || has_gone_on(&own, number, &box_before) || would_lose_pictures(&own);
    let is_wanted = is_top_as_before && !was_left && !has_gone_on;
    if !is_wanted && !was_left {
      forgets_presses(&own);
    }
    let mut goes_past_it = false;
    match taken {
      Ok(TookOut::Here(taken)) if !is_wanted => {
        own.put_back(InQueue { row, before }, *taken);
      }
      Ok(TookOut::Here(taken)) => {
        forget_all_refused(&own);
        let draft = Draft::of(taken.message.clone());
        comes_to_stand(&own, &draft, way);
        let what = |chosen_before| Edits::Waiting {
          row,
          before,
          taken,
          chosen_before,
        };
        comes_into_the_box(&own, Some((draft, Box::new(what))));
      }
      Ok(TookOut::AgentHasIt) if is_shown => says_who_has_it(&own, &row),
      Ok(TookOut::AgentHasIt | TookOut::Gone) => goes_past_it = is_wanted && !is_shown,
      Err(refusal) => own.refused.set(Some(refusal.into())),
    }
    under.update(|under| {
      under.awaits_answer_for.take_if(|awaits| *awaits == number);
      if goes_past_it {
        under.pressed_meanwhile.push_front((way, caret));
      }
    });
  });
}

fn brings_a_copy(desk: &Desk, chat: &OpenChat, sent: Sent, way: Way) {
  let copies = chat.own::<Copies>(Key::Entry(0));
  let place = sent.place;
  let known = copies.with_untracked(|Copies(all)| {
    let copy = all.get(&place)?;
    Some((copy.draft.clone(), copy.kept.clone()))
  });
  let mut looked_up = None;
  let (draft, kept) = known.unwrap_or_else(|| {
    let pictures = match &sent.pictures {
      Pictures::Kept(pictures) => {
        looked_up = Some(pictures.clone());
        Arc::default()
      }
      Pictures::Here(pictures) => pictures.clone(),
    };
    let draft = Draft::new(sent.text.clone(), pictures);
    draft.picked.set(sent.command.clone());
    let kept = Signal::new(Kept::default());
    let copy = Copy {
      sent,
      draft: draft.clone(),
      kept: kept.clone(),
    };
    copies.update(|Copies(all)| _ = all.insert(place, copy));
    (draft, kept)
  });
  comes_to_stand(chat, &draft, way);
  let of_the_box = kept.clone();
  let what = move |_| Edits::Sent {
    place,
    kept: of_the_box,
  };
  comes_into_the_box(chat, Some((draft, Box::new(what))));
  if let Some(pictures) = looked_up {
    let attaching = Attaching {
      desk: desk.clone(),
      chat: chat.clone(),
    };
    attaching.kept_with_a_copied_message(&pictures, kept);
  }
}

fn comes_to_stand(chat: &OpenChat, draft: &Draft, way: Way) {
  let caret = match way {
    Way::Back => 0,
    Way::Forward => draft.text.with_untracked(String::len),
  };
  chat.caret.set(Some(caret));
}

type What = Box<dyn FnOnce(Option<simpleharness_link::messages::With>) -> Edits + Send>;

/// The one that stands there goes in the same step, or the box would show for a moment what lies below it.
fn comes_into_the_box(chat: &OpenChat, next: Option<(Draft, What)>) {
  let top = chat.editing.get_untracked();
  let below = match &top {
    Some(top) if is_of_the_row(top) => {
      let changed = changed(chat, top);
      chat.chooses_as_before(top);
      goes_to_its_place(chat, top, changed);
      top.stood_there_before.clone()
    }
    top => top.clone(),
  };
  let Some((draft, what)) = next else {
    return chat.editing.set(below);
  };
  let what = what(chat.chosen.get_untracked());
  if let Edits::Waiting { taken, .. } = &what {
    chat.chosen.set(Some(taken.with.clone()));
  }
  chat.editing.set(Some(Arc::new(Editing {
    what,
    draft,
    stood_there_before: below,
  })));
}

enum Changed {
  No,
  Yes(Box<TakenOut>),
  IsEmpty,
}

/// Compares the agent that is chosen now, so it comes before `chooses_as_before`.
fn changed(chat: &OpenChat, editing: &Editing) -> Changed {
  let Edits::Waiting { taken, .. } = &editing.what else {
    return Changed::No;
  };
  let draft = &editing.draft;
  let pictures = draft.pictures.get_untracked();
  let is_same = draft.text.with_untracked(|text| *text == taken.message.text)
    && draft.picked.with_untracked(|picked| *picked == taken.message.command)
    && pictures.iter().map(|picture| &picture.image).eq(&taken.message.images)
    && chat
      .chosen
      .with_untracked(|chosen| chosen.as_ref() == Some(&taken.with));
  if is_same {
    return Changed::No;
  }
  let (text, command) = as_sent(chat, draft);
  if text.trim().is_empty() && pictures.is_empty() {
    return Changed::IsEmpty;
  }
  Changed::Yes(Box::new(TakenOut {
    message: Message {
      text,
      images: pictures.iter().map(|picture| picture.image.clone()).collect(),
      command,
    },
    with: chat.sends_with().unwrap_or_else(|| taken.with.clone()),
    times: None,
  }))
}

fn goes_to_its_place(chat: &OpenChat, editing: &Editing, changed: Changed) {
  let Edits::Waiting { row, before, taken, .. } = &editing.what else {
    return;
  };
  let place = InQueue {
    row: row.clone(),
    before: before.clone(),
  };
  change(&Queue::of(chat), |queue| queue.forgets(&editing.draft));
  match changed {
    Changed::No => chat.put_back(place, (**taken).clone()),
    Changed::Yes(now) => chat.put_back_changed(place, *now),
    Changed::IsEmpty => is_taken_back(chat, editing),
  }
}

pub fn is_taken_back(chat: &OpenChat, editing: &Editing) {
  let Edits::Waiting { row, taken, .. } = &editing.what else {
    return;
  };
  if row.was_planned || row.script.is_some() {
    return;
  }
  let now = &editing.draft;
  let is_empty = now.text.with_untracked(|text| text.trim().is_empty())
    && now.pictures.with_untracked(|pictures| pictures.is_empty());
  let as_it_was = Draft::of(taken.message.clone());
  let last = if is_empty { &as_it_was } else { now };
  let last_entry = chat.lines.with_untracked(|lines| {
    let entries = lines.iter().filter_map(|line| match line.key {
      Key::Entry(number) => Some(number),
      _ => None,
    });
    entries.max().unwrap_or_default()
  });
  chat.own::<TakenBack>(Key::Entry(0)).update(|TakenBack(all)| {
    // Whoever goes back in the chat takes entries away, and what was taken back before stays before this one.
    let entry = all
      .last()
      .map_or(last_entry, |before| before.place.entry.max(last_entry));
    all.push(OneTakenBack {
      place: PlaceAmongSent {
        entry,
        taken_back: all.len() + 1,
      },
      text: last.text.get_untracked(),
      command: last.picked.get_untracked(),
      pictures: last.pictures.get_untracked(),
    });
  });
}

impl OpenChat {
  pub fn has_words_of_its_own(&self) -> bool {
    let (taken_back, copies) = (self.own::<TakenBack>(Key::Entry(0)), self.own::<Copies>(Key::Entry(0)));
    taken_back.with_untracked(|TakenBack(all)| !all.is_empty())
      || copies.with_untracked(|Copies(all)| all.values().any(Copy::is_changed))
  }

  pub fn caret_goes_where_the_up_key_left_it(&self) {
    let left_at: Signal<Option<usize>> = self.in_box_untracked().left_at;
    if let Some(caret) = left_at.get_untracked() {
      set(&left_at, None);
      self.caret.set(Some(caret));
    }
  }
}
