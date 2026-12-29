use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::iter::successors;
use std::sync::Arc;

use lurq::core::Signal;
use simpleharness_link::chat::{Message, Picture, Waiting};
use simpleharness_link::commands::Command;
use simpleharness_link::messages::TakenOut;
use simpleharness_ui::signals::set;
use simpleharness_ui::words::slash;

use super::changing::{has_gone_on, in_box, says_who_has_it};
use super::just_put::is_no_longer_just_put;
use crate::chat::attached::Attaching;
use crate::chat::attached::queue::{Queue, change};
use crate::chat::refused::forget_all_refused;
use crate::chat::slash::as_sent;
use crate::desk::Desk;
use crate::known::{Attached, Draft, Editing, Edits, OpenChat};
use crate::story::{Key, Line, Says};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Way {
  Back,
  Forward,
}

/// The number of an entry, and which one it is of those that were taken back while that was the last entry.
pub type AmongSent = (u64, usize);

#[derive(Clone)]
struct Sent {
  place: AmongSent,
  text: String,
  command: Option<Command>,
  pictures: Pictures,
}

#[derive(Clone)]
enum Pictures {
  Kept(Arc<[Picture]>),
  Here(Arc<[Attached]>),
}

impl Pictures {
  fn is_same(&self, other: &Self) -> bool {
    match (self, other) {
      (Self::Kept(own), Self::Kept(other)) => {
        let names = |all: &[Picture]| all.iter().map(|picture| picture.name.clone()).collect::<Vec<_>>();
        names(own) == names(other)
      }
      (Self::Here(own), Self::Here(other)) => own == other,
      (Self::Kept(kept), Self::Here(here)) | (Self::Here(here), Self::Kept(kept)) => kept.is_empty() && here.is_empty(),
    }
  }
}

impl Sent {
  fn of(line: &Line) -> Option<Self> {
    let Key::Entry(number) = line.key else {
      return None;
    };
    let (text, command, pictures) = match &line.says {
      Says::You {
        text,
        command,
        pictures,
        ..
      } => (text.clone(), command.clone(), pictures.clone()),
      Says::Compacts(compacts) => {
        let text = format!("{}{} {}", slash::SIGN, Command::Compact.name(), compacts.keep);
        (text.trim_end().to_owned(), Some(Command::Compact), Arc::default())
      }
      _ => return None,
    };
    Some(Self {
      place: (number, 0),
      text,
      command,
      pictures: Pictures::Kept(pictures),
    })
  }
}

#[derive(Default)]
struct TakenBack(Vec<Sent>);

/// As the person has left them, by the place of the message.
#[derive(Default)]
struct Copies(BTreeMap<AmongSent, Draft>);

#[derive(Default)]
struct Under {
  /// The runner is asked for this one.
  awaits: Option<u64>,
  pressed_meanwhile: VecDeque<(Way, usize)>,
}

enum Next {
  Before,
  Waiting(Arc<Waiting>),
  Sent(Sent),
}

pub fn forgets_copies(chat: &OpenChat) {
  chat.own::<Copies>(Key::Entry(0)).set(Copies::default());
}

fn is_blocked(chat: &OpenChat, under: &Under) -> bool {
  let is_asked = |number: u64| !chat.asked_back.with(|asked| asked.contains(&number));
  let (awaits, goes_back) = (
    under.awaits.is_some_and(is_asked),
    chat.goes_back.with(BTreeSet::is_empty),
  );
  awaits || !goes_back
}

pub fn goes(desk: &Desk, chat: &OpenChat, way: Way, caret: usize) {
  let under = chat.own::<Under>(Key::Entry(0));
  let is_blocked = under.with_untracked(|under| is_blocked(chat, under));
  if is_blocked {
    return under.update(|under| under.pressed_meanwhile.push_back((way, caret)));
  }
  steps(desk, chat, way, caret);
}

pub fn goes_on(desk: &Desk, chat: &OpenChat) -> impl Fn() + Send + Sync + use<> {
  let (desk, chat, under) = (desk.clone(), chat.clone(), chat.own::<Under>(Key::Entry(0)));
  move || {
    chat.asked_back.with(|_| ());
    chat.goes_back.with(|_| ());
    let goes_on = under.with(|under| !under.pressed_meanwhile.is_empty() && !is_blocked(&chat, under));
    if !goes_on {
      return;
    }
    let mut next = None;
    under.update(|under| next = under.pressed_meanwhile.pop_front());
    if let Some((way, caret)) = next {
      steps(&desk, &chat, way, caret);
    }
  }
}

fn steps(desk: &Desk, chat: &OpenChat, way: Way, caret: usize) {
  if chat.sending.get_untracked() {
    return;
  }
  let top = chat.editing.get_untracked();
  let is_one_of_the_row = top.as_deref().is_some_and(is_of_the_row);
  let draft = chat.in_box_untracked();
  // What is still being read would be left out of the message.
  let awaits_pictures = Queue::of(chat).with_untracked(|queue| queue.awaited(&draft)) > 0;
  if awaits_pictures && matches!(top.as_deref().map(|top| &top.what), Some(Edits::Waiting { .. })) {
    return;
  }
  let Some(next) = next(chat, way) else { return };
  is_no_longer_just_put(chat);
  if !is_one_of_the_row {
    draft.left_at.set(Some(caret));
  }
  match next {
    Next::Before => {
      forget_all_refused(chat);
      comes_into_the_box(chat, None);
      chat.caret_goes_back();
    }
    Next::Sent(sent) => {
      forget_all_refused(chat);
      brings_a_copy(desk, chat, sent, way);
    }
    Next::Waiting(row) => brings(chat, row, way),
  }
}

fn is_of_the_row(editing: &Editing) -> bool {
  matches!(editing.what, Edits::Waiting { .. } | Edits::Sent { .. })
}

fn next(chat: &OpenChat, way: Way) -> Option<Next> {
  let held = held_waiting(chat);
  let asked_back = chat.asked_back.get_untracked();
  let rows = chat.waiting.get_untracked();
  let can_come = |row: &&Arc<Waiting>| {
    let is_of_the_person = row.script.is_none() && !row.was_planned;
    is_of_the_person && !asked_back.contains(&row.number) && !held.contains(&row.number)
  };
  let rows: Vec<_> = rows.iter().filter(can_come).cloned().collect();
  let sent = sent(chat);
  let newest = || sent.last().cloned().map(Next::Sent);
  let top = chat.editing.get_untracked();
  match (top.as_deref().map(|top| &top.what), way) {
    (Some(Edits::Waiting { before, .. }), Way::Back) => {
      let mut rows = rows.into_iter().rev();
      let row = rows.find(|row| before.contains(&row.number));
      row.map(Next::Waiting).or_else(newest)
    }
    (Some(Edits::Waiting { before, .. }), Way::Forward) => {
      let row = rows.into_iter().find(|row| !before.contains(&row.number));
      Some(row.map_or(Next::Before, Next::Waiting))
    }
    (Some(Edits::Sent { place }), Way::Back) => {
      let mut earlier = sent.iter().rev().filter(|sent| sent.place < *place);
      earlier.next().cloned().map(Next::Sent)
    }
    (Some(Edits::Sent { place }), Way::Forward) => {
      let later = sent.iter().find(|sent| sent.place > *place).cloned();
      let row = || rows.into_iter().next().map(Next::Waiting);
      Some(later.map(Next::Sent).or_else(row).unwrap_or(Next::Before))
    }
    (Some(Edits::Earlier { .. } | Edits::Planned { .. }) | None, Way::Back) => {
      rows.into_iter().next_back().map(Next::Waiting).or_else(newest)
    }
    (Some(Edits::Earlier { .. } | Edits::Planned { .. }) | None, Way::Forward) => None,
  }
}

/// The oldest one first.
fn sent(chat: &OpenChat) -> Vec<Sent> {
  let mut all: Vec<_> = chat
    .lines
    .with_untracked(|lines| lines.iter().filter_map(|line| Sent::of(line)).collect());
  chat
    .own::<TakenBack>(Key::Entry(0))
    .with_untracked(|taken| all.extend(taken.0.iter().cloned()));
  all.sort_by_key(|sent| sent.place);
  // Of several that are the same the last one stays.
  all.reverse();
  all.dedup_by(|earlier, later| earlier.text == later.text && earlier.pictures.is_same(&later.pictures));
  all.reverse();
  all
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

/// Those that stand before it in the queue, also the ones that are in the box, which has no row for them.
pub fn stand_before(chat: &OpenChat, number: u64) -> BTreeSet<u64> {
  let rows = chat.waiting.get_untracked();
  let rows = rows.iter().map(|row| row.number);
  let mut before: BTreeSet<_> = rows.take_while(|row| *row != number).collect();
  for editing in all_edited(chat) {
    if let Edits::Waiting { row, before: its, .. } = &editing.what
      && row.number != number
    {
      match its.contains(&number) {
        true => before.remove(&row.number),
        false => before.insert(row.number),
      };
    }
  }
  before
}

fn brings(chat: &OpenChat, row: Arc<Waiting>, way: Way) {
  let under = chat.own::<Under>(Key::Entry(0));
  let (own, was_in_box, number) = (chat.clone(), in_box(chat), row.number);
  let before = stand_before(chat, number);
  under.update(|under| under.awaits = Some(number));
  chat.take_out(number, move |taken| {
    match taken {
      Ok(Some(taken)) if has_gone_on(&own, number, &was_in_box) => own.put_back(row, taken),
      Ok(Some(taken)) => {
        forget_all_refused(&own);
        let draft = Draft::of(taken.message.clone());
        comes_to_stand(&own, &draft, way);
        let what = |chosen_before| Edits::Waiting {
          row,
          before,
          taken: taken.into(),
          chosen_before,
        };
        comes_into_the_box(&own, Some((draft, Box::new(what))));
      }
      Ok(None) => says_who_has_it(&own, &row),
      Err(refusal) => own.refused.set(Some(refusal.into())),
    }
    under.update(|under| {
      under.awaits.take_if(|awaits| *awaits == number);
    });
  });
}

fn brings_a_copy(desk: &Desk, chat: &OpenChat, sent: Sent, way: Way) {
  let copies = chat.own::<Copies>(Key::Entry(0));
  let known = copies.with_untracked(|Copies(all)| all.get(&sent.place).cloned());
  let is_new = known.is_none();
  let draft = known.unwrap_or_else(|| {
    let pictures = match &sent.pictures {
      Pictures::Kept(_) => Arc::default(),
      Pictures::Here(pictures) => pictures.clone(),
    };
    let draft = Draft::new(sent.text.clone(), pictures);
    draft.picked.set(sent.command.clone());
    draft
  });
  if is_new {
    copies.update(|Copies(all)| _ = all.insert(sent.place, draft.clone()));
  }
  comes_to_stand(chat, &draft, way);
  let place = sent.place;
  comes_into_the_box(chat, Some((draft, Box::new(move |_| Edits::Sent { place }))));
  if let (true, Pictures::Kept(pictures)) = (is_new, &sent.pictures) {
    let attaching = Attaching {
      desk: desk.clone(),
      chat: chat.clone(),
    };
    attaching.kept_with_a_message(pictures);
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

/// Before the choice of the agent is again what it was.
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
  let Edits::Waiting { row, taken, .. } = &editing.what else {
    return;
  };
  change(&Queue::of(chat), |queue| queue.forgets(&editing.draft));
  match changed {
    Changed::No => chat.put_back(row.clone(), (**taken).clone()),
    Changed::Yes(now) => chat.put_back_changed(row.clone(), *now),
    Changed::IsEmpty => is_taken_back(chat, editing),
  }
}

/// With its words as they were last, or as they were before if none is left.
pub fn is_taken_back(chat: &OpenChat, editing: &Editing) {
  let Edits::Waiting { taken, .. } = &editing.what else {
    return;
  };
  let now = &editing.draft;
  let is_empty = now.text.with_untracked(|text| text.trim().is_empty())
    && now.pictures.with_untracked(|pictures| pictures.is_empty());
  let as_it_was = Draft::of(taken.message.clone());
  let last = if is_empty { &as_it_was } else { now };
  let entry = chat.lines.with_untracked(|lines| {
    let entries = lines.iter().filter_map(|line| match line.key {
      Key::Entry(number) => Some(number),
      _ => None,
    });
    entries.max().unwrap_or_default()
  });
  chat.own::<TakenBack>(Key::Entry(0)).update(|TakenBack(all)| {
    all.push(Sent {
      place: (entry, all.len() + 1),
      text: last.text.get_untracked(),
      command: last.picked.get_untracked(),
      pictures: Pictures::Here(last.pictures.get_untracked()),
    });
  });
}

impl OpenChat {
  /// Nobody else has it, so the chat is not let go of then.
  pub fn has_taken_back(&self) -> bool {
    let taken = self.own::<TakenBack>(Key::Entry(0));
    taken.with_untracked(|TakenBack(all)| !all.is_empty())
  }

  /// To where it was in what stands in the box now, if the Up key has led away from that.
  pub fn caret_goes_back(&self) {
    let left_at: Signal<Option<usize>> = self.in_box_untracked().left_at;
    if let Some(caret) = left_at.get_untracked() {
      set(&left_at, None);
      self.caret.set(Some(caret));
    }
  }
}
