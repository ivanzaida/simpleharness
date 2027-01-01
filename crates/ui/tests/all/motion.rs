use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, ScrollVertical, Text};
use lurq::core::{ElementRect, ElementRef, ElementRefMut, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::at_work::{self as drawn, AtWork, Does};
use simpleharness_ui::explained::Explained;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::{
  FOLDS, GOES, LEAST, LINE_GROWS, LONGEST, OPENS, PASSES_OVER, Shift, Shown, Slides, TAKES_A_PLACE, come_and_go,
  comes_behind, fades_away, fades_in_place, folds_away, glides, grows, reaches, room_above, room_beside, takes_a_place,
  unfolds,
};
use simpleharness_ui::plan::{self, Plan, PlanState, PlanStep};
use simpleharness_ui::step::{Opens, State, Word, step};
use simpleharness_ui::theme::Space;

use crate::support::Screen;

const SIZE: (u32, u32) = (400, 600);
const SECOND: Duration = Duration::from_secs(1);
const ALL: Dimension = Dimension::Pct(100.0);
const HIGH: f32 = 104.0;
const LESS: f32 = 60.0;
const BAR: f32 = 20.0;
const GAP: f32 = 8.0;
const SCALES: [f32; 3] = [1.0, 1.25, 1.5];

fn bar(id: &str, high: f32) -> Element {
  Column::new()
    .id(id)
    .width(ALL)
    .height(high)
    .child(Text::new(id).id(format!("{id}-text")))
    .into()
}

fn between<T, D>(size: (u32, u32), first: T, draws: D) -> (Screen, Signal<T>)
where
  T: Clone + Send + Sync + 'static,
  D: Fn(&mut Ctx, T) -> Element + Send + Sync + 'static,
{
  let now = Signal::new(first);
  let shown = now.clone();
  let mut screen = Screen::of(size, move |ctx| {
    let now = shown.get();
    Column::new()
      .width(ALL)
      .child(bar("above", BAR))
      .child(draws(ctx, now))
      .child(bar("below", BAR))
      .into()
  });
  screen.settle();
  screen.hold_still();
  (screen, now)
}

fn opens(first: bool) -> (Screen, Signal<bool>) {
  between(SIZE, first, |_, is_open| {
    unfolds("it", is_open.then(|| bar("inside", HIGH))).above(GAP).into()
  })
}

fn turns<T: Clone + Send + Sync + 'static>(screen: &mut Screen, now: &Signal<T>, to: T) {
  now.set(to);
  screen.turn();
  screen.after(Duration::ZERO);
}

fn room_between(screen: &mut Screen) -> f32 {
  screen.bounds("below").y - screen.bounds("above").y - BAR
}

/// Also of what is on its way out, and has no name any more.
fn seen_between(screen: &mut Screen) -> f32 {
  let (from, to) = (BAR, screen.bounds("below").y);
  let list = screen.drawn();
  let letters = list.glyphs.iter().filter(|glyph| (from..to).contains(&glyph.y));
  let seen = letters.map(|glyph| {
    let around = list.layers.iter();
    let around = around.filter(|layer| (layer.start_order..layer.end_order).contains(&glyph.order));
    glyph.color[3] * around.map(|layer| layer.opacity).product::<f32>()
  });
  seen.fold(0.0, f32::max)
}

fn is_on_its_way(now: f32, from: f32, to: f32) -> bool {
  let (least, most) = (from.min(to), from.max(to));
  now > least + 1.0 && now < most - 1.0
}

#[test]
fn motion_takes_no_longer_than_the_rules_say() {
  let all = [GOES, LINE_GROWS, PASSES_OVER, FOLDS, OPENS, TAKES_A_PLACE, LONGEST];
  assert_eq!(all.map(|time| time.as_millis()), [100, 120, 120, 140, 160, 200, 240],);
}

#[test]
fn motion_opens_and_folds_what_unfolds() {
  let (mut screen, now) = opens(false);
  assert_eq!(room_between(&mut screen), 0.0);
  for (is_open, lasts, from, to) in [(true, OPENS, 0.0, HIGH + GAP), (false, FOLDS, HIGH + GAP, 0.0)] {
    turns(&mut screen, &now, is_open);
    assert_eq!(room_between(&mut screen), from, "it only begins");
    screen.after(lasts / 2);
    let half = room_between(&mut screen);
    assert!(is_on_its_way(half, from, to), "{half} after half the time");
    screen.after(lasts / 2);
    assert_eq!(room_between(&mut screen), to);
    screen.after(Duration::ZERO);
    assert_eq!(screen.bounds("above").y, 0.0);
    assert_eq!(screen.shows("inside"), is_open);
  }
}

#[test]
fn motion_of_what_unfolds_takes_the_time_of_what_it_goes_along_with() {
  let (mut screen, now) = between(SIZE, (false, GOES), |_, (is_open, lasts)| {
    let inside = is_open.then(|| bar("inside", HIGH));
    unfolds("it", inside).within(Some(lasts)).into()
  });
  for (is_open, lasts) in [
    (true, GOES),
    (false, TAKES_A_PLACE),
    (true, TAKES_A_PLACE),
    (false, GOES),
  ] {
    let (from, to) = if is_open { (0.0, HIGH) } else { (HIGH, 0.0) };
    turns(&mut screen, &now, (is_open, lasts));
    assert_eq!(room_between(&mut screen), from, "it only begins");
    screen.after(lasts / 2);
    let half = room_between(&mut screen);
    assert!(is_on_its_way(half, from, to), "{half} after half of {lasts:?}");
    screen.after(lasts / 2);
    assert_eq!(room_between(&mut screen), to);
    if is_open {
      assert_eq!(screen.seen("inside-text"), 1.0, "all is seen after {lasts:?}");
    }
    screen.after(Duration::ZERO);
  }
}

#[test]
fn motion_of_what_unfolds_turns_round_from_where_it_is() {
  let (mut screen, now) = opens(false);
  turns(&mut screen, &now, true);
  screen.after(OPENS / 2);
  let before = room_between(&mut screen);
  let seen = seen_between(&mut screen);
  turns(&mut screen, &now, false);
  assert_eq!(room_between(&mut screen), before);
  let begins = seen_between(&mut screen);
  assert!(seen < 0.95 && (begins - seen).abs() < 0.05, "{seen}, then {begins}");
  screen.after(FOLDS / 2);
  let folding = room_between(&mut screen);
  assert!(is_on_its_way(folding, 0.0, before), "{folding} of {before}");
  turns(&mut screen, &now, true);
  assert_eq!(room_between(&mut screen), folding);
  screen.after(OPENS);
  assert_eq!(room_between(&mut screen), HIGH + GAP);
  assert!(screen.is_seen("inside-text"));
}

#[test]
fn motion_leaves_nothing_of_what_folds_without_it() {
  let (mut screen, now) = between(SIZE, (true, true), |_, (is_open, moves)| {
    unfolds("it", is_open.then(|| bar("inside", HIGH))).moves(moves).into()
  });
  turns(&mut screen, &now, (false, false));
  assert_eq!(room_between(&mut screen), 0.0);
  assert!(!screen.shows("inside"));
}

fn folds_or_not(first: (bool, bool)) -> (Screen, Signal<(bool, bool)>) {
  between(SIZE, first, |_, (is_open, moves)| {
    unfolds("it", is_open.then(|| bar("inside", HIGH))).moves(moves).into()
  })
}

#[track_caller]
fn fades_as_it_folds(screen: &mut Screen, now: &Signal<(bool, bool)>) {
  turns(screen, now, (false, true));
  screen.after(GOES / 4);
  let seen = seen_between(screen);
  assert!(seen > 0.0 && seen < 1.0, "{seen}");
  screen.after(FOLDS);
  assert_eq!(seen_between(screen), 0.0);
}

#[test]
fn motion_fades_what_folds_though_it_was_there_at_once() {
  let (mut screen, now) = folds_or_not((true, false));
  fades_as_it_folds(&mut screen, &now);
  turns(&mut screen, &now, (true, false));
  assert_eq!(seen_between(&mut screen), 1.0);
  fades_as_it_folds(&mut screen, &now);
}

#[test]
fn motion_fades_what_folds_though_it_was_cut_short_as_it_opened() {
  let (mut screen, now) = folds_or_not((false, true));
  turns(&mut screen, &now, (true, true));
  screen.after(OPENS / 2);
  turns(&mut screen, &now, (true, false));
  assert_eq!((room_between(&mut screen), seen_between(&mut screen)), (HIGH, 1.0));
  screen.after(SECOND);
  fades_as_it_folds(&mut screen, &now);
}

#[test]
fn motion_of_what_was_there_at_once_turns_round_from_where_it_is() {
  let (mut screen, now) = folds_or_not((true, false));
  turns(&mut screen, &now, (false, true));
  screen.after(GOES / 4);
  let seen = seen_between(&mut screen);
  turns(&mut screen, &now, (true, true));
  let begins = seen_between(&mut screen);
  assert!((begins - seen).abs() < 0.05, "{seen}, then {begins}");
}

#[test]
fn motion_fades_what_unfolds() {
  let (mut screen, now) = opens(false);
  turns(&mut screen, &now, true);
  screen.after(Duration::from_millis(40));
  assert_eq!(screen.seen("inside-text"), 0.0, "first there has to be room");
  screen.after(Duration::from_millis(60));
  let half = screen.seen("inside-text");
  assert!(half > 0.0 && half < 1.0, "{half}");
  screen.after(Duration::from_millis(60));
  assert_eq!(screen.seen("inside-text"), 1.0);
}

#[test]
fn motion_of_what_unfolds_is_there_at_once_where_it_comes_with_all_the_rest() {
  let (mut screen, _) = opens(true);
  assert_eq!(room_between(&mut screen), HIGH + GAP);
  assert!(screen.is_seen("inside-text"));
}

#[test]
fn motion_opens_a_row_that_only_now_comes_from_the_height_of_what_it_replaces() {
  let (mut screen, now) = between(SIZE, None, |_, comes: Option<Shown>| match comes {
    Some(from) => unfolds("it", Some(bar("inside", HIGH))).comes(Some(from)).into(),
    None => Column::new().into(),
  });
  let left = Shown { high: 30.0, seen: 0.5 };
  turns(&mut screen, &now, Some(left));
  assert_eq!(room_between(&mut screen), 30.0);
  let begins = screen.seen("inside-text");
  assert!((begins - 0.5).abs() < 0.02, "{begins}");
  screen.after(OPENS / 2);
  let half = room_between(&mut screen);
  assert!(is_on_its_way(half, 30.0, HIGH), "{half}");
  screen.after(OPENS / 2);
  assert_eq!(room_between(&mut screen), HIGH);
  assert_eq!(screen.seen("inside-text"), 1.0);
}

#[test]
fn motion_opens_only_as_much_as_a_window_can_show() {
  const LONG: f32 = 9000.0;
  let (mut screen, now) = between(SIZE, false, |_, is_open| {
    unfolds("it", is_open.then(|| bar("inside", LONG))).into()
  });
  turns(&mut screen, &now, true);
  screen.after(OPENS / 2);
  let half = room_between(&mut screen);
  assert!(half > 0.0 && half <= SIZE.1 as f32, "{half}");
  screen.after(OPENS / 2);
  assert_eq!(room_between(&mut screen), LONG);
  turns(&mut screen, &now, false);
  assert!(room_between(&mut screen) <= SIZE.1 as f32);
  screen.after(FOLDS);
  assert_eq!(room_between(&mut screen), 0.0);
}

fn lines(first: f32) -> (Screen, Signal<f32>) {
  between(SIZE, first, |_, high| grows("it", bar("inside", high)).into())
}

#[test]
fn motion_goes_to_the_height_of_what_grows() {
  let (mut screen, now) = lines(LESS);
  assert_eq!(room_between(&mut screen), LESS);
  for (from, to) in [(LESS, HIGH), (HIGH, LESS)] {
    turns(&mut screen, &now, to);
    assert_eq!(room_between(&mut screen), from);
    screen.after(LINE_GROWS / 2);
    let half = room_between(&mut screen);
    assert!(is_on_its_way(half, from, to), "{half}");
    screen.after(LINE_GROWS / 2);
    assert_eq!(room_between(&mut screen), to);
  }
}

#[test]
fn motion_of_what_grows_turns_round_from_where_it_is() {
  let (mut screen, now) = lines(LESS);
  turns(&mut screen, &now, HIGH);
  screen.after(LINE_GROWS / 4);
  let before = room_between(&mut screen);
  assert!(is_on_its_way(before, LESS, HIGH), "{before}");
  turns(&mut screen, &now, LESS);
  assert_eq!(room_between(&mut screen), before);
  screen.after(LINE_GROWS);
  assert_eq!(room_between(&mut screen), LESS);
}

#[test]
fn motion_of_what_grows_takes_the_time_it_is_given_or_none() {
  let (mut screen, now) = between(SIZE, (LESS, true), |_, (high, moves)| {
    grows("it", bar("inside", high))
      .within(TAKES_A_PLACE)
      .moves(moves)
      .into()
  });
  turns(&mut screen, &now, (HIGH, true));
  screen.after(TAKES_A_PLACE / 2);
  let half = room_between(&mut screen);
  assert!(is_on_its_way(half, LESS, HIGH), "{half}");
  screen.after(TAKES_A_PLACE / 2);
  assert_eq!(room_between(&mut screen), HIGH);
  now.set((LESS, false));
  screen.turn();
  assert_eq!(room_between(&mut screen), LESS);
}

#[test]
fn motion_of_what_grows_is_at_most_a_line_behind() {
  let (mut screen, now) = between(SIZE, 0.0, |_, high| {
    grows("it", bar("inside", high)).at_most_behind(BAR, GAP).into()
  });
  for (high, behind) in [(BAR + GAP, BAR + GAP), (HIGH, BAR), (HIGH + 200.0, BAR)] {
    turns(&mut screen, &now, high);
    assert_eq!(room_between(&mut screen), high - behind);
  }
  screen.after(LINE_GROWS);
  assert_eq!(room_between(&mut screen), HIGH + 200.0);
}

#[test]
fn motion_is_none_of_the_distance_around_what_grows() {
  let (mut screen, now) = between(SIZE, (LESS, GAP), |_, (high, around)| {
    grows("it", bar("inside", high + around)).around(around).into()
  });
  turns(&mut screen, &now, (LESS, 0.0));
  assert_eq!(room_between(&mut screen), LESS);
  turns(&mut screen, &now, (HIGH, 0.0));
  screen.after(LINE_GROWS / 4);
  let before = room_between(&mut screen);
  assert!(is_on_its_way(before, LESS, HIGH), "{before}");
  turns(&mut screen, &now, (HIGH, GAP));
  assert_eq!(room_between(&mut screen), before + GAP);
  screen.after(LINE_GROWS);
  assert_eq!(room_between(&mut screen), HIGH + GAP);
}

#[test]
fn motion_opens_what_grows_from_nothing_each_time_that_it_comes() {
  let (mut screen, now) = between(SIZE, (None, HIGH), |_, (comes, high)| {
    grows("it", bar("inside", high)).only_comes().comes(comes).into()
  });
  assert_eq!(room_between(&mut screen), HIGH);
  turns(&mut screen, &now, (None, LESS));
  assert_eq!(room_between(&mut screen), LESS, "it does not come");
  for (number, high) in [(1, LESS), (2, HIGH)] {
    turns(&mut screen, &now, (Some(number), high));
    assert_eq!(room_between(&mut screen), LEAST);
    screen.after(LINE_GROWS / 2);
    let half = room_between(&mut screen);
    assert!(is_on_its_way(half, 0.0, high), "{half}");
    screen.after(LINE_GROWS / 2);
    assert_eq!(room_between(&mut screen), high);
  }
  screen.draws_in(SECOND);
  assert_eq!(screen.draws_in(SECOND), 0);
  screen.reduce_motion();
  turns(&mut screen, &now, (Some(3), LESS));
  assert_eq!(room_between(&mut screen), LESS);
}

#[test]
fn motion_fades_in_place_over_what_comes() {
  for is_still in [false, true] {
    let (mut screen, now) = between(SIZE, false, |_, goes| match goes {
      true => fades_in_place("it", bar("inside", BAR)),
      false => Column::new().into(),
    });
    if is_still {
      screen.reduce_motion();
    }
    turns(&mut screen, &now, true);
    assert_eq!(room_between(&mut screen), 0.0, "it takes no room");
    assert_eq!(screen.is_there("inside"), !is_still);
    if is_still {
      continue;
    }
    screen.after(PASSES_OVER / 2);
    // What it lies over is as bright as ever.
    let letters = screen.drawn().glyphs;
    let faint = letters
      .iter()
      .filter(|glyph| glyph.color[3] > 0.0 && glyph.color[3] < 1.0);
    assert!(faint.count() > 0);
    screen.after(PASSES_OVER / 2);
    screen.after(Duration::ZERO);
    assert!(!screen.is_there("inside"));
    screen.draws_in(SECOND);
    assert_eq!(screen.draws_in(SECOND), 0);
  }
}

const FRAME: Duration = Duration::from_millis(16);

fn wrapped(is_open: bool) -> (Screen, Signal<bool>) {
  let long = "All that is said here takes one line more once there is less room for it. ".repeat(8);
  between(SIZE, is_open, move |_, is_open| {
    let inside = is_open.then(|| Text::new(&long).id("inside").width(ALL).into());
    unfolds("it", inside).into()
  })
}

#[test]
fn motion_of_what_unfolds_goes_on_to_the_end_that_another_width_gives() {
  let (begins, goes_on) = (OPENS / 4, OPENS / 8);
  for wide in [300, 800] {
    let (mut alone, is_open) = wrapped(false);
    turns(&mut alone, &is_open, true);
    alone.after(begins);
    let alone_before = room_between(&mut alone);
    alone.after(goes_on);
    let alone_then = room_between(&mut alone);
    alone.rest();
    let alone_part = (alone_then - alone_before) / (room_between(&mut alone) - alone_before);

    let (mut screen, is_open) = wrapped(false);
    turns(&mut screen, &is_open, true);
    screen.after(begins);
    let before = room_between(&mut screen);
    screen.resize(wide, SIZE.1);
    assert_eq!(room_between(&mut screen), before, "{wide}: it stays where it is");
    let to = screen.bounds("inside").height;
    screen.after(goes_on);
    let then = room_between(&mut screen);
    assert!(is_on_its_way(then, before, to), "{wide}: {then} from {before} to {to}");
    let should = before + (to - before) * alone_part;
    assert!((then - should).abs() <= 2.0, "{wide}: {then} and not {should}");
    screen.after(OPENS - begins - goes_on);
    assert_eq!(room_between(&mut screen), to, "{wide}: it takes no longer");
    screen.draws_in(SECOND);
    assert_eq!(room_between(&mut screen), to, "{wide}");
    assert_eq!(screen.draws_in(SECOND), 0, "{wide}");
  }
}

#[test]
fn motion_of_what_folds_is_the_same_with_another_width() {
  let (mut alone, alone_is_open) = wrapped(true);
  let (mut screen, is_open) = wrapped(true);
  turns(&mut alone, &alone_is_open, false);
  turns(&mut screen, &is_open, false);
  let mut on_its_way = 0;
  for frame in 1..=9 {
    alone.after(FRAME);
    screen.after(FRAME);
    let now = room_between(&mut screen);
    assert_eq!(now, room_between(&mut alone), "frame {frame}");
    screen.resize(SIZE.0 - 20 * frame, SIZE.1);
    assert_eq!(room_between(&mut screen), now, "frame {frame}");
    on_its_way += usize::from(now > 0.0);
  }
  assert!(on_its_way > 3, "{on_its_way}");
  assert_eq!(room_between(&mut screen), 0.0);
  screen.draws_in(SECOND);
  assert_eq!(screen.draws_in(SECOND), 0);
}

#[test]
fn motion_of_what_unfolds_ends_in_time_while_an_edge_of_the_window_is_dragged() {
  let (mut screen, is_open) = wrapped(false);
  turns(&mut screen, &is_open, true);
  let mut before = 0.0;
  let frames = OPENS.as_millis().div_ceil(FRAME.as_millis()) as u32;
  for frame in 1..=frames {
    screen.after(FRAME);
    let now = room_between(&mut screen);
    let whole = screen.bounds("inside").height;
    if frame <= frames / 2 {
      assert!(
        now > before && now < whole,
        "frame {frame}: {now} after {before} of {whole}"
      );
    }
    assert!(now >= before, "frame {frame}: {now} after {before}");
    if frame < frames {
      screen.resize(SIZE.0 - 20 * frame, SIZE.1);
      assert_eq!(
        room_between(&mut screen),
        now,
        "frame {frame}: another width moves nothing"
      );
    }
    before = now;
  }
  assert_eq!(before, screen.bounds("inside").height);
  screen.resize(SIZE.0 - 20 * frames, SIZE.1);
  screen.draws_in(SECOND);
  assert_eq!(screen.draws_in(SECOND), 0);
}

#[test]
fn motion_of_what_grows_ends_at_once_with_another_width() {
  let long = "All that is said here takes one line more once there is less room for it. ".repeat(2);
  let (mut screen, times) = between(SIZE, 1, move |_, times: usize| {
    grows("it", Text::new(&long.repeat(times)).id("inside").width(ALL)).into()
  });
  let from = room_between(&mut screen);
  turns(&mut screen, &times, 3);
  screen.after(LINE_GROWS / 4);
  let (now, to) = (room_between(&mut screen), screen.bounds("inside").height);
  assert!(is_on_its_way(now, from, to), "{now} from {from} to {to}");
  screen.resize(200, SIZE.1);
  assert_eq!(room_between(&mut screen), screen.bounds("inside").height);
}

#[test]
fn motion_of_what_grows_waits_for_no_window_that_gets_narrower() {
  let long = "All that is said here takes one line more once there is less room for it. ".repeat(4);
  let (mut screen, _) = between(SIZE, (), move |_, ()| {
    grows("it", Text::new(&long).id("inside").width(ALL)).into()
  });
  let before = room_between(&mut screen);
  screen.resize(200, 600);
  screen.turn();
  let after = room_between(&mut screen);
  assert!(after > before);
  assert_eq!(after, screen.bounds("inside").height);
}

#[test]
fn motion_of_a_distance_goes_with_what_unfolds() {
  let (mut screen, now) = between(SIZE, false, |_, is_open| {
    let around = if is_open { 16.0 } else { 0.0 };
    let beside = Row::new()
      .width(ALL)
      .child(room_beside("before", around))
      .child(bar("moved", BAR));
    Column::new()
      .width(ALL)
      .child(room_above("over", around))
      .child(beside)
      .into()
  });
  let at = |screen: &mut Screen| (screen.bounds("moved").x, screen.bounds("moved").y - BAR);
  for (is_open, lasts, to) in [(true, OPENS, 16.0), (false, FOLDS, 0.0)] {
    let from = at(&mut screen);
    turns(&mut screen, &now, is_open);
    assert_eq!(at(&mut screen), from);
    screen.after(lasts / 2);
    let (right, down) = at(&mut screen);
    assert!(right > 0.0 && right < 16.0, "{right}");
    assert_eq!(right, down);
    screen.after(lasts / 2);
    assert_eq!(at(&mut screen), (to, to));
  }
  turns(&mut screen, &now, true);
  screen.after(OPENS / 4);
  let before = at(&mut screen);
  turns(&mut screen, &now, false);
  assert_eq!(at(&mut screen), before);
}

fn leaves() -> (Screen, Signal<bool>, Arc<AtomicUsize>) {
  let gone = Arc::new(AtomicUsize::new(0));
  let counts = gone.clone();
  let (screen, now) = between(SIZE, false, move |_, is_leaving| {
    let counts = counts.clone();
    let on_gone = Arc::new(move || {
      counts.fetch_add(1, Ordering::Relaxed);
    });
    match is_leaving {
      true => folds_away("it", Shown::whole(HIGH), bar("inside", HIGH), on_gone)
        .shows_its_end(true)
        .into(),
      false => Column::new().into(),
    }
  });
  (screen, now, gone)
}

#[test]
fn motion_folds_away_what_is_gone_and_says_so_once() {
  let (mut screen, now, gone) = leaves();
  turns(&mut screen, &now, true);
  assert_eq!(room_between(&mut screen), HIGH);
  screen.after(FOLDS / 2);
  let half = room_between(&mut screen);
  assert!(is_on_its_way(half, 0.0, HIGH), "{half}");
  let end = screen.bounds("inside");
  assert_eq!(end.y + end.height, screen.bounds("below").y, "one sees its end");
  assert_eq!(gone.load(Ordering::Relaxed), 0);
  screen.after(FOLDS / 2);
  assert_eq!(room_between(&mut screen), 0.0);
  screen.after(SECOND);
  assert_eq!(gone.load(Ordering::Relaxed), 1);
}

type Rows = Vec<&'static str>;

fn list(first: &[&'static str]) -> (Screen, Signal<Rows>) {
  between(SIZE, first.to_vec(), |_, rows| {
    let rows = rows.into_iter().map(|id| (id, bar(id, HIGH)));
    come_and_go("list").gap(Space::Sm).rows(rows).into()
  })
}

const ROW: f32 = HIGH + GAP;

#[test]
fn motion_of_a_list_opens_a_row_that_comes_and_folds_one_that_goes() {
  let (mut screen, rows) = list(&["one", "two"]);
  let both = HIGH + ROW;
  assert_eq!(
    room_between(&mut screen),
    both,
    "what comes with the list is there at once"
  );
  assert_eq!(screen.seen("two-text"), 1.0);
  turns(&mut screen, &rows, vec!["one", "new", "two"]);
  assert_eq!(room_between(&mut screen), both);
  screen.after(OPENS / 2);
  let half = room_between(&mut screen);
  assert!(is_on_its_way(half, both, both + ROW), "{half}");
  assert_eq!(screen.seen("two-text"), 1.0);
  let seen = screen.seen("new-text");
  assert!(seen > 0.0 && seen < 1.0, "{seen}");
  screen.after(OPENS / 2);
  assert_eq!(room_between(&mut screen), both + ROW);
  assert_eq!(screen.seen("new-text"), 1.0);
  turns(&mut screen, &rows, vec!["one", "two"]);
  assert_eq!(room_between(&mut screen), both + ROW, "it goes from where it was");
  assert!(!screen.is_there("new"), "and takes no press on its way");
  screen.after(FOLDS / 2);
  let half = room_between(&mut screen);
  assert!(is_on_its_way(half, both, both + ROW), "{half}");
  screen.after(FOLDS / 2);
  assert_eq!(room_between(&mut screen), both);
}

#[test]
fn motion_of_a_list_goes_on_smoothly_where_its_first_row_goes_or_comes() {
  let (mut screen, rows) = list(&["one", "two"]);
  for (to, end) in [(vec!["two"], HIGH), (vec!["one", "two"], HIGH + ROW), (vec![], 0.0)] {
    let mut before = room_between(&mut screen);
    turns(&mut screen, &rows, to);
    assert_eq!(room_between(&mut screen), before);
    let grows = end > before;
    while screen.draws_in(Duration::from_millis(16)) > 0 {
      let now = room_between(&mut screen);
      assert!(
        if grows { now >= before } else { now <= before },
        "{now} after {before}"
      );
      before = now;
    }
    assert_eq!(before, end);
  }
}

#[test]
fn motion_of_a_row_turns_round_from_where_it_is() {
  let (mut screen, rows) = list(&[]);
  turns(&mut screen, &rows, vec!["new"]);
  screen.after(OPENS / 2);
  let (high, seen) = (room_between(&mut screen), seen_between(&mut screen));
  assert!(
    is_on_its_way(high, 0.0, HIGH) && seen > 0.0 && seen < 0.95,
    "{high} {seen}"
  );
  turns(&mut screen, &rows, vec![]);
  assert_eq!(room_between(&mut screen), high);
  let begins = seen_between(&mut screen);
  assert!((begins - seen).abs() < 0.05, "{seen}, then {begins}");
  screen.after(FOLDS / 2);
  let folding = room_between(&mut screen);
  assert!(is_on_its_way(folding, 0.0, high), "{folding} of {high}");
  turns(&mut screen, &rows, vec!["new"]);
  assert_eq!(room_between(&mut screen), folding);
  screen.after(OPENS);
  assert_eq!(room_between(&mut screen), HIGH);
  assert_eq!(screen.seen("new-text"), 1.0);
}

#[test]
fn motion_of_a_list_is_none_with_less_of_it_and_ends() {
  let (mut screen, rows) = list(&["one"]);
  for to in [vec!["one", "two"], vec!["two"]] {
    rows.set(to.clone());
    assert!(screen.draws_in(SECOND) > 4);
    assert_eq!(screen.draws_in(SECOND), 0, "{to:?}");
  }
  screen.reduce_motion();
  for (to, high) in [(vec!["two", "three"], HIGH + ROW), (vec!["three"], HIGH), (vec![], 0.0)] {
    rows.set(to);
    screen.turn();
    assert_eq!(room_between(&mut screen), high);
  }
}

#[test]
fn motion_is_none_of_a_row_that_nobody_sees() {
  let (mut screen, rows) = between(SIZE, Vec::new(), |_, rows: Rows| {
    let rows = rows.into_iter().map(|id| (id, bar(id, HIGH)));
    Column::new()
      .width(ALL)
      .child(Column::new().height(2.0 * SIZE.1 as f32))
      .child(come_and_go("list").rows(rows))
      .into()
  });
  let before = room_between(&mut screen);
  turns(&mut screen, &rows, vec!["new"]);
  screen.after(Duration::from_millis(1));
  assert_eq!(room_between(&mut screen), before + HIGH);
}

#[test]
fn motion_leaves_nothing_faint_that_is_scrolled_into_view_at_once() {
  const OUT_OF_VIEW: f32 = 2.0 * SIZE.1 as f32;
  let (mut screen, now) = between(SIZE, false, |_, comes: bool| {
    let rows = come_and_go("list").row_if("row", comes.then(|| bar("row", HIGH)));
    let all = Column::new()
      .width(ALL)
      .child(bar("room", OUT_OF_VIEW))
      .child(unfolds("it", comes.then(|| bar("inside", HIGH))))
      .child(rows);
    Column::new()
      .id("scrolls")
      .width(ALL)
      .height(400.0)
      .child(ScrollVertical::new(all).width(ALL).flex(1.0))
      .into()
  });
  for _ in 0..2 {
    turns(&mut screen, &now, true);
    screen.after(Duration::from_millis(16));
    screen.scroll("scrolls", OUT_OF_VIEW);
    screen.after(Duration::from_millis(16));
    for id in ["inside", "row"] {
      assert!(screen.in_view(id), "{id}");
      assert_eq!(
        (screen.bounds(id).height, screen.seen(&format!("{id}-text"))),
        (HIGH, 1.0),
        "{id}"
      );
    }
    screen.scroll("scrolls", -2.0 * OUT_OF_VIEW);
    screen.after(SECOND);
    turns(&mut screen, &now, false);
    screen.rest();
  }
}

#[test]
fn motion_of_what_folds_away_is_over_once_the_window_has_another_size() {
  for size in [(SIZE.0, SIZE.1 - 50), (SIZE.0 - 50, SIZE.1)] {
    let (mut screen, now, gone) = leaves();
    turns(&mut screen, &now, true);
    screen.after(FOLDS / 8);
    assert!(room_between(&mut screen) > 0.0);
    screen.resize(size.0, size.1);
    for _ in 0..3 {
      screen.after(Duration::from_millis(1));
    }
    assert_eq!(room_between(&mut screen), 0.0, "{size:?}");
    assert_eq!(gone.load(Ordering::Relaxed), 1, "{size:?}");
  }
}

#[test]
fn motion_ends_and_draws_no_frame_more() {
  let (mut unfolding, is_open) = opens(false);
  for to in [true, false] {
    turns(&mut unfolding, &is_open, to);
    unfolding.draws_in(SECOND);
    assert_eq!(unfolding.draws_in(SECOND), 0, "it stands still, open: {to}");
  }
  let (mut growing, high) = lines(LESS);
  turns(&mut growing, &high, HIGH);
  assert!(growing.draws_in(SECOND) > 4);
  assert_eq!(growing.draws_in(SECOND), 0);
  let (mut leaving, is_leaving, _) = leaves();
  turns(&mut leaving, &is_leaving, true);
  assert!(leaving.draws_in(SECOND) > 4);
  assert_eq!(leaving.draws_in(SECOND), 0);
}

#[test]
fn motion_is_none_with_less_of_it() {
  let (mut unfolding, is_open) = opens(false);
  unfolding.reduce_motion();
  for (to, high) in [(true, HIGH + GAP), (false, 0.0), (true, HIGH + GAP)] {
    is_open.set(to);
    unfolding.turn();
    assert_eq!(room_between(&mut unfolding), high);
    assert_eq!(unfolding.shows("inside"), to);
  }
  assert_eq!(unfolding.seen("inside-text"), 1.0);
  let (mut growing, high) = lines(LESS);
  growing.reduce_motion();
  high.set(HIGH);
  growing.turn();
  assert_eq!(room_between(&mut growing), HIGH);
  let (mut leaving, is_leaving, gone) = leaves();
  leaving.reduce_motion();
  turns(&mut leaving, &is_leaving, true);
  assert_eq!(room_between(&mut leaving), 0.0);
  assert_eq!(gone.load(Ordering::Relaxed), 1);
}

#[test]
fn motion_keeps_all_on_whole_pixels_of_the_screen() {
  for scale in SCALES {
    let (mut unfolding, is_open) = opens(false);
    let (mut growing, high) = lines(LESS);
    for screen in [&mut unfolding, &mut growing] {
      screen.scale(scale);
      screen.rest();
    }
    let mut seen = 0;
    let mut looks = |screen: &mut Screen, before: f32| {
      let at = screen.bounds("below").y * scale;
      assert!((at - at.round()).abs() < 0.01, "{at} at {scale}");
      assert_eq!(screen.bounds("above").y, 0.0);
      seen += usize::from(at != before);
      at
    };
    for to in [true, false] {
      turns(&mut unfolding, &is_open, to);
      turns(&mut growing, &high, if to { HIGH } else { LESS });
      let (mut one, mut other) = (0.0, 0.0);
      for _ in 0..12 {
        unfolding.after(Duration::from_millis(16));
        growing.after(Duration::from_millis(16));
        one = looks(&mut unfolding, one);
        other = looks(&mut growing, other);
      }
    }
    assert!(seen > 20, "it has moved in {seen} frames");
  }
}

fn a_step(first: bool) -> (Screen, Signal<bool>) {
  between(SIZE, first, |_, is_open| {
    let line = step("step", State::Done { after: None }, "Read").opens(Opens::Below { is_open }, Arc::new(|| {}));
    match is_open {
      true => line.below(bar("inside", HIGH)).into(),
      false => line.into(),
    }
  })
}

#[test]
fn motion_of_a_step_leaves_its_line_where_it_is() {
  let (mut screen, now) = a_step(false);
  let (line, folded) = (screen.bounds("step"), room_between(&mut screen));
  for (is_open, lasts, from, to) in [
    (true, OPENS, folded, folded + GAP + HIGH),
    (false, FOLDS, folded + GAP + HIGH, folded),
  ] {
    turns(&mut screen, &now, is_open);
    assert_eq!(room_between(&mut screen), from);
    screen.after(lasts / 2);
    let half = room_between(&mut screen);
    assert!(is_on_its_way(half, from, to), "{half}");
    assert_eq!(screen.bounds("step").y, line.y);
    screen.after(lasts / 2);
    assert_eq!(room_between(&mut screen), to);
    assert_eq!(screen.bounds("step").y, line.y);
    screen.draws_in(SECOND);
    assert_eq!(screen.draws_in(SECOND), 0);
  }
}

fn a_plan(first: bool) -> (Screen, Signal<(bool, bool)>) {
  between(SIZE, (first, true), |ctx, (is_open, moves)| {
    let words = Words::of(ctx);
    let steps = ["Find it", "Mend it", "Try it"].map(|says| PlanStep {
      words: says.to_owned(),
      state: PlanState::ToCome,
    });
    let shown = Plan {
      id: "plan".into(),
      headline: None,
      done: 0,
      all: 3,
      steps: is_open.then(|| steps.iter().map(|step| plan::step(&words, step)).collect()),
      on_press: Arc::new(|| {}),
      moves,
    };
    plan::plan(&words, shown)
  })
}

#[test]
fn motion_of_a_plan_takes_its_head_along_into_the_frame() {
  let (mut screen, now) = a_plan(true);
  let (head, open) = (screen.bounds("plan"), room_between(&mut screen));
  turns(&mut screen, &now, (false, true));
  screen.rest();
  let (folded_head, folded) = (screen.bounds("plan"), room_between(&mut screen));
  assert!(folded_head.x < head.x && folded_head.y < head.y && folded < open);
  for (is_open, lasts) in [(true, OPENS), (false, FOLDS)] {
    let (from, to) = if is_open { (folded, open) } else { (open, folded) };
    let (head_from, head_to) = if is_open {
      (folded_head, head)
    } else {
      (head, folded_head)
    };
    turns(&mut screen, &now, (is_open, true));
    let begins = screen.bounds("plan");
    assert_eq!(
      (begins.x, begins.y, room_between(&mut screen)),
      (head_from.x, head_from.y, from)
    );
    screen.after(lasts / 2);
    let (half, high) = (screen.bounds("plan"), room_between(&mut screen));
    assert!(is_on_its_way(high, from, to), "{high}");
    assert!(is_on_its_way(half.x, head_from.x, head_to.x), "{half:?}");
    assert!(is_on_its_way(half.y, head_from.y, head_to.y), "{half:?}");
    screen.after(lasts / 2);
    let ends = screen.bounds("plan");
    assert_eq!((ends.x, ends.y, room_between(&mut screen)), (head_to.x, head_to.y, to));
    screen.draws_in(SECOND);
    assert_eq!(screen.draws_in(SECOND), 0);
  }
  turns(&mut screen, &now, (true, true));
  screen.after(OPENS / 4);
  let before = (screen.bounds("plan").y, room_between(&mut screen));
  turns(&mut screen, &now, (false, true));
  assert_eq!((screen.bounds("plan").y, room_between(&mut screen)), before);
  screen.rest();
  screen.reduce_motion();
  now.set((true, true));
  screen.turn();
  assert_eq!((screen.bounds("plan").y, room_between(&mut screen)), (head.y, open));
}

#[test]
fn motion_is_none_of_a_plan_while_one_reads_further_up() {
  let (mut screen, now) = a_plan(true);
  let looks = |screen: &mut Screen| {
    let around = screen.bounds("plan-block");
    let frames = screen.drawn().rects.into_iter();
    let frames = frames.filter(|rect| (rect.x, rect.width) == (around.x, around.width));
    let frames: Vec<_> = frames.map(|rect| (rect.y, rect.height, rect.stroke_color)).collect();
    (screen.turned("plan"), room_between(screen), frames)
  };
  for (is_open, angle) in [(false, 0.0), (true, 90.0)] {
    turns(&mut screen, &now, (is_open, false));
    let at_once = looks(&mut screen);
    assert_eq!(at_once.0, angle);
    screen.rest();
    assert_eq!(looks(&mut screen), at_once);
  }
}

#[test]
fn motion_turns_the_arrow_of_a_step_and_turns_it_back_from_where_it_is() {
  let (mut screen, now) = a_step(false);
  for (is_open, from, to) in [(true, 0.0, 90.0), (false, 90.0, 0.0)] {
    turns(&mut screen, &now, is_open);
    assert_eq!(screen.turned("step"), from);
    screen.after(OPENS / 2);
    let half = screen.turned("step");
    assert!(is_on_its_way(half, from, to), "{half}");
    screen.after(OPENS / 2);
    assert_eq!(screen.turned("step"), to);
  }
  turns(&mut screen, &now, true);
  screen.after(OPENS / 4);
  let before = screen.turned("step");
  assert!(is_on_its_way(before, 0.0, 90.0), "{before}");
  turns(&mut screen, &now, false);
  assert!((screen.turned("step") - before).abs() < 0.1);
  screen.after(OPENS);
  assert_eq!(screen.turned("step"), 0.0);
  screen.reduce_motion();
  now.set(true);
  screen.turn();
  assert_eq!(screen.turned("step"), 90.0);
}

#[test]
fn motion_that_goes_on_ends_at_once_for_whoever_scrolls_up() {
  type Draws = fn(bool, bool) -> Element;
  let all: [(&str, f32, f32, Draws); 3] = [
    ("what unfolds", 0.0, HIGH, |is_more, moves| {
      unfolds("it", is_more.then(|| bar("inside", HIGH))).moves(moves).into()
    }),
    ("what grows", LESS, HIGH, |is_more, moves| {
      grows("it", bar("inside", if is_more { HIGH } else { LESS }))
        .moves(moves)
        .into()
    }),
    ("a distance", GAP, HIGH, |is_more, moves| {
      room_above("it", if is_more { HIGH } else { GAP }).moves(moves).into()
    }),
  ];
  for (what, less, more, draws) in all {
    let (mut screen, now) = between(SIZE, (false, true), move |_, (is_more, moves)| draws(is_more, moves));
    for (is_more, from, to) in [(true, less, more), (false, more, less)] {
      turns(&mut screen, &now, (is_more, true));
      screen.after(FOLDS / 4);
      let half = room_between(&mut screen);
      assert!(is_on_its_way(half, from, to), "{what}: {half}");
      now.set((is_more, false));
      screen.turn();
      assert_eq!(room_between(&mut screen), to, "{what}");
      screen.draws_in(SECOND);
      assert_eq!(screen.draws_in(SECOND), 0, "{what}");
    }
  }
}

#[test]
fn motion_is_none_for_what_opens_by_itself_while_one_reads_further_up() {
  let (mut screen, now) = between(SIZE, false, |_, is_open| {
    unfolds("it", is_open.then(|| bar("inside", HIGH))).moves(false).into()
  });
  for (is_open, high) in [(true, HIGH), (false, 0.0)] {
    now.set(is_open);
    screen.turn();
    assert_eq!(room_between(&mut screen), high);
  }
}

#[derive(Clone, Copy)]
struct Now {
  says: &'static str,
  time: &'static str,
  is_open: bool,
  moves: bool,
}

fn at_work(says: &'static str, time: &'static str) -> (Screen, Signal<Now>) {
  let first = Now {
    says,
    time,
    is_open: false,
    moves: true,
  };
  between(SIZE, first, |ctx, now| {
    let line = AtWork {
      id: "step".into(),
      agent: None,
      does: Does::Runs {
        did: now.says.into(),
        about: Arc::default(),
        result: Some(now.time.into()),
      },
      steps: 0,
      since: 0,
      counts: false,
      opens: Opens::Below { is_open: now.is_open },
      link_in_pane: false,
      on_press: Arc::new(|| {}),
      on_link: Arc::new(|_| {}),
      below: None,
      moves: now.moves,
      words_pass_over: now.moves,
      folds: None,
    };
    drawn::at_work(&Words::of(ctx), line)
  })
}

fn brightest_left(screen: &mut Screen) -> f32 {
  let (at, list) = (screen.bounds("step"), screen.drawn());
  let words = list
    .glyphs
    .iter()
    .filter(|glyph| glyph.x < at.x + 60.0 && glyph.y > at.y);
  let words = words.filter(|glyph| glyph.y < at.y + at.height);
  words
    .map(|glyph| {
      let around = list.layers.iter();
      let around = around.filter(|layer| (layer.start_order..layer.end_order).contains(&glyph.order));
      glyph.color[3] * around.map(|layer| layer.opacity).product::<f32>()
    })
    .fold(0.0, f32::max)
}

#[test]
fn motion_of_the_words_at_work_passes_over() {
  let (mut screen, now) = at_work("Reads", "1 s");
  let at_first = now.get_untracked();
  assert_eq!(screen.seen("step"), 1.0);
  turns(
    &mut screen,
    &now,
    Now {
      says: "Writes",
      ..at_first
    },
  );
  let begins = brightest_left(&mut screen);
  screen.after(PASSES_OVER / 2);
  let half = brightest_left(&mut screen);
  screen.after(PASSES_OVER / 2);
  let ends = brightest_left(&mut screen);
  assert!(begins < half && half < ends, "{begins}, {half}, {ends}");
  screen.reduce_motion();
  now.set(at_first);
  screen.turn();
  assert_eq!(brightest_left(&mut screen), ends);
}

fn explained(says: &str) -> Word {
  Word::Said(Explained {
    command: format!("cargo test {says}"),
    agent: "Codex".into(),
    says: says.into(),
  })
}

fn runs(did: &str, about: impl Into<Arc<[Word]>>) -> Does {
  Does::Runs {
    did: did.into(),
    about: about.into(),
    result: None,
  }
}

fn words_at_work(first: Does) -> (Screen, Signal<Does>) {
  between(SIZE, first, |ctx, does| {
    let line = AtWork {
      id: "step".into(),
      agent: None,
      does,
      steps: 0,
      since: 0,
      counts: false,
      opens: Opens::Nothing,
      link_in_pane: false,
      on_press: Arc::new(|| {}),
      on_link: Arc::new(|_| {}),
      below: None,
      moves: true,
      words_pass_over: true,
      folds: None,
    };
    drawn::at_work(&Words::of(ctx), line)
  })
}

#[test]
fn motion_of_the_words_at_work_is_the_same_whoever_wrote_them() {
  let all = [
    Does::Thinks,
    Does::Writes,
    runs("", [explained("Runs the tests")]),
    runs("", [explained("Builds the app")]),
    runs(
      "Running",
      [Word::Command(Explained {
        command: "cargo test".into(),
        agent: "Codex".into(),
        says: String::new(),
      })],
    ),
    runs("Reading", [Word::Code("src/csv.rs".into())]),
    runs("Searching", [Word::Link("example.com".into())]),
    Does::Thinks,
    runs("", [explained("Runs the tests")]),
    Does::Thinks,
  ];
  let (mut screen, now) = words_at_work(all[0].clone());
  let whole = brightest_left(&mut screen);
  for does in &all[1..] {
    turns(&mut screen, &now, does.clone());
    let begins = brightest_left(&mut screen);
    screen.after(PASSES_OVER / 4);
    let on_its_way = brightest_left(&mut screen);
    screen.after(PASSES_OVER);
    let ends = brightest_left(&mut screen);
    assert!(
      begins < 0.05 && on_its_way > begins + 0.05,
      "{does:?}: {begins}, {on_its_way}"
    );
    assert!(
      on_its_way < whole - 0.05 && ends == whole,
      "{does:?}: {on_its_way}, {ends}"
    );
  }
  screen.reduce_motion();
  for does in &all {
    now.set(does.clone());
    screen.turn();
    assert_eq!(brightest_left(&mut screen), whole, "{does:?}");
  }
}

#[test]
fn motion_of_the_words_at_work_goes_on_from_how_bright_the_ones_before_were() {
  let agents = || runs("", [explained("Runs the tests")]);
  let others = || runs("", [explained("Builds the app")]);
  for (first, second, third) in [
    (Does::Thinks, agents(), Does::Thinks),
    (Does::Thinks, agents(), others()),
    (agents(), Does::Thinks, others()),
    (agents(), Does::Thinks, Does::Writes),
  ] {
    let (mut screen, now) = words_at_work(first);
    let whole = brightest_left(&mut screen);
    turns(&mut screen, &now, second);
    screen.after(PASSES_OVER / 4);
    let before = brightest_left(&mut screen);
    assert!(before > 0.05 && before < whole - 0.05, "{third:?}: {before}");
    turns(&mut screen, &now, third.clone());
    let begins = brightest_left(&mut screen);
    assert!((begins - before).abs() < 0.05, "{third:?}: {before}, then {begins}");
    screen.after(PASSES_OVER);
    assert_eq!(brightest_left(&mut screen), whole, "{third:?}");
  }
}

#[test]
fn motion_is_none_in_a_line_at_work_while_one_reads_further_up() {
  let (mut screen, now) = at_work("Reads", "1 s");
  let (at_first, whole) = (now.get_untracked(), brightest_left(&mut screen));
  let away = Now {
    says: "Writes",
    is_open: true,
    moves: false,
    ..at_first
  };
  turns(&mut screen, &now, away);
  assert_eq!(brightest_left(&mut screen), whole);
  assert_eq!(screen.turned("step"), 90.0);
  turns(&mut screen, &now, Now { moves: true, ..away });
  assert_eq!(
    (brightest_left(&mut screen), screen.turned("step")),
    (whole, 90.0),
    "back at the end, the same words do not come anew"
  );
}

#[test]
fn motion_is_none_in_a_line_whose_time_goes_on() {
  let (mut screen, now) = at_work("Reads", "11 s");
  let mut ends = |time| {
    now.update(|now| now.time = time);
    screen.turn();
    screen.rest();
    let at = screen.bounds("step");
    let glyphs = screen.drawn().glyphs;
    let of_it = glyphs
      .iter()
      .filter(|glyph| glyph.y > at.y && glyph.y < at.y + at.height);
    of_it.map(|glyph| glyph.x).fold(0.0, f32::max)
  };
  let before = ends("11 s");
  for time in ["10 s", "44 s", "47 s", "88 s"] {
    assert!((ends(time) - before).abs() < 0.01, "{time}");
  }
}

#[derive(Clone)]
struct Wide(Signal<([f32; 2], bool)>);

impl PartialEq for Wide {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

struct TwoRooms {
  rooms: [ElementRefMut; 2],
  slides: Slides<2>,
}

impl Component for TwoRooms {
  type Props = Wide;

  fn create(ctx: &mut Ctx) -> Self {
    let rooms = [ElementRefMut::new(), ElementRefMut::new()];
    let take = rooms.clone();
    let slides = Slides::of(ctx, move |now: Option<[f32; 2]>| {
      for (at, room) in take.iter().enumerate() {
        room.set_size(now.map(|now| Dimension::Px(now[at])), None);
      }
    });
    Self { rooms, slides }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (goals, moves) = ctx.props::<Wide>().0.get();
    self.slides.go(goals, moves);
    let is_moving = self.slides.are_moving();
    let rooms = ["one", "other"].into_iter().zip(goals).zip(&self.rooms);
    let rooms = rooms.map(|((id, wide), room)| {
      let room = Row::new().ref_element(room.clone()).width(wide).height(BAR);
      room.id(id).flex_shrink(0.0)
    });
    let says = if is_moving { "On the way" } else { "There" };
    Row::new().with_children(rooms).child(Text::new(says))
  }
}

fn two_rooms(goals: [f32; 2]) -> (Screen, Signal<([f32; 2], bool)>) {
  let now = Signal::new((goals, false));
  let shown = Wide(now.clone());
  let mut screen = Screen::of(SIZE, move |ctx| ctx.mount::<TwoRooms>(shown.clone()));
  screen.settle();
  screen.hold_still();
  (screen, now)
}

#[test]
fn motion_slides_several_rooms_each_from_where_it_is() {
  let (mut screen, now) = two_rooms([8.0, 200.0]);
  let wide = |screen: &mut Screen| [screen.bounds("one").width, screen.bounds("other").width];
  turns(&mut screen, &now, ([108.0, 200.0], true));
  assert_eq!(wide(&mut screen), [8.0, 200.0]);
  screen.after(TAKES_A_PLACE / 4);
  let first = wide(&mut screen);
  assert!(is_on_its_way(first[0], 8.0, 108.0) && first[1] == 200.0, "{first:?}");
  assert!(screen.shows("On the way"));
  now.set(([8.0, 100.0], true));
  screen.turn();
  assert_eq!(wide(&mut screen), first, "it turns round there");
  screen.after(TAKES_A_PLACE / 4);
  let second = wide(&mut screen);
  assert!(
    second[0] < first[0] && is_on_its_way(second[1], 100.0, 200.0),
    "{second:?}"
  );
  screen.after(TAKES_A_PLACE);
  assert_eq!(wide(&mut screen), [8.0, 100.0]);
  assert!(screen.shows("There"));
  screen.draws_in(SECOND);
  assert_eq!(screen.draws_in(SECOND), 0);
  now.set(([50.0, 60.0], false));
  screen.turn();
  assert_eq!(wide(&mut screen), [50.0, 60.0], "at once");
  screen.reduce_motion();
  now.set(([8.0, 200.0], true));
  screen.turn();
  assert_eq!(wide(&mut screen), [8.0, 200.0], "with less motion");
}

#[test]
fn motion_slides_on_whole_pixels_of_the_screen() {
  for scale in SCALES {
    let (mut screen, now) = two_rooms([8.0, 200.0]);
    screen.scale(scale);
    screen.rest();
    turns(&mut screen, &now, ([108.0, 40.0], true));
    for _ in 0..10 {
      screen.after(Duration::from_millis(16));
      for id in ["one", "other"] {
        let wide = screen.bounds(id).width * scale;
        assert!((wide - wide.round()).abs() < 0.01, "{wide} at {scale}");
      }
    }
  }
}

fn placed() -> (Screen, Signal<Shift>) {
  between(SIZE, Shift::default(), |_, shift| {
    takes_a_place("it", shift, 0, &ElementRef::new(), bar("inside", BAR))
  })
}

#[test]
fn motion_of_what_takes_another_place_ends_there_and_begins_anew_where_it_is() {
  let (mut screen, now) = placed();
  let place = |screen: &mut Screen| screen.bounds("inside").y - BAR;
  for by in [HIGH, -HIGH] {
    let times = now.get_untracked().times + 1;
    turns(&mut screen, &now, Shift { times, by });
    assert_eq!(place(&mut screen), by, "it only begins");
    assert_eq!(room_between(&mut screen), BAR, "its room is there already");
    screen.after(TAKES_A_PLACE / 2);
    let half = place(&mut screen);
    assert!(is_on_its_way(half, by, 0.0), "{half}");
    turns(&mut screen, &now, Shift { times: times + 1, by });
    assert_eq!(place(&mut screen), half + by);
    screen.after(TAKES_A_PLACE);
    assert_eq!(place(&mut screen), 0.0);
    screen.draws_in(SECOND);
    assert_eq!(screen.draws_in(SECOND), 0);
  }
  screen.reduce_motion();
  let times = now.get_untracked().times + 1;
  turns(&mut screen, &now, Shift { times, by: HIGH });
  assert_eq!(place(&mut screen), 0.0);
}

#[test]
fn motion_of_what_reaches_further_keeps_what_is_in_it_until_it_is_there() {
  let there = Arc::new(AtomicUsize::new(0));
  let counts: Arc<dyn Fn() + Send + Sync> = {
    let there = there.clone();
    Arc::new(move || _ = there.fetch_add(1, Ordering::Relaxed))
  };
  let (mut screen, now) = between(SIZE, (0, LESS, LESS), move |_, (times, high, inside)| {
    reaches("it", times, high, bar("inside", inside), counts.clone())
  });
  turns(&mut screen, &now, (1, HIGH, HIGH));
  assert_eq!(room_between(&mut screen), LESS, "it only begins");
  screen.after(OPENS / 2);
  let half = room_between(&mut screen);
  assert!(is_on_its_way(half, LESS, HIGH), "{half}");
  turns(&mut screen, &now, (2, LESS, HIGH));
  assert_eq!(room_between(&mut screen), half);
  assert_eq!(there.load(Ordering::Relaxed), 0);
  screen.after(FOLDS / 2);
  assert!(is_on_its_way(room_between(&mut screen), LESS, half));
  screen.after(FOLDS / 2);
  assert_eq!(there.load(Ordering::Relaxed), 1);
  turns(&mut screen, &now, (2, LESS, LESS));
  assert_eq!(room_between(&mut screen), LESS);
  screen.draws_in(SECOND);
  assert_eq!(screen.draws_in(SECOND), 0);

  let much = 10.0 * SIZE.1 as f32;
  turns(&mut screen, &now, (3, much, much));
  screen.after(OPENS / 2);
  assert!(
    room_between(&mut screen) < LESS + SIZE.1 as f32,
    "the rest is below the edge"
  );
  screen.after(OPENS / 2);
  screen.after(Duration::ZERO);
  assert_eq!(room_between(&mut screen), much);
  screen.reduce_motion();
  turns(&mut screen, &now, (4, LESS, much));
  assert_eq!(there.load(Ordering::Relaxed), 3);
  turns(&mut screen, &now, (4, LESS, LESS));
  assert_eq!(room_between(&mut screen), LESS);
}

#[test]
fn motion_of_what_grows_waits_for_no_window_that_gets_lower() {
  let high = Signal::new(HIGH);
  let shown = high.clone();
  let (mut screen, _) = between(SIZE, (), move |_, ()| grows("it", bar("inside", shown.get())).into());
  screen.resize(400, 300);
  high.set(LESS);
  screen.turn();
  assert_eq!(room_between(&mut screen), LESS);
}

fn pages() -> (Screen, Signal<bool>) {
  const MIDDLE: f32 = 100.0;
  const BELOW: f32 = 500.0;
  let (is_below, mark) = (Signal::new(false), ElementRef::new());
  let shown = is_below.clone();
  let mut screen = Screen::of(SIZE, move |ctx| {
    let is_below = shown.get();
    let bar = Column::new()
      .width(ALL)
      .ref_element(mark.clone())
      .child(bar("bar", BAR));
    let top = Column::new().height(if is_below { BELOW } else { MIDDLE });
    let page = Column::new().key(format!("{is_below}")).width(ALL).child(top);
    if !is_below {
      return page.child(bar).into();
    }
    let at = ElementRect {
      x: 0.0,
      y: 0.0,
      width: 200.0,
      height: BAR,
      ..ElementRect::default()
    };
    page
      .child(glides("glides", (0.0, MIDDLE), &mark, bar))
      .child(comes_behind(ctx, Column::new()).child(self::bar("behind", BAR)))
      .child(fades_away("fades", at, self::bar("heading", BAR)))
      .into()
  });
  screen.settle();
  screen.hold_still();
  (screen, is_below)
}

/// Where it is drawn, for it is laid out at its end already.
fn top_of(screen: &mut Screen, letters_of: usize) -> f32 {
  let list = screen.drawn();
  let mut tops: Vec<_> = list.glyphs.iter().map(|glyph| (glyph.order, glyph.y)).collect();
  tops.sort_by_key(|(order, _)| *order);
  tops[letters_of].1
}

#[test]
fn motion_glides_from_where_it_stood_on_the_page_before() {
  let (mut screen, is_below) = pages();
  let from = top_of(&mut screen, 0);
  turns(&mut screen, &is_below, true);
  let begins = top_of(&mut screen, 0);
  assert!((begins - from).abs() < 1.0, "it only begins at {from}: {begins}");
  assert_eq!(screen.bounds("bar").y, 500.0);
  screen.after(LONGEST / 2);
  let half = top_of(&mut screen, 0);
  screen.after(LONGEST / 2);
  let to = top_of(&mut screen, 0);
  assert!(is_on_its_way(half, from, to), "{half}");
  assert!((to - from - 400.0).abs() < 1.0, "{to}");
  screen.draws_in(SECOND);
  assert_eq!(screen.draws_in(SECOND), 0);
}

#[test]
fn motion_of_a_page_fades_one_out_and_the_other_in_behind_it() {
  let (mut screen, is_below) = pages();
  turns(&mut screen, &is_below, true);
  assert!(screen.seen("heading-text") > 0.9 && screen.seen("behind-text") == 0.0);
  screen.after(GOES / 2);
  let half = screen.seen("heading-text");
  assert!(half > 0.0 && half < 0.9, "{half}");
  screen.after(GOES / 2);
  screen.after(Duration::ZERO);
  assert!(!screen.shows("heading"));
  screen.after(OPENS / 2 - Duration::from_millis(20));
  let half = screen.seen("behind-text");
  assert!(half > 0.0 && half < 1.0, "{half}");
  screen.after(OPENS / 2);
  assert_eq!(screen.seen("behind-text"), 1.0);
}

#[test]
fn motion_of_a_page_is_none_with_less_of_it() {
  let (mut screen, is_below) = pages();
  let from = top_of(&mut screen, 0);
  screen.reduce_motion();
  turns(&mut screen, &is_below, true);
  assert!((top_of(&mut screen, 0) - from - 400.0).abs() < 1.0);
  assert!(!screen.shows("heading"));
  assert_eq!(screen.seen("behind-text"), 1.0);
}
