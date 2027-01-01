use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use lurq::app::ctx::{Ctx, FrameCallback};
use lurq::app::events::ScrollEvent;
use lurq::components::VirtualizedList;
use lurq::core::{ElementRef, Signal};
use simpleharness_ui::at_work::AtWork;
use simpleharness_ui::controls::scrolled::{NEAR, Scrolled, WheelWithin};
use simpleharness_ui::motion::{Folding, FoldingNow, LEAST, LONGEST, Shown, ShownNow, WayToTheEnd};
use simpleharness_ui::signals::set;

use crate::chat::at_work::OpenSteps;
use crate::known::lock;
use crate::story::Key;

/// As much as is free below the last block at the end. The button that leads there is lower.
const BELOW_WHAT_OPENS: f32 = 72.0;

/// So often lurq lays a frame out again before it paints it.
const LAID_OUT_AGAIN: u8 = 4;

#[derive(Clone)]
pub struct Reading(Arc<Inner>);

struct Inner {
  scrolled: Scrolled,
  is_away: Signal<bool>,
  last_seen_answer: Signal<Option<u64>>,
  room: Signal<f32>,
  laid_out_room: ElementRef,
  room_above: Signal<f32>,
  within: WheelWithin,
  turned: Mutex<Option<Turned>>,
  turns: Signal<u64>,
  placed: Signal<u64>,
  frames: Mutex<Option<FrameCallback>>,
  kept: Mutex<Kept>,
  plan_seen: ShownNow,
}

struct Kept {
  heights: HashMap<Key, f32>,
  rows: HashMap<String, Row>,
  rows_so_far: u64,
  stays: Option<RowInView>,
  y: f32,
  is_at_end: bool,
  opened: Option<Opened>,
  words: HashMap<u64, WordsCome>,
  beside_words: HashMap<Key, f32>,
  folded: Option<Folded>,
  glides: Option<Glides>,
  opens: HashMap<Key, u64>,
  opened_so_far: u64,
  work: Option<WorkShown>,
  work_goes: Option<(String, WorkGoes)>,
  under_opens: Option<(String, f32)>,
}

#[derive(Clone)]
pub struct WorkShown {
  pub line: AtWork,
  pub steps: OpenSteps,
  pub folding: FoldingNow,
}

pub struct WorkGoes {
  pub work: WorkShown,
  pub high: f32,
  pub steps: Folding,
}

#[derive(Clone, Copy)]
enum Turned {
  By(f32),
  /// A notch glides, and further ones add to where it is going.
  Glides(f32),
}

#[derive(Clone)]
struct Opened {
  step: ElementRef,
  thought: Option<u64>,
  height: f32,
}

#[derive(Clone)]
pub struct WordsCome {
  /// Until they are measured, or each part of them that is scrolled into view would open.
  pub from: Option<Shown>,
  pub now: ShownNow,
  pub are_above_the_work: bool,
}

impl Kept {
  fn beside(&self, part: &Key) -> f32 {
    self.beside_words.get(part).copied().unwrap_or_default()
  }
}

struct Row {
  element: ElementRef,
  number: u64,
}

pub struct RowInView {
  pub name: String,
  pub below_the_edge: f32,
  tries_left: u8,
}

struct Folded {
  what: ElementRef,
  ended_at: f32,
  left: Duration,
  /// What has scrolled between two frames is a person, and nothing holds them back.
  y: f32,
}

struct Glides {
  way: WayToTheEnd,
  begins: Option<Begins>,
  /// Where the last layout has left it: what has scrolled since then is a person.
  y: f32,
}

/// How high the last lines are is only estimated until they are laid out, and one view before the end could be past it.
struct Begins {
  not_above: f32,
  is_under_way: bool,
  tries_left: u8,
}

impl PartialEq for Reading {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Default for Reading {
  fn default() -> Self {
    let scrolled = Scrolled::default();
    scrolled.scroll.set_sticks_to_end(true);
    scrolled.scroll.scroll_to_bottom_pending();
    Self(Arc::new(Inner {
      scrolled,
      is_away: Signal::new(false),
      last_seen_answer: Signal::new(None),
      room: Signal::new(0.0),
      laid_out_room: ElementRef::new(),
      room_above: Signal::new(0.0),
      within: WheelWithin::default(),
      turned: Mutex::default(),
      turns: Signal::new(0),
      placed: Signal::new(0),
      frames: Mutex::default(),
      kept: Mutex::new(Kept {
        heights: HashMap::new(),
        rows: HashMap::new(),
        rows_so_far: 0,
        stays: None,
        y: 0.0,
        is_at_end: true,
        opened: None,
        words: HashMap::new(),
        beside_words: HashMap::new(),
        folded: None,
        glides: None,
        opens: HashMap::new(),
        opened_so_far: 0,
        work: None,
        work_goes: None,
        under_opens: None,
      }),
      plan_seen: ShownNow::from(Shown::whole(0.0)),
    }))
  }
}

impl Reading {
  pub fn scrolled(&self) -> &Scrolled {
    &self.0.scrolled
  }

  pub fn is_away(&self) -> &Signal<bool> {
    &self.0.is_away
  }

  pub fn last_seen_answer(&self) -> &Signal<Option<u64>> {
    &self.0.last_seen_answer
  }

  pub fn covered_below(&self) -> &Signal<f32> {
    &self.scrolled().covered_below
  }

  /// Below the last line, for a chat that got shorter: without it all that one reads would be pushed down.
  pub fn room(&self) -> &Signal<f32> {
    &self.0.room
  }

  /// lurq counts it as high as it was laid out last, also while its row is not built.
  pub fn laid_out_room(&self) -> &ElementRef {
    &self.0.laid_out_room
  }

  /// Above the first line, for a row that had more above it than is there now.
  pub fn room_above(&self) -> &Signal<f32> {
    &self.0.room_above
  }

  pub fn within(&self) -> &WheelWithin {
    &self.0.within
  }

  /// For what lies over the lines and not within them, which would not hear a wheel that turns there. Whether something in it
  /// scrolls instead is known only after this.
  pub fn hears_wheel(&self) -> impl Fn(ScrollEvent) + Send + Sync + 'static {
    let reading = self.clone();
    move |event: ScrollEvent| {
      if event.delta_y == 0.0 {
        return;
      }
      reading.0.within.turns();
      let mut turned = lock(&reading.0.turned);
      *turned = Some(match (*turned, event.notched) {
        (Some(Turned::By(by)), false) => Turned::By(by - event.delta_y),
        (_, false) => Turned::By(-event.delta_y),
        (Some(Turned::Glides(to)), true) => Turned::Glides(to - event.delta_y),
        (_, true) => Turned::Glides(reading.scrolled().scroll.scroll_target().1 - event.delta_y),
      });
      drop(turned);
      reading.0.turns.update(|turns| *turns += 1);
    }
  }

  /// In a render, for only there lurq lets something glide.
  pub fn goes_with_the_wheel(&self, ctx: &Ctx) {
    self.0.turns.get();
    let turned = lock(&self.0.turned).take();
    let scroll = &self.scrolled().scroll;
    let turned = turned.filter(|_| !self.0.within.is_taken());
    if turned.is_some() {
      self.stops_gliding();
    }
    match turned {
      Some(Turned::By(by)) => scroll.scroll_by(0.0, by),
      Some(Turned::Glides(to)) => ctx.scroll_state_to(scroll, 0.0, to),
      None => {}
    }
  }

  pub fn list<'c, T>(&self, ctx: &'c mut Ctx, lines: &Arc<Vec<T>>) -> VirtualizedList<'c, T> {
    self.scrolled().list(ctx, lines)
  }

  pub fn to_the_end(&self) {
    set(&self.0.room, 0.0);
    set(&self.0.room_above, 0.0);
    let scroll = &self.scrolled().scroll;
    let mut kept = self.lock();
    // Without the room the lines change, and no row that is in view until then may be kept there.
    kept.stays = None;
    kept.glides = None;
    kept.is_at_end = true;
    if kept.opened.is_none() {
      scroll.set_sticks_to_end(true);
    }
    scroll.scroll_to_bottom_pending();
  }

  pub fn glides_to_the_end(&self, moves: bool) {
    let left = -self.missing_below();
    if !moves || left <= NEAR {
      self.to_the_end();
      return;
    }
    let scroll = &self.scrolled().scroll;
    let mut kept = self.lock();
    if kept.glides.is_some() {
      return;
    }
    (kept.opened, kept.folded, kept.stays) = (None, None, None);
    scroll.set_sticks_to_end(true);
    let y = scroll.scroll_y();
    scroll.set_scroll(scroll.scroll_x(), y);
    // What lies further up is neither built nor waited for.
    let begins = (left > scroll.viewport_height()).then_some(Begins {
      not_above: y,
      is_under_way: false,
      tries_left: LAID_OUT_AGAIN,
    });
    kept.glides = Some(Glides {
      way: WayToTheEnd::default(),
      begins,
      y,
    });
    drop(kept);
    self.0.placed.update(|times| *times += 1);
    if let Some(frames) = &*lock(&self.0.frames) {
      frames.start();
    }
  }

  /// In the first layout it stands at the end, so that the last lines are measured.
  fn begins_to_glide(&self) {
    let scroll = &self.scrolled().scroll;
    let mut kept = self.lock();
    let Some(glides) = &mut kept.glides else { return };
    let Some(begins) = glides.begins.as_mut().filter(|begins| begins.is_under_way) else {
      return;
    };
    let y = scroll.scroll_y();
    let to = (y - self.missing_below() - scroll.viewport_height()).max(begins.not_above);
    if (to - y).abs() <= NEAR || begins.tries_left == 0 {
      glides.begins = None;
      return;
    }
    begins.tries_left -= 1;
    scroll.set_scroll(scroll.scroll_x(), to);
    drop(kept);
    self.0.placed.update(|times| *times += 1);
  }

  pub fn placed(&self) -> &Signal<u64> {
    &self.0.placed
  }

  pub fn stops_gliding(&self) {
    self.lock().glides = None;
  }

  fn glides_on(&self, time: Duration) -> bool {
    let scroll = &self.scrolled().scroll;
    let mut kept = self.lock();
    let Some(glides) = &mut kept.glides else { return false };
    let (y, goes_to) = (scroll.scroll_y(), scroll.scroll_target().1);
    if scroll.is_dragging() || (y - glides.y).abs() > NEAR / 2.0 || goes_to != y {
      kept.glides = None;
      return false;
    }
    if let Some(begins) = &mut glides.begins {
      // Not at the press: a key before this frame could not take it back.
      if !begins.is_under_way {
        begins.is_under_way = true;
        scroll.scroll_to_bottom_pending();
      }
      return true;
    }
    let left = -self.missing_below();
    let Some(still_left) = glides.way.passes(time).filter(|_| left > 0.0) else {
      drop(kept);
      self.to_the_end();
      return false;
    };
    scroll.scroll_by(0.0, left * (1.0 - still_left));
    glides.y = scroll.scroll_y();
    true
  }

  pub fn measured(&self, line: Key, height: f32) {
    let mut kept = self.lock();
    if let Key::Thought(of, _) = &line
      && let Some(words) = kept.words.get_mut(of)
    {
      words.from = None;
    }
    kept.opens.remove(&line);
    kept.heights.insert(line, height);
  }

  /// Until it is measured, or it would open once more when it is scrolled into view.
  pub fn row_opens(&self, line: Key) {
    let mut kept = self.lock();
    kept.opened_so_far += 1;
    let number = kept.opened_so_far;
    kept.opens.insert(line, number);
    kept.heights.insert(line, LEAST);
  }

  pub fn opening(&self, line: Key) -> Option<u64> {
    self.lock().opens.get(&line).copied()
  }

  pub fn plan_seen(&self) -> &ShownNow {
    &self.0.plan_seen
  }

  pub fn row_in_view(&self, line: Key) -> Option<f32> {
    let (row, view) = (self.row(line)?, self.scrolled().region.bounds());
    let at = row.bounds();
    let is_in_view = row.is_attached() && at.y < view.y + view.height && at.y + at.height > view.y;
    is_in_view.then_some(at.height)
  }

  pub fn work_is(&self, work: WorkShown) {
    self.lock().work = Some(work);
  }

  pub fn work_goes(&self, row_in_its_place: String) {
    let high = self.row_in_view(Key::AtWork);
    let mut kept = self.lock();
    let work = kept.work.take();
    kept.work_goes = work.zip(high).map(|(work, high)| {
      let steps = work.folding.get();
      (row_in_its_place, WorkGoes { work, high, steps })
    });
  }

  pub fn takes_the_work_that_goes(&self, name: &str) -> Option<WorkGoes> {
    let goes = self.lock().work_goes.take_if(|(place, _)| place == name)?;
    Some(goes.1)
  }

  pub fn under_opens(&self, name: String, from: f32) {
    self.lock().under_opens = Some((name, from));
  }

  pub fn takes_the_under_that_opens(&self, name: &str) -> Option<f32> {
    let opens = self.lock().under_opens.take_if(|(opens, _)| opens == name)?;
    Some(opens.1)
  }

  pub fn heights(&self, tells: impl FnOnce(&HashMap<Key, f32>)) {
    tells(&self.lock().heights);
  }

  /// With another height than it had, a line that is not built yet would move all that stands below it.
  pub fn height(&self, line: Key) -> Option<f32> {
    self.lock().heights.get(&line).copied()
  }

  pub fn comes_back(&self) {
    let mut kept = self.lock();
    kept.opened = None;
    kept.opens.clear();
    kept.work_goes = None;
    kept.under_opens = None;
    kept.rows.clear();
    kept.stays = None;
    let was_on_its_way = kept.glides.is_some();
    drop(kept);
    self.scrolled().scroll.set_sticks_to_end(true);
    if was_on_its_way {
      self.to_the_end();
    }
  }

  /// What is opened at the end would push its own line away from under the pointer. So nothing moves then but what has to,
  /// for it to be seen. An output or a picture can come some time after it was opened, and is seen as well.
  pub fn opens(&self, step: &ElementRef) {
    self.follows(step, None);
  }

  /// For what is long, and is read on from where it was cut: at the end of a chat one stays there, and else nothing scrolls.
  pub fn opens_below(&self) {
    let mut kept = self.lock();
    kept.opened = None;
    kept.folded = None;
    kept.glides = None;
    drop(kept);
    self.scrolled().scroll.set_sticks_to_end(true);
  }

  pub fn opens_thought(&self, step: &ElementRef, thought: u64, from: Option<Shown>) {
    self.folds_thought(thought);
    if let Some(from) = from {
      self.words_come_from(thought, from, false);
    }
    self.follows(step, Some(thought));
  }

  pub fn words_come_from(&self, thought: u64, from: Shown, are_above_the_work: bool) {
    let words = WordsCome {
      from: Some(from),
      now: ShownNow::from(from),
      are_above_the_work,
    };
    self.lock().words.insert(thought, words);
  }

  pub fn words_come(&self, thought: u64) -> Option<WordsCome> {
    self.lock().words.get(&thought).cloned()
  }

  pub fn folds_thought(&self, thought: u64) {
    let is_of_it = |key: &Key| matches!(key, Key::Thought(of, _) if *of == thought);
    let mut kept = self.lock();
    kept.heights.retain(|key, _| !is_of_it(key));
    kept.words.remove(&thought);
    kept.beside_words.retain(|key, _| !is_of_it(key));
  }

  fn follows(&self, step: &ElementRef, thought: Option<u64>) {
    let scroll = &self.scrolled().scroll;
    scroll.set_sticks_to_end(false);
    // lurq also stays where it was asked to go, until it is asked for something else.
    scroll.set_scroll_pending(0.0, scroll.scroll_y());
    let mut kept = self.lock();
    kept.glides = None;
    kept.y = scroll.scroll_y();
    kept.opened = Some(Opened {
      step: step.clone(),
      thought,
      height: step.height(),
    });
  }

  /// For what is folded at its end: that stays where it was pressed, or all of it could be gone above the view.
  pub fn stays(&self, what: &ElementRef, moves: bool) {
    if !what.is_attached() {
      return;
    }
    self.stops_gliding();
    self.lock().folded = Some(Folded {
      what: what.clone(),
      ended_at: what.y() + what.height(),
      left: if moves { LONGEST } else { Duration::ZERO },
      y: self.scrolled().scroll.scroll_y(),
    });
    if let Some(frames) = lock(&self.0.frames).as_ref().filter(|_| moves) {
      frames.start();
    }
  }

  pub fn hears_frames(&self, ctx: &mut Ctx) {
    let reading = Arc::downgrade(&self.0);
    let frames = ctx.on_frame(move |frame| {
      let reading = reading.upgrade().map(Self);
      reading.is_some_and(|reading| {
        let holds = reading.still_holds(frame.delta);
        reading.glides_on(frame.delta) || holds
      })
    });
    frames.cancel();
    *lock(&self.0.frames) = Some(frames);
  }

  fn still_holds(&self, time: Duration) -> bool {
    let y = self.scrolled().scroll.scroll_y();
    let mut kept = self.lock();
    let Some(folded) = &mut kept.folded else { return false };
    if folded.left.is_zero() || (y - folded.y).abs() > NEAR / 2.0 {
      kept.folded = None;
      return false;
    }
    folded.left = folded.left.saturating_sub(time);
    true
  }

  /// Less than nothing where the row before has a part of the room above them.
  pub fn has_beside_its_words(&self, part: Key, room: f32) {
    self.lock().beside_words.insert(part, room);
  }

  pub fn words_shown(&self, thought: u64) -> Shown {
    let kept = self.lock();
    let come = kept.words.get(&thought);
    let now = come.map(|words| words.now.get());
    if let Some(now) = now.filter(|_| come.is_some_and(|words| words.from.is_some())) {
      return now;
    }
    let heights = kept.heights.iter();
    let own = heights.filter(|(key, _)| matches!(key, Key::Thought(of, _) if *of == thought));
    let own = own.map(|(key, height)| height - kept.beside(key));
    Shown {
      high: own.sum(),
      seen: now.map_or(1.0, |now| now.seen),
    }
  }

  /// The number is for [`Self::row_leaves`].
  pub fn row_comes(&self, name: String, element: &ElementRef) -> u64 {
    let mut kept = self.lock();
    kept.rows_so_far += 1;
    let number = kept.rows_so_far;
    let element = element.clone();
    kept.rows.insert(name, Row { element, number });
    number
  }

  pub fn row(&self, line: Key) -> Option<ElementRef> {
    let kept = self.lock();
    Some(kept.rows.get(&line.to_string())?.element.clone())
  }

  /// By its number, for a row with the same name can have come by then.
  pub fn row_leaves(&self, name: &str, number: u64) {
    let mut kept = self.lock();
    if kept.rows.get(name).is_some_and(|row| row.number == number) {
      kept.rows.remove(name);
    }
  }

  /// From the topmost one down. None at the end, which has the view stay there, nor on the way to it, nor while something else is
  /// put in place.
  pub fn rows_in_view(&self) -> Vec<RowInView> {
    let kept = self.lock();
    if kept.is_at_end || kept.glides.is_some() || kept.folded.is_some() || kept.stays.is_some() {
      return Vec::new();
    }
    let view = self.scrolled().region.bounds();
    let rows = kept.rows.iter().filter(|(_, row)| row.element.is_attached());
    let rows = rows.map(|(name, row)| (name, row.element.bounds()));
    let in_view = rows.filter(|(_, row)| row.y < view.y + view.height && row.y + row.height > view.y);
    let mut rows: Vec<_> = in_view
      .map(|(name, row)| RowInView {
        name: name.clone(),
        below_the_edge: row.y - view.y,
        tries_left: 2,
      })
      .collect();
    rows.sort_by(|one, other| one.below_the_edge.total_cmp(&other.below_the_edge));
    rows
  }

  /// Before the lines change: enough for all that can be folded, until it is known how much the row that stays needs.
  pub fn makes_room(&self) {
    let kept = self.lock();
    if kept.is_at_end || kept.glides.is_some() {
      return;
    }
    drop(kept);
    let scroll = &self.scrolled().scroll;
    scroll.set_sticks_to_end(false);
    let room = self.0.room.get_untracked().max(scroll.viewport_height());
    set(&self.0.room, room);
  }

  pub fn keeps_in_place(&self, row: RowInView) {
    self.lock().stays = Some(row);
  }

  /// Before the lines are laid out, or those around the row would not be built. `top` is where it will stand among them, as
  /// far as their heights are known.
  pub fn goes_to(&self, row: &RowInView, top: f32) {
    let scroll = &self.scrolled().scroll;
    scroll.set_scroll_pending(scroll.scroll_x(), top - row.below_the_edge);
  }

  /// Whether it stands there. The new room is a part of the lines only in the layout after the first.
  fn puts_back_in_place(&self) -> bool {
    let mut kept = self.lock();
    let Some(stays) = kept.stays.take() else { return true };
    let Some(row) = kept.rows.get(&stays.name) else {
      return true;
    };
    let (now, height) = (row.element.y(), row.element.height());
    let scroll = &self.scrolled().scroll;
    let y = scroll.scroll_y() + now - self.scrolled().region.y() - stays.below_the_edge;
    if y < 0.0 && stays.tries_left > 0 {
      scroll.set_scroll_pending(scroll.scroll_x(), 0.0);
      kept.stays = Some(RowInView {
        tries_left: stays.tries_left - 1,
        ..stays
      });
      // The lines are put together anew at once, and ask for the heights.
      drop(kept);
      self.0.room_above.update(|room| *room -= y);
      return false;
    }
    let is_short = y > scroll.content_height() - scroll.viewport_height();
    // An open line at work can stand so far above the edge that nothing of it is in view once it is folded.
    if is_short && stays.below_the_edge + height <= 0.0 {
      drop(kept);
      self.to_the_end();
    } else if is_short && stays.tries_left > 0 {
      scroll.set_scroll_pending(scroll.scroll_x(), y);
      kept.stays = Some(RowInView {
        tries_left: stays.tries_left - 1,
        ..stays
      });
      return false;
    } else if y != scroll.scroll_y() {
      scroll.set_scroll(scroll.scroll_x(), y);
    }
    true
  }

  fn missing_below(&self) -> f32 {
    let scroll = &self.scrolled().scroll;
    let ends_at = scroll.content_height() - self.0.laid_out_room.height();
    scroll.scroll_y() + scroll.viewport_height() - ends_at
  }

  fn takes_room_back(&self, missing: f32) {
    let room = self.0.room.get_untracked();
    if room == 0.0 {
      return;
    }
    let needed = missing.clamp(0.0, room);
    set(&self.0.room, needed);
    if needed == 0.0 && self.lock().opened.is_none() {
      self.scrolled().scroll.set_sticks_to_end(true);
    }
  }

  /// Once one has scrolled past it. lurq keeps what is in view in its place, but would stop where the wheel still glides.
  fn takes_room_above_back(&self) {
    let (scroll, room) = (&self.scrolled().scroll, self.0.room_above.get_untracked());
    let y = scroll.scroll_y();
    if room > 0.0 && y >= room && scroll.scroll_target().1 == y {
      set(&self.0.room_above, 0.0);
    }
  }

  /// lurq itself does not stay at the end if all has fitted before.
  pub fn settle(&self) {
    let scroll = &self.scrolled().scroll;
    let has_revealed = self.follows_what_was_opened();
    let is_in_place = self.puts_back_in_place();
    self.keeps_the_end_of_what_was_folded();
    self.begins_to_glide();
    let missing = self.missing_below();
    if is_in_place {
      self.takes_room_back(missing);
      self.takes_room_above_back();
    }
    let (y, goes_to) = (scroll.scroll_y(), scroll.scroll_target().1);
    let left = -missing;
    let (is_at_end, is_left_behind) = {
      let mut kept = self.lock();
      let goes_up = goes_to.min(y) < kept.y - NEAR / 2.0;
      if let Some(glides) = &mut kept.glides {
        glides.y = y;
      }
      let is_left_behind = !has_revealed && kept.glides.is_none() && kept.is_at_end && left > NEAR && !goes_up;
      kept.y = y;
      kept.is_at_end = left <= NEAR || is_left_behind;
      (kept.is_at_end, is_left_behind)
    };
    if is_left_behind {
      self.to_the_end();
    }
    set(&self.0.is_away, !is_at_end);
  }

  fn keeps_the_end_of_what_was_folded(&self) {
    let Some(folded) = self.lock().folded.take() else {
      return;
    };
    let (what, scroll) = (&folded.what, &self.scrolled().scroll);
    let by = what.y() + what.height() - folded.ended_at;
    if by != 0.0 {
      scroll.set_scroll(0.0, scroll.scroll_y() + by);
    }
    if !folded.left.is_zero() && what.is_attached() {
      let y = scroll.scroll_y();
      self.lock().folded = Some(Folded { y, ..folded });
    }
  }

  /// Until somebody scrolls or folds it again.
  fn follows_what_was_opened(&self) -> bool {
    let scroll = &self.scrolled().scroll;
    let mut kept = self.lock();
    let Some(Opened {
      step,
      thought,
      height: was,
    }) = kept.opened.clone()
    else {
      return false;
    };
    let words = kept.heights.iter().filter_map(|(key, height)| match key {
      Key::Thought(of, _) if Some(*of) == thought => {
        // While it opens, what was measured is that of the layout before.
        let row = kept.rows.get(&key.to_string()).filter(|row| row.element.is_attached());
        let height = row.map_or(*height, |row| row.element.height());
        Some(height - kept.beside(key))
      }
      _ => None,
    });
    let words = words.reduce(|all, height| all + height);
    let height = step.height() + words.unwrap_or_default();
    let moved = |y: f32| (y - kept.y).abs() > NEAR / 2.0;
    let has_moved = moved(scroll.scroll_y()) || moved(scroll.scroll_target().1);
    if has_moved || height < was || !step.is_attached() {
      kept.opened = None;
      drop(kept);
      scroll.set_sticks_to_end(true);
      return false;
    }
    kept.opened = Some(Opened {
      step: step.clone(),
      thought,
      height,
    });
    // The rows of a thought are measured only after this has run for the layout they came with.
    let is_to_come = thought.is_some() && words.is_none();
    let has_grown = height > was;
    drop(kept);
    if has_grown {
      self.reveal(&step, height);
    }
    has_grown || is_to_come
  }

  fn reveal(&self, step: &ElementRef, height: f32) {
    let Scrolled {
      scroll,
      region,
      covered_below,
    } = self.scrolled();
    let (step, view) = (step.bounds(), region.bounds());
    let below = step.y + height + BELOW_WHAT_OPENS + covered_below.get_untracked() - view.y - view.height;
    let by = below.min(step.y - view.y);
    if by > 0.0 {
      scroll.set_scroll(0.0, scroll.scroll_y() + by);
    }
  }

  fn lock(&self) -> MutexGuard<'_, Kept> {
    lock(&self.0.kept)
  }
}
