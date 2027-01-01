use std::sync::Arc;
use std::time::Duration;

use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use serde_json::Value;
use simpleharness_link::memory::{Memory, SaidBefore};
use simpleharness_link::turn::ToolAnswer;
use simpleharness_ui::chat::your_message;
use simpleharness_ui::details::{Context, Held, Helpers, card_if_any, column};
use simpleharness_ui::memory::{Opened, Unfolded};
use simpleharness_ui::motion::{FOLDS, OPENS};
use simpleharness_ui::pane::{GoesOn, Helper, List, Picked, Stands};
use simpleharness_ui::rows::{folding, row};
use simpleharness_ui::sent::{Sent, sent};
use simpleharness_ui::theme::height;

use crate::support::Screen;

const SECOND: Duration = Duration::from_secs(1);
const FRAME: Duration = Duration::from_millis(16);
const ALL: Dimension = Dimension::Pct(100.0);
const BAR: f32 = 20.0;
const ROW: f32 = height::ROW;

fn bar(id: &str) -> Element {
  Column::new().id(id).width(ALL).height(BAR).flex_shrink(0.0).into()
}

fn held(size: (u32, u32), draws: impl Fn() -> Element + Send + Sync + 'static) -> Screen {
  let mut screen = Screen::of(size, move |_| draws());
  screen.settle();
  screen.hold_still();
  screen
}

fn between_bars(inside: impl Into<Element>) -> Element {
  let column = Column::new().width(ALL).child(bar("above")).child(inside);
  column.child(bar("below")).into()
}

fn high(screen: &mut Screen) -> f32 {
  screen.bounds("below").y - screen.bounds("above").y - BAR
}

fn begins(screen: &mut Screen, turns: impl FnOnce(&mut Screen)) {
  turns(screen);
  screen.turn();
  screen.after(Duration::ZERO);
}

#[track_caller]
fn is_between(now: f32, from: f32, to: f32) {
  let (least, most) = (from.min(to), from.max(to));
  assert!(
    now > least + 1.0 && now < most - 1.0,
    "{now} is not between {from} and {to}"
  );
}

#[track_caller]
fn opens_and_folds(screen: &mut Screen, mut turns: impl FnMut(&mut Screen)) -> (f32, f32) {
  let folded = high(screen);
  begins(screen, &mut turns);
  assert_eq!(high(screen), folded, "it only begins");
  screen.after(OPENS / 2);
  let half = high(screen);
  screen.after(OPENS);
  let open = high(screen);
  is_between(half, folded, open);

  begins(screen, &mut turns);
  assert_eq!(high(screen), open, "it only begins to fold");
  screen.after(FOLDS / 2);
  let half = high(screen);
  is_between(half, folded, open);
  begins(screen, &mut turns);
  assert_eq!(high(screen), half, "it turns round from where it is");
  screen.after(OPENS / 2);
  is_between(high(screen), half, open);
  screen.after(OPENS);
  assert_eq!(high(screen), open);

  begins(screen, &mut turns);
  screen.draws_in(SECOND);
  assert_eq!(high(screen), folded);
  assert_eq!(screen.draws_in(SECOND), 0, "it stands still");

  screen.reduce_motion();
  for expected in [open, folded] {
    turns(screen);
    screen.turn();
    screen.turn();
    assert_eq!(high(screen), expected, "at once with less motion");
  }
  (folded, open)
}

struct Rows {
  many: Signal<usize>,
  is_open: Signal<bool>,
}

fn rows(many: usize, is_open: bool) -> (Screen, Rows) {
  let rows = Rows {
    many: Signal::new(many),
    is_open: Signal::new(is_open),
  };
  let (many, is_open) = (rows.many.clone(), rows.is_open.clone());
  let mut screen = Screen::of((400, 600), move |ctx| {
    let rows = (0..many.get()).map(|at| {
      row(&format!("Row {at}"))
        .id(format!("row-{at}"))
        .on_click(|_| {})
        .into()
    });
    let rows = rows.collect();
    between_bars(folding(ctx, "more", &is_open, 3, rows))
  });
  screen.settle();
  screen.hold_still();
  (screen, rows)
}

#[test]
fn folds_a_list_that_shows_more_and_less() {
  let (mut screen, _) = rows(8, false);
  let sizes = opens_and_folds(&mut screen, |screen| screen.press_without_a_pointer("more"));
  assert_eq!(sizes, (4.0 * ROW, 9.0 * ROW));
}

#[test]
fn folds_a_list_whose_first_rows_stay_and_whose_others_fade_in() {
  let (mut screen, rows) = rows(8, false);
  let first = screen.bounds("row-0").y;
  begins(&mut screen, |_| rows.is_open.set(true));
  screen.after(Duration::from_millis(100));
  assert_eq!(screen.bounds("row-0").y, first);
  assert_eq!(screen.seen("row-0"), 1.0);
  let seen = screen.seen("row-3");
  assert!(seen > 0.0 && seen < 1.0, "{seen}");
  let (last, squeezed) = (screen.bounds("row-7"), screen.bounds("row-3"));
  assert_eq!((last.height, squeezed.height), (ROW, ROW), "nothing is squeezed");
  screen.after(OPENS);
  assert_eq!(screen.seen("row-3"), 1.0);
}

#[test]
fn folds_nothing_for_a_row_that_comes_by_itself() {
  let (mut screen, rows) = rows(8, true);
  for many in [9, 2, 3, 4, 8] {
    rows.many.set(many);
    screen.turn();
    let button = if many > 3 { ROW } else { 0.0 };
    assert_eq!(high(&mut screen), many as f32 * ROW + button, "{many} rows");
    assert_eq!(screen.seen(&format!("row-{}", many - 1)), 1.0);
    screen.draws_in(SECOND);
    assert_eq!(screen.draws_in(SECOND), 0);
  }
}

#[test]
fn folds_do_not_begin_anew_for_a_row_that_comes_on_the_way() {
  let (mut screen, rows) = rows(8, false);
  begins(&mut screen, |_| rows.is_open.set(true));
  screen.after(OPENS / 2);
  let before = high(&mut screen);
  rows.many.set(9);
  screen.turn();
  screen.after(Duration::ZERO);
  assert_eq!(high(&mut screen), before);
  screen.after(OPENS / 4);
  is_between(high(&mut screen), before, 10.0 * ROW);
  screen.after(OPENS / 4);
  assert_eq!(high(&mut screen), 10.0 * ROW, "it is there when it would have been");
}

fn helper(number: u32) -> Helper {
  Helper {
    number,
    name: format!("route {number}").into(),
    agent: "DeepSeek".into(),
    worktree: None,
    lines: None,
    stands: Stands::Done { after: Some(1000) },
    goes_on: GoesOn::No,
    awaits_answer: false,
  }
}

fn helpers(numbers: impl IntoIterator<Item = u32>, is_open: &Signal<bool>) -> Element {
  let helpers = Helpers {
    helpers: numbers.into_iter().map(helper).collect(),
    is_open: is_open.clone(),
    on_press: Arc::new(|_, _| {}),
  };
  helpers.into()
}

#[test]
fn folds_keep_the_focus_in_a_row_that_goes_to_the_first_ones() {
  let (first, is_open) = (Signal::new(1), Signal::new(true));
  let mut screen = {
    let first = first.clone();
    held((300, 600), move || between_bars(helpers(first.get()..=8, &is_open)))
  };
  while screen.focus().as_deref() != Some("helper-4") {
    screen.key("Tab");
  }
  for from in [2, 3, 1] {
    first.set(from);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("helper-4"), "from {from} on");
  }
}

fn context(is_open: &Signal<bool>) -> Element {
  let agent = |agent: &str| Held {
    agent: agent.to_owned(),
    holds: 93_000,
    fits: Some(272_000),
  };
  let context = Context {
    chosen_agent_holds: 93_000,
    chosen_agent_fits: 272_000,
    agents: Arc::new([agent("Claude Code"), agent("Codex")]),
    is_open: is_open.clone(),
  };
  context.into()
}

#[test]
fn folds_a_card_with_its_arrow_and_moves_those_below() {
  let is_open = Signal::new(false);
  let mut screen = {
    let is_open = is_open.clone();
    held((300, 600), move || between_bars(context(&is_open)))
  };
  begins(&mut screen, |screen| screen.press_without_a_pointer("context"));
  assert_eq!(screen.turned("context"), 0.0);
  screen.after(OPENS / 2);
  is_between(screen.turned("context"), 0.0, 90.0);
  screen.after(OPENS / 2);
  assert!((screen.turned("context") - 90.0).abs() < 0.1);
  begins(&mut screen, |screen| screen.press_without_a_pointer("context"));
  screen.after(OPENS * 2);
  let sizes = opens_and_folds(&mut screen, |screen| screen.press_without_a_pointer("context"));
  assert_eq!(sizes.1 - sizes.0, 2.0 * ROW);
}

#[test]
fn folds_two_cards_at_once() {
  let (one, other) = (Signal::new(false), Signal::new(false));
  let mut screen = {
    let (one, other) = (one.clone(), other.clone());
    held((300, 600), move || {
      let cards = Column::new().child(context(&one)).child(helpers(1..=8, &other));
      between_bars(cards)
    })
  };
  let folded = high(&mut screen);
  begins(&mut screen, |_| one.set(true));
  screen.after(OPENS / 2);
  begins(&mut screen, |_| other.set(true));
  screen.after(OPENS / 2);
  is_between(high(&mut screen), folded + 2.0 * ROW, folded + 7.0 * ROW);
  screen.after(OPENS);
  assert_eq!(high(&mut screen), folded + 7.0 * ROW);
}

#[test]
fn folds_a_card_that_comes_and_goes_with_its_distance() {
  let is_there = Signal::new(false);
  let mut screen = {
    let is_there = is_there.clone();
    held((300, 600), move || {
      let card = is_there.get().then(|| context(&Signal::new(false)));
      between_bars(card_if_any(card))
    })
  };
  let (none, card) = opens_and_folds(&mut screen, |_| is_there.update(|is_there| *is_there = !*is_there));
  assert_eq!((none, card), (0.0, 8.0 + ROW + 8.0));
}

fn high_block(id: &str, height: f32) -> Element {
  let rest = Column::new().height(height).flex_shrink(0.0);
  Column::new().child(bar(id)).child(rest).into()
}

fn in_a_scrolled_column(helps: u32, is_open: bool) -> Screen {
  let is_open = Signal::new(is_open);
  let mut screen = held((300, 200), move || {
    let cards = [
      high_block("before", 900.0),
      helpers(1..=helps, &is_open),
      high_block("after", 600.0),
    ];
    column(cards.map(|card| card_if_any(Some(card))))
  });
  let by = screen.bounds("more-helpers").y - 90.0;
  screen.scroll("before", by);
  screen.rest();
  assert_eq!(screen.bounds("more-helpers").y, 90.0);
  screen
}

#[test]
fn folds_hold_the_button_in_each_frame() {
  let mut screen = in_a_scrolled_column(20, true);
  screen.click("more-helpers");
  holds_the_button(&mut screen, 20);
  assert_eq!(screen.ids("helper-").len(), 3);
}

#[track_caller]
fn holds_the_button(screen: &mut Screen, frames: usize) {
  for frame in 0..frames {
    screen.after(FRAME);
    let now = screen.bounds("more-helpers").y;
    assert!((now - 90.0).abs() < 0.75, "{now} in frame {frame}");
  }
}

#[test]
fn folds_hold_the_button_while_they_open_and_when_they_are_turned_round() {
  let mut screen = in_a_scrolled_column(4, false);
  screen.click("more-helpers");
  holds_the_button(&mut screen, 20);
  assert_eq!(screen.ids("helper-").len(), 4);
  assert!(screen.bounds("helper-4").y >= 0.0);
  for frames in [5, 4, 5, 20] {
    screen.click("more-helpers");
    holds_the_button(&mut screen, frames);
  }
  assert_eq!(screen.ids("helper-").len(), 4);
}

fn at_the_end_of_a_column(after: Option<f32>) -> (Screen, f32) {
  let is_open = Signal::new(false);
  let mut screen = held((300, 400), move || {
    let cards = [high_block("before", 900.0), helpers(1..=7, &is_open)];
    let after = after.map(|high| high_block("after", high));
    column(cards.into_iter().chain(after).map(|card| card_if_any(Some(card))))
  });
  screen.scroll("before", 5000.0);
  screen.rest();
  let stands = screen.bounds("more-helpers").y;
  (screen, stands)
}

#[test]
fn folds_hold_the_button_where_the_view_is_scrolled_to_its_end() {
  for after in [None, Some(40.0)] {
    let (mut screen, stands) = at_the_end_of_a_column(after);
    for _ in ["more", "less", "more"] {
      screen.click("more-helpers");
      for frame in 0..20 {
        screen.after(FRAME);
        let now = screen.bounds("more-helpers").y;
        assert!(
          (now - stands).abs() < 0.75,
          "{now} and not {stands} in frame {frame}, {after:?}"
        );
      }
    }
    assert_eq!(screen.ids("helper-").len(), 7);
  }
}

#[test]
fn folds_let_the_button_go_down_if_not_all_new_rows_have_room_above_it() {
  let mut screen = in_a_scrolled_column(20, false);
  let stood = screen.bounds("before").y;
  screen.click("more-helpers");
  for frame in 0..20 {
    screen.after(FRAME);
    assert_eq!(screen.bounds("before").y, stood, "frame {frame}");
  }
  assert_eq!(screen.bounds("helper-4").y, 90.0);
  assert!(screen.bounds("more-helpers").y > 200.0);
}

#[test]
fn folds_let_go_of_the_button_once_somebody_scrolls() {
  let mut screen = in_a_scrolled_column(20, true);
  screen.click("more-helpers");
  screen.after(FRAME * 2);
  screen.scroll("more-helpers", -50.0);
  let scrolled = screen.bounds("before").y;
  for _ in 0..20 {
    screen.after(FRAME);
    assert_eq!(screen.bounds("before").y, scrolled, "nothing scrolls but the person");
  }
}

fn list(chosen: &Signal<Option<u32>>) -> Element {
  let list = List {
    id: "row".into(),
    label: "Helpers".into(),
    items: (1..=14).map(helper).collect(),
    chosen: chosen.get(),
    is_whole: false,
    on_press: Arc::new(|_: Picked<u32>| {}),
  };
  list.into()
}

#[test]
fn folds_a_list_of_a_pane_only_for_a_press() {
  let chosen = Signal::new(None);
  let mut screen = {
    let chosen = chosen.clone();
    held((300, 900), move || between_bars(list(&chosen)))
  };
  let step = screen.bounds("row-2").y - screen.bounds("row-1").y;
  let folded = high(&mut screen);
  chosen.set(Some(12));
  screen.turn();
  assert_eq!(
    high(&mut screen),
    folded + 8.0 * step,
    "what a choice opens is there at once"
  );
  chosen.set(None);
  screen.turn();
  assert_eq!(high(&mut screen), folded);
  let sizes = opens_and_folds(&mut screen, |screen| screen.press_without_a_pointer("more-row"));
  assert_eq!(sizes, (folded, folded + 8.0 * step));
}

#[test]
fn folds_a_long_message_and_keeps_its_text_whole_on_the_way() {
  let is_open = Signal::new(false);
  let text: Vec<_> = (1..=30).map(|line| format!("line {line}")).collect();
  let text = text.join("\n");
  let folds: Arc<dyn Fn() + Send + Sync> = {
    let is_open = is_open.clone();
    Arc::new(move || is_open.update(|is_open| *is_open = !*is_open))
  };
  let leads: simpleharness_ui::reply::OnPress = Arc::new(|_| {});
  let mut screen = held((600, 900), move || {
    let message = your_message("message", &text, is_open.get(), folds.clone(), leads.clone());
    between_bars(message)
  });
  opens_and_folds(&mut screen, |screen| screen.press_without_a_pointer("message-more"));
}

#[test]
fn folds_what_a_tool_gave() {
  let answer: Vec<_> = (1..=30).map(|line| format!("line {line}")).collect();
  let answer = ToolAnswer::ok(answer.join("\n"));
  let of = Sent {
    sent: Arc::new(Value::Null),
    back: Some(Arc::new(answer)),
  };
  let mut screen = held((600, 1200), move || between_bars(sent("call", of.clone())));
  opens_and_folds(&mut screen, |screen| screen.press_without_a_pointer("call-back-more"));
}

fn wide_answer() -> Sent {
  let words = "word ".repeat(17);
  let answer: Vec<_> = (1..=30).map(|line| format!("line {line} {words}")).collect();
  Sent {
    sent: Arc::new(Value::Null),
    back: Some(Arc::new(ToolAnswer::ok(answer.join("\n")))),
  }
}

#[test]
fn folds_what_a_tool_gave_to_how_high_it_is_in_a_window_that_got_narrower() {
  let of = wide_answer();
  let mut screen = held((900, 3000), move || between_bars(sent("call", of.clone())));
  let wide = high(&mut screen);
  screen.press_without_a_pointer("call-back-more");
  screen.rest();
  screen.resize(400, 3000);
  screen.rest();
  let open = high(&mut screen);

  begins(&mut screen, |screen| screen.press_without_a_pointer("call-back-more"));
  screen.after(FOLDS - Duration::from_millis(2));
  let nearly = high(&mut screen);
  screen.after(SECOND);
  let folded = high(&mut screen);
  assert!(wide + 20.0 < folded && folded < open, "{wide}, {folded}, {open}");
  assert!((nearly - folded).abs() < 2.0, "{nearly} jumps to {folded}");
}

#[test]
fn folds_what_a_tool_gave_at_once_if_the_window_gets_narrower_on_the_way() {
  let of = wide_answer();
  let mut screen = held((900, 3000), move || between_bars(sent("call", of.clone())));
  screen.press_without_a_pointer("call-back-more");
  screen.rest();
  begins(&mut screen, |screen| screen.press_without_a_pointer("call-back-more"));
  screen.after(FOLDS / 2);
  screen.resize(400, 3000);
  screen.after(FRAME);
  screen.after(FRAME);
  let folded = high(&mut screen);
  screen.after(SECOND);
  assert_eq!(high(&mut screen), folded);
}

#[test]
fn folds_what_was_said_before() {
  let said = |number: u64, text: &str| SaidBefore {
    number,
    text: text.to_owned(),
    pictures: Vec::new(),
    command: None,
  };
  let memory = Memory {
    said: vec![said(1, "One"), said(2, "Two"), said(3, "Three"), said(4, "Four")],
    changed_files: (1..=9).map(|file| format!("src/file{file}.rs")).collect(),
    ..Memory::default()
  };
  let opened = Opened {
    id: "memory".into(),
    memory: Arc::new(memory),
    unfolded: Signal::new(Unfolded::default()),
    on_link: Arc::new(|_| {}),
  };
  for button in ["memory-earlier", "memory-files"] {
    let opened = opened.clone();
    let mut screen = held((600, 900), move || between_bars(opened.clone()));
    opens_and_folds(&mut screen, |screen| screen.press_without_a_pointer(button));
  }
}
